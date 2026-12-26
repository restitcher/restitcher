//! How far the underlay of a fill can stay from the edge. Where a shape is narrow, an underlay that keeps its distance falls
//! apart, and Ink/Stitch goes from piece to piece without cutting the thread.
use embroidery_intent::{Area, Point};
use plugin_common::geometry::{parse, round, Matrix};

/// Cells of the grid per distance from the edge.
const CELLS: f64 = 4.0;
/// Not more than this many cells: a big fill gets bigger ones.
const MOST: f64 = 1_000_000.0;
/// Fewer cells than this are a corner of the grid, not a piece.
const SPECK: usize = 4;

/// The distance itself if the shapes stay in one piece, or else a smaller one.
pub fn inset(areas: &[Area], wanted: f64) -> f64 {
    let stays = |by: f64| areas.iter().all(|a| rings(a).is_none_or(|r| pieces(&r, by) <= 1));
    if wanted <= 0.0 || stays(wanted) {
        return wanted;
    }
    [0.5, 0.25].map(|part| round(part * wanted)).into_iter().find(|by| stays(*by)).unwrap_or(0.0)
}

fn rings(area: &Area) -> Option<Vec<Vec<Point>>> {
    let all: Result<Vec<_>, _> = std::iter::once(&area.outline).chain(&area.holes).map(|d| parse(d, Matrix::scale(1.0, 1.0))).collect();
    let mut rings: Vec<Vec<Point>> = all.ok()?.iter().flatten().map(|p| p.points()).filter(|p| p.len() > 2).collect();
    rings.iter_mut().for_each(|r| r.push(r[0]));
    (!rings.is_empty()).then_some(rings)
}

/// Into how many pieces the inside falls apart without a strip this wide along its edge.
fn pieces(rings: &[Vec<Point>], strip: f64) -> usize {
    let ends = |i: usize| rings.iter().flatten().fold([f64::MAX, f64::MIN], |e, p| [e[0].min(p[i]), e[1].max(p[i])]);
    let [x, y] = [ends(0), ends(1)];
    let size = [x[1] - x[0], y[1] - y[0]];
    if !(size[0] * size[1]).is_finite() {
        return 1;
    }
    let cell = (strip / CELLS).max((size[0] * size[1] / MOST).sqrt()).max(size[0].max(size[1]) / MOST).max(1e-3);
    let [wide, high] = size.map(|s| (s / cell) as usize + 1);
    let middle = |i: usize, low: f64| low + (i as f64 + 0.5) * cell;
    let mut free = vec![false; wide * high];
    for row in 0..high {
        let q = middle(row, y[0]);
        let sides = rings.iter().flat_map(|r| r.windows(2)).filter(|w| (w[0][1] > q) != (w[1][1] > q));
        let mut cross: Vec<f64> = sides.map(|w| (w[1][0] - w[0][0]) * (q - w[0][1]) / (w[1][1] - w[0][1]) + w[0][0]).collect();
        cross.sort_by(f64::total_cmp);
        for [from, to] in cross.as_chunks::<2>().0 {
            let [from, to] = [from, to].map(|c| (((c - x[0]) / cell + 0.5).max(0.0) as usize).min(wide));
            free[row * wide + from..row * wide + to].fill(true);
        }
    }
    let reach = (strip / cell).ceil() as usize + 1;
    for w in rings.iter().flat_map(|r| r.windows(2)) {
        let steps = ((w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) / (cell / 2.0)).ceil().max(1.0) as usize;
        for i in 0..=steps {
            let p = [0, 1].map(|k| w[0][k] + (w[1][k] - w[0][k]) * i as f64 / steps as f64);
            let [col, row] = [(p[0] - x[0]) / cell, (p[1] - y[0]) / cell].map(|v| v as usize);
            for r in row.saturating_sub(reach)..(row + reach + 1).min(high) {
                for c in col.saturating_sub(reach)..(col + reach + 1).min(wide) {
                    if (middle(c, x[0]) - p[0]).hypot(middle(r, y[0]) - p[1]) < strip {
                        free[r * wide + c] = false;
                    }
                }
            }
        }
    }
    let (mut found, mut next) = (0, vec![]);
    for start in 0..free.len() {
        if !std::mem::take(&mut free[start]) {
            continue;
        }
        let mut cells = 1;
        next.push(start);
        while let Some(i) = next.pop() {
            let (c, r) = (i % wide, i / wide);
            let beside = [(c > 0).then(|| i - 1), (c + 1 < wide).then(|| i + 1), (r > 0).then(|| i - wide), (r + 1 < high).then(|| i + wide)];
            for k in beside.into_iter().flatten() {
                if std::mem::take(&mut free[k]) {
                    cells += 1;
                    next.push(k);
                }
            }
        }
        found += usize::from(cells >= SPECK);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(outline: &str, holes: &[&str]) -> Area {
        Area { outline: outline.into(), holes: holes.iter().map(|h| h.to_string()).collect() }
    }

    #[test]
    fn a_narrow_neck_gets_a_smaller_distance() {
        // two squares, joined by a bridge 1 mm wide
        let shape = [area("M 0,0 L 10,0 L 10,4.5 L 15,4.5 L 15,0 L 25,0 L 25,10 L 15,10 L 15,5.5 L 10,5.5 L 10,10 L 0,10 Z", &[])];
        assert_eq!(inset(&shape, 0.3), 0.3);
        assert_eq!(inset(&shape, 0.6), 0.3);
        assert_eq!(inset(&shape, 3.0), 0.0); // 0.75 would still be too much
        assert_eq!(inset(&shape, 0.0), 0.0);
    }

    #[test]
    fn rings_and_shapes_of_their_own_stay() {
        let ring = area("M 0,0 L 20,0 L 20,20 L 0,20 Z", &["M 5,5 L 15,5 L 15,15 L 5,15 Z"]);
        let other = area("M 30,0 L 40,0 L 40,10 L 30,10 Z", &[]);
        assert_eq!(inset(&[ring, other], 0.8), 0.8);
        assert_eq!(inset(&[area("M 0,0", &[])], 0.8), 0.8);
    }
}

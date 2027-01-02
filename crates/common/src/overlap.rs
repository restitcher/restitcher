//! What covers what: the ground an object is sewn on, and what is left of a shape under others.

use crate::geometry::{inside, length, parse, Matrix, Path, Seg};
use embroidery_intent::{Area, Object, Point};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::simplify::SimplifyShape;
use i_overlay::float::single::SingleFloatOverlay;
use i_overlay::mesh::float::outline::offset::OutlineOffset;
use i_overlay::mesh::float::stroke::offset::StrokeOffset;
use i_overlay::mesh::float::style::{LineCap, LineJoin, OutlineStyle, StrokeStyle};

/// Shapes, each with its edge first and then its holes; the last point is not the first one again.
pub type Shapes = Vec<Vec<Vec<Point>>>;

/// About as wide as a line of thread.
const THREAD: f64 = 0.3;

fn far(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn lines(d: &str) -> Vec<Vec<Point>> {
    parse(d, Matrix::scale(1.0, 1.0)).unwrap_or_default().iter().map(Path::points).filter(|p| p.len() > 1).collect()
}

fn band(line: Vec<Point>, width: f64) -> Shapes {
    let closed = line.len() > 3 && far(line[0], line[line.len() - 1]) < 1e-6;
    let style = StrokeStyle::new(width).line_join(LineJoin::Round(0.3)).start_cap(LineCap::Butt).end_cap(LineCap::Butt);
    line.stroke(style, closed)
}

pub fn area(a: &Area) -> Shapes {
    let rings: Vec<Vec<Point>> = std::iter::once(&a.outline).chain(&a.holes).flat_map(|d| lines(d)).collect();
    rings.simplify_shape(FillRule::EvenOdd)
}

/// The same shapes, their edges moved outward by this much; less than 0: inward.
pub fn grown(shapes: &Shapes, by: f64) -> Shapes {
    // A meter is more than any design needs. The library stops the program at numbers it can't hold.
    let by = by.clamp(-1000.0, 1000.0);
    shapes.outline(&OutlineStyle::new(by).line_join(LineJoin::Miter(0.5)))
}

/// The ground an object is sewn on, without pull compensation.
pub fn ground(o: &Object) -> Shapes {
    if let Some([a, b]) = &o.rails {
        let (Some(a), Some(mut b)) = (lines(a).pop(), lines(b).pop()) else { return vec![] };
        let (first, last) = ([a[0], b[0]], [a[a.len() - 1], b[b.len() - 1]]);
        if far(first[0], last[0]) < 0.02 && far(first[1], last[1]) < 0.02 {
            return vec![a, b].simplify_shape(FillRule::EvenOdd); // a ring
        }
        // Both run the same way, so back along the second one; drawn the other way round it is turned already.
        if far(first[0], first[1]) + far(last[0], last[1]) <= far(first[0], last[1]) + far(last[0], first[1]) {
            b.reverse();
        }
        return vec![[a, b].concat()].simplify_shape(FillRule::NonZero);
    }
    let shapes = o.areas.iter().chain(&o.outline).flat_map(area);
    let stripes = o.center.iter().flat_map(|d| lines(d)).flat_map(|l| band(l, o.width_mm.unwrap_or(THREAD)));
    let points = Some(o.points.clone()).filter(|p| p.len() > 1);
    let threads = o.path.iter().flat_map(|d| lines(d)).chain(points).flat_map(|l| band(l, THREAD));
    shapes.chain(stripes).chain(threads).collect()
}

/// Everything these objects cover together, as closed lines: edges run one way, holes the other.
pub fn whole(objects: &[Object]) -> Vec<Vec<Point>> {
    let all: Vec<Vec<Point>> = objects.iter().flat_map(ground).flatten().collect();
    let one: Shapes = all.simplify_shape(FillRule::NonZero);
    one.iter().flatten().map(|r| thin(r)).filter(|r| r.len() > 2).collect()
}

fn frame(s: &Shapes) -> Option<[Point; 2]> {
    let all = || s.iter().flatten().flatten();
    all().next()?;
    let edge = |i: usize, f: fn(f64, f64) -> f64| all().map(|p| p[i]).reduce(f).unwrap_or(0.0);
    Some([[edge(0, f64::min), edge(1, f64::min)], [edge(0, f64::max), edge(1, f64::max)]])
}

/// Could they be this close, as far as their frames tell?
fn close(a: &Shapes, b: &Shapes, by: f64) -> bool {
    let (Some(a), Some(b)) = (frame(a), frame(b)) else { return false };
    (0..2).all(|i| a[0][i] - by <= b[1][i] && b[0][i] - by <= a[1][i])
}

fn size(s: &[Vec<Point>]) -> f64 {
    let ring = |r: &Vec<Point>| (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])).map(|(p, q)| p[0] * q[1] - q[0] * p[1]).sum::<f64>().abs() / 2.0;
    s.iter().enumerate().map(|(i, r)| if i == 0 { ring(r) } else { -ring(r) }).sum()
}

/// Does one lie on the other, more than just touching it?
pub fn meet(a: &Shapes, b: &Shapes) -> bool {
    close(a, b, 0.0) && a.overlay(b, OverlayRule::Intersect, FillRule::EvenOdd).iter().map(|s| size(s)).sum::<f64>() > 0.05
}

/// The shortest way between them; 0 if they meet.
pub fn gap(a: &Shapes, b: &Shapes) -> f64 {
    let within = |a: &Shapes, b: &Shapes| {
        let ring = |r: &Vec<Point>, p| inside(&[r.as_slice(), &r[..1]].concat(), p);
        a.iter().filter_map(|s| s.first()?.first()).any(|p| b.iter().any(|s| ring(&s[0], *p) && !s[1..].iter().any(|h| ring(h, *p))))
    };
    if within(a, b) || within(b, a) {
        return 0.0;
    }
    let sides = |s: &Shapes| -> Vec<[Point; 2]> { s.iter().flatten().flat_map(|r| (0..r.len()).map(|i| [r[i], r[(i + 1) % r.len()]])).collect() };
    let to = |p: Point, [u, v]: [Point; 2]| {
        let (d, l) = ([v[0] - u[0], v[1] - u[1]], far(u, v));
        let t = if l > 0.0 { (((p[0] - u[0]) * d[0] + (p[1] - u[1]) * d[1]) / (l * l)).clamp(0.0, 1.0) } else { 0.0 };
        far(p, [u[0] + d[0] * t, u[1] + d[1] * t])
    };
    let (p, q) = (sides(a), sides(b));
    let mut least = f64::MAX;
    for x in &p {
        for y in &q {
            least = least.min(to(x[0], *y)).min(to(y[0], *x));
        }
    }
    least
}

/// What of a shape can be seen under `above`, which still gets `under` millimetres beneath its edges; pieces smaller than `least` mm2 go too.
/// None if nothing covers it.
pub fn left(shape: &Shapes, above: &[&Shapes], under: f64, least: f64) -> Option<Vec<Area>> {
    let over: Shapes = above.iter().filter(|a| close(shape, a, 0.0)).flat_map(|a| a.iter().cloned()).collect();
    if over.is_empty() {
        return None;
    }
    let one: Shapes = over.iter().flatten().cloned().collect::<Vec<_>>().simplify_shape(FillRule::NonZero);
    let style = OutlineStyle::new(-under).line_join(LineJoin::Miter(0.5));
    let cut: Shapes = one.outline(&style);
    if cut.is_empty() || shape.overlay(&cut, OverlayRule::Intersect, FillRule::EvenOdd).iter().map(|s| size(s)).sum::<f64>() < 0.05 {
        return None;
    }
    let rest = shape.overlay(&cut, OverlayRule::Difference, FillRule::EvenOdd);
    Some(rest.iter().filter(|s| size(s) >= least).map(|s| drawn(s)).collect())
}

fn drawn(s: &[Vec<Point>]) -> Area {
    let text = |r: &Vec<Point>| {
        let r = thin(r);
        Path { start: r[0], segs: r[1..].iter().map(|p| Seg::Line(*p)).collect(), closed: true }.text()
    };
    let hole = |r: &&Vec<Point>| size(std::slice::from_ref(*r)) >= 0.05 && length(r) > 0.5;
    Area { outline: text(&s[0]), holes: s[1..].iter().filter(hole).map(text).collect() }
}

/// The parts of an area that only hang together by a point, or by a neck narrower than a thread, which can't be sewn unseen. None if it is one piece.
pub fn pieces(a: &Area) -> Option<Vec<Area>> {
    const NECK: f64 = THREAD / 2.0;
    let style = |by| OutlineStyle::new(by).line_join(LineJoin::Miter(0.5));
    let parts: Shapes = area(a).outline(&style(-NECK)).into_iter().filter(|s| size(s) > 0.2).collect();
    (parts.len() > 1).then(|| parts.iter().flat_map(|p| p.outline(&style(NECK))).map(|s| drawn(&s)).collect())
}

/// Separate parts of a fill as objects of their own, each time the nearest one next, so that the thread between them can be cut.
pub fn islands(o: &Object) -> Vec<Object> {
    let areas: Vec<Area> = o.areas.iter().flat_map(|a| pieces(a).unwrap_or_else(|| vec![a.clone()])).collect();
    if areas.len() < 2 {
        return vec![o.clone()];
    }
    let mut left: Vec<(Shapes, &Area)> = areas.iter().map(|a| (area(a), a)).collect();
    let mut order = vec![left.remove(0)];
    while !left.is_empty() {
        let far = |k: &usize| gap(&order[order.len() - 1].0, &left[*k].0);
        let next = (0..left.len()).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(0);
        order.push(left.remove(next));
    }
    let n = order.len();
    let one = |(i, (_, a)): (usize, (Shapes, &Area))| Object {
        id: if i == 0 { o.id.clone() } else { format!("{}-part{}", o.id, i + 1) },
        areas: vec![a.clone()],
        entry: o.entry.filter(|_| i == 0),
        exit: o.exit.filter(|_| i + 1 == n),
        after: if i + 1 == n { o.after } else { Some(embroidery_intent::After::Trim) },
        ..o.clone()
    };
    order.into_iter().enumerate().map(one).collect()
}

/// Would a smaller copy of the shape, this far from its edge, fall into more parts?
pub fn falls_apart(areas: &[Area], by: f64) -> bool {
    areas.iter().any(|a| grown(&area(a), -by).iter().filter(|s| size(s) > 0.05).count() > 1)
}

/// A ring without the points that lie on the line between their neighbors, give or take a hundredth of a millimetre.
fn thin(ring: &[Point]) -> Vec<Point> {
    fn go(p: &[Point], out: &mut Vec<Point>) {
        let (a, b) = (p[0], p[p.len() - 1]);
        let l = far(a, b);
        let off = |q: Point| if l < 1e-9 { far(a, q) } else { ((b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0])).abs() / l };
        let worst = (1..p.len() - 1).map(|i| (off(p[i]), i)).max_by(|x, y| x.0.total_cmp(&y.0));
        match worst {
            Some((d, i)) if d > 0.01 => {
                go(&p[..=i], out);
                go(&p[i..], out);
            }
            _ => out.push(a),
        }
    }
    let half = (0..ring.len()).max_by(|&i, &j| far(ring[0], ring[i]).total_cmp(&far(ring[0], ring[j]))).unwrap_or(0);
    let mut out = vec![];
    go(&ring[..=half], &mut out);
    go(&[&ring[half..], &ring[..1]].concat(), &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(d: &str) -> Shapes {
        area(&Area { outline: d.into(), holes: vec![] })
    }
    const PLATE: &str = "M 0,0 L 20,0 L 20,20 L 0,20 Z";

    #[test]
    fn a_shape_on_top_leaves_a_hole() {
        let top = of("M 5,5 L 15,5 L 15,15 L 5,15 Z");
        let rest = left(&of(PLATE), &[&top], 0.5, 1.5).unwrap();
        assert_eq!((rest.len(), rest[0].holes.len()), (1, 1));
        // half a millimetre stays under every edge
        assert!((size(&area(&rest[0])[0]) - (400.0 - 81.0)).abs() < 0.01, "{rest:?}");
        assert!(left(&of(PLATE), &[&of("M 30,0 L 40,0 L 40,9 Z")], 0.5, 1.5).is_none());
        assert!(left(&of(PLATE), &[&of("M 1,1 L 1.8,1 L 1.8,9 L 1,9 Z")], 0.5, 1.5).is_none()); // too narrow to matter
        // covered completely, by two that overlap each other
        let (a, b) = (of("M -1,-1 L 12,-1 L 12,21 L -1,21 Z"), of("M 8,-1 L 21,-1 L 21,21 L 8,21 Z"));
        assert_eq!(left(&of(PLATE), &[&a, &b], 0.5, 1.5), Some(vec![]));
    }

    #[test]
    fn the_ground_of_every_kind() {
        let area = |o: &Object| ground(o).iter().map(|s| size(s)).sum::<f64>();
        let rails = |a: &str, b: &str| Object { rails: Some([a.into(), b.into()]), ..Default::default() };
        assert!((area(&rails("M 0,0 L 10,0", "M 0,3 L 10,3")) - 30.0).abs() < 1e-3);
        assert!((area(&rails("M 0,0 L 10,0", "M 10,3 L 0,3")) - 30.0).abs() < 1e-3);
        let ring = rails("M 0,0 L 10,0 L 10,10 L 0,10 Z", "M 2,2 L 8,2 L 8,8 L 2,8 Z");
        assert!((area(&ring) - 64.0).abs() < 1e-3);
        assert!((area(&Object { center: Some("M 0,0 L 10,0".into()), width_mm: Some(2.0), ..Default::default() }) - 20.0).abs() < 1e-3);
        assert!((area(&Object { path: Some("M 0,0 L 10,0".into()), ..Default::default() }) - 3.0).abs() < 1e-3);
    }

    #[test]
    fn parts_that_only_touch() {
        let area = |d: &str| Area { outline: d.into(), holes: vec![] };
        assert!(pieces(&area(PLATE)).is_none());
        // two squares that share a corner, in one line
        let parts = pieces(&area("M 0,0 L 5,0 L 5,5 L 10,5 L 10,10 L 5,10 L 5,5 L 0,5 Z")).unwrap();
        assert_eq!(parts.len(), 2);
        assert!(parts.iter().all(|p| (size(&super::area(p)[0]) - 25.0).abs() < 0.1), "{parts:?}");
        // a neck of 0.2 mm; one of 0.6 mm can be sewn through
        let neck = |w: f64| area(&format!("M 0,0 L 5,0 L 5,2 L 6,2 L 6,0 L 11,0 L 11,5 L 6,5 L 6,{y} L 5,{y} L 5,5 L 0,5 Z", y = 2.0 + w));
        assert_eq!(pieces(&neck(0.2)).map(|p| p.len()), Some(2));
        assert!(pieces(&neck(0.6)).is_none());
    }

    #[test]
    fn how_far_apart() {
        assert!((gap(&of(PLATE), &of("M 23,5 L 30,5 L 30,9 Z")) - 3.0).abs() < 1e-3);
        assert_eq!(gap(&of(PLATE), &of("M 5,5 L 9,5 L 9,9 Z")), 0.0);
        // on every side, wherever the ring starts
        for d in ["M 0,0 L 20,0 L 20,20 L 0,20 Z", "M 20,0 L 20,20 L 0,20 L 0,0 Z", "M 20,20 L 0,20 L 0,0 L 20,0 Z", "M 0,20 L 0,0 L 20,0 L 20,20 Z"] {
            for (x, y) in [(-7, 5), (23, 5), (5, -7), (5, 23)] {
                let (x2, y2) = (x + 4, y + 4);
                let other = of(&format!("M {x},{y} L {x2},{y} L {x2},{y2} L {x},{y2} Z"));
                assert!((gap(&of(d), &other) - 3.0).abs() < 1e-3, "{d} {x} {y}: {}", gap(&of(d), &other));
            }
        }
        assert!(meet(&of(PLATE), &of("M 5,5 L 9,5 L 9,9 Z")));
        assert!(!meet(&of(PLATE), &of("M 20,0 L 30,0 L 30,20 L 20,20 Z"))); // side by side
    }
}

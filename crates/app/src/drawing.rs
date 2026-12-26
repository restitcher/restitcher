//! A picture of a design, to see that it is the right one. It hints at the thread; it doesn't show the real stitches.

use eframe::egui::{Color32, ColorImage};
use embroidery_intent::{Document, Object, ObjectKind, Point};
use plugin_common::geometry::{self, Matrix};

/// Drawn this many times larger and then made smaller, for smooth edges.
const FINER: usize = 2;
type Line = Vec<Point>;

struct Canvas {
    size: [usize; 2],
    pixels: Vec<Option<[f32; 3]>>,
    scale: f64,
    shift: Point,
}

fn lines(d: &str) -> Vec<Line> {
    geometry::parse(d, Matrix::scale(1.0, 1.0)).unwrap_or_default().iter().map(|p| p.points()).filter(|p| p.len() > 1).collect()
}

/// Everything an object covers, for the size of the picture.
fn all_lines(o: &Object) -> Vec<Line> {
    let texts = o.rails.iter().flatten().chain(&o.center).chain(&o.path);
    let areas = o.areas.iter().chain(&o.outline).map(|a| &a.outline);
    let mut out: Vec<Line> = texts.chain(areas).flat_map(|d| lines(d)).collect();
    out.extend((!o.points.is_empty()).then(|| o.points.clone()));
    out
}

/// What is really sewn: lettering and motifs only hold other objects, and so do fills that come with their finished lines.
fn sewn(doc: &Document) -> Vec<&Object> {
    let holds = |o: &Object| matches!(o.kind, ObjectKind::Lettering | ObjectKind::Motif) || o.guide.is_some() && o.objects.is_some();
    doc.walk().into_iter().filter(|o| !holds(o)).collect()
}

/// Width and height in millimetres, and where it starts.
pub fn extent(doc: &Document) -> Option<(Point, Point)> {
    let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in sewn(doc).iter().flat_map(|o| all_lines(o)).flatten() {
        for i in 0..2 {
            low[i] = low[i].min(p[i]);
            high[i] = high[i].max(p[i]);
        }
    }
    (low[0] <= high[0]).then(|| (low, [high[0] - low[0], high[1] - low[1]]))
}

fn color(hex: &str) -> [f32; 3] {
    let n = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x6f5f7b);
    [(n >> 16 & 255) as f32, (n >> 8 & 255) as f32, (n & 255) as f32]
}

/// Would this thread disappear on white?
pub fn has_light_thread(doc: &Document) -> bool {
    doc.palette.iter().any(|t| color(&t.hex).iter().all(|v| *v > 222.0))
}

pub fn draw(doc: &Document, size: [usize; 2]) -> Option<ColorImage> {
    let (low, wide) = extent(doc)?;
    let full = [size[0] * FINER, size[1] * FINER];
    let scale = (full[0] as f64 / wide[0].max(1.0)).min(full[1] as f64 / wide[1].max(1.0)) * 0.96;
    let shift = [0, 1].map(|i| (full[i] as f64 - wide[i] * scale) / 2.0 - low[i] * scale);
    let mut canvas = Canvas { size: full, pixels: vec![None; full[0] * full[1]], scale, shift };
    for o in sewn(doc) {
        let hex = o.thread.as_ref().and_then(|t| doc.palette.iter().find(|p| p.id == *t)).map_or("#6f5f7b", |t| &t.hex);
        canvas.object(o, color(hex));
    }
    Some(canvas.finish(size))
}

impl Canvas {
    fn place(&self, p: Point) -> Point {
        [p[0] * self.scale + self.shift[0], p[1] * self.scale + self.shift[1]]
    }

    fn object(&mut self, o: &Object, color: [f32; 3]) {
        let areas: Vec<_> = o.areas.iter().chain(&o.outline).collect();
        if let Some([a, b]) = &o.rails {
            if let (Some(a), Some(b)) = (lines(a).first(), lines(b).first()) {
                self.satin(a, b, &o.rungs, color);
            }
        } else if !areas.is_empty() {
            let angle = o.stitch.as_ref().and_then(|s| s.angle_deg).unwrap_or(0.0).to_radians();
            // rows about 0.8 mm apart look like thread, but never finer than the screen can show
            let row = (0.8 * self.scale).max(3.5 * FINER as f64);
            for a in areas {
                let rings: Vec<Line> = std::iter::once(&a.outline).chain(&a.holes).flat_map(|d| lines(d)).collect();
                self.fill(&rings, color, |p| 1.0 - 0.11 * f32::from((p[0] * angle.sin() + p[1] * angle.cos()).rem_euclid(row) > row / 2.0));
            }
        } else {
            let satin = o.width_mm.unwrap_or(0.0);
            let thick = if satin > 0.0 { satin } else { 0.45 * f64::from(o.stitch.as_ref().and_then(|s| s.bean).unwrap_or(1).clamp(1, 3)).sqrt() };
            for l in all_lines(o) {
                self.line(&l, thick.max(2.2 * FINER as f64 / self.scale), color);
            }
        }
    }

    /// Bands across, that go from rung to rung along both sides.
    fn satin(&mut self, a: &[Point], b: &[Point], rungs: &[[Point; 2]], color: [f32; 3]) {
        let (la, lb) = (geometry::length(a), geometry::length(b));
        let mut marks: Vec<Point> = rungs.iter().map(|r| geometry::on_rails(r, a, b)).map(|[p, q]| [geometry::along(p, a), geometry::along(q, b)]).collect();
        marks.sort_by(|p, q| p[0].total_cmp(&q[0]));
        marks.retain(|m| m[0] > 0.01 && m[0] < la - 0.01);
        marks.insert(0, [0.0, 0.0]);
        marks.push([la, lb]);
        let band = (0.55 * self.scale).max(2.5 * FINER as f64) / self.scale;
        let mut n = 0;
        for w in marks.windows(2) {
            let steps = (((w[1][0] - w[0][0]).max(w[1][1] - w[0][1]) / band).ceil() as usize).clamp(1, 4000);
            let at = |i: usize| {
                let t = i as f64 / steps as f64;
                [geometry::at(w[0][0] + (w[1][0] - w[0][0]) * t, a), geometry::at(w[0][1] + (w[1][1] - w[0][1]) * t, b)]
            };
            for i in 0..steps {
                let ([p, q], [r, s]) = (at(i), at(i + 1));
                let light = 1.0 - 0.12 * f32::from(n % 2 == 1);
                self.fill(&[vec![p, q, s, r]], color, |_| light);
                n += 1;
            }
        }
    }

    fn line(&mut self, l: &[Point], thick: f64, color: [f32; 3]) {
        let r = thick / 2.0;
        for w in l.windows(2) {
            let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let len = dx.hypot(dy).max(1e-9);
            let (nx, ny) = (-dy / len * r, dx / len * r);
            self.fill(&[vec![[w[0][0] + nx, w[0][1] + ny], [w[1][0] + nx, w[1][1] + ny], [w[1][0] - nx, w[1][1] - ny], [w[0][0] - nx, w[0][1] - ny]]], color, |_| 1.0);
        }
        for p in l {
            let circle = (0..10).map(|i| (i as f64 * 0.628).sin_cos()).map(|(s, c)| [p[0] + r * c, p[1] + r * s]).collect();
            self.fill(&[circle], color, |_| 1.0);
        }
    }

    /// Even-odd, so holes stay open.
    fn fill(&mut self, rings: &[Line], color: [f32; 3], light: impl Fn(Point) -> f32) {
        let rings: Vec<Line> = rings.iter().map(|r| r.iter().map(|p| self.place(*p)).collect()).collect();
        let ys = || rings.iter().flatten().map(|p| p[1]);
        let from = ys().fold(f64::MAX, f64::min).max(0.0) as usize;
        let to = (ys().fold(0.0, f64::max).ceil() as usize).min(self.size[1]);
        let mut cuts = vec![];
        for y in from..to {
            let line = y as f64 + 0.5;
            cuts.clear();
            for r in &rings {
                for (i, p) in r.iter().enumerate() {
                    let q = r[(i + 1) % r.len()];
                    if (p[1] <= line) != (q[1] <= line) {
                        cuts.push(p[0] + (line - p[1]) / (q[1] - p[1]) * (q[0] - p[0]));
                    }
                }
            }
            cuts.sort_by(f64::total_cmp);
            for [a, b] in cuts.as_chunks().0 {
                for x in (a + 0.5).max(0.0) as usize..((b + 0.5).max(0.0) as usize).min(self.size[0]) {
                    let l = light([x as f64, y as f64]);
                    self.pixels[y * self.size[0] + x] = Some(color.map(|v| v * l));
                }
            }
        }
    }

    fn finish(self, size: [usize; 2]) -> ColorImage {
        let mut out = Vec::with_capacity(size[0] * size[1]);
        for y in 0..size[1] {
            for x in 0..size[0] {
                let (mut sum, mut n) = ([0.0; 3], 0.0);
                for i in 0..FINER * FINER {
                    if let Some(c) = self.pixels[(y * FINER + i / FINER) * self.size[0] + x * FINER + i % FINER] {
                        (0..3).for_each(|k| sum[k] += c[k]);
                        n += 1.0;
                    }
                }
                let [r, g, b] = sum.map(|v| if n > 0.0 { (v / n) as u8 } else { 0 });
                out.push(Color32::from_rgba_unmultiplied(r, g, b, (n / (FINER * FINER) as f32 * 255.0) as u8));
            }
        }
        ColorImage::new(size, out)
    }
}

/// "12 shapes, 4 colors, 82 x 60 mm"
pub fn facts(doc: &Document) -> String {
    let many = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    let used: std::collections::BTreeSet<&str> = sewn(doc).iter().filter_map(|o| o.thread.as_deref()).collect();
    if let Some(f) = &doc.font {
        return format!("{}, {:.0} mm high", many(f.glyphs.len(), "letter"), f.height_mm);
    }
    let size = extent(doc).map(|(_, s)| format!(", {:.0} × {:.0} mm", s[0], s[1])).unwrap_or_default();
    format!("{}, {}{size}", many(sewn(doc).len(), "shape"), many(used.len(), "color"))
}

/// A few letters of a font, as a design.
pub fn sample(doc: &Document) -> Option<Document> {
    let font = doc.font.as_ref()?;
    let has = |c: char| font.glyphs.iter().any(|g| g.char == c.to_string() && !g.objects.is_empty());
    let word = ["Abc", "ABC", "abc", "123"].into_iter().find(|w| w.chars().all(has)).map(String::from);
    let word = word.or_else(|| font.glyphs.iter().find(|g| !g.objects.is_empty()).map(|g| g.char.clone()))?;
    embroidery_intent::set_text(doc, &word, None).ok()
}

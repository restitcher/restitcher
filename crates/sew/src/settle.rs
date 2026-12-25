//! What a document leaves to the program that sews it, written out: numbers instead of "automatic" or nothing, two sides instead of an outline.

use crate::{fill, satin, value, LONGEST};
use embroidery_intent::{Document, Object, ObjectKind, Rows, Severity, Size, Stitch, Underlay, UnderlayKind, Underlays, Warning};
use plugin_common::column::column;
use std::borrow::Cow;

/// Between the needle points of a line, and of an underlay that follows one.
pub const LINE: f64 = 2.5;
/// From the edge to an underlay along it.
pub const INSET: f64 = 0.4;

/// More pull compensation than this, in mm and in percent of the width, is a mistake in the file.
const MOST_PULL: [f64; 2] = [20.0, 500.0];

/// The design with every setting `sew` uses. Writers that store settings next to the stitches need it, so both say the same.
pub fn settle(mut doc: Document) -> (Document, Vec<Warning>) {
    fn all(list: &mut [Object], warnings: &mut Vec<Warning>) {
        for o in list {
            match &mut o.objects {
                Some(inner) => all(inner, warnings),
                None => {
                    if let Cow::Owned(new) = one(o, warnings) {
                        *o = new;
                    }
                }
            }
        }
    }
    let mut warnings = vec![];
    all(doc.objects.as_deref_mut().unwrap_or_default(), &mut warnings);
    (doc, warnings)
}

pub fn one<'a>(o: &'a Object, warnings: &mut Vec<Warning>) -> Cow<'a, Object> {
    if !matches!(o.kind, ObjectKind::Run | ObjectKind::Satin | ObjectKind::Fill) {
        return Cow::Borrowed(o);
    }
    let mut warn = |code: &str, severity, text: &str| warnings.push(Warning::new(code, severity, Some(&o.id), text));
    let mut new = o.clone();
    if let (ObjectKind::Satin, Some(area)) = (o.kind, &o.outline) {
        if let Some((rails, rungs)) = column(area, &o.rungs) {
            warn("sides-worked-out", Severity::Changed, "the file only has the outline of this satin; its two sides were worked out from that");
            new = Object { rails: Some(rails), rungs, outline: None, ..new };
        } else {
            warn("satin-became-fill", Severity::Changed, "a satin without rails became a fill");
            let s = o.stitch.clone().unwrap_or_default();
            let across = o.rungs.first().map_or(0.0, |[a, b]| -(b[1] - a[1]).atan2(b[0] - a[0]).to_degrees());
            // A zigzag crosses twice before it is back on the same side, a fill counts every row.
            let spacing_mm = fixed(&s.spacing_mm, satin::SPACING, 0.1).map(|v| Size::Fixed(v / 2.0));
            let stitch = Some(Stitch { spacing_mm, split_mm: None, short_stitch_inset: None, angle_deg: s.angle_deg.or(Some(across)), ..s });
            new = Object { kind: ObjectKind::Fill, areas: vec![area.clone()], outline: None, rungs: vec![], stitch, ..new };
        }
    }
    let plain = match new.kind {
        ObjectKind::Satin => UnderlayKind::Center,
        _ => UnderlayKind::Rows,
    };
    let mut under = match new.underlay.take() {
        Some(Underlays::List(l)) => l,
        Some(Underlays::Auto(_)) if o.kind != ObjectKind::Run => {
            let what = if plain == UnderlayKind::Center { "a center line" } else { "one layer of rows" };
            warn("auto-became-fixed", Severity::Changed, &format!("automatic underlay became {what}"));
            vec![Underlay { kind: plain, ..Default::default() }]
        }
        _ => vec![],
    };
    let mut s = new.stitch.take().unwrap_or_default();
    for (pull, most) in [&mut s.pull_mm, &mut s.pull_percent].into_iter().zip(MOST_PULL) {
        let sound = pull.map(|p| p.map(|v| v.clamp(-most, most)));
        if sound != *pull {
            warn("pull-limited", Severity::Changed, "pull compensation that no one can mean was limited");
            *pull = sound;
        }
    }
    match new.kind {
        ObjectKind::Satin => {
            s.spacing_mm = fixed(&s.spacing_mm, satin::SPACING, 0.05).map(Size::Fixed);
            s.split_mm = s.split_mm.filter(|v| v.value().is_some()).and_then(|v| fixed(&Some(v), LONGEST, 0.3)).map(|v| Size::Fixed(v.min(LONGEST)));
            s.short_stitch_inset = Some(s.short_stitch_inset.filter(|v| v.is_finite()).unwrap_or(satin::SHORT).clamp(0.0, 0.45));
            if under.iter().any(|u| u.kind == UnderlayKind::Rows) {
                warn("underlay-left-out", Severity::Lost, "a satin has no underlay in rows");
                under.retain(|u| u.kind != UnderlayKind::Rows);
            }
        }
        ObjectKind::Fill => {
            if s.rows.is_some_and(|r| r != Rows::Straight) {
                warn("rows-became-straight", Severity::Changed, "rows that aren't straight became straight ones in the stitches");
            }
            s.rows = Some(Rows::Straight);
            s.spacing_mm = fixed(&s.spacing_mm, fill::SPACING, 0.05).map(Size::Fixed);
            s.length_mm = fixed(&s.length_mm, fill::LENGTH, 0.5).map(|v| Size::Fixed(v.min(LONGEST)));
            s.angle_deg = Some(s.angle_deg.filter(|a| a.is_finite()).unwrap_or(0.0));
            s.stagger = Some(s.stagger.unwrap_or(fill::STAGGER).clamp(1, 100));
            if under.iter().any(|u| matches!(u.kind, UnderlayKind::Center | UnderlayKind::Zigzag)) {
                warn("underlay-left-out", Severity::Lost, "a fill only has underlay in rows or along its edge");
                under.retain(|u| matches!(u.kind, UnderlayKind::Edge | UnderlayKind::Rows));
            }
        }
        _ => s.length_mm = fixed(&s.length_mm, LINE, 0.1).map(Size::Fixed),
    }
    for u in &mut under {
        let usual = |v: Option<f64>, default: f64| Some(v.filter(|v| v.is_finite()).unwrap_or(default));
        match u.kind {
            UnderlayKind::Rows => {
                u.inset_mm = usual(u.inset_mm, 0.0);
                u.spacing_mm = fixed(&u.spacing_mm, fill::UNDER_SPACING, 0.2).map(Size::Fixed);
                u.length_mm = usual(u.length_mm, fill::LENGTH);
                u.angle_deg = usual(u.angle_deg, s.angle_deg.unwrap_or(0.0) + 90.0);
                u.repeats = u.repeats.or(Some(1));
            }
            UnderlayKind::Zigzag => {
                u.inset_mm = usual(u.inset_mm, INSET);
                u.spacing_mm = fixed(&u.spacing_mm, satin::UNDER_SPACING, 0.3).map(Size::Fixed);
                u.repeats = u.repeats.or(Some(2)); // most often there and back, so that it ends where it began
            }
            UnderlayKind::Edge => (u.inset_mm, u.length_mm) = (usual(u.inset_mm, INSET), usual(u.length_mm, LINE)),
            UnderlayKind::Center => (u.repeats, u.length_mm) = (u.repeats.or(Some(2)), usual(u.length_mm, LINE)),
        }
    }
    (new.stitch, new.underlay) = (Some(s), Some(Underlays::List(under)));
    Cow::Owned(new)
}

fn fixed(size: &Option<Size>, default: f64, least: f64) -> Option<f64> {
    Some(value(size, default, least))
}

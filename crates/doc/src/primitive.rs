//! Rectangle and Oval Primitives (ADR 0142): shapes that remember how they were drawn, so their
//! corner radii, angles and inner radius stay editable afterwards.
//!
//! A primitive is a drawing object whose outline is exactly what its parameters draw. The
//! parameters ride along on the [`Shape`](crate::Shape); nothing else in the model knows about
//! them. They are *live* only while the outline still is the one they draw
//! ([`Shape::live_primitive`](crate::Shape::live_primitive)): any edit to the outline itself (a
//! moved point, an envelope, Smooth, a merge) leaves an ordinary shape behind without having to
//! know that primitives exist, and every renderer, exporter and tween reads the outline as it
//! always did.

use anicraft_geom::{Path, PathCmd, Vec2};
use serde::{Deserialize, Serialize};

/// The largest side of a primitive, in its own units.
pub const MAX_SIDE: f32 = 1_000_000.0;
/// The largest share of the radius an oval's hole takes.
pub const MAX_INNER: f32 = 0.99;

fn yes() -> bool {
    true
}

/// What a primitive was drawn with. Sizes and radii are in the shape's own units; the outline is
/// centred on the shape's origin.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Primitive {
    /// A rectangle with a radius for each corner, clockwise from the top-left. A negative
    /// radius turns the corner inwards.
    Rect {
        w: f32,
        h: f32,
        #[serde(default)]
        radii: [f32; 4],
    },
    /// The part of an oval from `start` to `end` degrees (clockwise on the screen from three
    /// o'clock; equal angles: the whole oval), with a hole of `inner` (a share of the radius,
    /// 0 to [`MAX_INNER`]). `closed` joins a part's ends through the centre or along the hole;
    /// otherwise it is an open arc.
    Oval {
        w: f32,
        h: f32,
        #[serde(default)]
        start: f32,
        #[serde(default)]
        end: f32,
        #[serde(default)]
        inner: f32,
        #[serde(default = "yes")]
        closed: bool,
    },
}

impl Primitive {
    /// The parameters with every number finite and in its range (what a hostile file or caller
    /// gave is held, not trusted).
    pub fn sanitized(self) -> Primitive {
        let side = |v: f32| if v.is_finite() { v.abs().clamp(0.0, MAX_SIDE) } else { 0.0 };
        let angle = |v: f32| if v.is_finite() { v.rem_euclid(360.0) } else { 0.0 };
        match self {
            Primitive::Rect { w, h, radii } => {
                let (w, h) = (side(w), side(h));
                let most = w.min(h) * 0.5;
                Primitive::Rect { w, h, radii: radii.map(|r| if r.is_finite() { r.clamp(-most, most) } else { 0.0 }) }
            }
            Primitive::Oval { w, h, start, end, inner, closed } => Primitive::Oval { w: side(w), h: side(h), start: angle(start), end: angle(end), inner: if inner.is_finite() { inner.clamp(0.0, MAX_INNER) } else { 0.0 }, closed },
        }
    }

    /// The width and height.
    pub fn size(&self) -> (f32, f32) {
        match *self {
            Primitive::Rect { w, h, .. } | Primitive::Oval { w, h, .. } => (w, h),
        }
    }

    /// Whether the outline is open: an oval's arc that isn't closed. An open outline has no fill.
    pub fn open(&self) -> bool {
        match *self {
            Primitive::Rect { .. } => false,
            Primitive::Oval { start, end, closed, .. } => !closed && (1e-3..=360.0 - 1e-3).contains(&(end - start).rem_euclid(360.0)),
        }
    }

    /// The outline the parameters draw, centred on the origin.
    pub fn path(&self) -> Path {
        match self.sanitized() {
            Primitive::Rect { w, h, radii } => Path::corner_rect(-w * 0.5, -h * 0.5, w, h, radii),
            Primitive::Oval { w, h, start, end, inner, closed } => Path::oval_part(Vec2::ZERO, Vec2::new(w * 0.5, h * 0.5), start, end, inner, closed),
        }
    }

    /// Whether `path` still is the outline the parameters draw (to a ten-thousandth of its size:
    /// a saved file's numbers come back as they were written, but not always to the last bit).
    pub fn draws(&self, path: &Path) -> bool {
        let mine = self.path();
        let (w, h) = self.size();
        let tol = 1e-4 * (1.0 + w.abs().max(h.abs()));
        let near = |a: Vec2, b: Vec2| a.distance(b) <= tol;
        mine.cmds.len() == path.cmds.len()
            && mine.cmds.iter().zip(&path.cmds).all(|(a, b)| match (*a, *b) {
                (PathCmd::MoveTo(p), PathCmd::MoveTo(q)) | (PathCmd::LineTo(p), PathCmd::LineTo(q)) => near(p, q),
                (PathCmd::QuadTo(c, p), PathCmd::QuadTo(d, q)) => near(c, d) && near(p, q),
                (PathCmd::CubicTo(c1, c2, p), PathCmd::CubicTo(d1, d2, q)) => near(c1, d1) && near(c2, d2) && near(p, q),
                (PathCmd::Close, PathCmd::Close) => true,
                _ => false,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Paint, Rgba, Shape};
    use std::sync::Arc;

    fn rect() -> Primitive {
        Primitive::Rect { w: 120.0, h: 80.0, radii: [10.0, 0.0, -15.0, 4.0] }
    }

    fn shape(p: Primitive) -> Shape {
        Shape { primitive: Some(p), ..Shape::filled(p.path(), Paint::Solid(Rgba::hex(0x336699))) }
    }

    /// A primitive is live while its outline is what it draws: a moved point, or joining the
    /// merged drawing, makes it an ordinary shape without anything clearing the parameters.
    #[test]
    fn live_only_while_the_outline_is_its_own() {
        let sh = shape(rect());
        assert_eq!(sh.live_primitive(), Some(rect()));
        let mut edited = sh.clone();
        let mut path = (*edited.path).clone();
        if let Some(PathCmd::LineTo(p)) = path.cmds.get_mut(1) {
            p.x += 3.0;
        }
        edited.path = Arc::new(path);
        assert_eq!(edited.live_primitive(), None, "an edited outline is no primitive");
        assert_eq!(Shape { merge: true, ..sh.clone() }.live_primitive(), None, "a raw shape is no primitive");
        // Other parameters draw another outline.
        let other = Primitive::Oval { w: 120.0, h: 80.0, start: 0.0, end: 0.0, inner: 0.0, closed: true };
        assert_eq!(Shape { primitive: Some(other), ..sh }.live_primitive(), None);
    }

    /// Saved and opened again, a primitive is still live; a file from before primitives opens
    /// as a shape without one, and what it would have written is unchanged.
    #[test]
    fn round_trips_and_older_files_open() {
        for p in [rect(), Primitive::Oval { w: 33.3, h: 71.7, start: 12.5, end: 301.0, inner: 0.35, closed: true }, Primitive::Oval { w: 10.0, h: 10.0, start: 0.0, end: 90.0, inner: 0.0, closed: false }] {
            let sh = shape(p);
            let json = serde_json::to_string(&sh).expect("writes");
            let back: Shape = serde_json::from_str(&json).expect("reads");
            assert_eq!(back.live_primitive(), Some(p), "{json}");
        }
        let plain = Shape::filled(Path::rect(0.0, 0.0, 4.0, 4.0), Paint::Solid(Rgba::hex(0)));
        let json = serde_json::to_string(&plain).expect("writes");
        assert!(!json.contains("primitive"), "{json}");
        let back: Shape = serde_json::from_str(&json).expect("an older file reads");
        assert_eq!(back.primitive, None);
        // An oval written without its optional numbers is the whole, closed oval.
        let short: Primitive = serde_json::from_str(r#"{"kind":"oval","w":10,"h":6}"#).expect("reads");
        assert_eq!(short, Primitive::Oval { w: 10.0, h: 6.0, start: 0.0, end: 0.0, inner: 0.0, closed: true });
    }

    /// Hostile numbers are held to their ranges, and the outline they draw is finite.
    #[test]
    fn hostile_parameters_are_held() {
        let p = Primitive::Rect { w: f32::INFINITY, h: -40.0, radii: [f32::NAN, 1e30, -1e30, 3.0] }.sanitized();
        assert_eq!(p, Primitive::Rect { w: 0.0, h: 40.0, radii: [0.0; 4] });
        let o = Primitive::Oval { w: 1e30, h: 5.0, start: -90.0, end: f32::NAN, inner: 7.0, closed: true }.sanitized();
        assert_eq!(o, Primitive::Oval { w: MAX_SIDE, h: 5.0, start: 270.0, end: 0.0, inner: MAX_INNER, closed: true });
        for q in [p, o] {
            let b = q.path().bounds();
            assert!(b.min.is_finite() && b.max.is_finite());
        }
        assert!(Primitive::Oval { w: 10.0, h: 10.0, start: 0.0, end: 90.0, inner: 0.0, closed: false }.open());
        assert!(!Primitive::Oval { w: 10.0, h: 10.0, start: 40.0, end: 40.0, inner: 0.0, closed: false }.open(), "a whole oval is closed");
    }
}

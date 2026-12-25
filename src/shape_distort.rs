//! Distort (ADR 0142, P-020): Modify › Transform › Distort puts a frame round the selected
//! shapes and drawing objects, with the Free Transform tool, as in the reference app. Squares
//! are its corners, circles the middles of its sides. Dragging a corner moves it alone; with
//! Shift the corner next to it along the drag moves the other way by as much (a taper);
//! dragging a side's handle moves the side. Each drag is one undo step
//! (`modify.distort_move`). The distortion ends when the selection changes or another tool is
//! chosen, as an envelope does (`shape_envelope::settle`).
//!
//! A gradient or bitmap fill follows only a frame whose opposite sides are parallel; when it
//! had to stay where it was, the status bar says so at the end of the drag.

use crate::app::{App, Drag, Tool};
use crate::pathtools::Xf;
use crate::theme::T;
use anicraft_engine::geom::{Rect, Vec2};
use egui::{Color32, Pos2, Stroke, StrokeKind, vec2};
use serde_json::json;

/// Pick radius for handles, in screen points.
const PICK: f32 = 7.0;
/// Handle size, in screen points.
const HANDLE: f32 = 7.0;

/// The frame's corners, clockwise from the top-left.
pub type Frame = [Vec2; 4];

/// The open distortion's rest rectangle and frame, while the Free Transform tool shows it.
pub fn shown(app: &App) -> Option<(Rect, Frame)> {
    (app.tool == Tool::Transform).then(|| app.s.distortion()).flatten().map(|(_, rest, frame)| (rest, frame))
}

/// Opens a distortion on the selection (Modify › Transform › Distort) and takes the Free
/// Transform tool, which shows its handles.
pub fn open(app: &mut App) {
    if app.run("modify.distort", json!({})).is_some() {
        app.tool = Tool::Transform;
        app.envelope_open = true;
        app.status_ok(tr!("Drag a corner to reshape the selection (Shift tapers it), or a side's handle to move the side."));
    }
}

/// Where handle `i` is: 0 to 3 the corners, 4 to 7 the middles of the top, right, bottom and
/// left sides.
fn handle(frame: &Frame, i: usize) -> Vec2 {
    let at = |k: usize| frame.get(k % 4).copied().unwrap_or(Vec2::ZERO);
    if i < 4 { at(i) } else { at(i).lerp(at(i + 1), 0.5) }
}

/// The handle under screen point `p` (a corner before a side's handle).
fn hit(frame: &Frame, xf: Xf, p: Pos2) -> Option<usize> {
    (0..8).map(|i| (i, xf.to_screen(handle(frame, i)).distance(p))).filter(|(_, d)| *d <= PICK).min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0))).map(|(i, _)| i)
}

/// Whether a drag from `p` grabs a handle (the cursor shows a grab there).
pub fn over_handle(app: &App, xf: Xf, p: Pos2) -> bool {
    shown(app).is_some_and(|(_, frame)| hit(&frame, xf, p).is_some())
}

/// A drag on a handle starts one undo step.
pub fn drag_start(app: &mut App, xf: Xf, press: Pos2) -> Option<Drag> {
    let (_, frame) = shown(app)?;
    let index = hit(&frame, xf, press)?;
    app.s.begin_gesture(tr_noop!("Distort"));
    app.distort_kept = 0;
    Some(Drag::Distort { index, frame, press: xf.to_stage(press) })
}

/// `start` with handle `index` moved by `d`. A corner moves alone, or with `taper` takes the
/// corner next to it along the drag's main direction the opposite way; a side's handle moves
/// both of its corners.
pub fn moved(start: &Frame, index: usize, d: Vec2, taper: bool) -> Frame {
    let mut f = *start;
    let mut shift = |k: usize, by: Vec2| {
        if let (Some(slot), Some(s)) = (f.get_mut(k % 4), start.get(k % 4)) {
            *slot = *s + by;
        }
    };
    if index >= 4 {
        shift(index, d);
        shift(index + 1, d);
    } else if taper {
        // Top-left and top-right share the top side, and so on: across for a level drag, the
        // corner above or below for an upright one.
        let level = d.x.abs() >= d.y.abs();
        let by = if level { Vec2::new(d.x, 0.0) } else { Vec2::new(0.0, d.y) };
        let partner = match (index, level) {
            (0, true) | (2, false) => 1,
            (1, true) | (3, false) => 0,
            (2, true) | (0, false) => 3,
            _ => 2,
        };
        shift(index, by);
        shift(partner, -by);
    } else {
        shift(index, d);
    }
    f
}

pub fn drag_to(app: &mut App, drag: Drag, cur: Vec2, taper: bool) {
    let Drag::Distort { index, frame, press } = drag else { return };
    let corners: Vec<[f32; 2]> = moved(&frame, index, cur - press, taper).iter().map(|p| [p.x, p.y]).collect();
    if let Some(v) = app.run("modify.distort_move", json!({"corners": corners, "tolerance": 0.05})) {
        app.distort_kept = v["fills_kept"].as_u64().unwrap_or(0) as usize;
    }
}

/// The drag's undo step ends; fills that could not follow are named (never a quiet
/// approximation).
pub fn drag_end(app: &mut App) {
    app.s.end_gesture();
    let kept = std::mem::take(&mut app.distort_kept);
    if kept > 0 {
        app.status_ok(trn!(
            "{n} gradient or bitmap fill stayed where it was: a fill follows a distortion only while the frame's opposite sides are parallel. Move it with the Gradient Transform tool.",
            "{n} gradient or bitmap fills stayed where they were: a fill follows a distortion only while the frame's opposite sides are parallel. Move them with the Gradient Transform tool.",
            kept
        ));
    }
}

/// The frame's sides and handles.
pub fn draw_overlay(app: &App, painter: &egui::Painter, xf: Xf, pointer: Option<Pos2>) {
    let Some((_, frame)) = shown(app) else { return };
    let line = Stroke::new(1.5, T.selection);
    let pts: Vec<Pos2> = frame.iter().map(|p| xf.to_screen(*p)).collect();
    painter.add(egui::Shape::closed_line(pts, line));
    let hot = pointer.and_then(|p| hit(&frame, xf, p));
    for i in 0..8 {
        let p = xf.to_screen(handle(&frame, i));
        let fill = if hot == Some(i) { T.selection } else { Color32::WHITE };
        if i < 4 {
            let r = egui::Rect::from_center_size(p, vec2(HANDLE, HANDLE));
            painter.rect_filled(r, 0.0, fill);
            painter.rect_stroke(r, 0.0, Stroke::new(1.0, T.selection), StrokeKind::Middle);
        } else {
            painter.circle(p, HANDLE * 0.45, fill, Stroke::new(1.0, T.selection));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anicraft_engine::Session;
    use anicraft_engine::doc::Document;

    fn frame() -> Frame {
        [Vec2::new(0.0, 0.0), Vec2::new(90.0, 0.0), Vec2::new(90.0, 60.0), Vec2::new(0.0, 60.0)]
    }

    /// A corner moves alone; with Shift its neighbour along the drag mirrors it; a side's
    /// handle moves its two corners and leaves the opposite side.
    #[test]
    fn corners_taper_and_sides_move() {
        let f = frame();
        let d = Vec2::new(10.0, -4.0);
        let alone = moved(&f, 0, d, false);
        assert_eq!(alone[0], f[0] + d);
        assert_eq!(&alone[1..], &f[1..]);
        // A level drag of the top-left corner: the top-right goes the other way, level too.
        let taper = moved(&f, 0, d, true);
        assert_eq!((taper[0], taper[1]), (Vec2::new(10.0, 0.0), Vec2::new(80.0, 0.0)));
        assert_eq!(&taper[2..], &f[2..]);
        // An upright drag of the bottom-right corner pairs it with the top-right.
        let up = moved(&f, 2, Vec2::new(1.0, 12.0), true);
        assert_eq!((up[2], up[1]), (Vec2::new(90.0, 72.0), Vec2::new(90.0, -12.0)));
        // The right side's handle.
        let side = moved(&f, 5, d, false);
        assert_eq!((side[1], side[2]), (f[1] + d, f[2] + d));
        assert_eq!((side[0], side[3]), (f[0], f[3]));
        assert_eq!(moved(&f, 7, Vec2::ZERO, true), f);
    }

    /// The menu command opens the frame with the Free Transform tool; a drag reshapes the
    /// selection in one undo step; a taper of a gradient says the fill stayed.
    #[test]
    fn a_drag_distorts_in_one_step_and_says_when_a_gradient_stayed() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, Session::new(Document::default()), Some(std::path::PathBuf::from("unused.png")));
        app.run("draw.rect", json!({"x": 100, "y": 100, "w": 200, "h": 100, "fill": "#3366cc", "stroke": null, "object": true}));
        app.run("paint.set_fill", json!({"type": "linear", "stops": [{"offset": 0, "color": "#ff0000"}, {"offset": 1, "color": "#0000ff"}]}));
        open(&mut app);
        assert_eq!(app.tool, Tool::Transform);
        let (_, f) = shown(&app).expect("the frame shows");
        let xf = Xf { origin: Pos2::ZERO, zoom: 1.0 };
        assert!(over_handle(&app, xf, Pos2::new(100.0, 100.0)) && over_handle(&app, xf, Pos2::new(200.0, 100.0)) && !over_handle(&app, xf, Pos2::new(150.0, 150.0)));
        let steps = app.s.history_len();
        let drag = drag_start(&mut app, xf, Pos2::new(100.0, 100.0)).expect("on the top-left corner");
        drag_to(&mut app, drag, Vec2::new(120.0, 100.0), true);
        drag_to(&mut app, drag, Vec2::new(140.0, 100.0), true);
        drag_end(&mut app);
        assert_eq!(app.s.history_len(), steps + 1, "one undo step for the drag");
        let (_, now) = shown(&app).expect("still open");
        assert_eq!((now[0], now[1]), (f[0] + Vec2::new(40.0, 0.0), f[1] - Vec2::new(40.0, 0.0)));
        assert!(app.status.as_ref().is_some_and(|s| s.text.contains("stayed")), "{:?}", app.status.as_ref().map(|s| &s.text));
        // Another tool ends it.
        app.tool = Tool::Select;
        crate::shape_envelope::settle(&mut app);
        assert!(!app.envelope_open && app.s.distortion().is_none());
    }
}

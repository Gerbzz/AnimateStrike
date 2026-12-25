//! Rectangle Primitive and Oval Primitive (ADR 0142, P-020; issues #555 and #638): the two
//! tools' options, and the same options in Properties for a primitive that is selected, where
//! they change it after it is drawn (`modify.primitive`, one undo step per edit).

use crate::a11y::Named;
use crate::app::{App, Tool};
use crate::panels::{live, row, row_prose};
use anicraft_engine::doc::ElementId;
use anicraft_engine::doc::primitive::{MAX_INNER, Primitive};
use serde_json::{Value, json};

/// The widest corner radius the tools' fields take before anything is drawn (a drawn
/// rectangle holds each radius to half its shorter side).
const MAX_TOOL_RADIUS: f32 = 500.0;

/// What the primitive tools draw next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Corner radii, clockwise from the top-left; negative turns a corner inwards.
    pub radii: [f32; 4],
    /// One radius for every corner.
    pub linked: bool,
    pub start: f32,
    pub end: f32,
    /// Per cent of the radius.
    pub inner: f32,
    pub closed: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { radii: [0.0; 4], linked: true, start: 0.0, end: 0.0, inner: 0.0, closed: true }
    }
}

impl Options {
    /// The primitive `tool` draws in a box of `w` by `h`.
    pub fn primitive(&self, tool: Tool, w: f32, h: f32) -> Option<Primitive> {
        match tool {
            Tool::RectPrimitive => Some(Primitive::Rect { w, h, radii: self.radii }.sanitized()),
            Tool::OvalPrimitive => Some(Primitive::Oval { w, h, start: self.start, end: self.end, inner: self.inner / 100.0, closed: self.closed }.sanitized()),
            _ => None,
        }
    }

    /// The command and params that draw `tool`'s primitive in the box at `(x, y)`.
    pub fn draw(&self, tool: Tool, x: f32, y: f32, w: f32, h: f32) -> Option<(&'static str, Value)> {
        match tool {
            Tool::RectPrimitive => Some(("draw.rect_primitive", json!({"x": x, "y": y, "w": w, "h": h, "radii": self.radii}))),
            Tool::OvalPrimitive => Some(("draw.oval_primitive", json!({"x": x, "y": y, "w": w, "h": h, "start": self.start, "end": self.end, "inner": self.inner, "close": self.closed}))),
            _ => None,
        }
    }
}

/// The corner radius fields: one for all four while linked, else one each, laid out as the
/// corners are. Returns whether a radius changed.
fn radii_rows(ui: &mut egui::Ui, radii: &mut [f32; 4], linked: &mut bool, most: f32) -> bool {
    let mut changed = false;
    let field = |ui: &mut egui::Ui, v: &mut f32, name: &str| ui.add(egui::DragValue::new(v).range(-most..=most).speed(0.25).max_decimals(1).suffix(" px")).named(name).on_hover_text(tr!("A negative radius turns the corner inwards.")).changed();
    if *linked {
        row(ui, tr!("Corner radius"), |ui| {
            let mut all = radii[0];
            if field(ui, &mut all, tr!("Corner radius")) {
                *radii = [all; 4];
                changed = true;
            }
        });
    } else {
        row(ui, tr!("Top corners"), |ui| {
            changed |= field(ui, &mut radii[0], tr!("Top-left corner radius"));
            changed |= field(ui, &mut radii[1], tr!("Top-right corner radius"));
        });
        row(ui, tr!("Bottom corners"), |ui| {
            changed |= field(ui, &mut radii[3], tr!("Bottom-left corner radius"));
            changed |= field(ui, &mut radii[2], tr!("Bottom-right corner radius"));
        });
    }
    row_prose(ui, "", |ui| {
        if crate::theme::checkbox(ui, linked, tr!("One radius for all corners")).on_hover_text(tr!("Off: each corner has a radius of its own.")).changed() && *linked {
            // Linking takes the top-left corner's radius for all four.
            let all = [radii[0]; 4];
            changed |= *radii != all;
            *radii = all;
        }
    });
    changed
}

/// The oval's fields. Returns whether one changed.
fn oval_rows(ui: &mut egui::Ui, start: &mut f32, end: &mut f32, inner: &mut f32, closed: &mut bool) -> bool {
    let mut changed = false;
    let angle = |ui: &mut egui::Ui, v: &mut f32, name: &str| ui.add(egui::DragValue::new(v).range(0.0..=360.0).speed(1.0).max_decimals(1).suffix("°")).named(name).on_hover_text(tr!("Clockwise from three o'clock. Equal start and end angles draw the whole oval.")).changed();
    row(ui, tr!("Start angle"), |ui| changed |= angle(ui, start, tr!("Start angle")));
    row(ui, tr!("End angle"), |ui| changed |= angle(ui, end, tr!("End angle")));
    row(ui, tr!("Inner radius"), |ui| {
        changed |= ui
            .add(egui::DragValue::new(inner).range(0.0..=MAX_INNER * 100.0).speed(0.5).max_decimals(0).suffix(" %"))
            .named(tr!("Inner radius"))
            .on_hover_text(tr!("The hole in the middle, as a share of the oval's radius."))
            .changed();
    });
    row_prose(ui, "", |ui| {
        changed |= crate::theme::checkbox(ui, closed, tr!("Close path")).on_hover_text(tr!("On: a part of the oval is closed through its centre and filled. Off: it is an open arc, a line with no fill.")).changed();
    });
    changed
}

/// The options of the primitive tool in hand: what the next one is drawn with.
pub fn tool_rows(app: &mut App, ui: &mut egui::Ui) {
    let o = &mut app.primitives;
    match app.tool {
        Tool::RectPrimitive => {
            radii_rows(ui, &mut o.radii, &mut o.linked, MAX_TOOL_RADIUS);
        }
        Tool::OvalPrimitive => {
            oval_rows(ui, &mut o.start, &mut o.end, &mut o.inner, &mut o.closed);
        }
        _ => return,
    }
    if ui.button(tr!("Reset")).on_hover_text(tr!("Square corners; a whole, closed oval with no hole.")).clicked() {
        *o = Options { linked: o.linked, ..Options::default() };
    }
    ui.label(crate::theme::text(crate::theme::Type::Caption, tr!("A primitive is always a drawing object. Its options stay editable here after it is drawn, until its outline is reshaped by hand.")));
}

/// The section's title for a selected primitive.
pub fn title(p: &Primitive) -> &'static str {
    match p {
        Primitive::Rect { .. } => tr_noop!("Rectangle options"),
        Primitive::Oval { .. } => tr_noop!("Oval options"),
    }
}

/// The options of the selected primitive `id`: an edit draws it again from them.
pub fn selected_rows(app: &mut App, ui: &mut egui::Ui, id: ElementId, p: Primitive) {
    let label = tr_noop!("Primitive Options");
    match p {
        Primitive::Rect { w, h, radii } => {
            let mut now = radii;
            // Corners that differ are shown each on its own, whatever the tool's setting.
            let even = radii.iter().all(|r| (*r - radii[0]).abs() < 1e-4);
            let mut linked = app.primitives.linked && even;
            let was_linked = linked;
            let changed = radii_rows(ui, &mut now, &mut linked, w.min(h) * 0.5);
            if linked != was_linked {
                app.primitives.linked = linked;
            }
            if changed {
                live(app, label, "modify.primitive", json!({"id": id.0, "radii": now}));
            }
            if ui.button(tr!("Reset")).on_hover_text(tr!("Square corners.")).clicked() {
                app.run("modify.primitive", json!({"id": id.0, "radius": 0}));
            }
        }
        Primitive::Oval { start, end, inner, closed, .. } => {
            let (mut s, mut e, mut i, mut c) = (start, end, inner * 100.0, closed);
            if oval_rows(ui, &mut s, &mut e, &mut i, &mut c) {
                live(app, label, "modify.primitive", json!({"id": id.0, "start": s, "end": e, "inner": i, "close": c}));
            }
            if ui.button(tr!("Reset")).on_hover_text(tr!("A whole, closed oval with no hole.")).clicked() {
                app.run("modify.primitive", json!({"id": id.0, "start": 0, "end": 0, "inner": 0, "close": true}));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anicraft_engine::Session;
    use anicraft_engine::doc::{Document, ElementKind};

    /// The tools draw what their options say, as primitives, and the selected one offers its
    /// options back.
    #[test]
    fn the_tools_draw_primitives_with_their_options() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, Session::new(Document::default()), Some(std::path::PathBuf::from("unused.png")));
        app.primitives.radii = [12.0, 0.0, -8.0, 0.0];
        app.primitives.inner = 40.0;
        app.primitives.end = 270.0;
        for tool in [Tool::RectPrimitive, Tool::OvalPrimitive] {
            let (id, p) = app.primitives.draw(tool, 50.0, 60.0, 200.0, 100.0).expect("a primitive tool");
            // A drawing tool leaves nothing selected: find what it drew by its id.
            let drawn = app.draw(id, p).and_then(|v| v["element"].as_u64()).expect("drawn");
            assert!(app.s.selection.is_empty());
            let live = app.s.visible_elements().iter().find(|e| e.id.0 == drawn).and_then(|e| match &e.kind {
                ElementKind::Shape(sh) => sh.live_primitive(),
                _ => None,
            });
            assert_eq!(live, app.primitives.primitive(tool, 200.0, 100.0), "{tool:?}");
            assert!(live.is_some());
        }
        assert!(app.primitives.draw(Tool::Rect, 0.0, 0.0, 1.0, 1.0).is_none());
    }
}

//! The Lasso tool's modes (ADR 0142, P-018), as the reference app groups them: the freehand
//! loop (issue #515), Polygon (straight sides between clicked corners, #531) and the Magic Wand
//! (a click on an area of colour in a bitmap that has been broken apart, #538).
//!
//! Polygon sends its corners to the Lasso's own command (`raw.select_area`); the wand runs
//! `raw.select_wand`. Shift adds to the selection in every mode.
//!
//! The two Fill modes (#930) take the same loops but fill what they enclose, with
//! `paint.lasso_fill`, in the Brush's paint mode; they select nothing.

use crate::a11y::Named;
use crate::app::{App, Drag, Tool};
use crate::icons::Icon;
use crate::pathtools::Xf;
use crate::theme::T;
use anicraft_doc::{ElementId, LayerId};
use anicraft_engine::cmds_brush::PaintMode;
use anicraft_engine::cmds_wand::{DEFAULT_THRESHOLD, MAX_THRESHOLD, Smoothing};
use anicraft_engine::editing::Opened;
use anicraft_engine::geom::Vec2;
use egui::{Key, Modifiers, Pos2, Stroke};
use serde_json::{Value, json};

/// The most corners a polygon takes (the Lasso's limit for a loop).
const MAX_CORNERS: usize = 10_000;
/// How near the first corner, in screen points, a click closes the polygon.
const CLOSE: f32 = 7.0;

/// How the Lasso makes its selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Freehand,
    Polygon,
    Wand,
    /// Lasso Fill: a freehand loop fills the area it encloses on release (#930).
    Fill,
    /// Polygon Fill: straight sides between clicked corners fill the area on close (#930).
    FillPolygon,
}

impl Mode {
    pub const ALL: [Mode; 5] = [Mode::Freehand, Mode::Polygon, Mode::Wand, Mode::Fill, Mode::FillPolygon];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Freehand => tr_noop!("Lasso"),
            Mode::Polygon => tr_noop!("Polygon"),
            Mode::Wand => tr_noop!("Magic Wand"),
            Mode::Fill => tr_noop!("Lasso Fill"),
            Mode::FillPolygon => tr_noop!("Polygon Fill"),
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Mode::Freehand => tr_noop!("Drag a freehand loop round what to select."),
            Mode::Polygon => tr_noop!("Click to place each corner of a straight-sided area. Double-click, press Enter or click the first corner to close it; Backspace takes the last corner back, Esc cancels."),
            Mode::Wand => tr_noop!("Click an area of colour in a bitmap that has been broken apart (Modify › Break Apart) to select it."),
            Mode::Fill => tr_noop!("Drag a freehand loop round an area: when you let go, the area fills with the current colour, in the Brush's paint mode."),
            Mode::FillPolygon => tr_noop!("Click to place each corner of a straight-sided area. Double-click, press Enter or click the first corner to close it and fill it with the current colour; Backspace takes the last corner back, Esc cancels."),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Mode::Freehand => Icon::Lasso,
            Mode::Polygon => Icon::PolygonLasso,
            Mode::Wand => Icon::MagicWand,
            Mode::Fill => Icon::LassoFill,
            Mode::FillPolygon => Icon::PolygonLassoFill,
        }
    }

    /// Whether a drag draws the loop (Lasso and Lasso Fill).
    pub fn freehand(self) -> bool {
        matches!(self, Mode::Freehand | Mode::Fill)
    }

    /// Whether the loop is placed by clicking corners (Polygon and Polygon Fill).
    pub fn polygon(self) -> bool {
        matches!(self, Mode::Polygon | Mode::FillPolygon)
    }

    /// Whether the loop fills the area it encloses instead of selecting what is in it.
    pub fn fills(self) -> bool {
        matches!(self, Mode::Fill | Mode::FillPolygon)
    }
}

/// The Magic Wand's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wand {
    pub threshold: u32,
    pub smoothing: Smoothing,
}

impl Default for Wand {
    fn default() -> Self {
        Wand { threshold: DEFAULT_THRESHOLD, smoothing: Smoothing::default() }
    }
}

pub fn smoothing_label(s: Smoothing) -> &'static str {
    match s {
        Smoothing::Pixels => tr_noop!("Pixels"),
        Smoothing::Rough => tr_noop!("Rough"),
        Smoothing::Normal => tr_noop!("Normal"),
        Smoothing::Smooth => tr_noop!("Smooth"),
    }
}

/// The Lasso's options in Properties: the fill swatch, Lock Fill, its mode and, for the wand,
/// threshold and smoothing. The swatch is the Tools panel's Fill, the same state, and is enabled
/// in every mode: the artist picks the colour before choosing a Fill mode. The swatch and Lock
/// Fill sit above the modes, so switching mode moves nothing.
pub fn props(app: &mut App, ui: &mut egui::Ui) {
    let mut st = app.s.style.clone();
    let bitmaps = crate::colour_panel::bitmaps(app);
    let mut set = None;
    crate::panels::row(ui, tr!("Fill"), |ui| set = crate::panels::fill_swatch(ui, &mut st, &bitmaps, false));
    app.s.style = st;
    // A type, stops or bitmap: the same command the Tools panel's Fill runs.
    if let Some(edit) = set {
        crate::colour_panel::apply_set(app, &edit, false);
    }
    // Lock Fill is the Paint Bucket's and the Brush's flag, shown in every mode so the layout holds.
    let mut lock = app.s.style.lock_fill;
    crate::panels::row_prose(ui, tr!("Lock fill"), |ui| {
        if crate::theme::checkbox(ui, &mut lock, "").named(tr!("Lock fill")).on_hover_text(tr!("On: a gradient or bitmap is poured where it lies on the stage, so it runs on across shapes. Off: each shape gets it fitted to its own bounds.")).changed() {
            app.run("paint.lock_fill", json!({"on": lock}));
        }
    });
    crate::panels::row_prose(ui, tr!("Mode"), |ui| {
        let side = ui.spacing().interact_size.y;
        for m in Mode::ALL {
            let (r, _) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
            let name = crate::i18n::t(m.label());
            let resp = crate::dock_ui::icon_button(ui, r, egui::Id::unique(("lasso_mode", m.label())), m.icon(), name, Some(app.lasso_mode == m)).on_hover_text(crate::i18n::t(m.hint()));
            if resp.clicked() && app.lasso_mode != m {
                if app.drag != Drag::Lasso {
                    cancel_polygon(app);
                }
                app.lasso_mode = m;
            }
        }
    });
    if app.lasso_mode == Mode::Wand {
        crate::panels::row(ui, tr!("Threshold"), |ui| {
            ui.add(egui::DragValue::new(&mut app.wand.threshold).range(0..=MAX_THRESHOLD).speed(0.25))
                .named(tr!("Threshold"))
                .on_hover_text(tr!("How far a pixel's colour may be from the clicked pixel's and still be selected with it: 0 takes only the same colour, 200 nearly any."));
        });
        crate::panels::row_prose(ui, tr!("Smoothing"), |ui| {
            egui::ComboBox::from_id_salt("wand_smoothing")
                .width(crate::theme::fit(ui, 120.0))
                .selected_text(crate::i18n::t(smoothing_label(app.wand.smoothing)))
                .show_ui(ui, |ui| {
                    for s in Smoothing::ALL {
                        ui.selectable_value(&mut app.wand.smoothing, s, crate::i18n::t(smoothing_label(s)));
                    }
                })
                .response
                .named(tr!("Smoothing"))
                .on_hover_text(tr!("How closely the selection's edge follows the pixels: Pixels follows every one, Smooth evens out stair steps."));
        });
    }
    ui.label(crate::theme::text(crate::theme::Type::Caption, crate::i18n::t(app.lasso_mode.hint())));
}

/// Says what a lasso or wand selection could not do as asked (rule 15: never a quiet fallback).
pub fn report(app: &mut App, v: &Value) {
    let whole = v["whole"].as_u64().unwrap_or(0);
    if whole > 0 {
        app.status_err(trn!(
            "{n} shape was too complex to cut along the selection, so all of it is selected.",
            "{n} shapes were too complex to cut along the selection, so all of each is selected.",
            whole
        ));
    }
}

/// One edit level the corners were placed in: the symbol or group open there, the instance it
/// was opened from, and the frame.
type PolygonEditingLevel = (Opened, Option<(LayerId, ElementId)>, u32);

/// The mode and coordinate space in which the pending corners were placed.
pub(crate) struct PolygonTarget {
    mode: Mode,
    scene: usize,
    layer: LayerId,
    frame: u32,
    revision: u64,
    editing: Vec<PolygonEditingLevel>,
}

impl PolygonTarget {
    fn capture(app: &App) -> Self {
        Self {
            mode: app.lasso_mode,
            scene: app.s.scene,
            layer: app.s.layer,
            frame: app.s.frame,
            revision: app.s.revision,
            editing: app.s.editing.iter().map(|level| (level.open, level.instance, level.frame)).collect(),
        }
    }

    fn matches(&self, app: &App) -> bool {
        self.mode == app.lasso_mode
            && self.scene == app.s.scene
            && self.layer == app.s.layer
            && self.frame == app.s.frame
            && self.revision == app.s.revision
            && self.editing.iter().copied().eq(app.s.editing.iter().map(|level| (level.open, level.instance, level.frame)))
    }
}

fn cancel_polygon(app: &mut App) {
    app.lasso.clear();
    app.lasso_target = None;
}

/// A click with the Lasso: nothing selected (freehand), a corner (Polygon) or the wand.
pub fn click(app: &mut App, at: Vec2, xf: Xf, shift: bool, multi: bool) {
    match app.lasso_mode {
        Mode::Freehand => {
            if multi && !shift {
                app.onion_ui.sel.clear();
            }
            app.run("raw.select_area", json!({"points": [], "add": shift}));
        }
        // A loop fills or selects on release, so a click alone encloses nothing.
        Mode::Fill => {}
        Mode::Polygon | Mode::FillPolygon => {
            if !placing(app) {
                cancel_polygon(app);
                app.lasso_target = Some(PolygonTarget::capture(app));
            }
            let near = |a: Vec2, b: Vec2| xf.to_screen(a).distance(xf.to_screen(b));
            // On the first corner again: closed.
            if app.lasso.len() >= 3 && app.lasso.first().is_some_and(|f| near(*f, at) <= CLOSE) {
                close_polygon(app, shift, multi);
                return;
            }
            // A double-click's second click lands on the corner the first one made.
            if app.lasso.last().is_none_or(|l| near(*l, at) > 2.0) && app.lasso.len() < MAX_CORNERS {
                app.lasso.push(at);
            }
        }
        Mode::Wand => {
            if multi && !shift {
                app.onion_ui.sel.clear();
            }
            let asked = app.wand.smoothing.tolerance();
            let p = json!({"x": at.x, "y": at.y, "threshold": app.wand.threshold, "smoothing": app.wand.smoothing.key(), "add": shift});
            if let Some(v) = app.run("raw.select_wand", p) {
                let pixels = v["pixels"].as_u64().unwrap_or(0);
                let used = v["edge_tolerance"].as_f64().unwrap_or(0.0) as f32;
                if v["whole"].as_u64().unwrap_or(0) > 0 {
                    report(app, &v);
                } else if pixels > 0 && used > asked + 1e-3 {
                    app.status_ok(tr!("Magic Wand: the area's edge is very detailed, so it was evened out to within {px} bitmap pixels to select it.", px = used));
                } else if pixels > 0 {
                    app.status_ok(trn!("Magic Wand: an area of {n} pixel selected.", "Magic Wand: an area of {n} pixels selected.", pixels));
                }
            }
        }
    }
}

/// Closes the polygon in progress and selects what is inside it, or fills it.
pub fn close_polygon(app: &mut App, shift: bool, multi: bool) {
    if app.drag != Drag::None {
        return;
    }
    if !placing(app) {
        cancel_polygon(app);
        return;
    }
    let pts = std::mem::take(&mut app.lasso);
    app.lasso_target = None;
    if pts.len() < 3 {
        return;
    }
    let points: Vec<[f32; 2]> = pts.iter().map(|p| [p.x, p.y]).collect();
    finish(app, points, shift, multi);
}

/// A loop the Lasso drew, closed: in a select mode it selects what it encloses (`raw.select_area`);
/// in a Fill mode it fills the area it encloses (`paint.lasso_fill`).
pub fn finish(app: &mut App, points: Vec<[f32; 2]>, shift: bool, multi: bool) {
    if app.lasso_mode.fills() {
        fill(app, points);
        return;
    }
    if multi {
        app.onion_ui.sel.clear();
    }
    if let Some(v) = app.run("raw.select_area", json!({"points": points, "add": shift})) {
        report(app, &v);
    }
}

/// Lasso Fill: the loop's area takes the fill swatch's colour, placed in the Brush's paint mode
/// (so Paint Selection clips it to the selected fills, as it clips a stroke). Says so when that
/// mode leaves nothing to fill (rule 15: never a quiet no-op).
fn fill(app: &mut App, points: Vec<[f32; 2]>) {
    // The swatch is None: nothing is poured, and the status says why (rule 15). The engine
    // refuses the same for the automation interface.
    if !app.s.style.use_fill {
        app.status_err(no_fill_text());
        return;
    }
    let mode = app.brush.mode;
    let Some(v) = app.run("paint.lasso_fill", json!({"points": points, "mode": mode.key()})) else { return };
    // A fill that paints resolves an earlier No fill refusal: its message must not outlive that.
    if app.status.as_ref().is_some_and(|s| s.error && s.text == no_fill_text()) {
        app.status = None;
    }
    if v["painted"].as_bool() == Some(false) {
        app.status_ok(match mode {
            PaintMode::Selection => tr!("Nothing filled: Paint Selection fills only inside the selected fills. Select them with the Selection tool first."),
            PaintMode::Inside => tr!("Nothing filled: Paint Inside fills only inside the fill where the loop starts."),
            _ => tr!("Nothing filled: the loop doesn't enclose an area to fill."),
        });
    }
}

/// The refusal when the Fill swatch is None: nothing is poured.
fn no_fill_text() -> &'static str {
    tr!("Nothing filled: the Fill swatch is set to No fill. Pick a colour in the Fill swatch, then fill again.")
}

/// Whether a polygon is being placed.
pub fn placing(app: &App) -> bool {
    app.tool == Tool::Lasso
        && app.lasso_mode.polygon()
        && app.drag == Drag::None
        && !app.lasso.is_empty()
        && app.lasso_target.as_ref().is_some_and(|target| target.matches(app))
}

/// A double-click closes a polygon, as Enter does: its second click placed no corner.
pub fn double_click(app: &mut App, shift: bool, multi: bool) {
    if app.lasso_mode.polygon() {
        close_polygon(app, shift, multi);
    }
}

/// The keys of a polygon in progress: Enter closes it, Backspace takes the last corner back,
/// Esc cancels.
pub fn keys(app: &mut App, ui: &egui::Ui, shift: bool, multi: bool) {
    if !placing(app) {
        return;
    }
    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        cancel_polygon(app);
    } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace)) {
        app.lasso.pop();
    } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::SHIFT, Key::Enter)) {
        close_polygon(app, shift, multi);
    }
}

/// Drop corners from a different operation or edit target, but leave an active freehand drag.
pub fn upkeep(app: &mut App) {
    if app.drag != Drag::Lasso
        && (app.tool != Tool::Lasso
            || app.lasso.is_empty()
            || !app.lasso_target.as_ref().is_some_and(|target| target.matches(app)))
    {
        cancel_polygon(app);
    }
}

/// The polygon so far: its sides, a line to the pointer, the closing side, and its corners (the
/// first one larger: clicking it closes).
pub fn draw_overlay(app: &App, painter: &egui::Painter, xf: Xf, pointer: Option<Pos2>) {
    if !placing(app) {
        return;
    }
    let line = Stroke::new(1.5, T.selection);
    let mut pts: Vec<Pos2> = app.lasso.iter().map(|p| xf.to_screen(*p)).collect();
    let corners = pts.len();
    if let Some(p) = pointer {
        pts.push(p);
    }
    if let (Some(&first), Some(&last)) = (pts.first(), pts.last())
        && pts.len() >= 3
    {
        painter.add(egui::Shape::dashed_line(&[last, first], Stroke::new(1.0, T.selection.gamma_multiply(0.65)), 4.0, 3.0));
    }
    let closing = corners >= 3 && pointer.zip(pts.first()).is_some_and(|(p, f)| p.distance(*f) <= CLOSE);
    for (i, p) in pts.iter().take(corners).enumerate() {
        let r = if i == 0 { if closing { 5.0 } else { 3.5 } } else { 2.5 };
        painter.circle(*p, r, if i == 0 && closing { T.selection } else { egui::Color32::WHITE }, Stroke::new(1.0, T.selection));
    }
    painter.add(egui::Shape::line(pts, line));
}

#[cfg(test)]
mod tests {
    use super::*;
    use anicraft_engine::Session;
    use anicraft_engine::doc::Document;

    fn app() -> App {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, Session::new(Document::default()), Some(std::path::PathBuf::from("unused.png")));
        app.run("draw.rect", json!({"x": 100, "y": 100, "w": 200, "h": 100, "fill": "#3366cc", "stroke": null, "object": false}));
        app.run("edit.deselect", json!({}));
        app.tool = Tool::Lasso;
        app
    }

    const XF: Xf = Xf { origin: Pos2::ZERO, zoom: 1.0 };

    /// Clicks place corners; a click on the first corner closes the polygon and cuts the raw
    /// shape along its straight sides; a double-click's second click adds no corner.
    #[test]
    fn polygon_clicks_select_a_straight_sided_area() {
        let mut app = app();
        app.lasso_mode = Mode::Polygon;
        for (x, y) in [(90.0, 90.0), (200.0, 90.0), (200.0, 90.5), (200.0, 210.0), (90.0, 210.0)] {
            click(&mut app, Vec2::new(x, y), XF, false, false);
        }
        assert_eq!(app.lasso.len(), 4, "the click half a pixel from the last corner is the same corner");
        assert!(placing(&app) && app.s.selection.is_empty());
        click(&mut app, Vec2::new(92.0, 91.0), XF, false, false);
        assert!(app.lasso.is_empty() && !placing(&app), "closed on the first corner");
        let b = app.s.selection_bounds();
        assert!((b.min.x - 100.0).abs() < 0.01 && (b.max.x - 200.0).abs() < 0.01, "the left half is selected: {b:?}");
        // Two corners are no area: closing them selects nothing and keeps no corners.
        click(&mut app, Vec2::new(0.0, 0.0), XF, false, false);
        click(&mut app, Vec2::new(50.0, 0.0), XF, false, false);
        close_polygon(&mut app, false, false);
        assert!(app.lasso.is_empty());
        // Another mode drops corners in progress.
        click(&mut app, Vec2::new(0.0, 0.0), XF, false, false);
        app.lasso_mode = Mode::Wand;
        upkeep(&mut app);
        assert!(app.lasso.is_empty());
    }

    /// The wand's click reaches the engine with the options set, and a click on a plain shape
    /// says what the wand is for instead of selecting.
    #[test]
    fn the_wand_says_what_it_needs() {
        let mut app = app();
        app.lasso_mode = Mode::Wand;
        click(&mut app, Vec2::new(150.0, 150.0), XF, false, false);
        assert!(app.s.selection.is_empty());
        assert!(app.status.as_ref().is_some_and(|s| s.text.contains("bitmap")), "{:?}", app.status.as_ref().map(|s| &s.text));
    }

    /// Polygon Fill closes on its first corner and fills the loop it made, as one new area on
    /// empty stage, and selects nothing.
    #[test]
    fn polygon_fill_fills_the_area_it_closes() {
        let mut app = app();
        app.lasso_mode = Mode::FillPolygon;
        let before = app.s.visible_elements().len();
        for (x, y) in [(400.0, 300.0), (500.0, 300.0), (500.0, 360.0), (400.0, 360.0)] {
            click(&mut app, Vec2::new(x, y), XF, false, false);
        }
        click(&mut app, Vec2::new(401.0, 301.0), XF, false, false);
        assert!(app.lasso.is_empty() && !placing(&app), "closed on the first corner");
        assert_eq!(app.s.visible_elements().len(), before + 1, "the loop filled one new area");
        assert!(app.s.selection.is_empty(), "a fill selects nothing");
    }

    /// A double-click closes a polygon and fills it: its second click placed no corner, and the
    /// double-click then closes the loop as Enter does.
    #[test]
    fn double_click_closes_a_polygon_and_fills_it() {
        let mut app = app();
        app.lasso_mode = Mode::FillPolygon;
        let before = app.s.visible_elements().len();
        for (x, y) in [(400.0, 300.0), (500.0, 300.0), (500.0, 360.0), (400.0, 360.0), (400.0, 360.0)] {
            click(&mut app, Vec2::new(x, y), XF, false, false);
        }
        assert!(placing(&app), "the double-click's second click placed no corner, so the polygon is still open");
        double_click(&mut app, false, false);
        assert!(app.lasso.is_empty() && !placing(&app), "the double-click closed the polygon");
        assert_eq!(app.s.visible_elements().len(), before + 1, "the loop filled one new area");
    }

    #[test]
    fn switching_to_polygon_fill_does_not_paint_pending_selection_corners() {
        let mut app = app();
        app.lasso_mode = Mode::Polygon;
        let revision = app.s.revision;
        for (x, y) in [(400.0, 300.0), (500.0, 300.0), (500.0, 360.0)] {
            click(&mut app, Vec2::new(x, y), XF, false, false);
        }
        assert!(placing(&app));
        app.lasso_mode = Mode::FillPolygon;
        close_polygon(&mut app, false, false);
        assert!(app.lasso.is_empty());
        assert_eq!(app.s.revision, revision);
    }

    #[test]
    fn switching_frames_does_not_paint_pending_polygon_corners() {
        let mut app = app();
        app.lasso_mode = Mode::FillPolygon;
        let revision = app.s.revision;
        for (x, y) in [(400.0, 300.0), (500.0, 300.0), (500.0, 360.0)] {
            click(&mut app, Vec2::new(x, y), XF, false, false);
        }
        assert!(placing(&app));
        app.s.frame += 1;
        close_polygon(&mut app, false, false);
        assert!(app.lasso.is_empty());
        assert_eq!(app.s.revision, revision);
    }

    /// The Fill modes take freehand loops or corners and fill; the select modes don't.
    #[test]
    fn fill_modes_are_freehand_or_polygon_and_fill() {
        assert!(Mode::Fill.freehand() && Mode::Fill.fills() && !Mode::Fill.polygon());
        assert!(Mode::FillPolygon.polygon() && Mode::FillPolygon.fills() && !Mode::FillPolygon.freehand());
        assert!(!Mode::Freehand.fills() && !Mode::Polygon.fills());
    }

    /// With the Fill swatch set to No fill, a closed Polygon Fill paints nothing and says so; the
    /// swatch's colour is not poured in its place.
    #[test]
    fn a_fill_mode_with_no_fill_paints_nothing_and_says_so() {
        let mut app = app();
        app.lasso_mode = Mode::FillPolygon;
        app.s.style.use_fill = false;
        let before = app.s.visible_elements().len();
        let revision = app.s.revision;
        for (x, y) in [(400.0, 300.0), (500.0, 300.0), (500.0, 360.0), (400.0, 360.0)] {
            click(&mut app, Vec2::new(x, y), XF, false, false);
        }
        click(&mut app, Vec2::new(401.0, 301.0), XF, false, false);
        assert_eq!(app.s.visible_elements().len(), before, "nothing was filled");
        assert_eq!(app.s.revision, revision, "no edit was made");
        assert!(app.status.as_ref().is_some_and(|s| s.error && s.text.contains("No fill")), "{:?}", app.status.as_ref().map(|s| &s.text));
    }

    /// Closes a Polygon Fill loop round the square (400, 300)..(500, 360).
    fn close_fill_square(app: &mut App) {
        for (x, y) in [(400.0, 300.0), (500.0, 300.0), (500.0, 360.0), (400.0, 360.0)] {
            click(app, Vec2::new(x, y), XF, false, false);
        }
        click(app, Vec2::new(401.0, 301.0), XF, false, false);
    }

    /// The No fill refusal does not outlive the retry: once the swatch is on again and a fill
    /// paints, the status no longer says nothing was filled.
    #[test]
    fn a_refusal_is_cleared_by_the_next_fill_that_paints() {
        let mut app = app();
        app.lasso_mode = Mode::FillPolygon;
        app.s.style.use_fill = false;
        close_fill_square(&mut app);
        assert!(app.status.as_ref().is_some_and(|s| s.error), "the refusal is shown");

        app.s.style.use_fill = true;
        let before = app.s.visible_elements().len();
        close_fill_square(&mut app);
        assert!(app.s.visible_elements().len() > before, "the retry paints");
        assert!(!app.status.as_ref().is_some_and(|s| s.error), "{:?}", app.status.as_ref().map(|s| &s.text));
    }

    /// The Lasso options' accessibility tree: the Fill swatch says No fill as its value, Lock
    /// fill is a checkbox, both Fill modes are named buttons with the current one selected, and
    /// Tab reaches the swatch (its focus ring is drawn from that focus).
    #[test]
    fn lasso_options_expose_no_fill_lock_and_modes_to_assistive_technology() {
        use egui::accesskit::Role;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = app();
        app.lasso_mode = Mode::FillPolygon;
        app.s.style.use_fill = false;
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(360.0, 480.0))), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| props(app, ui));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.expect("the accessibility tree")
        };
        let tree = frame(&mut app, Vec::new());
        let node = |label: &str| tree.nodes.iter().find(|(_, n)| n.label() == Some(label)).unwrap_or_else(|| panic!("no node named {label}: {:?}", tree.nodes.iter().filter_map(|(_, n)| n.label()).collect::<Vec<_>>()));
        let (swatch_id, swatch) = node("Fill colour");
        assert_eq!(swatch.role(), Role::ColorWell);
        assert_eq!(swatch.value(), Some("No fill"));
        assert_eq!(node("Lock fill").1.role(), Role::CheckBox);
        assert_eq!(node("Lasso Fill").1.role(), Role::Button);
        let (_, polygon_fill) = node("Polygon Fill");
        assert_eq!(polygon_fill.role(), Role::Button);
        assert_eq!(polygon_fill.toggled(), Some(egui::accesskit::Toggled::True), "the current mode is selected");
        assert_eq!(node("Lasso Fill").1.toggled(), Some(egui::accesskit::Toggled::False));
        let swatch_id = *swatch_id;
        // Tab from no focus lands on the first control, the Fill swatch.
        let tab = egui::Event::Key { key: egui::Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        let tree = frame(&mut app, vec![tab]);
        let tree = if tree.focus == swatch_id { tree } else { frame(&mut app, Vec::new()) };
        assert_eq!(tree.focus, swatch_id, "Tab focuses the Fill swatch");
    }
}

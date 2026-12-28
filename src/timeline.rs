//! Timeline panel: transport, layer list and a virtualised frame grid.

use crate::app::App;
use crate::icons::{self, Icon};
use crate::menus;
use crate::theme::{SQUARE, T, TARGET, Type, color, font, text, to_color32, with_type};
use anicraft_engine::doc::{Layer, LayerId, LayerKind, TweenKind};
use crate::a11y::{self, Named};
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Role, pos2, vec2};
use serde_json::json;
use std::sync::Arc;

/// The narrowest the layer column goes, and the least room kept for frames beside it.
const MIN_LAYER_W: f32 = *crate::prefs::LAYER_W_RANGE.start();
const MIN_FRAMES_W: f32 = 40.0;
/// Rows are click targets (≥ `theme::TARGET`).
const ROW_H: f32 = TARGET;
const RULER_H: f32 = 24.0;
/// Frame cell width at 100 % zoom, and the zoom range (Ctrl+wheel over the frames, or the
/// slider in the timeline header).
pub const CELL_DEFAULT: f32 = 12.0;
pub const CELL_RANGE: std::ops::RangeInclusive<f32> = 3.0..=48.0;
/// Width of the playhead's number flag (wider only for long frame numbers).
const HEAD_W: f32 = 22.0;

/// Room before frame 1: what the playhead's flag needs when centred on frame 1, plus `extra`
/// points. Fixed on screen: it shrinks to a hairline once frames are wider than the flag, and
/// never grows with the zoom.
fn start_pad(cell_w: f32, extra: f32) -> f32 {
    (HEAD_W * 0.5 - cell_w * 0.5).max(0.0) + 1.0 + extra
}

/// The pixel column through the middle of a frame whose cell starts at `cell_left`: ruler
/// ticks, their numbers and the playhead line all use it, so they always line up.
fn frame_center(cell_left: f32, cell_w: f32) -> f32 {
    (cell_left + cell_w * 0.5).round() + 0.5
}

/// Where the playhead goes when the ruler is clicked or dragged: the pointed-to frame,
/// stopped at the last frame that has material (#352), so the playhead never leaves the
/// edited timeline. Cell clicks, keys and `timeline.goto` keep their own behaviour.
fn playhead_target(frame: u32, frames: u32) -> u32 {
    frame.min(frames.saturating_sub(1))
}

const FOOTER_H: f32 = 38.0;
/// The bottom bar's frame zoom and Frame View at its right end: the 56 pt slider, its field, the
/// menu button and spacing.
const ZOOM_W: f32 = 168.0;
/// Frame View › Short (ADR 0061): row height (points). Layers 200 % and 300 % tall are that
/// many short rows.
const SHORT_ROW_H: f32 = 20.0;
/// Frame View's frame widths, Tiny to Large, as frame cell widths (the zoom slider sets any
/// width in between).
pub const FRAME_WIDTHS: [(&str, f32); 5] = [(tr_noop!("Tiny"), 4.0), (tr_noop!("Small"), 8.0), (tr_noop!("Normal"), CELL_DEFAULT), (tr_noop!("Medium"), 18.0), (tr_noop!("Large"), 28.0)];

/// A normal row's height: full, or Frame View › Short.
pub fn base_row_h(short: bool) -> f32 {
    if short { SHORT_ROW_H } else { ROW_H }
}

/// How many whole rows of heights `h` fit in `avail` points from row `first`: at least one
/// while any are left (a tall row in a small dock is cut off rather than hidden).
fn rows_fitting(h: &[f32], first: usize, avail: f32) -> usize {
    let (mut used, mut n) = (0.0, 0);
    for x in h.iter().skip(first) {
        if n > 0 && used + x > avail + 0.5 {
            break;
        }
        used += x;
        n += 1;
    }
    n
}

/// The scroll limit: the first row from which every row to the end fits.
fn max_first_row(h: &[f32], avail: f32) -> usize {
    first_showing(h, h.len().saturating_sub(1), avail)
}

/// The first row to show so that row `r` is the last one that fits (the least scroll that
/// brings it into view from above).
fn first_showing(h: &[f32], r: usize, avail: f32) -> usize {
    let mut used = 0.0;
    for i in (0..=r.min(h.len().saturating_sub(1))).rev() {
        used += h.get(i).copied().unwrap_or(0.0);
        if used > avail + 0.5 {
            return (i + 1).min(r);
        }
    }
    0
}

/// The row `dy` points below the top of row `first` (negative: above it), within the rows.
fn row_at(h: &[f32], first: usize, dy: f32) -> usize {
    if dy < 0.0 {
        let mut y = 0.0;
        for i in (0..first.min(h.len())).rev() {
            y -= h.get(i).copied().unwrap_or(0.0);
            if dy >= y {
                return i;
            }
        }
        return 0;
    }
    let mut y = 0.0;
    for (i, x) in h.iter().enumerate().skip(first) {
        y += x;
        if dy < y {
            return i;
        }
    }
    h.len().saturating_sub(1)
}
/// Eye / lock / outline toggles: square targets in each layer row.
const TOGGLE: f32 = 24.0;
/// Indent per folder or mask level in the layer list.
const INDENT: f32 = 14.0;
/// The selected-artwork square after a layer's name (points).
const SEL_MARK: f32 = 7.0;

/// A rectangle of frames: the layers between the anchor's and the head's rows (in the
/// current layer order) by the frames between them. View state: commands get explicit ranges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameSel {
    pub anchor: (LayerId, u32),
    pub head: (LayerId, u32),
}

impl FrameSel {
    pub fn cell(layer: LayerId, frame: u32) -> FrameSel {
        FrameSel { anchor: (layer, frame), head: (layer, frame) }
    }
    /// First and last selected frame.
    pub fn frames(&self) -> (u32, u32) {
        (self.anchor.1.min(self.head.1), self.anchor.1.max(self.head.1))
    }
    /// Selected rows (indices into the layer list), or `None` when a layer went away.
    fn rows(&self, layers: &[Arc<Layer>]) -> Option<(usize, usize)> {
        let a = layers.iter().position(|l| l.id == self.anchor.0)?;
        let h = layers.iter().position(|l| l.id == self.head.0)?;
        Some((a.min(h), a.max(h)))
    }
    pub fn layers(&self, layers: &[Arc<Layer>]) -> Vec<LayerId> {
        self.rows(layers).map(|(a, b)| layers.iter().skip(a).take(b - a + 1).map(|l| l.id).collect()).unwrap_or_default()
    }
    fn contains(&self, layers: &[Arc<Layer>], row: usize, frame: u32) -> bool {
        let (f0, f1) = self.frames();
        self.rows(layers).is_some_and(|(a, b)| row >= a && row <= b) && frame >= f0 && frame <= f1
    }
    /// Whether the selection is whole spans, at least one of them a tween (classic, shape or
    /// motion): on every selected layer it starts where a span starts and ends where a span
    /// ends. Dragging such a selection moves the spans whole, as in Animate (ADR 0083).
    pub fn is_whole_tweens(&self, layers: &[Arc<Layer>]) -> bool {
        let (f0, f1) = self.frames();
        let ids = self.layers(layers);
        let mut tween = false;
        for l in layers.iter().filter(|l| ids.contains(&l.id) && l.kind != LayerKind::Folder) {
            let mut inside = l.keyframes.iter().filter(|k| k.start >= f0 && k.start <= f1).peekable();
            let Some(first) = inside.peek().map(|k| k.start) else { return false };
            let mut end = first;
            for k in inside {
                tween |= k.motion.is_some() || k.tween.is_some();
                end = k.end();
            }
            if first != f0 || end != f1 + 1 {
                return false;
            }
        }
        tween
    }
    /// Whether any selected layer has a keyframe starting in the selected frames.
    pub fn has_keys(&self, layers: &[Arc<Layer>]) -> bool {
        let (f0, f1) = self.frames();
        let ids = self.layers(layers);
        layers.iter().filter(|l| ids.contains(&l.id)).any(|l| l.keyframes.iter().any(|k| k.start >= f0 && k.start <= f1))
    }
    /// Whether any selected layer has a tweened keyframe overlapping the selected frames.
    pub fn has_tweens(&self, layers: &[Arc<Layer>]) -> bool {
        let (f0, f1) = self.frames();
        let ids = self.layers(layers);
        layers
            .iter()
            .filter(|l| ids.contains(&l.id) && l.kind != LayerKind::Folder)
            .any(|l| l.keyframes.iter().any(|k| k.start <= f1 && k.end() > f0 && (k.tween.is_some() || k.motion.is_some())))
    }
}

/// In-progress pointer gesture on the frame grid.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TlDrag {
    #[default]
    None,
    /// Dragging out a frame selection.
    Select,
    /// Dragging the selected keyframes: grabbed at frame `grab`, currently `by` frames away.
    Move { grab: u32, by: i64, grab_row: usize, rows_by: i64 },
    /// Dragging the end of the span `start..end` on `layer` to `to`.
    Span { layer: LayerId, start: u32, end: u32, to: u32 },
}

/// An in-progress drag of a layer by its name (#407), with the filter root that was in effect
/// when the drag started so View Only the Active Layer keeps an active folder's rows available
/// to drop on while a child is dragged (#653).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerDrag {
    pub layer: LayerId,
    pub filter_root: LayerId,
}

/// Where a layer dragged by its name lands (#407), as `layer.move` takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerDrop {
    /// Just above this layer, beside it.
    Before(LayerId),
    /// Just below this layer and whatever it holds, beside it.
    After(LayerId),
    /// First inside this folder.
    Into(LayerId),
}

impl LayerDrop {
    /// The `layer.move` parameters that put `layer` there.
    pub fn params(self, layer: LayerId) -> serde_json::Value {
        match self {
            LayerDrop::Before(t) => json!({"layer": layer.0, "before": t.0}),
            LayerDrop::After(t) => json!({"layer": layer.0, "after": t.0}),
            LayerDrop::Into(t) => json!({"layer": layer.0, "into": t.0}),
        }
    }
}

/// A layer row as somewhere to drop a dragged layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropRow {
    pub top: f32,
    pub bottom: f32,
    pub id: LayerId,
    pub folder: bool,
    /// The row under this one, when it shows and is inside this layer (an open folder's first
    /// layer, a mask's first masked layer).
    pub first_child: Option<LayerId>,
    /// The dragged layer itself, or a layer inside it: nowhere to drop.
    pub dragged: bool,
}

/// Where a layer dropped at height `y` over `rows` (top down) lands. The upper half of a row
/// is above it and the lower half below it; a folder's middle half is inside it. Below a row
/// that shows layers of its own is inside it, above the first of them. `None` over the dragged
/// layer's own rows, or with no rows at all.
pub fn layer_drop(rows: &[DropRow], y: f32) -> Option<LayerDrop> {
    let first = rows.first()?;
    let row = if y < first.top { first } else { rows.iter().find(|r| y < r.bottom).or(rows.last())? };
    if row.dragged {
        return None;
    }
    let t = ((y - row.top) / (row.bottom - row.top).max(1.0)).clamp(0.0, 1.0);
    let below = match row.first_child {
        Some(_) if row.folder => LayerDrop::Into(row.id),
        Some(c) => LayerDrop::Before(c),
        None => LayerDrop::After(row.id),
    };
    Some(if row.folder {
        if t < 0.25 {
            LayerDrop::Before(row.id)
        } else if t > 0.75 {
            below
        } else {
            LayerDrop::Into(row.id)
        }
    } else if t < 0.5 {
        LayerDrop::Before(row.id)
    } else {
        below
    })
}

/// The motion tween span holding `frame` on `layer`, as a frame selection.
fn whole_motion_span(layer: &Layer, frame: u32) -> Option<FrameSel> {
    let k = layer.keyframe_at(frame).filter(|k| k.motion.is_some())?;
    Some(FrameSel { anchor: (layer.id, k.start), head: (layer.id, k.end() - 1) })
}

/// Whether Split Motion can cut the motion tween at the playhead (not on its first frame), and
/// the last frame Join Motion would join up to: the selection's end when it covers several
/// motion spans, else the span after the one at the playhead (when that is a motion tween too).
pub fn motion_cuts(app: &App) -> (bool, Option<u32>) {
    let Some(layer) = app.s.active_layer() else { return (false, None) };
    let f = app.s.frame;
    let Some(k) = layer.keyframe_at(f).filter(|k| k.motion.is_some()) else { return (false, None) };
    let split = f > k.start;
    let next = layer.keyframes.iter().find(|n| n.start == k.end()).filter(|n| n.motion.is_some());
    let to = match app.frame_sel.map(|s| s.frames()) {
        Some((_, f1)) if f1 >= k.end() => Some(f1),
        _ => next.map(|n| n.start),
    };
    (split, to.filter(|_| next.is_some()))
}

/// Split Motion at the playhead: two tweens, each moving as before.
pub fn split_motion(app: &mut App) {
    if app.run("motion.split", json!({"frame": app.s.frame})).is_some() {
        app.status_ok(tr!("Split the motion tween in two at frame {frame} — {undo} to undo", frame = app.s.frame + 1, undo = app.undo_key()));
    }
}

/// Join Motion: the tween at the playhead with the ones after it, up to frame `to`.
pub fn join_motion(app: &mut App, to: Option<u32>) {
    let Some(to) = to else { return };
    let start = app.s.active_layer().and_then(|l| l.keyframe_at(app.s.frame)).map_or(app.s.frame, |k| k.start);
    if let Some(v) = app.run("motion.join", json!({"frame": start, "to": to})) {
        let n = v["joined"].as_u64().unwrap_or(2);
        let frames = v["frames"].as_u64().unwrap_or(0) as u32;
        if let Some(l) = app.s.active_layer() {
            app.frame_sel = Some(FrameSel { anchor: (l.id, start), head: (l.id, start + frames.saturating_sub(1)) });
        }
        app.status_ok(trn!("Joined {n} motion tween into one — {undo} to undo", "Joined {n} motion tweens into one — {undo} to undo", n, undo = app.undo_key()));
    }
}

/// Ctrl- or Shift-click on a layer's name, or Shift+Up/Down on the timeline (#512): runs
/// `layer.select` with `add`, and says how many layers are selected now.
pub fn pick_layers(app: &mut App, params: serde_json::Value) {
    if let Some(n) = app.run("layer.select", params).and_then(|v| v["layers"].as_array().map(Vec::len)) {
        app.status_ok(trn!("{n} layer selected", "{n} layers selected", n));
    }
}

/// Selects the artwork at the playhead on the layers of the frame selection, and nothing else
/// (#1025): once per click or drag, when it ends.
pub fn select_frame_art(app: &mut App) {
    let Some(sel) = app.frame_sel else { return };
    // Points picked with Subselection go too, or Delete would take them and not the artwork.
    app.points.clear();
    app.raw_anchors.clear();
    app.raw_ends.clear();
    app.motion_anchors.clear();
    // A bone, width point or pin picked with a tool would take Delete ahead of the artwork.
    app.width_sel = None;
    app.warp_pin = None;
    app.bone_sel = None;
    let editing = crate::onion::editing(app);
    // A live marquee cut is healed first: adopting its pieces would otherwise drop them at the next command.
    if editing {
        crate::onion::clear_stage_selection(app);
    }
    let ids: Vec<u64> = sel.layers(&app.s.timeline().layers).iter().map(|l| l.0).collect();
    if app.run("edit.select_all", json!({"layers": ids})).is_some() {
        if editing {
            // Edit Multiple Frames has a selection of its own.
            crate::onion::adopt_selection(app);
        }
        // Say what the frame selection took, so the status line (and a screen reader) names the
        // artwork now selected — or that a blank frame left nothing selected. With Edit Multiple
        // Frames on, its selection counts; when adoption kept the playhead's selection instead
        // (an armature layer, say), that one does.
        let n = if editing && !app.onion_ui.sel.is_empty() { app.onion_ui.sel.len() } else { app.s.selection.len() };
        app.status_ok(if n == 0 { tr!("No artwork selected").to_string() } else { trn!("{n} element selected", "{n} elements selected", n) });
    }
}

/// Range params for the frame commands when frames are selected: `{layers, frame, count}`.
pub fn range_params(app: &App) -> Option<serde_json::Value> {
    let sel = app.frame_sel?;
    let layers = sel.layers(&app.s.timeline().layers);
    if layers.is_empty() {
        return None;
    }
    let (f0, f1) = sel.frames();
    let ids: Vec<u64> = layers.iter().map(|l| l.0).collect();
    Some(json!({"layers": ids, "frame": f0, "count": f1 - f0 + 1}))
}

/// Params for F5, F6 and F7 when they act at one frame, as in Animate: with no frame selection
/// F5 extends every layer that reaches the playhead (#242), and the playhead moves on to the frame
/// or key just made, so pressing the key again keeps going (#254). `None`: not one of them, or a
/// selection of more than one frame (that is a range edit, see [`range_params`]).
pub fn insert_key_params(app: &App, id: &str) -> Option<serde_json::Value> {
    if !matches!(id, "timeline.insert_frame" | "timeline.insert_keyframe" | "timeline.insert_blank_keyframe") {
        return None;
    }
    match range_params(app) {
        Some(mut p) if p["count"] == json!(1) => {
            p["advance"] = json!(true);
            Some(p)
        }
        Some(_) => None,
        None if id == "timeline.insert_frame" => Some(json!({"all_layers": true, "advance": true})),
        None => Some(json!({"advance": true})),
    }
}

/// Params for Shift+F5 and Shift+F6 with no frame selection (#438): like F5 there, they act on
/// every layer at the playhead, so the layers that F5 extended together shrink together.
/// `None`: not one of them, or frames are selected (they act on the selection).
pub fn remove_key_params(app: &App, id: &str) -> Option<serde_json::Value> {
    (matches!(id, "timeline.remove_frame" | "timeline.clear_keyframe") && app.frame_sel.is_none()).then(|| json!({"all_layers": true}))
}

/// A one-frame selection moves with the playhead after F5 / F6 / F7 (as in Animate), instead of
/// being dropped for being left behind.
pub fn follow_playhead(app: &mut App) {
    if let Some(sel) = app.frame_sel.as_mut()
        && sel.anchor.1 == sel.head.1
    {
        sel.anchor.1 = app.s.frame;
        sel.head.1 = app.s.frame;
    }
}

/// Whether the "1–9 of 16 layers" count, starting at `left`, clears the parenting toggle that
/// ends at `toggle_right` (#523). Otherwise it is not drawn: nothing in the header overlaps.
fn layer_count_fits(left: f32, toggle_right: f32) -> bool {
    left >= toggle_right + 4.0
}

/// The width a layer's name may take: from where it starts to where the row's toggles begin,
/// less the room its "has selected artwork" mark needs. Never negative.
fn name_room(name_x: f32, toggles_left: f32, mark: f32) -> f32 {
    (toggles_left - name_x - mark).max(0.0)
}

/// A layer's name on one line, ending in an ellipsis when it is wider than `width`.
fn elided_name(p: &egui::Painter, name: &str, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), font(Type::Body), color);
    job.wrap = egui::text::TextWrapping { max_width: width.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    p.layout_job(job)
}

/// Params for Reverse Frames and Convert to Frame-by-Frame (ADR 0140). Reverse Frames takes
/// the selected frames when there are several, else the whole active layer; the conversion
/// takes the tweens the selection touches, else the one at the playhead. `None`: neither.
pub fn frame_ops_params(app: &App, id: &str) -> Option<serde_json::Value> {
    let range = range_params(app).filter(|p| p["count"].as_u64().is_some_and(|n| n > 1));
    match id {
        "timeline.reverse_frames" => Some(range.unwrap_or_else(|| json!({}))),
        "timeline.convert_to_frame_by_frame" => Some(range.unwrap_or_else(|| json!({"frame": app.s.frame, "count": 1}))),
        _ => None,
    }
}

/// Whether the active layer has something Reverse Frames (`tweens`: Convert to Frame-by-Frame)
/// could act on: two keyframes or a motion tween; a tween or a motion tween.
pub fn has_frame_ops(app: &App, tweens: bool) -> bool {
    let Some(l) = app.s.active_layer() else { return false };
    let moving = l.keyframes.iter().any(|k| k.motion.is_some() || k.tween.is_some());
    if tweens { moving } else { moving || l.keyframes.len() > 1 }
}

/// Frame commands that act on the frame selection.
pub const RANGE_COMMANDS: [&str; 10] = ["timeline.insert_frame", "timeline.remove_frame", "timeline.insert_keyframe", "timeline.insert_blank_keyframe", "timeline.clear_keyframe", "timeline.copy_frames", "timeline.cut_frames", "timeline.create_tween", "timeline.create_shape_tween", "timeline.remove_tween"];

/// Params for Paste Frames: the selection's top layer and first frame.
pub fn paste_params(app: &App) -> Option<serde_json::Value> {
    let sel = app.frame_sel?;
    let top = *sel.layers(&app.s.timeline().layers).first()?;
    Some(json!({"layer": top.0, "frame": sel.frames().0}))
}

/// An icon button: a full-size target around a Lucide glyph, named by its tooltip.
/// `on` is a toggle's state (`None` for a plain button); a toggle that is on is filled.
pub fn icon_button(ui: &mut egui::Ui, tip: &str, on: Option<bool>, icon: Icon) -> egui::Response {
    icon_button_wide(ui, tip, on, icon, TARGET + 4.0)
}

/// [`icon_button`] at another width: narrower at the end of a row of fields in a narrow panel.
pub fn icon_button_wide(ui: &mut egui::Ui, tip: &str, on: Option<bool>, icon: Icon, width: f32) -> egui::Response {
    let active = on == Some(true);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, TARGET), Sense::click());
    // Same language as the tools: a toggle that is on is a lighter gray block, icon white.
    let bg = if active {
        T.active
    } else if resp.hovered() {
        T.header
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, T.rc(), bg);
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), icon, if active { T.on_active } else if resp.hovered() { T.icon_hot } else { T.icon });
    a11y::control(ui, &resp, Role::Button, tip, on);
    resp.on_hover_text(tip)
}

fn transport(app: &mut App, ui: &mut egui::Ui) {
    // Named with the keys in effect (the user may have changed them).
    let step = |app: &mut App, ui: &mut egui::Ui, name: &str, id: &str, icon: Icon| {
        if icon_button(ui, &a11y::with_key(name, app.keymap.primary(id)), None, icon).clicked() {
            app.run(id, json!({}));
        }
    };
    step(app, ui, tr!("First frame"), "timeline.first_frame", Icon::First);
    step(app, ui, tr!("Previous frame"), "timeline.prev_frame", Icon::Prev);
    let playing = app.playing;
    if icon_button(ui, &a11y::with_key(tr!("Play / Stop"), Some("Enter")), Some(playing), if playing { Icon::Pause } else { Icon::Play }).clicked() {
        app.toggle_play();
    }
    step(app, ui, tr!("Next frame"), "timeline.next_frame", Icon::Next);
    step(app, ui, tr!("Last frame"), "timeline.last_frame", Icon::Last);
    let looping = app.looping;
    if icon_button(ui, tr!("Loop playback"), Some(looping), Icon::Loop).clicked() {
        app.looping = !app.looping;
    }
    volume(app, ui);
    crate::onion::buttons(app, ui);
    // Add Camera, as Animate has it on the timeline: on while the scene has a camera; a click
    // then takes it away (asking first when the camera moves; undoable).
    let has = app.s.timeline().camera_layer().is_some();
    if icon_button(ui, if has { tr!("Remove camera") } else { tr!("Add camera") }, Some(has), Icon::Camera).clicked() {
        if has {
            app.request("camera.remove", json!({}));
        } else if app.run("camera.add", json!({})).is_some() {
            app.tool = crate::app::Tool::Camera;
            app.last_tool = crate::app::Tool::Camera;
            app.status_ok(tr!("Added a camera. Drag on the stage to pan it, turn it with the round handle, zoom with the wheel. {undo} to undo.", undo = app.undo_key()));
        }
    }
}

/// The monitor volume (ADR 0095): a speaker that mutes and a short slider, for playback,
/// scrubbing, previews and Test Movie. The listener's (kept in the preferences), never the
/// document's: exports keep their sound. Layer volumes are in Properties.
fn volume(app: &mut App, ui: &mut egui::Ui) {
    let muted = app.prefs.sound_muted;
    let tip = if muted { tr!("Unmute sounds") } else { tr!("Mute sounds (while you work; exports keep their sound)") };
    if icon_button(ui, tip, Some(muted), if muted { Icon::SoundOff } else { Icon::Sound }).clicked() {
        app.prefs.sound_muted = !muted;
        app.save_prefs();
    }
    let mut pct = (app.prefs.sound_volume.clamp(0.0, 1.0) * 100.0).round();
    let r = ui
        .scope(|ui| {
            ui.spacing_mut().slider_width = VOLUME_W;
            ui.add_enabled(!muted, egui::Slider::new(&mut pct, 0.0..=100.0).step_by(1.0).show_value(false).trailing_fill(true))
        })
        .inner
        .named(tr!("Playback volume"));
    let r = r.on_hover_text(tr!("Playback volume: {pct} %", pct = pct));
    if r.changed() {
        // Heard at once while dragging; written to the preferences when the drag ends.
        app.prefs.sound_volume = pct / 100.0;
        if !r.dragged() {
            app.save_prefs();
        }
    }
    if r.drag_stopped() {
        app.save_prefs();
    }
}

/// The header's volume slider, in points: short, as the header is full (with the interface
/// fonts of a release build, 56 left it 6 pt too wide at the default window size).
const VOLUME_W: f32 = 44.0;

/// The timeline header's tools, beside the dock's tabs (ADR 0075): transport, readouts, frame
/// and tween buttons, `width` wide at most. What doesn't fit scrolls sideways (Shift+wheel) in
/// a small window or at a large interface scale, instead of being cut off.
pub fn header_tools(app: &mut App, ui: &mut egui::Ui, width: f32) {
    crate::theme::toolbar_scroll_bars(ui);
    let out = egui::ScrollArea::horizontal().id_salt("tl_header").max_width(width.max(40.0)).show(ui, |ui| ui.horizontal(|ui| {
        if app.stagger.is_some() { ui.disable(); }
        header(app, ui);
    }));
    #[cfg(test)]
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("test_timeline_scroll"), (out.inner_rect, out.state.clamped_offset().x)));
    app.tl_header_spill = out.content_size.x - out.inner_rect.width();
}

fn layer_filter_root(app: &App) -> LayerId {
    app.tl_layer_drag.map_or(app.s.layer, |d| d.filter_root)
}

fn displayed_rows(app: &App) -> Vec<usize> {
    // Rows are the layers not inside a closed folder (`rows[r]` is row r's layer index), or
    // with View Only the Active Layer on, the active layer alone — or the active folder with
    // the layers inside it, still respecting closed folders (#529, #653). While a layer drag is
    // in progress, keep the filter root that was in effect when it started so dragging a child
    // out of an active folder still has sibling rows to drop on.
    let filter_root = layer_filter_root(app);
    {
        let tl = app.s.timeline();
        if app.tl_only_active {
            match tl.layers.iter().enumerate().find(|(_, l)| l.id == filter_root).or_else(|| tl.layers.iter().enumerate().find(|(_, l)| l.id == app.s.layer)) {
                Some((ai, layer)) if layer.kind == LayerKind::Folder => {
                    let active = layer.id;
                    (0..tl.layers.len())
                        .filter(|&i| (i == ai || tl.is_inside(i, active)) && !app.tl_collapsed.iter().any(|f| tl.is_inside(i, *f) && !tl.is_inside(ai, *f)))
                        .collect()
                }
                Some((ai, _)) => vec![ai],
                None => Vec::new(),
            }
        } else {
            (0..tl.layers.len()).filter(|&i| !app.tl_collapsed.iter().any(|f| tl.is_inside(i, *f))).collect()
        }
    }
}

pub(crate) fn stagger_rows(app: &App, sel: FrameSel) -> Vec<LayerId> {
    let layers = &app.s.timeline().layers;
    let Some((top, bottom)) = sel.rows(layers) else { return Vec::new() };
    let rows = displayed_rows(app);
    if !rows.contains(&top) || !rows.contains(&bottom) {
        return Vec::new();
    }
    rows.into_iter().filter(|i| (top..=bottom).contains(i)).filter_map(|i| layers.get(i))
        .filter(|layer| layer.kind != LayerKind::Folder).map(|layer| layer.id).collect()
}

/// The timeline panel's body: layers and frames (its header is in the dock's tab row).
pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let dock = ui.max_rect();
    // A frame selection lives while the playhead is inside it and its layers exist.
    if let Some(sel) = app.frame_sel {
        let (f0, f1) = sel.frames();
        let gone = sel.layers(&app.s.timeline().layers).is_empty();
        if gone || app.playing || (app.tl_drag == TlDrag::None && !(f0..=f1).contains(&app.s.frame)) {
            app.set_frame_selection(None);
        }
    }

    crate::stagger_ui::controls(app, ui.ctx());

    // ---- body -----------------------------------------------------------------------------
    let body = ui.available_rect_before_wrap();
    ui.allocate_rect(body, Sense::hover());
    let painter = ui.painter_at(body);
    painter.rect_filled(body, 0.0, T.panel);

    // In a narrow dock (ADR 0087) the layer column gives up width to keep a strip of frames;
    // the layers' toggles stay whole and their names are cut short.
    // Its width is the user's (the line between the layers and the frames drags, #384).
    // The parenting view's column (ADR 0113) is added to it while open, so names keep their room.
    let parent_w = if app.prefs.timeline_parenting { crate::parenting::Column::width(app.s.timeline()) } else { 0.0 };
    let layer_w = (app.tl_layer_w_drag.unwrap_or(app.prefs.timeline_layer_w) + parent_w).min(body.width() - MIN_FRAMES_W).max(MIN_LAYER_W);
    let grid = Rect::from_min_max(pos2(body.left() + layer_w, body.top()), body.right_bottom());
    let frames_total = app.s.frame_count();
    let padding_target = app.stagger.as_ref().map_or(0, |draft| draft.padding_target(app.s.timeline()));
    let scroll_extent = app.stagger.as_ref().map_or(frames_total, |draft| frames_total.max(draft.preview_end(app.s.timeline())).max(padding_target));
    app.tl_cell_w = app.tl_cell_w.clamp(*CELL_RANGE.start(), *CELL_RANGE.end());
    // Ctrl+wheel (or pinch) over the frames zooms about the pointer: the frame under it stays put.
    // Room before frame 1: exactly what the playhead's flag needs to be drawn whole when it
    // sits on frame 1 (the flag is centred on the frame), plus an optional extra gap in points
    // (a preference). Fixed on screen: it does not grow with the zoom.
    let pad_for = |cw: f32| start_pad(cw, app.prefs.timeline_start_gap);
    if ui.rect_contains_pointer(body) {
        let (zoom, hover) = ui.input(|i| (i.zoom_delta(), i.pointer.hover_pos()));
        if (zoom - 1.0).abs() > 1e-4
            && let Some(h) = hover.filter(|h| h.x >= grid.left())
        {
            let old = app.tl_cell_w;
            let new = (old * zoom).clamp(*CELL_RANGE.start(), *CELL_RANGE.end());
            let under = (h.x - grid.left() - pad_for(old)) / old + app.tl_scroll;
            app.tl_cell_w = new;
            app.tl_scroll = (under - (h.x - grid.left() - pad_for(new)) / new).max(0.0);
        }
    }
    // A button open (ADR 0057): its four frames are named Up, Over, Down and Hit, as in Animate,
    // and drawn wide enough for their names; the zoom it had comes back when it closes.
    let states = button_states(app);
    match (states, app.tl_button_zoom) {
        (Some(names), None) => {
            let widest = names.iter().map(|n| painter.layout_no_wrap(n.to_string(), font(Type::Caption), T.text).rect.width()).fold(0.0f32, f32::max);
            let set = app.tl_cell_w.max((widest + 8.0).min(*CELL_RANGE.end()));
            app.tl_button_zoom = Some((app.tl_cell_w, set));
            app.tl_cell_w = set;
        }
        (None, Some((before, set))) => {
            if (app.tl_cell_w - set).abs() < 1e-3 {
                app.tl_cell_w = before;
            }
            app.tl_button_zoom = None;
        }
        _ => {}
    }
    let cell_w = app.tl_cell_w;
    // Dead space before frame 1 (a preference): the playhead's flag never touches the edge.
    let pad = pad_for(cell_w);
    let visible_cols = ((grid.width() / cell_w).ceil() as u32).max(1);
    // Scrolling, as in a web browser: the wheel scrolls the layers up and down; Shift+wheel and
    // sideways wheels / trackpad swipes scroll the frames (egui turns Shift+wheel into a
    // horizontal delta). Anywhere over the timeline, rows and cells included. Only visible
    // rows and columns are painted, so cost is independent of document size.
    let rows = displayed_rows(app);
    let n_layers = rows.len();
    // Each row is its layer's height (100, 200 or 300 % of a normal or short row, ADR 0061).
    let base_h = base_row_h(app.prefs.timeline_short_rows);
    let heights: Vec<f32> = {
        let tl = app.s.timeline();
        rows.iter().map(|&i| f32::from(tl.layers.get(i).map_or(1, |l| l.height())) * base_h).collect()
    };
    let avail = (body.height() - RULER_H - FOOTER_H).max(0.0);
    if ui.rect_contains_pointer(body) {
        let d = ui.input(|i| i.smooth_scroll_delta);
        if d.x != 0.0 {
            app.tl_scroll = (app.tl_scroll - d.x / cell_w).max(0.0);
        }
        if d.y != 0.0 {
            app.tl_vscroll = (app.tl_vscroll - d.y / base_h).max(0.0);
        }
    }
    app.tl_vscroll = app.tl_vscroll.min(max_first_row(&heights, avail) as f32);
    if app.tl_last_layer != Some(app.s.layer)
        && let Some(ai) = app.s.active_layer_index().and_then(|li| rows.iter().position(|&r| r == li))
    {
        // the active layer changed (e.g. picked on the stage): bring its row into view
        let first = app.tl_vscroll.floor() as usize;
        if ai < first {
            app.tl_vscroll = ai as f32;
        } else if ai >= first + rows_fitting(&heights, first, avail) {
            app.tl_vscroll = first_showing(&heights, ai, avail) as f32;
        }
        app.tl_last_layer = Some(app.s.layer);
    }
    // The frame grid and edit controls become read-only. The bottom scrollbar
    // and frame zoom use a separate enabled scope, and wheel navigation ran above.
    let mut navigation = app.stagger.is_some().then(|| {
        ui.new_child(egui::UiBuilder::new().id_salt("stagger_navigation").max_rect(body))
    });
    if navigation.is_some() {
        ui.disable();
    }

    let first_row = app.tl_vscroll.floor() as usize;
    let rows_visible = rows_fitting(&heights, first_row, avail);
    let max_scroll = (scroll_extent + 30).saturating_sub(visible_cols) as f32;
    app.tl_scroll = app.tl_scroll.min(max_scroll.max(0.0));
    // keep the playhead visible while playing
    if app.playing {
        let f = app.s.frame as f32;
        if f < app.tl_scroll || f >= app.tl_scroll + visible_cols as f32 - 2.0 {
            app.tl_scroll = (f - 2.0).max(0.0);
        }
    }
    let scroll = app.tl_scroll;
    let first = scroll.floor() as u32;
    if let Some(draft) = &mut app.stagger {
        let visible = rows.get(first_row..first_row + rows_visible).unwrap_or_default();
        draft.prepare(&app.s, visible, first..first + visible_cols + 1, padding_target);
    }
    let x_of = |f: u32| grid.left() + pad + (f as f32 - scroll) * cell_w;
    // The padding is dead space: a click there means frame 1, never a frame before it.
    let frame_at = |x: f32| ((x - grid.left() - pad) / cell_w + scroll).floor().max(0.0) as u32;
    let gp = painter.with_clip_rect(grid);

    // ruler: numbers every `step` frames, chosen so labels never collide at any zoom
    let ruler = Rect::from_min_max(grid.left_top(), pos2(grid.right(), grid.top() + RULER_H));
    painter.rect_filled(ruler, 0.0, T.panel_alt);
    painter.rect_filled(Rect::from_min_max(body.left_top(), pos2(grid.left(), ruler.bottom())), 0.0, T.panel_alt);
    let header_side = TOGGLE.min(RULER_H);
    let all_layers_head =
        |k: f32| Rect::from_center_size(pos2(grid.left() - 16.0 - k * (TOGGLE + 2.0), ruler.center().y), vec2(header_side, header_side));
    let eye_left = all_layers_head(2.0).left();
    // Drop the "Layers" heading when it would push the toggles into the all-layers eye (#653).
    let heading_galley = painter.layout_no_wrap(tr!("Layers").to_string(), font(Type::Heading), color(Type::Heading));
    let (hw, hh) = (heading_galley.rect.width(), heading_galley.rect.height());
    let heading_pos = pos2(body.left() + 10.0, ruler.center().y - hh * 0.5);
    let heading = Rect::from_min_size(heading_pos, vec2(hw, hh));
    let show_heading = heading.right() + 8.0 + 2.0 * header_side + 2.0 <= eye_left - 4.0;
    if show_heading {
        painter.galley(heading_pos, heading_galley, color(Type::Heading));
    }
    // The parenting view's toggle sits beside the heading (or at the left edge when narrow), as
    // in Animate (ADR 0113).
    let toggle_left = if show_heading { heading.right() + 8.0 } else { body.left() + 6.0 };
    let parent_toggle = Rect::from_center_size(pos2(toggle_left + header_side * 0.5, ruler.center().y), vec2(header_side, header_side));
    crate::parenting::head_toggle(app, ui, &painter, parent_toggle);
    // View Only the Active Layer (#529), after it: the other rows go until it is clicked again.
    let only_toggle = parent_toggle.translate(vec2(header_side + 2.0, 0.0));
    {
        let on = app.tl_only_active;
        let r = ui.interact(only_toggle, ui.scope_id().with("only_active_layer"), Sense::click());
        if r.hovered() || on {
            painter.rect_filled(only_toggle, T.rc(), if on { T.accent_dim } else { T.hover });
        }
        icons::paint(&painter, Rect::from_center_size(only_toggle.center(), vec2(15.0, 15.0)), Icon::ActiveLayer, if on { T.accent_text } else { T.text_dim });
        a11y::control(ui, &r, Role::CheckBox, tr!("View only the active layer"), Some(on));
        if r.on_hover_text(tr!("View only the active layer: hide the other layers' rows here (they stay on the stage). Click again to show every layer")).clicked() {
            app.tl_only_active = !on;
        }
    }
    // The eye, the padlock and the square above the columns they head show, lock or outline
    // every layer at once, as in Animate (#422). Each shows its other face once every layer
    // is that way, and the next click brings them all back.
    {
        let (all_hidden, all_locked, all_outline) = {
            let tl = app.s.timeline();
            let plain = || tl.layers.iter().filter(|l| l.kind != LayerKind::Camera);
            let any = plain().next().is_some();
            (any && plain().all(|l| !l.visible), any && plain().all(|l| l.locked), any && plain().all(|l| l.outline))
        };
        let hover = ui.input(|inp| inp.pointer.hover_pos());
        for (k, id, salt, name, away) in [
            (2.0, "layer.toggle_visible", "eye", if all_hidden { tr!("Show all layers") } else { tr!("Hide all layers") }, all_hidden),
            (1.0, "layer.toggle_lock", "lock", if all_locked { tr!("Unlock all layers") } else { tr!("Lock all layers") }, all_locked),
            (0.0, "layer.toggle_outline", "outline", if all_outline { tr!("Show all layers as artwork") } else { tr!("Show all layers as outlines") }, all_outline),
        ] {
            let r = all_layers_head(k);
            if hover.is_some_and(|h| r.contains(h)) {
                painter.rect_filled(r, T.rc(), T.hover);
            }
            let tint = if away { T.text } else { T.text_dim };
            let glyph = Rect::from_center_size(r.center(), vec2(15.0, 15.0));
            match salt {
                "eye" => icons::paint(&painter, glyph, if away { Icon::EyeOff } else { Icon::Eye }, tint),
                "lock" => icons::paint(&painter, glyph, if away { Icon::Lock } else { Icon::Unlock }, tint),
                _ => {
                    let sq = Rect::from_center_size(r.center(), vec2(10.0, 10.0));
                    if away {
                        painter.rect_stroke(sq, 0.0, Stroke::new(1.5, tint), StrokeKind::Inside);
                    } else {
                        painter.rect_filled(sq, 0.0, tint);
                    }
                }
            }
            let rr = ui.interact(r, ui.scope_id().with(("all_layers", salt)), Sense::click());
            a11y::control(ui, &rr, Role::Button, name, None);
            if rr.on_hover_text(name).clicked() {
                app.run(id, json!({"all": true}));
            }
        }
    }
    let step = [1u32, 2, 5, 10, 20, 50, 100, 200, 500].into_iter().find(|s| *s as f32 * cell_w >= 28.0).unwrap_or(1000);
    let minor = if cell_w >= 6.0 { 1 } else { step / 5 }.max(1);
    for f in first..first + visible_cols + 1 {
        let x = x_of(f);
        let n = f + 1;
        // Ticks and numbers sit on the frame's centre, where the playhead line and the
        // keyframe dots are, so "1" is exactly under the playhead on frame 1 at any zoom.
        let cx = frame_center(x, cell_w);
        if let Some(name) = states.and_then(|s| s.get(f as usize).copied()) {
            // A button's state frame: its name in place of the number, the Hit frame underlined
            // in the colour its area is drawn in on the stage.
            let cell = Rect::from_min_max(pos2(x, ruler.top()), pos2(x + cell_w, ruler.bottom()));
            gp.with_clip_rect(cell.intersect(grid)).text(pos2(cx, ruler.center().y - 1.0), Align2::CENTER_CENTER, name, font(Type::Caption), color(Type::Caption));
            if f == 3 {
                gp.line_segment([pos2(x + 2.0, ruler.bottom() - 1.5), pos2(x + cell_w - 2.0, ruler.bottom() - 1.5)], Stroke::new(2.0, T.hit_area));
            }
        } else if n % step == 0 || n == 1 {
            gp.line_segment([pos2(cx, ruler.bottom() - 6.0), pos2(cx, ruler.bottom())], Stroke::new(1.0, T.text_faint));
            gp.text(pos2(cx, ruler.top() + 3.0), Align2::CENTER_TOP, n.to_string(), font(Type::DataSmall), color(Type::DataSmall));
        } else if n % minor == 0 {
            gp.line_segment([pos2(cx, ruler.bottom() - 3.0), pos2(cx, ruler.bottom())], Stroke::new(1.0, T.border));
        }
    }
    let ruler_resp = ui.interact(ruler, ui.scope_id().with("ruler"), a11y::pointer_only());
    let playhead = f64::from(app.s.frame + 1);
    ruler_resp.widget_info(|| egui::WidgetInfo::slider(true, playhead, tr!("Playhead (frame ruler)")));
    let ruler_pressed = ruler_resp.is_pointer_button_down_on() && ui.input(|inp| inp.pointer.primary_pressed());
    if (ruler_pressed || ruler_resp.clicked() || ruler_resp.dragged())
        && app.onion_ui.drag.is_none()
        && let Some(p) = ruler_resp.interact_pointer_pos() {
            app.playing = false;
            let target = playhead_target(frame_at(p.x), app.s.frame_count());
            if app.s.frame != target {
                app.run("timeline.goto", json!({"frame": target}));
            }
            // The ruler is no layer's frame: a click or drag on it leaves no frames selected,
            // also when the playhead stays inside the selection (#195, after outside PR #222).
            // The frame keys then act as they do with no selection, as in Animate: F5, Shift+F5
            // and Shift+F6 on every layer that reaches the playhead, F6 and F7 on the active
            // layer (ADR 0131).
            app.set_frame_selection(None);
        }
    // The onion menu on a right-click, as the markers live here (ADR 0047).
    ruler_resp.context_menu(|ui| crate::onion::menu(app, ui));
    // What a button's state frame is for, under the pointer.
    if let Some(f) = states.and(ruler_resp.hover_pos()).map(|p| frame_at(p.x)).filter(|f| *f < 4) {
        let tip = match f {
            0 => tr!("Up: the button as it first shows"),
            1 => tr!("Over: the button with the pointer over it"),
            2 => tr!("Down: the button while it is pressed"),
            _ => tr!("Hit: the area that answers the pointer, never shown (drawn over the other states while you edit them)"),
        };
        ruler_resp.clone().on_hover_text(tip);
    }
    // Onion markers over the ruler (they take the pointer before it).
    crate::onion::ruler(app, ui, ruler, cell_w, x_of, frame_at);

    // rows
    let layers = app.s.timeline().layers.clone();
    let active = app.s.layer;
    // The layers selected together (Ctrl- and Shift-click, #512): the active one among them.
    let picked = app.s.picked_layers();
    // Layers with selected artwork show a square in their colour after the name, as in
    // Animate: a selection can span layers (ADR 0044).
    let holding = app.s.selection.layers();
    let rows_top = ruler.bottom();
    let rows_bottom = body.bottom() - FOOTER_H;
    let tl_now = app.s.timeline().clone();
    // The parenting view (ADR 0113): a column of dots left of the toggles, the same place on
    // every row (a row has at most six toggles).
    let parent_col = app.prefs.timeline_parenting.then(|| {
        // Left of the leftmost toggle any row of this timeline has: eye, lock, outline and onion,
        // a speaker when a layer has sounds, the camera's attach toggle when there is a camera.
        let most = 3.0 + f32::from(u8::from(tl_now.layers.iter().any(|l| l.has_sounds()))) + f32::from(u8::from(tl_now.camera_layer().is_some() && app.s.editing.is_empty()));
        crate::parenting::Column::new(&tl_now, grid.left() - 16.0 - most * (TOGGLE + 2.0) - TOGGLE * 0.5 - 4.0)
    });
    let mut parent_dots: Vec<crate::parenting::Dot> = Vec::new();
    let mut next_y = rows_top;
    // Where each row is, for files dropped on a layer's frame (ADR 0065).
    let mut drop_rows = Vec::new();
    for (r, &i) in rows.iter().enumerate().skip(first_row) {
        let Some(layer) = layers.get(i) else { continue };
        let y = next_y;
        let rh = heights.get(r).copied().unwrap_or(base_h);
        // Whole rows only: a cut-off row would sit under the footer (scroll for the rest). The
        // first row always shows, however tall.
        if r > first_row && y + rh > rows_bottom + 0.5 {
            break;
        }
        next_y += rh;
        let row = Rect::from_min_size(pos2(body.left(), y), vec2(body.width(), rh));
        drop_rows.push((row, layer.id));
        let left = Rect::from_min_max(row.left_top(), pos2(grid.left(), row.bottom()));
        let is_active = layer.id == active;
        let is_picked = is_active || picked.contains(&layer.id);
        painter.rect_filled(left, 0.0, if is_picked { T.accent_dim } else if r % 2 == 0 { T.panel } else { T.panel_alt });
        // The layer's colour as a full-height edge bar.
        painter.rect_filled(Rect::from_min_size(left.left_top(), vec2(4.0, rh)), 0.0, to_color32(layer.color));
        // Layers are indented under the folders and masks that hold them. Folders carry a
        // disclosure chevron and a folder glyph; masks a stencil; masked layers its inside.
        let is_folder = layer.kind == LayerKind::Folder;
        let masked = layer.parent.is_some_and(|p| tl_now.layer(p).is_some_and(|m| m.kind == LayerKind::Mask));
        let guided = layer.parent.is_some_and(|p| tl_now.layer(p).is_some_and(|m| m.kind == LayerKind::Guide));
        let hidden = !layer.visible || tl_now.hidden_by_folder(i);
        let name_color = if hidden { T.text_faint } else { T.text };
        let type_icon = |x: f32, icon: Icon| icons::paint(&painter, Rect::from_center_size(pos2(x, left.center().y), vec2(14.0, 14.0)), icon, name_color);
        let x0 = left.left() + 12.0 + tl_now.depth(i) as f32 * INDENT;
        let open = !app.tl_collapsed.contains(&layer.id);
        // Toggles and targets fit a short row.
        let tg = TOGGLE.min(base_h - 2.0);
        let chevron = Rect::from_center_size(pos2(x0 + 6.0, left.center().y), vec2(tg, tg));
        // Every layer has its type's icon; double-click it for Layer Properties (ADR 0061).
        let (icon_x, name_x, icon) = match layer.kind {
            LayerKind::Folder => (x0 + 24.0, x0 + 37.0, if open { Icon::FolderOpen } else { Icon::Folder }),
            LayerKind::Mask => (x0 + 7.0, x0 + 20.0, Icon::Mask),
            LayerKind::Normal if masked => (x0 + 7.0, x0 + 20.0, Icon::Masked),
            LayerKind::Guide => (x0 + 7.0, x0 + 20.0, Icon::Guide),
            LayerKind::Camera => (x0 + 7.0, x0 + 20.0, Icon::Camera),
            LayerKind::Armature => (x0 + 7.0, x0 + 20.0, Icon::Bone),
            LayerKind::Normal => (x0 + 7.0, x0 + 20.0, Icon::Layer),
        };
        if is_folder {
            icons::paint(&painter, Rect::from_center_size(chevron.center(), vec2(12.0, 12.0)), if open { Icon::ChevronDown } else { Icon::ChevronRight }, T.text_dim);
        }
        type_icon(icon_x, icon);
        let icon_rect = Rect::from_center_size(pos2(icon_x, left.center().y), vec2(16.0, tg));
        let has_selection = holding.contains(&layer.id);

        // Onion / eye / lock / outline toggles, right to left from the outline square: square
        // targets with a hover fill (smaller on short rows).
        let toggle = |k: f32| Rect::from_center_size(pos2(left.right() - 16.0 - k * (TOGGLE + 2.0), left.center().y), vec2(tg, tg));
        let (eye, lock, outl) = (toggle(2.0), toggle(1.0), toggle(0.0));
        // The camera has no artwork to outline or onion-skin: its row has the eye (camera on or
        // off) and lock. A folder has no frames to onion-skin.
        let is_camera = layer.kind == LayerKind::Camera;
        let onion_t = (!is_camera && !is_folder).then(|| toggle(3.0));
        // A layer with sounds has a speaker before the others: Mute (ADR 0039).
        let speaker = layer.has_sounds().then(|| toggle(if onion_t.is_some() { 4.0 } else { 3.0 }));
        // With a camera in the scene, layers with artwork can be attached to it (ADR 0082):
        // they then stay put on screen while it moves.
        let attach_t = (tl_now.camera_layer().is_some() && app.s.editing.is_empty() && crate::layer_depth::has_depth(layer.kind)).then(|| toggle(3.0 + f32::from(u8::from(onion_t.is_some())) + f32::from(u8::from(speaker.is_some()))));
        let hover = ui.input(|inp| inp.pointer.hover_pos());
        for r in [eye, lock, outl].into_iter().take(if is_camera { 2 } else { 3 }).chain(onion_t).chain(speaker).chain(attach_t) {
            if hover.is_some_and(|h| r.contains(h)) {
                painter.rect_filled(r, T.rc(), T.hover);
            }
        }
        let c_on = T.text;
        let c_off = T.text_faint;
        // eye and lock (state shows in the glyph and its brightness)
        let glyph = |r: Rect| {
            let s = r.height().min(15.0);
            Rect::from_center_size(r.center(), vec2(s, s))
        };
        icons::paint(&painter, glyph(eye), if layer.visible { Icon::Eye } else { Icon::EyeOff }, if layer.visible { c_on } else { c_off });
        icons::paint(&painter, glyph(lock), if layer.locked { Icon::Lock } else { Icon::Unlock }, if layer.locked { c_on } else { c_off });
        if let Some(sp) = speaker {
            icons::paint(&painter, glyph(sp), if layer.muted { Icon::SoundOff } else { Icon::Sound }, if layer.muted { T.accent_text } else { c_off });
        }
        // Onion skin for this layer (ADR 0061): bright while onion skin is on and draws it,
        // faint while onion skin is off, struck through when the layer is left out.
        if let Some(ot) = onion_t {
            let g = glyph(ot);
            icons::paint(&painter, g, Icon::Onion, if layer.onion && app.onion.ghosts { c_on } else { c_off });
            if !layer.onion {
                painter.line_segment([g.left_bottom(), g.right_top()], Stroke::new(1.5, c_off));
            }
        }
        // Attached to the camera: the camera glyph, bright when attached.
        if let Some(at) = attach_t {
            icons::paint(&painter, glyph(at), Icon::Camera, if layer.attached { T.accent_text } else { c_off });
        }
        // outline swatch
        let sw = Rect::from_center_size(outl.center(), vec2(10.0, 10.0));
        if is_camera {
            // The swatch shows the frame's colour on the stage.
            painter.rect_filled(sw.shrink(2.0), 0.0, to_color32(layer.color));
        } else if layer.outline {
            painter.rect_stroke(sw, 0.0, Stroke::new(1.5, to_color32(layer.color)), StrokeKind::Inside);
        } else {
            painter.rect_filled(sw, 0.0, to_color32(layer.color));
        }
        let name_end = match parent_col {
            Some(col) => col.left - 2.0,
            None => attach_t.or(speaker).or(onion_t).unwrap_or(eye).left() - 4.0,
        };
        let name_rect = Rect::from_min_max(left.left_top(), pos2(name_end.max(left.left() + 8.0), left.bottom()));
        // The name stops before the row's toggles, with an ellipsis when it is longer than the
        // room (#440: a long name, such as an imported sound's file name, ran under them).
        let mark_room = if has_selection { SEL_MARK + 14.0 } else { 0.0 };
        let name_galley = elided_name(&painter, &layer.name, name_color, name_room(name_x, name_rect.right(), mark_room));
        let name_right = name_x + name_galley.rect.width();
        painter.galley(pos2(name_x, left.center().y - name_galley.rect.height() / 2.0), name_galley, name_color);
        if has_selection {
            let sq = Rect::from_center_size(pos2(name_right + 9.0, left.center().y), vec2(SEL_MARK, SEL_MARK));
            painter.rect_filled(sq, 0.0, to_color32(layer.color));
            painter.rect_stroke(sq, 0.0, Stroke::new(1.0, T.text), StrokeKind::Outside);
        }
        if let Some(col) = parent_col {
            // The name gives way to the column: what is under it is painted over.
            let until = attach_t.or(speaker).or(onion_t).unwrap_or(eye).left() - 1.0;
            painter.rect_filled(Rect::from_min_max(pos2(col.left - 2.0, left.top()), pos2(until.max(col.right), left.bottom())), 0.0, if is_picked { T.accent_dim } else if r % 2 == 0 { T.panel } else { T.panel_alt });
            parent_dots.extend(crate::parenting::row(app, ui, &tl_now, layer, col, left.center().y, tg));
        }
        // The name is the row's handle too: drag it to move the layer (#407). The camera stays
        // on top.
        let nr = ui.interact(name_rect, ui.scope_id().with(("lname", layer.id.0)), if layer.kind == LayerKind::Camera { Sense::click() } else { Sense::click_and_drag() });
        if nr.drag_started_by(egui::PointerButton::Primary) && layer.kind != LayerKind::Camera {
            app.tl_layer_drag = Some(LayerDrag { layer: layer.id, filter_root: layer_filter_root(app) });
            // A drag that starts on one of several selected layers takes them all.
            if !is_picked {
                app.run("layer.select", json!({"layer": layer.id.0}));
            }
        }
        if app.tl_layer_drag.is_some_and(|d| d.layer == layer.id || (is_picked && picked.contains(&d.layer))) {
            painter.rect_filled(left, 0.0, T.accent.gamma_multiply(0.18));
        }
        // Screen readers hear the row as a selectable item, "Ball · layer", then its toggles.
        let name = &layer.name;
        let row_name = match layer.kind {
            LayerKind::Folder => tr!("{name} · folder", name = name),
            LayerKind::Mask => tr!("{name} · mask layer", name = name),
            LayerKind::Guide => tr!("{name} · guide layer", name = name),
            LayerKind::Camera => tr!("{name} · camera layer", name = name),
            LayerKind::Armature => tr!("{name} · armature layer", name = name),
            LayerKind::Normal if masked => tr!("{name} · masked layer", name = name),
            LayerKind::Normal => tr!("{name} · layer", name = name),
        };
        let row_name = if has_selection { tr!("{row} · has selected artwork", row = row_name) } else { row_name };
        // A faded layer says so (ADR 0111): its opacity beside its name, and to screen readers.
        let faded = ((layer.shown_opacity() * 100.0).round() as u32).min(100);
        let row_name = if faded < 100 { tr!("{row} · {percent} % opacity", row = row_name, percent = faded) } else { row_name };
        if faded < 100 && !is_camera {
            painter.text(pos2(name_rect.right() - 2.0, name_rect.center().y), egui::Align2::RIGHT_CENTER, format!("{faded}%"), crate::theme::font(Type::DataSmall), T.text_faint);
        }
        a11y::control(ui, &nr, Role::Button, &row_name, Some(is_picked));
        // Ctrl+F6 lands on the active layer, or on the top row shown when it is scrolled away
        // (rows are drawn top down, so the active row, when drawn, has the last word).
        if is_active || r == first_row {
            a11y::anchor(ui, a11y::Region::Timeline, dock, &nr);
        }
        if is_active && app.tl_refocus {
            app.tl_refocus = false;
            // (Asking again would reset the focus filter that keeps the arrows here.)
            if !nr.has_focus() {
                nr.request_focus();
            }
        }
        for (r, id, salt, label, on) in [(eye, "layer.toggle_visible", "eye", tr!("Show {name}", name = name), layer.visible), (lock, "layer.toggle_lock", "lock", tr!("Lock {name}", name = name), layer.locked), (outl, "layer.toggle_outline", "outline", tr!("Outline {name}", name = name), layer.outline)].into_iter().take(if is_camera { 2 } else { 3 }) {
            let rr = ui.interact(r, ui.scope_id().with((salt, layer.id.0)), Sense::click());
            a11y::control(ui, &rr, Role::CheckBox, &label, Some(on));
            let rr = if salt == "outline" { rr.on_hover_text(tr!("View as outlines in the layer's colour (on the stage only)")) } else { rr };
            if rr.clicked() {
                app.run(id, json!({"layer": layer.id.0}));
            }
        }
        if let Some(at) = attach_t {
            let rr = ui.interact(at, ui.scope_id().with(("attach", layer.id.0)), Sense::click());
            a11y::control(ui, &rr, Role::CheckBox, &tr!("Attach {name} to camera", name = name), Some(layer.attached));
            if rr.on_hover_text(tr!("Attach Layer to Camera: the layer stays where it is on screen while the camera moves (titles, HUDs)")).clicked() {
                app.run("layer.set_attached", json!({"layer": layer.id.0}));
            }
        }
        if let Some(ot) = onion_t {
            let rr = ui.interact(ot, ui.scope_id().with(("onion", layer.id.0)), Sense::click());
            a11y::control(ui, &rr, Role::CheckBox, &tr!("Onion skin {name}", name = name), Some(layer.onion));
            if rr.on_hover_text(tr!("Onion skin this layer (Alt-click: this layer only, again: every layer)")).clicked() {
                let solo = ui.input(|inp| inp.modifiers.alt);
                if let Some(v) = app.run("layer.set_onion", json!({"layer": layer.id.0, "solo": solo})) {
                    if !app.onion.ghosts {
                        app.status_ok(tr!("Onion skin is off: turn it on in the timeline header to see the frames around the playhead"));
                    } else if solo {
                        let all = v["onion_layers"].as_array().map_or(0, Vec::len) > 1;
                        app.status_ok(if all { tr!("Onion skin on every layer again").to_string() } else { tr!("Onion skin on {name} only (Alt-click it again for every layer)", name = name) });
                    }
                }
            }
        }
        // The colour chip on the row's edge: a click opens the layer's colour (ADR 0061).
        let chip = Rect::from_min_size(left.left_top(), vec2(8.0, rh));
        let chip_r = ui.interact(chip, ui.scope_id().with(("lcolor", layer.id.0)), Sense::click());
        a11y::control(ui, &chip_r, Role::Button, &tr!("Colour of {name}", name = name), None);
        if chip_r.hovered() {
            painter.rect_filled(Rect::from_min_size(left.left_top(), vec2(7.0, rh)), 0.0, to_color32(layer.color));
        }
        let chip_r = chip_r.on_hover_text(tr!("Layer colour: its outlines and its bar on the timeline"));
        let menu_id = egui::Id::unique(("layer_colour", layer.id.0));
        if app.tl_color_open == Some(layer.id) {
            app.tl_color_open = None;
            egui::Popup::open_id(ui.ctx(), menu_id);
        }
        let shown = egui::Popup::menu(&chip_r).id(menu_id).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| color_menu(app, ui, layer.id, layer.color));
        if let Some(r) = shown {
            ui.ctx().accesskit_node_builder(r.response.id, |node| {
                node.set_role(egui::accesskit::Role::Menu);
                node.set_label(tr!("Layer colour"));
            });
        }
        if let Some(sp) = speaker {
            let rr = ui.interact(sp, ui.scope_id().with(("mute", layer.id.0)), Sense::click());
            a11y::control(ui, &rr, Role::CheckBox, &tr!("Mute {name}", name = layer.name), Some(layer.muted));
            let tip = if layer.muted { tr!("Unmute this layer's sounds") } else { tr!("Mute this layer's sounds (in playback and every export)") };
            if rr.on_hover_text(tip).clicked() {
                app.run("layer.toggle_mute", json!({"layer": layer.id.0}));
            }
        }
        // As in Animate: a click on the name makes the layer active and selects its artwork.
        // Ctrl-click adds the layer to the selected ones or takes it out, Shift-click takes
        // every layer from the active one to it (#512).
        if nr.clicked() {
            let add = ui.input(|inp| if inp.modifiers.shift { Some("range") } else if inp.modifiers.command { Some("toggle") } else { None });
            match add {
                Some(how) => pick_layers(app, json!({"layer": layer.id.0, "add": how})),
                None => {
                    app.run("layer.select", json!({"layer": layer.id.0, "select": true}));
                }
            }
        }
        // A right-click on one of the selected layers keeps them, for the menu to act on.
        if nr.secondary_clicked() && !is_picked {
            app.run("layer.select", json!({"layer": layer.id.0}));
        }
        if nr.double_clicked() {
            // On the layer's icon: Layer Properties, as in Animate; on its name: rename.
            if nr.interact_pointer_pos().is_some_and(|p| icon_rect.contains(p)) {
                crate::layer_props::open(app, Some(layer.id));
            } else {
                app.invoke("layer.rename");
            }
        }
        // The folder chevron opens and closes the folder (on top of the name's click target).
        if is_folder {
            let cr = ui.interact(chevron, ui.scope_id().with(("fold", layer.id.0)), Sense::click());
            a11y::control(ui, &cr, Role::DisclosureTriangle, &tr!("Open {name}", name = layer.name), Some(open));
            if cr.on_hover_text(if open { tr!("Close folder") } else { tr!("Open folder") }).clicked() && !app.tl_collapsed.remove(&layer.id) {
                app.tl_collapsed.insert(layer.id);
            }
        }
        nr.context_menu(|ui| {
            ui.set_min_width(200.0);
            if is_camera {
                // The camera layer: on or off, locked or not, or gone.
                for id in ["layer.rename", "layer.toggle_visible", "layer.toggle_lock"] {
                    menus::cmd_item(app, ui, id);
                }
                if ui.button(tr!("Properties…")).clicked() {
                    crate::layer_props::open(app, Some(layer.id));
                    ui.close();
                }
                ui.separator();
                if ui.button(tr!("Preview Through Camera")).clicked() {
                    app.toggle_camera_preview();
                    ui.close();
                }
                if ui.button(tr!("Remove Camera")).clicked() {
                    app.request("camera.remove", json!({}));
                    ui.close();
                }
                return;
            }
            for id in ["layer.rename", "layer.new", "layer.new_folder", "layer.delete", "modify.layers_to_symbol"] {
                menus::cmd_item(app, ui, id);
            }
            ui.separator();
            for id in ["layer.toggle_visible", "layer.toggle_lock", "layer.toggle_outline"] {
                menus::cmd_item(app, ui, id);
            }
            if layer.has_sounds() && menus::check_item(ui, tr!("Mute"), layer.muted, true) {
                app.run("layer.toggle_mute", json!({"layer": layer.id.0}));
            }
            if !is_folder && menus::check_item(ui, tr!("Onion Skin"), layer.onion, true) {
                app.run("layer.set_onion", json!({"layer": layer.id.0}));
            }
            // Opacity (ADR 0111, #279): one click for the usual values; any other in Properties.
            ui.menu_button(tr!("Opacity"), |ui| {
                let now = (layer.shown_opacity() * 100.0).round() as u32;
                for o in [100u32, 75, 50, 25, 0] {
                    if menus::check_item(ui, &format!("{o} %"), now == o, true) {
                        app.run("layer.set_opacity", json!({"layer": layer.id.0, "opacity": o}));
                    }
                }
            });
            ui.menu_button(tr!("Layer Height"), |ui| {
                for h in 1..=anicraft_engine::doc::MAX_LAYER_HEIGHT {
                    if menus::check_item(ui, &format!("{} %", u32::from(h) * 100), layer.height() == h, true) {
                        app.run("layer.set_height", json!({"layer": layer.id.0, "height": u32::from(h) * 100}));
                    }
                }
            });
            if ui.button(tr!("Properties…")).clicked() {
                crate::layer_props::open(app, Some(layer.id));
                ui.close();
            }
            // Layer parenting (ADR 0113): the layer follows the object on its parent layer.
            if layer.can_follow() {
                ui.menu_button(tr!("Parent"), |ui| crate::parenting::menu(app, ui, layer.id));
            }
            ui.separator();
            // Layer type, as check items: Mask (masks the layer below) and Masked.
            if menus::check_item(ui, tr!("Mask"), layer.kind == LayerKind::Mask, !is_folder) {
                app.request("layer.toggle_mask", json!({"layer": layer.id.0}));
            }
            let can_mask = layer.kind == LayerKind::Normal && app.s.timeline().mask_above(i).is_some();
            if menus::check_item(ui, tr!("Masked"), masked, can_mask || masked) {
                let ty = if masked { "normal" } else { "masked" };
                app.run("layer.set_type", json!({"layer": layer.id.0, "type": ty}));
            }
            // Guides: a plain guide never exports; a motion guide steers the layers it guides.
            if menus::check_item(ui, tr!("Guide"), layer.kind == LayerKind::Guide, matches!(layer.kind, LayerKind::Normal | LayerKind::Guide) && !masked && !guided) {
                let ty = if layer.kind == LayerKind::Guide { "normal" } else { "guide" };
                app.run("layer.set_type", json!({"layer": layer.id.0, "type": ty}));
            }
            let can_guide = layer.kind == LayerKind::Normal && app.s.timeline().guide_above(i).is_some();
            if menus::check_item(ui, tr!("Guided"), guided, can_guide || guided) {
                let ty = if guided { "normal" } else { "guided" };
                app.run("layer.set_type", json!({"layer": layer.id.0, "type": ty}));
            }
            if layer.kind == LayerKind::Normal && !masked && !guided {
                menus::cmd_item(app, ui, "layer.add_motion_guide");
            }
            ui.separator();
            for id in ["layer.move_up", "layer.move_down"] {
                menus::cmd_item(app, ui, id);
            }
        });

        // frame cells
        let cells = Rect::from_min_max(pos2(grid.left(), y), pos2(grid.right(), y + rh));
        let cp = painter.with_clip_rect(cells);
        if is_folder {
            // A folder has no frames: its row is a plain band across the timeline.
            cp.rect_filled(cells, 0.0, if is_active { T.row_active } else { T.panel_alt });
            let fr = ui.interact(cells, ui.scope_id().with(("fcells", layer.id.0)), Sense::click() - Sense::FOCUSABLE);
            a11y::control(ui, &fr, Role::Button, &tr!("{name} folder row", name = layer.name), None);
            if fr.clicked() && app.s.layer != layer.id {
                app.run("layer.select", json!({"layer": layer.id.0}));
            }
            painter.line_segment([row.left_bottom(), row.right_bottom()], Stroke::new(1.0, T.separator));
            continue;
        }
        cp.rect_filled(cells, 0.0, if is_active { T.row_active } else { T.panel });
        for f in first..first + visible_cols + 1 {
            let x = x_of(f);
            if (f + 1) % 5 == 0 && cell_w >= 6.0 {
                cp.rect_filled(Rect::from_min_size(pos2(x, y), vec2(cell_w, rh)), 0.0, T.cell_tint);
            }
            // Cell lines thin out with the ruler when zoomed out, so rows never turn to hatching.
            if (f + 1) % minor == 0 {
                cp.line_segment([pos2(x + cell_w - 0.5, y), pos2(x + cell_w - 0.5, y + rh)], Stroke::new(1.0, T.separator));
            }
        }
        // Spans are solid square blocks, separated by a one-pixel gap rather than outlines:
        // mint holds artwork, violet tweens, graphite is empty. Marks on them are ink.
        // Paint one set of glyphs. A draft replaces the row's keys, including
        // downstream ripple changes, but never changes the editing target.
        let preview = app.stagger.as_ref().and_then(|draft| draft.preview_row(layer.id));
        let keys = preview.map_or(&layer.keyframes, |row| &row.keys);
        let begin = keys.partition_point(|k| k.end() < first);
        for (ki, k) in keys.iter().enumerate().skip(begin).take_while(|(_, k)| k.start <= first + visible_cols) {
            let x0 = x_of(k.start);
            let x1 = x_of(k.end());
            let span = Rect::from_min_max(pos2(x0, y + 3.0), pos2(x1 - 1.0, y + rh - 3.0));
            let next_adjacent = keys.get(ki + 1).is_some_and(|n| n.start == k.end());
            let motion = k.motion.as_ref();
            let tweened = k.tween.is_some() && next_adjacent && motion.is_none();
            let empty = k.elements.is_empty();
            let fill = if motion.is_some() {
                T.tween_motion
            } else if tweened {
                if k.tween.as_ref().is_some_and(|t| t.kind == TweenKind::Shape) { T.tween_shape } else { T.tween }
            } else if empty {
                T.span_empty
            } else {
                T.span
            };
            cp.rect_filled(span, SQUARE, fill);
            if let Some(row) = preview {
                row.highlight(&cp, span, k, x_of);
            }
            let ink = |frame, normal| preview.map_or(normal, |row| row.mark(frame, empty, normal));
            let mark = ink(k.start, if empty && !tweened { T.text } else { T.ink });
            // A muted layer's waveform is faint (ADR 0039).
            let wave = if layer.muted { T.text_faint } else if empty && !tweened { T.waveform } else { mark };
            if let Some(fs) = &k.sound
                && !waveform(&cp, &app.s.doc, fs, k, span, x0, cell_w, wave)
            {
                // Still decoding (just opened): draw it when it's ready.
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
            let kc = pos2(x0 + cell_w * 0.5, y + rh * 0.5);
            let scale = if preview.is_some() { (cell_w / 10.0).min(1.0) } else { 1.0 };
            if let Some(m) = motion {
                // Property keyframes: small diamonds where any property has a key. A frame a
                // motion path point is pinned to (ADR 0049) has a larger one with a hole, as the
                // stage marks that point.
                let pins = m.live_pins();
                for f in m.key_frames().into_iter().filter(|f| *f > 0 && *f < k.duration) {
                    let c = pos2(x_of(k.start + f) + cell_w * 0.5, kc.y);
                    let pinned = pins.iter().any(|p| p.frame == f);
                    let r = ((cell_w * 0.35).clamp(2.5, 4.5) + if pinned { 1.0 } else { 0.0 }) * scale;
                    cp.add(egui::Shape::convex_polygon(vec![c + vec2(0.0, -r), c + vec2(r, 0.0), c + vec2(0.0, r), c + vec2(-r, 0.0)], ink(k.start + f, T.ink), Stroke::NONE));
                    if pinned {
                        cp.circle_filled(c, r * 0.4, T.tween_motion);
                    }
                }
            } else if tweened && k.duration > 1 {
                let end = pos2(x1 - cell_w * 0.5 - 4.0 * scale, kc.y);
                let line = ink(k.start, T.tween_line);
                cp.line_segment([kc + vec2(5.0 * scale, 0.0), end], Stroke::new(1.5, line));
                cp.add(egui::Shape::convex_polygon(vec![end + vec2(0.0, -3.5), end + vec2(5.0 * scale, 0.0), end + vec2(0.0, 3.5)], ink(k.end() - 1, T.tween_line), Stroke::NONE));
            } else if k.tween.is_some() && motion.is_none() && !next_adjacent && k.duration > 1 {
                // broken tween: dashed line
                let mut x = kc.x + 6.0;
                while x < x1 - 6.0 {
                    cp.line_segment([pos2(x, kc.y), pos2((x + 3.0).min(x1 - 6.0), kc.y)], Stroke::new(1.5, mark));
                    x += 6.0;
                }
            } else if k.duration > 1 {
                let er = Rect::from_center_size(pos2(x1 - cell_w * 0.5 - scale, kc.y + 2.0), vec2(5.0 * scale, 7.0));
                let end_mark = ink(k.end() - 1, if empty { T.text } else { T.ink });
                cp.rect_stroke(er, 0.0, Stroke::new(1.2, end_mark), StrokeKind::Inside);
            }
            if empty {
                cp.circle_stroke(kc, 3.5 * scale, Stroke::new((1.5 * scale).max(0.8), mark));
            } else {
                cp.circle_filled(kc, 4.0 * scale, mark);
            }
            // Keyframes that run actions carry an "a" after the dot (Animate puts one there too).
            let after = if k.script.is_some() {
                cp.text(kc + vec2(6.5, -1.0), Align2::LEFT_CENTER, "a", font(Type::DataSmall), mark);
                9.0
            } else {
                0.0
            };
            if !k.label.is_empty() {
                cp.text(kc + vec2(8.0 + after, -1.0), Align2::LEFT_CENTER, &k.label, font(Type::Caption), mark);
            }
        }
        // Selected frames, and where a keyframe drag would drop them.
        if let Some(sel) = app.frame_sel
            && sel.rows(&layers).is_some_and(|(a, b)| i >= a && i <= b)
        {
            let (f0, f1) = sel.frames();
            let r = Rect::from_min_max(pos2(x_of(f0), y + 1.0), pos2(x_of(f1 + 1) - 1.0, y + rh - 1.0));
            if preview.is_none() {
                cp.rect_filled(r, SQUARE, T.selection.gamma_multiply(0.28));
            }
            cp.rect_stroke(r, SQUARE, Stroke::new(2.0, T.selection), StrokeKind::Inside);
        }
        if let Some(row) = preview {
            row.accents(&cp, cells, x_of);
        }
        // Where a keyframe drag would drop them: shifted in time and, across rows, onto this row.
        if let (TlDrag::Move { by, rows_by, .. }, Some(sel)) = (app.tl_drag, app.frame_sel)
            && (by != 0 || rows_by != 0)
            && let Some((a, b)) = sel.rows(&layers)
            && let Some(src) = i64::try_from(i).ok().map(|r| r - rows_by)
            && src >= a as i64
            && src <= b as i64
        {
            let (f0, f1) = sel.frames();
            let g = Rect::from_min_max(pos2(x_of(f0), y + 1.0), pos2(x_of(f1 + 1) - 1.0, y + rh - 1.0)).translate(vec2(by as f32 * cell_w, 0.0));
            cp.rect_stroke(g, SQUARE, Stroke::new(2.0, T.text), StrokeKind::Inside);
        }
        // Span length being dragged on this row: the new end line and its length readout.
        if let TlDrag::Span { layer: lid, start, end, to } = app.tl_drag
            && lid == layer.id
        {
            // The frames gained (or given up), so the change reads as part of the span.
            let (a, b) = (x_of(end.min(to)), x_of(end.max(to)));
            let changed = Rect::from_min_max(pos2(a, y + 2.0), pos2(b - 1.0, y + rh - 2.0));
            cp.rect_filled(changed, SQUARE, if to > end { T.selection.gamma_multiply(0.35) } else { Color32::from_black_alpha(120) });
            let x = x_of(to);
            cp.line_segment([pos2(x, y + 1.0), pos2(x, y + rh - 1.0)], Stroke::new(2.0, T.text));
            let n = to - start;
            let secs = n as f32 / app.s.doc.stage.fps.max(1.0);
            let mut label = trn!("{n} frame · {secs} s", "{n} frames · {secs} s", n, secs = format!("{secs:.2}"));
            // A motion tween's keys stretch with it (Shift keeps them where they are).
            if layer.keyframe_starting_at(start).and_then(|i| layer.keyframes.get(i)).is_some_and(|k| k.motion.is_some()) {
                let how = if ui.input(|i| i.modifiers.shift) { tr!("keys stay (Shift)") } else { tr!("keys stretch") };
                label = format!("{label} · {how}");
            }
            let galley = painter.layout_no_wrap(label, font(Type::DataSmall), T.text);
            let (w, h) = (galley.rect.width(), galley.rect.height());
            // Right of the end line, or left of it where the grid ends.
            let at = if x + 12.0 + w > grid.right() { pos2(x - 12.0 - w, y + rh * 0.5) } else { pos2(x + 6.0, y + rh * 0.5) };
            let bg = Rect::from_min_size(at - vec2(3.0, h * 0.5 + 2.0), vec2(w + 6.0, h + 4.0));
            painter.rect_filled(bg, T.rc(), T.chrome);
            painter.rect_stroke(bg, T.rc(), Stroke::new(1.0, T.border), StrokeKind::Inside);
            painter.galley(bg.min + vec2(3.0, 2.0), galley, T.text);
        }
        let cr = ui.interact(cells, ui.scope_id().with(("cells", layer.id.0)), a11y::pointer_only());
        if is_active {
            // Where the active row's frames are drawn, for tests that point at them.
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("tl_geometry"), (cells, grid.left() + pad, cell_w, scroll)));
        }
        a11y::control(ui, &cr, Role::Button, &tr!("Frames of {name}", name = layer.name), None);
        if is_active {
            // Its keyframes and spans, one by one, for screen readers (ADR 0064).
            frame_nodes(app, ui, &cr, layer, x_of, y);
        }
        let shift = ui.input(|inp| inp.modifiers.shift);
        if cr.clicked() || cr.drag_started() || cr.secondary_clicked() {
            app.timeline_focus = true;
        }
        // Double-click a motion tween span: its curves open in the Motion Editor.
        if cr.double_clicked()
            && let Some(p) = cr.interact_pointer_pos()
            && layer.keyframe_at(frame_at(p.x)).is_some_and(|k| k.motion.is_some())
        {
            app.show_panel(crate::dock::Panel::MotionEditor);
        }
        // The right edge of a span is a handle: drag it to make the span longer or shorter
        // (later frames move with it, as with F5 / Shift+F5).
        // The handle lies inside the span's last frame, and past the end only where no keyframe
        // follows: the next keyframe's own cell is for selecting and dragging that keyframe
        // (#344: a press on the left of a keyframe used to resize the span before it).
        let span_end_at = |px: f32| {
            let grip = (cell_w * 0.34).min(4.0);
            layer.keyframes.iter().enumerate().find(|(n, k)| {
                let d = px - x_of(k.end());
                let after = if layer.keyframes.get(n + 1).is_some_and(|next| next.start == k.end()) { 0.0 } else { grip };
                k.end() > first && k.start <= first + visible_cols && d >= -grip && d < after
            })
            .map(|(_, k)| (k.start, k.end()))
        };
        if cr.hovered() && app.tl_drag == TlDrag::None && cr.hover_pos().and_then(|p| span_end_at(p.x)).is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if matches!(app.tl_drag, TlDrag::Span { .. }) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        // Selected frames that hold keyframes can be dragged away (as in Animate: select, then
        // drag). The hand says so before the press, and closes while they move (#344).
        if cr.hovered()
            && app.tl_drag == TlDrag::None
            && let Some(p) = cr.hover_pos()
            && span_end_at(p.x).is_none()
            && app.frame_sel.is_some_and(|s| s.contains(&layers, i, frame_at(p.x)) && s.has_keys(&layers))
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        if matches!(app.tl_drag, TlDrag::Move { .. }) {
            ui.ctx().set_cursor_icon(if ui.input(|inp| inp.modifiers.alt) { egui::CursorIcon::Copy } else { egui::CursorIcon::Grabbing });
        }
        if cr.drag_started()
            && let Some(p) = ui.input(|inp| inp.pointer.press_origin())
            && let Some((start, end)) = span_end_at(p.x)
        {
            app.playing = false;
            app.tl_drag = TlDrag::Span { layer: layer.id, start, end, to: end };
        }
        let select_here = |app: &mut App, frame: u32| {
            app.playing = false;
            if app.s.layer != layer.id {
                app.run("layer.select", json!({"layer": layer.id.0}));
            }
            app.run("timeline.goto", json!({"frame": frame}));
        };
        // The selection as it was before this press: whether a drag moves selected keyframes
        // is decided by it, not by the cell the press itself selected.
        let before_press = egui::Id::unique("tl_before_press");
        // A press puts the selection and the playhead on the cell at once, as in Animate (#561),
        // rather than on release. Not on selected keyframes (a drag moves them), with Shift or
        // Ctrl (decided on release), or on a span's end (a drag resizes it).
        if cr.is_pointer_button_down_on()
            && ui.input(|inp| inp.pointer.primary_pressed())
            && app.tl_drag == TlDrag::None
            && let Some(p) = ui.input(|inp| inp.pointer.press_origin())
        {
            ui.data_mut(|d| d.insert_temp(before_press, app.frame_sel));
            let f = frame_at(p.x);
            let m = ui.input(|inp| inp.modifiers);
            let grab = app.frame_sel.is_some_and(|s| s.contains(&layers, i, f) && s.has_keys(&layers));
            if !grab && !m.shift && !m.command && span_end_at(p.x).is_none() {
                app.set_frame_selection(Some(whole_motion_span(layer, f).unwrap_or(FrameSel::cell(layer.id, f))));
                select_here(app, f);
            }
        }
        // Press on selected frames that hold keyframes: drag them. Elsewhere: select a range.
        if cr.drag_started()
            && app.tl_drag == TlDrag::None
            && let Some(p) = ui.input(|inp| inp.pointer.press_origin())
        {
            let f = frame_at(p.x);
            let was = ui.data(|d| d.get_temp::<Option<FrameSel>>(before_press)).unwrap_or(app.frame_sel);
            let grab = was.filter(|s| s.contains(&layers, i, f) && s.has_keys(&layers));
            // A motion tween span is picked whole by a press, as in Animate, and drags away
            // whole (Ctrl starts a frame selection inside it instead).
            let span = whole_motion_span(layer, f).filter(|_| grab.is_none() && !ui.input(|inp| inp.modifiers.command));
            if grab.is_some() {
                app.tl_drag = TlDrag::Move { grab: f, by: 0, grab_row: i, rows_by: 0 };
            } else if let Some(sel) = span {
                app.set_frame_selection(Some(sel));
                app.tl_drag = TlDrag::Move { grab: f, by: 0, grab_row: i, rows_by: 0 };
                select_here(app, f);
            } else {
                app.set_frame_selection(Some(FrameSel::cell(layer.id, f)));
                app.tl_drag = TlDrag::Select;
                select_here(app, f);
                // The old artwork is let go at once, the new selected when the drag ends (#1025).
                app.invoke("edit.deselect");
                // A drag that starts on a keyframe nobody selected selects frames, as in
                // Animate. Someone who meant to move the keyframe reads how (#344).
                if layer.keyframe_starting_at(f).is_some() {
                    app.status_ok(tr!("Dragging selects frames. To move a keyframe, click it first, then drag it."));
                }
            }
        }
        if cr.dragged()
            && let Some(p) = cr.interact_pointer_pos()
        {
            let f = frame_at(p.x);
            match (app.tl_drag, app.frame_sel.as_mut()) {
                (TlDrag::Select, Some(sel)) => {
                    let r = row_at(&heights, first_row, p.y - rows_top).max(first_row);
                    let row = rows.get(r.min(rows.len().saturating_sub(1))).copied().unwrap_or(0);
                    if let Some(l) = layers.get(row) {
                        sel.head = (l.id, f);
                    }
                    // The playhead follows the selection's end as it is dragged (#561).
                    if app.s.frame != f {
                        app.run("timeline.goto", json!({"frame": f}));
                    }
                }
                (TlDrag::Move { grab, grab_row, .. }, Some(sel)) => {
                    // Never before frame 1, and only onto layers that exist.
                    let by = (i64::from(f) - i64::from(grab)).max(-i64::from(sel.frames().0));
                    // The row under the pointer, as a layer index (rows skip closed folders).
                    let vis = row_at(&heights, first_row, p.y - rows_top);
                    let row = rows.get(vis).map_or(grab_row as i64, |&li| li as i64);
                    let rows_by = match sel.rows(&layers) {
                        Some((a, b)) => (row - grab_row as i64).clamp(-(a as i64), layers.len() as i64 - 1 - b as i64),
                        None => 0,
                    };
                    app.tl_drag = TlDrag::Move { grab, by, grab_row, rows_by };
                }
                (TlDrag::Span { layer: lid, start, end, .. }, _) => {
                    // Snap to the nearest frame boundary; a span keeps at least one frame.
                    let b = ((p.x - grid.left() - pad) / cell_w + scroll).round().max(0.0) as u32;
                    app.tl_drag = TlDrag::Span { layer: lid, start, end, to: b.max(start + 1) };
                }
                _ => {}
            }
        }
        if cr.drag_stopped()
            && let TlDrag::Span { layer: lid, start, end, to } = app.tl_drag
        {
            // One step: the span's new length, its motion keys stretched in proportion (as
            // in Animate) unless Shift is held; later frames move with the end (ADR 0083).
            let keep = ui.input(|i| i.modifiers.shift);
            if to != end
                && let Some(v) = app.run("timeline.resize_span", json!({"layer": lid.0, "frame": start, "frames": to - start, "scale_keys": !keep}))
            {
                let n = to - start;
                app.status_ok(if v["scaled"] == json!(true) {
                    trn!("Stretched the tween to {n} frame, its keys in proportion — {undo} to undo", "Stretched the tween to {n} frames, its keys in proportion — {undo} to undo", n, undo = app.undo_key())
                } else {
                    trn!("The span is {n} frame long — {undo} to undo", "The span is {n} frames long — {undo} to undo", n, undo = app.undo_key())
                });
            }
            app.tl_drag = TlDrag::None;
        }
        if cr.drag_stopped() {
            if let (TlDrag::Move { by, rows_by, .. }, Some(sel)) = (app.tl_drag, app.frame_sel)
                && (by != 0 || rows_by != 0)
            {
                let (f0, f1) = sel.frames();
                let ids: Vec<u64> = sel.layers(&layers).iter().map(|l| l.0).collect();
                // Whole tween spans move whole, keeping their lengths; Alt-drag copies (ADR 0083).
                let copy = ui.input(|inp| inp.modifiers.alt);
                let (id, params) = if copy || sel.is_whole_tweens(&layers) {
                    ("timeline.move_spans", json!({"layers": ids, "from": f0, "to": f1, "by": by, "layer_by": rows_by, "copy": copy}))
                } else {
                    ("timeline.move_keyframes", json!({"layers": ids, "from": f0, "to": f1, "by": by, "layer_by": rows_by}))
                };
                if app.run(id, params).is_some() {
                    // The selection follows the frames: shifted in time and onto the target rows.
                    let shift_by = |f: u32| (i64::from(f) + by).max(0) as u32;
                    let row_of = |id: LayerId| layers.iter().position(|l| l.id == id).and_then(|r| layers.get((r as i64 + rows_by).max(0) as usize)).map_or(id, |l| l.id);
                    app.set_frame_selection(Some(FrameSel { anchor: (row_of(sel.anchor.0), shift_by(sel.anchor.1)), head: (row_of(sel.head.0), shift_by(sel.head.1)) }));
                    let n = f1 - f0 + 1;
                    // One sentence per direction; the frame count is a phrase of its own.
                    let frames = trn!("{n} frame", "{n} frames", n);
                    app.status_ok(match rows_by {
                        _ if copy => trn!("Copied {n} frame — {undo} to undo", "Copied {n} frames — {undo} to undo", n, undo = app.undo_key()),
                        0 => trn!("Moved {n} frame by {by} — {undo} to undo", "Moved {n} frames by {by} — {undo} to undo", n, by = format!("{by:+}"), undo = app.undo_key()),
                        r if r < 0 => trn!("Moved {frames} {n} layer up — {undo} to undo", "Moved {frames} {n} layers up — {undo} to undo", r.unsigned_abs(), frames = frames, undo = app.undo_key()),
                        r => trn!("Moved {frames} {n} layer down — {undo} to undo", "Moved {frames} {n} layers down — {undo} to undo", r.unsigned_abs(), frames = frames, undo = app.undo_key()),
                    });
                    app.run("timeline.goto", json!({"frame": shift_by(app.s.frame)}));
                    if rows_by != 0
                        && let Some(&top) = sel.layers(&layers).first()
                    {
                        let target = row_of(top);
                        app.run("layer.select", json!({"layer": target.0}));
                    }
                }
            }
            if matches!(app.tl_drag, TlDrag::Select | TlDrag::Move { .. }) {
                // What the drag itself said (the move hint, or what moved) stays: the
                // selection count joins it instead of replacing it.
                let said = app.status.as_ref().filter(|s| !s.error).map(|s| s.text.clone());
                select_frame_art(app);
                if let (Some(said), Some(status)) = (said, app.status.as_ref()) && status.text != said {
                    let text = format!("{said} {}", status.text);
                    app.status_ok(text);
                }
            }
            app.tl_drag = TlDrag::None;
        }
        if cr.clicked()
            && let Some(p) = cr.interact_pointer_pos()
        {
            app.restored_stagger = None;
            let f = frame_at(p.x);
            let ctrl = ui.input(|inp| inp.modifiers.command);
            match app.frame_sel.as_mut() {
                Some(sel) if shift => sel.head = (layer.id, f),
                // A click on a motion tween picks the whole span (Ctrl-click: one frame).
                _ => app.frame_sel = Some(whole_motion_span(layer, f).filter(|_| !ctrl).unwrap_or(FrameSel::cell(layer.id, f))),
            }
            select_here(app, f);
            select_frame_art(app);
        }
        // Right-click: keep a selection under the pointer, else select that frame; then offer
        // the frame actions (which act on the selection).
        if cr.secondary_clicked()
            && let Some(p) = cr.interact_pointer_pos()
        {
            let f = frame_at(p.x);
            if !app.frame_sel.is_some_and(|s| s.contains(&layers, i, f)) {
                app.set_frame_selection(Some(FrameSel::cell(layer.id, f)));
                select_here(app, f);
                select_frame_art(app);
            } else {
                app.playing = false;
            }
        }
        cr.context_menu(|ui| {
            ui.set_min_width(220.0);
            let here = app.s.active_layer().and_then(|l| l.keyframe_at(app.s.frame));
            let motion = here.is_some_and(|k| k.motion.is_some());
            let tween = here.and_then(|k| k.tween.as_ref()).map(|t| t.kind);
            if motion {
                menus::cmd_item(app, ui, "timeline.create_tween");
                menus::cmd_item(app, ui, "timeline.remove_tween");
            } else if let Some(kind) = tween {
                menus::cmd_item(app, ui, "timeline.create_motion_tween");
                menus::cmd_item(app, ui, if kind == TweenKind::Shape { "timeline.create_tween" } else { "timeline.create_shape_tween" });
                menus::cmd_item(app, ui, "timeline.remove_tween");
            } else {
                menus::cmd_item(app, ui, "timeline.create_motion_tween");
                menus::cmd_item(app, ui, "timeline.create_tween");
                menus::cmd_item(app, ui, "timeline.create_shape_tween");
                if app.frame_sel.is_some_and(|s| s.has_tweens(&app.s.timeline().layers)) {
                    menus::cmd_item(app, ui, "timeline.remove_tween");
                }
            }
            ui.separator();
            for id in ["timeline.insert_frame", "timeline.remove_frame", "timeline.insert_keyframe", "timeline.insert_blank_keyframe", "timeline.clear_keyframe"] {
                menus::cmd_item(app, ui, id);
            }
            ui.separator();
            for id in ["timeline.cut_frames", "timeline.copy_frames", "timeline.paste_frames"] {
                menus::cmd_item(app, ui, id);
            }
            for id in ["timeline.reverse_frames", "timeline.convert_to_frame_by_frame", crate::stagger_ui::COMMAND] {
                menus::cmd_item(app, ui, id);
            }
            let here = app.s.active_layer().and_then(|l| l.keyframe_at(app.s.frame));
            // A sound on these frames: cut it at the playhead, or shape it (ADR 0039, 0140).
            if here.is_some_and(|k| k.sound.is_some()) {
                ui.separator();
                menus::cmd_item(app, ui, "sound.split");
                if ui.button(tr!("Edit Envelope…")).clicked() {
                    crate::envelope::open(app);
                    ui.close();
                }
            }
            if motion {
                ui.separator();
                if ui.button(tr!("Motion Editor")).clicked() {
                    app.show_panel(crate::dock::Panel::MotionEditor);
                    ui.close();
                }
                ui.separator();
                let (split, join) = motion_cuts(app);
                if ui.add_enabled(split, egui::Button::new(tr!("Split Motion"))).clicked() {
                    split_motion(app);
                    ui.close();
                }
                if ui.add_enabled(join.is_some(), egui::Button::new(tr!("Join Motion"))).clicked() {
                    join_motion(app, join);
                    ui.close();
                }
                return;
            }
            if tween.is_some() {
                ui.separator();
                // Eases (ADR 0081): the window, and an ease carried from one tween to another.
                if ui.button(tr!("Edit Ease…")).clicked() {
                    crate::ease_editor::open_here(app);
                    ui.close();
                }
                menus::cmd_item(app, ui, "ease.copy");
                if app.s.ease_clipboard.is_some() {
                    menus::cmd_item(app, ui, "ease.paste");
                }
            }
        });
        painter.line_segment([row.left_bottom(), row.right_bottom()], Stroke::new(1.0, T.separator));
    }
    // The parenting view's tree, and a dot being dragged to its new parent (ADR 0113).
    if parent_col.is_some() {
        let list = Rect::from_min_max(pos2(body.left(), rows_top), pos2(grid.left(), rows_bottom));
        crate::parenting::finish(app, ui, &painter, &tl_now, &parent_dots, &drop_rows, list);
    } else {
        app.tl_parent_drag = None;
    }
    app.tl_parent_dots = parent_dots;
    // A layer dragged by its name (#407): a line shows where it will land, a folder lights up
    // when it goes inside. Released there it moves in one undo step; Esc, or a release away
    // from the layers, leaves it where it was.
    if let Some(drag) = app.tl_layer_drag {
        let dragged = drag.layer;
        let (pointer, down, cancel) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down(), i.key_pressed(egui::Key::Escape)));
        let index_of = |id: LayerId| tl_now.layers.iter().position(|l| l.id == id);
        // One of several selected layers takes the others along (#512).
        let moving: Vec<LayerId> = if picked.contains(&dragged) { picked.clone() } else { vec![dragged] };
        let targets: Vec<DropRow> = drop_rows
            .iter()
            .enumerate()
            .filter_map(|(n, (rect, id))| {
                let i = index_of(*id)?;
                let next = drop_rows.get(n + 1).map(|(_, c)| *c);
                Some(DropRow {
                    top: rect.top(),
                    bottom: rect.bottom(),
                    id: *id,
                    folder: tl_now.layers.get(i).is_some_and(|l| l.kind == LayerKind::Folder),
                    first_child: next.filter(|c| index_of(*c).is_some_and(|ci| tl_now.is_inside(ci, *id))),
                    dragged: moving.iter().any(|m| *id == *m || tl_now.is_inside(i, *m)),
                })
            })
            .collect();
        let over = pointer.filter(|p| p.x >= body.left() && p.x < grid.left() && p.y >= ruler.top() && p.y <= body.bottom());
        let target = over.and_then(|p| layer_drop(&targets, p.y));
        if cancel || index_of(dragged).is_none() {
            app.tl_layer_drag = None;
        } else if !down {
            app.tl_layer_drag = None;
            if let Some(t) = target {
                let mut p = t.params(dragged);
                if let [_, _, ..] = moving.as_slice() {
                    p["layers"] = json!(moving.iter().map(|l| l.0).collect::<Vec<_>>());
                }
                if let Some(n) = app.run("layer.move", p).and_then(|v| v["moved"].as_u64()) {
                    app.status_ok(trn!("Moved {n} layer — {undo} to undo", "Moved {n} layers — {undo} to undo", n, undo = app.undo_key()));
                }
            }
        } else {
            ui.ctx().set_cursor_icon(if target.is_some() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::NoDrop });
            let row_of = |id: LayerId| targets.iter().find(|r| r.id == id);
            let indent = |id: LayerId| body.left() + 8.0 + index_of(id).map_or(0, |i| tl_now.depth(i)) as f32 * INDENT;
            let line = |x: f32, y: f32| {
                let y = y.clamp(rows_top + 1.0, rows_bottom - 1.0);
                painter.circle_filled(pos2(x, y), 3.0, T.accent);
                painter.line_segment([pos2(x, y), pos2(grid.left(), y)], Stroke::new(2.0, T.accent));
            };
            match target {
                Some(LayerDrop::Before(id)) => {
                    if let Some(r) = row_of(id) {
                        line(indent(id), r.top);
                    }
                }
                Some(LayerDrop::After(id)) => {
                    if let Some(r) = row_of(id) {
                        line(indent(id), r.bottom);
                    }
                }
                Some(LayerDrop::Into(id)) => {
                    if let Some(r) = row_of(id) {
                        painter.rect_stroke(Rect::from_min_max(pos2(body.left(), r.top), pos2(grid.left(), r.bottom)), 0.0, Stroke::new(2.0, T.accent), StrokeKind::Inside);
                    }
                }
                None => {}
            }
            // Near the top or bottom edge the list scrolls, so any row can be reached.
            if let Some(p) = over {
                let edge = base_h * 0.5;
                if p.y < rows_top + edge {
                    app.tl_vscroll = (app.tl_vscroll - 0.15).max(0.0);
                } else if p.y > rows_bottom - edge {
                    app.tl_vscroll += 0.15;
                }
            }
            ui.ctx().request_repaint();
        }
    }

    // The line between the layers and the frames drags (#384): narrower gives the frames more
    // room, as in Animate; a double-click puts it back. Kept in the preferences.
    {
        let split = Rect::from_min_max(pos2(grid.left() - 2.0, body.top()), pos2(grid.left() + 3.0, rows_bottom));
        let sid = ui.scope_id().with("layer_column_split");
        let sr = ui.interact(split, sid, Sense::click_and_drag());
        ui.ctx().accesskit_node_builder(sid, |node| {
            node.set_role(egui::accesskit::Role::Splitter);
            node.set_label(tr!("Resize the layer names and the frames"));
        });
        if (sr.hovered() || sr.dragged()) && app.tl_layer_drag.is_none() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            painter.rect_filled(Rect::from_center_size(pos2(grid.left(), split.center().y), vec2(2.0, split.height())), 0.0, T.accent);
        }
        let range = crate::prefs::LAYER_W_RANGE;
        if sr.dragged()
            && let Some(p) = sr.interact_pointer_pos()
        {
            app.tl_layer_w_drag = Some((p.x - body.left() - parent_w).clamp(*range.start(), *range.end()));
        }
        let set = if sr.double_clicked() {
            app.tl_layer_w_drag = None;
            Some(crate::prefs::LAYER_W_DEFAULT)
        } else if sr.drag_stopped() {
            app.tl_layer_w_drag.take()
        } else {
            None
        };
        if let Some(w) = set.filter(|w| (*w - app.prefs.timeline_layer_w).abs() > 0.01) {
            let mut p = app.prefs.clone();
            p.timeline_layer_w = w;
            let ctx = ui.ctx().clone();
            app.set_prefs(&ctx, p);
        }
    }

    // Layout lines: layer list | frame grid, and the header above.
    painter.line_segment([pos2(grid.left(), body.top()), pos2(grid.left(), body.bottom())], Stroke::new(1.0, T.border));
    painter.line_segment([body.left_top(), body.right_top()], Stroke::new(1.0, T.border));

    // end-of-timeline marker
    let end_x = x_of(frames_total);
    if end_x > grid.left() && end_x < grid.right() {
        painter.line_segment([pos2(end_x, rows_top), pos2(end_x, body.bottom())], Stroke::new(1.0, T.text_faint.gamma_multiply(0.5)));
    }

    // playhead
    let px = x_of(app.s.frame);
    if px + cell_w > grid.left() && px < grid.right() {
        // The same pixel as the ruler tick for this frame.
        let cx = frame_center(px, cell_w);
        // The flag fits its number (a button's state name on its state frames); it never grows
        // with the zoom.
        let state = states.and_then(|s| s.get(app.s.frame as usize).copied());
        let (label, role) = state.map_or_else(|| ((app.s.frame + 1).to_string(), Type::DataSmall), |n| (n.to_string(), Type::Caption));
        let tw = painter.layout_no_wrap(label.clone(), font(role), T.ink).rect.width();
        let head = Rect::from_center_size(pos2(cx, ruler.center().y), vec2((tw + 8.0).max(HEAD_W), RULER_H - 4.0));
        // The frame's band, centred on the same pixel column as the line and the flag: an odd
        // whole-pixel width around a half-pixel centre puts both edges on pixel boundaries,
        // equally far from the line.
        let band = (cell_w.round() as i32 | 1) as f32;
        painter.with_clip_rect(grid).rect_filled(Rect::from_min_max(pos2(cx - band * 0.5, rows_top), pos2(cx + band * 0.5, body.bottom())), 0.0, T.playhead.gamma_multiply(0.12));
        painter.with_clip_rect(grid).line_segment([pos2(cx, ruler.bottom()), pos2(cx, body.bottom())], Stroke::new(1.5, T.playhead));
        painter.with_clip_rect(grid).rect_filled(head, T.rc(), T.playhead);
        painter.with_clip_rect(grid).text(head.center(), Align2::CENTER_CENTER, label, font(role), T.ink);
    }

    app.drop.timeline = Some(crate::drop::TimelineGeo { rows: drop_rows, cells_left: grid.left(), x0: grid.left() + pad - scroll * cell_w, cell_w });

    // footer buttons for layers
    let footer = Rect::from_min_max(pos2(body.left(), body.bottom() - FOOTER_H), pos2(grid.left(), body.bottom()));
    if n_layers > rows_visible {
        let more = trn!("{first}–{last} of {n} layer", "{first}–{last} of {n} layers", n_layers, first = first_row + 1, last = (first_row + rows_visible).min(n_layers));
        // In the "Layers" header row, never over a layer row, and in the gap between the
        // parenting toggle and the buttons that head the columns (#523, outside PR #535). In a
        // column too narrow for it, the heading says it on hover and to screen readers.
        let tint = color(Type::Caption);
        let label = painter.layout_no_wrap(more.clone(), font(Type::Caption), tint);
        let (lw, lh) = (label.rect.width(), label.rect.height());
        let at = pos2(all_layers_head(2.0).left() - 4.0 - lw, ruler.center().y - lh * 0.5);
        let fits = layer_count_fits(at.x, only_toggle.right());
        let label_rect = Rect::from_min_max(at, pos2(at.x + lw, at.y + lh));
        if fits {
            painter.galley(at, label, tint);
        }
        let fallback = if show_heading {
            heading
        } else {
            Rect::from_min_max(pos2(only_toggle.right() + 1.0, ruler.top()), pos2((eye_left - 1.0).max(only_toggle.right() + 2.0), ruler.bottom()))
        };
        let response = ui.interact(if fits { label_rect } else { fallback }, ui.scope_id().with("layer_range"), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(Role::Label, true, &more));
        if !fits {
            response.on_hover_text(more);
        }
    }
    {
        painter.rect_filled(footer, 0.0, T.panel_alt);
        painter.line_segment([footer.left_top(), footer.right_top()], Stroke::new(1.0, T.border));
        // Creation and deletion on the left, layer ordering on the right.
        let footer_button = |ui: &mut egui::Ui, icon: Icon, tip: &str, enabled: bool| -> bool {
            let (r, resp) = ui.allocate_exact_size(vec2(TARGET, TARGET), if enabled { Sense::click() } else { Sense::hover() });
            if enabled && resp.hovered() {
                ui.painter().rect_filled(r, T.rc(), T.hover);
            }
            let colour = if !enabled {
                T.text_faint
            } else if resp.hovered() {
                T.icon_hot
            } else {
                T.icon
            };
            icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(16.0, 16.0)), icon, colour);
            a11y::control(ui, &resp, Role::Button, tip, None);
            resp.on_hover_text(tip).clicked()
        };
        let gap = 2.0;
        // At the narrowest width, keep all five targets and a gap between the groups.
        let required = 5.0 * TARGET + 5.0 * gap;
        let inset = ((footer.width() - required) * 0.5).clamp(0.0, 6.0);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(footer.shrink2(vec2(inset, 4.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        child.spacing_mut().item_spacing.x = gap;
        if footer_button(&mut child, Icon::Plus, tr!("New layer"), true) {
            app.run("layer.new", json!({}));
        }
        if footer_button(&mut child, Icon::FolderPlus, tr!("New folder above the active layer (several selected layers go into it)"), true) {
            app.request("layer.new_folder", json!({}));
        }
        if footer_button(&mut child, Icon::Trash, tr!("Delete layer"), layers.len() > 1) {
            app.request("layer.delete", json!({}));
        }
        child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (icon, id, tip) in [
                (Icon::ChevronDown, "layer.move_down", tr!("Move layer down")),
                (Icon::ChevronUp, "layer.move_up", tr!("Move layer up")),
            ] {
                if footer_button(ui, icon, tip, true) {
                    app.request(id, json!({}));
                }
            }
        });
    }

    let ui = navigation.as_mut().unwrap_or(ui);
    // Horizontal scrollbar under the frames: the thumb is the visible part of the timeline.
    let bar = Rect::from_min_max(pos2(grid.left(), body.bottom() - FOOTER_H), body.right_bottom());
    painter.rect_filled(bar, 0.0, T.panel_alt);
    painter.line_segment([bar.left_top(), bar.right_top()], Stroke::new(1.0, T.border));
    // Frame zoom and Frame View at the bar's right end, as Animate has them; the scroll track
    // takes the rest.
    let zoom_area = Rect::from_min_max(pos2((bar.right() - ZOOM_W).max(bar.left()), bar.top()), bar.right_bottom());
    let bar = Rect::from_min_max(bar.left_top(), pos2(zoom_area.left(), bar.bottom()));
    let track = bar.shrink2(vec2(10.0, (FOOTER_H - 12.0) * 0.5));
    let content = (scroll_extent + 30).max(visible_cols) as f32;
    let frac = (visible_cols as f32 / content).clamp(0.05, 1.0);
    let thumb_w = (track.width() * frac).max(TARGET);
    let travel = (track.width() - thumb_w).max(1.0);
    let max_s = (content - visible_cols as f32).max(0.0);
    let t = if max_s > 0.0 { (app.tl_scroll / max_s).clamp(0.0, 1.0) } else { 0.0 };
    let thumb = Rect::from_min_size(pos2(track.left() + t * travel, track.top()), vec2(thumb_w, track.height()));
    let sr = ui.interact(bar, ui.scope_id().with("tl_hscroll"), a11y::pointer_only());
    a11y::control(ui, &sr, Role::ScrollBar, tr!("Scroll the timeline"), None);
    if sr.dragged() && max_s > 0.0 {
        app.tl_scroll = (app.tl_scroll + sr.drag_delta().x / travel * max_s).clamp(0.0, max_s);
    } else if sr.clicked()
        && let Some(p) = sr.interact_pointer_pos()
        && max_s > 0.0
    {
        // A click on the track pages to that spot.
        app.tl_scroll = (((p.x - track.left() - thumb_w * 0.5) / travel) * max_s).clamp(0.0, max_s);
    }
    painter.rect_filled(track, T.rc(), T.field);
    painter.rect_filled(thumb, T.rc(), if sr.hovered() || sr.dragged() { T.control_edge } else { T.hover });
    sr.on_hover_text(tr!("Scroll the timeline (or Shift+wheel anywhere over it)"));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(zoom_area.shrink2(vec2(6.0, 4.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
    frame_view_button(app, &mut child);
    let mut pct = app.tl_cell_w / CELL_DEFAULT * 100.0;
    let (lo, hi) = (CELL_RANGE.start() / CELL_DEFAULT * 100.0, CELL_RANGE.end() / CELL_DEFAULT * 100.0);
    child.spacing_mut().slider_width = 56.0;
    let r = with_type(&mut child, Type::Data, |ui| a11y::slider(ui, &mut pct, lo..=hi, tr!("Frame zoom"), a11y::SliderLook { suffix: " %", max_decimals: Some(0), logarithmic: true, ..Default::default() }));
    if r.on_hover_text(tr!("Frame zoom: frame width (Ctrl+wheel over the frames)")).changed() {
        app.tl_cell_w = (pct / 100.0 * CELL_DEFAULT).clamp(*CELL_RANGE.start(), *CELL_RANGE.end());
    }
}

/// The layer colour popup (a click on a layer's colour chip, ADR 0061): the layer colours as
/// swatches, and a picker for any other (a drag in it is one undo step).
fn color_menu(app: &mut App, ui: &mut egui::Ui, layer: LayerId, color: anicraft_engine::doc::Rgba) {
    use anicraft_engine::doc::Rgba;
    ui.set_min_width(200.0);
    ui.label(text(Type::Caption, tr!("Layer colour")));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        ui.set_max_width(6.0 * 24.0);
        for hex in anicraft_engine::LAYER_COLORS {
            let c = Rgba::hex(hex);
            let (r, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
            ui.painter().rect_filled(r, T.rc(), to_color32(c));
            if c.to_hex() == color.to_hex() {
                ui.painter().rect_stroke(r, T.rc(), Stroke::new(2.0, T.text), StrokeKind::Outside);
            } else if resp.hovered() {
                ui.painter().rect_stroke(r, T.rc(), Stroke::new(1.0, T.text_dim), StrokeKind::Outside);
            }
            a11y::control(ui, &resp, Role::Button, &tr!("Layer colour {hex}", hex = c.to_hex()), Some(c.to_hex() == color.to_hex()));
            if resp.clicked() {
                app.run("layer.set_color", json!({"layer": layer.0, "color": c.to_hex()}));
            }
        }
    });
    ui.separator();
    // Any other colour: typed as hex, or picked in Layer Properties.
    ui.horizontal(|ui| {
        let id = ui.scope_id().with(("layer_hex", layer.0));
        let mut hex = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_else(|| color.to_hex());
        let r = with_type(ui, Type::Data, |ui| ui.add(egui::TextEdit::singleline(&mut hex).desired_width(72.0).char_limit(9))).named(tr!("Layer colour as hex"));
        if r.changed() {
            ui.data_mut(|d| d.insert_temp(id, hex.clone()));
        }
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            ui.data_mut(|d| d.remove::<String>(id));
            let typed = if hex.starts_with('#') { hex.trim().to_string() } else { format!("#{}", hex.trim()) };
            app.run("layer.set_color", json!({"layer": layer.0, "color": typed}));
        }
        if ui.button(tr!("More…")).on_hover_text(tr!("Pick any colour in Layer Properties")).clicked() {
            crate::layer_props::open(app, Some(layer));
            ui.close();
        }
    });
}

const FRAME_VIEW_MENU: &str = "tl_frame_view";

/// The timeline's Frame View menu (ADR 0061), as in Animate: frame widths Tiny to Large (the
/// zoom slider beside it sets any width between) and Short rows. View state.
fn frame_view_button(app: &mut App, ui: &mut egui::Ui) {
    let id = egui::Id::unique(FRAME_VIEW_MENU);
    let (rect, resp) = ui.allocate_exact_size(vec2(TARGET, TARGET), Sense::click());
    let hot = resp.hovered() || egui::Popup::is_id_open(ui.ctx(), id);
    ui.painter().rect_filled(rect, T.rc(), if hot { T.header } else { Color32::TRANSPARENT });
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), Icon::Layer, if hot { T.icon_hot } else { T.icon });
    a11y::control(ui, &resp, Role::Button, tr!("Frame view"), None);
    let resp = resp.on_hover_text(tr!("Frame view: frame width and row height"));
    if std::mem::take(&mut app.tl_frame_view_open) {
        egui::Popup::open_id(ui.ctx(), id);
    }
    let shown = egui::Popup::menu(&resp).id(id).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_min_width(160.0);
        for (name, w) in FRAME_WIDTHS {
            if menus::check_item(ui, crate::i18n::t(name), (app.tl_cell_w - w).abs() < 0.01, true) {
                app.tl_cell_w = w;
            }
        }
        ui.separator();
        if menus::check_item(ui, tr!("Short"), app.prefs.timeline_short_rows, true) {
            let mut p = app.prefs.clone();
            p.timeline_short_rows = !p.timeline_short_rows;
            let ctx = ui.ctx().clone();
            app.set_prefs(&ctx, p);
        }
    });
    // egui leaves the popup's own surface without a role or name.
    if let Some(r) = shown {
        ui.ctx().accesskit_node_builder(r.response.id, |node| {
            node.set_role(egui::accesskit::Role::Menu);
            node.set_label(tr!("Frame view"));
        });
    }
}

/// While the timeline has the keyboard, says where the playhead went (through the status bar,
/// a live region): "Frame 12 · Ball · Frames 1–24: keyframe · motion tween". Quiet while playing,
/// and on the frame the focus arrived at (Ctrl+F6 has just said the panel).
pub fn announce(app: &mut App, ctx: &egui::Context) {
    let focused = ctx.memory(|m| m.focused().is_some()) && a11y::focused_region(ctx) == Some(a11y::Region::Timeline);
    let now = (app.s.layer, app.s.frame);
    if !focused || app.playing {
        app.tl_heard = if focused { Some(now) } else { None };
        return;
    }
    if app.tl_heard.is_some_and(|h| h != now) {
        let Some(layer) = app.s.timeline().layer(now.0) else { return };
        let what = frame_text(layer, now.1).unwrap_or_else(|| tr!("no frame").to_string());
        let msg = tr!("Frame {frame} · {layer} · {what}", frame = now.1 + 1, layer = layer.name, what = what);
        app.status_ok(msg);
    }
    app.tl_heard = Some(now);
}

/// Most spans of the active layer listed one by one; the rest are summed up.
pub const MAX_SPAN_NODES: usize = 1_000;

/// What a span is, as a screen reader hears it: "Frames 1–24: keyframe · motion tween · label
/// “walk”". `next_adjacent`: the next keyframe starts where this one ends (a tween reaches it).
pub fn span_text(k: &anicraft_engine::doc::Keyframe, next_adjacent: bool) -> String {
    let (a, b) = (k.start + 1, k.end());
    let frames = if k.duration <= 1 { tr!("Frame {a}", a = a) } else { tr!("Frames {a}–{b}", a = a, b = b) };
    let mut parts: Vec<String> = vec![if k.elements.is_empty() { tr!("blank keyframe").to_string() } else { tr!("keyframe").to_string() }];
    if k.motion.is_some() {
        parts.push(tr!("motion tween").to_string());
    } else if let Some(t) = &k.tween {
        parts.push(match (t.kind, next_adjacent) {
            (_, false) => tr!("broken tween").to_string(),
            (TweenKind::Shape, true) => tr!("shape tween").to_string(),
            (TweenKind::Classic, true) => tr!("classic tween").to_string(),
        });
    }
    if !k.label.is_empty() {
        parts.push(tr!("label “{label}”", label = k.label));
    }
    if k.sound.is_some() {
        parts.push(tr!("sound").to_string());
    }
    if k.script.is_some() {
        parts.push(tr!("actions").to_string());
    }
    tr!("{frames}: {what}", frames = frames, what = parts.join(" · "))
}

/// The span of `layer` at `frame`, described (`None`: no frame there).
pub fn frame_text(layer: &Layer, frame: u32) -> Option<String> {
    let ki = layer.keyframes.iter().position(|k| k.covers(frame))?;
    let k = layer.keyframes.get(ki)?;
    Some(span_text(k, layer.keyframes.get(ki + 1).is_some_and(|n| n.start == k.end())))
}

/// The active layer's spans as a list under its frame grid's node: each says its frames, what
/// is there and its tween; the one under the playhead is selected; a reader's click acts as
/// a click on the span's first frame does.
fn frame_nodes(app: &mut App, ui: &mut egui::Ui, grid: &egui::Response, layer: &Layer, x_of: impl Fn(u32) -> f32, y: f32) {
    use egui::accesskit::{Action, Role};
    let ctx = ui.ctx().clone();
    let child = ui.new_child(egui::UiBuilder::new().id_salt(("frame_list", layer.id.0)).accessibility_parent(grid.id).max_rect(grid.rect).sense(Sense::hover()));
    let ak = |r: Rect| egui::accesskit::Rect { x0: r.min.x.into(), y0: r.min.y.into(), x1: r.max.x.into(), y1: r.max.y.into() };
    let preview = app.stagger.as_ref().and_then(|d| d.preview_row(layer.id));
    let keys = preview.map_or(&layer.keyframes, |row| &row.keys);
    // The cached neighbours establish adjacency, but aren't part of the visible preview list.
    let begin = if preview.is_some() { keys.partition_point(|k| x_of(k.end()) <= grid.rect.left()) } else { 0 };
    let end = if preview.is_some() { keys.partition_point(|k| x_of(k.start) < grid.rect.right()) } else { keys.len() };
    let total = end.saturating_sub(begin);
    ctx.accesskit_node_builder(child.unique_id(), |n| {
        n.set_role(Role::List);
        n.set_label(trn!("{n} keyframe span on {name}", "{n} keyframe spans on {name}", total, name = layer.name));
        n.set_bounds(ak(grid.rect));
    });
    let mut goto = None;
    for (ki, k) in keys.iter().enumerate().skip(begin).take(total.min(MAX_SPAN_NODES)) {
        let id = child.unique_id().with(("span", k.start));
        let r = Rect::from_min_max(pos2(x_of(k.start), y), pos2(x_of(k.end()), y + ROW_H)).intersect(grid.rect);
        child.interact(Rect::from_center_size(r.center(), egui::Vec2::ZERO), id, Sense::hover());
        let next_adjacent = keys.get(ki + 1).is_some_and(|n| n.start == k.end());
        let name = span_text(k, next_adjacent);
        ctx.accesskit_node_builder(id, |n| {
            n.set_role(Role::ListItem);
            n.set_label(name);
            n.set_selected(k.covers(app.s.frame));
            if r.is_positive() {
                n.set_bounds(ak(r));
            }
            n.set_position_in_set(ki - begin + 1);
            n.set_size_of_set(total);
            if app.stagger.is_none() {
                n.add_action(Action::Click);
            }
        });
        if ctx.input(|i| i.has_accesskit_action_request(id, Action::Click)) {
            goto = Some(k.start);
        }
    }
    if total > MAX_SPAN_NODES {
        let id = child.unique_id().with("more");
        child.interact(Rect::from_center_size(grid.rect.center(), egui::Vec2::ZERO), id, Sense::hover());
        ctx.accesskit_node_builder(id, |n| {
            n.set_role(Role::Label);
            n.set_label(trn!("{n} more span is not listed: go there with , and . or Home and End", "{n} more spans are not listed: go there with , and . or Home and End", total - MAX_SPAN_NODES));
        });
    }
    if let Some(f) = goto {
        app.playing = false;
        app.timeline_focus = true;
        app.frame_sel = Some(whole_motion_span(layer, f).unwrap_or(FrameSel::cell(layer.id, f)));
        app.run("timeline.goto", json!({"frame": f}));
        select_frame_art(app);
    }
}


/// Engine param for an easing preset.
/// A keyframe's sound over its span: the waveform from the keyframe on, repeated as the sound
/// repeats, as far as the span reaches (all a stream sound plays; an event sound plays on past
/// it), shaped by its effect's envelope (the louder channel's level). One line per point
/// column, from the lowest to the highest sample under it. `false` while the sound is still
/// being decoded.
#[allow(clippy::too_many_arguments)]
fn waveform(p: &egui::Painter, doc: &anicraft_engine::doc::Document, fs: &anicraft_engine::doc::FrameSound, k: &anicraft_engine::doc::Keyframe, span: Rect, x0: f32, cell_w: f32, color: Color32) -> bool {
    let Some(snd) = doc.sound(fs.sound) else { return true };
    let Some(dec) = snd.decoded_if_ready() else { return false };
    let len = dec.peaks.frames() as u64;
    if len == 0 || cell_w <= 0.0 {
        return true;
    }
    let env = (!fs.effect.is_none()).then(|| fs.effect.points(fs.heard_seconds(snd, k.duration, doc.frame_count().saturating_sub(k.start), doc.stage.fps)));
    let rate = f64::from(dec.pcm.rate.max(1));
    // The part between its in and out points is what repeats (ADR 0140).
    let (first, part) = fs.window(len);
    let lead = fs.offset(len);
    if part == 0 {
        return true;
    }
    let total = if fs.looping { u64::MAX } else { part.saturating_mul(u64::from(fs.repeat.max(1))).saturating_sub(lead) };
    let per_point = f64::from(dec.pcm.rate) / f64::from(doc.stage.fps.max(1.0)) / f64::from(cell_w);
    let clip = p.clip_rect().intersect(span.shrink2(vec2(0.0, 1.0)));
    let (cy, h) = (clip.center().y, clip.height() * 0.5);
    let stroke = Stroke::new(1.0, color);
    let mut x = clip.left().floor().max(span.left());
    while x < clip.right() {
        let a = (f64::from(x - x0) * per_point).max(0.0) as u64;
        let b = (f64::from(x + 1.0 - x0) * per_point).max(0.0) as u64 + 1;
        if a >= total {
            break;
        }
        let b = b.min(total);
        // The source frames under this column, within one play of the sound.
        if let Some((lo, hi)) = crate::envelope::heard_range(&dec.peaks, (first, part, lead), a, b) {
            let g = env.as_deref().map_or(1.0, |pts| {
                let (l, r) = crate::envelope::level_at(pts, a as f64 / rate);
                l.max(r)
            });
            let (top, bottom) = (cy - (hi * g).clamp(-1.0, 1.0) * h, cy - (lo * g).clamp(-1.0, 1.0) * h);
            p.line_segment([pos2(x + 0.5, top.min(cy - 0.5)), pos2(x + 0.5, bottom.max(cy + 0.5))], stroke);
        }
        x += 1.0;
    }
    true
}

/// An ease's name in the interface language: the presets and "Custom" are catalog strings, a
/// classic ease's strength is filled in, a free Bézier's numbers are data.
/// The names of a button's four state frames, while a button is open for editing (ADR 0057).
pub fn button_states(app: &App) -> Option<[&'static str; 4]> {
    let open = app.s.editing_symbol().and_then(|id| app.s.doc.symbol(id))?;
    (open.kind == anicraft_engine::doc::SymbolKind::Button).then(|| [trc!("button state", "Up"), trc!("button state", "Over"), trc!("button state", "Down"), trc!("button state", "Hit")])
}

/// The timeline header, left to right: transport, readouts, frame and tween buttons.
/// The frame rate as the header shows it: whole rates without decimals ("24 fps"), others
/// with as many as they need ("29.97 fps", "12.5 fps").
fn fps_label(fps: f32) -> String {
    let s = format!("{fps:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s} fps")
}

/// Side padding of the header's frame and frame-rate fields (points).
const FIELD_PAD: f32 = 3.0;

/// A typed frame rate: the number, with or without "fps" after it.
fn parse_fps(s: &str) -> Option<f64> {
    s.trim().trim_end_matches(|c: char| c.is_alphabetic() || c.is_whitespace()).replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite())
}

fn header(app: &mut App, ui: &mut egui::Ui) {
    transport(app, ui);
    ui.add_space(4.0);
    let fps = app.s.doc.stage.fps;
    let f = app.s.frame;
    // Fixed-width readouts: digits stay put while the playhead moves.
    let digits = app.s.frame_count().max(f + 1).to_string().len().max(3);
    // The current frame is a field (#462): click it and type a frame to go there, or drag it to
    // scrub. A number past the end goes to the last frame, as in Animate.
    let mut go = f + 1;
    let gap = std::mem::replace(&mut ui.spacing_mut().item_spacing.x, 2.0);
    let field = ui
        .scope(|ui| {
            // No wider than the readout it replaces: the header has no room to spare.
            let face = font(Type::DataLarge);
            ui.spacing_mut().button_padding.x = FIELD_PAD;
            ui.spacing_mut().interact_size.x = digits as f32 * face.size * 0.62 + 2.0 * FIELD_PAD;
            ui.style_mut().override_font_id = Some(face);
            ui.visuals_mut().override_text_color = Some(T.accent_text);
            // A playhead on an empty cell past the last frame (a click there, #567) is shown as
            // it is: clamping it into the range would count as an edit and pull the playhead back,
            // dropping the cell's selection.
            ui.add(egui::DragValue::new(&mut go).range(1..=app.s.frame_count().max(1)).clamp_existing_to_range(false).speed(0.25))
        })
        .inner
        .named(tr!("Current frame"))
        .on_hover_text(tr!("Current frame: click to type the frame to go to, or drag to scrub"));
    if field.changed()
        && let Some(to) = go.checked_sub(1).filter(|to| *to != f)
    {
        app.playing = false;
        app.run("timeline.goto", json!({"frame": playhead_target(to, app.s.frame_count())}));
    }
    // And so is the frame rate (#461): the same value as the document's in Properties.
    let mut rate = fps;
    let field = with_type(ui, Type::Data, |ui| {
        ui.spacing_mut().button_padding.x = FIELD_PAD;
        ui.spacing_mut().interact_size.x = 0.0;
        ui.add(egui::DragValue::new(&mut rate).custom_formatter(|v, _| fps_label(v as f32)).custom_parser(parse_fps).speed(0.1).range(1.0..=120.0))
    })
        .named(tr!("Frame rate"))
        .on_hover_text(tr!("Frame rate: click to type frames per second, or drag"));
    ui.spacing_mut().item_spacing.x = gap;
    if field.changed() && rate != fps {
        crate::panels::live(app, tr_noop!("Frame rate"), "doc.set_stage", json!({"fps": rate}));
    }
    ui.label(text(Type::Data, format!("{:>6.2} s", f as f32 / fps.max(1.0))).color(T.text_dim)).on_hover_text(tr!("Time at the playhead"));
    ui.separator();
    // Through `invoke`, so the buttons act on the frame selection like the keys do. Icons (the
    // timeline's own marks, each with a plus) keep the header narrow; the name and the key
    // stay in the tooltip and the accessible name (#240).
    for (id, name, icon) in [
        ("timeline.insert_frame", tr!("Insert frame"), Icon::InsertFrame),
        ("timeline.insert_keyframe", tr!("Insert keyframe"), Icon::InsertKeyframe),
        ("timeline.insert_blank_keyframe", tr!("Insert blank keyframe"), Icon::InsertBlankKeyframe),
    ] {
        let tip = match app.keymap.primary(id).map(crate::platform::shortcut_label) {
            Some(k) => format!("{name} ({k})"),
            None => name.to_string(),
        };
        if icon_button(ui, &tip, None, icon).clicked() {
            app.invoke(id);
        }
    }
    let here = app.s.active_layer().and_then(|l| l.keyframe_at(app.s.frame));
    let in_tween = here.and_then(|k| k.tween.clone());
    let in_motion = here.is_some_and(|k| k.motion.is_some());
    if in_motion {
        egui::ComboBox::from_id_salt("tl_kind").width(120.0).selected_text(tr!("Motion tween")).show_ui(ui, |ui| {
            if ui.selectable_label(false, tr!("Motion Editor")).on_hover_text(tr!("Edit the property curves")).clicked() {
                app.show_panel(crate::dock::Panel::MotionEditor);
            }
            ui.separator();
            if ui.selectable_label(false, tr!("Classic tween")).on_hover_text(tr!("Tween to the next keyframe instead")).clicked() {
                app.run("timeline.create_tween", json!({}));
            }
            if ui.selectable_label(false, tr!("Remove tween")).clicked() {
                app.invoke("timeline.remove_tween");
            }
        })
        .response
        .set_name(tr!("Tween"));
    }
    match in_tween.filter(|_| !in_motion) {
        Some(tw) => {
            match crate::ease_editor::picker(app, ui, "tl_ease", &tw.easing, 112.0, tr!("Easing")) {
                Some(crate::ease_editor::Picked::Ease(e)) => {
                    app.run("timeline.set_easing", json!({"easing": e}));
                }
                Some(crate::ease_editor::Picked::Edit) => crate::ease_editor::open_here(app),
                None => {}
            }
            // The tween's kind: classic ⇄ shape (keeping the easing), or none.
            let shape = tw.kind == TweenKind::Shape;
            egui::ComboBox::from_id_salt("tl_kind").width(104.0).selected_text(if shape { tr!("Shape tween") } else { tr!("Classic tween") }).show_ui(ui, |ui| {
                if ui.selectable_label(!shape, tr!("Classic tween")).on_hover_text(tr!("Moves, scales, rotates and recolours")).clicked() && shape {
                    app.run("timeline.create_tween", json!({}));
                }
                if ui.selectable_label(shape, tr!("Shape tween")).on_hover_text(tr!("Also morphs one shape into another")).clicked() && !shape {
                    app.run("timeline.create_shape_tween", json!({}));
                }
                if ui.selectable_label(false, tr!("Motion tween")).on_hover_text(tr!("Animate each property on its own curve")).clicked() {
                    app.invoke("timeline.create_motion_tween");
                }
                ui.separator();
                if ui.selectable_label(false, tr!("Remove tween")).clicked() {
                    app.invoke("timeline.remove_tween");
                }
            })
            .response
            .set_name(tr!("Tween"));
        }
        None if in_motion => {}
        None => {
            // One menu for the three kinds keeps the header short.
            egui::ComboBox::from_id_salt("tl_create").width(120.0).selected_text(tr!("Create tween")).show_ui(ui, |ui| {
                for (label, tip, id) in [
                    (tr!("Motion tween"), tr!("Animate this span's object property by property (edit the curves in the Motion Editor)"), "timeline.create_motion_tween"),
                    (tr!("Classic tween"), tr!("Tween to the next keyframe"), "timeline.create_tween"),
                    (tr!("Shape tween"), tr!("Morph this keyframe's shapes into the next keyframe's"), "timeline.create_shape_tween"),
                ] {
                    if ui.selectable_label(false, label).on_hover_text(tip).clicked() {
                        app.invoke(id);
                    }
                }
                if app.frame_sel.is_some_and(|s| s.has_tweens(&app.s.timeline().layers)) {
                    ui.separator();
                    if ui.selectable_label(false, tr!("Remove tween")).clicked() {
                        app.invoke("timeline.remove_tween");
                    }
                }
            })
            .response
            .set_name(tr!("Tween"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #438: with no frame selection Shift+F5 and Shift+F6 act on every layer at the playhead,
    /// as F5 does; with frames selected they act on the selection.
    #[test]
    fn shift_f5_and_shift_f6_follow_f5_onto_every_layer() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        let a = app.s.layer;
        app.run("layer.new", json!({}));
        let len = |app: &App, l: LayerId| app.s.timeline().layer(l).map_or(0, |l| l.end_frame());
        assert!(app.frame_sel.is_none());
        for _ in 0..4 {
            app.invoke("timeline.insert_frame");
        }
        let b = app.s.layer;
        assert_eq!((len(&app, a), len(&app, b)), (5, 5), "F5 extends both layers");
        app.invoke("timeline.remove_frame");
        app.invoke("timeline.remove_frame");
        assert_eq!((len(&app, a), len(&app, b)), (3, 3), "Shift+F5 shortens both");
        assert_eq!(remove_key_params(&app, "timeline.clear_keyframe"), Some(json!({"all_layers": true})));
        assert_eq!(remove_key_params(&app, "timeline.insert_frame"), None);
        // A frame selection is what they act on instead.
        app.frame_sel = Some(FrameSel { anchor: (b, 1), head: (b, 1) });
        assert_eq!(remove_key_params(&app, "timeline.remove_frame"), None);
        app.invoke("timeline.remove_frame");
        assert_eq!((len(&app, a), len(&app, b)), (3, 2), "only the selected layer");
    }

    /// #985: Create Classic Tween and Create Shape Tween enable and act on every selected layer
    /// when a frame selection is active.
    #[test]
    fn create_tween_acts_on_every_layer_in_frame_selection() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        let a = app.s.layer;
        app.run("layer.new", json!({}));
        let b = app.s.layer;
        // Created while the timeline is 1 frame long, so frames 1.. are empty on this layer.
        app.run("layer.new", json!({}));
        let empty = app.s.layer;
        app.run("timeline.insert_keyframe", json!({"layer": a.0, "frame": 10}));
        app.run("timeline.insert_keyframe", json!({"layer": b.0, "frame": 10}));
        app.s.layer = empty;
        app.s.set_frame(5);
        assert!(!menus::enabled(&app, "timeline.create_tween"));
        app.frame_sel = Some(FrameSel { anchor: (a, 3), head: (empty, 5) });
        assert!(menus::enabled(&app, "timeline.create_tween"));
        assert!(menus::enabled(&app, "timeline.create_shape_tween"));
        app.invoke("timeline.create_tween");
        let kind = |app: &App, id: LayerId| app.s.timeline().layer(id).and_then(|l| l.keyframes.first()).and_then(|k| k.tween.as_ref()).map(|t| t.kind);
        assert_eq!(kind(&app, a), Some(TweenKind::Classic));
        assert_eq!(kind(&app, b), Some(TweenKind::Classic));
        assert_eq!(kind(&app, empty), None);
        app.invoke("timeline.create_shape_tween");
        assert_eq!(kind(&app, a), Some(TweenKind::Shape));
        assert_eq!(kind(&app, b), Some(TweenKind::Shape));
    }

    /// #985: Remove Tween enables, appears in the context menu for mixed selections (even when
    /// the active layer has no tween), removes tweens from every selected layer in one undo step,
    /// and leaves untweened layers unchanged.
    #[test]
    fn remove_tween_acts_on_every_selected_layer_and_appears_in_mixed_selection() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.show_panel(crate::dock::Panel::Timeline);
        let a = app.s.layer;
        app.run("layer.new", json!({}));
        let b = app.s.layer;
        app.run("layer.new", json!({}));
        let plain = app.s.layer;
        for id in [a, b, plain] {
            app.run("timeline.insert_keyframe", json!({"layer": id.0, "frame": 10}));
        }
        app.run("timeline.create_tween", json!({"layer": a.0, "frame": 0}));
        app.run("timeline.create_shape_tween", json!({"layer": b.0, "frame": 0}));
        let kind = |app: &App, id: LayerId| app.s.timeline().layer(id).and_then(|l| l.keyframes.first()).and_then(|k| k.tween.as_ref()).map(|t| t.kind);

        // No frame selection: follows the active layer at the playhead.
        app.frame_sel = None;
        app.s.set_frame(4);
        app.s.layer = plain;
        assert!(!menus::enabled(&app, "timeline.remove_tween"));
        app.s.layer = a;
        assert!(menus::enabled(&app, "timeline.remove_tween"));

        // Mixed selection with the untweened layer active: enabled, and shown in the context menu.
        app.s.layer = plain;
        app.frame_sel = Some(FrameSel { anchor: (a, 3), head: (plain, 5) });
        assert!(menus::enabled(&app, "timeline.remove_tween"));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0));
        let run_frame = |app: &mut App, events: Vec<Event>| {
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| app.frame(ui));
            out.textures_delta.clear();
            out.platform_output.accesskit_update
        };
        for _ in 0..3 {
            run_frame(&mut app, Vec::new());
        }
        let (cells, x0, cell_w, scroll) = ctx.data(|d| d.get_temp::<(Rect, f32, f32, f32)>(egui::Id::unique("tl_geometry"))).expect("the timeline drew");
        let cell = pos2(x0 + (4.5 - scroll) * cell_w, cells.center().y);
        let open_menu = |app: &mut App| {
            let secondary = |pressed| Event::PointerButton { pos: cell, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
            run_frame(app, vec![Event::PointerMoved(cell)]);
            run_frame(app, vec![secondary(true)]);
            run_frame(app, vec![secondary(false)]);
            run_frame(app, Vec::new()).expect("context menu tree")
        };
        fn popup_nodes<'a>(ctx: &egui::Context, tree: &'a egui::accesskit::TreeUpdate) -> Vec<&'a egui::accesskit::Node> {
            let ids: std::collections::HashSet<egui::accesskit::NodeId> = ctx.viewport(|vp| {
                vp.prev_pass
                    .widgets
                    .layers()
                    .filter(|(l, _)| l.order == egui::Order::Foreground)
                    .flat_map(|(_, ws)| ws.iter().map(|w| w.id.accesskit_id()))
                    .collect()
            });
            tree.nodes.iter().filter(|(id, _)| ids.contains(id)).map(|(_, n)| n).collect()
        }
        let tree = open_menu(&mut app);
        assert!(egui::Popup::is_any_open(&ctx), "context menu opened");
        let items = popup_nodes(&ctx, &tree);
        let remove_bounds = items
            .iter()
            .find(|n| n.label().is_some_and(|l| l.trim() == "Remove Tween"))
            .map(|n| {
                assert!(!n.is_disabled(), "Remove Tween must be enabled in a mixed selection");
                n.bounds().expect("Remove Tween bounds")
            })
            .expect("Remove Tween must appear in the context menu for a mixed selection");
        let btn = pos2(((remove_bounds.x0 + remove_bounds.x1) * 0.5) as f32, ((remove_bounds.y0 + remove_bounds.y1) * 0.5) as f32) / ctx.pixels_per_point();
        let before = app.s.doc.clone();
        let plain_before = app.s.timeline().layer(plain).expect("plain").clone();
        let steps = app.s.history_len();
        click(&ctx, &mut app, btn, Modifiers::NONE);
        assert_eq!(kind(&app, a), None, "classic tween removed");
        assert_eq!(kind(&app, b), None, "shape tween removed");
        assert_eq!(app.s.timeline().layer(plain).expect("plain"), &plain_before, "untweened layer unchanged");
        assert_eq!(app.s.history_len(), steps + 1, "one undo step");

        // With no tweens left in the selection, Remove Tween is disabled and absent from the context menu.
        assert!(!menus::enabled(&app, "timeline.remove_tween"));
        let tree_after = open_menu(&mut app);
        assert!(egui::Popup::is_any_open(&ctx), "context menu reopened");
        let items_after = popup_nodes(&ctx, &tree_after);
        assert!(items_after.iter().any(|n| n.label().is_some_and(|l| l.trim() == "Create Classic Tween")), "frame context menu reopened");
        assert!(!items_after.iter().any(|n| n.label().is_some_and(|l| l.trim() == "Remove Tween")), "Remove Tween should not appear when no selected layer has a tween");

        // One undo restores both tweens.
        app.invoke("edit.undo");
        assert_eq!(app.s.doc, before);
        assert_eq!(kind(&app, a), Some(TweenKind::Classic));
        assert_eq!(kind(&app, b), Some(TweenKind::Shape));
    }

    /// #440: a layer named after a long file (an imported sound) ran under the row's eye, lock
    /// and outline toggles. Its name now stops before them and ends in an ellipsis.
    #[test]
    fn a_long_layer_name_is_cut_before_the_rows_toggles() {
        let ctx = egui::Context::default();
        let long = "Ahhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhh Green Screen recording take 12";
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let p = ui.painter();
            let room = name_room(32.0, 150.0, 0.0);
            assert_eq!(room, 118.0);
            let cut = elided_name(p, long, Color32::WHITE, room);
            assert!(cut.rect.width() <= room + 0.5, "{} wider than {room}", cut.rect.width());
            assert_eq!(cut.rows.len(), 1);
            assert!(cut.elided, "the cut is marked, so the name ends in an ellipsis");
            // A short name is drawn whole, and the mark of selected artwork has its room.
            let short = elided_name(p, "Ball", Color32::WHITE, room);
            assert!(!short.elided && short.rect.width() < room);
            assert_eq!(name_room(32.0, 150.0, 20.0), 98.0);
            assert_eq!(name_room(140.0, 150.0, 20.0), 0.0, "never negative in a very narrow column");
        });
        out.textures_delta.clear();
    }

    fn layers(n: u64) -> Vec<Arc<Layer>> {
        (1..=n).map(|i| Arc::new(Layer::new(LayerId(i), format!("L{i}")))).collect()
    }

    #[test]
    fn rows_take_their_layer_height_and_scroll_by_whole_rows() {
        // A normal row, a 300 % row, two normal rows; 100 points to show them in.
        let h = [28.0, 84.0, 28.0, 28.0];
        assert_eq!(rows_fitting(&h, 0, 100.0), 1, "the tall row doesn't fit after the first");
        assert_eq!(rows_fitting(&h, 1, 100.0), 1);
        assert_eq!(rows_fitting(&h, 2, 100.0), 2);
        assert_eq!(rows_fitting(&h, 1, 10.0), 1, "a row taller than the space still shows");
        assert_eq!(rows_fitting(&h, 4, 100.0), 0);
        // Scrolled to the end, the last rows fill the space; a row is brought into view from above.
        assert_eq!(max_first_row(&h, 100.0), 2);
        assert_eq!(max_first_row(&h, 1000.0), 0, "everything fits: no scrolling");
        assert_eq!(first_showing(&h, 1, 100.0), 1);
        assert_eq!(first_showing(&h, 3, 60.0), 2);
        assert_eq!(first_showing(&h, 0, 5.0), 0);
        // The pointer: rows by their own heights, from the first row shown, and above it.
        assert_eq!(row_at(&h, 0, 10.0), 0);
        assert_eq!(row_at(&h, 0, 28.0), 1);
        assert_eq!(row_at(&h, 0, 111.0), 1);
        assert_eq!(row_at(&h, 0, 112.0), 2);
        assert_eq!(row_at(&h, 2, 30.0), 3);
        assert_eq!(row_at(&h, 0, 9999.0), 3, "below the last row: the last row");
        assert_eq!(row_at(&h, 2, -1.0), 1, "just above the first row shown: the tall row");
        assert_eq!(row_at(&h, 2, -90.0), 0);
        assert_eq!(row_at(&h, 2, -9999.0), 0);
        assert_eq!(row_at(&[], 0, 5.0), 0);
        assert_eq!(max_first_row(&[], 50.0), 0);
        // Short rows, and a 200 % short row is two of them.
        assert!(base_row_h(true) < base_row_h(false));
        // The frame widths run Tiny to Large inside the zoom range, Normal at 100 %.
        assert!(FRAME_WIDTHS.windows(2).all(|w| w[0].1 < w[1].1));
        assert!(FRAME_WIDTHS.iter().all(|(_, w)| CELL_RANGE.contains(w)));
        assert_eq!(FRAME_WIDTHS[2].1, CELL_DEFAULT);
    }

    /// The header at the default window size (1600 × 940, `main.rs`), in the widest state the
    /// sample has: a classic tween at the playhead (Ease and tween-kind menus both shown).
    fn header_spill(width: f32) -> f32 {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::new(anicraft_engine::doc::sample::demo()), Some(std::path::PathBuf::from("unused.png")));
        assert!(app.s.active_layer().and_then(|l| l.keyframe_at(app.s.frame)).is_some_and(|k| k.tween.is_some()), "the widest header: a classic tween");
        let input = || egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 940.0))), ..Default::default() };
        for _ in 0..4 {
            ctx.run_ui(input(), |ui| app.frame(ui)).textures_delta.clear();
        }
        app.tl_header_spill
    }

    #[test]
    fn the_header_fits_at_the_default_window_size() {
        let spill = header_spill(1600.0);
        assert!(spill <= 0.5, "the timeline header overflows by {spill:.0} pt at 1600 × 940");
        // The measure is real: at the smallest window the header scrolls sideways instead.
        assert!(header_spill(960.0) > 0.5);
    }

    #[test]
    fn frame_rates_read_without_needless_decimals() {
        assert_eq!(fps_label(24.0), "24 fps");
        assert_eq!(fps_label(30.0), "30 fps");
        assert_eq!(fps_label(29.97), "29.97 fps");
        assert_eq!(fps_label(12.5), "12.5 fps");
        assert_eq!(fps_label(120.0), "120 fps");
    }

    #[test]
    fn the_playhead_flag_fits_at_frame_one_at_every_zoom_and_padding_stays_small() {
        let left = 100.0;
        let mut cw = *CELL_RANGE.start();
        while cw <= *CELL_RANGE.end() {
            let pad = start_pad(cw, 0.0);
            // Frame 1's centre, as the ruler and the playhead draw it.
            let c = frame_center(left + pad, cw);
            assert!(c - HEAD_W * 0.5 >= left - 0.5, "flag clipped at cell width {cw}: centre {c}");
            // The padding is room for the flag, not a frame's worth that grows with the zoom.
            assert!(pad <= HEAD_W * 0.5 + 1.0, "pad {pad} at cell width {cw}");
            cw += 0.5;
        }
        assert_eq!(start_pad(48.0, 0.0), 1.0, "wide frames need only a hairline");
        assert_eq!(start_pad(48.0, 10.0), 11.0, "the preference adds points");
    }

    #[test]
    fn ticks_and_the_playhead_share_a_pixel_column() {
        // Same cell, same column, whatever the fractional position or width.
        for (x, cw) in [(100.3, 12.0), (99.9, 7.5), (250.49, 3.0), (10.0, 47.25)] {
            let c = frame_center(x, cw);
            assert_eq!(c.fract(), 0.5, "centred on a pixel");
            assert!((c - (x + cw * 0.5)).abs() <= 1.0);
        }
    }

    fn spans(app: &App, l: LayerId) -> Vec<(u32, u32)> {
        app.s.timeline().layer(l).map(|l| l.keyframes.iter().map(|k| (k.start, k.duration)).collect()).unwrap_or_default()
    }

    #[test]
    fn f5_f6_f7_from_the_editor_extend_at_the_playhead_and_move_on() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        let a = app.s.layer;
        app.run("timeline.insert_frame", json!({"layer": a.0, "frame": 0, "count": 7}));
        let b = LayerId(app.run("layer.new", json!({})).and_then(|v| v["layer"].as_u64()).unwrap_or(0));
        app.run("timeline.remove_frame", json!({"layer": b.0, "frame": 0, "count": 4}));
        assert_eq!((spans(&app, a), spans(&app, b)), (vec![(0, 8)], vec![(0, 4)]));
        // No frame selection, playhead at frame 5: F5 extends layer 1 only, and moves on.
        app.frame_sel = None;
        app.s.set_frame(4);
        app.invoke("timeline.insert_frame");
        assert_eq!((spans(&app, a), spans(&app, b)), (vec![(0, 9)], vec![(0, 4)]));
        assert_eq!(app.s.frame, 5);
        // A clicked cell: F5 there is for that layer, and the cell follows the playhead.
        app.frame_sel = Some(FrameSel::cell(b, 3));
        app.s.set_frame(3);
        app.invoke("timeline.insert_frame");
        assert_eq!(spans(&app, b), vec![(0, 5)]);
        assert_eq!(app.s.frame, 4);
        assert_eq!(app.frame_sel.map(|s| s.frames()), Some((4, 4)));
        // F6 on a keyframe: the next frame gets the key, the playhead and the cell go there.
        app.frame_sel = Some(FrameSel::cell(b, 0));
        app.s.set_frame(0);
        app.invoke("timeline.insert_keyframe");
        assert_eq!(spans(&app, b), vec![(0, 1), (1, 4)]);
        assert_eq!((app.s.frame, app.frame_sel.map(|s| s.frames())), (1, Some((1, 1))));
        app.invoke("timeline.insert_blank_keyframe");
        assert_eq!(spans(&app, b), vec![(0, 1), (1, 1), (2, 3)]);
        assert_eq!(app.s.frame, 2);
        // A selection of several frames stays a range edit and doesn't move the playhead.
        app.frame_sel = Some(FrameSel { anchor: (a, 1), head: (a, 2) });
        app.s.set_frame(1);
        app.invoke("timeline.insert_frame");
        assert_eq!(spans(&app, a), vec![(0, 11)]);
        assert_eq!(app.s.frame, 1);
    }

    #[test]
    fn a_selection_spans_rows_and_frames_in_either_direction() {
        let ls = layers(4);
        // Dragged up and to the left.
        let sel = FrameSel { anchor: (LayerId(3), 9), head: (LayerId(2), 4) };
        assert_eq!(sel.frames(), (4, 9));
        assert_eq!(sel.layers(&ls), vec![LayerId(2), LayerId(3)]);
        assert!(sel.contains(&ls, 1, 4) && sel.contains(&ls, 2, 9));
        assert!(!sel.contains(&ls, 0, 5) && !sel.contains(&ls, 1, 10));
        // Each new layer has one keyframe at frame 0.
        assert!(!sel.has_keys(&ls));
        assert!(FrameSel::cell(LayerId(1), 0).has_keys(&ls));
        // A deleted layer invalidates the selection.
        assert!(FrameSel { anchor: (LayerId(9), 0), head: (LayerId(1), 0) }.layers(&ls).is_empty());
    }

    /// Each layer's length, in frames.
    fn ends(app: &App) -> Vec<(LayerId, u32)> {
        app.s.timeline().layers.iter().map(|l| (l.id, l.end_frame())).collect()
    }

    #[test]
    fn ruler_onion_presets_enable_ghosts_and_keep_their_frame_ranges() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::new(anicraft_engine::doc::sample::demo()), Some(std::path::PathBuf::from("unused.png")));
        app.s.frame = app.s.frame_count() / 2;
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 940.0) / app.prefs.ui_scale);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| app.frame(ui));
            out.textures_delta.clear();
            out.platform_output.accesskit_update
        };
        let center = |tree: &egui::accesskit::TreeUpdate, label: &str| {
            let bounds = tree.nodes.iter().find(|(_, node)| node.label() == Some(label)).and_then(|(_, node)| node.bounds())
                .unwrap_or_else(|| panic!("no accessible bounds for {label}"));
            pos2((bounds.x0 + bounds.x1) as f32 / 2.0, (bounds.y0 + bounds.y1) as f32 / 2.0) / ctx.pixels_per_point()
        };
        let click = |app: &mut App, pos, button| {
            frame(app, vec![egui::Event::PointerMoved(pos)]);
            let press = |pressed| egui::Event::PointerButton { pos, button, pressed, modifiers: egui::Modifiers::NONE };
            frame(app, vec![press(true)]);
            frame(app, vec![press(false)])
        };
        let tree = frame(&mut app, Vec::new()).expect("initial accessibility tree");
        let ruler = center(&tree, "Playhead (frame ruler)");
        let playhead = app.s.frame;
        let last = app.s.frame_count() - 1;

        for (label, expected) in [
            ("Onion 2", (playhead.saturating_sub(2), (playhead + 2).min(last))),
            ("Onion 5", (playhead.saturating_sub(5), (playhead + 5).min(last))),
            ("Onion All", (0, last)),
        ] {
            for enabled in [false, true] {
                app.onion.ghosts = enabled;
                click(&mut app, ruler, egui::PointerButton::Secondary);
                let menu = frame(&mut app, Vec::new()).expect("ruler menu accessibility tree");
                let preset = center(&menu, label);
                click(&mut app, preset, egui::PointerButton::Primary);
                assert_eq!(crate::onion::range(&app), expected, "{label}");
                assert!(app.onion.ghosts, "{label} should enable onion skinning (was enabled: {enabled})");
                assert!(!app.onion.edit_multiple);
            }
        }
    }

    /// Issue 195: a click on the playhead (the frame ruler) leaves no frames selected, also
    /// when the playhead stays inside the selection, so F5 adds a frame to every layer; a click
    /// on one layer's frame goes back to that layer. (Outside PR #222's test, for the behaviour
    /// ADR 0131 settles on.)
    #[test]
    fn a_click_on_the_playhead_makes_frame_keys_act_on_every_layer() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::new(anicraft_engine::doc::sample::demo()), Some(std::path::PathBuf::from("unused.png")));
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 940.0) / app.prefs.ui_scale);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| app.frame(ui));
            out.textures_delta.clear();
            out.platform_output.accesskit_update
        };
        let mut tree = None;
        for _ in 0..3 {
            tree = frame(&mut app, Vec::new()).or(tree);
        }
        let layers: Vec<LayerId> = app.s.timeline().layers.iter().filter(|l| l.kind != LayerKind::Folder).map(|l| l.id).collect();
        assert!(layers.len() >= 2, "the sample has several layers: {layers:?}");
        // The second layer is the active one, as after a click on its name, with a stretch of
        // its frames selected that the click on the ruler lands inside.
        app.s.layer = layers[1];
        app.frame_sel = Some(FrameSel { anchor: (layers[1], 0), head: (layers[1], 40) });
        frame(&mut app, Vec::new());
        assert!(app.frame_sel.is_some(), "the playhead is inside the selection");
        // The frame ruler, found by its name for screen readers.
        let ppp = ctx.pixels_per_point();
        let ruler = tree
            .and_then(|t| t.nodes.into_iter().find(|(_, n)| n.label() == Some("Playhead (frame ruler)")))
            .and_then(|(_, n)| n.bounds())
            .map(|b| Rect::from_min_max(pos2(b.x0 as f32, b.y0 as f32) / ppp, pos2(b.x1 as f32, b.y1 as f32) / ppp))
            .unwrap_or_else(|| panic!("no frame ruler on screen"));
        // Click the ruler a little way in (frame 3 or so).
        let at = pos2(ruler.left() + 40.0, ruler.center().y);
        let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        frame(&mut app, vec![egui::Event::PointerMoved(at)]);
        frame(&mut app, vec![press(true)]);
        frame(&mut app, vec![press(false)]);
        frame(&mut app, Vec::new());
        let f = app.s.frame;
        assert!(f > 0 && f < 40, "the click moved the playhead, inside the selected stretch: {f}");
        assert!(app.frame_sel.is_none(), "a click on the ruler leaves no frames selected");
        let before = ends(&app);
        let steps = app.s.history_len();
        app.invoke("timeline.insert_frame");
        assert_eq!(app.s.history_len(), steps + 1, "one undo step");
        // The same as F5 on every layer at the playhead.
        let all = ends(&app);
        app.s.undo().expect("undo");
        assert_eq!(ends(&app), before, "one undo takes it all back");
        app.run("timeline.insert_frame", json!({"layers": layers.iter().map(|l| l.0).collect::<Vec<_>>(), "frame": f}));
        assert_eq!(all, ends(&app), "F5 after a click on the playhead adds a frame on every layer");
        app.s.undo().expect("undo");
        assert!(before.iter().zip(&all).filter(|(b, a)| b != a).count() >= 2, "more than one layer grew: {before:?} → {all:?}");
        // A click on one layer's frame (what the grid does) acts on that layer only again.
        app.frame_sel = Some(FrameSel::cell(layers[1], f));
        app.invoke("timeline.insert_frame");
        let one = ends(&app);
        assert_eq!(before.iter().zip(&one).filter(|(b, a)| b != a).map(|(b, _)| b.0).collect::<Vec<_>>(), vec![layers[1]]);
    }

    use egui::{Event, Modifiers, PointerButton, Pos2};

    /// One frame of the whole app with these events; the cursor it asked for.
    fn frame(ctx: &egui::Context, app: &mut App, events: Vec<Event>, modifiers: Modifiers) -> egui::CursorIcon {
        let mut all = vec![Event::ModifiersChanged(modifiers)];
        all.extend(events);
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), events: all, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| app.frame(ui));
        out.textures_delta.clear();
        out.platform_output.cursor_icon
    }
    fn settle(ctx: &egui::Context, app: &mut App) {
        for _ in 0..3 {
            frame(ctx, app, Vec::new(), Modifiers::NONE);
        }
    }
    fn button(pos: Pos2, pressed: bool, modifiers: Modifiers) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers }
    }
    fn drag(ctx: &egui::Context, app: &mut App, from: Pos2, to: Pos2, modifiers: Modifiers) {
        frame(ctx, app, vec![Event::PointerMoved(from)], modifiers);
        frame(ctx, app, vec![button(from, true, modifiers)], modifiers);
        for i in 1..=10 {
            frame(ctx, app, vec![Event::PointerMoved(from + (to - from) * (i as f32 / 10.0))], modifiers);
        }
        frame(ctx, app, vec![button(to, false, modifiers)], modifiers);
        settle(ctx, app);
    }
    fn click(ctx: &egui::Context, app: &mut App, at: Pos2, modifiers: Modifiers) {
        frame(ctx, app, vec![Event::PointerMoved(at)], modifiers);
        frame(ctx, app, vec![button(at, true, modifiers)], modifiers);
        frame(ctx, app, vec![button(at, false, modifiers)], modifiers);
        settle(ctx, app);
    }

    /// Where the timeline header's control named `label` is on screen (from the accessibility
    /// tree): of several with the name, the one beside the current frame.
    fn control_at(ctx: &egui::Context, app: &mut App, label: &str) -> Pos2 {
        ctx.enable_accesskit();
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| app.frame(ui));
        out.textures_delta.clear();
        let tree = out.platform_output.accesskit_update.expect("the accessibility tree");
        let centres = |label: &str| -> Vec<Pos2> {
            let named = tree.nodes.iter().filter(|(_, n)| n.label() == Some(label)).filter_map(|(_, n)| n.bounds());
            named.map(|b| Pos2::new(((b.x0 + b.x1) * 0.5) as f32, ((b.y0 + b.y1) * 0.5) as f32)).collect()
        };
        let frame = centres("Current frame");
        assert_eq!(frame.len(), 1, "one current-frame field");
        centres(label).into_iter().min_by(|a, b| a.distance(frame[0]).total_cmp(&b.distance(frame[0]))).unwrap_or_else(|| panic!("no control named {label}"))
    }
    /// Clicks the field named `label`, types `typed` over what it shows and presses Enter.
    fn type_into(ctx: &egui::Context, app: &mut App, label: &str, typed: &str) {
        let at = control_at(ctx, app, label);
        click(ctx, app, at, Modifiers::NONE);
        frame(ctx, app, vec![Event::Text(typed.to_string())], Modifiers::NONE);
        frame(ctx, app, vec![Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }], Modifiers::NONE);
        settle(ctx, app);
    }

    /// #462 and #461: the timeline's current frame and frame rate are fields. A typed frame
    /// moves the playhead (past the end: to the last frame); a typed rate is the document's,
    /// one undo step.
    #[test]
    fn the_frame_and_the_frame_rate_are_typed_in_the_timeline_header() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::new(anicraft_engine::doc::sample::demo()), Some(std::path::PathBuf::from("unused.png")));
        settle(&ctx, &mut app);
        let frames = app.s.frame_count();
        assert!(frames > 12, "the sample has frames to go to: {frames}");
        type_into(&ctx, &mut app, "Current frame", "12");
        assert_eq!(app.s.frame, 11, "frame 12, counted from one");
        type_into(&ctx, &mut app, "Current frame", "999999");
        assert_eq!(app.s.frame, frames - 1, "past the end is the last frame");
        type_into(&ctx, &mut app, "Current frame", "0");
        assert_eq!(app.s.frame, 0, "before the start is the first frame");
        assert!(!app.s.is_dirty(), "moving the playhead changes no document");

        let undo = app.s.history_len();
        type_into(&ctx, &mut app, "Frame rate", "30");
        assert_eq!(app.s.doc.stage.fps, 30.0);
        type_into(&ctx, &mut app, "Frame rate", "12.5 fps");
        assert_eq!(app.s.doc.stage.fps, 12.5);
        type_into(&ctx, &mut app, "Frame rate", "9000");
        assert_eq!(app.s.doc.stage.fps, 120.0, "within the rates a document takes");
        assert!(app.s.history_len() > undo, "the rate is an undoable edit");
        assert_eq!(parse_fps("29.97 fps"), Some(29.97));
        assert_eq!(parse_fps("24"), Some(24.0));
        assert_eq!(parse_fps("12,5"), Some(12.5));
        assert_eq!(parse_fps("fps"), None);
        assert_eq!(parse_fps("NaN"), None);
    }

    /// #344: a keyframe moves the way it does in Animate: click it, then drag it. The hand
    /// cursor over selected keyframes says it can be dragged; a drag that starts on a keyframe
    /// nobody selected still selects a range of frames, and says how to move one.
    #[test]
    fn a_selected_keyframe_shows_the_hand_and_drags_away() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.show_panel(crate::dock::Panel::Timeline);
        let layer = app.s.layer;
        app.run("timeline.insert_frame", json!({"layer": layer.0, "frame": 0, "count": 11}));
        app.run("timeline.insert_keyframe", json!({"layer": layer.0, "frame": 3}));
        app.s.set_frame(0);
        settle(&ctx, &mut app);
        let Some((cells, x0, cell_w, scroll)) = ctx.data(|d| d.get_temp::<(egui::Rect, f32, f32, f32)>(egui::Id::unique("tl_geometry"))) else { panic!("the timeline drew") };
        let at = |f: u32| pos2(x0 + (f as f32 - scroll) * cell_w + cell_w * 0.5, cells.center().y);
        let starts = |app: &App| app.s.active_layer().map(|l| l.keyframes.iter().map(|k| k.start).collect::<Vec<_>>()).unwrap_or_default();
        assert_eq!(starts(&app), vec![0, 3]);

        // Nothing selected: a press and drag on the keyframe selects frames 3..=6, moves nothing.
        assert_ne!(frame(&ctx, &mut app, vec![Event::PointerMoved(at(3))], Modifiers::NONE), egui::CursorIcon::Grab);
        drag(&ctx, &mut app, at(3), at(6), Modifiers::NONE);
        assert_eq!(starts(&app), vec![0, 3], "a first drag selects, as in Animate");
        assert_eq!(app.frame_sel.map(|s| s.frames()), Some((3, 6)));
        assert!(app.status.as_ref().is_some_and(|s| !s.error && s.text.contains("click it first")), "the hint: {:?}", app.status.as_ref().map(|s| &s.text));

        // Click the keyframe: it is selected, and the hand shows over it (not over other frames).
        click(&ctx, &mut app, at(3), Modifiers::NONE);
        assert_eq!(app.frame_sel.map(|s| s.frames()), Some((3, 3)));
        assert_eq!(frame(&ctx, &mut app, vec![Event::PointerMoved(at(3))], Modifiers::NONE), egui::CursorIcon::Grab);
        assert_ne!(frame(&ctx, &mut app, vec![Event::PointerMoved(at(5))], Modifiers::NONE), egui::CursorIcon::Grab);

        // Drag it: the keyframe moves to frame 7 and stays selected, in one undo step.
        frame(&ctx, &mut app, vec![Event::PointerMoved(at(3))], Modifiers::NONE);
        frame(&ctx, &mut app, vec![button(at(3), true, Modifiers::NONE)], Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(at(5))], Modifiers::NONE);
        assert_eq!(frame(&ctx, &mut app, vec![Event::PointerMoved(at(7))], Modifiers::NONE), egui::CursorIcon::Grabbing);
        frame(&ctx, &mut app, vec![button(at(7), false, Modifiers::NONE)], Modifiers::NONE);
        settle(&ctx, &mut app);
        assert_eq!(starts(&app), vec![0, 7]);
        assert_eq!(app.frame_sel.map(|s| s.frames()), Some((7, 7)));
        app.run("edit.undo", json!({}));
        assert_eq!(starts(&app), vec![0, 3]);
    }

    /// #561: a press on a cell selects it and moves the playhead there at once, before the
    /// button is let go; dragging on, the playhead follows the selection's end.
    #[test]
    fn a_press_selects_at_once_and_the_playhead_follows_a_drag() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.show_panel(crate::dock::Panel::Timeline);
        let layer = app.s.layer;
        app.run("timeline.insert_frame", json!({"layer": layer.0, "frame": 0, "count": 11}));
        app.s.set_frame(0);
        settle(&ctx, &mut app);
        let Some((cells, x0, cell_w, scroll)) = ctx.data(|d| d.get_temp::<(egui::Rect, f32, f32, f32)>(egui::Id::unique("tl_geometry"))) else { panic!("the timeline drew") };
        let at = |f: u32| pos2(x0 + (f as f32 - scroll) * cell_w + cell_w * 0.5, cells.center().y);
        frame(&ctx, &mut app, vec![Event::PointerMoved(at(3))], Modifiers::NONE);
        frame(&ctx, &mut app, vec![button(at(3), true, Modifiers::NONE)], Modifiers::NONE);
        assert_eq!((app.s.frame, app.frame_sel.map(|s| s.frames())), (3, Some((3, 3))), "on the press, not the release");
        for f in [4, 5, 6] {
            frame(&ctx, &mut app, vec![Event::PointerMoved(at(f))], Modifiers::NONE);
        }
        frame(&ctx, &mut app, Vec::new(), Modifiers::NONE);
        assert_eq!((app.s.frame, app.frame_sel.map(|s| s.frames())), (6, Some((3, 6))), "the playhead follows the drag");
        frame(&ctx, &mut app, vec![button(at(6), false, Modifiers::NONE)], Modifiers::NONE);
        settle(&ctx, &mut app);
        assert_eq!((app.s.frame, app.frame_sel.map(|s| s.frames())), (6, Some((3, 6))), "and stays when let go");
    }

    /// #567: a click on an empty cell, past the last frame a layer has, selects that cell and
    /// shows it selected, as a click on a frame does.
    #[test]
    fn a_click_on_an_empty_cell_selects_it() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.show_panel(crate::dock::Panel::Timeline);
        let layer = app.s.layer;
        app.run("timeline.insert_frame", json!({"layer": layer.0, "frame": 0, "count": 7}));
        app.s.set_frame(0);
        settle(&ctx, &mut app);
        let Some((cells, x0, cell_w, scroll)) = ctx.data(|d| d.get_temp::<(egui::Rect, f32, f32, f32)>(egui::Id::unique("tl_geometry"))) else { panic!("the timeline drew") };
        let at = |f: u32| pos2(x0 + (f as f32 - scroll) * cell_w + cell_w * 0.5, cells.center().y);
        let past = app.s.frame_count() + 4;
        click(&ctx, &mut app, at(past), Modifiers::NONE);
        assert_eq!(app.frame_sel.map(|s| s.frames()), Some((past, past)), "the empty cell is selected");
        assert_eq!(app.s.frame, past, "and the playhead is on it");
    }

    /// #1025: letting go of a click or a drag on frames selects their artwork at the playhead:
    /// the clicked layer's alone, every layer's a drag covers, and never a locked layer's or
    /// what an empty cell's layer had selected before.
    #[test]
    fn selecting_frames_selects_their_artwork_on_the_stage() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.show_panel(crate::dock::Panel::Timeline);
        // Four layers of ten frames, a square on each, top to bottom; a second key on the top one.
        let mut ids = Vec::new();
        for n in 0..4 {
            if n > 0 {
                app.run("layer.new", json!({}));
            }
            app.run("draw.rect", json!({"x": 60 * n, "y": 0, "w": 40, "h": 40, "object": true}));
            if n == 0 {
                // A new layer is as long as the ones there.
                app.run("timeline.insert_frame", json!({"layer": app.s.layer.0, "frame": 0, "count": 9}));
            }
            ids.insert(0, app.s.layer);
        }
        let top = ids[0];
        app.run("timeline.insert_keyframe", json!({"layer": top.0, "frame": 5}));
        app.run("edit.deselect", json!({}));
        app.s.set_frame(0);
        settle(&ctx, &mut app);
        let Some((cells, x0, cell_w, scroll)) = ctx.data(|d| d.get_temp::<(egui::Rect, f32, f32, f32)>(egui::Id::unique("tl_geometry"))) else { panic!("the timeline drew") };
        let at = |row: usize, f: u32| pos2(x0 + (f as f32 - scroll) * cell_w + cell_w * 0.5, cells.center().y + row as f32 * cells.height());
        let steps = app.s.history_len();

        click(&ctx, &mut app, at(1, 3), Modifiers::NONE);
        assert_eq!((app.s.selected_layers(), app.s.layer, app.s.frame), (vec![ids[1]], ids[1], 3), "the clicked layer's artwork alone");
        // Shift-click: every layer from there to here.
        click(&ctx, &mut app, at(3, 4), Modifiers::SHIFT);
        assert_eq!(app.s.selected_layers(), ids[1..]);

        // A drag: nothing until it ends, then three layers and not the fourth.
        frame(&ctx, &mut app, vec![Event::PointerMoved(at(0, 2))], Modifiers::NONE);
        frame(&ctx, &mut app, vec![button(at(0, 2), true, Modifiers::NONE)], Modifiers::NONE);
        for (row, f) in [(1, 3), (2, 4)] {
            frame(&ctx, &mut app, vec![Event::PointerMoved(at(row, f))], Modifiers::NONE);
        }
        assert!(app.s.selection.is_empty(), "not while it is dragged");
        frame(&ctx, &mut app, vec![button(at(2, 4), false, Modifiers::NONE)], Modifiers::NONE);
        settle(&ctx, &mut app);
        assert_eq!(app.s.selected_layers(), ids[..3]);

        // A locked layer adds nothing; an empty cell leaves nothing selected.
        app.run("layer.toggle_lock", json!({"layer": ids[1].0, "on": true}));
        drag(&ctx, &mut app, at(0, 2), at(2, 4), Modifiers::NONE);
        assert_eq!(app.s.selected_layers(), [ids[0], ids[2]]);
        click(&ctx, &mut app, at(2, 14), Modifiers::NONE);
        assert!(app.s.selection.is_empty(), "nothing is on an empty cell");
        assert_eq!(app.s.history_len(), steps + 1, "the lock is the only undo step");

        // A keyframe dragged away keeps its artwork selected where it lands.
        click(&ctx, &mut app, at(0, 5), Modifiers::NONE);
        drag(&ctx, &mut app, at(0, 5), at(0, 7), Modifiers::NONE);
        assert_eq!((app.s.frame, app.s.selected_layers()), (7, vec![top]));
        assert_eq!(app.s.timeline().layer(top).and_then(|l| l.keyframe_starting_at(7)), Some(1), "it moved");
    }

    /// #1025 with Edit Multiple Frames on: its own selection takes the artwork, on the keyframe
    /// each frame belongs to, so there are never two selections at once.
    #[test]
    fn selecting_a_frame_with_edit_multiple_frames_on_makes_one_selection() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.run("draw.rect", json!({"x": 0, "y": 0, "w": 40, "h": 40, "object": true}));
        app.onion.edit_multiple = true;
        app.frame_sel = Some(FrameSel::cell(app.s.layer, 0));
        select_frame_art(&mut app);
        assert!(app.s.selection.is_empty());
        assert_eq!(app.onion_ui.sel.iter().map(|i| (i.layer, i.frame)).collect::<Vec<_>>(), [(app.s.layer, 0)]);
    }

    /// #1025: points picked with Subselection are let go when a frame click selects the artwork, so
    /// Delete takes the artwork and not only those points. For raw shapes and drawing objects.
    #[test]
    fn delete_after_a_frame_click_takes_the_artwork_not_points_picked_before() {
        for object in [false, true] {
            let ctx = egui::Context::default();
            let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
            app.show_panel(crate::dock::Panel::Timeline);
            app.run("draw.rect", json!({"x": 100, "y": 100, "w": 40, "h": 40, "object": object}));
            app.run("edit.select_all", json!({}));
            app.tool = crate::app::Tool::Subselect;
            settle(&ctx, &mut app);
            if object {
                app.points = app.s.selected_elements().iter().map(|(_, e)| (e.id, 0, anicraft_engine::geom::edit::ANCHOR)).collect();
            } else {
                app.raw_anchors = vec![anicraft_engine::geom::Vec2::new(100.0, 100.0)];
            }
            settle(&ctx, &mut app);
            assert_eq!(app.points.len() + app.raw_anchors.len(), 1, "a point is picked (object: {object})");
            let Some((cells, x0, cell_w, scroll)) = ctx.data(|d| d.get_temp::<(egui::Rect, f32, f32, f32)>(egui::Id::unique("tl_geometry"))) else { panic!("the timeline drew") };
            click(&ctx, &mut app, pos2(x0 + (0.5 - scroll) * cell_w, cells.center().y), Modifiers::NONE);
            let delete = Event::Key { key: egui::Key::Delete, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
            frame(&ctx, &mut app, vec![delete], Modifiers::NONE);
            assert!(app.s.elements_on(app.s.layer).is_empty(), "all of the artwork is gone (object: {object})");
        }
    }

    /// #529: the header's View Only the Active Layer toggle leaves the active layer's row alone
    /// on the timeline; clicked again, every row is back.
    #[test]
    fn the_timeline_can_show_only_the_active_layer() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.show_panel(crate::dock::Panel::Timeline);
        let first = app.s.layer;
        app.run("layer.rename", json!({"layer": first.0, "name": "Ground"}));
        app.run("layer.new", json!({"name": "Hero"}));
        app.run("layer.new", json!({"name": "Sky"}));
        app.run("layer.select", json!({"layer": first.0}));
        let tree = |ctx: &egui::Context, app: &mut App, events: Vec<Event>| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.expect("the accessibility tree")
        };
        let rows = |t: &egui::accesskit::TreeUpdate| ["Ground", "Hero", "Sky"].into_iter().filter(|n| t.nodes.iter().any(|(_, x)| x.label().is_some_and(|l| l.starts_with(n)))).collect::<Vec<_>>();
        tree(&ctx, &mut app, Vec::new());
        let t = tree(&ctx, &mut app, Vec::new());
        assert_eq!(rows(&t), ["Ground", "Hero", "Sky"]);
        let toggle = t.nodes.iter().map(|(_, n)| n).find(|n| n.label() == Some("View only the active layer")).and_then(|n| n.bounds()).expect("the toggle");
        let at = Pos2::new(((toggle.x0 + toggle.x1) * 0.5) as f32, ((toggle.y0 + toggle.y1) * 0.5) as f32);
        click(&ctx, &mut app, at, Modifiers::NONE);
        let t = tree(&ctx, &mut app, Vec::new());
        assert!(app.tl_only_active);
        assert_eq!(rows(&t), ["Ground"], "only the active layer's row");
        click(&ctx, &mut app, at, Modifiers::NONE);
        let t = tree(&ctx, &mut app, Vec::new());
        assert_eq!(rows(&t), ["Ground", "Hero", "Sky"], "every row back");
    }

    /// #653: with View Only the Active Layer on, an active folder keeps the layers inside it
    /// (nested folders included, still respecting closed folders) while hiding unrelated layers.
    #[test]
    fn view_only_active_layer_keeps_an_active_folders_contents() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.show_panel(crate::dock::Panel::Timeline);
        let outside = app.s.layer;
        app.run("layer.rename", json!({"layer": outside.0, "name": "Outside"}));
        let folder = LayerId(app.run("layer.new_folder", json!({"name": "Props", "wrap": false})).expect("folder")["layer"].as_u64().expect("id"));
        let a = LayerId(app.run("layer.new", json!({"name": "Child A"})).expect("a")["layer"].as_u64().expect("id"));
        let b = LayerId(app.run("layer.new", json!({"name": "Child B"})).expect("b")["layer"].as_u64().expect("id"));
        let sub = LayerId(app.run("layer.new_folder", json!({"name": "Nested", "wrap": false})).expect("sub")["layer"].as_u64().expect("id"));
        let deep = LayerId(app.run("layer.new", json!({"name": "Deep"})).expect("deep")["layer"].as_u64().expect("id"));
        app.run("layer.move", json!({"layer": a.0, "into": folder.0}));
        app.run("layer.move", json!({"layer": b.0, "into": folder.0}));
        app.run("layer.move", json!({"layer": sub.0, "into": folder.0}));
        app.run("layer.move", json!({"layer": deep.0, "into": sub.0}));
        app.run("layer.select", json!({"layer": folder.0}));
        app.tl_only_active = true;
        let tree = |ctx: &egui::Context, app: &mut App| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.expect("the accessibility tree")
        };
        let rows = |t: &egui::accesskit::TreeUpdate| {
            ["Props", "Child A", "Child B", "Nested", "Deep", "Outside"]
                .into_iter()
                .filter(|n| t.nodes.iter().any(|(_, x)| x.label().is_some_and(|l| l.starts_with(&format!("{n} · ")))))
                .collect::<Vec<_>>()
        };
        tree(&ctx, &mut app);
        let t = tree(&ctx, &mut app);
        assert_eq!(rows(&t), ["Props", "Child A", "Child B", "Nested", "Deep"], "active folder keeps its contents and hides unrelated layers");
        app.tl_collapsed.insert(sub);
        let t = tree(&ctx, &mut app);
        assert_eq!(rows(&t), ["Props", "Child A", "Child B", "Nested"], "a closed nested folder hides its own children");
        app.tl_collapsed.insert(folder);
        let t = tree(&ctx, &mut app);
        assert_eq!(rows(&t), ["Props"], "closing the active folder hides its contents");
        app.run("layer.select", json!({"layer": outside.0}));
        let t = tree(&ctx, &mut app);
        assert_eq!(rows(&t), ["Outside"], "a non-folder active layer shows only its own row");
    }

    /// #653: with View Only the Active Layer on and a folder active, dragging an unselected child
    /// onto a sibling keeps the folder's rows available to drop on so the order changes, and
    /// pressing Esc still cancels without moving anything.
    #[test]
    fn view_only_active_layer_keeps_a_folders_rows_while_dragging_a_child() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.show_panel(crate::dock::Panel::Timeline);
        let outside = app.s.layer;
        app.run("layer.rename", json!({"layer": outside.0, "name": "Outside"}));
        let folder = LayerId(app.run("layer.new_folder", json!({"name": "Props", "wrap": false})).expect("folder")["layer"].as_u64().expect("id"));
        let a = LayerId(app.run("layer.new", json!({"name": "Child A"})).expect("a")["layer"].as_u64().expect("id"));
        let b = LayerId(app.run("layer.new", json!({"name": "Child B"})).expect("b")["layer"].as_u64().expect("id"));
        app.run("layer.move", json!({"layer": a.0, "into": folder.0}));
        app.run("layer.move", json!({"layer": b.0, "into": folder.0}));
        app.run("layer.select", json!({"layer": folder.0}));
        app.tl_only_active = true;
        settle(&ctx, &mut app);

        let pos_of = |app: &App, id: LayerId| app.s.timeline().layers.iter().position(|l| l.id == id).expect("layer exists");
        let (top, bottom) = if pos_of(&app, a) < pos_of(&app, b) { (a, b) } else { (b, a) };
        let shown_ids = |app: &App| app.drop.timeline.as_ref().expect("the timeline drew").rows.iter().map(|(_, id)| *id).collect::<Vec<_>>();
        let on_name = |app: &App, id: LayerId, t: f32| {
            let rect = app.drop.timeline.as_ref().expect("the timeline drew").rows.iter().find(|(_, l)| *l == id).map(|(r, _)| *r).expect("row shows");
            pos2(rect.left() + 70.0, rect.top() + rect.height() * t)
        };

        // Cancelling a drag with Esc keeps the folder's rows while dragging and leaves the order alone.
        let before: Vec<LayerId> = app.s.timeline().layers.iter().map(|l| l.id).collect();
        let (from, to) = (on_name(&app, top, 0.5), on_name(&app, bottom, 0.8));
        frame(&ctx, &mut app, vec![Event::PointerMoved(from)], Modifiers::NONE);
        frame(&ctx, &mut app, vec![button(from, true, Modifiers::NONE)], Modifiers::NONE);
        for i in 1..=10 {
            frame(&ctx, &mut app, vec![Event::PointerMoved(from + (to - from) * (i as f32 / 10.0))], Modifiers::NONE);
        }
        assert!(app.tl_layer_drag.is_some(), "child drag is active");
        let mid = shown_ids(&app);
        assert!(mid.contains(&folder) && mid.contains(&top) && mid.contains(&bottom) && !mid.contains(&outside), "folder rows stay available while dragging: {mid:?}");
        frame(&ctx, &mut app, vec![Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }], Modifiers::NONE);
        assert!(app.tl_layer_drag.is_none(), "Esc cancels the drag");
        frame(&ctx, &mut app, vec![button(to, false, Modifiers::NONE)], Modifiers::NONE);
        settle(&ctx, &mut app);
        assert_eq!(app.s.timeline().layers.iter().map(|l| l.id).collect::<Vec<_>>(), before, "cancelled drag leaves order unchanged");

        // Re-select the folder and drag the upper child onto the lower half of its sibling: the order swaps.
        app.run("layer.select", json!({"layer": folder.0}));
        settle(&ctx, &mut app);
        let (from, to) = (on_name(&app, top, 0.5), on_name(&app, bottom, 0.8));
        drag(&ctx, &mut app, from, to, Modifiers::NONE);
        assert!(app.tl_layer_drag.is_none(), "drag finished");
        assert!(pos_of(&app, bottom) < pos_of(&app, top), "dropped child moved below its sibling");
        assert_eq!(app.s.timeline().layer(top).and_then(|l| l.parent), Some(folder), "moved child stays inside the folder");
        assert_eq!(app.s.timeline().layer(bottom).and_then(|l| l.parent), Some(folder), "sibling stays inside the folder");
        assert_eq!(shown_ids(&app), vec![top], "after the drag ends, the filter follows the now-active child");
    }

    /// A bone, width point or pin picked with a tool must not take Delete ahead of the artwork that
    /// a frame click selects.
    #[test]
    fn a_frame_click_clears_the_tool_selections_delete_would_take() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        let l = app.s.layer;
        app.run("draw.rect", json!({"x": 0, "y": 0, "w": 20, "h": 20, "fill": "#000000", "stroke": null, "object": true}));
        app.bone_sel = Some(anicraft_engine::doc::BoneId(1));
        app.width_sel = Some((anicraft_engine::doc::ElementId(1), 0));
        app.warp_pin = Some((anicraft_engine::doc::ElementId(1), anicraft_engine::doc::warp::PinId(0)));
        app.frame_sel = Some(FrameSel::cell(l, 0));
        select_frame_art(&mut app);
        assert!(app.bone_sel.is_none() && app.width_sel.is_none() && app.warp_pin.is_none(), "a tool selection survived the frame click");
        assert!(!app.s.selection.is_empty(), "the artwork is selected");
        assert_eq!(app.status.as_ref().map(|s| s.text.as_str()), Some("1 element selected"), "the status line says how much artwork was selected");
    }

    /// With Edit Multiple Frames on, a frame click takes the artwork as its own selection, and the
    /// playhead's selection lets go.
    #[test]
    fn a_frame_click_with_edit_multiple_frames_takes_the_artwork() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        let l = app.s.layer;
        app.run("draw.rect", json!({"x": 0, "y": 0, "w": 20, "h": 20, "fill": "#000000", "stroke": null, "object": true}));
        app.onion.edit_multiple = true;
        app.frame_sel = Some(FrameSel::cell(l, 0));
        select_frame_art(&mut app);
        assert_eq!(app.onion_ui.sel.len(), 1, "one item, on its keyframe");
        assert!(app.s.selection.is_empty(), "the playhead lets go");
        assert_eq!(app.status.as_ref().map(|s| s.text.as_str()), Some("1 element selected"), "the status line counts the multi-frame selection");
    }

    /// Selecting frames announces how much artwork they took: several elements count up, and a
    /// blank frame says nothing is selected — with Edit Multiple Frames on as well as off, where
    /// the blank frame also lets go of the multi-frame selection from before.
    #[test]
    fn selecting_frames_announces_how_much_artwork_was_selected() {
        for editing in [false, true] {
            let ctx = egui::Context::default();
            let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
            let l = app.s.layer;
            app.run("draw.rect", json!({"x": 0, "y": 0, "w": 20, "h": 20, "fill": "#000000", "stroke": null, "object": true}));
            app.run("draw.rect", json!({"x": 40, "y": 0, "w": 20, "h": 20, "fill": "#000000", "stroke": null, "object": true}));
            app.run("timeline.insert_frame", json!({"layer": l.0, "frame": 0, "count": 4}));
            app.onion.edit_multiple = editing;
            app.frame_sel = Some(FrameSel::cell(l, 0));
            select_frame_art(&mut app);
            assert_eq!(app.status.as_ref().map(|s| s.text.as_str()), Some("2 elements selected"), "both rectangles (Edit Multiple Frames: {editing})");
            // A blank keyframe past the artwork: nothing is selected, and it says so.
            app.run("timeline.insert_blank_keyframe", json!({"layer": l.0, "frame": 5}));
            app.s.set_frame(5);
            app.frame_sel = Some(FrameSel::cell(l, 5));
            select_frame_art(&mut app);
            assert!(app.s.selection.is_empty() && app.onion_ui.sel.is_empty(), "nothing stays selected (Edit Multiple Frames: {editing})");
            assert_eq!(app.status.as_ref().map(|s| s.text.as_str()), Some("No artwork selected"), "a blank frame says so (Edit Multiple Frames: {editing})");
        }
    }

    /// #653: at any reachable layers-column width (down to the narrowest), the View Only the
    /// Active Layer toggle never overlaps the parenting toggle or the all-layers controls.
    #[test]
    fn view_only_active_layer_toggle_clears_other_header_controls_when_narrow() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.show_panel(crate::dock::Panel::Timeline);
        let tree = |ctx: &egui::Context, app: &mut App| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.expect("the accessibility tree")
        };
        let bounds = |t: &egui::accesskit::TreeUpdate, names: &[&str]| {
            let b = t.nodes.iter().map(|(_, n)| n).find(|n| n.label().is_some_and(|l| names.contains(&l))).and_then(|n| n.bounds()).unwrap_or_else(|| panic!("no control in {names:?}"));
            Rect::from_min_max(pos2(b.x0 as f32, b.y0 as f32), pos2(b.x1 as f32, b.y1 as f32))
        };
        for width in [*crate::prefs::LAYER_W_RANGE.start(), 180.0, 200.0, crate::prefs::LAYER_W_DEFAULT] {
            app.prefs.timeline_layer_w = width;
            tree(&ctx, &mut app);
            let t = tree(&ctx, &mut app);
            let only = bounds(&t, &["View only the active layer"]);
            let parent = bounds(&t, &["Parenting view"]);
            let eye = bounds(&t, &["Hide all layers", "Show all layers"]);
            let lock = bounds(&t, &["Lock all layers", "Unlock all layers"]);
            let outline = bounds(&t, &["Show all layers as outlines", "Show all layers as artwork"]);
            for (name, other) in [("Parenting view", parent), ("Hide/Show all layers", eye), ("Lock/Unlock all layers", lock), ("Outline all layers", outline)] {
                assert!(!only.intersects(other), "View only the active layer ({only:?}) intersects {name} ({other:?}) at width {width}");
            }
            assert!(!parent.intersects(eye), "Parenting view ({parent:?}) intersects Hide/Show all layers ({eye:?}) at width {width}");
        }
    }

    #[test]
    fn a_ruler_press_moves_the_playhead_before_release() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.show_panel(crate::dock::Panel::Timeline);
        let layer = app.s.layer;
        app.run("timeline.insert_frame", json!({"layer": layer.0, "frame": 0, "count": 7}));
        app.s.set_frame(0);
        settle(&ctx, &mut app);
        let Some((cells, x0, cell_w, scroll)) = ctx.data(|d| d.get_temp::<(Rect, f32, f32, f32)>(egui::Id::unique("tl_geometry"))) else { panic!("the timeline drew") };
        let target = 3;
        let at = pos2(x0 + (target as f32 - scroll + 0.5) * cell_w, cells.top() - RULER_H / 2.0);
        frame(&ctx, &mut app, vec![Event::PointerMoved(at)], Modifiers::NONE);
        assert_eq!(app.s.frame, 0, "hovering leaves the playhead in place");

        frame(&ctx, &mut app, vec![button(at, true, Modifiers::NONE)], Modifiers::NONE);
        assert_eq!(app.s.frame, target, "pressing the ruler moves the playhead before release");
    }

    #[test]
    fn timeline_context_menus_close_on_window_focus_loss() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.show_panel(crate::dock::Panel::Timeline);
        settle(&ctx, &mut app);
        let (cells, x0, cell_w, scroll) = ctx.data(|d| d.get_temp::<(Rect, f32, f32, f32)>(egui::Id::unique("tl_geometry"))).expect("the timeline drew");
        let x = x0 + (0.5 - scroll) * cell_w;

        let focus = |app: &mut App, focused| {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))),
                focused,
                events: vec![Event::WindowFocused(focused)],
                ..Default::default()
            };
            eframe::App::raw_input_hook(app, &ctx, &mut input);
            ctx.run_ui(input, |ui| app.frame(ui)).textures_delta.clear();
        };

        for (menu, y) in [("frame cell", cells.center().y), ("ruler", cells.top() - RULER_H / 2.0)] {
            let at = pos2(x, y);
            let secondary = |pressed| Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
            frame(&ctx, &mut app, vec![Event::PointerMoved(at)], Modifiers::NONE);
            frame(&ctx, &mut app, vec![secondary(true)], Modifiers::NONE);
            frame(&ctx, &mut app, vec![secondary(false)], Modifiers::NONE);
            settle(&ctx, &mut app);
            assert!(egui::Popup::is_any_open(&ctx), "{menu} menu opened");

            let before = (app.s.frame, app.s.history_len());
            focus(&mut app, false);
            assert!(!egui::Popup::is_any_open(&ctx), "{menu} menu closed on focus loss");
            focus(&mut app, true);
            assert!(!egui::Popup::is_any_open(&ctx), "{menu} menu stayed closed on refocus");
            assert_eq!((app.s.frame, app.s.history_len()), before);
        }
    }

    #[test]
    fn the_ruler_playhead_stops_at_the_last_frame_with_material() {
        assert_eq!(playhead_target(26, 8), 7);
        assert_eq!(playhead_target(3, 8), 3);
        assert_eq!(playhead_target(0, 0), 0);
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.show_panel(crate::dock::Panel::Timeline);
        let layer = app.s.layer;
        app.run("timeline.insert_frame", json!({"layer": layer.0, "frame": 0, "count": 7}));
        app.s.set_frame(0);
        settle(&ctx, &mut app);
        assert_eq!(app.s.frame_count(), 8);
        // Where the active row's frames are drawn, as the timeline drew them.
        let row = ctx.data(|d| d.get_temp::<(egui::Rect, f32, f32, f32)>(egui::Id::unique("tl_geometry")));
        let Some((cells, x0, cell_w, scroll)) = row else { panic!("the timeline drew") };
        // The ruler sits directly above the cells; the frame's column is its centre.
        let y = cells.top() - RULER_H / 2.0;
        let x = |f: u32| x0 + (f as f32 - scroll) * cell_w + cell_w * 0.5;
        // Dragging past the material stops at the last frame that has it (#352).
        drag(&ctx, &mut app, pos2(x(2), y), pos2(x(26), y), Modifiers::NONE);
        assert_eq!(app.s.frame, 7);
        // A click past the end clamps too, while a drag inside still moves freely.
        drag(&ctx, &mut app, pos2(x(7), y), pos2(x(3), y), Modifiers::NONE);
        assert_eq!(app.s.frame, 3);
        click(&ctx, &mut app, pos2(x(12), y), Modifiers::NONE);
        assert_eq!(app.s.frame, 7);
    }
}

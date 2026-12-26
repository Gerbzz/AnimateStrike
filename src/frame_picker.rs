//! The Frame Picker panel (P-026, ADR 0141): the frames of the selected graphic instance's
//! symbol, as pictures or a list, to choose the frame the instance starts on without opening
//! the symbol: mouth shapes for lip-sync, hands, poses.
//!
//! A click (or Enter or Space on the focused frame) is `element.set_loop {first_frame}`, so
//! the panel does nothing a script can't; with Create Keyframe on it carries `keyframe: true`,
//! and the change starts at the playhead. The list comes from `library.symbol_frames`, a page
//! at a time, and is asked for again only when the document, the symbol, the filter or the page
//! changes, never per repaint. Pictures are drawn by the CPU oracle, a few per repaint, for the
//! frames in view only.
//!
//! Keyboard: the frames are one Tab stop each; with a frame focused the arrow keys move
//! egui's focus through the grid (Left and Right by one, Up and Down by a row, Home and End to
//! the page's ends), so a screen reader and a magnifier follow.
//!
//! Behaviour learned from Adobe's public help page on the frame picker; nothing was copied.

use crate::a11y::{self, Named};
use crate::app::App;
use crate::prefs::ThumbnailBackground;
use crate::theme::{T, TARGET, THUMB_CHECKER, THUMB_DARK, THUMB_LIGHT, Type, color, font, text, to_color32};
use anicraft_engine::doc::{Document, ElementKind, LoopMode, Rgba, SymbolId, SymbolKind};
use anicraft_engine::{StateId, geom};
use egui::{Key, Rect, Role, Sense, Stroke, StrokeKind, pos2, vec2};
use serde_json::{Value, json};
use std::collections::HashMap;

/// Frames listed at once: a page. Longer symbols are paged through.
const PAGE: u32 = 200;
/// A picture's edge, in points: the slider's range and where it starts.
const SIZE: std::ops::RangeInclusive<f32> = 40.0..=160.0;
const SIZE_DEFAULT: f32 = 72.0;
/// A list row's picture edge and the gap between cells.
const LIST_THUMB: f32 = TARGET;
const GAP: f32 = 4.0;
/// Room under a picture for its frame number and label.
const CAPTION: f32 = 18.0;
/// Pictures drawn per repaint at most, and the time they may take together.
const THUMBS_PER_PASS: usize = 6;
const THUMB_BUDGET: std::time::Duration = std::time::Duration::from_millis(8);
/// The largest picture rendered, in pixels a side.
const MAX_THUMB_PX: u32 = 512;
/// The panel-coloured rim round a picture's background, where the frame's marks are drawn.
const RIM: f32 = 2.0;
/// A checkerboard square's edge, in points.
const CHECK: f32 = 6.0;

/// How the frames show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum View {
    /// Pictures in a grid that follows the panel's width.
    #[default]
    Thumbnails,
    /// One frame a row: a small picture, the frame number and its label.
    List,
}

/// One listed frame.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    frame: u32,
    key: bool,
    label: String,
}

/// A page of a symbol's frames, and what it was listed for.
struct Listing {
    key: (StateId, SymbolId, bool, u32),
    name: String,
    kind: SymbolKind,
    total: u32,
    rows: Vec<Row>,
    next: Option<u32>,
    /// The symbol's box over all its keyframes: every picture frames this, so they line up.
    bounds: geom::Rect,
}

/// The panel's view state (never in the document).
pub struct FramePicker {
    pub view: View,
    /// A pick makes a keyframe at the playhead first (`element.set_loop {keyframe: true}`).
    pub create_keyframe: bool,
    /// Only frames where a keyframe starts.
    pub keys_only: bool,
    /// A picture's edge in the thumbnail view, in points.
    pub size: f32,
    /// The symbol the panel stays on whatever is selected.
    pub pinned: Option<SymbolId>,
    /// The first frame of the page showing.
    from: u32,
    listing: Option<Listing>,
    /// Pictures of the listed symbol's frames, and what they were drawn for.
    thumbs: HashMap<u32, egui::TextureHandle>,
    thumbs_key: Option<(StateId, SymbolId, u32)>,
    /// The document at that state (cheap: a persistent tree), to tell a new Stage colour from
    /// an edit that changes the pictures.
    thumbs_doc: Option<Document>,
    /// The frame to move keyboard focus to on the next repaint.
    focus: Option<u32>,
    /// Times the list was asked for (tests: it is not per repaint).
    #[cfg(test)]
    pub listed: usize,
}

impl Default for FramePicker {
    fn default() -> FramePicker {
        FramePicker { view: View::default(), create_keyframe: false, keys_only: false, size: SIZE_DEFAULT, pinned: None, from: 0, listing: None, thumbs: HashMap::new(), thumbs_key: None, thumbs_doc: None, focus: None, #[cfg(test)] listed: 0 }
    }
}

impl FramePicker {
    /// The document shown is another one from here on: its pictures and the copy they were drawn
    /// from (which holds its bitmaps and sounds) are let go.
    pub fn forget_document(&mut self) {
        self.thumbs.clear();
        self.thumbs_key = None;
        self.thumbs_doc = None;
    }

    /// Whether anything of a document is still held for the pictures.
    #[cfg(test)]
    pub fn holds_document(&self) -> bool {
        self.thumbs_doc.is_some() || self.thumbs_key.is_some() || !self.thumbs.is_empty()
    }
}

/// The selected symbol instance the panel is for: its symbol, looping and first frame.
struct Picked {
    symbol: SymbolId,
    mode: LoopMode,
    first: u32,
}

fn selected_instance(app: &App) -> Option<Picked> {
    app.s.selected_elements().into_iter().find_map(|(_, e)| match &e.kind {
        ElementKind::Symbol { symbol, loop_mode, first_frame, .. } => Some(Picked { symbol: *symbol, mode: *loop_mode, first: *first_frame }),
        _ => None,
    })
}

/// The page of `symbol` at `from`, listed again only when its key changed.
fn listing(app: &mut App, symbol: SymbolId) -> Option<&Listing> {
    let key = (app.s.state, symbol, app.frame_picker.keys_only, app.frame_picker.from);
    if app.frame_picker.listing.as_ref().is_none_or(|l| l.key != key) {
        let v = app.s.execute("library.symbol_frames", &json!({"symbol": symbol.0, "from": key.3, "limit": PAGE, "keyframes": key.2})).ok()?;
        #[cfg(test)]
        {
            app.frame_picker.listed += 1;
        }
        let sym = app.s.doc.symbol(symbol)?;
        let rows = v["list"].as_array().map(|a| a.iter().filter_map(|r| Some(Row { frame: u32::try_from(r["frame"].as_u64()?).ok()?, key: r["key"].as_bool().unwrap_or(false), label: r["label"].as_str().unwrap_or("").to_string() })).collect()).unwrap_or_default();
        let total = v["frames"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
        let next = v["next"].as_u64().and_then(|n| u32::try_from(n).ok());
        app.frame_picker.listing = Some(Listing { key, name: sym.name.clone(), kind: sym.kind, total, rows, next, bounds: anicraft_engine::doc::symbol_box(&app.s.doc, sym) });
    }
    app.frame_picker.listing.as_ref()
}

/// Whether `now` is `was` but for the Stage colour, which no picture holds. The documents are
/// compared only when that colour changed, so other edits cost nothing more.
fn only_stage_colour_differs(was: &Document, now: &Document) -> bool {
    if was.stage.background == now.stage.background {
        return false;
    }
    let mut was = was.clone();
    was.stage.background = now.stage.background;
    was == *now
}

/// A picture of frame `frame` of `symbol`, `px` pixels a side, framed on `bounds`.
fn picture(ctx: &egui::Context, app: &App, symbol: SymbolId, frame: u32, bounds: &geom::Rect, px: u32) -> Option<egui::TextureHandle> {
    let sym = app.s.doc.symbol(symbol)?;
    if bounds.is_empty() || !(bounds.width().is_finite() && bounds.height().is_finite()) {
        return None;
    }
    let dl = anicraft_engine::doc::evaluate_timeline(&app.s.doc, &sym.timeline, frame);
    let side = px as f32;
    // A little room for strokes, which the box leaves out.
    let s = ((side - 6.0) / bounds.width().max(1e-3)).min((side - 6.0) / bounds.height().max(1e-3)).clamp(1e-4, 64.0);
    let c = bounds.center();
    let transform = geom::Affine::translate(side / 2.0, side / 2.0).mul(&geom::Affine::scale(s, s)).mul(&geom::Affine::translate(-c.x, -c.y));
    let view = anicraft_engine::render::View { transform, width: px, height: px, background: None };
    let (pm, _) = anicraft_engine::render::render(&dl, &view).ok()?;
    let image = egui::ColorImage::from_rgba_premultiplied([px as usize, px as usize], &pm.to_premul_rgba8());
    Some(ctx.load_texture("frame-picker", image, egui::TextureOptions::LINEAR))
}

/// Paints what a frame's picture sits on (#984). The pictures themselves are transparent, so a
/// change of choice or of Stage colour shows on the next repaint with nothing redrawn.
fn paint_background(p: &egui::Painter, r: Rect, choice: ThumbnailBackground, stage: Rgba) {
    let fill = match choice {
        // Opaque, as the stage's paper is.
        ThumbnailBackground::Stage => to_color32(Rgba { a: 1.0, ..stage }),
        ThumbnailBackground::Light => THUMB_LIGHT,
        ThumbnailBackground::Dark => THUMB_DARK,
        ThumbnailBackground::Checkerboard => THUMB_CHECKER[0],
    };
    p.rect_filled(r, T.rc(), fill);
    if choice != ThumbnailBackground::Checkerboard {
        return;
    }
    let (cols, rows) = ((r.width() / CHECK).ceil() as usize, (r.height() / CHECK).ceil() as usize);
    for (x, y) in (0..cols).flat_map(|x| (0..rows).map(move |y| (x, y))).filter(|(x, y)| (x + y) % 2 == 1) {
        let square = Rect::from_min_size(r.min + vec2(x as f32, y as f32) * CHECK, vec2(CHECK, CHECK));
        // Square but for the picture's own corners, which are rounded as the base is.
        let (left, top, right, bottom) = (x == 0, y == 0, x + 1 == cols, y + 1 == rows);
        let (rc, mut corners) = (egui::CornerRadius::from(T.rc()), egui::CornerRadius::ZERO);
        if left && top {
            corners.nw = rc.nw;
        }
        if right && top {
            corners.ne = rc.ne;
        }
        if left && bottom {
            corners.sw = rc.sw;
        }
        if right && bottom {
            corners.se = rc.se;
        }
        p.rect_filled(square.intersect(r), corners, THUMB_CHECKER[1]);
    }
}

/// Chooses the background of the pictures, kept with the preferences.
fn set_background(app: &mut App, ctx: &egui::Context, choice: ThumbnailBackground) {
    let mut p = app.prefs.clone();
    p.thumbnail_background = choice;
    app.set_prefs(ctx, p);
}

/// A frame's name for people and assistive technology: "Frame 3", "Frame 3: smile".
fn frame_name(row: &Row) -> String {
    if row.label.is_empty() { tr!("Frame {n}", n = row.frame + 1) } else { tr!("Frame {n}: {label}", n = row.frame + 1, label = row.label.as_str()) }
}

fn loop_name(m: LoopMode) -> &'static str {
    match m {
        LoopMode::Loop => tr!("Loop"),
        LoopMode::PlayOnce => tr!("Play once"),
        LoopMode::SingleFrame => tr!("Single frame"),
    }
}

/// Selects an instance of `symbol` at the playhead when none is selected (the panel is pinned
/// and the selection went elsewhere): the first one on a layer that can be edited.
fn select_pinned(app: &mut App, symbol: SymbolId) -> bool {
    let found = {
        let tl = app.s.timeline();
        tl.layers.iter().filter(|l| l.visible && !l.locked && !tl.locked_by_folder(l.id)).find_map(|l| {
            let (_, els) = anicraft_engine::doc::evaluate_layer_elements(l, app.s.frame)?;
            els.iter().find(|e| matches!(e.kind, ElementKind::Symbol { symbol: s, .. } if s == symbol)).map(|e| (l.id, e.id))
        })
    };
    match found {
        Some((layer, el)) => app.run("element.select", json!({"ids": [el.0], "layer": layer.0})).is_some(),
        None => false,
    }
}

/// Chooses `frame` as the first frame of the selected instances.
fn pick(app: &mut App, symbol: SymbolId, frame: u32, name: &str) {
    if selected_instance(app).is_none_or(|p| p.symbol != symbol) && !select_pinned(app, symbol) {
        app.status_err(tr!("No instance of this symbol is on the stage at this frame."));
        return;
    }
    let keyframe = app.frame_picker.create_keyframe;
    if let Some(v) = app.run("element.set_loop", json!({"first_frame": frame, "keyframe": keyframe})) {
        // Said aloud too: the change is on the stage, away from the panel's focus.
        let made = v.get("keyframe").and_then(Value::as_bool).unwrap_or(false);
        app.status_ok(if made { tr!("{frame} is the instance's first frame, from a new keyframe at the playhead.", frame = name) } else { tr!("{frame} is the instance's first frame.", frame = name) });
    }
}

pub fn panel(app: &mut App, ui: &mut egui::Ui) {
    let picked = selected_instance(app);
    // A pin holds while its symbol is in the Library.
    if app.frame_picker.pinned.is_some_and(|id| app.s.doc.symbol(id).is_none()) {
        app.frame_picker.pinned = None;
    }
    let Some(symbol) = app.frame_picker.pinned.or(picked.as_ref().map(|p| p.symbol)) else {
        ui.label(text(Type::Caption, tr!("Select a graphic symbol instance on the stage to choose the frame it starts on.")));
        return;
    };
    // Another symbol starts on its first page.
    if app.frame_picker.listing.as_ref().is_some_and(|l| l.key.1 != symbol) {
        app.frame_picker.from = 0;
    }
    let Some((name, kind, total, rows, next, bounds)) = listing(app, symbol).map(|l| (l.name.clone(), l.kind, l.total, l.rows.clone(), l.next, l.bounds)) else { return };
    // The instance the picks go to, when it is this symbol's.
    let mine = picked.filter(|p| p.symbol == symbol);

    // ---- what it is for, and the pin ----
    ui.horizontal(|ui| {
        let frames = trn!("{n} frame", "{n} frames", total);
        ui.label(text(Type::Label, name.as_str()));
        ui.label(text(Type::Data, frames));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut pinned = app.frame_picker.pinned.is_some();
            if crate::theme::checkbox(ui, &mut pinned, tr!("Pin")).on_hover_text(tr!("Stay on this symbol whatever is selected; a pick then goes to its instance at the playhead")).named(tr!("Pin this symbol")).changed() {
                app.frame_picker.pinned = pinned.then_some(symbol);
            }
        });
    });
    if kind != SymbolKind::Graphic {
        ui.label(text(Type::Caption, tr!("A movie clip or button plays its own timeline, so its first frame has no effect. Set the instance's symbol Type to Graphic in Properties to pose it frame by frame.")));
    }

    // ---- looping, and Create Keyframe ----
    ui.horizontal_wrapped(|ui| {
        if let Some(p) = &mine {
            ui.label(tr!("Looping"));
            egui::ComboBox::from_id_salt("frame_picker_loop").selected_text(loop_name(p.mode)).show_ui(ui, |ui| {
                for (m, key) in [(LoopMode::Loop, "loop"), (LoopMode::PlayOnce, "play_once"), (LoopMode::SingleFrame, "single_frame")] {
                    if ui.selectable_label(m == p.mode, loop_name(m)).clicked() && m != p.mode {
                        app.run("element.set_loop", json!({"loop": key}));
                    }
                }
            })
            .response
            .on_hover_text(tr!("Single frame holds the chosen frame; Loop and Play once play on from it"))
            .set_name(tr!("Looping of the selected instance"));
        }
    });
    // (A row of its own: it fits the narrowest dock.)
    ui.horizontal_wrapped(|ui| {
        crate::theme::checkbox(ui, &mut app.frame_picker.create_keyframe, tr!("Create keyframe")).on_hover_text(tr!("A pick makes a keyframe at the playhead first, so the frames before keep what they showed (lip-sync, pose to pose)"));
    });

    // ---- which frames, and how they show ----
    ui.horizontal_wrapped(|ui| {
        let was = app.frame_picker.keys_only;
        egui::ComboBox::from_id_salt("frame_picker_filter").selected_text(if was { tr!("Keyframes only") } else { tr!("All frames") }).show_ui(ui, |ui| {
            if ui.selectable_label(!was, tr!("All frames")).clicked() {
                app.frame_picker.keys_only = false;
            }
            if ui.selectable_label(was, tr!("Keyframes only")).on_hover_text(tr!("Only the frames where a keyframe starts: one per drawn pose")).clicked() {
                app.frame_picker.keys_only = true;
            }
        })
        .response
        .set_name(tr!("Frames to show"));
        if app.frame_picker.keys_only != was {
            app.frame_picker.from = 0;
        }
        for (v, label, tip) in [(View::Thumbnails, tr!("Pictures"), tr!("Frames as pictures in a grid")), (View::List, tr!("List"), tr!("One frame a row, with its number and label"))] {
            if ui.selectable_label(app.frame_picker.view == v, label).on_hover_text(tip).clicked() {
                app.frame_picker.view = v;
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!("Background"));
        let now = app.prefs.thumbnail_background;
        let mut choice = now;
        let shown = ThumbnailBackground::ALL.iter().find(|(v, _)| *v == now).map_or("", |(_, label)| crate::i18n::t(label));
        egui::ComboBox::from_id_salt("frame_picker_background")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for (v, label) in ThumbnailBackground::ALL {
                    ui.selectable_value(&mut choice, v, crate::i18n::t(label));
                }
            })
            .response
            .on_hover_text(tr!("What shows behind the artwork in the pictures; the artwork and exports don't change"))
            .set_name(tr!("Background of the pictures"));
        if choice != now {
            set_background(app, ui.ctx(), choice);
        }
    });
    if app.frame_picker.view == View::Thumbnails {
        ui.horizontal(|ui| {
            // The bar gives way to its number in a narrow dock.
            ui.spacing_mut().slider_width = (ui.available_width() - 96.0).clamp(24.0, 140.0);
            a11y::slider(ui, &mut app.frame_picker.size, SIZE, tr!("Picture size"), a11y::SliderLook { suffix: " px", max_decimals: Some(0), ..Default::default() }).on_hover_text(tr!("Smaller pictures fit more frames in view"));
        });
    }

    // ---- the page ----
    let list = app.frame_picker.view == View::List;
    let edge = if list { LIST_THUMB } else { app.frame_picker.size.clamp(*SIZE.start(), *SIZE.end()) };
    let px = ((edge * ui.ctx().pixels_per_point().clamp(0.5, 4.0)).round() as u32).clamp(8, MAX_THUMB_PX);
    let tkey = Some((app.s.state, symbol, px));
    if app.frame_picker.thumbs_key != tkey {
        let same_size = app.frame_picker.thumbs_key.is_some_and(|k| (k.1, k.2) == (symbol, px));
        if !(same_size && app.frame_picker.thumbs_doc.as_ref().is_some_and(|was| only_stage_colour_differs(was, &app.s.doc))) {
            app.frame_picker.thumbs.clear();
        }
        app.frame_picker.thumbs_key = tkey;
        app.frame_picker.thumbs_doc = Some(app.s.doc.clone());
    }
    // Leave room for the pager under the frames.
    let pager = app.frame_picker.from > 0 || next.is_some();
    let height = (ui.available_height() - if pager { TARGET + 8.0 } else { 0.0 }).max(edge + CAPTION);
    let cell = if list { vec2(ui.available_width().max(edge), edge.max(TARGET)) } else { vec2(edge, edge + CAPTION) };
    let cols = if list { 1 } else { (((ui.available_width() + GAP) / (cell.x + GAP)).floor() as usize).max(1) };
    let focus_to = app.frame_picker.focus.take();
    let started = std::time::Instant::now();
    let mut drawn = 0;
    let mut chosen: Option<(u32, String)> = None;
    let mut move_focus: Option<usize> = None;
    let base = ui.make_persistent_id("frame_picker_cells");
    if rows.is_empty() {
        ui.label(text(Type::Caption, tr!("This symbol has no frames to show.")));
    }
    egui::ScrollArea::vertical().id_salt("frame_picker_scroll").max_height(height).auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        for (r, line) in rows.chunks(cols).enumerate() {
            ui.horizontal(|ui| {
                for (c, row) in line.iter().enumerate() {
                    let index = r * cols + c;
                    let (rect, _) = ui.allocate_exact_size(cell, Sense::hover());
                    let id = base.with(row.frame);
                    let resp = ui.interact(rect, id, Sense::click());
                    let selected = mine.as_ref().is_some_and(|p| p.first == row.frame);
                    let name = frame_name(row);
                    a11y::control(ui, &resp, Role::Button, &name, Some(selected));
                    if focus_to == Some(row.frame) {
                        resp.request_focus();
                        resp.scroll_to_me(None);
                    }
                    if resp.has_focus() {
                        // The arrows walk the grid; egui's own focus moves stay out of it.
                        ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
                        let n = rows.len();
                        let to = ui.input(|i| {
                            if i.key_pressed(Key::ArrowRight) {
                                Some((index + 1).min(n - 1))
                            } else if i.key_pressed(Key::ArrowLeft) {
                                Some(index.saturating_sub(1))
                            } else if i.key_pressed(Key::ArrowDown) {
                                Some(if index + cols < n { index + cols } else { index })
                            } else if i.key_pressed(Key::ArrowUp) {
                                Some(index.checked_sub(cols).unwrap_or(index))
                            } else if i.key_pressed(Key::Home) {
                                Some(0)
                            } else if i.key_pressed(Key::End) {
                                Some(n - 1)
                            } else {
                                None
                            }
                        });
                        if let Some(to) = to.filter(|to| *to != index) {
                            move_focus = Some(to);
                        }
                    }
                    if resp.clicked() {
                        chosen = Some((row.frame, name.clone()));
                    }
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    // The picture: from the cache, or drawn now while this repaint has time.
                    let art = Rect::from_min_size(rect.min, vec2(edge, edge));
                    let p = ui.painter();
                    p.rect_filled(art, T.rc(), T.field);
                    paint_background(p, art.shrink(RIM), app.prefs.thumbnail_background, app.s.doc.stage.background);
                    if !app.frame_picker.thumbs.contains_key(&row.frame) && drawn < THUMBS_PER_PASS && (drawn == 0 || started.elapsed() < THUMB_BUDGET) {
                        drawn += 1;
                        if let Some(tex) = picture(ui.ctx(), app, symbol, row.frame, &bounds, px) {
                            app.frame_picker.thumbs.insert(row.frame, tex);
                        }
                    }
                    match app.frame_picker.thumbs.get(&row.frame) {
                        Some(tex) => {
                            ui.painter().image(tex.id(), art, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
                        }
                        // Not drawn yet (or nothing to draw): the next repaint goes on.
                        None if !bounds.is_empty() => ui.ctx().request_repaint(),
                        None => {}
                    }
                    let p = ui.painter();
                    // The instance's first frame: a heavier frame in the accent colour and its
                    // caption on the selection band (never colour alone). A keyframe: a dot.
                    let hot = resp.hovered() || resp.has_focus();
                    p.rect_stroke(art, T.rc(), Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { T.accent } else if hot { T.text } else { T.border }), StrokeKind::Inside);
                    if row.key {
                        // A halo, so the dot shows on any background.
                        p.circle_filled(art.left_top() + vec2(6.0, 6.0), 4.0, T.field);
                        p.circle_filled(art.left_top() + vec2(6.0, 6.0), 2.5, T.text);
                    }
                    let caption = if list { Rect::from_min_max(pos2(art.right() + GAP, rect.top()), rect.max) } else { Rect::from_min_max(pos2(rect.left(), art.bottom()), rect.max) };
                    if selected {
                        p.rect_filled(caption, T.rc(), T.selection);
                    }
                    let words = if row.label.is_empty() { format!("{}", row.frame + 1) } else { format!("{} · {}", row.frame + 1, row.label) };
                    let galley = p.layout_no_wrap(words, font(Type::Data), if selected { T.text } else { color(Type::Data) });
                    let clip = p.with_clip_rect(caption);
                    let at = if list { pos2(caption.left() + 6.0, caption.center().y - galley.size().y / 2.0) } else { pos2(caption.center().x - galley.size().x.min(caption.width()) / 2.0, caption.center().y - galley.size().y / 2.0) };
                    clip.galley(at, galley, T.text);
                    resp.on_hover_text(if selected { tr!("{frame}: the instance's first frame", frame = name) } else { tr!("{frame}: click to make it the instance's first frame", frame = name) });
                }
            });
        }
    });
    if let Some(to) = move_focus.and_then(|i| rows.get(i)) {
        app.frame_picker.focus = Some(to.frame);
        ui.ctx().request_repaint();
    }

    // ---- earlier and later pages of a long symbol ----
    if pager {
        ui.horizontal(|ui| {
            let from = app.frame_picker.from;
            if ui.add_enabled(from > 0, egui::Button::new(tr!("Earlier"))).on_hover_text(tr!("The frames before these")).named(tr!("Earlier frames")).clicked() {
                // Keyframes only: back to the start (keyframes aren't evenly spaced).
                app.frame_picker.from = if app.frame_picker.keys_only { 0 } else { from.saturating_sub(PAGE) };
            }
            if let (Some(a), Some(b)) = (rows.first(), rows.last()) {
                ui.label(text(Type::Data, tr!("{first}–{last} of {total}", first = a.frame + 1, last = b.frame + 1, total = total)));
            }
            if ui.add_enabled(next.is_some(), egui::Button::new(tr!("Later"))).on_hover_text(tr!("The frames after these")).named(tr!("Later frames")).clicked()
                && let Some(n) = next
            {
                app.frame_picker.from = n;
            }
        });
    }
    if let Some((frame, name)) = chosen {
        pick(app, symbol, frame, &name);
    }
}

/// A sample for screenshots and tests: a graphic symbol "Mouth" of four labelled poses, two
/// frames each, placed on a new layer of the document and selected, single frame, on its third
/// pose. Returns the symbol.
pub fn sample(app: &mut App) -> Option<SymbolId> {
    app.run("layer.new", json!({"name": "Mouth"}))?;
    let oval = app.run("draw.ellipse", json!({"x": 240, "y": 150, "w": 90, "h": 30, "fill": "#7a1f2b", "stroke": "#2b0d12", "stroke_width": 3, "object": true}))?;
    app.run("element.select", json!({"ids": [oval["element"].as_u64()?]}))?;
    let made = app.run("modify.convert_to_symbol", json!({"name": "Mouth", "kind": "graphic"}))?;
    let symbol = SymbolId(made["symbol"].as_u64()?);
    // Four poses inside the symbol: the oval, taller each time.
    app.run("symbol.edit", json!({}))?;
    // i18n-exempt: frame labels are document data (a screenshot sample), not interface text
    for (i, label) in ["rest", "ee", "ah", "oh"].into_iter().enumerate() {
        let f = i as u32 * 2;
        app.run("timeline.goto", json!({"frame": f}));
        if i > 0 {
            app.run("timeline.insert_keyframe", json!({}));
            app.run("edit.select_all", json!({}));
            app.run("element.set_transform", json!({"sy": 1.0 + 0.8 * i as f32}));
        }
        app.run("timeline.set_label", json!({"label": label}));
        app.run("timeline.insert_frame", json!({"frame": f, "count": 1}));
    }
    app.run("symbol.exit", json!({"all": true}));
    app.run("timeline.goto", json!({"frame": 0}));
    app.run("element.set_loop", json!({"loop": "single_frame", "first_frame": 4}));
    Some(symbol)
}

#[cfg(test)]
#[path = "frame_picker_tests.rs"]
mod tests;

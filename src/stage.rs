//! The stage: tiled pictures from the render service, tool interaction and screen-space
//! overlays (ADR 0007).
//!
//! The stage is cut into `TILE`-pixel tiles on a device-pixel grid at the current zoom. Each
//! frame asks for the visible tiles as one batch (plus a one-tile margin as look-ahead), keeps
//! finished tiles as textures. Older opaque tiles can cover the stage while new ones render.
//! Transparent placeholders scale during zoom while no current tiles are ready. Once any
//! current tile is ready, transparent placeholders fill only matching, missing rectangles.
//!
//! Memory and frame time stay flat (ADR 0132). The pictures of a document state and zoom that
//! are no longer on screen go as soon as the view is drawn again, here and in the render
//! service. While the zoom is changing (a pinch, Ctrl+wheel) nothing new is drawn: every frame
//! of it is a zoom level nobody will look at, so the pictures on screen are scaled until the
//! zoom rests. With no render thread (the browser) moving around the stage draws for at most
//! `INLINE_BUDGET` of a frame.

use crate::app::{App, Drag, Tool, XfKind};
use crate::prefs::RenderMode;
use crate::theme::{T, to_color32};
use anicraft_engine::geom::{Affine, Vec2};
use anicraft_engine::render::View;
use anicraft_engine::render_service::{FrameImage, FrameJob, RenderService, make_job_for};
use crate::a11y::Named;
use anicraft_engine::cmds_raw::Grab;
use egui::{Color32, CursorIcon, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use serde_json::json;

mod filtered_array;
#[cfg(test)]
mod playback_tile_tests;

/// Frames rendered ahead of the playhead during playback.
const LOOKAHEAD: u32 = 12;
/// In Auto mode, edits render on the UI thread when the visible tiles last took at most this
/// long in total (keeps 60 fps interaction; heavier scenes fall back to the background worker).
const IMMEDIATE_BUDGET_MS: f32 = 12.0;
/// Tile edge in device pixels: big enough to keep per-tile overhead low, small enough that a
/// pan only needs a strip of new tiles.
pub const TILE: u32 = 512;
/// Tile textures kept on the GPU (≈ 1 MB each); least recently used ones are dropped.
const MAX_TILE_TEXTURES: usize = 192;
/// With no render thread (the browser): the most of one frame spent drawing tiles while
/// moving around the stage. The rest of the view arrives over the next frames.
const INLINE_BUDGET: std::time::Duration = std::time::Duration::from_millis(8);

/// A finished tile on the GPU.
struct TileTex {
    key: u64,
    frame: u32,
    /// The picture set it is of (a document state at a zoom, ADR 0132).
    set: u64,
    /// Stage-space rectangle `[x0, y0, x1, y1]` this tile covers.
    rect: [f32; 4],
    /// Device pixels per stage pixel when the tile was rendered.
    scale: f32,
    tex: TileImage,
    used: u64,
    opaque: bool,
    array: bool,
}

#[derive(PartialEq)]
struct PlaybackView {
    state: anicraft_engine::StateId,
    scene: usize,
    raster: u64,
    scale: f32,
    viewport: [f32; 4],
    camera: bool,
    pasteboard: bool,
    grid_under: bool,
}

struct Playback {
    view: PlaybackView,
    /// The frame still being filled while the playhead advances.
    pending: Option<u32>,
    presented: Option<PresentedFrame>,
}

struct PresentedFrame {
    frame: u32,
    keys: Vec<u64>,
}

/// A tile's texture: uploaded from the CPU's bytes, or drawn there by the GPU stage (ADR 0029).
enum TileImage {
    Uploaded(egui::TextureHandle),
    Drawn(crate::gpu_stage::NativeTile),
}

impl TileImage {
    fn id(&self) -> egui::TextureId {
        match self {
            TileImage::Uploaded(t) => t.id(),
            TileImage::Drawn(t) => t.id(),
        }
    }
}

pub struct Cache {
    tiles: Vec<TileTex>,
    tick: u64,
    /// Render time of the visible tiles the last time they were (re)rendered.
    pub ms: f32,
    /// `(ready, needed)` visible tiles this frame.
    pub ready: (usize, usize),
    pub canvas: Rect,
    /// Device pixels per point when `canvas` was measured.
    canvas_pixels_per_point: f32,
    /// The stage has been laid out once, so `canvas` is where it really was last frame.
    laid_out: bool,
    pub service: Option<RenderService>,
    /// Document state of the picture on screen (an edit makes it differ).
    pub shown_state: Option<anicraft_engine::StateId>,
    /// Move-drag ghost id of the picture on screen (clearing the ghost on release renders a fresh
    /// picture even though `shown_state` didn't change).
    shown_ghost: Option<u64>,
    /// Movie frame of the picture on screen (playing or scrubbing makes it differ).
    shown_frame: Option<u32>,
    playback: Option<Playback>,
    /// The device scale the stage was laid out at last frame: while it differs from this
    /// frame's the zoom is still changing, and no tiles are asked for.
    last_scale: Option<f32>,
    /// The GPU stage (ADR 0019), when this build has it and Preferences ask for it.
    pub gpu: crate::gpu_stage::GpuStage,
    /// Who drew the newest visible tiles: the GPU, or the CPU and why (status bar).
    pub drawn_by: Option<(bool, Option<String>)>,
    /// The selection pattern's texture and the colour it was made in (`selection_pattern`).
    pattern: Option<(Color32, egui::TextureHandle)>,
    array_tiles: Option<crate::array_gizmo::TileBounds>,
    filtered_array: filtered_array::Cache,
    #[cfg(test)]
    pub(crate) disable_filtered_array: bool,
}

impl Default for Cache {
    fn default() -> Self {
        Cache {
            tiles: Vec::new(),
            tick: 0,
            ms: 0.0,
            ready: (0, 0),
            canvas: Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)),
            canvas_pixels_per_point: 1.0,
            laid_out: false,
            service: None,
            shown_state: None,
            shown_ghost: None,
            shown_frame: None,
            playback: None,
            last_scale: None,
            gpu: Default::default(),
            drawn_by: None,
            pattern: None,
            array_tiles: None,
            filtered_array: Default::default(),
            #[cfg(test)]
            disable_filtered_array: false,
        }
    }
}

impl Cache {
    /// `(images, MB, hit %)` of the render cache, for the status bar.
    pub fn stats(&self) -> Option<(usize, f32, f32)> {
        self.service.as_ref().map(|s| {
            let (n, bytes, hits, misses) = s.cache_stats();
            let total = (hits + misses).max(1);
            (n, bytes as f32 / (1024.0 * 1024.0), hits as f32 * 100.0 / total as f32)
        })
    }

    /// Another document is shown from now on (ADR 0112): the tiles of the one put aside go, and
    /// the render service's pictures with them, so only the document on screen holds graphics
    /// memory.
    pub fn forget_document(&mut self) {
        self.tiles.clear();
        self.array_tiles = None;
        self.filtered_array = Default::default();
        self.shown_state = None;
        self.shown_ghost = None;
        self.shown_frame = None;
        self.playback = None;
        self.last_scale = None;
        self.ready = (0, 0);
        if let Some(s) = &self.service {
            s.forget_pictures();
        }
    }

    /// How many tile textures are held (tests).
    #[cfg(test)]
    pub fn tile_count(&self) -> usize {
        self.tiles.len()
    }

    fn has(&mut self, key: u64) -> bool {
        self.tick += 1;
        let tick = self.tick;
        match self.tiles.iter_mut().find(|t| t.key == key) {
            Some(t) => {
                t.used = tick;
                true
            }
            None => false,
        }
    }

    #[cfg(test)]
    pub(crate) fn filtered_array_warmed(&self) -> bool { self.filtered_array.warmed() }

    #[cfg(test)]
    pub(crate) fn filtered_array_presented(&self) -> Option<anicraft_engine::StateId> { self.filtered_array.presented }

    fn upload(&mut self, ctx: &egui::Context, img: &FrameImage, spec: &TileSpec, keep: &[u64], array: bool) -> Option<String> {
        if let Some(e) = &img.error {
            return Some(e.clone());
        }
        if self.tiles.iter().any(|t| t.key == img.key) {
            return None;
        }
        let tex = match &img.native {
            // Already on the window's device: shown as it is, nothing to upload.
            Some(native) => match self.gpu.register(native) {
                Some(t) => TileImage::Drawn(t),
                // English, as the render service's own errors are: translated where it shows.
                None => return Some(tr_noop!("The GPU stage drew a picture the window can't show.").into()),
            },
            None => {
                let image = egui::ColorImage::from_rgba_premultiplied([img.width as usize, img.height as usize], &img.rgba_premul);
                TileImage::Uploaded(ctx.load_texture(format!("tile-{:x}", img.key), image, egui::TextureOptions::LINEAR))
            }
        };
        self.tick += 1;
        self.tiles.push(TileTex { key: img.key, frame: img.frame, set: img.set, rect: spec.rect, scale: spec.view.transform.m[0], tex, used: self.tick, opaque: spec.opaque(), array });
        // Evict least recently used tiles that are not on screen.
        while self.tiles.len() > MAX_TILE_TEXTURES {
            let victim = self.tiles.iter().enumerate().filter(|(_, t)| !keep.contains(&t.key)).min_by_key(|(_, t)| t.used).map(|(i, _)| i);
            match victim {
                Some(i) => {
                    self.tiles.swap_remove(i);
                }
                None => break,
            }
        }
        None
    }
}

/// One tile of the stage at device scale `z`.
struct TileSpec {
    rect: [f32; 4],
    view: View,
}

impl TileSpec {
    fn opaque(&self) -> bool {
        self.view.background.is_some_and(|color| color.a >= 1.0)
    }
}

/// Most tiles along one side: a screen's worth and the look-ahead ring, many times over.
const MAX_TILES_PER_AXIS: usize = 64;

/// The tile spans `(offset, length)` in device pixels along one axis of a stage `len` long that
/// overlap `[lo, hi)`. The stage is cut into `TILE`s from its edge; with `pasteboard`, so is the
/// space before and after it (from the stage's edges outwards), so no tile straddles the edge.
fn spans(len: u32, lo: f32, hi: f32, pasteboard: bool) -> Vec<(i64, u32)> {
    let t = i64::from(TILE);
    let len = i64::from(len);
    let (lo, hi) = (lo.floor().clamp(-1e9, 1e9) as i64, hi.ceil().clamp(-1e9, 1e9) as i64);
    let mut out = Vec::new();
    if pasteboard && lo < 0 {
        // Before the stage: [-(k+1)T, -kT), nearest the stage first.
        let first = (-hi).max(0) / t;
        let last = (-lo - 1) / t;
        let first = first.max(last - MAX_TILES_PER_AXIS as i64 + 1);
        out.extend((first..=last).rev().map(|k| (-(k + 1) * t, TILE)));
    }
    if hi > 0 && lo < len {
        let first = lo.max(0) / t;
        let last = (hi.min(len) - 1) / t;
        out.extend((first..=last).take(MAX_TILES_PER_AXIS).map(|k| (k * t, (t.min(len - k * t)) as u32)));
    }
    if pasteboard && hi > len {
        // After it: [len + kT, len + (k+1)T).
        let first = (lo - len).max(0) / t;
        let last = (hi - len - 1) / t;
        out.extend((first..=last).take(MAX_TILES_PER_AXIS).map(|k| (len + k * t, TILE)));
    }
    out
}

/// Tiles covering stage-device-pixel rect `[x0, x1) × [y0, y1)` (and `margin` tiles around it),
/// nearest to its centre first. The stage's tiles are filled with `bg`; with `pasteboard` the
/// view beyond the stage gets tiles too, transparent over the pasteboard (#245), so artwork
/// there shows while the stage keeps its exact colour and blending.
fn tiles_for(z: f32, stage_px: (u32, u32), px: [f32; 4], margin: u32, bg: Option<anicraft_engine::doc::Rgba>, pasteboard: bool) -> Vec<TileSpec> {
    let (sw, sh) = stage_px;
    if sw == 0 || sh == 0 {
        return Vec::new();
    }
    let m = (margin * TILE) as f32;
    let xs = spans(sw, px[0] - m, px[2] + m, pasteboard);
    let ys = spans(sh, px[1] - m, px[3] + m, pasteboard);
    let (cx, cy) = ((px[0] + px[2]) / 2.0, (px[1] + px[3]) / 2.0);
    let mut out = Vec::new();
    for &(oy, h) in &ys {
        for &(ox, w) in &xs {
            let inside = ox >= 0 && oy >= 0 && ox < i64::from(sw) && oy < i64::from(sh);
            let (fx, fy) = (ox as f32, oy as f32);
            let view = View { transform: Affine::translate(-fx, -fy).mul(&Affine::scale(z, z)), width: w, height: h, background: if inside { bg } else { None } };
            let rect = [fx / z, fy / z, (fx + w as f32) / z, (fy + h as f32) / z];
            out.push(TileSpec { rect, view });
        }
    }
    let d = |s: &TileSpec| {
        let (mx, my) = ((s.rect[0] + s.rect[2]) / 2.0 * z - cx, (s.rect[1] + s.rect[3]) / 2.0 * z - cy);
        mx * mx + my * my
    };
    out.sort_by(|a, b| d(a).total_cmp(&d(b)));
    out
}

/// Most selected elements whose own transformation points Free Transform marks (ADR 0109).
const MAX_ORIGIN_MARKS: usize = 400;
/// Radius (screen points) of the small unfilled circle shown at a symbol instance or group's
/// transformation point while its selection box is hidden during a move drag (#592).
pub(crate) const DRAG_PIVOT_RADIUS: f32 = 3.5;

/// Whether `drag` is moving selected artwork as a whole: keeps a faint press-position ghost under
/// the live artwork (#586, #592). Scale/rotate/skew/pivot handle drags return `false`.
pub(crate) fn is_move_drag(drag: Drag) -> bool {
    matches!(drag, Drag::Move { .. } | Drag::SnapMove { .. } | Drag::MultiMove { .. } | Drag::Transform { kind: XfKind::Move, .. } | Drag::MultiTransform { kind: XfKind::Move, .. })
}

/// Whether selection boxes and raw-shape stipple show on the stage: hidden while a Selection-tool
/// move holds the artwork (#592), shown again on release. Free Transform keeps its box and
/// handles while its body is dragged, as Animate does; only the ghost marks the move there.
pub(crate) fn show_selection_chrome(drag: Drag) -> bool {
    !matches!(drag, Drag::Move { .. } | Drag::SnapMove { .. } | Drag::MultiMove { .. })
}

/// Captures a faint press-position snapshot of the selected artwork when a move drag begins
/// (#586, #592). Returns `None` for non-move drags, Alt-drag copies (where the original stays
/// put), or while previewing through the camera.
fn capture_move_ghost(app: &App, multi: bool, preview: bool, copied: bool) -> Option<std::sync::Arc<anicraft_engine::onion::MoveGhost>> {
    if copied || preview || !is_move_drag(app.drag) {
        return None;
    }
    let alpha = crate::theme::MOVE_GHOST_ALPHA;
    let ghost = if multi && matches!(app.drag, Drag::MultiMove { .. } | Drag::MultiTransform { kind: XfKind::Move, .. }) {
        let (first, last) = crate::onion::range(app);
        app.s.multi_frame_ghost(first, last, &app.onion_ui.sel, alpha)
    } else {
        app.s.move_ghost(alpha)
    };
    ghost.map(std::sync::Arc::new)
}

fn to_v(p: Pos2) -> Vec2 {
    Vec2::new(p.x, p.y)
}

/// Says in the status bar, once each time it starts, that the frame shown is not all there: its
/// artwork took more than a frame's allowance of work, so the rest was left out (ADR 0128). A
/// picture with parts missing and nothing said would read as lost work. Not asked while
/// playing, where it would cost an evaluation every frame; the frame playback stops on is.
fn note_left_out(app: &mut App) {
    if app.playing {
        return;
    }
    let cut = app.s.display_list().left_out;
    if cut && !app.left_out_said {
        app.status_err(tr!("Some artwork on this frame is left out: it holds more than AniCraft draws at once. Nothing is lost. Look for symbols nested many times over."));
    }
    app.left_out_said = cut;
}

/// Unlocked mask artwork on this timeline, or a guide. A mask inside a symbol is attributed to
/// the instance's layer, which is not a mask here, so its edge stays off until the symbol is
/// opened (#910).
fn layer_colour_edge(layer: &anicraft_engine::doc::Layer, item: &anicraft_engine::doc::DisplayItem) -> bool {
    if item.guide {
        return true;
    }
    item.masks.is_some() && layer.kind == anicraft_engine::doc::LayerKind::Mask && !layer.locked
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    if app.stagger.is_some() { ui.disable(); }
    let array_active = app.s.array_preview_active();
    #[cfg(test)]
    { app.stage_cache.filtered_array.presented = None; }
    // View › Rulers along the top and the left (ADR 0076); the stage view in what is left.
    let (canvas, bars) = crate::rulers::layout(app, ui.max_rect());
    let now = ui.input(|i| i.time);
    crate::camera_tool::on_tool_change(app);
    crate::shape_envelope::settle(app);
    crate::camera_tool::tick(app, ui.ctx(), now);
    note_left_out(app);
    let ppp = ui.ctx().pixels_per_point();
    let ppp_was = std::mem::replace(&mut app.stage_cache.canvas_pixels_per_point, ppp);
    let canvas_was = std::mem::replace(&mut app.stage_cache.canvas, canvas);
    let laid_out = std::mem::replace(&mut app.stage_cache.laid_out, true);
    // While a colour picker popup is open the stage is its eyedropper (ADR 0109): a click
    // picks the colour there instead of using the tool, so the tools get no presses.
    let picker = crate::colour::picking(ui.ctx());
    let tool_menu = app.tool_flyout.blocks_stage(ui.ctx());
    let resp = ui.allocate_rect(canvas, if array_active || picker.is_some() || tool_menu { Sense::hover() } else { Sense::click_and_drag() });
    // The drawing surface: Ctrl+F6 lands here, and screen readers hear the tool in hand.
    crate::a11y::anchor(ui, crate::a11y::Region::Stage, canvas, &resp);
    let show_edges = !app.s.aids.hide_edges;
    let size = vec2(app.s.doc.stage.width as f32, app.s.doc.stage.height as f32);
    // Still as fitted (nobody zoomed or panned since) but the canvas changed size: fit again, as
    // Fit in Window stays fitted when the window or the interface scale changes.
    if let Some((was, z)) = app.view.fitted
        && was != vec2(canvas.width(), canvas.height())
        && app.view.zoom == z
        && app.view.pan == egui::Vec2::ZERO
    {
        app.view.fit = true;
    }
    // Otherwise the artist chose this view, and a panel that grows or shrinks (the Timeline's
    // top edge, a dock, the rulers, the window) only covers or reveals the stage: the artwork
    // stays where it is on screen (#423). The pan is measured from the canvas centre, so it
    // takes up the centre's move, with both centres in this frame's points.
    if laid_out && !app.view.fit && (canvas_was != canvas || ppp_was != ppp) && canvas_was.width() > 10.0 && canvas_was.height() > 10.0 {
        app.view.pan += canvas_was.center().to_vec2() * (ppp_was / ppp) - canvas.center().to_vec2();
    }
    if app.view.fit && canvas.width() > 10.0 && canvas.height() > 10.0 {
        let width = (canvas.width() - 64.0).max(1.0);
        let height = (canvas.height() - 64.0).max(1.0);
        // Fitting may need to go below the minimum manual zoom to show the whole stage.
        app.view.zoom = (width / size.x).min(height / size.y).min(64.0 / ppp);
        app.view.pan = egui::Vec2::ZERO;
        app.view.fit = false;
        app.view.fitted = Some((vec2(canvas.width(), canvas.height()), app.view.zoom));
    }

    // Use the same snapped projection for wheel hits before camera input and
    // drawing afterwards, including symbol editing and camera preview.
    let edit_view = app.s.edit_view();
    let preview = crate::camera_tool::previewing(app);
    let stage_origin = |app: &App| {
        let raw = canvas.center() + app.view.pan - size * app.view.zoom * 0.5;
        pos2((raw.x * ppp).round() / ppp, (raw.y * ppp).round() / ppp)
    };
    let edit_space = |st_origin: Pos2, st_zoom: f32| match edit_view {
        Some(v) => (st_origin + vec2(v.origin.x, v.origin.y) * st_zoom, st_zoom * v.scale),
        None => (st_origin, st_zoom),
    };
    let project_array = |app: &App, origin: Pos2, zoom: f32| {
        let stage_to_screen = Affine::translate(origin.x, origin.y).mul(&Affine::scale(zoom, zoom));
        if preview && app.s.editing.is_empty() && app.s.timeline().camera_at(app.s.frame, &app.s.doc.stage).is_some() {
            app.s.camera_view(app.s.layer).map(|camera| stage_to_screen.mul(&camera))
        } else {
            Some(stage_to_screen)
        }
    };

    // ---- camera input -------------------------------------------------------------------
    let over_stage = resp.hovered() || (array_active && resp.contains_pointer());
    let count_wheel = array_active && {
        let tail = crate::array_panel::consume_count_wheel_tail(ui);
        let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|_| over_stage);
        crate::array_gizmo::wheel(app, ui, pointer, |app| {
            let (origin, zoom) = edit_space(stage_origin(app), app.view.zoom);
            project_array(app, origin, zoom)
        }) || tail
    };
    if over_stage && !count_wheel {
        let (zoom_delta, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta));
        if let Some(p) = ui.input(|i| i.pointer.hover_pos()) {
            if (zoom_delta - 1.0).abs() > 1e-4 {
                app.zoom_by(canvas, p, zoom_delta, ppp);
            } else if !array_active && app.tool == Tool::Camera && scroll.y != 0.0 {
                // With the Camera tool the wheel zooms the camera, not the view.
                crate::camera_tool::wheel(app, scroll.y, now);
            } else if scroll != egui::Vec2::ZERO {
                app.view.pan += scroll;
            }
        }
    }
    if crate::a11y::keyboard(ui.ctx()) != crate::a11y::Keyboard::Text {
        let (zin, zout, fit, one) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::COMMAND, Key::Equals) || i.consume_key(Modifiers::COMMAND, Key::Plus),
                i.consume_key(Modifiers::COMMAND, Key::Minus),
                i.consume_key(Modifiers::COMMAND, Key::Num0),
                i.consume_key(Modifiers::COMMAND, Key::Num1),
            )
        });
        let c = canvas.center();
        if zin {
            app.zoom_by(canvas, c, 1.5, ppp);
        }
        if zout {
            app.zoom_by(canvas, c, 1.0 / 1.5, ppp);
        }
        if fit {
            app.view.fit = true;
        }
        if one {
            app.zoom_about(canvas, c, 1.0 / ppp, ppp);
        }
    }

    let st_zoom = app.view.zoom;
    // Snap the stage origin to whole device pixels: tile edges then land exactly on screen
    // pixels, so texture filtering can't show seams between tiles.
    let st_origin = stage_origin(app);
    let st_screen = |p: Vec2| pos2(st_origin.x + p.x * st_zoom, st_origin.y + p.y * st_zoom);
    let stage_rect = Rect::from_min_size(st_origin, size * st_zoom);
    // Rulers, grid and guides are the stage's, in stage pixels (ADR 0076).
    let geo = crate::rulers::Geo { canvas, origin: st_origin, zoom: st_zoom };
    // While a symbol is open (ADR 0045), tools and overlays work in its space, which the stage
    // shows moved and scaled where its instance stands.
    let (origin, zoom) = edit_space(st_origin, st_zoom);
    let to_screen = |p: Vec2| pos2(origin.x + p.x * zoom, origin.y + p.y * zoom);
    let to_stage = |p: Pos2| pos2((p.x - origin.x) / zoom, (p.y - origin.y) / zoom);
    let painter = ui.painter_at(canvas);
    // View > Preview Through Camera: the stage shows the movie's picture (ADR 0027). The
    // Selection tool picks and moves artwork there, the pointer mapped back through the camera
    // and each layer's depth (ADR 0082); the other artwork tools pause (what they'd edit is in
    // stage space, not where it shows).
    let cam_geo = crate::camera_tool::Geo { origin: st_origin, zoom: st_zoom, stage_rect, preview };
    let array_projection = if array_active { project_array(app, origin, zoom) } else { None };
    let before_gizmo = app.s.state;
    let array_gizmo = if array_active { crate::array_gizmo::input(app, ui, canvas, array_projection) } else { None };
    let moved_array = before_gizmo != app.s.state;
    let array_generation = (!preview && edit_view.is_none()).then(|| app.s.array_translation_generation()).flatten();
    let array_instances = if app.array_panel.shows_registrations() || array_generation.is_some() { app.s.selected_elements() } else { Vec::new() };
    // Library items dragged onto the stage land at the pointer (ADR 0053).
    if !array_active {
        crate::library::stage_drop(app, ui, &resp, to_stage, preview);
        // Files dropped from the desktop land here too (ADR 0059).
        app.drop.stage = Some(crate::drop::StageGeo { canvas, origin, zoom, paused: preview });
    }


    // ---- tools ----------------------------------------------------------------------------
    let (shift, alt, space, command) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt, i.key_down(Key::Space), i.modifiers.command));
    let pointer = resp.hover_pos().or_else(|| resp.interact_pointer_pos());
    app.cursor_stage = pointer.filter(|p| canvas.contains(*p)).map(to_stage);
    let panning = app.tool == Tool::Hand || space || resp.dragged_by(egui::PointerButton::Middle);
    let paused = preview && !panning && !matches!(app.tool, Tool::Camera | Tool::Hand | Tool::Zoom | Tool::Select);
    // The Selection tool on the movie's picture: points there are the picture's (ADR 0082).
    let through = preview && !panning && app.tool == Tool::Select;
    // A drag from a ruler makes a guide (ADR 0076).
    if !array_active {
        crate::rulers::input(app, ui, &bars, geo, preview);
    }
    let guide_hot = if app.drag == Drag::None && !panning && !preview { pointer.and_then(|p| crate::rulers::guide_at(app, geo, p)) } else { None };
    if paused && (resp.drag_started() || resp.clicked()) {
        app.status_ok(tr!("Previewing through the camera: the Selection tool picks and moves artwork here; other tools wait. Turn off View › Preview Through Camera to draw."));
    }
    // Selection box in screen space (free transform handles live on it).
    // Edit Multiple Frames takes the Selection and Free Transform tools' input (ADR 0047); Free
    // Transform's box then holds the selection on every keyframe (ADR 0051).
    let multi = crate::onion::editing(app) && !preview;
    // Free Transform's box round the selection: one element's own box, turned as it is, and
    // the transformation point (ADR 0111).
    crate::xform::sync(app);
    let xf_frame = if app.tool == Tool::Transform && !multi && !preview { crate::xform::frame(app) } else { None };
    let sel_bounds = if array_active { None } else if multi { crate::onion::selection_bounds(app) } else { bounds_arr(app.s.selection_bounds()) };
    let sel_rect = sel_bounds.map(|b| Rect::from_min_max(to_screen(Vec2::new(b[0], b[1])), to_screen(Vec2::new(b[2], b[3]))));
    // Shape hint markers take the pointer first with the selection tools (ADR 0023).
    let hint_tools = !array_active && matches!(app.tool, Tool::Select | Tool::Transform | Tool::Subselect) && !panning && !preview;
    let hint_marks = if hint_tools { crate::shape_hints::markers(app) } else { Vec::new() };
    let hint_at = |p: Pos2| crate::shape_hints::hit(&hint_marks, p, to_screen);
    let hint_hot = pointer.and_then(hint_at);

    let xf = crate::pathtools::Xf { origin, zoom };
    // Pen pressure, when a tablet reports it (the Brush tool's width follows it).
    let pressure = crate::brushtool::frame_pressure(ui.ctx());
    // Tilt, where the toolkit reports it: the brushes' Tilt options show once it has (ADR 0093).
    crate::brushtool::note_tilt(app, crate::brushtool::frame_tilt(ui.ctx()));
    let now = ui.input(|i| i.time);
    // The motion path takes the pointer with the selection tools (ADR 0030): its ends and
    // handles before the object under them, the path itself only where no object is.
    let mp_tools = !array_active && matches!(app.tool, Tool::Select | Tool::Subselect) && !panning && !preview;
    let mp_grab = |app: &App, p: Pos2| {
        let shown = crate::motion_path::shown(app)?;
        let open = app.s.hit_test(to_v(to_stage(p)), pick_slop(zoom)).is_none();
        crate::motion_path::hit(app, &shown, p, xf, open).map(|g| (shown, g))
    };
    let mp_hot = if mp_tools && app.drag == Drag::None { pointer.and_then(|p| mp_grab(app, p)).map(|(_, g)| g) } else { None };
    // Ctrl (⌘) with the path or its object under the pointer: a drag moves the whole path
    // (ADR 0038). The Pen with Alt over the path adds a point there.
    let mp_move = mp_tools && command && app.drag == Drag::None && pointer.is_some_and(|p| crate::motion_path::move_hit(app, p, xf));
    let pen_hot = if app.tool == Tool::Pen && alt && !panning && !preview && app.drag == Drag::None { pointer.and_then(|p| crate::motion_path::pen_hot(app, p, xf)) } else { None };
    // The open symbol's 9-slice guides take the Selection tool's press first (ADR 0055).
    let slice_hot = if app.drag == Drag::None && !panning && !preview { pointer.and_then(|p| crate::scale_grid::hit(app, p, xf)) } else { None };
    if resp.hovered() && !array_active {
        let icon = match app.tool {
            _ if panning => CursorIcon::Grab,
            _ if let Drag::Guide { index, .. } = app.drag => crate::rulers::cursor(app, index),
            _ if let Some(i) = guide_hot => crate::rulers::cursor(app, i),
            _ if let Drag::SliceGuide { guide } = app.drag => guide.cursor(),
            _ if let Some(guide) = slice_hot => guide.cursor(),
            _ if matches!(app.drag, Drag::Hint { .. } | Drag::CameraPan { .. } | Drag::BonePose { .. } | Drag::WarpPin { .. }) => CursorIcon::Grabbing,
            _ if matches!(app.drag, Drag::ArmatureMove { .. }) => CursorIcon::Move,
            Tool::Select if app.drag == Drag::None && pointer.is_some_and(|p| crate::bone_tool::hit(app, xf, p).is_some()) => CursorIcon::Grab,
            _ if paused => CursorIcon::NotAllowed,
            Tool::Camera if app.drag == Drag::None && pointer.is_some_and(|p| crate::camera_tool::on_knob(app, &cam_geo, p)) => CursorIcon::Alias,
            Tool::Camera => CursorIcon::Grab,
            _ if hint_hot.is_some() && app.drag == Drag::None => CursorIcon::Grab,
            _ if matches!(app.drag, Drag::MotionPath { .. }) => CursorIcon::Grabbing,
            _ if mp_move || matches!(app.drag, Drag::MotionMove { .. }) => CursorIcon::Move,
            _ if mp_hot.is_some() => CursorIcon::Grab,
            _ if pen_hot.is_some() => CursorIcon::Copy,
            Tool::Width => crate::widthtool::cursor(app, pointer, xf),
            Tool::GradientTransform => crate::gradient_tool::cursor(app, pointer, xf),
            Tool::Transform if matches!(app.drag, Drag::Envelope { .. } | Drag::Distort { .. }) => CursorIcon::Grabbing,
            Tool::Transform if app.drag == Drag::None && pointer.is_some_and(|p| crate::shape_envelope::over_handle(app, xf, p) || crate::shape_distort::over_handle(app, xf, p)) => CursorIcon::Grab,
            Tool::Transform => {
                let zone = match app.drag {
                    Drag::Transform { kind, .. } | Drag::MultiTransform { kind, .. } => Some(kind),
                    _ if multi => sel_rect.zip(pointer).and_then(|(r, p)| xf_zone(r, p)),
                    _ => xf_frame.zip(pointer).and_then(|(f, p)| f.zone(to_screen, p)),
                };
                // The arrows follow a turned box (ADR 0111).
                let turned = if multi { None } else { app.xf.drag.filter(|_| matches!(app.drag, Drag::Transform { .. })).or(xf_frame) };
                match zone {
                    Some(kind) if turned.is_some_and(|f| f.m != Affine::IDENTITY || kind == XfKind::Pivot) => turned.map_or(CursorIcon::Default, |f| f.cursor(kind, to_screen, matches!(app.drag, Drag::Transform { .. }))),
                    Some(XfKind::Pivot) => CursorIcon::Grab,
                    Some(XfKind::Scale { hx, hy }) if hx * hy > 0 => CursorIcon::ResizeNwSe,
                    Some(XfKind::Scale { hx, hy }) if hx * hy < 0 => CursorIcon::ResizeNeSw,
                    Some(XfKind::Scale { hx: 0, .. }) => CursorIcon::ResizeVertical,
                    Some(XfKind::Scale { .. }) => CursorIcon::ResizeHorizontal,
                    Some(XfKind::Skew { hy: 0, .. }) => CursorIcon::ResizeVertical,
                    Some(XfKind::Skew { .. }) => CursorIcon::ResizeHorizontal,
                    // No desktop has a rotate cursor: the app draws its own (#194).
                    Some(XfKind::Rotate) => CursorIcon::None,
                    Some(XfKind::Move) => CursorIcon::Move,
                    None => CursorIcon::Default,
                }
            }
            Tool::Lasso | Tool::Rect | Tool::Oval | Tool::RectPrimitive | Tool::OvalPrimitive | Tool::Star | Tool::Line | Tool::Pen | Tool::Pencil | Tool::Brush | Tool::PaintBrush | Tool::Eraser | Tool::PaintBucket | Tool::InkBottle | Tool::Eyedropper | Tool::Bone | Tool::Bind | Tool::Warp => CursorIcon::Crosshair,
            Tool::Text => CursorIcon::Text,
            Tool::Zoom => {
                if alt {
                    CursorIcon::ZoomOut
                } else {
                    CursorIcon::ZoomIn
                }
            }
            _ => CursorIcon::Default,
        };
        ui.ctx().set_cursor_icon(icon);
        // Free Transform outside a corner, and while turning: the curved arrow, bent around
        // the box so it reads as "drag to rotate".
        if icon == CursorIcon::None
            && app.tool == Tool::Transform
            && let Some(p) = pointer
        {
            let centre = sel_rect.map_or(canvas.center(), |r| r.center());
            rotate_cursor(&ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("stage_cursor"))), p, p - centre);
        }
    }
    if !tool_menu && let Some(picker) = picker {
        crate::erasertool::picker_dropper(app, ui, &resp, picker, pointer.map(|p| (p, to_v(to_stage(p)))), zoom);
    }

    if resp.clicked() || resp.drag_started() || resp.secondary_clicked() {
        // Ctrl+X/C/V go back to artwork.
        app.timeline_focus = false;
    }
    if !array_active && app.tool == Tool::Pen && !panning && !paused {
        crate::pathtools::pen_input(app, ui, &resp, xf, tool_menu || picker.is_some());
    }

    if resp.drag_started() {
        let press = ui.input(|i| i.pointer.press_origin()).unwrap_or(canvas.center());
        let sp = to_stage(press);
        let mut copied = false;
        app.drag = if panning {
            Drag::Pan
        } else if paused {
            Drag::None
        } else if through {
            crate::camera_tool::select_press(app, to_v(sp), shift)
        } else if let Some(i) = crate::rulers::guide_at(app, geo, press) {
            // The Selection tool on a guide moves it; onto a ruler, deletes it (ADR 0076).
            crate::rulers::drag_start(app, i)
        } else if let Some(guide) = crate::scale_grid::hit(app, press, xf) {
            crate::scale_grid::drag_start(app, guide)
        } else if let Some(m) = hint_at(press) {
            // Undo labels stay English in the history and are translated where they show.
            app.s.begin_gesture(tr_noop!("Move Shape Hint"));
            Drag::Hint { index: m.index, side: m.side }
        } else if mp_tools && command && crate::motion_path::move_hit(app, press, xf) {
            crate::motion_path::move_start(app, to_v(sp))
        } else if let Some((shown, grab)) = mp_tools.then(|| mp_grab(app, press)).flatten() {
            crate::motion_path::drag_start(app, shown, grab, to_v(sp))
        } else {
            let tool = app.tool;
            match tool {
                // Edit Multiple Frames (ADR 0047): artwork on every keyframe between the markers;
                // Free Transform's handles transform it all about one pivot (ADR 0051).
                // An open envelope's handles (ADR 0080).
                Tool::Transform if !multi && let Some(d) = crate::shape_envelope::drag_start(app, xf, press) => d,
                // An open distortion's handles (ADR 0142).
                Tool::Transform if !multi && let Some(d) = crate::shape_distort::drag_start(app, xf, press) => d,
                Tool::Transform if multi && let (Some(kind), Some(bounds)) = (sel_rect.and_then(|r| xf_zone(r, press)), sel_bounds) => {
                    app.s.begin_gesture(tr_noop!("Free Transform"));
                    Drag::MultiTransform { kind, start: sp, bounds, applied: Affine::IDENTITY }
                }
                Tool::Select | Tool::Transform if multi => crate::onion::drag_start(app, sp, shift, zoom),
                // On an armature, a drag poses it (ADR 0043).
                Tool::Select if let Some(d) = crate::bone_tool::select_drag_start(app, xf, press) => d,
                Tool::Select => {
                    let (drag, is_copy) = select_press(app, sp, shift, command, alt, zoom);
                    copied = is_copy;
                    drag
                }
                Tool::Transform => {
                    let zone = xf_frame.and_then(|f| f.zone(to_screen, press));
                    match (zone, xf_frame) {
                        (Some(kind), Some(frame)) => {
                            // Moving an instance's transformation point changes the document;
                            // a point held for the selection doesn't.
                            if kind == XfKind::Move && alt {
                                copied = begin_transform_move(app, true);
                            } else if kind != XfKind::Pivot {
                                app.s.begin_gesture(tr_noop!("Free Transform"));
                            } else if frame.keeps {
                                app.s.begin_gesture(tr_noop!("Move Transformation Point"));
                            }
                            app.xf.drag = Some(frame);
                            Drag::Transform { kind, start: sp, bounds: frame.b, applied: Affine::IDENTITY }
                        }
                        // Not on the box: grab whatever is under the pointer and move it.
                        _ => match app.s.hit_test(to_v(sp), pick_slop(zoom)) {
                            Some(_) => {
                                app.run("element.pick", json!({"x": sp.x, "y": sp.y, "slop": pick_slop(zoom), "add": shift}));
                                match bounds_arr(app.s.selection_bounds()) {
                                    Some(bounds) => {
                                        copied = begin_transform_move(app, alt);
                                        app.xf.drag = Some(crate::xform::Frame::upright(bounds));
                                        Drag::Transform { kind: XfKind::Move, start: sp, bounds, applied: Affine::IDENTITY }
                                    }
                                    None => Drag::None,
                                }
                            }
                            None => Drag::Marquee { start: sp, cur: sp },
                        },
                    }
                }
                Tool::Subselect => crate::pathtools::subselect_drag_start(app, press, shift, alt, xf),
                Tool::Lasso if app.lasso_mode.freehand() => {
                    app.lasso = vec![to_v(sp)];
                    Drag::Lasso
                }
                // Polygon, Polygon Fill and the Magic Wand work by clicks (ADR 0142).
                Tool::Lasso => Drag::None,
                Tool::Bone => crate::bone_tool::drag_start(app, xf, press),
                Tool::Bind => crate::bind_tool::drag_start(app, xf, press),
                Tool::Warp => crate::warp_tool::drag_start(app, xf, press),
                Tool::Width => crate::widthtool::drag_start(app, press, xf),
                Tool::GradientTransform => crate::gradient_tool::drag_start(app, press, xf),
                Tool::Pencil => {
                    app.pencil = vec![to_v(sp)];
                    Drag::Pencil
                }
                Tool::Brush | Tool::PaintBrush => crate::brushtool::start(app, to_v(sp), pressure, now),
                // With the Faucet on, the eraser deletes on a click instead.
                Tool::Eraser if !app.eraser.faucet => crate::erasertool::start(app, to_v(sp)),
                Tool::Pen | Tool::Text | Tool::PaintBucket | Tool::InkBottle | Tool::Eyedropper | Tool::Eraser => Drag::None,
                // The press snaps to points, lines and fill edges (ADR 0045).
                Tool::Rect | Tool::Oval | Tool::RectPrimitive | Tool::OvalPrimitive | Tool::Star | Tool::Line => {
                    let start = snap_draw(app, sp, zoom);
                    Drag::Shape { start, cur: start }
                }
                Tool::Camera => crate::camera_tool::drag_start(app, &cam_geo, press),
                Tool::Hand => Drag::Pan,
                Tool::Zoom => Drag::None,
            }
        };
        // Snapshot the selected artwork at its press position before `resp.dragged()` moves it
        // (#586, #592). Alt-drag copies leave the original in place and show no ghost.
        app.move_ghost = capture_move_ghost(app, multi, preview, copied);
    }

    if resp.dragged()
        && let Some(p) = resp.interact_pointer_pos()
        && matches!(app.drag, Drag::CameraPan { .. } | Drag::CameraRotate { .. })
    {
        let mut d = app.drag;
        crate::camera_tool::drag_to(app, &cam_geo, &mut d, p);
        app.drag = d;
    }
    if resp.dragged()
        && let Some(c) = resp.interact_pointer_pos().map(to_stage)
        && matches!(app.drag, Drag::Bone { .. } | Drag::BonePose { .. } | Drag::ArmatureMove { .. })
    {
        let mut d = app.drag;
        crate::bone_tool::drag_to(app, &mut d, c);
        app.drag = d;
    }
    if resp.dragged() {
        let mut cur = resp.interact_pointer_pos().map(to_stage);
        // A shape's other end snaps too, unless Shift constrains it (ADR 0045).
        if let (Drag::Shape { .. }, Some(c)) = (app.drag, cur) {
            cur = Some(if shift {
                app.snap_ring = None;
                c
            } else {
                snap_draw(app, c, zoom)
            });
        }
        match (&mut app.drag, cur) {
            (Drag::Pan, _) => app.view.pan += resp.drag_delta(),
            (Drag::CameraMove { last }, Some(c)) => {
                let mut l = *last;
                crate::camera_tool::move_to(app, &mut l, to_v(c));
                app.drag = Drag::CameraMove { last: l };
            }
            (Drag::Move { last }, Some(c)) => {
                let d = c - *last;
                if d.length_sq() > 0.0 {
                    *last = c;
                    app.run("element.translate", json!({"dx": d.x, "dy": d.y}));
                }
            }
            (Drag::SnapMove { .. }, Some(c)) => snap_move(app, c, zoom, shift),
            (Drag::MultiMove { last }, Some(c)) => {
                let mut l = *last;
                crate::onion::drag_to(app, &mut l, c);
                app.drag = Drag::MultiMove { last: l };
            }
            (Drag::MultiMarquee { cur: m, .. }, Some(c)) => *m = c,
            (Drag::MultiTransform { kind, start, bounds, applied }, Some(c)) => {
                let (kind, start, bounds, applied) = (*kind, *start, *bounds, *applied);
                let total = xf_total(kind, bounds, start, c, shift, alt);
                // Only the change since the last frame; the gesture makes it one undo step.
                if let Some(inv) = applied.inverse() {
                    let delta = total.mul(&inv);
                    if delta.m.iter().zip(Affine::IDENTITY.m).any(|(a, b)| (a - b).abs() > 1e-6) && crate::onion::transform_by(app, &delta) {
                        app.drag = Drag::MultiTransform { kind, start, bounds, applied: total };
                    }
                }
            }
            (Drag::Bend { id, cmd, t, last }, Some(c)) => {
                let d = c - *last;
                if d.length_sq() > 0.0 {
                    let p = json!({"id": id.0, "cmd": *cmd, "t": *t, "x": last.x, "y": last.y, "dx": d.x, "dy": d.y, "merge": false});
                    *last = c;
                    if let Some(v) = app.run("path.bend_segment", p) {
                        touched(app, &v["changed"]);
                    }
                }
            }
            (Drag::RawPoint { .. }, Some(c)) => move_raw_point(app, c, zoom),
            (Drag::RawHandle { id, cmd, slot, last }, Some(c)) => {
                // Subselection (ADR 0042): the curve changes in every raw shape that has it.
                let d = c - *last;
                if d.length_sq() > 0.0 {
                    // A smooth anchor's other handle turns with it; Alt breaks the pair (ADR 0045).
                    let p = json!({"id": id.0, "cmd": *cmd, "slot": *slot, "dx": d.x, "dy": d.y, "smooth": !alt, "merge": false});
                    *last = c;
                    if let Some(v) = app.run("raw.move_handle", p) {
                        touched(app, &v["changed"]);
                    }
                }
            }
            (Drag::Transform { kind: XfKind::Pivot, .. }, Some(c)) => {
                // The transformation point follows the pointer, snapping to the box's handles
                // and centre (Alt: freely); it may leave the box (ADR 0111).
                app.snap_ring = None;
                crate::xform::drag_point(app, to_v(c), zoom, alt);
            }
            (Drag::Transform { kind, start, bounds, applied }, Some(c)) => {
                let (kind, start, bounds, applied) = (*kind, *start, *bounds, *applied);
                // The box as it was when the drag began: its handles act along its own axes,
                // and it turns about its transformation point (ADR 0111).
                let frame = app.xf.drag.unwrap_or_else(|| crate::xform::Frame::upright(bounds));
                // The handle being dragged (or the box, moving) snaps; Shift constrains instead.
                let c = if shift { c } else { xf_snap(&mut app.s, &mut app.snap_ring, kind, &frame, start, c, zoom) };
                let total = frame.total(kind, start, c, shift, alt);
                // Send only the change since the last frame; the gesture makes it one undo step.
                if let Some(inv) = applied.inverse() {
                    let delta = total.mul(&inv);
                    if delta.m.iter().zip(Affine::IDENTITY.m).any(|(a, b)| (a - b).abs() > 1e-6) {
                        let [a, b, cc, d, e, f] = delta.m;
                        let mut p = json!({"a": a, "b": b, "c": cc, "d": d, "e": e, "f": f});
                        // Turning, scaling and skewing follow the transformation origin (ADR
                        // 0109): each object about its own point. A move is the same for all.
                        if kind != XfKind::Move {
                            p["origin"] = json!(app.s.style.transform_origin.key());
                        }
                        if app.s.execute("modify.transform", &p).is_ok() {
                            // A point held for the selection goes with the artwork.
                            crate::xform::carried(app, &delta);
                            if let Drag::Transform { applied, .. } = &mut app.drag {
                                *applied = total;
                            }
                        }
                    }
                }
            }
            (Drag::MotionPath { grab, start }, Some(c)) => {
                let (grab, start) = (*grab, *start);
                crate::motion_path::drag_to(app, grab, start, c, alt);
            }
            (Drag::MotionMove { last }, Some(c)) => {
                let d = c - *last;
                *last = c;
                crate::motion_path::move_to(app, Vec2::new(d.x, d.y));
            }
            (Drag::SliceGuide { guide }, Some(c)) => {
                let guide = *guide;
                crate::scale_grid::drag_to(app, guide, c);
            }
            (Drag::Guide { index, .. }, _) => {
                let index = *index;
                if let Some(p) = resp.interact_pointer_pos() {
                    crate::rulers::drag_to(app, index, geo, p);
                }
            }
            (Drag::Hint { index, side }, Some(c)) => {
                // Live: the hint snaps to the nearest edge as the pointer moves.
                let (index, side) = (*index, *side);
                app.run("tween.move_hint", json!({"hint": index, "side": side.key(), "x": c.x, "y": c.y}));
            }
            (Drag::Points { last }, Some(c)) => {
                let d = c - *last;
                if d.length_sq() > 0.0 {
                    *last = c;
                    crate::pathtools::move_points(app, Vec2::new(d.x, d.y), !alt);
                }
            }
            (Drag::PullHandle { target, anchor, moved }, Some(c)) => {
                let (target, anchor) = (*target, *anchor);
                let mut m = *moved;
                let ids = crate::pathtools::pull_handle(app, target, anchor, &mut m, to_v(c), shift, xf);
                if let Drag::PullHandle { moved, .. } = &mut app.drag {
                    *moved = m;
                }
                if let Some(ids) = ids {
                    touched(app, &ids);
                }
            }
            (Drag::PointMarquee { cur: m, .. } | Drag::BindMarquee { cur: m, .. }, Some(c)) => *m = c,
            (Drag::BindPaint { last }, Some(c)) => {
                let from = *last;
                let to = crate::bind_tool::paint_to(app, from, c);
                if let Drag::BindPaint { last } = &mut app.drag {
                    *last = to;
                }
            }
            (Drag::WarpPin { element, pin }, Some(c)) => {
                let (element, pin) = (*element, *pin);
                crate::warp_tool::drag_to(app, element, pin, c);
            }
            (d @ Drag::Width { .. }, Some(c)) => {
                let d = *d;
                crate::widthtool::drag_to(app, d, to_v(c), alt, zoom);
            }
            (d @ Drag::Gradient { .. }, Some(c)) => {
                let d = *d;
                crate::gradient_tool::drag_to(app, d, to_v(c), shift);
            }
            (d @ Drag::Envelope { .. }, Some(c)) => {
                let d = *d;
                crate::shape_envelope::drag_to(app, d, to_v(c));
            }
            (d @ Drag::Distort { .. }, Some(c)) => {
                let d = *d;
                crate::shape_distort::drag_to(app, d, to_v(c), shift);
            }
            (Drag::Pencil, Some(c)) => crate::pathtools::pencil_sample(app, to_v(c), xf),
            (Drag::Brush, Some(c)) => crate::brushtool::sample(app, to_v(c), pressure, xf, now),
            (Drag::Eraser, Some(c)) => crate::brushtool::sample(app, to_v(c), None, xf, now),
            (Drag::Marquee { cur: m, .. }, Some(c)) => *m = c,
            (Drag::Lasso, Some(c)) => {
                let p = to_v(c);
                if app.lasso.last().is_none_or(|l| l.distance(p) * zoom >= 1.0) && app.lasso.len() < 10_000 {
                    app.lasso.push(p);
                }
            }
            (Drag::Shape { start, cur: m }, Some(c)) => *m = constrain(app.tool, *start, c, shift),
            _ => {}
        }
    }

    if app.drag == Drag::Lasso && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        app.lasso.clear();
        app.drag = Drag::None;
    }
    // A polygon in progress: Enter closes it, Backspace takes a corner back, Esc cancels.
    if app.stagger.is_none() {
        crate::lasso::keys(app, ui, shift, multi);
    }

    if resp.drag_stopped() {
        match app.drag {
            Drag::Move { .. } | Drag::SnapMove { .. } | Drag::CameraMove { .. } => {
                app.drop_raw();
                app.s.end_gesture();
            }
            Drag::Bend { .. } | Drag::RawPoint { .. } | Drag::RawHandle { .. } | Drag::PullHandle { target: crate::pathtools::PullTarget::Raw, .. } => end_raw_drag(app),
            Drag::Transform { .. } | Drag::SliceGuide { .. } | Drag::Points { .. } | Drag::PullHandle { target: crate::pathtools::PullTarget::Object { .. }, .. } | Drag::Hint { .. } | Drag::MotionMove { .. } | Drag::CameraPan { .. } | Drag::CameraRotate { .. } | Drag::BonePose { .. } | Drag::ArmatureMove { .. } | Drag::WarpPin { .. } => app.s.end_gesture(),
            Drag::Bone { from, parent, head, cur } => crate::bone_tool::drag_end(app, xf, from, parent, head, cur),
            Drag::Guide { index, .. } => crate::rulers::drag_end(app, index, geo, ui.input(|i| i.pointer.latest_pos())),
            Drag::Width { .. } => crate::widthtool::drag_end(app),
            Drag::Gradient { .. } => crate::gradient_tool::drag_end(app),
            Drag::Envelope { .. } => crate::shape_envelope::drag_end(app),
            Drag::Distort { .. } => crate::shape_distort::drag_end(app),
            Drag::MotionPath { .. } => crate::motion_path::drag_end(app),
            Drag::PointMarquee { start, cur } => crate::pathtools::marquee_points(app, start, cur, shift),
            Drag::BindMarquee { start, cur } => crate::bind_tool::drag_end(app, start, cur, shift, command),
            Drag::BindPaint { .. } => crate::bind_tool::paint_end(app),
            Drag::Pencil => crate::pathtools::commit_pencil(app, xf),
            Drag::Brush => crate::brushtool::commit(app, ui.ctx(), xf),
            Drag::Eraser => crate::erasertool::commit(app, xf),
            // Raw shapes merge where they landed, in the drag's step (ADR 0051).
            Drag::MultiMove { .. } | Drag::MultiTransform { .. } => crate::onion::drag_end(app),
            Drag::MultiMarquee { start, cur } => crate::onion::marquee(app, start, cur, shift),
            Drag::Marquee { start, cur } => {
                // The parts of raw fills and strokes under it, cut at its edges, and the objects
                // it touches (ADR 0041, #522).
                app.run("raw.select_rect", json!({"x0": start.x, "y0": start.y, "x1": cur.x, "y1": cur.y, "add": shift}));
            }
            Drag::Lasso => {
                if let Some(c) = resp.interact_pointer_pos().map(to_stage) {
                    let p = to_v(c);
                    if app.lasso.last().is_none_or(|l| l.distance(p) * zoom >= 1.0) && app.lasso.len() < 10_000 {
                        app.lasso.push(p);
                    }
                }
                // A point a screen pixel is far more than the cut needs: the loop is thinned to
                // what the Pencil keeps, within half a screen pixel of what was drawn.
                let pts = std::mem::take(&mut app.lasso);
                let pts = anicraft_engine::geom::edit::simplify(&pts, (0.5 / zoom.max(1e-3)).max(anicraft_engine::geom::planar::SNAP));
                let points: Vec<[f32; 2]> = pts.iter().map(|p| [p.x, p.y]).collect();
                // Selects what the loop encloses, or fills it in a Lasso Fill mode.
                crate::lasso::finish(app, points, shift, multi);
            }
            Drag::Shape { start, cur } => create_shape(app, start, cur, shift, alt),
            Drag::Pan | Drag::None | Drag::CameraWheel { .. } => {}
        }
        app.drag = Drag::None;
        app.move_ghost = None;
        app.snap_ring = None;
    }

    // Attach to Path (ADR 0070) waits for a click on a shape; Escape gives up.
    if app.path_pick.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.path_pick = None;
        app.status_ok(tr!("Attach to Path cancelled."));
    }
    let mut pieces_hint_set = false;
    if resp.clicked()
        && !paused
        && let Some(p) = resp.interact_pointer_pos() {
            let sp = to_stage(p);
            match app.tool {
                // Previewing: pick what the movie shows there (ADR 0082).
                Tool::Select if through => {
                    app.bone_sel = None;
                    app.run("element.pick", json!({"x": sp.x, "y": sp.y, "slop": pick_slop(zoom), "add": shift, "view": "camera"}));
                }
                _ if !panning && let Some(text) = app.path_pick.take() => {
                    app.s.selection = anicraft_engine::Selection::only(app.s.layer, [text]);
                    if app.run("text.attach_path", json!({"x": sp.x, "y": sp.y})).is_some() {
                        app.status_ok(tr!("The text follows the shape's outline. {undo} to undo.", undo = app.undo_key()));
                    }
                }
                Tool::Subselect if !panning => {
                    if !crate::motion_path::click(app, p, xf, shift) {
                        crate::pathtools::subselect_click(app, p, shift, xf);
                    }
                }
                Tool::Width if !panning => crate::widthtool::click(app, p, xf),
                Tool::GradientTransform if !panning => crate::gradient_tool::pick(app, p, xf),
                Tool::PaintBucket if !panning => {
                    // The gap size is set in screen points, so it feels the same at any zoom.
                    let gap = app.bucket_gap.screen_px() / zoom.max(1e-3);
                    if let Some(v) = app.run("paint.bucket", json!({"x": sp.x, "y": sp.y, "gap": gap})) {
                        app.status_ok(if v.get("recolored").is_some() { tr!("Recoloured the fill. {undo} to undo.", undo = app.undo_key()) } else { tr!("Filled the area. {undo} to undo.", undo = app.undo_key()) });
                    }
                }
                Tool::Brush if !panning => {
                    // A click paints a dab.
                    crate::brushtool::start(app, to_v(sp), pressure, now);
                    crate::brushtool::commit(app, ui.ctx(), xf);
                }
                Tool::Eraser if !panning => {
                    if app.eraser.faucet {
                        crate::erasertool::faucet(app, to_v(sp), zoom);
                    } else {
                        // A click erases a dab.
                        crate::erasertool::start(app, to_v(sp));
                        crate::erasertool::commit(app, xf);
                    }
                }
                Tool::Eyedropper if !panning => crate::erasertool::eyedropper(app, to_v(sp), shift, zoom),
                Tool::InkBottle if !panning => {
                    app.run("paint.ink", json!({"x": sp.x, "y": sp.y, "slop": 4.0 / zoom.max(1e-3)}));
                }
                Tool::Text if !panning => {
                    commit_text(app);
                    if !open_text_at(app, sp, 3.0 / zoom.max(1e-3)) {
                        app.text_edit = Some(crate::app::TextEditing::new(sp, None, None, &app.s.text_style));
                    }
                }
                Tool::Bone if !panning => crate::bone_tool::click(app, xf, p),
                Tool::Bind if !panning => crate::bind_tool::click(app, xf, p, shift, command),
                Tool::Warp if !panning => crate::warp_tool::click(app, xf, p),
                Tool::Select | Tool::Transform if !panning && multi => crate::onion::click(app, sp, shift, zoom),
                // A click on a bone picks it (ADR 0043).
                Tool::Select if !panning && let Some((layer, bone, _)) = crate::bone_tool::hit(app, xf, p) => crate::bone_tool::select(app, layer, Some(bone)),
                // A click on a hint marker leaves the selection alone.
                Tool::Select | Tool::Transform if !panning && hint_at(p).is_none() => {
                    app.bone_sel = None;
                    app.run("element.pick", json!({"x": sp.x, "y": sp.y, "slop": pick_slop(zoom), "add": shift}));
                    if app.tool == Tool::Select && !shift {
                        pieces_hint_set = pieces_hint(app, sp, zoom);
                    }
                }
                // Nothing (freehand), a polygon's corner, or the Magic Wand (ADR 0142).
                Tool::Lasso if !panning => crate::lasso::click(app, to_v(sp), xf, shift, multi),
                Tool::Zoom => {
                    app.zoom_by(canvas, p, if alt { 0.5 } else { 2.0 }, ppp);
                }
                _ => {}
            }
        }

    // Right-click: select what is under the cursor (keeping an existing multi-selection), then
    // offer the actions that apply to it.
    if resp.secondary_clicked() {
        app.hint_menu = resp.interact_pointer_pos().and_then(hint_at).map(|m| m.index);
    }
    if resp.secondary_clicked()
        && app.hint_menu.is_none()
        && !preview
        && let Some(p) = resp.interact_pointer_pos()
    {
        let sp = to_stage(p);
        let under = app.s.hit_test(to_v(sp), pick_slop(zoom));
        // On the motion path, the menu is for its points: the selection stays.
        let on_path = !panning && crate::motion_path::secondary_click(app, p, xf);
        if !on_path && under.is_none_or(|(l, e)| !app.s.selection.contains(l, e)) {
            app.run("element.pick", json!({"x": sp.x, "y": sp.y, "slop": pick_slop(zoom), "add": false}));
        }
    }
    // Double-clicking text with the Selection tool edits it.
    if app.tool == Tool::Select
        && !preview
        && resp.double_clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        commit_text(app);
        let sp = to_stage(p);
        let slop = pick_slop(zoom);
        if !open_text_at(app, sp, slop) {
            match app.s.hit_test(to_v(sp), slop) {
                // A symbol instance (ADR 0045), a group (ADR 0073) or a drawing object (ADR 0080)
                // opens for editing in place.
                Some((layer, id)) if app.s.elements_on(layer).iter().any(|e| e.id == id && anicraft_engine::editing::opens(e)) => {
                    app.run("symbol.edit", json!({"id": id.0}));
                }
                // Raw artwork (ADR 0031): a stroke and the strokes joined to it, or a fill and
                // its outline.
                Some(_) => {
                    app.run("element.select_connected", json!({"x": sp.x, "y": sp.y, "add": shift, "slop": slop}));
                }
                // Empty space inside a symbol or group goes back up a level, as in Animate.
                None if !app.s.editing.is_empty() => {
                    app.run("symbol.exit", json!({}));
                }
                None => {}
            }
        }
    }
    // Double-clicking closes a polygon in progress, as Enter does (its second click placed no corner).
    if app.tool == Tool::Lasso && !preview && !panning && resp.double_clicked() {
        crate::lasso::double_click(app, shift, multi);
    }
    // Double-clicking the transformation point puts it back at the centre (ADR 0111).
    if app.tool == Tool::Transform
        && !preview
        && !multi
        && resp.double_clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        crate::xform::double_click(app, to_screen, p);
    }
    if app.tool == Tool::Subselect
        && !preview
        && resp.double_clicked()
        && let Some(p) = resp.interact_pointer_pos()
        // On the motion path first, else on a selected shape's outline.
        && !crate::motion_path::double_click(app, p, xf)
    {
        crate::pathtools::subselect_double_click(app, p, xf);
    }

    resp.context_menu(|ui| {
        ui.set_min_width(220.0);
        if crate::shape_hints::menu(app, ui) || crate::motion_path::menu(app, ui) || crate::pathtools::point_menu(app, ui) {
            return;
        }
        if multi && (!app.onion_ui.sel.is_empty() || app.s.selection.is_empty()) {
            crate::onion::context_menu(app, ui);
            return;
        }
        if app.s.selection.is_empty() {
            for id in ["edit.paste", "edit.paste_in_place", "edit.select_all", "timeline.insert_keyframe", "timeline.insert_blank_keyframe"] {
                crate::menus::cmd_item(app, ui, id);
            }
            ui.separator();
            for id in ["edit.undo", "edit.redo"] {
                crate::menus::cmd_item(app, ui, id);
            }
            ui.separator();
            // Modify › Document Settings, as Animate's "Document..." here (#1023).
            crate::menus::cmd_item(app, ui, "doc.set_stage");
        } else {
            for id in ["edit.cut", "edit.copy", "edit.paste", "edit.duplicate", "edit.delete"] {
                crate::menus::cmd_item(app, ui, id);
            }
            ui.separator();
            ui.menu_button(tr!("Transform"), |ui| {
                for id in ["modify.rotate_cw", "modify.rotate_ccw", "modify.flip_h", "modify.flip_v"] {
                    crate::menus::cmd_item(app, ui, id);
                }
            });
            ui.menu_button(tr!("Align"), |ui| {
                for id in ["align.left", "align.hcenter", "align.right", "align.top", "align.vcenter", "align.bottom", "align.distribute_h", "align.distribute_v", "align.space_h", "align.space_v", "align.match_width", "align.match_height", "align.match_size"] {
                    crate::menus::cmd_item(app, ui, id);
                }
            });
            ui.separator();
            for id in ["modify.convert_to_symbol", "modify.break_apart", "modify.break_apart_to_layers", "modify.distribute_to_layers", "modify.distribute_to_keyframes", "modify.group", "modify.ungroup"] {
                crate::menus::cmd_item(app, ui, id);
            }
            // Modify › Combine Objects (ADR 0073), as in Animate's menu.
            ui.menu_button(tr!("Combine Objects"), |ui| {
                for id in ["modify.union", "modify.intersect", "modify.punch", "modify.crop", "modify.create_object"] {
                    crate::menus::cmd_item(app, ui, id);
                }
            });
            ui.menu_button(tr!("Arrange"), |ui| {
                for id in ["arrange.bring_to_front", "arrange.send_to_back"] {
                    crate::menus::cmd_item(app, ui, id);
                }
            });
            ui.separator();
            for id in ["timeline.insert_keyframe", "timeline.create_tween", "timeline.create_shape_tween", "edit.deselect"] {
                crate::menus::cmd_item(app, ui, id);
            }
        }
    });

    // ---- render the frame -----------------------------------------------------------------
    painter.rect_filled(stage_rect.translate(vec2(3.0, 4.0)), 0.0, T.stage_shadow);
    // Stage colour first, so a picture still rendering never shows as a hole.
    painter.rect_filled(stage_rect, 0.0, crate::theme::to_color32(stage_colour(app)));
    if !preview && crate::rulers::grid_under(app) {
        crate::rulers::paint_grid(app, &painter, geo, stage_rect, ppp);
    }
    // What gets rendered: the stage, and the pasteboard around it unless View › Clip Content
    // Outside the Stage is on (#251). Previewing through the camera shows what the movie shows.
    let pasteboard = !app.view.clip_to_stage && !preview;
    let vis = if pasteboard { canvas } else { stage_rect.intersect(canvas) };
    if vis.width() >= 1.0 && vis.height() >= 1.0 {
        if app.stage_cache.service.is_none() {
            let ctx = ui.ctx().clone();
            app.stage_cache.service = Some(RenderService::new(crate::platform::stage_cache_bytes(crate::platform::OS), Some(Box::new(move || ctx.request_repaint()))));
        }
        if let Some(svc) = &app.stage_cache.service {
            // The stage's size in pixels: a change brings a GPU retry forward (ADR 0092).
            let size = ((vis.width() * ppp).round() as u32, (vis.height() * ppp).round() as u32);
            if let Some(n) = app.stage_cache.gpu.sync(app.prefs.stage_renderer, svc, ui.ctx(), size) {
                show_gpu_notice(app, &n, pieces_hint_set);
            }
        }
        // Jobs are keyed by who draws them, so a renderer switch re-renders (old tiles stand in).
        let raster = app.stage_cache.service.as_ref().map_or(0, RenderService::raster_id);
        // Tiles on a device-pixel grid at this zoom (ADR 0007), of what the stage shows: the
        // document, or an open symbol in place (ADR 0045).
        let z = st_zoom * ppp;
        // The grid under the artwork (ADR 0076): the stage colour is painted under it, and the
        // tiles come without it.
        let grid_under = crate::rulers::grid_under(app) && !preview;
        let bg = (!grid_under).then_some(stage_colour(app));
        let stage_px = ((size.x * z).ceil().max(1.0) as u32, (size.y * z).ceil().max(1.0) as u32);
        let px = [(vis.min.x - st_origin.x) * ppp, (vis.min.y - st_origin.y) * ppp, (vis.max.x - st_origin.x) * ppp, (vis.max.y - st_origin.y) * ppp];
        let visible = tiles_for(z, stage_px, px, 0, bg, pasteboard);
        let pic = app.s.stage_picture();
        let editing = edit_view.is_some();
        // Onion skin is off while a symbol is open in place (`stage_skin`, ADR 0045).
        let onion = crate::onion::stage_skin(app).copied();
        let onion = onion.as_ref();
        if !is_move_drag(app.drag) || preview {
            app.move_ghost = None;
        }
        let ghost = app.move_ghost.clone();
        let ghost_id = ghost.as_ref().map(|g| g.id);
        let state = pic.state;
        // Render jobs take movie frames: the current scene starts at `start`.
        let start = app.s.doc.scene_start(app.s.scene);
        let frame = app.s.frame;
        let dim = array_active && app.array_panel.dim_stage();
        let focus = if dim {
            let mut ids: Vec<_> = app.s.selection.ids().collect();
            ids.sort_unstable();
            Some(std::sync::Arc::from(ids))
        } else {
            None
        };
        let tile_generation = array_generation.filter(|_| onion.is_none_or(|o| !o.shows()));
        if let Some(generation) = tile_generation
            && app.stage_cache.array_tiles.is_none_or(|bounds| bounds.generation != generation)
        {
            app.stage_cache.array_tiles = Some(crate::array_gizmo::TileBounds::new(generation, &app.s.display_list(), &array_instances));
        }
        let array_tiles = app.stage_cache.array_tiles.filter(|bounds| Some(bounds.generation) == tile_generation);
        // Inside a symbol open in place, onion skin composes the symbol's own frames (ADR 0051).
        // Reference videos (ADR 0116): their pictures for this frame, on the stage alone. The
        // ones not decoded yet are on their way, and bring a repaint.
        let reference = crate::video_import::stage_frames(app, ui.ctx(), &pic.doc, pic.frame, true);
        let job_for_frame = |t: &TileSpec, frame, reference| {
            make_job_for(raster, state, &pic.doc, frame, t.view, onion)
                .through_camera(preview).inside(pic.front.clone()).with_reference(reference).with_ghost(ghost.clone()).dim_around(focus.clone())
        };
        let tile_job = |t: &TileSpec| {
            let mut job = job_for_frame(t, pic.frame, reference.clone());
            if let Some(bounds) = array_tiles {
                job.key = bounds.key(&job, t.rect, z.recip(), dim, &array_instances);
            }
            job.preview_tile(array_active)
        };
        let mut jobs: Vec<(TileSpec, FrameJob)> = visible.into_iter().map(|t| { let j = tile_job(&t); (t, j) }).collect();
        let playing = app.playing && !array_active;
        let mut playback = (!array_active && onion.is_none()).then(|| {
            let view = PlaybackView { state, scene: app.s.scene, raster, scale: z, viewport: px, camera: preview, pasteboard, grid_under };
            app.stage_cache.playback.take().filter(|p| p.view == view)
                .unwrap_or(Playback { view, pending: None, presented: None })
        });
        let mut target_frame = pic.frame;
        if playing && let Some(pending) = playback.as_ref().and_then(|p| p.pending).filter(|f| *f != pic.frame) {
            // Give the previous request time to finish even if the clock has moved on. A
            // complete playhead frame from look-ahead can still take priority immediately.
            let playhead_ready = jobs.iter().all(|(_, job)| {
                app.stage_cache.tiles.iter().any(|tile| tile.key == job.key)
                    || app.stage_cache.service.as_ref().and_then(|svc| svc.cached(job.key)).is_some_and(|img| img.error.is_none())
            });
            if !playhead_ready {
                target_frame = pending;
                let reference = anicraft_engine::video::shown(&app.video, &pic.doc, pending, false).frames;
                for (spec, job) in &mut jobs {
                    *job = job_for_frame(spec, pending, reference.clone());
                }
            }
        }
        let allow_filtered = app.prefs.render_mode == RenderMode::Auto && !app.playing
            && matches!(app.array_panel.gizmo_geometry(), Some(crate::array_gizmo::Geometry::Linear(_)));
        #[cfg(test)]
        let allow_filtered = allow_filtered && !app.stage_cache.disable_filtered_array;
        let provisional = if allow_filtered && let Some(generation) = tile_generation
            && array_instances.first().and_then(|(_, el)| el.kind.filters()).is_some_and(|filters| {
                filters.iter().any(|entry| entry.enabled && matches!(entry.filter, anicraft_engine::doc::Filter::Blur { .. }))
            })
            && let Some(svc) = &app.stage_cache.service
        {
            let cache = &mut app.stage_cache.filtered_array;
            cache.update(ui.ctx(), svc, filtered_array::Scene { generation, state, dim, scale: z, jobs: &jobs, instances: &array_instances }, moved_array);
            cache.provisional(ui.ctx(), state, app.array_panel.gizmo_drag.is_some())
        } else {
            app.stage_cache.filtered_array = Default::default();
            None
        };
        let keys: Vec<u64> = jobs.iter().map(|(_, j)| j.key).collect();
        if let Some(svc) = &app.stage_cache.service {
            svc.prepare_preview(if array_active { &keys } else { &[] });
        }
        let missing: Vec<usize> = (0..jobs.len()).filter(|&i| !app.stage_cache.has(keys[i])).collect();
        let set = jobs.first().map(|(_, j)| j.set);
        // A zoom that is still changing draws nothing new: this frame's zoom level is gone by
        // the next, so its tiles would never be looked at (and in the browser they would be
        // drawn inside this frame). The pictures on screen are scaled until the zoom rests,
        // one frame from now at the soonest.
        let zooming = app.stage_cache.last_scale.is_some_and(|was| was != z);
        app.stage_cache.last_scale = Some(z);
        if zooming {
            ui.ctx().request_repaint();
        } else if let (Some(set), Some(svc)) = (set, &app.stage_cache.service) {
            // The picture set on screen (this state at this zoom): the render service keeps it
            // and the one before, and lets the pictures of every other go (ADR 0132). A zoom
            // level passed through on the way is not one of them.
            svc.show(set);
        }

        let mut render_failed = false;
        if !missing.is_empty()
            && !zooming
            && provisional != Some(true)
            && let Some(svc) = &app.stage_cache.service
        {
            // Latency vs throughput (ADR 0006): an edit (the document changed under the picture
            // on screen) renders the missing visible tiles right here, in one parallel batch,
            // when they were cheap last time. Pans, zooms, playback and heavy scenes go to the
            // background worker as one batch; older tiles cover the gap meanwhile.
            // The very first picture has nothing older to stand in for it, so it counts too.
            let edited = app.stage_cache.shown_state != Some(state) || app.stage_cache.shown_ghost != ghost_id;
            let immediate = !app.playing
                && edited
                && match app.prefs.render_mode {
                    RenderMode::Immediate => true,
                    RenderMode::Background => false,
                    RenderMode::Auto => provisional.is_none() && app.stage_cache.ms <= IMMEDIATE_BUDGET_MS,
                };
            let batch: Vec<FrameJob> = missing.iter().map(|&i| jobs[i].1.clone()).collect();
            // Moving around the picture already on screen (a pan, a zoom come to rest): with
            // no render thread the tiles come a few a frame, nearest the centre first, so the
            // frame stays short. An edit or another frame is one whole picture, drawn at once.
            let moving = app.stage_cache.shown_state == Some(state) && app.stage_cache.shown_frame == Some(target_frame) && app.stage_cache.shown_ghost == ghost_id;
            let started = web_time::Instant::now();
            let results: Vec<Option<std::sync::Arc<FrameImage>>> = if immediate {
                svc.render_now_batch(batch).into_iter().map(Some).collect()
            } else if moving {
                svc.request_batch_within(batch, INLINE_BUDGET)
            } else {
                svc.request_batch(batch)
            };
            let wall = started.elapsed().as_secs_f32() * 1000.0;
            let mut ms = 0.0f32;
            let mut error = None;
            for (&i, img) in missing.iter().zip(results) {
                if let Some(img) = img {
                    ms += img.ms;
                    if img.error.is_none() {
                        app.stage_cache.drawn_by = Some((img.gpu, img.fallback.clone()));
                    }
                    if let Some(e) = app.stage_cache.upload(ui.ctx(), &img, &jobs[i].0, &keys, array_active) {
                        error = Some(e);
                    }
                }
            }
            if ms > 0.0 {
                // Wall-clock cost of showing the whole view (tiles render in parallel, so the
                // sum of per-tile times would overstate it). Measured directly when rendered
                // here; estimated from per-tile times and core count when they came from the
                // worker.
                let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
                let tiles = missing.len().max(1) as f32;
                let batch_ms = if immediate { wall } else { ms / cores.min(tiles) };
                app.stage_cache.ms = if array_active { batch_ms } else { batch_ms * keys.len() as f32 / tiles };
            }
            if let Some(e) = error {
                app.status_err(crate::i18n::t_dyn(&e).into_owned());
                render_failed = true;
            }
        }
        let ready = keys.iter().filter(|k| app.stage_cache.tiles.iter().any(|t| t.key == **k)).count();
        // A current transparent tile cannot hide older pixels underneath it. Use at most
        // one same-rectangle placeholder, and only until the current tile is ready.
        let mut placeholders = Vec::new();
        if array_active && ready < keys.len() {
            for (spec, job) in &jobs {
                if !app.stage_cache.tiles.iter().any(|t| t.key == job.key)
                    && let Some(old) = app.stage_cache.tiles.iter()
                        .filter(|t| t.rect == spec.rect)
                        .max_by_key(|t| t.used)
                {
                    placeholders.push(old.key);
                }
            }
        }
        app.stage_cache.tiles.retain(|tile| !tile.array || (array_active && (keys.contains(&tile.key) || placeholders.contains(&tile.key))));
        app.stage_cache.ready = (ready, keys.len());
        if ready == keys.len() {
            app.stage_cache.shown_state = Some(state);
            app.stage_cache.shown_ghost = ghost_id;
            app.stage_cache.shown_frame = Some(target_frame);
            // Prune obsolete textures once the view is whole. An Array edit can reuse
            // a tile keyed by its contents even when that tile belongs to an older set.
            if let Some(set) = set {
                app.stage_cache.tiles.retain(|t| t.set == set || keys.contains(&t.key));
            }
        } else if !zooming && app.stage_cache.service.as_ref().is_some_and(|s| !s.has_thread()) {
            // No render thread tells us when the rest is ready: it is drawn next frame.
            ui.ctx().request_repaint();
        }

        // Look-ahead: the ring of tiles around the view (a pan reveals them instantly) and,
        // during playback, the next frames' visible tiles.
        if let Some(svc) = app.stage_cache.service.as_ref().filter(|_| !zooming) {
            let mut ahead: Vec<FrameJob> = Vec::new();
            if app.playing && !editing {
                let n = app.s.frame_count().max(1);
                for d in 1..=LOOKAHEAD.min(n - 1) {
                    let f = (frame + d) % n;
                    // With the pictures already decoded for that frame (none are asked for).
                    let then = anicraft_engine::video::shown(&app.video, &app.s.doc, start + f, false).frames;
                    ahead.extend(jobs.iter().map(|(t, _)| make_job_for(raster, state, &app.s.doc, start + f, t.view, None).through_camera(preview).with_reference(then.clone())));
                }
            } else if !array_active {
                ahead.extend(tiles_for(z, stage_px, px, 1, bg, pasteboard).into_iter().filter(|t| !jobs.iter().any(|(v, _)| v.rect == t.rect)).map(|t| tile_job(&t)));
            } else {
                ahead = app.stage_cache.filtered_array.pending();
            }
            svc.prefetch(ahead);
        }

        let tiles = &app.stage_cache.tiles;
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let paint_tile = |painter: &egui::Painter, t: &TileTex| {
            let r = Rect::from_min_max(st_screen(Vec2::new(t.rect[0], t.rect[1])), st_screen(Vec2::new(t.rect[2], t.rect[3])));
            painter.image(t.tex.id(), r, uv, Color32::WHITE);
        };
        let whole = !keys.is_empty() && ready == keys.len();
        if playing {
            let presented = if whole {
                Some((target_frame, keys.as_slice()))
            } else {
                playback.as_ref().and_then(|p| p.presented.as_ref()).filter(|prior| {
                    // Reference frames can finish decoding independently of the document state.
                    let reference = anicraft_engine::video::shown(&app.video, &pic.doc, prior.frame, false).frames;
                    prior.keys.len() == keys.len()
                        && jobs.iter().zip(&prior.keys).all(|((spec, _), key)| job_for_frame(spec, prior.frame, reference.clone()).key == *key)
                        && prior.keys.iter().all(|key| app.stage_cache.tiles.iter().any(|t| t.key == *key && t.frame == prior.frame))
                }).map(|p| (p.frame, p.keys.as_slice()))
            };
            if let Some((frame, paint_keys)) = presented {
                for t in app.stage_cache.tiles.iter().filter(|t| t.frame == frame && paint_keys.contains(&t.key)) {
                    paint_tile(&painter, t);
                }
            }
        } else if ready < keys.len() && provisional.is_some() {
            app.stage_cache.filtered_array.paint(&painter.with_clip_rect(vis), state, &array_instances, st_screen);
        } else if array_active {
            for old in tiles.iter().filter(|tile| placeholders.contains(&tile.key)) {
                paint_tile(&painter, old);
            }
            for t in tiles.iter().filter(|t| keys.contains(&t.key)) {
                paint_tile(&painter, t);
            }
        } else {
            if ready < keys.len() {
                let view_rect = [(vis.min.x - st_origin.x) / st_zoom, (vis.min.y - st_origin.y) / st_zoom, (vis.max.x - st_origin.x) / st_zoom, (vis.max.y - st_origin.y) / st_zoom];
                let overlaps_view = |r: &[f32; 4]| r[0] < view_rect[2] && r[2] > view_rect[0] && r[1] < view_rect[3] && r[3] > view_rect[1];
                let mut scaled_transparent: Vec<_> = if ready == 0 {
                    tiles.iter().filter(|t| !t.opaque && t.scale != z && overlaps_view(&t.rect)).collect()
                } else {
                    Vec::new()
                };
                scaled_transparent.sort_unstable_by_key(|t| std::cmp::Reverse(t.used));
                if let Some(latest) = scaled_transparent.first() {
                    // During a zoom, the old grid can be the only picture. Use one set and one
                    // texture per rectangle so overlapping stale pictures do not stack alpha.
                    let clipped = painter.with_clip_rect(vis);
                    let mut painted = std::collections::HashSet::new();
                    for t in scaled_transparent.iter().filter(|t| t.set == latest.set && painted.insert(t.rect.map(f32::to_bits))) {
                        paint_tile(&clipped, t);
                    }
                } else {
                    // Fill missing rectangles once. A ready transparent tile cannot hide stale
                    // pixels beneath it, so only missing tiles can use these placeholders.
                    for (spec, job) in &jobs {
                        if !tiles.iter().any(|t| t.key == job.key)
                            && let Some(old) = tiles.iter().filter(|t| !t.opaque && t.rect == spec.rect).max_by_key(|t| t.used)
                        {
                            paint_tile(&painter, old);
                        }
                    }
                }
                if bg.is_some_and(|color| color.a >= 1.0) {
                    // Opaque fallbacks cover transparent placeholders only where they overlap.
                    // Keep them inside the stage, clear of any ready transparent pasteboard tiles.
                    let stage_painter = painter.with_clip_rect(stage_rect);
                    let mut stale_opaque: Vec<_> = tiles.iter().filter(|t| t.opaque && !keys.contains(&t.key) && overlaps_view(&t.rect)).collect();
                    stale_opaque.sort_by_key(|t| t.used);
                    for t in stale_opaque.iter().rev().take(96).rev() {
                        paint_tile(&stage_painter, t);
                    }
                }
            }
            for t in tiles.iter().filter(|t| keys.contains(&t.key)) {
                paint_tile(&painter, t);
            }
        }
        // While a background render catches up with a drag, outline where the selection is now,
        // so the artwork never seems to lag the pointer.
        if show_edges && ready < keys.len() && !preview && matches!(app.drag, Drag::Move { .. } | Drag::SnapMove { .. } | Drag::Transform { .. } | Drag::Bend { .. } | Drag::RawPoint { .. } | Drag::RawHandle { .. } | Drag::PullHandle { .. }) {
            let to_px = Affine::translate(origin.x, origin.y).mul(&Affine::scale(zoom, zoom));
            let dl = app.s.display_list();
            let stroke = Stroke::new(1.5, T.selection);
            for item in dl.items.iter().filter(|i| app.s.selection.contains(i.layer, i.element)).take(2_000) {
                for pl in item.path.flatten(&to_px.mul(&item.transform), 0.5) {
                    let pts: Vec<Pos2> = pl.points.iter().map(|p| pos2(p.x, p.y)).collect();
                    painter.add(if pl.closed { egui::Shape::closed_line(pts, stroke) } else { egui::Shape::line(pts, stroke) });
                }
            }
        }
        if let Some(playback) = &mut playback {
            playback.pending = (playing && !whole && !render_failed && !zooming).then_some(target_frame);
            if whole {
                playback.presented = Some(PresentedFrame { frame: target_frame, keys });
            }
        }
        app.stage_cache.playback = playback;
    }
    painter.rect_stroke(stage_rect, 0.0, Stroke::new(1.0, T.stage_edge), StrokeKind::Outside);
    // The grid over the artwork, and the guides (ADR 0076): the stage's, not the camera's.
    if !preview {
        if !crate::rulers::grid_under(app) {
            crate::rulers::paint_grid(app, &painter, geo, stage_rect, ppp);
        }
        crate::rulers::paint_guides(app, &painter, geo, ppp);
    }

    // ---- overlays -------------------------------------------------------------------------
    if array_active {
        if let Some(gizmo) = array_gizmo {
            gizmo.paint(&painter);
        }
        if app.array_panel.shows_registrations() && let Some(projection) = array_projection {
            let show_custom_pivot = !matches!(app.array_panel.gizmo_geometry(), Some(crate::array_gizmo::Geometry::Grid(_)));
            crate::array_gizmo::paint_registrations(&painter, projection, &array_instances, show_custom_pivot);
        }
        let badge = format!("{:.0}%", st_zoom * 100.0);
        painter.text(canvas.right_bottom() + vec2(-10.0, -8.0), egui::Align2::RIGHT_BOTTOM, badge, crate::theme::font(crate::theme::Type::Data), T.text_dim);
        crate::a11y::surface(ui, &resp, tr!("Stage · Array preview"));
        crate::rulers::paint(ui, &bars, geo, ui.input(|i| i.pointer.latest_pos()));
        return;
    }
    // The camera frame (or, previewing, the Camera tool's handle) comes first, under the
    // selection.
    crate::camera_tool::draw(app, &painter, &cam_geo, pointer);
    if preview {
        // The movie's picture: stage-space overlays don't belong on it.
        painter.text(stage_rect.left_top() + vec2(0.0, -6.0), egui::Align2::LEFT_BOTTOM, tr!("Camera view"), crate::theme::font(crate::theme::Type::Caption), T.text_dim);
        let badge = format!("{:.0}%", st_zoom * ppp * 100.0);
        painter.text(canvas.right_bottom() + vec2(-10.0, -8.0), egui::Align2::RIGHT_BOTTOM, badge, crate::theme::font(crate::theme::Type::Data), T.text_dim);
        crate::a11y::surface(ui, &resp, &tr!("Stage · previewing through the camera · {tool} tool · frame {frame}", tool = crate::i18n::t(app.tool.label()), frame = app.s.frame + 1));
        return;
    }
    // Mask artwork is never painted; while its mask layer on this timeline is unlocked, its
    // edge shows in the layer colour so it can be seen, picked and reshaped. Locking the mask
    // hides the edge. A mask inside a symbol is attributed to the instance's layer, which is
    // not a mask here, so that edge stays off until the symbol is opened (#910). Guide artwork
    // never renders either: it always shows here, as a line in the guide's layer colour.
    {
        let to_px = Affine::translate(origin.x, origin.y).mul(&Affine::scale(zoom, zoom));
        let dl = app.s.display_list();
        for item in dl.items.iter().filter(|i| i.masks.is_some() || i.guide).take(2_000) {
            let Some(layer) = app.s.timeline().layer(item.layer).filter(|l| layer_colour_edge(l, item)) else { continue };
            let stroke = Stroke::new(if item.guide { 2.0 } else { 1.5 }, to_color32(layer.color));
            for pl in item.path.flatten(&to_px.mul(&item.transform), 0.5) {
                let pts: Vec<Pos2> = pl.points.iter().map(|p| pos2(p.x, p.y)).collect();
                painter.add(if pl.closed { egui::Shape::closed_line(pts, stroke) } else { egui::Shape::line(pts, stroke) });
            }
        }
    }
    // Armatures' bones over their artwork (ADR 0043).
    crate::bone_tool::draw(app, &painter, xf);
    crate::bind_tool::draw(app, &painter, xf);
    crate::warp_tool::draw(app, &painter, xf);
    let sel_stroke = Stroke::new(1.0, T.selection);
    let raw = raw_ids(app);
    if show_edges && app.tool == Tool::Select && app.drag == Drag::None
        && !multi
        && !preview
        && app.palette.is_none()
        && !app.modal_open()
        && let Some(sp) = app.cursor_stage
            && let Some((layer, el)) = app.s.hit_test(to_v(sp), pick_slop(zoom))
                && !app.s.selection.contains(layer, el) && !raw.contains(&(layer, el)) {
                    let b = app.s.element_bounds_on(layer, el);
                    if !b.is_empty() {
                        let r = Rect::from_min_max(to_screen(b.min), to_screen(b.max));
                        painter.rect_stroke(r, 0.0, Stroke::new(1.0, T.selection.gamma_multiply(0.55)), StrokeKind::Middle);
                    }
                }
    let transforming = app.tool == Tool::Transform;
    // An open envelope (ADR 0080) shows its mesh instead of boxes.
    let enveloped = crate::shape_envelope::shown(app).is_some() || crate::shape_distort::shown(app).is_some();
    // Hide selection boxes and stipple during a Selection-tool move drag (#592).
    let show_chrome = show_selection_chrome(app.drag);
    // Selected raw fills and strokes (ADRs 0031, 0041) show an
    // Animate-style stipple overlay instead of a bounding box.
    if show_edges && show_chrome && matches!(app.tool, Tool::Select | Tool::Lasso) && !preview {
        let gap = dot_gap_points(ppp);
        let to_px = Affine::translate(origin.x, origin.y)
            .mul(&Affine::scale(zoom, zoom));

        let mut pattern = egui::Mesh::default();
        let mut backing = egui::Mesh::default();
        let mut dots = egui::Mesh::default();
        let mut budget = MAX_DOTS;
        let mut gradient_budget = GradientMeshBudget::default();
        let dl = app.s.display_list();
        let mut occluders = Occluders::of(&dl, &to_px, canvas, gap);

        for (index, item) in dl.items.iter().enumerate().filter(|(_, i)|
            app.s.selection.contains(i.layer, i.element)
                && raw.contains(&(i.layer, i.element))
        ) {
            // Each item needs its own spans so its colours aren't
            // accidentally shared with other selected shapes.
            let (mut fills, mut strokes) = (
                Vec::new(),
                Vec::new(),
            );

            selection_pattern(
                &mut fills,
                &mut strokes,
                &mut dots,
                item,
                &to_px.mul(&item.transform),
                canvas,
                &mut budget,
                gap,
            );

            occluders.exclude(&mut fills, index + 1);

            occluders.exclude(&mut strokes, index + 1);

            let (fill_colour, stroke_colour) = selection_colours(item);

            let stroke_backing = selection_backing_colour(item);

            let mut backing_spans = selected_stroke_backing_spans(
                item,
                &to_px.mul(&item.transform),
                canvas,
                gap,
            );

            // Foreground artwork must still hide the backing.
            occluders.exclude(&mut backing_spans, index + 1);

            for span in &backing_spans {
                backing.add_colored_rect(*span, stroke_backing);
            }

            // Sample gradient colours across the selected fill.
            // Solid fills retain the existing uniform-colour path.
            if !fills.is_empty() {
                if let Some(gradient) = SelectionGradient::new(
                    item,
                    &to_px.mul(&item.transform),
                ) {
                    gradient_pattern_mesh(
                        &mut pattern,
                        &fills,
                        &gradient,
                        gap,
                        &mut gradient_budget,
                    );
                } else {
                    pattern_mesh(&mut pattern, &fills, fill_colour, gap);
                }
            }

            // Stroke rendering remains unchanged.
            pattern_mesh(&mut pattern, &strokes, stroke_colour, gap);
        }

        if !backing.vertices.is_empty() {
            painter.add(egui::Shape::mesh(backing));
        }

        if !pattern.vertices.is_empty() {
            pattern.texture_id = pattern_texture(
                &mut app.stage_cache.pattern,
                ui.ctx(),
            );
            painter.add(egui::Shape::mesh(pattern));
        }

        painter.add(egui::Shape::mesh(dots));
    }

    if multi {
        let hover = pointer.filter(|p| canvas.contains(*p) && !panning && !app.modal_open() && app.palette.is_none() && matches!(app.tool, Tool::Select | Tool::Transform)).map(to_stage);
        crate::onion::draw(app, &painter, to_screen, hover, zoom);
        crate::onion::stage_badge(app, &painter, canvas);
    }
    // Free transform box: recomputed every frame so it follows the artwork while you drag.
    // One element shows its own box, turned, scaled and skewed as it is (ADR 0111, #175);
    // several, or Edit Multiple Frames' selection, the upright box round them all.
    let xf_box = if multi { crate::onion::selection_bounds(app).map(crate::xform::Frame::upright) } else if preview { None } else { crate::xform::frame(app) };
    // Every selected element, on whichever layer it is (ADR 0044).
    let marked = if show_edges { app.s.selected_elements() } else { Vec::new() };
    for (layer, e) in marked {
        let id = e.id;
        let b = app.s.element_bounds_on(layer, id);
        if b.is_empty() {
            continue;
        }
        // Previewing: the box where the movie shows it, through the camera and the layer's
        // depth (ADR 0082).
        if preview {
            let v = app.s.camera_view(layer).unwrap_or(Affine::IDENTITY);
            if !show_chrome {
                // Dragging to move hides the box here too; a symbol or group keeps its transformation
                // point, through the camera (#592).
                if matches!(e.kind, anicraft_engine::doc::ElementKind::Symbol { .. } | anicraft_engine::doc::ElementKind::Group { .. }) {
                    let at = e.pivot().map(|p| e.transform.apply(p)).filter(|p| p.is_finite()).unwrap_or_else(|| b.center());
                    painter.circle_stroke(to_screen(v.apply(at)), DRAG_PIVOT_RADIUS, Stroke::new(1.0, T.ink));
                }
                continue;
            }
            let q = [b.min, Vec2::new(b.max.x, b.min.y), b.max, Vec2::new(b.min.x, b.max.y)].map(|p| to_screen(v.apply(p)));
            painter.add(egui::Shape::closed_line(q.to_vec(), sel_stroke));
            continue;
        }
        if !show_chrome {
            // While dragging to move, hide the bounding box and registration dot; for a symbol
            // instance or group draw a small unfilled circle at its transformation point so the
            // artist still sees what moves (#592).
            if matches!(e.kind, anicraft_engine::doc::ElementKind::Symbol { .. } | anicraft_engine::doc::ElementKind::Group { .. }) {
                let at = e.pivot().map(|p| e.transform.apply(p)).filter(|p| p.is_finite()).unwrap_or_else(|| b.center());
                painter.circle_stroke(to_screen(at), DRAG_PIVOT_RADIUS, Stroke::new(1.0, T.ink));
            }
            continue;
        }
        let r = Rect::from_min_max(to_screen(b.min), to_screen(b.max)).expand(1.0);
        if matches!(app.tool, Tool::Subselect | Tool::Width | Tool::GradientTransform) {
            // Subselection and Width show outlines and points instead (below); Gradient
            // Transform shows the fill's handles (ADR 0074).
            continue;
        }
        if matches!(app.tool, Tool::Select | Tool::Lasso) && raw.contains(&(layer, id)) {
            continue; // dots above
        }
        if transforming && enveloped {
            continue;
        }
        if transforming {
            // Free transform shows one box for the whole selection (below); members get a hint.
            // (One element alone shows its own box, turned with it: no upright one beside it.)
            if multi || app.s.selection.len() > 1 {
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, T.selection.gamma_multiply(0.45)), StrokeKind::Middle);
            }
            continue;
        }
        // A plain box, as Animate's Selection tool shows: handles are Free Transform's (Q),
        // where they work. Handles drawn here could not be dragged (#205).
        painter.rect_stroke(r, 0.0, sel_stroke, StrokeKind::Middle);
        // Text on a path shows the path it follows (ADR 0070).
        if let anicraft_engine::doc::ElementKind::Text(t) = &e.kind
            && let Some(on) = &t.on_path
            && let Some(item) = app.s.display_list().items.iter().find(|i| i.element == id)
        {
            let to_px = Affine::translate(origin.x, origin.y).mul(&Affine::scale(zoom, zoom)).mul(&item.transform);
            for pl in on.path.flatten(&to_px, 0.5) {
                let pts: Vec<Pos2> = pl.points.iter().map(|p| pos2(p.x, p.y)).collect();
                painter.add(if pl.closed { egui::Shape::closed_line(pts, sel_stroke) } else { egui::Shape::line(pts, sel_stroke) });
            }
        }
        // registration point
        let o = to_screen(e.transform.translation());
        crate::theme::registration_mark(&painter, o);
    }
    if transforming && !enveloped && show_chrome && let Some(frame) = xf_box {
        let corners: Vec<Pos2> = frame.corners().into_iter().map(to_screen).collect();
        painter.add(egui::Shape::closed_line(corners, Stroke::new(1.5, T.selection)));
        for (hx, hy) in crate::xform::HANDLES {
            let hr = Rect::from_center_size(to_screen(frame.handle(hx, hy)), vec2(HANDLE, HANDLE));
            painter.rect_filled(hr, 0.0, Color32::WHITE);
            painter.rect_stroke(hr, 0.0, Stroke::new(1.0, T.selection), StrokeKind::Middle);
        }
        // The transformation point (ADR 0111): the instance's own, the one held for the
        // selection, or the box's centre; or, when each object is transformed about its own
        // point (ADR 0109), every object's (past a few hundred objects the box alone shows,
        // so a huge selection stays quick). While Alt is held during a rotate drag, show the
        // opposite-corner pivot actually in use.
        let mode = app.s.style.transform_origin;
        let own = !multi && mode != anicraft_engine::TransformOrigin::Selection && app.s.selection.len() <= MAX_ORIGIN_MARKS;
        let alt_pivot = match app.drag {
            Drag::Transform { kind: XfKind::Rotate, start, bounds, .. } if alt && mode == anicraft_engine::TransformOrigin::Selection => Some(app.xf.drag.unwrap_or_else(|| crate::xform::Frame::upright(bounds)).rotate_pivot(start, true)),
            Drag::MultiTransform { kind: XfKind::Rotate, start, bounds, .. } if alt => Some(crate::xform::Frame::upright(bounds).rotate_pivot(start, true)),
            _ => None,
        };
        let points: Vec<Pos2> = if let Some(p) = alt_pivot {
            vec![to_screen(p)]
        } else if own {
            anicraft_engine::transform_origins(&app.s, mode).into_iter().map(|(_, at)| to_screen(at)).collect()
        } else {
            vec![to_screen(frame.point)]
        };
        for c in points {
            painter.circle(c, 4.0, Color32::WHITE, Stroke::new(1.0, T.selection));
            painter.line_segment([c - vec2(6.0, 0.0), c + vec2(6.0, 0.0)], Stroke::new(1.0, T.selection));
            painter.line_segment([c - vec2(0.0, 6.0), c + vec2(0.0, 6.0)], Stroke::new(1.0, T.selection));
        }
    }
    crate::pathtools::draw_overlay(app, &painter, xf, pointer.filter(|p| canvas.contains(*p)));
    crate::widthtool::draw_overlay(app, &painter, xf, pointer.filter(|p| canvas.contains(*p)));
    crate::gradient_tool::draw_overlay(app, &painter, xf, pointer.filter(|p| canvas.contains(*p) && !panning));
    crate::shape_envelope::draw_overlay(app, &painter, xf, pointer.filter(|p| canvas.contains(*p) && !panning));
    crate::shape_distort::draw_overlay(app, &painter, xf, pointer.filter(|p| canvas.contains(*p) && !panning));
    crate::lasso::draw_overlay(app, &painter, xf, pointer.filter(|p| canvas.contains(*p) && !panning));
    // Strokes on their way into the document (ADR 0129), under the one in hand.
    crate::ink::draw(app, &painter, xf);
    crate::brushtool::draw_overlay(app, &painter, xf, pointer.filter(|p| canvas.contains(*p) && !panning && !paused));
    crate::erasertool::draw_overlay(app, &painter, xf, pointer.filter(|p| canvas.contains(*p) && !panning && !paused));
    // After this frame's edits, so a drag on the path shows where it is now.
    if !preview
        && let Some(shown) = crate::motion_path::shown(app)
    {
        let hot = match app.drag {
            Drag::MotionPath { grab, .. } => Some(grab),
            _ => mp_hot.or(pen_hot),
        };
        crate::motion_path::draw(app, &painter, &shown, xf, hot);
    }
    match app.drag {
        Drag::Marquee { start, cur } => {
            let r = Rect::from_two_pos(to_screen(Vec2::new(start.x, start.y)), to_screen(Vec2::new(cur.x, cur.y)));
            painter.rect_filled(r, 0.0, T.selection.gamma_multiply(0.12));
            painter.rect_stroke(r, 0.0, sel_stroke, StrokeKind::Middle);
        }
        Drag::Lasso if app.lasso.len() >= 2 => {
            let pts: Vec<Pos2> = app.lasso.iter().map(|p| to_screen(*p)).collect();
            if let (Some(&first), Some(&last)) = (pts.first(), pts.last())
                && pts.len() >= 3
            {
                painter.add(egui::Shape::dashed_line(&[last, first], Stroke::new(1.0, T.selection.gamma_multiply(0.65)), 4.0, 3.0));
            }
            painter.add(egui::Shape::line(pts, sel_stroke));
        }
        Drag::PointMarquee { start, cur } => {
            let r = Rect::from_two_pos(to_screen(Vec2::new(start.x, start.y)), to_screen(Vec2::new(cur.x, cur.y)));
            painter.rect_filled(r, 0.0, T.selection.gamma_multiply(0.12));
            painter.rect_stroke(r, 0.0, sel_stroke, StrokeKind::Middle);
        }
        Drag::Shape { start, cur } => draw_preview(app, &painter, start, cur, shift, alt, xf),
        _ => {}
    }
    // The drawing tools show where a press would start, snapped (ADR 0045).
    let draws = matches!(app.tool, Tool::Line | Tool::Rect | Tool::Oval | Tool::RectPrimitive | Tool::OvalPrimitive | Tool::Star | Tool::Pen) && !panning && !paused && app.pen.as_ref().is_none_or(|p| !p.dragging);
    if draws && app.drag == Drag::None {
        match pointer.filter(|p| canvas.contains(*p) && resp.hovered()) {
            Some(p) => {
                snap_draw(app, to_stage(p), zoom);
            }
            None => app.snap_ring = None,
        }
    }
    // The snap ring where a dragged point, selection or drawn point snapped (ADR 0041, 0045).
    if let Some(at) = app.snap_ring.filter(|_| matches!(app.drag, Drag::SnapMove { .. } | Drag::RawPoint { .. } | Drag::Shape { .. } | Drag::Transform { .. }) || (draws && app.drag == Drag::None)) {
        let c = to_screen(at);
        painter.circle_stroke(c, SNAP_RING + 1.0, Stroke::new(3.0, Color32::WHITE));
        painter.circle_stroke(c, SNAP_RING, Stroke::new(2.0, T.selection));
    }
    // What a drag from here does to raw shapes: Animate's corner and curve marks by the pointer.
    if app.tool == Tool::Select
        && app.drag == Drag::None
        && !panning
        && !multi
        && !app.modal_open()
        && let Some(p) = pointer.filter(|p| canvas.contains(*p))
        && let Some((_, grab)) = app.s.raw_grab(to_v(to_stage(p)), pick_slop(zoom), GRAB_POINT / zoom)
    {
        // With Ctrl (⌘) an edge takes a new corner point there: the corner mark (#200).
        let grab = match grab {
            Grab::Segment { at, .. } if command => Grab::Point { at },
            g => g,
        };
        grab_mark(&painter, p, grab);
    }

    // Shape hints sit on top of the artwork and the selection (fresh: a drag just moved one).
    if hint_tools {
        let marks = crate::shape_hints::markers(app);
        let hot = match app.drag {
            Drag::Hint { index, .. } => Some(index),
            _ => hint_hot.map(|m| m.index),
        };
        crate::shape_hints::draw(&painter, &marks, to_screen, hot);
    }

    text_editor(app, ui, to_screen(Vec2::new(0.0, 0.0)), zoom);

    // Inside a symbol with 9-slice guides: the guides, across the stage (ADR 0055).
    let slice_drag = match app.drag {
        Drag::SliceGuide { guide } => Some(guide),
        _ => slice_hot,
    };
    crate::scale_grid::draw(app, &painter, xf, canvas, slice_drag);
    // Inside a symbol: its registration point (ADR 0045; the way back is in the edit bar).
    if edit_view.is_some() {
        let c = to_screen(Vec2::ZERO);
        for (a, b) in [(vec2(-8.0, 0.0), vec2(8.0, 0.0)), (vec2(0.0, -8.0), vec2(0.0, 8.0))] {
            painter.line_segment([c + a, c + b], Stroke::new(3.0, Color32::WHITE));
            painter.line_segment([c + a, c + b], Stroke::new(1.0, T.ink));
        }
    }

    // zoom badge
    let badge = format!("{:.0}%", st_zoom * ppp * 100.0);
    painter.text(canvas.right_bottom() + vec2(-10.0, -8.0), egui::Align2::RIGHT_BOTTOM, badge, crate::theme::font(crate::theme::Type::Data), T.text_dim);
    // Last, so the focus ring is drawn over the artwork.
    let selected = app.s.selection.len();
    let on = app.s.selected_layers().len();
    let (tool, frame) = (crate::i18n::t(app.tool.label()), app.s.frame + 1);
    let name = match (selected, on) {
        (0, _) => tr!("Stage · {tool} tool · frame {frame}", tool = tool, frame = frame),
        (n, 0 | 1) => trn!("Stage · {tool} tool · frame {frame} · {n} element selected", "Stage · {tool} tool · frame {frame} · {n} elements selected", n, tool = tool, frame = frame),
        // A selection across layers (ADR 0044): the layers' phrase is its own plural.
        (n, l) => trn!(
            "Stage · {tool} tool · frame {frame} · {n} element selected {on_layers}",
            "Stage · {tool} tool · frame {frame} · {n} elements selected {on_layers}",
            n,
            tool = tool,
            frame = frame,
            on_layers = trn!("on {n} layer", "on {n} layers", l)
        ),
    };
    crate::a11y::surface(ui, &resp, &name);
    // Its elements, one by one, while it has the keyboard (ADR 0064).
    crate::stage_a11y::show(app, ui, &resp, to_screen);
    // The rulers last, with the pointer's place marked on them (ADR 0076).
    crate::rulers::paint(ui, &bars, geo, pointer.or_else(|| ui.input(|i| i.pointer.latest_pos())));
}

// ----- raw shapes (ADR 0031, 0041) ----------------------------------------------------------------

/// How near (screen pixels) the Selection tool takes a raw edge to bend, and a corner or end to
/// move (Animate's curve and corner pointers).
const GRAB_EDGE: f32 = 3.0;
const GRAB_POINT: f32 = 6.0;
/// Dragged points and selections snap within this many screen pixels (issue #42).
const SNAP_PX: f32 = 10.0;
/// The snap ring's radius (screen pixels).
const SNAP_RING: f32 = 6.0;

/// Where a point drawn at stage point `p` goes (the Line, Rectangle, Oval, PolyStar and Pen tools,
/// ADR 0045): snapped within 10 screen pixels to an anchor, else a line or fill edge, while Snap
/// to Objects is on. The snap ring shows where it snapped.
pub fn snap_draw(app: &mut App, p: Pos2, zoom: f32) -> Pos2 {
    let v = app.s.execute("draw.snap", &json!({"x": p.x, "y": p.y, "snap": SNAP_PX / zoom.max(1e-3)}));
    app.snap_ring = v.as_ref().ok().and_then(ring_at);
    v.as_ref().ok().and_then(snapped_at).map_or(p, |q| pos2(q.x, q.y))
}

/// A Selection-tool move, this frame: one of the selection's corners (the one nearest the
/// pointer) snaps within 10 screen pixels.
fn snap_move(app: &mut App, c: Pos2, zoom: f32, shift: bool) {
    let Drag::SnapMove { start, applied } = app.drag else { return };
    // Shift keeps the move horizontal, vertical or at 45° (Animate), and wins over snapping.
    let total = if shift { constrain_45(c - start) } else { c - start };
    let d = total - applied;
    if d.length_sq() <= 0.0 {
        return;
    }
    let snap = if shift { 0.0 } else { SNAP_PX / zoom };
    let p = json!({"dx": d.x, "dy": d.y, "snap": snap, "from": [c.x, c.y]});
    if let Some(v) = app.run("element.translate", p) {
        let f = |k: &str| v.get(k).and_then(serde_json::Value::as_f64).unwrap_or(0.0) as f32;
        app.drag = Drag::SnapMove { start, applied: applied + vec2(f("dx"), f("dy")) };
        app.snap_ring = ring_at(&v);
        // Subselection's shown points go with the drawing.
        crate::pathtools::raw_follow(app, Vec2::new(f("dx"), f("dy")), true);
    }
}

/// Free Transform (ADR 0076): the pointer `c`, moved so that the handle being dragged (a scale
/// handle, or while moving the box's corner or centre nearest where it was pressed) lands where
/// the snap engine puts it: an object's point or line, a guide, the grid or a pixel. The
/// selection itself is no target. Rotation doesn't snap.
fn xf_snap(s: &mut anicraft_engine::Session, ring: &mut Option<Vec2>, kind: XfKind, frame: &crate::xform::Frame, start: Pos2, c: Pos2, zoom: f32) -> Pos2 {
    // Where a handle of the box is on the stage (the box may be turned, ADR 0111).
    let at = |hx: i8, hy: i8| {
        let p = frame.handle(hx, hy);
        pos2(p.x, p.y)
    };
    let handle = match kind {
        XfKind::Scale { hx, hy } => at(hx, hy),
        XfKind::Move => {
            let pts = [at(-1, -1), at(1, -1), at(1, 1), at(-1, 1), at(0, 0)];
            pts.into_iter().min_by(|p, q| p.distance(start).total_cmp(&q.distance(start))).unwrap_or(start)
        }
        // Rotation and skew don't snap (the transformation point snaps to its own box).
        XfKind::Rotate | XfKind::Skew { .. } | XfKind::Pivot => {
            *ring = None;
            return c;
        }
    };
    let h = handle + (c - start);
    let v = s.execute("draw.snap", &json!({"x": h.x, "y": h.y, "snap": SNAP_PX / zoom.max(1e-3), "moving": true}));
    let v = v.ok();
    *ring = v.as_ref().and_then(ring_at);
    v.as_ref().and_then(snapped_at).map_or(c, |q| c + (pos2(q.x, q.y) - h))
}

/// `d` along the nearest of the horizontal, vertical and 45° directions.
pub(crate) fn constrain_45(d: egui::Vec2) -> egui::Vec2 {
    let r = std::f32::consts::FRAC_1_SQRT_2;
    let dirs = [vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(r, r), vec2(r, -r)];
    let best = dirs.into_iter().map(|u| (u, d.dot(u))).max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()));
    best.map_or(d, |(u, k)| u * k)
}

/// A shared point's drag, this frame: the point (and everything on it) goes under the pointer,
/// snapping within 10 screen pixels.
fn move_raw_point(app: &mut App, c: Pos2, zoom: f32) {
    let Drag::RawPoint { at, off } = app.drag else { return };
    let to = c + off;
    if to == at {
        return;
    }
    // The other selected anchors (Subselection, ADR 0042) move along; once the first frame has
    // found every shape's copy of the points, `points` carries them.
    let with: Vec<[f32; 2]> = app.raw_with.iter().map(|q| [q.x, q.y]).collect();
    let p = json!({"x": at.x, "y": at.y, "to_x": to.x, "to_y": to.y, "snap": SNAP_PX / zoom, "points": app.raw_points, "with": with, "merge": false});
    let Some(v) = app.run("raw.move_point", p) else { return };
    let f = |k: &str| v.get(k).and_then(serde_json::Value::as_f64).unwrap_or(0.0) as f32;
    crate::pathtools::raw_follow(app, Vec2::new(f("x") - at.x, f("y") - at.y), false);
    app.drag = Drag::RawPoint { at: pos2(f("x"), f("y")), off };
    app.snap_ring = ring_at(&v);
    if let Some(points) = v.get("points").filter(|p| p.as_array().is_some_and(|a| !a.is_empty())) {
        let ids: Vec<serde_json::Value> = points.as_array().into_iter().flatten().filter_map(|pt| pt.get(0).cloned()).collect();
        app.raw_points = points.clone();
        touched(app, &serde_json::Value::Array(ids));
    }
}

/// Starts a Free Transform move. With `copy`, Alt-drag duplicates the selection into the same
/// gesture, so the following transform moves the copy and one undo removes it again (#643).
/// Returns whether a copy was made.
fn begin_transform_move(app: &mut App, copy: bool) -> bool {
    if copy {
        app.s.begin_gesture(tr_noop!("Copy"));
        // A copy that could not be made (the status bar says why) leaves a plain move: the
        // step is then named for what it does.
        if app.run("edit.duplicate", json!({"dx": 0, "dy": 0})).is_some() {
            return true;
        }
        app.s.end_gesture();
    }
    app.s.begin_gesture(tr_noop!("Free Transform"));
    false
}

/// A Selection-tool press at `sp` (stage) on raw shapes (ADR 0041): an unselected corner or end
/// moves, an unselected segment or fill edge bends; anything else is picked (unless it already
/// is) and moved. With `corner` (Ctrl, ⌘ on macOS), as in Animate, an edge gets a corner point
/// where it was pressed and the drag pulls that point, so the edge peaks there (#200).
/// Returns the started drag and whether an Alt-drag copy was created.
fn select_press(app: &mut App, sp: Pos2, shift: bool, corner: bool, copy: bool, zoom: f32) -> (Drag, bool) {
    let point_drag = |app: &mut App, at: Vec2| {
        app.raw_points = serde_json::Value::Null;
        app.raw_with.clear();
        app.raw_touched.clear();
        Drag::RawPoint { at: pos2(at.x, at.y), off: pos2(at.x, at.y) - sp }
    };
    match app.s.raw_grab(to_v(sp), pick_slop(zoom), GRAB_POINT / zoom) {
        Some((_, Grab::Point { at })) => {
            app.s.begin_gesture(tr_noop!("Move Point"));
            (point_drag(app, at), false)
        }
        Some((layer, Grab::Segment { id, cmd, t, at })) => {
            if layer != app.s.layer {
                app.s.layer = layer;
                app.s.selection.clear();
            }
            if corner {
                // The new point, its corner and its move are one undo step. Where no point can
                // go (one is there already), the press bends the edge as without Ctrl.
                app.s.begin_gesture(tr_noop!("Add Corner Point"));
                if let Ok(v) = app.s.execute("raw.add_point", &json!({"x": at.x, "y": at.y, "slop": GRAB_EDGE / zoom.max(1e-3)})) {
                    let f = |k: &str| v.get(k).and_then(serde_json::Value::as_f64).map(|x| x as f32);
                    if let (Some(x), Some(y)) = (f("x"), f("y")) {
                        // A curved edge splits into two curves meeting smoothly: drawing the new
                        // point's handles in makes it a corner, so the sides meet in a peak.
                        let _ = app.s.execute("raw.convert_points", &json!({"points": [[x, y]], "smooth": false}));
                        let drag = point_drag(app, Vec2::new(x, y));
                        touched(app, &v["changed"]);
                        return (drag, false);
                    }
                }
                app.s.end_gesture();
            }
            app.s.begin_gesture(tr_noop!("Bend"));
            app.raw_touched.clear();
            (Drag::Bend { id, cmd, t, last: sp }, false)
        }
        Some((layer, Grab::Fill { id } | Grab::Object { id })) => {
            if !app.s.selection.contains(layer, id) {
                app.run("element.pick", json!({"x": sp.x, "y": sp.y, "slop": pick_slop(zoom), "add": shift}));
            }
            let copied = if copy {
                // Alt (Option) drags a copy away and leaves the original whole (Animate, ADR 0073).
                app.s.begin_gesture(tr_noop!("Copy"));
                if app.run("edit.duplicate", json!({"dx": 0, "dy": 0})).is_some() {
                    true
                } else {
                    app.s.end_gesture();
                    app.s.begin_gesture(tr_noop!("Move"));
                    false
                }
            } else {
                app.s.begin_gesture(tr_noop!("Move"));
                false
            };
            (Drag::SnapMove { start: sp, applied: egui::Vec2::ZERO }, copied)
        }
        None => (Drag::Marquee { start: sp, cur: sp }, false),
    }
}

/// Use the same three screen points for hover, press, click and double-click.
pub(crate) fn pick_slop(zoom: f32) -> f32 {
    GRAB_EDGE / zoom.max(1e-3)
}

/// The first time a click with the Selection tool takes one piece of raw artwork that has others
/// joined to it (a fill and its outline, or one side of a rectangle's outline), the status bar
/// says they are separate pieces and that a double-click takes them all (#343, P-017). Once: a
/// preference remembers that it was said. Returns true when the hint was set this call.
fn pieces_hint(app: &mut App, sp: Pos2, zoom: f32) -> bool {
    if app.prefs.pieces_hint_shown {
        return false;
    }
    let picked = app.s.selected_elements();
    let [(layer, el)] = picked.as_slice() else { return false };
    // A selection made with a different tolerance must still match the double-click target.
    if app.s.hit_test(to_v(sp), pick_slop(zoom)) != Some((*layer, el.id)) {
        return false;
    }
    if app.s.connected_pieces(*layer, el.id).len() < 2 {
        return false;
    }
    app.status_ok(tr!("Selected one piece: a fill and its outline, and lines that meet, are separate pieces. Double-click to select the pieces joined to it"));
    app.prefs.pieces_hint_shown = true;
    // A failed save shows its error in place of the hint: a later click may say it again.
    if !app.save_prefs() {
        app.prefs.pieces_hint_shown = false;
        return false;
    }
    true
}

/// Reports a GPU stage notice in the status bar. Because the status bar draws before the stage,
/// a notice fired in the same `show` call as `pieces_hint` replaces the hint before the user can
/// see it; roll back `pieces_hint_shown` so a later click can still say it.
fn show_gpu_notice(app: &mut App, notice: &crate::gpu_stage::Notice, pieces_hint_set: bool) {
    if pieces_hint_set && app.prefs.pieces_hint_shown {
        app.prefs.pieces_hint_shown = false;
        let _ = app.save_prefs();
    }
    let text = crate::gpu_stage::notice_text(notice);
    match notice {
        crate::gpu_stage::Notice::Back => app.status_ok(text),
        crate::gpu_stage::Notice::Stopped { .. } => app.status_err(text),
    }
}

/// The end of a drag that bent an edge or moved raw points or handles: what it changed merges
/// again with what it touches, in the same step.
fn end_raw_drag(app: &mut App) {
    if !app.raw_touched.is_empty() {
        let ids = std::mem::take(&mut app.raw_touched);
        app.run("raw.merge", json!({"ids": ids}));
    }
    app.raw_points = serde_json::Value::Null;
    app.s.end_gesture();
}

/// Where a command's result says the drag snapped.
fn snapped_at(v: &serde_json::Value) -> Option<Vec2> {
    let s = v.get("snapped")?;
    Some(Vec2::new(s.get("x")?.as_f64()? as f32, s.get("y")?.as_f64()? as f32))
}

/// Where the snap ring goes: where it snapped, unless only to a whole pixel (Snap to Pixels
/// moves every point a little; a ring on each would say nothing).
fn ring_at(v: &serde_json::Value) -> Option<Vec2> {
    snapped_at(v).filter(|_| v["snapped"]["to"] != "pixel")
}

/// Remembers the raw shapes a drag changed (`ids`: a list of element ids).
fn touched(app: &mut App, ids: &serde_json::Value) {
    for id in ids.as_array().into_iter().flatten().filter_map(serde_json::Value::as_u64) {
        if !app.raw_touched.contains(&id) {
            app.raw_touched.push(id);
        }
    }
}

/// The mark beside the pointer: a corner for a point that moves, an arc for an edge that bends.
fn grab_mark(painter: &egui::Painter, p: Pos2, grab: Grab) {
    let o = p + vec2(12.0, 14.0);
    let pts: Vec<Pos2> = match grab {
        Grab::Point { .. } => vec![o, o + vec2(0.0, 7.0), o + vec2(7.0, 7.0)],
        Grab::Segment { .. } => (0..=8)
            .map(|i| {
                let t = i as f32 / 8.0;
                o + vec2(8.0 * t, 7.0 - 7.0 * (4.0 * t * (1.0 - t)))
            })
            .collect(),
        Grab::Fill { .. } | Grab::Object { .. } => return,
    };
    painter.add(egui::Shape::line(pts.clone(), Stroke::new(3.0, Color32::WHITE)));
    painter.add(egui::Shape::line(pts, Stroke::new(1.5, T.selection)));
}

/// The raw shapes (parts of the layer's merged drawing) on the active layer.
/// The raw shapes at the playhead, on every layer, with their layers.
fn raw_ids(app: &App) -> std::collections::HashSet<(anicraft_engine::doc::LayerId, anicraft_engine::doc::ElementId)> {
    let layers: Vec<_> = app.s.timeline().layers.iter().map(|l| l.id).collect();
    layers.into_iter().flat_map(|l| app.s.elements_on(l).into_iter().filter(|e| matches!(&e.kind, anicraft_engine::doc::ElementKind::Shape(sh) if sh.merge)).map(move |e| (l, e.id))).collect()
}

/// Spacing of the selection pattern's dots in physical screen pixels.
const GAP: f32 = 4.0;
/// Converts the selection pattern's physical-pixel spacing
/// into egui logical points at the current display scale.
fn dot_gap_points(pixels_per_point: f32) -> f32 {
    GAP / pixels_per_point.max(0.25)
}
/// Most single dots drawn in a frame along hairline strokes (wider strokes and fills are spans).
const MAX_DOTS: usize = 60_000;
/// Most pattern spans in a frame: far more than a full-screen drawing needs (a 4K view is ~720
/// rows), so the pattern never stops part way down a shape; it only bounds a pathological one.
const MAX_SPANS: usize = 400_000;

/// Minimum contrast ratio between selected artwork and its dots.
/// A provisional visual-design threshold, to be tested against Animate.
const MIN_SELECTION_DOT_CONTRAST: f32 = 2.0;

/// Convert an sRGB channel to linear light for luminance calculations.
fn linear_channel(value: u8) -> f32 {
    let c = f32::from(value) / 255.0;

    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Relative luminance, accounting for human brightness perception.
fn relative_luminance(rgb: Color32) -> f32 {
    0.2126 * linear_channel(rgb.r())
        + 0.7152 * linear_channel(rgb.g())
        + 0.0722 * linear_channel(rgb.b())
}

/// Contrast ratio between two colours (1:1 to 21:1).
fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let a = relative_luminance(a);
    let b = relative_luminance(b);

    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Maximum RGB channel spread for a colour to be treated as near-neutral.
/// Sixteen levels out of 255 allow slightly tinted greys.
const MAX_NEUTRAL_CHANNEL_SPREAD: u8 = 16;

/// Match Animate's inverted RGB selection dots, with a contrast fallback
/// for colours whose inverses would be difficult to distinguish.
fn selection_dot_colour(rgb: Color32) -> Color32 {
    let inverted = crate::theme::artwork_rgb(
        255 - rgb.r(),
        255 - rgb.g(),
        255 - rgb.b(),
    );

    let brightest = rgb.r().max(rgb.g()).max(rgb.b());
    let darkest = rgb.r().min(rgb.g()).min(rgb.b());
    let near_neutral = brightest - darkest <= MAX_NEUTRAL_CHANNEL_SPREAD;

    // Saturated complementary colours can have similar luminance
    // despite being visually distinct. Apply the contrast fallback
    // only to near-neutral colours.
    if !near_neutral
        || contrast_ratio(rgb, inverted) >= MIN_SELECTION_DOT_CONTRAST
    {
        return inverted;
    }

    // Animate's inversion is nearly invisible on middle grey.
    // Choose whichever neutral colour provides greater contrast.
    if contrast_ratio(rgb, Color32::WHITE)
        > contrast_ratio(rgb, Color32::BLACK)
    {
        Color32::WHITE
    } else {
        Color32::BLACK
    }
}


/// The selection colours of an item's fill and stroke.
/// Solid paints use their actual RGB; other fills retain the existing
/// selection colour until their per-pixel sampling is implemented.
fn selection_colours(
    item: &anicraft_engine::doc::DisplayItem,
) -> (Color32, Color32) {
    use anicraft_engine::doc::{Paint, Rgba};

    let dot = |c: Rgba| {
        let shown = item.color.apply(c);

        // Use the original RGB independently of opacity.
        // Color32 stores premultiplied alpha, so make it opaque
        // BEFORE converting it to Color32.
        let opaque = Rgba { a: 1.0, ..shown };
        selection_dot_colour(to_color32(opaque))
    };

    let fill = match item.fill.as_ref() {
        Some(Paint::Solid(c)) => dot(*c),
        _ => T.selection,
    };

    let stroke = item
        .stroke
        .as_ref()
        .map_or(T.selection, |s| dot(s.color));

    (fill, stroke)
}

fn selection_backing_colour(
    item: &anicraft_engine::doc::DisplayItem,
) -> Color32 {
    use anicraft_engine::doc::Rgba;

    item.stroke.as_ref().map_or(Color32::TRANSPARENT, |s| {
        let shown = item.color.apply(s.color);

        // Selection backing uses the artwork's RGB at full opacity.
        let opaque = Rgba { a: 1.0, ..shown };
        to_color32(opaque)
    })
}

struct SelectionGradient {
    shader: anicraft_engine::render::paint::Shader,
    colours: [Color32; 256],
    sharp_edges: [u8; 256],
    spread: anicraft_engine::doc::Spread,
}

impl SelectionGradient {
    fn new(
        item: &anicraft_engine::doc::DisplayItem,
        to_screen: &Affine,
    ) -> Option<Self> {
        use anicraft_engine::doc::{Rgba, Spread};
        use anicraft_engine::render::paint::Shader;

        let mut paint = item.fill.as_ref()?.clone();
        // Keep the RGB even when a stop is fully transparent, including on a collapsed fill.
        for stop in paint.stops_mut()? {
            stop.color.a = 1.0;
        }
        let shader = Shader::new(&paint, to_screen, &item.color.without_alpha(), None);
        let invert = |[r, g, b, _]: [f32; 4]| {
            let c = to_color32(Rgba::new(r, g, b, 1.0));
            crate::theme::artwork_rgb(255 - c.r(), 255 - c.g(), 255 - c.b())
        };
        let (colours, spread) = match &shader {
            Shader::Linear { lut, spread, .. } | Shader::Radial { lut, spread, .. } => (lut.map(invert), *spread),
            Shader::Solid(c) => ([invert(*c); 256], Spread::Pad),
            _ => return None,
        };
        // Prefix sum lets a strip check all lookup entries in its range in constant time.
        let mut sharp_edges = [0; 256];
        let mut count = 0;
        for (edge, pair) in sharp_edges.iter_mut().skip(1).zip(colours.windows(2)) {
            count += u8::from(rgb_difference(pair[0], pair[1]) >= 8);
            *edge = count;
        }
        Some(Self { shader, colours, sharp_edges, spread })
    }

    #[cfg(test)]
    fn colour_at(&self, p: Pos2) -> Color32 {
        self.lookup(self.position(p))
    }

    #[inline]
    fn position(&self, p: Pos2) -> f32 {
        use anicraft_engine::render::paint::{Shader, focal_t};
        let p = Vec2::new(p.x, p.y);
        match &self.shader {
            Shader::Linear { inv, start, dir, .. } => (inv.apply(p) - *start).dot(*dir),
            Shader::Radial { inv, center, inv_radius, focal, .. } => focal_t((inv.apply(p) - *center) * *inv_radius, *focal),
            _ => 0.0,
        }
    }

    #[inline]
    fn index(&self, position: f32) -> usize {
        // The CPU renderer and GPU stage both round to the nearest of the 256 entries.
        (self.spread.apply(position) * 255.0 + 0.5) as usize & 255
    }

    #[inline]
    fn lookup(&self, position: f32) -> Color32 {
        self.colours[self.index(position)]
    }

    fn crosses_sharp_edge(&self, low: f32, high: f32) -> bool {
        use anicraft_engine::doc::Spread;
        // Only a strip crossing a repeat seam or a reflection turn needs to check both sides.
        (self.spread != Spread::Pad && low.floor() != high.floor())
            || self.sharp_edges[self.index(low)] != self.sharp_edges[self.index(high)]
    }

    /// The gradient coordinate at the strip centre and a lower bound over the strip.
    /// Both linear and focal radial coordinates are convex, so the centre's tangent is
    /// a lower bound. This catches small radial features even if every corner misses them.
    fn centre_and_lower_bound(&self, strip: Rect) -> (f32, f32) {
        use anicraft_engine::render::paint::Shader;
        let centre = strip.center();
        let p = Vec2::new(centre.x, centre.y);
        let (t, slope) = match &self.shader {
            Shader::Linear { inv, start, dir, .. } => ((inv.apply(p) - *start).dot(*dir), *dir),
            Shader::Radial { inv, center, inv_radius, focal, .. } => {
                let u = (inv.apply(p) - *center) * *inv_radius;
                let d = u - Vec2::new(*focal, 0.0);
                let k = 1.0 - focal * focal;
                let fd = focal * d.x;
                let root = (fd * fd + k * d.dot(d)).sqrt();
                if root <= 1e-8 {
                    return (0.0, 0.0);
                }
                ((fd + root) / k, Vec2::new((focal + d.x / root) / k, d.y / root) * *inv_radius)
            }
            _ => return (0.0, 0.0),
        };
        let (Shader::Linear { inv, .. } | Shader::Radial { inv, .. }) = &self.shader else { return (t, t) };
        let [a, b, c, d, _, _] = inv.m;
        let x = slope.dot(Vec2::new(a, b)).abs() * strip.width();
        let y = slope.dot(Vec2::new(c, d)).abs() * strip.height();
        (t, t - (x + y) * 0.5)
    }
}

#[inline]
fn rgb_difference(a: Color32, b: Color32) -> u8 {
    a.r().abs_diff(b.r()).max(a.g().abs_diff(b.g())).max(a.b().abs_diff(b.b()))
}

/// Animate-style selection pattern: staggered two-point dots on an
/// eight-point repeating tile. The other cells remain transparent.
/// Four texels per screen point keep the dot edges crisp.
fn pattern_image(dark: Color32) -> egui::ColorImage {
    const PER_PT: usize = 4;
    let cell = (GAP as usize) * PER_PT;
    let size = 2 * cell;
    let (lo, hi) = (cell / 4, cell - cell / 4);
    let pixels = (0..size * size)
        .map(|i| {
            let (x, y) = (i % size, i / size);
            let inside = (lo..hi).contains(&(x % cell)) && (lo..hi).contains(&(y % cell));
            match inside {
                true if (x / cell + y / cell).is_multiple_of(2) => dark,
                _ => Color32::TRANSPARENT,
            }
        })
        .collect();
    egui::ColorImage::new([size, size], pixels)
}

/// The pattern texture for the theme's selection colour (made again when the theme changes).
fn pattern_texture(cache: &mut Option<(Color32, egui::TextureHandle)>, ctx: &egui::Context) -> egui::TextureId {
    let dark = T.selection;
    if let Some((c, t)) = cache.as_ref()
        && *c == dark
    {
        return t.id();
    }
    let t = ctx.load_texture("selection-pattern", pattern_image(Color32::WHITE), egui::TextureOptions::NEAREST_REPEAT);
    let id = t.id();
    *cache = Some((dark, t));
    id
}

/// Adds the pattern over `spans` to `mesh` (textured with [`pattern_texture`]). The texture
/// coordinates come from screen positions, so the dots sit on a fixed screen grid and don't
/// crawl when the view pans; a dot's centre is on a multiple of [`GAP`].
fn pattern_mesh(
    mesh: &mut egui::Mesh,
    spans: &[Rect],
    colour: Color32,
    gap: f32,
) {
    for r in spans {
        mesh.add_rect_with_uv(
            *r,
            Rect::from_min_max(pattern_uv(r.min, gap), pattern_uv(r.max, gap)),
            colour,
        );
    }
}

fn pattern_uv(p: Pos2, gap: f32) -> Pos2 {
    let tile = 2.0 * gap;
    pos2((p.x + gap * 0.5) / tile, (p.y + gap * 0.5) / tile)
}

/// Which cell of the repeating dot tile contains this device pixel, along one axis.
fn dot_cell(pixel: i32) -> Option<i32> {
    let step = GAP as i32;
    let half_dot = step / 4;
    let phase = (pixel.rem_euclid(2 * step) + half_dot) % (2 * step);
    (phase % step < 2 * half_dot).then_some(phase / step)
}

const GRADIENT_PROBE_BUDGET: usize = 131_072;
const GRADIENT_SPLIT_BUDGET: usize = 16_384;

/// Shared by all gradient fills in the frame. Base strips remain visible after refinement runs out.
struct GradientMeshBudget {
    probes: usize,
    splits: usize,
}

impl Default for GradientMeshBudget {
    fn default() -> Self {
        Self { probes: GRADIENT_PROBE_BUDGET, splits: GRADIENT_SPLIT_BUDGET }
    }
}

fn gradient_pattern_mesh(
    mesh: &mut egui::Mesh,
    spans: &[Rect],
    gradient: &SelectionGradient,
    gap: f32,
    budget: &mut GradientMeshBudget,
) {
    use anicraft_engine::doc::Spread;

    const STRIP_GAPS: f32 = 16.0;
    let strip_width = gap * STRIP_GAPS;
    let pixel = gap / GAP;
    let first_pixel = |edge: f32| (edge / pixel - 0.5).ceil() as i32;
    let mut samples = Vec::new();
    let mut dot_rows = Vec::new();

    for (span_index, span) in spans.iter().enumerate() {
        // Reserve a share for later rows. Unused work carries forward through the fill.
        let remaining_spans = spans.len() - span_index;
        let mut row_budget = GradientMeshBudget {
            probes: budget.probes.div_ceil(remaining_spans),
            splits: budget.splits.div_ceil(remaining_spans),
        };
        let starting_probes = row_budget.probes;
        let starting_splits = row_budget.splits;
        dot_rows.clear();
        dot_rows.extend((first_pixel(span.top())..first_pixel(span.bottom()))
            .filter_map(|y| Some((dot_cell(y)?, (y as f32 + 0.5) * pixel))));
        let mut left = span.min.x;
        while left < span.max.x {
            let right = (left + strip_width).min(span.max.x);
            if right <= left {
                break;
            }

            let strip = Rect::from_x_y_ranges(left..=right, span.y_range());
            left = right;
            let corners = strip_corners(strip);
            let (middle, lower) = gradient.centre_and_lower_bound(strip);
            // A large part of a padded radial fill is often the flat colour outside its ring.
            if gradient.spread == Spread::Pad && lower >= 1.0 {
                gradient_quad(mesh, corners, [gradient.colours[255]; 4], gap);
                continue;
            }
            let positions = corners.map(|p| gradient.position(p));
            let colours = positions.map(|t| gradient.lookup(t));
            let first = first_pixel(strip.left());
            let end = first_pixel(strip.right());
            // Each physical row contains two lit pixels per eight-pixel tile.
            let columns = (end - first) as usize;
            let tile = 2 * GAP as usize;
            let max_probes = (columns / tile * 2 + (columns % tile).min(2)) * dot_rows.len();
            if row_budget.splits == 0 || row_budget.probes < max_probes {
                gradient_quad(mesh, corners, colours, gap);
                continue;
            }
            // The upper bound of a convex gradient coordinate is at a corner. Check for a
            // sharp lookup edge, a hidden radial minimum, or a nonlinear midpoint.
            let low_corner = positions.into_iter().fold(middle, f32::min);
            let upper = positions.into_iter().fold(middle, f32::max);
            let midpoint_error = gradient.lookup(middle).to_array().into_iter()
                .zip(colours[1].to_array().into_iter().zip(colours[2].to_array()))
                .any(|(actual, (a, b))| actual.abs_diff(a.midpoint(b)) >= 8);
            if !gradient.crosses_sharp_edge(lower, upper) && !midpoint_error
                && rgb_difference(gradient.lookup(lower), gradient.lookup(low_corner)) < 8
            {
                gradient_quad(mesh, corners, colours, gap);
                continue;
            }

            // Check only the device pixels the stipple actually covers, and only on strips
            // likely to need it. After the shared budget is spent, use corner blending.
            samples.clear();
            for x in first..end {
                let Some(cell) = dot_cell(x) else { continue };
                for &(row, y) in &dot_rows {
                    if row == cell {
                        let p = pos2((x as f32 + 0.5) * pixel, y);
                        samples.push((p, gradient.lookup(gradient.position(p))));
                    }
                }
            }
            row_budget.probes -= samples.len();
            gradient_strip(mesh, strip, colours, gradient, gap, &samples, &mut row_budget);
        }
        budget.probes -= starting_probes - row_budget.probes;
        budget.splits -= starting_splits - row_budget.splits;
    }
}

fn strip_corners(strip: Rect) -> [Pos2; 4] {
    [strip.left_top(), strip.right_top(), strip.left_bottom(), strip.right_bottom()]
}

fn gradient_quad(mesh: &mut egui::Mesh, corners: [Pos2; 4], colours: [Color32; 4], gap: f32) {
    let base = mesh.vertices.len() as u32;
    for (pos, color) in corners.into_iter().zip(colours) {
        mesh.vertices.push(egui::epaint::Vertex { pos, uv: pattern_uv(pos, gap), color });
    }
    mesh.add_triangle(base, base + 1, base + 2);
    mesh.add_triangle(base + 2, base + 1, base + 3);
}

fn gradient_strip(
    mesh: &mut egui::Mesh,
    strip: Rect,
    colours: [Color32; 4],
    gradient: &SelectionGradient,
    gap: f32,
    samples: &[(Pos2, Color32)],
    budget: &mut GradientMeshBudget,
) {
    let (Some(&(first, _)), Some(&(last, _))) = (samples.first(), samples.last()) else { return };
    let corners = strip_corners(strip);
    let channels = colours.map(|c| c.to_array().map(f32::from));
    if budget.splits == 0 || samples.iter().all(|&(p, colour)| {
        let x = (p.x - strip.left()) / strip.width();
        let y = (p.y - strip.top()) / strip.height();
        // Use the same diagonal as the emitted triangles.
        let (a, b, c, x, y) = if x + y <= 1.0 {
            (channels[0], channels[1], channels[2], x, y)
        } else {
            (channels[3], channels[2], channels[1], 1.0 - x, 1.0 - y)
        };
        let rgb = colour.to_array();
        (0..3).all(|i| (a[i] + x * (b[i] - a[i]) + y * (c[i] - a[i]) - f32::from(rgb[i])).abs() <= 3.0)
    }) {
        gradient_quad(mesh, corners, colours, gap);
    } else if first.x < last.x {
        // Split between sampled pixel columns. Each half has at most half the column range.
        let middle = samples.partition_point(|(p, _)| p.x < (first.x + last.x) * 0.5);
        let (left, right) = samples.split_at(middle);
        if let (Some(&(a, _)), Some(&(b, _))) = (left.last(), right.first()) {
            budget.splits -= 1;
            let x = (a.x + b.x) * 0.5;
            let top = gradient.lookup(gradient.position(pos2(x, strip.top())));
            let bottom = gradient.lookup(gradient.position(pos2(x, strip.bottom())));
            let [tl, tr, bl, br] = colours;
            gradient_strip(mesh, Rect::from_x_y_ranges(strip.left()..=x, strip.y_range()), [tl, top, bl, bottom], gradient, gap, left, budget);
            gradient_strip(mesh, Rect::from_x_y_ranges(x..=strip.right(), strip.y_range()), [top, tr, bottom, br], gradient, gap, right, budget);
        }
    } else if let Some(extra) = budget.splits.checked_sub(samples.len() - 1) {
        // A single device-pixel column can still have different colours on its two dot rows.
        budget.splits = extra;
        let pixel = gap / GAP;
        for &(p, colour) in samples {
            let rect = strip.intersect(Rect::from_center_size(p, vec2(pixel, pixel)));
            pattern_mesh(mesh, &[rect], colour, gap);
        }
    } else {
        gradient_quad(mesh, corners, colours, gap);
    }
}

fn selected_stroke_outline(
    item: &anicraft_engine::doc::DisplayItem,
    m: &Affine,
    gap: f32,
) -> Option<anicraft_engine::geom::Path> {
    let st = item.stroke.as_ref()?;

    let scale = m.mean_scale();
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }

    // Preserve the minimum four-physical-pixel selection width.
    let mut selection_stroke = st.clone();

    if st.profile.is_none() {
        selection_stroke.width = selection_stroke.width.max(gap / scale);

        // Preserve dotted-stroke positions when widening selection.
        if let Some(anicraft_engine::doc::Dash::Dotted { spacing }) = &st.style.dash {
            selection_stroke.style.cap = anicraft_engine::doc::Cap::Round;
            selection_stroke.style.dash = Some(anicraft_engine::doc::Dash::Dashed {
                lengths: vec![0.0, st.width + *spacing].into(),
                offset: 0.0,
            });
        }
    }

    Some(anicraft_engine::render::stroke::stroke_outline(
        &item.path,
        m,
        &selection_stroke,
        0.5,
    ))
}

fn selected_stroke_backing_spans(
    item: &anicraft_engine::doc::DisplayItem,
    m: &Affine,
    clip: Rect,
    gap: f32,
) -> Vec<Rect> {
    use anicraft_engine::geom::FillRule;

    let mut spans = Vec::new();

    if let Some(outline) = selected_stroke_outline(item, m, gap) {
        occlusion_spans(
            &outline.flatten(&Affine::IDENTITY, 0.5),
            FillRule::NonZero,
            clip,
            &mut spans,
            gap,
        );
    }

    spans
}

/// Animate-style selection stipple for raw fills and strokes (ADR 0031).
/// `m` maps the item's path to screen space; `gap` keeps dot spacing
/// consistent in physical pixels regardless of display scaling.
///
/// Fills and strokes produce separate scanline spans, allowing
/// each to use its own selection colour. Both wide strokes and
/// hairlines use the same textured stipple pattern.
///
/// Uniform strokes have a minimum selection width of four physical
/// screen pixels. Variable-width strokes retain their actual outline,
/// while dotted strokes preserve their original dot positions.
/// An opaque RGB backing keeps translucent selections visible.
///
/// Scanline spans avoid creating individual quads for every dot
/// in large selections (#204). Opaque artwork later in drawing
/// order occludes selected fills and strokes, even across layers.
#[allow(clippy::too_many_arguments)]
fn selection_pattern(
    fill_spans: &mut Vec<Rect>,
    stroke_spans: &mut Vec<Rect>,
    _mesh: &mut egui::Mesh,
    item: &anicraft_engine::doc::DisplayItem,
    m: &Affine,
    clip: Rect,
    _budget: &mut usize,
    gap: f32,
) {
    use anicraft_engine::geom::FillRule;

    // Fill selection is unchanged.
    if item.fill.is_some() {
        pattern_spans(
            &item.path.flatten(m, 0.5),
            item.fill_rule,
            clip,
            fill_spans,
            gap,
        );
    }

    let Some(outline) = selected_stroke_outline(item, m, gap) else {
        return;
    };

    // Fill that area with our EXISTING stipple pattern.
    // Dot dimensions and spacing are not changed.
    pattern_spans(
        &outline.flatten(&Affine::IDENTITY, 0.5),
        FillRule::NonZero,
        clip,
        stroke_spans,
        gap,
    );
}

/// The runs inside the closed outlines `lines` (screen space, filled by `rule`) along each row
/// of dots, as rectangles one row of dots tall, clipped to `clip`. Rows are scanned with an
/// active edge list, so the cost follows the outline's edges and the rows on screen, not the
/// area covered.
pub(crate) fn pattern_spans(
    lines: &[anicraft_engine::geom::Polyline],
    rule: anicraft_engine::geom::FillRule,
    clip: Rect,
    out: &mut Vec<Rect>,
    gap: f32,
) {
    scan_spans(lines, rule, clip, gap, 0.0, |span| {
        if out.len() >= MAX_SPANS {
            return false;
        }
        out.push(span);
        true
    });
}

fn occlusion_spans(
    lines: &[anicraft_engine::geom::Polyline],
    rule: anicraft_engine::geom::FillRule,
    clip: Rect,
    out: &mut Vec<Rect>,
    gap: f32,
) {
    let pixel = gap / GAP;

    scan_spans(lines, rule, clip, pixel, pixel * 0.5, |span| {
        if out.len() >= MAX_SPANS {
            return false;
        }
        out.push(span);
        true
    });
}

fn scan_spans(
    lines: &[anicraft_engine::geom::Polyline],
    rule: anicraft_engine::geom::FillRule,
    clip: Rect,
    gap: f32,
    phase: f32,
    mut emit: impl FnMut(Rect) -> bool,
) {
    use anicraft_engine::geom::FillRule;
    // Every non-horizontal edge near the view, as (top, bottom, x at top, dx/dy, winding).
    let mut edges: Vec<(f32, f32, f32, f32, i32)> = Vec::new();
    for pl in lines {
        let n = pl.points.len();
        if n < 2 {
            continue;
        }
        for i in 0..n {
            let (Some(&a), Some(&c)) = (pl.points.get(i), pl.points.get((i + 1) % n)) else { continue };
            if a.y == c.y || !(a.is_finite() && c.is_finite()) {
                continue;
            }
            let (top, bottom, w) = if a.y < c.y { (a, c, 1) } else { (c, a, -1) };
            if bottom.y < clip.top() - GAP || top.y > clip.bottom() + GAP {
                continue;
            }
            edges.push((top.y, bottom.y, top.x, (bottom.x - top.x) / (bottom.y - top.y), w));
        }
    }
    if edges.is_empty() {
        return;
    }
    edges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let last = edges.iter().fold(f32::NEG_INFINITY, |m, e| m.max(e.1)).min(clip.bottom() + gap * 0.5);
    let start = edges.first().map_or(0.0, |e| e.0)
    .max(clip.top() - gap * 0.5);
    let mut y = ((start - phase) / gap).ceil() * gap + phase;
    let inside = |w: i32| match rule {
        FillRule::NonZero => w != 0,
        FillRule::EvenOdd => w % 2 != 0,
    };
    let (mut next, mut active, mut xs): (usize, Vec<usize>, Vec<(f32, i32)>) = (0, Vec::new(), Vec::new());
    while y <= last {
        while edges.get(next).is_some_and(|e| e.0 <= y) {
            active.push(next);
            next += 1;
        }
        // Half-open in y, so a vertex shared by two edges counts once.
        active.retain(|&i| edges.get(i).is_some_and(|e| e.1 > y));
        xs.clear();
        xs.extend(active.iter().filter_map(|&i| edges.get(i)).map(|e| (e.2 + (y - e.0) * e.3, e.4)));
        xs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (top, bottom) = ((y - gap * 0.5).max(clip.top()), (y + gap * 0.5).min(clip.bottom()));
        let (mut w, mut from) = (0, 0.0);
        for &(x, d) in &xs {
            let was = inside(w);
            w += d;
            match (was, inside(w)) {
                (false, true) => from = x,
                (true, false) => {
                    let (x0, x1) = (from.max(clip.left()), x.min(clip.right()));
                    if x1 > x0 && bottom > top
                        && !emit(Rect::from_min_max(pos2(x0, top), pos2(x1, bottom)))
                    {
                        return;
                    }
                }
                _ => {}
            }
        }
        y += gap;
    }
}

fn subtract_occlusion_spans(
    selected: &mut Vec<Rect>,
    lines: &[anicraft_engine::geom::Polyline],
    rule: anicraft_engine::geom::FillRule,
    clip: Rect,
    batch: &mut Vec<Rect>,
    gap: f32,
) {
    if selected.is_empty() {
        return;
    }

    const BATCH_SIZE: usize = 2048;
    let pixel = gap / GAP;

    scan_spans(
        lines,
        rule,
        clip,
        pixel,
        pixel * 0.5,
        |span| {
            batch.push(span);

            // Subtract each batch rather than accumulating
            // all foreground coverage in one enormous vector.
            if batch.len() >= BATCH_SIZE {
                subtract_spans(selected, batch);
                batch.clear();
            }

            // Stop early if no selected area remains.
            !selected.is_empty()
        },
    );

    // Process the final, potentially incomplete batch.
    if !batch.is_empty() {
        subtract_spans(selected, batch);
        batch.clear();
    }
}

/// Most occluding outlines built in a frame. Past it the stipple shows through what is above
/// it, as it did before occlusion; it only bounds a pathological drawing.
const MAX_OCCLUDERS: usize = 4_000;

/// A display item that can hide a selection's stipple: where its opaque parts are on screen
/// and, once something selected lies under them, their outlines.
struct Occluder {
    /// Screen bounds of the opaque parts (the stroke's reach included).
    bounds: Rect,
    fill: bool,
    stroke: bool,
    /// The mask it shows through, if it is on a masked layer: it hides only what the mask
    /// reveals of it.
    clip: Option<u32>,
    /// The fill's and the stroke's outlines in screen space, built on first use.
    lines: Option<[Vec<anicraft_engine::geom::Polyline>; 2]>,
}

/// A mask's shapes in screen space, each with its fill rule; `None` when the mask hides
/// nothing reliably here (a soft mask, or one with no shapes).
type MaskOutlines = Option<Vec<(Vec<anicraft_engine::geom::Polyline>, anicraft_engine::geom::FillRule)>>;

/// The artwork that hides selection stipple: opaque fills and strokes later in drawing order,
/// including on other layers. Translucent, bitmap and fading artwork hides nothing (a symbol
/// instance below full opacity is a group, so what is in it hides nothing either). Artwork on
/// a masked layer hides the stipple only where its mask shows it (after outside PR #404's
/// follow-up by Untoldent, done here on the row spans the pass already works in: no path
/// booleans, and a mask's outline is built once a frame however many shapes it covers).
///
/// A frame asks once per selected fill, stroke and backing, so the work is shared: each item's
/// bounds are found once, an item is only looked at where its bounds meet the selected spans,
/// and its outline is built once however many selected shapes lie under it (a selected raw
/// drawing of 720 pieces took 600 ms a frame when every piece outlined everything above it).
struct Occluders<'a> {
    items: &'a [anicraft_engine::doc::DisplayItem],
    /// The whole list, for its masks; without it masked artwork hides nothing.
    dl: Option<&'a anicraft_engine::doc::DisplayList>,
    masks: std::collections::HashMap<u32, MaskOutlines>,
    to_px: Affine,
    clip: Rect,
    gap: f32,
    /// One entry per item once anything asks; `None` for items that hide nothing.
    known: Vec<Option<Occluder>>,
    built: usize,
    batch: Vec<Rect>,
}

impl<'a> Occluders<'a> {
    fn new(items: &'a [anicraft_engine::doc::DisplayItem], to_px: &Affine, clip: Rect, gap: f32) -> Self {
        Self { items, dl: None, masks: Default::default(), to_px: *to_px, clip, gap, known: Vec::new(), built: 0, batch: Vec::new() }
    }

    /// For a frame's display list: masked artwork hides what its mask shows of it.
    fn of(dl: &'a anicraft_engine::doc::DisplayList, to_px: &Affine, clip: Rect, gap: f32) -> Self {
        Self { dl: Some(dl), ..Self::new(&dl.items, to_px, clip, gap) }
    }

    /// What `item` hides, if anything. `masked`: artwork under a mask counts.
    fn occluder(item: &anicraft_engine::doc::DisplayItem, to_px: &Affine, masked: bool) -> Option<Occluder> {
        use anicraft_engine::doc::Paint;
        if item.guide || item.masks.is_some() || item.outline.is_some() || (item.clip.is_some() && !masked) || item.group.is_some() {
            return None;
        }
        let solid = |c: anicraft_engine::doc::Rgba| item.color.apply(c).a >= 0.999;
        let fill = match &item.fill {
            Some(Paint::Solid(c)) => solid(*c),
            Some(Paint::Linear { stops, .. } | Paint::Radial { stops, .. }) => !stops.is_empty() && stops.iter().all(|s| solid(s.color)),
            // Bitmap transparency cannot be established from the paint alone.
            Some(Paint::Bitmap { .. }) | None => false,
        };
        // Translucent strokes hide nothing: that overlap needs its own visual treatment.
        let stroke = item.stroke.as_ref().is_some_and(|s| solid(s.color));
        if !fill && !stroke {
            return None;
        }
        let m = to_px.mul(&item.transform);
        let reach = item.stroke.as_ref().filter(|_| stroke).map_or(0.0, |s| s.reach() * m.mean_scale());
        let b = item.path.bounds().transformed(&m).inflate(reach + 1.0);
        let bounds = Rect::from_min_max(pos2(b.min.x, b.min.y), pos2(b.max.x, b.max.y));
        (bounds.is_finite() && bounds.is_positive()).then_some(Occluder { bounds, fill, stroke, clip: item.clip, lines: None })
    }

    /// The masks `clip` shows through, innermost first, each as its shapes' outlines. `None`
    /// when one of them is soft or empty, or the chain is broken: then nothing is hidden.
    fn mask_chain(dl: &anicraft_engine::doc::DisplayList, masks: &mut std::collections::HashMap<u32, MaskOutlines>, to_px: &Affine, clip: u32, built: &mut usize) -> Option<Vec<u32>> {
        let mut chain = Vec::new();
        let mut id = clip;
        for _ in 0..=dl.clip_parents.len() {
            let known = masks.entry(id).or_insert_with(|| {
                if dl.clip_mode(id).is_soft() || *built >= MAX_OCCLUDERS {
                    return None;
                }
                *built += 1;
                let shapes: Vec<_> = dl.items.iter().filter(|i| i.masks == Some(id) && i.fill.is_some()).map(|i| (i.path.flatten(&to_px.mul(&i.transform), 0.5), i.fill_rule)).collect();
                (!shapes.is_empty()).then_some(shapes)
            });
            known.as_ref()?;
            chain.push(id);
            match dl.clip_parents.get(id as usize).copied()? {
                Some(parent) if parent < id => id = parent,
                Some(_) => return None,
                None => return Some(chain),
            }
        }
        None
    }

    /// Takes what the items from `from` on cover out of `spans`.
    fn exclude(&mut self, spans: &mut Vec<Rect>, from: usize) {
        use anicraft_engine::geom::FillRule;
        let Some(area) = spans.iter().copied().reduce(|a, b| a.union(b)) else { return };
        let Self { items, dl, masks, to_px, clip, gap, known, built, batch } = self;
        if known.is_empty() {
            known.extend(items.iter().map(|i| Self::occluder(i, to_px, dl.is_some())));
        }
        // Only the rows and columns the spans are in need scanning.
        let clip = clip.intersect(area.expand(1.0));
        for (item, slot) in items.iter().zip(known.iter_mut()).skip(from) {
            if spans.is_empty() {
                break;
            }
            let Some(o) = slot.as_mut().filter(|o| o.bounds.intersects(area)) else { continue };
            if o.lines.is_none() {
                if *built >= MAX_OCCLUDERS {
                    continue;
                }
                *built += 1;
                let m = to_px.mul(&item.transform);
                let fill = if o.fill { item.path.flatten(&m, 0.5) } else { Vec::new() };
                let stroke = match &item.stroke {
                    Some(st) if o.stroke => anicraft_engine::render::stroke::stroke_outline(&item.path, &m, st, 0.5).flatten(&Affine::IDENTITY, 0.5),
                    _ => Vec::new(),
                };
                o.lines = Some([fill, stroke]);
            }
            let Some([fill, stroke]) = &o.lines else { continue };
            // Under a mask: the spans the mask does not show stay as they are, and only the
            // rest goes behind the artwork. Each mask in the chain takes its share out.
            let mut outside: Vec<Rect> = Vec::new();
            if let Some(c) = o.clip {
                let Some(chain) = dl.and_then(|dl| Self::mask_chain(dl, masks, to_px, c, built)) else { continue };
                for id in chain {
                    let Some(Some(shapes)) = masks.get(&id) else { continue };
                    let mut hidden = spans.clone();
                    for (lines, rule) in shapes {
                        subtract_occlusion_spans(&mut hidden, lines, *rule, clip, batch, *gap);
                    }
                    subtract_spans(spans, &hidden);
                    outside.append(&mut hidden);
                }
            }
            if !fill.is_empty() {
                subtract_occlusion_spans(spans, fill, item.fill_rule, clip, batch, *gap);
            }
            if !stroke.is_empty() {
                subtract_occlusion_spans(spans, stroke, FillRule::NonZero, clip, batch, *gap);
            }
            spans.append(&mut outside);
        }
    }
}

/// Hides selection stipple behind the opaque artwork in `above` (see [`Occluders`]).
#[cfg(test)]
fn exclude_overlying_artwork(fills: &mut Vec<Rect>, above: &[anicraft_engine::doc::DisplayItem], to_px: &Affine, clip: Rect, gap: f32) {
    Occluders::new(above, to_px, clip, gap).exclude(fills, 0);
}

/// Remove areas covered by `occluders` from a collection of rectangles.
/// Each overlapping rectangle may produce up to four smaller rectangles.
///
/// Both lists are rows of runs, thousands of each for a long brush stroke, so a span is only
/// compared with the occluders in its own rows: they are looked up by their top edge. Comparing
/// every span with every occluder took seconds a frame on such a stroke (#519).
fn subtract_spans(spans: &mut Vec<Rect>, occluders: &[Rect]) {
    let mut remaining = Vec::new();
    let mut pieces = Vec::new();
    let mut next = Vec::new();
    // The occluders by top edge (their order among equals kept), and the tallest of them: one
    // that reaches down into a span starts less than that above the span's top.
    let mut by_top: Vec<usize> = (0..occluders.len()).collect();
    let top_of = |i: usize| occluders.get(i).map_or(f32::INFINITY, |o| o.top());
    by_top.sort_by(|&a, &b| top_of(a).total_cmp(&top_of(b)));
    let tallest = occluders.iter().fold(0.0f32, |h, o| h.max(o.height()));
    let mut rows: Vec<usize> = Vec::new();

    for span in spans.drain(..) {
        pieces.clear();
        pieces.push(span);
        let from = by_top.partition_point(|&i| top_of(i) <= span.top() - tallest);
        let to = by_top.partition_point(|&i| top_of(i) < span.bottom());
        rows.clear();
        rows.extend(by_top.get(from..to).unwrap_or(&[]));
        // In the order they were given, so the pieces come out as they always did.
        rows.sort_unstable();

        for &occluder in rows.iter().filter_map(|&i| occluders.get(i)) {
            // Skip occluders that cannot touch the original span.
            let overlap = span.intersect(occluder);
            if overlap.width() <= 0.0 || overlap.height() <= 0.0 {
                continue;
            }

            next.clear();

            for piece in pieces.drain(..) {
                let overlap = piece.intersect(occluder);

                if overlap.width() <= 0.0 || overlap.height() <= 0.0 {
                    next.push(piece);
                    continue;
                }

                let rect = |left, top, right, bottom| {
                    Rect::from_min_max(
                        pos2(left, top),
                        pos2(right, bottom),
                    )
                };

                // Area above the overlap.
                if piece.top() < overlap.top() {
                    next.push(rect(
                        piece.left(), piece.top(),
                        piece.right(), overlap.top(),
                    ));
                }

                // Area below the overlap.
                if overlap.bottom() < piece.bottom() {
                    next.push(rect(
                        piece.left(), overlap.bottom(),
                        piece.right(), piece.bottom(),
                    ));
                }

                // Area to the left, within the overlap's vertical range.
                if piece.left() < overlap.left() {
                    next.push(rect(
                        piece.left(), overlap.top(),
                        overlap.left(), overlap.bottom(),
                    ));
                }

                // Area to the right, within the overlap's vertical range.
                if overlap.right() < piece.right() {
                    next.push(rect(
                        overlap.right(), overlap.top(),
                        piece.right(), overlap.bottom(),
                    ));
                }
            }

            std::mem::swap(&mut pieces, &mut next);

            if pieces.is_empty() {
                break;
            }
        }

        remaining.append(&mut pieces);
    }

    *spans = remaining;
}


#[cfg(test)]
mod pattern_tests {
    use super::*;
    use anicraft_engine::geom::{FillRule, Path};

    fn gradient_pattern_mesh(mesh: &mut egui::Mesh, spans: &[Rect], gradient: &SelectionGradient, gap: f32) {
        super::gradient_pattern_mesh(mesh, spans, gradient, gap, &mut GradientMeshBudget::default());
    }

    fn area(spans: &[Rect]) -> f32 {
        spans.iter().map(|r| r.area()).sum()
    }

    /// #204: a shape far bigger than the view (zoomed in) is shaded all the way down, not just its
    /// top rows, and costs one span per row rather than one quad per dot.
    #[test]
    fn a_zoomed_in_shape_is_shaded_to_the_bottom_of_the_view() {
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(3840.0, 2160.0));
        let mut spans = Vec::new();
        let big = Path::rect(-5000.0, -4000.0, 20000.0, 15000.0);
        pattern_spans(&big.flatten(&Affine::IDENTITY, 0.5), FillRule::NonZero, clip, &mut spans, GAP);
        let bottom = spans.iter().fold(0.0f32, |m, r| m.max(r.max.y));
        assert_eq!(bottom, clip.bottom(), "the pattern reaches the bottom of the view");
        assert!((area(&spans) - clip.area()).abs() < 1.0, "the whole view is covered: {} of {}", area(&spans), clip.area());
        assert_eq!(spans.len(), (clip.height() / GAP) as usize + 1, "one span per row of dots");
        // A dot-by-dot renderer would exceed MAX_DOTS on this large view.
        // In the staggered pattern, only half the GAP-sized cells contain dots.
        // Using spans instead ensures the selection reaches the bottom of the view.
        let estimated_dots = clip.area() / (2.0 * GAP * GAP);
        assert!(
            estimated_dots > MAX_DOTS as f32,
            "a dot-by-dot renderer would exceed its budget: {estimated_dots} dots"
        );
    }

    /// Holes stay unshaded (even-odd and non-zero), and the spans follow the outline.
    #[test]
    fn spans_follow_the_fill_rule_and_the_outline() {
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 400.0));
        let mut ring = Path::rect(0.0, 0.0, 300.0, 300.0);
        ring.cmds.extend(Path::rect(100.0, 100.0, 100.0, 100.0).cmds);
        for rule in [FillRule::EvenOdd, FillRule::NonZero] {
            let mut spans = Vec::new();
            pattern_spans(&ring.flatten(&Affine::IDENTITY, 0.5), rule, clip, &mut spans, GAP);
            let in_hole = spans.iter().any(|r| r.contains(pos2(150.0, 150.0)));
            assert_eq!(in_hole, rule == FillRule::NonZero, "{rule:?}: both squares wind the same way");
            assert!(spans.iter().all(|r| r.min.x >= 0.0 && r.max.x <= 300.0 && r.max.y <= 301.5));
            assert!(spans.iter().any(|r| r.contains(pos2(50.0, 150.0))));
        }
    }

    fn item(path: Path, fill: bool, stroke: Option<f32>) -> anicraft_engine::doc::DisplayItem {
        use anicraft_engine::doc::{ColorTransform, DisplayItem, ElementId, LayerId, Paint, Rgba, Stroke};
        DisplayItem {
            joins: false,
            path: std::sync::Arc::new(path),
            transform: Affine::IDENTITY,
            fill: fill.then_some(Paint::Solid(Rgba::new(1.0, 0.0, 0.0, 1.0))),
            stroke: stroke.map(|w| Stroke::new(Rgba::new(0.0, 0.0, 0.0, 1.0), w)),
            fill_rule: FillRule::NonZero,
            color: ColorTransform::IDENTITY,
            layer: LayerId(0),
            element: ElementId(0),
            outline: None,
            clip: None,
            masks: None,
            guide: false,
            group: None,
            image: None,
            smooth: true,
            warp: None,
        }
    }

    /// #519: occluders are looked up by row instead of each being tried against every span.
    /// What is left is the same as trying them all: every point of a span is kept exactly when
    /// no occluder covers it, whatever the occluders' heights and order.
    #[test]
    fn spans_lose_exactly_what_the_occluders_in_their_rows_cover() {
        // A fixed scatter: rows of runs, and occluders one row to many rows tall, unsorted.
        let n = |i: u32, k: u32, m: u32| (i.wrapping_mul(2_654_435_761).wrapping_add(k.wrapping_mul(40_503)) >> 7) % m;
        let spans: Vec<Rect> = (0..300).map(|i| Rect::from_min_size(pos2(n(i, 1, 180) as f32, (n(i, 2, 50) * 4) as f32), vec2(4.0 + n(i, 3, 40) as f32, 4.0))).collect();
        let occluders: Vec<Rect> = (0..400).map(|i| Rect::from_min_size(pos2(n(i, 4, 190) as f32 + 0.5, n(i, 5, 200) as f32 + 0.25), vec2(1.0 + n(i, 6, 25) as f32, if i % 7 == 0 { 30.0 } else { 1.0 }))).collect();
        let mut left = spans.clone();
        subtract_spans(&mut left, &occluders);
        let inside = |rects: &[Rect], p: Pos2| rects.iter().any(|r| r.contains(p));
        let mut kept = 0;
        for y in 0..420 {
            for x in 0..460 {
                let p = pos2(x as f32 * 0.5 + 0.13, y as f32 * 0.5 + 0.11);
                let want = inside(&spans, p) && !inside(&occluders, p);
                assert_eq!(inside(&left, p), want, "at {p:?}");
                kept += usize::from(want);
            }
        }
        assert!(kept > 1000, "the scatter leaves something to compare: {kept}");
        // Nothing to take away leaves the spans as they were.
        let mut same = spans.clone();
        subtract_spans(&mut same, &[]);
        assert_eq!(same, spans);
    }

    /// A thin opaque foreground shape must hide the selection
    /// backing of artwork behind it, even between stipple rows.
    #[test]
    fn thin_foreground_occludes_selected_backing() {
        let clip = Rect::from_min_max(
            pos2(0.0, 0.0),
            pos2(100.0, 100.0),
        );

        // A selected stroke has a backing span spanning y=46..50.
        let mut selected = vec![Rect::from_min_max(
            pos2(40.0, 46.0),
            pos2(60.0, 50.0),
        )];

        // The foreground rectangle is only one pixel high,
        // positioned between the sampling rows at y=48 and y=52.
        let above = vec![item(
            Path::rect(0.0, 49.0, 100.0, 1.0),
            true,
            None,
        )];

        exclude_overlying_artwork(
            &mut selected,
            &above,
            &Affine::IDENTITY,
            clip,
            GAP,
        );

        assert!(
            !selected.iter().any(|r| r.contains(pos2(50.0, 49.5))),
            "the opaque foreground must hide the selected stroke backing"
        );
    }

    /// Foreground artwork must continue hiding selected artwork
    /// even after earlier occluders exhaust MAX_SPANS.
    #[test]
    fn late_foreground_occluders_are_not_dropped_at_span_limit() {
        let clip = Rect::from_min_max(
            pos2(0.0, 0.0),
            pos2(100.0, 2160.0),
        );

        // A small selected area near the bottom of the view.
        let mut selected = vec![Rect::from_min_max(
            pos2(45.0, 1800.0),
            pos2(55.0, 1810.0),
        )];

        // Each full-height rectangle generates 2160
        // one-pixel occlusion spans. The first 185 consume
        // 399,600 of the 400,000-span allowance.
        //
        // They do not overlap the selected area.
        let mut above: Vec<_> = (0..185)
            .map(|_| {
                item(
                    Path::rect(0.0, 0.0, 10.0, 2160.0),
                    true,
                    None,
                )
            })
            .collect();

        // This final foreground rectangle DOES overlap the
        // selection, but its lower rows currently get dropped.
        above.push(item(
            Path::rect(40.0, 0.0, 20.0, 2160.0),
            true,
            None,
        ));

        exclude_overlying_artwork(
            &mut selected,
            &above,
            &Affine::IDENTITY,
            clip,
            GAP,
        );

        assert!(
            !selected.iter().any(|r| r.contains(pos2(50.0, 1805.0))),
            "foreground coverage was dropped after MAX_SPANS"
        );
    }

    /// The solid backing must follow the selected stroke outline
    /// without the overhang introduced by four-pixel stipple rows.
    #[test]
    fn selected_stroke_backing_does_not_overhang() {
        let clip = Rect::from_min_max(
            pos2(0.0, 0.0),
            pos2(200.0, 200.0),
        );

        let shape = item(
            Path::rect(40.0, 102.0, 100.0, 40.0),
            false,
            Some(4.0),
        );

        let backing = selected_stroke_backing_spans(
            &shape,
            &Affine::IDENTITY,
            clip,
            GAP,
        );

        assert!(
            backing.iter().any(|r| r.contains(pos2(90.0, 101.0))),
            "backing should cover the stroke interior"
        );

        assert!(
            !backing.iter().any(|r| r.contains(pos2(90.0, 99.0))),
            "backing extends above the stroke outline"
        );
    }

    /// Wide and thin strokes both use textured spans.
    /// Selection geometry is clipped to the visible area.
    #[test]
    fn strokes_are_shaded_wide_and_thin_as_spans() {
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 400.0));
        let square = || Path::rect(100.0, 100.0, 200.0, 200.0);
        let (mut spans, mut dots, mut budget) = (Vec::new(), egui::Mesh::default(), MAX_DOTS);
        let mut fills = Vec::new();
        selection_pattern(
            &mut fills,
            &mut spans,
            &mut dots,
            &item(square(), false, Some(20.0)),
            &Affine::IDENTITY,
            clip,
            &mut budget,
            GAP,
        );
        assert!(spans.iter().any(|r| r.min.x < 100.0) && !spans.iter().any(|r| r.contains(pos2(200.0, 200.0))), "the outline only, its outer half included");
        assert!(dots.vertices.is_empty());

        spans.clear();

        let mut fills = Vec::new();
        selection_pattern(
            &mut fills,
            &mut spans,
            &mut dots,
            &item(square(), true, Some(0.5)),
            &Affine::IDENTITY,
            clip,
            &mut budget,
            GAP,
        );

        assert!(
            fills.iter().any(|r| r.contains(pos2(200.0, 200.0))),
            "the fill"
        );

        assert!(
            !spans.is_empty(),
            "hairline selection should produce stroke spans"
        );

        assert!(
            dots.vertices.is_empty(),
            "hairlines should use the textured stroke renderer"
        );

        // Wholly off the view: nothing.
        let (mut fills, mut spans, mut dots) = (
            Vec::new(),
            Vec::new(),
            egui::Mesh::default(),
        );

        selection_pattern(
            &mut fills,
            &mut spans,
            &mut dots,
            &item(Path::rect(900.0, 900.0, 50.0, 50.0), true, Some(0.5)),
            &Affine::IDENTITY,
            clip,
            &mut budget,
            GAP,
        );

        assert!(fills.is_empty() && spans.is_empty() && dots.vertices.is_empty());
        // The pattern mesh maps each span to the repeating tile.
        let mut mesh = egui::Mesh::default();
        pattern_mesh(&mut mesh, &[Rect::from_min_max(
            pos2(-GAP * 0.5, -GAP * 0.5),
            pos2(GAP * 1.5, GAP * 0.5),
        )], Color32::WHITE, GAP);
        assert_eq!(mesh.vertices.first().map(|v| v.uv), Some(pos2(0.0, 0.0)));
        assert_eq!(mesh.vertices.last().map(|v| v.uv), Some(pos2(1.0, 0.5)));
    }

    /// Hairline selection uses the inverse stroke RGB in its textured spans.
    #[test]
    fn hairline_strokes_use_inverted_stroke_colour() {
        use anicraft_engine::doc::Rgba;

        let mut shape = item(
            Path::rect(100.0, 100.0, 200.0, 200.0),
            false,
            Some(0.5),
        );

        // Blue artwork should have orange selection dots.
        shape.stroke.as_mut().unwrap().color =
            Rgba::new(0.0, 102.0 / 255.0, 1.0, 1.0);

        let clip = Rect::from_min_max(
            pos2(0.0, 0.0),
            pos2(400.0, 400.0),
        );
        let gap = dot_gap_points(2.0);

        let (mut fills, mut strokes, mut dots, mut budget) = (
            Vec::new(),
            Vec::new(),
            egui::Mesh::default(),
            MAX_DOTS,
        );

        selection_pattern(
            &mut fills,
            &mut strokes,
            &mut dots,
            &shape,
            &Affine::IDENTITY,
            clip,
            &mut budget,
            gap,
        );

        assert!(fills.is_empty());
        assert!(!strokes.is_empty(), "hairline must produce stroke spans");
        assert!(dots.vertices.is_empty(), "hairline uses textured spans, not individual dots");

        let expected = crate::theme::artwork_rgb(255, 153, 0);
        let colour = selection_colours(&shape).1;

        assert_eq!(colour, expected);

        // Check the actual stipple mesh receives the orange tint.
        let mut pattern = egui::Mesh::default();
        pattern_mesh(&mut pattern, &strokes, colour, gap);

        assert!(!pattern.vertices.is_empty());
        assert!(
            pattern.vertices.iter().all(|v| v.color == expected),
            "every blue hairline stipple should be orange"
        );

        // The solid backing retains the original blue.
        assert_eq!(
            selection_backing_colour(&shape),
            crate::theme::artwork_rgb(0, 102, 255),
        );
    }

    #[test]
    fn black_and_white_hairlines_use_opposite_dot_colours() {
        use anicraft_engine::doc::Rgba;

        let cases = [
            (Rgba::new(0.0, 0.0, 0.0, 1.0), Color32::WHITE, Color32::BLACK),
            (Rgba::new(1.0, 1.0, 1.0, 1.0), Color32::BLACK, Color32::WHITE),
        ];

        for (stroke_rgb, expected_dots, expected_backing) in cases {
            let mut shape = item(
                Path::rect(100.0, 100.0, 200.0, 200.0),
                false,
                Some(0.5),
            );

            shape.stroke.as_mut().unwrap().color = stroke_rgb;

            let (mut fills, mut strokes, mut dots, mut budget) = (
                Vec::new(),
                Vec::new(),
                egui::Mesh::default(),
                MAX_DOTS,
            );

            let gap = dot_gap_points(2.0);

            selection_pattern(
                &mut fills,
                &mut strokes,
                &mut dots,
                &shape,
                &Affine::IDENTITY,
                Rect::from_min_max(
                    pos2(0.0, 0.0),
                    pos2(400.0, 400.0),
                ),
                &mut budget,
                gap,
            );

            assert!(fills.is_empty());
            assert!(!strokes.is_empty());
            assert!(dots.vertices.is_empty());

            let dot_colour = selection_colours(&shape).1;

            assert_eq!(dot_colour, expected_dots);
            assert_eq!(selection_backing_colour(&shape), expected_backing);

            let mut pattern = egui::Mesh::default();
            pattern_mesh(&mut pattern, &strokes, dot_colour, gap);

            assert!(!pattern.vertices.is_empty());
            assert!(
                pattern.vertices.iter().all(|v| v.color == expected_dots),
                "hairline stipple should use inverse stroke colour"
            );
        }
    }

    /// The whole window, headless, with a big selected raw shape zoomed in (`--open selectzoom`):
    /// the pattern is drawn with its texture, made once for the theme's colour.
    #[test]
    fn a_selected_raw_shape_draws_its_pattern_in_the_window() {
        let ctx = egui::Context::default();
        let session = anicraft_engine::Session::new(anicraft_engine::doc::sample::demo());
        let mut app = App::with_context(&ctx, session, Some(std::path::PathBuf::from("unused.png")));
        app.open_panel(Some("selectzoom"));
        assert!(!app.s.selection.is_empty() && app.view.zoom == 4.0);
        let input = || egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), ..Default::default() };
        for _ in 0..2 {
            let mut out = ctx.run_ui(input(), |ui| app.frame(ui));
            out.textures_delta.clear();
        }
        let first = app.stage_cache.pattern.as_ref().map(|(c, t)| (*c, t.id()));
        assert_eq!(first.map(|f| f.0), Some(T.selection));
        let mut out = ctx.run_ui(input(), |ui| app.frame(ui));
        out.textures_delta.clear();
        assert_eq!(app.stage_cache.pattern.as_ref().map(|(c, t)| (*c, t.id())), first, "made once");
    }

    /// Match Animate's inverted colours, except where inversion has poor contrast.
    #[test]
    fn selection_dot_colour_matches_animate_with_a_midgrey_fallback() {
        let colour = |r, g, b| selection_dot_colour(crate::theme::artwork_rgb(r, g, b));

        // Adobe Animate's observed RGB inversion.
        assert_eq!(colour(0, 0, 0), Color32::WHITE);
        assert_eq!(colour(255, 255, 255), Color32::BLACK);
        assert_eq!(colour(255, 0, 0), crate::theme::artwork_rgb(0, 255, 255));
        assert_eq!(colour(0, 102, 255), crate::theme::artwork_rgb(255, 153, 0));

        // Our improvement: mid-grey should remain visibly selected.
        assert_eq!(colour(128, 128, 128), Color32::BLACK);
        assert_eq!(colour(112, 112, 112), Color32::WHITE);
        assert_eq!(colour(144, 144, 144), Color32::BLACK);

        // A saturated blue may have a low luminance contrast with its
        // inverse, but its complementary orange is still clearly visible.
        assert_eq!(
            colour(61, 139, 253),
            crate::theme::artwork_rgb(194, 116, 2),
        );

        // Near-neutral colours should continue using the contrast fallback.
        assert_eq!(
            colour(128, 128, 128),
            Color32::BLACK,
        );
    }


    /// Animate's selection dots form a staggered pattern rather than a checkerboard.
    #[test]
    fn selection_pattern_uses_staggered_two_pixel_dots() {
        let img = pattern_image(Color32::BLUE);
        let size = img.size[0];

        let at = |pt: (f32, f32)| {
            let u = ((pt.0 + GAP * 0.5) / (2.0 * GAP)).rem_euclid(1.0);
            let v = ((pt.1 + GAP * 0.5) / (2.0 * GAP)).rem_euclid(1.0);
            img.pixels[(v * size as f32) as usize * size
                + (u * size as f32) as usize]
        };

        // Dots repeat diagonally, every four screen points.
        assert_eq!(at((0.0, 0.0)), Color32::BLUE);
        assert_eq!(at((4.0, 4.0)), Color32::BLUE);

        // The other two positions in the 8x8 tile are empty.
        assert_eq!(at((4.0, 0.0)), Color32::TRANSPARENT);
        assert_eq!(at((0.0, 4.0)), Color32::TRANSPARENT);

        // A dot occupies two screen points, not the full cell.
        assert_eq!(at((2.0, 0.0)), Color32::TRANSPARENT);
    }

    /// The same white-dot texture can be tinted for different artwork colours.
    #[test]
    fn pattern_mesh_accepts_a_dot_colour() {
        let mut mesh = egui::Mesh::default();
        let blue = crate::theme::artwork_rgb(0, 102, 255);
        let expected = selection_dot_colour(blue);

        pattern_mesh(
            &mut mesh,
            &[Rect::from_min_max(pos2(0.0, 0.0), pos2(8.0, 8.0))],
            expected,
            GAP,
        );

        assert_eq!(mesh.vertices.len(), 4);
        assert!(mesh.vertices.iter().all(|v| v.color == expected));
    }

    #[test]
    fn fill_and_stroke_have_separate_pattern_spans() {
        let clip = Rect::from_min_max(
            pos2(0.0, 0.0),
            pos2(400.0, 400.0),
        );

        let shape = item(
            Path::rect(100.0, 100.0, 200.0, 200.0),
            true,
            Some(20.0),
        );

        let (mut fills, mut strokes, mut dots, mut budget) = (
            Vec::new(),
            Vec::new(),
            egui::Mesh::default(),
            MAX_DOTS,
        );

        selection_pattern(
            &mut fills,
            &mut strokes,
            &mut dots,
            &shape,
            &Affine::IDENTITY,
            clip,
            &mut budget,
            GAP,
        );

        assert!(
            fills.iter().any(|r| r.contains(pos2(200.0, 200.0))),
            "fill covers the centre"
        );

        assert!(
            strokes.iter().any(|r| r.min.x < 100.0),
            "stroke extends outside the fill boundary"
        );

        assert!(
            !strokes.iter().any(|r| r.contains(pos2(200.0, 200.0))),
            "stroke pattern does not cover the fill's centre"
        );
    }

    #[test]
    fn solid_fills_and_strokes_get_independent_selection_colours() {
        use anicraft_engine::doc::{ColorTransform, Paint, Rgba};

        let mut shape = item(
            Path::rect(100.0, 100.0, 200.0, 200.0),
            true,
            Some(20.0),
        );

        // 25%-opaque blue fill, black stroke.
        shape.fill = Some(Paint::Solid(Rgba::new(
            0.0, 102.0 / 255.0, 1.0, 0.25,
        )));

        let (fill, stroke) = selection_colours(&shape);
        assert_eq!(fill, crate::theme::artwork_rgb(255, 153, 0));
        assert_eq!(stroke, Color32::WHITE);

        // A different fill must get a different dot colour.
        shape.fill = Some(Paint::Solid(Rgba::new(1.0, 0.0, 0.0, 1.0)));
        assert_eq!(
            selection_colours(&shape).0,
            crate::theme::artwork_rgb(0, 255, 255),
        );

        // Instance colour effects must also affect the dot colour.
        shape.color = ColorTransform::tint(
            Rgba::new(1.0, 0.0, 0.0, 1.0),
            1.0,
        );
        assert_eq!(
            selection_colours(&shape).1,
            crate::theme::artwork_rgb(0, 255, 255),
        );
    }

    #[test]
    fn gradient_selection_dots_follow_local_colours() {
        use anicraft_engine::doc::{GradientStop, Paint, Rgba};

        let mut shape = item(
            Path::rect(0.0, 0.0, 100.0, 100.0),
            true,
            None,
        );

        // The gradient runs from black at x=20 to white at x=80.
        shape.fill = Some(Paint::linear(
            Vec2::new(20.0, 50.0),
            Vec2::new(80.0, 50.0),
            vec![
                GradientStop {
                    offset: 0.0,
                    color: Rgba::BLACK,
                },
                GradientStop {
                    offset: 1.0,
                    color: Rgba::WHITE,
                },
            ],
        ));

        let gradient = SelectionGradient::new(
            &shape,
            &Affine::IDENTITY,
        )
        .expect("a linear gradient should have a sampler");

        // Outside the gradient endpoints, Pad retains the end colours.
        assert_eq!(
            gradient.colour_at(pos2(10.0, 50.0)),
            Color32::WHITE,
            "black artwork should have white selection dots",
        );

        assert_eq!(
            gradient.colour_at(pos2(90.0, 50.0)),
            Color32::BLACK,
            "white artwork should have black selection dots",
        );
    }

    #[test]
    fn gradient_pattern_mesh_varies_dot_colours_across_fill() {
        use anicraft_engine::doc::{GradientStop, Paint, Rgba};

        let mut shape = item(
            Path::rect(0.0, 0.0, 100.0, 20.0),
            true,
            None,
        );

        shape.fill = Some(Paint::linear(
            Vec2::new(20.0, 10.0),
            Vec2::new(80.0, 10.0),
            vec![
                GradientStop {
                    offset: 0.0,
                    color: Rgba::BLACK,
                },
                GradientStop {
                    offset: 1.0,
                    color: Rgba::WHITE,
                },
            ],
        ));

        let gradient = SelectionGradient::new(
            &shape,
            &Affine::IDENTITY,
        )
        .expect("linear gradient should have a sampler");

        let spans = [
            Rect::from_min_max(
                pos2(0.0, 0.0),
                pos2(100.0, GAP),
            ),
        ];

        let mut mesh = egui::Mesh::default();

        gradient_pattern_mesh(
            &mut mesh,
            &spans,
            &gradient,
            GAP,
        );

        assert!(!mesh.vertices.is_empty());

        assert!(
            mesh.vertices.iter().any(|v|
                v.pos.x < 20.0 && v.color == Color32::WHITE
            ),
            "the black end should have white dots",
        );

        assert!(
            mesh.vertices.iter().any(|v|
                v.pos.x > 80.0 && v.color == Color32::BLACK
            ),
            "the white end should have black dots",
        );
    }

    /// A small radial-gradient centre must affect the
    /// actual stipple mesh, not just the gradient sampler.
    #[test]
    fn small_radial_gradient_centre_is_preserved_in_mesh() {
        use anicraft_engine::doc::{GradientStop, Paint, Rgba};
        use anicraft_engine::geom::Vec2;

        let mut shape = item(
            Path::rect(0.0, 98.0, 64.0, 4.0),
            true,
            None,
        );

        // Black centre, white outside an 8-point radius.
        shape.fill = Some(Paint::radial(
            Vec2::new(32.5, 100.5),
            8.0,
            vec![
                GradientStop {
                    offset: 0.0,
                    color: Rgba::BLACK,
                },
                GradientStop {
                    offset: 1.0,
                    color: Rgba::WHITE,
                },
            ],
        ));

        let gradient = SelectionGradient::new(
            &shape,
            &Affine::IDENTITY,
        )
        .expect("radial gradient should have a sampler");

        // First prove that the sampler sees the black centre.
        let centre = gradient.colour_at(pos2(32.0, 100.0));
        assert!(
            centre.r() > 200,
            "the black centre should produce light selection dots"
        );

        // Now test the generated mesh itself.
        let span = Rect::from_min_max(
            pos2(0.0, 98.0),
            pos2(64.0, 102.0),
        );

        let mut mesh = egui::Mesh::default();

        gradient_pattern_mesh(
            &mut mesh,
            &[span],
            &gradient,
            GAP,
        );

        assert!(
            mesh.vertices.iter().any(|v| {
                (v.pos.x - 32.5).abs() <= GAP
                    && v.color.r() > 150
            }),
            "the mesh missed the small radial centre"
        );
    }

    // Read the colour of the triangle covering a lit pixel in the pattern texture.
    fn mesh_red_at(mesh: &egui::Mesh, p: Pos2) -> u8 {
        for indices in mesh.indices.as_chunks::<3>().0 {
            let a = mesh.vertices[indices[0] as usize];
            let b = mesh.vertices[indices[1] as usize];
            let c = mesh.vertices[indices[2] as usize];
            let cross = |u: egui::Vec2, v: egui::Vec2| u.x * v.y - u.y * v.x;
            let area = cross(b.pos - a.pos, c.pos - a.pos);
            let wb = cross(p - a.pos, c.pos - a.pos) / area;
            let wc = cross(b.pos - a.pos, p - a.pos) / area;
            let wa = 1.0 - wb - wc;
            if [wa, wb, wc].iter().all(|w| *w >= -1e-5) {
                return (wa * f32::from(a.color.r()) + wb * f32::from(b.color.r())
                    + wc * f32::from(c.color.r())).round() as u8;
            }
        }
        panic!("no gradient mesh at {p:?}");
    }

    #[test]
    fn gradient_mesh_matches_artwork_when_a_band_falls_between_lookup_entries() {
        use anicraft_engine::doc::{GradientStop, Paint, Rgba};

        let mut shape = item(Path::rect(0.0, -1.0, 32.0, 2.0), true, None);
        shape.fill = Some(Paint::linear(
            Vec2::new(-1003.75, 0.0),
            Vec2::new(1044.25, 0.0),
            vec![
                GradientStop { offset: 0.49975, color: Rgba::WHITE },
                GradientStop { offset: 0.5, color: Rgba::new(0.0, 0.0, 0.0, 0.0) },
                GradientStop { offset: 0.50025, color: Rgba::WHITE },
            ],
        ));

        let gradient = SelectionGradient::new(&shape, &Affine::IDENTITY).expect("linear gradient");
        let gap = dot_gap_points(2.0);
        let span = Rect::from_min_max(pos2(0.0, -1.0), pos2(32.0, 1.0));
        let mut mesh = egui::Mesh::default();
        gradient_pattern_mesh(&mut mesh, &[span], &gradient, gap);

        // Neither of the lookup entries around 0.5 sees the black band.
        assert_eq!(mesh_red_at(&mesh, pos2(20.25, 0.25)), 0);
        assert_eq!(mesh_red_at(&mesh, pos2(19.75, 0.25)), 0);
        assert_eq!(mesh_red_at(&mesh, pos2(24.25, 0.25)), 0);
    }

    #[test]
    fn gradient_mesh_preserves_a_visible_one_pixel_band() {
        use anicraft_engine::doc::{GradientStop, Paint, Rgba};

        let center = 128.0 / 255.0;
        let start = 20.25 - center * 128.0;
        let mut shape = item(Path::rect(0.0, -1.0, 32.0, 2.0), true, None);
        shape.fill = Some(Paint::linear(
            Vec2::new(start, 0.0), Vec2::new(start + 128.0, 0.0),
            vec![
                GradientStop { offset: center - 0.002, color: Rgba::WHITE },
                GradientStop { offset: center, color: Rgba::new(0.0, 0.0, 0.0, 0.0) },
                GradientStop { offset: center + 0.002, color: Rgba::WHITE },
            ],
        ));
        let gradient = SelectionGradient::new(&shape, &Affine::IDENTITY).expect("linear gradient");
        let span = Rect::from_min_max(pos2(0.0, -1.0), pos2(32.0, 1.0));
        let mut mesh = egui::Mesh::default();
        gradient_pattern_mesh(&mut mesh, &[span], &gradient, dot_gap_points(2.0));

        assert!(mesh_red_at(&mesh, pos2(20.25, 0.25)) >= 252);
        assert!(mesh_red_at(&mesh, pos2(19.75, 0.25)) <= 3);
    }

    #[test]
    fn gradient_mesh_preserves_the_focus_of_a_rotated_elliptical_fill() {
        use anicraft_engine::doc::{GradientStop, Paint, Rgba};

        let mut shape = item(Path::rect(-32.0, -32.0, 64.0, 64.0), true, None);
        let mut paint = Paint::radial(
            Vec2::ZERO,
            8.0,
            vec![
                GradientStop { offset: 0.0, color: Rgba::BLACK },
                GradientStop { offset: 1.0, color: Rgba::WHITE },
            ],
        );
        if let Paint::Radial { focal, matrix, .. } = &mut paint {
            *focal = 0.75;
            *matrix = Affine::scale(0.5, 2.0);
        }
        shape.fill = Some(paint);
        let to_screen = Affine::translate(24.5, 21.5)
            .mul(&Affine::rotate(std::f32::consts::FRAC_PI_2));
        let gradient = SelectionGradient::new(&shape, &to_screen).expect("elliptical gradient");
        let span = Rect::from_min_max(pos2(0.0, 22.0), pos2(64.0, 26.0));
        let mut mesh = egui::Mesh::default();
        gradient_pattern_mesh(&mut mesh, &[span], &gradient, GAP);

        // Rotation puts the focus three pixels down from the ellipse centre.
        assert!(mesh_red_at(&mesh, pos2(24.5, 24.5)) >= 252);
        // One pixel up is 1/7 of the way from the focus to the far edge.
        assert!(mesh_red_at(&mesh, pos2(24.5, 23.5)).abs_diff(219) <= 3);
        assert!(mesh_red_at(&mesh, pos2(48.5, 24.5)) <= 3);
    }

    /// Gradients use smooth RGB inversion, even at middle grey.
    /// Applying the solid-colour contrast fallback here creates
    /// abrupt bands and triangular interpolation artifacts.
    #[test]
    fn grey_gradients_use_pure_rgb_inversion() {
        use anicraft_engine::doc::{GradientStop, Paint, Rgba};

        let mut shape = item(
            Path::rect(0.0, 0.0, 100.0, 20.0),
            true,
            None,
        );

        let grey = Rgba::new(
            128.0 / 255.0,
            128.0 / 255.0,
            128.0 / 255.0,
            0.4,
        );

        shape.fill = Some(Paint::linear(
            Vec2::new(0.0, 10.0),
            Vec2::new(100.0, 10.0),
            vec![
                GradientStop { offset: 0.0, color: grey },
                GradientStop { offset: 1.0, color: grey },
            ],
        ));

        let gradient = SelectionGradient::new(
            &shape,
            &Affine::IDENTITY,
        )
        .expect("gradient sampler");

        let expected = crate::theme::artwork_rgb(127, 127, 127);

        assert_eq!(
            gradient.colour_at(pos2(50.0, 10.0)),
            expected,
            "middle-grey gradients should use pure inversion",
        );

        let mut mesh = egui::Mesh::default();

        gradient_pattern_mesh(
            &mut mesh,
            &[Rect::from_min_max(
                pos2(0.0, 0.0),
                pos2(100.0, GAP),
            )],
            &gradient,
            GAP,
        );

        assert!(!mesh.vertices.is_empty());
        assert!(
            mesh.vertices.iter().all(|v| v.color == expected),
            "gradient mesh must not introduce the contrast fallback",
        );
    }

    #[test]
    fn radial_gradient_selection_dots_follow_distance_from_centre() {
        use anicraft_engine::doc::{GradientStop, Paint, Rgba};

        let mut shape = item(
            Path::rect(0.0, 0.0, 120.0, 120.0),
            true,
            None,
        );

        shape.fill = Some(Paint::radial(
            Vec2::new(50.5, 50.5),
            30.0,
            vec![
                GradientStop {
                    offset: 0.0,
                    color: Rgba::BLACK,
                },
                GradientStop {
                    offset: 1.0,
                    color: Rgba::WHITE,
                },
            ],
        ));

        let gradient = SelectionGradient::new(
            &shape,
            &Affine::IDENTITY,
        )
        .expect("radial gradient should have a sampler");

        assert_eq!(
            gradient.colour_at(pos2(50.5, 50.5)),
            Color32::WHITE,
            "black centre should have white dots",
        );

        assert_eq!(
            gradient.colour_at(pos2(90.0, 50.0)),
            Color32::BLACK,
            "outside the white edge should have black dots",
        );

        let middle = gradient.colour_at(pos2(65.5, 50.5));

        for channel in [middle.r(), middle.g(), middle.b()] {
            assert!(
                channel.abs_diff(128) <= 3,
                "midpoint should use pure RGB inversion: {middle:?}",
            );
        }
    }


    #[test]
    fn rotated_elliptical_radial_selection_follows_gradient_axes() {
        use anicraft_engine::doc::{GradientStop, Paint, Rgba};

        let mut shape = item(
            Path::rect(-50.0, -50.0, 100.0, 100.0),
            true,
            None,
        );

        let mut paint = Paint::radial(
            Vec2::ZERO,
            20.0,
            vec![
                GradientStop {
                    offset: 0.0,
                    color: Rgba::BLACK,
                },
                GradientStop {
                    offset: 1.0,
                    color: Rgba::WHITE,
                },
            ],
        );

        // An ellipse twice as wide as it is tall.
        if let Paint::Radial { matrix, .. } = &mut paint {
            *matrix = Affine::scale(2.0, 1.0);
        }
        shape.fill = Some(paint);

        // Rotate the ellipse 90 degrees and place its centre
        // at screen pixel centre (150.5, 150.5).
        let to_screen = Affine::translate(150.5, 150.5)
            .mul(&Affine::rotate(std::f32::consts::FRAC_PI_2));

        let gradient = SelectionGradient::new(&shape, &to_screen)
            .expect("rotated elliptical gradient should have a sampler");

        assert_eq!(
            gradient.colour_at(pos2(150.5, 150.5)),
            Color32::WHITE,
            "the black centre should produce white dots",
        );

        // Thirty pixels down is still inside the long axis.
        let along_long_axis = gradient.colour_at(pos2(150.5, 180.5));

        for channel in [
            along_long_axis.r(),
            along_long_axis.g(),
            along_long_axis.b(),
        ] {
            assert!(
                channel.abs_diff(64) <= 4,
                "unexpected colour along long axis: {along_long_axis:?}",
            );
        }

        // Thirty pixels right is beyond the short axis.
        assert_eq!(
            gradient.colour_at(pos2(180.5, 150.5)),
            Color32::BLACK,
            "outside the short axis should produce black dots",
        );
    }

    /// #204: even a full-screen gradient should not require
    /// drawing individual dots across the entire selected area.
    #[test]
    fn large_gradient_selection_remains_span_based() {
        use anicraft_engine::doc::{GradientStop, Paint, Rgba};

        // A 4K physical-pixel viewport at 200% display scaling.
        let clip = Rect::from_min_max(
            pos2(0.0, 0.0),
            pos2(1920.0, 1080.0),
        );
        let gap = dot_gap_points(2.0);

        let mut shape = item(
            Path::rect(-100.0, -100.0, 2200.0, 1400.0),
            true,
            None,
        );

        shape.fill = Some(Paint::linear(
            Vec2::new(0.0, 0.0),
            Vec2::new(1920.0, 0.0),
            vec![
                GradientStop {
                    offset: 0.0,
                    color: Rgba::BLACK,
                },
                GradientStop {
                    offset: 1.0,
                    color: Rgba::WHITE,
                },
            ],
        ));

        let mut spans = Vec::new();

        pattern_spans(
            &shape.path.flatten(&Affine::IDENTITY, 0.5),
            shape.fill_rule,
            clip,
            &mut spans,
            gap,
        );

        let gradient = SelectionGradient::new(
            &shape,
            &Affine::IDENTITY,
        )
        .expect("gradient sampler");

        let mut mesh = egui::Mesh::default();

        gradient_pattern_mesh(
            &mut mesh,
            &spans,
            &gradient,
            gap,
        );

        // The overlay must reach the bottom of the viewport.
        let bottom = spans.iter()
            .fold(0.0_f32, |b, r| b.max(r.max.y));

        assert_eq!(bottom, clip.bottom());

        let quads = mesh.vertices.len() / 4;
        let estimated_dots = clip.area() / (2.0 * gap * gap);

        assert!(
            estimated_dots > MAX_DOTS as f32,
            "individual dots would exceed the dot budget",
        );

        assert!(
            quads < MAX_DOTS,
            "gradient mesh generated {quads} rectangles",
        );

        println!(
            "Large gradient: {} spans, {} rectangles, {} vertices",
            spans.len(),
            quads,
            mesh.vertices.len(),
        );
    }

    #[test]
    fn complex_gradient_refinement_budget_is_shared_across_fills() {
        use anicraft_engine::doc::{GradientStop, Paint, Rgba, Spread};

        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(3840.0, 2160.0));
        let mut shape = item(Path::rect(-10.0, -10.0, 3860.0, 2180.0), true, None);
        let stops = [0.0, 0.298, 0.300, 0.302, 0.304, 0.68, 0.682, 0.684, 1.0]
            .into_iter().enumerate().map(|(i, offset)| GradientStop {
                offset, color: if i.is_multiple_of(2) { Rgba::BLACK } else { Rgba::WHITE },
            }).collect();
        shape.fill = Some(Paint::Radial {
            center: Vec2::ZERO, radius: 1.0, stops, spread: Spread::Reflect, linear_rgb: false,
            focal: 0.55, matrix: Affine::scale(256.0, 80.0),
        });
        let transform = Affine::translate(1920.0, 1080.0).mul(&Affine::rotate(0.54));
        let gradient = SelectionGradient::new(&shape, &transform).expect("elliptical gradient");
        let mut spans = Vec::new();
        pattern_spans(&shape.path.flatten(&Affine::IDENTITY, 0.5), shape.fill_rule, clip, &mut spans, GAP);
        let base_quads = spans.len() * 60;
        let mut mesh = egui::Mesh::default();
        let mut budget = GradientMeshBudget::default();
        super::gradient_pattern_mesh(&mut mesh, &spans, &gradient, GAP, &mut budget);
        assert!(mesh.vertices.len() / 4 > base_quads);
        assert!(budget.splits < GRADIENT_SPLIT_BUDGET);
        assert!(budget.probes < GRADIENT_PROBE_BUDGET);

        let first_vertices = mesh.vertices.len();
        super::gradient_pattern_mesh(&mut mesh, &spans, &gradient, GAP, &mut budget);
        assert!(mesh.vertices.len() / 4 <= 2 * base_quads + GRADIENT_SPLIT_BUDGET);
        assert!(mesh.vertices[first_vertices..].iter().any(|v| v.pos.y == clip.bottom()));
    }

    #[test]
    fn translucent_gradient_selection_dots_use_interpolated_rgb() {
        use anicraft_engine::doc::{GradientStop, Paint, Rgba};

        let mut shape = item(
            Path::rect(0.0, 0.0, 100.0, 100.0),
            true,
            None,
        );

        shape.fill = Some(Paint::linear(
            Vec2::new(0.0, 50.0),
            Vec2::new(100.0, 50.0),
            vec![
                GradientStop {
                    offset: 0.0,
                    color: Rgba::new(1.0, 0.0, 0.0, 0.2),
                },
                GradientStop {
                    offset: 1.0,
                    color: Rgba::new(0.0, 0.0, 1.0, 0.6),
                },
            ],
        ));

        let gradient = SelectionGradient::new(
            &shape,
            &Affine::IDENTITY,
        )
        .expect("linear gradient should have a sampler");

        let midpoint = gradient.colour_at(pos2(50.0, 50.0));

        // Red-to-blue produces purple at the midpoint.
        // Its RGB inverse should be light green.
        assert!(
            midpoint.r().abs_diff(128) <= 4,
            "unexpected red channel: {midpoint:?}"
        );
        assert_eq!(midpoint.g(), 255);
        assert!(
            midpoint.b().abs_diff(128) <= 4,
            "unexpected blue channel: {midpoint:?}"
        );

        // Selection dots remain fully opaque regardless
        // of the gradient stops' alpha values.
        assert_eq!(midpoint.a(), 255);
    }


    #[test]
    fn gradient_selection_dots_follow_shape_transform() {
        use anicraft_engine::doc::{GradientStop, Paint, Rgba};

        let mut shape = item(
            Path::rect(0.0, 0.0, 100.0, 100.0),
            true,
            None,
        );

        shape.fill = Some(Paint::linear(
            Vec2::new(20.0, 50.0),
            Vec2::new(80.0, 50.0),
            vec![
                GradientStop {
                    offset: 0.0,
                    color: Rgba::BLACK,
                },
                GradientStop {
                    offset: 1.0,
                    color: Rgba::WHITE,
                },
            ],
        ));

        // Move the artwork in stage space.
        shape.transform = Affine::translate(20.0, 30.0);

        // The stage is also translated and zoomed 200%.
        let view = Affine::translate(100.0, 40.0)
            .mul(&Affine::scale(2.0, 2.0));

        let to_screen = view.mul(&shape.transform);

        let gradient = SelectionGradient::new(
            &shape,
            &to_screen,
        )
        .expect("transformed gradient should have a sampler");

        // These are SCREEN coordinates, after both transforms.
        assert_eq!(
            gradient.colour_at(pos2(160.0, 200.0)),
            Color32::WHITE,
            "black end should produce white dots",
        );

        assert_eq!(
            gradient.colour_at(pos2(320.0, 200.0)),
            Color32::BLACK,
            "white end should produce black dots",
        );
    }

    #[test]
    fn selection_dot_spacing_accounts_for_display_scaling() {
        assert_eq!(dot_gap_points(1.0), 4.0);
        assert_eq!(dot_gap_points(2.0), 2.0);
        assert!((dot_gap_points(1.25) - 3.2).abs() < 0.00001);
    }

    /// One texture tile should cover eight physical pixels at any display scale.
    #[test]
    fn pattern_mesh_respects_display_scaling() {
        for ppp in [1.0, 2.0] {
            let gap = dot_gap_points(ppp);
            let mut mesh = egui::Mesh::default();

            pattern_mesh(
                &mut mesh,
                &[Rect::from_min_max(
                    pos2(-gap * 0.5, -gap * 0.5),
                    pos2(gap * 1.5, gap * 0.5),
                )],
                Color32::WHITE,
                gap,
            );

            assert_eq!(
                mesh.vertices.first().map(|v| v.uv),
                Some(pos2(0.0, 0.0)),
            );
            assert_eq!(
                mesh.vertices.last().map(|v| v.uv),
                Some(pos2(1.0, 0.5)),
            );
        }
    }

    #[test]
    fn pattern_spans_cover_the_view_at_different_display_scales() {
        let clip = Rect::from_min_max(
            pos2(0.0, 0.0),
            pos2(400.0, 400.0),
        );
        let big = Path::rect(-100.0, -100.0, 600.0, 600.0);
        let lines = big.flatten(&Affine::IDENTITY, 0.5);

        for ppp in [1.0, 2.0] {
            let gap = dot_gap_points(ppp);
            let mut spans = Vec::new();

            pattern_spans(
                &lines,
                FillRule::NonZero,
                clip,
                &mut spans,
                gap,
            );

            assert_eq!(
                spans.len(),
                (clip.height() / gap) as usize + 1,
                "one row every {gap} points at {ppp}x scaling"
            );

            assert!(
                (area(&spans) - clip.area()).abs() < 1.0,
                "the pattern covers the entire view at {ppp}x"
            );
        }
    }

    /// A selected raw fill must not stipple an unselected stroke
    /// painted over it. Raw fills and strokes are separate elements.
    #[test]
    fn selected_fill_excludes_an_overlying_stroke() {
        let clip = Rect::from_min_max(
            pos2(0.0, 0.0),
            pos2(400.0, 400.0),
        );

        // Two separate elements sharing the same outline.
        let fill = item(
            Path::rect(100.0, 100.0, 200.0, 200.0),
            true,
            None,
        );

        let stroke = item(
            Path::rect(100.0, 100.0, 200.0, 200.0),
            false,
            Some(32.0),
        );

        let mut fills = Vec::new();
        let mut ignored_strokes = Vec::new();
        let mut dots = egui::Mesh::default();
        let mut budget = MAX_DOTS;

        selection_pattern(
            &mut fills,
            &mut ignored_strokes,
            &mut dots,
            &fill,
            &Affine::IDENTITY,
            clip,
            &mut budget,
            GAP,
        );

        let mut ignored_fills = Vec::new();
        let mut strokes = Vec::new();

        selection_pattern(
            &mut ignored_fills,
            &mut strokes,
            &mut dots,
            &stroke,
            &Affine::IDENTITY,
            clip,
            &mut budget,
            GAP,
        );

        let near_edge = pos2(108.0, 200.0);
        let centre = pos2(200.0, 200.0);

        let contains = |spans: &[Rect], p: Pos2| {
            spans.iter().any(|r| r.contains(p))
        };

        // Confirm the problematic overlap exists initially.
        assert!(contains(&fills, near_edge));
        assert!(contains(&strokes, near_edge));

        // Remove the area covered by the overlying stroke.
        subtract_spans(&mut fills, &strokes);

        // The fill should no longer stipple the black stroke.
        assert!(
            !contains(&fills, near_edge),
            "fill stipple must stop at the stroke's inner edge"
        );

        // But the interior of the fill must remain selected.
        assert!(
            contains(&fills, centre),
            "fill stipple must remain visible in the centre"
        );
    }

    #[test]
    fn overlying_strokes_clip_selected_fills_across_layers() {
        use anicraft_engine::doc::LayerId;

        let clip = Rect::from_min_max(
            pos2(0.0, 0.0),
            pos2(400.0, 400.0),
        );

        let fill = item(
            Path::rect(100.0, 100.0, 200.0, 200.0),
            true,
            None,
        );

        let stroke = item(
            Path::rect(100.0, 100.0, 200.0, 200.0),
            false,
            Some(32.0),
        );

        let make_fills = || {
            let mut spans = Vec::new();
            pattern_spans(
                &fill.path.flatten(&Affine::IDENTITY, 0.5),
                fill.fill_rule,
                clip,
                &mut spans,
                GAP,
            );
            spans
        };

        let contains = |spans: &[Rect], point: Pos2| {
            spans.iter().any(|r| r.contains(point))
        };

        let edge = pos2(108.0, 200.0);
        let centre = pos2(200.0, 200.0);

        // An overlying stroke excludes the covered part of the fill.
        let mut fills = make_fills();
        exclude_overlying_artwork(
            &mut fills,
            std::slice::from_ref(&stroke),
            &Affine::IDENTITY,
            clip,
            GAP,
        );

        assert!(!contains(&fills, edge));
        assert!(contains(&fills, centre));

        // A stroke on another layer is not treated as part of
        // this raw drawing's fill/stroke boundary.
        let mut other_layer = stroke;
        other_layer.layer = LayerId(1);

        let mut fills = make_fills();
        exclude_overlying_artwork(
            &mut fills,
            &[other_layer],
            &Affine::IDENTITY,
            clip,
            GAP,
        );

        assert!(
            !contains(&fills, edge),
            "an opaque stroke on a higher layer must hide the selected fill"
        );
    }


    #[test]
    fn three_point_stroke_selection_covers_its_visible_width() {
        let clip = Rect::from_min_max(
            pos2(0.0, 0.0),
            pos2(400.0, 400.0),
        );

        let shape = item(
            Path::rect(100.0, 100.0, 200.0, 200.0),
            false,
            Some(3.0),
        );

        let (mut fills, mut strokes) = (
            Vec::new(),
            Vec::new(),
        );
        let mut dots = egui::Mesh::default();
        let mut budget = MAX_DOTS;

        selection_pattern(
            &mut fills,
            &mut strokes,
            &mut dots,
            &shape,
            &Affine::IDENTITY,
            clip,
            &mut budget,
            GAP,
        );

        // The rectangle's left edge is at x=100.
        // A 3-point stroke extends 1.5 points to either side.
        let leftmost = strokes
            .iter()
            .map(|r| r.min.x)
            .chain(dots.vertices.iter().map(|v| v.pos.x))
            .reduce(f32::min)
            .expect("stroke selection should produce geometry");

        assert!(
            leftmost <= 98.55,
            "3-point stroke selection should reach x=98.5, \
             but only reached x={leftmost}"
        );
    }


    /// Selection follows the rendered stroke width, but never
    /// becomes thinner than four physical screen pixels.
    #[test]
    fn stroke_selection_respects_minimum_physical_width() {
        let path = Path::from_svg("M100 100L300 100")
            .expect("horizontal test line");

        for ppp in [1.0_f32, 2.0] {
            let gap = dot_gap_points(ppp);

            for zoom in [1.0_f32, 2.0] {
                for width in [0.0_f32, 0.5, 1.0, 2.0, 3.0, 6.0] {
                    let shape = item(path.clone(), false, Some(width));
                    let transform = Affine::scale(zoom, zoom);

                    let clip = Rect::from_min_max(
                        pos2(0.0, 0.0),
                        pos2(800.0, 800.0),
                    );

                    let (mut fills, mut strokes) =
                        (Vec::new(), Vec::new());
                    let mut dots = egui::Mesh::default();
                    let mut budget = MAX_DOTS;

                    selection_pattern(
                        &mut fills,
                        &mut strokes,
                        &mut dots,
                        &shape,
                        &transform,
                        clip,
                        &mut budget,
                        gap,
                    );

                    // Measure the vertical footprint of the actual
                    // selection geometry, in physical pixels.
                    let (top, bottom) = strokes
                        .iter()
                        .flat_map(|r| [r.min.y, r.max.y])
                        .chain(dots.vertices.iter().map(|v| v.pos.y))
                        .fold(
                            (f32::INFINITY, f32::NEG_INFINITY),
                            |(lo, hi), y| (lo.min(y), hi.max(y)),
                        );

                    assert!(
                        top.is_finite() && bottom.is_finite(),
                        "no selection geometry for width={width}"
                    );

                    let actual = (bottom - top) * ppp;
                    let rendered = width * zoom * ppp;
                    let expected = rendered.max(GAP);

                    // Scanline coverage can differ by up to half
                    // a dot-spacing interval for thicker strokes.
                    // The minimum screen-pixel width is stricter.
                    let tolerance = if rendered <= GAP {
                        0.1
                    } else {
                        GAP * 0.5
                    };

                    assert!(
                        actual >= expected - tolerance
                            && actual <= expected + GAP,
                        "width={width}, zoom={zoom}, ppp={ppp}: \
                         expected about {expected} physical px, \
                         got {actual}"
                    );
                }
            }
        }
    }

    /// Applying the selection minimum must not enlarge parts
    /// of a variable-width stroke that are already thick enough.
    #[test]
    fn variable_width_selection_preserves_the_wide_middle() {
        use anicraft_engine::doc::{WidthPoint, WidthProfile};

        let path = Path::from_svg("M100 100L300 100")
            .expect("horizontal test stroke");

        let mut shape = item(path, false, Some(1.0));

        // A 1-point nominal stroke, tapered to zero at its ends,
        // with an 8-point-wide bulge in the middle.
        shape.stroke.as_mut().unwrap().profile =
            WidthProfile::new(vec![
                WidthPoint::new(0.0, 0.0, 0.0),
                WidthPoint::new(0.5, 8.0, 8.0),
                WidthPoint::new(1.0, 0.0, 0.0),
            ]);

        let (mut fills, mut strokes, mut dots, mut budget) = (
            Vec::new(),
            Vec::new(),
            egui::Mesh::default(),
            MAX_DOTS,
        );

        selection_pattern(
            &mut fills,
            &mut strokes,
            &mut dots,
            &shape,
            &Affine::IDENTITY,
            Rect::from_min_max(
                pos2(0.0, 0.0),
                pos2(400.0, 200.0),
            ),
            &mut budget,
            GAP,
        );

        assert!(!strokes.is_empty());

        let top = strokes.iter()
            .map(|r| r.min.y)
            .fold(f32::INFINITY, f32::min);

        let bottom = strokes.iter()
            .map(|r| r.max.y)
            .fold(f32::NEG_INFINITY, f32::max);

        let actual = bottom - top;

        // The bulge is 8 points wide already. Allow one GAP
        // of scanline sampling tolerance, but no enlargement
        // from clamping the much thinner ends.
        assert!(
            actual <= 8.0 + GAP,
            "selection enlarged the variable-width bulge \
             to {actual} points"
        );
    }

    /// Selection may enlarge dotted strokes, but must preserve
    /// the original dot centres and their spacing.
    #[test]
    fn dotted_selection_preserves_original_dot_positions() {
        use anicraft_engine::doc::Dash;

        let path = Path::from_svg("M100 100L300 100")
            .expect("horizontal test stroke");

        let mut shape = item(path, false, Some(0.5));
        shape.stroke.as_mut().unwrap().style.dash =
            Dash::dotted(8.0);

        let clip = Rect::from_min_max(
            pos2(0.0, 0.0),
            pos2(400.0, 200.0),
        );

        let mut fills = Vec::new();
        let mut strokes = Vec::new();
        let mut dots = egui::Mesh::default();
        let mut budget = MAX_DOTS;

        selection_pattern(
            &mut fills,
            &mut strokes,
            &mut dots,
            &shape,
            &Affine::IDENTITY,
            clip,
            &mut budget,
            GAP,
        );

        assert!(!strokes.is_empty());

        // AniCraft's Dotted style places centres one original
        // stroke width plus the specified spacing apart:
        // 0.5 + 8.0 = 8.5 points.
        for x in [100.0, 108.5, 117.0, 125.5] {
            assert!(
                strokes.iter().any(|r| r.contains(pos2(x, 100.0))),
                "selection misses original dot centre at x={x}"
            );
        }
    }

    /// A selected stroke must not show through an opaque
    /// stroke drawn above it on another layer.
    #[test]
    fn overlying_stroke_hides_selected_stroke_on_another_layer() {
        use anicraft_engine::doc::LayerId;

        let black = item(
            Path::from_svg("M100 100L300 100").unwrap(),
            false,
            Some(20.0),
        );

        let mut red = item(
            Path::from_svg("M200 50L200 150").unwrap(),
            false,
            Some(20.0),
        );
        red.layer = LayerId(1);

        let clip = Rect::from_min_max(
            pos2(0.0, 0.0),
            pos2(400.0, 200.0),
        );

        let mut fills = Vec::new();
        let mut strokes = Vec::new();
        let mut dots = egui::Mesh::default();
        let mut budget = MAX_DOTS;

        selection_pattern(
            &mut fills,
            &mut strokes,
            &mut dots,
            &black,
            &Affine::IDENTITY,
            clip,
            &mut budget,
            GAP,
        );

        // Before occlusion, the black selection covers
        // the intersection.
        assert!(strokes.iter().any(
            |r| r.contains(pos2(200.0, 100.0))
        ));

        exclude_overlying_artwork(
            &mut strokes,
            &[red],
            &Affine::IDENTITY,
            clip,
            GAP,
        );

        // The red stroke should hide the black selection
        // at the intersection, but not elsewhere.
        assert!(
            !strokes.iter().any(
                |r| r.contains(pos2(200.0, 100.0))
            ),
            "black selection shows through the red stroke"
        );

        assert!(strokes.iter().any(
            |r| r.contains(pos2(150.0, 100.0))
        ));
    }

    /// An opaque fill on a higher layer must hide the
    /// selection stipple of a stroke behind it.
    #[test]
    fn overlying_fill_hides_selected_stroke_on_another_layer() {
        use anicraft_engine::doc::LayerId;

        let black = item(
            Path::from_svg("M100 100L300 100").unwrap(),
            false,
            Some(20.0),
        );

        let mut red = item(
            Path::rect(190.0, 50.0, 20.0, 100.0),
            true,
            None,
        );
        red.layer = LayerId(1);

        let clip = Rect::from_min_max(
            pos2(0.0, 0.0),
            pos2(400.0, 200.0),
        );

        let mut fills = Vec::new();
        let mut strokes = Vec::new();
        let mut dots = egui::Mesh::default();
        let mut budget = MAX_DOTS;

        selection_pattern(
            &mut fills,
            &mut strokes,
            &mut dots,
            &black,
            &Affine::IDENTITY,
            clip,
            &mut budget,
            GAP,
        );

        // Before occlusion, stipple covers the intersection.
        assert!(strokes.iter().any(
            |r| r.contains(pos2(200.0, 100.0))
        ));

        exclude_overlying_artwork(
            &mut strokes,
            &[red],
            &Affine::IDENTITY,
            clip,
            GAP,
        );

        // The red fill must hide the black stipple.
        assert!(
            !strokes.iter().any(
                |r| r.contains(pos2(200.0, 100.0))
            ),
            "black selection shows through the opaque red fill"
        );

        // But the visible portion must remain selected.
        assert!(strokes.iter().any(
            |r| r.contains(pos2(150.0, 100.0))
        ));
    }

    #[test]
    fn translucent_strokes_get_opaque_backing_colour() {
        use anicraft_engine::doc::Rgba;

        let mut shape = item(
            Path::rect(100.0, 100.0, 200.0, 200.0),
            false,
            Some(0.5),
        );

        shape.stroke.as_mut().unwrap().color =
            Rgba::new(0.0, 0.0, 0.0, 0.1);

        assert_eq!(
            selection_backing_colour(&shape),
            Color32::BLACK,
        );
    }

    #[test]
    fn translucent_blue_strokes_keep_opaque_rgb_in_backing() {
        use anicraft_engine::doc::Rgba;

        let mut shape = item(
            Path::rect(100.0, 100.0, 200.0, 200.0),
            false,
            Some(0.5),
        );

        shape.stroke.as_mut().unwrap().color =
            Rgba::new(0.0, 102.0 / 255.0, 1.0, 0.25);

        assert_eq!(
            selection_backing_colour(&shape),
            crate::theme::artwork_rgb(0, 102, 255),
        );
    }
}

// ----- text ----------------------------------------------------------------------------------------

/// Starts editing the text element under stage point `sp`, if there is one.
fn open_text_at(app: &mut App, sp: Pos2, tolerance: f32) -> bool {
    let Some((_, id)) = app.s.hit_test(to_v(sp), tolerance) else { return false };
    let found = app.s.visible_elements().into_iter().find(|e| e.id == id).and_then(|e| match &e.kind {
        anicraft_engine::doc::ElementKind::Text(t) => Some((e.transform.apply(Vec2::ZERO), t.clone())),
        _ => None,
    });
    let Some((at, block)) = found else { return false };
    app.run("element.select", json!({"ids": [id.0]}));
    app.text_edit = Some(crate::app::TextEditing::new(pos2(at.x, at.y), Some(id), Some(&block), &app.s.text_style));
    true
}

/// Commits the text being typed: new text is created, edited text replaced (one undo step
/// each), with its styled runs (ADR 0085); emptied text is deleted, and unchanged text commits
/// nothing.
pub fn commit_text(app: &mut App) {
    let Some(mut te) = app.text_edit.take() else { return };
    te.sync();
    match te.element {
        None if te.text.trim().is_empty() => {}
        None => {
            let mut p = te.edit_params();
            p["x"] = json!(te.at.x);
            p["y"] = json!(te.at.y);
            if let Some(made) = app.run("text.create", p) {
                app.text_note(&made);
            }
        }
        Some(_) if te.text == te.original => {}
        Some(id) => {
            app.run("element.select", json!({"ids": [id.0]}));
            if te.text.trim().is_empty() {
                app.run("edit.delete", json!({}));
            } else if let Some(edited) = app.run("text.edit", te.edit_params()) {
                app.text_note(&edited);
            }
        }
    }
}

/// The field text is typed in, over the stage at the text's top-left corner, each run shown in
/// its own colour, size and style (ADR 0085). Esc or a click elsewhere finishes (a click in
/// Properties' text styles keeps it open); Enter starts a new line.
fn text_editor(app: &mut App, ui: &mut egui::Ui, stage_origin: Pos2, zoom: f32) {
    let focused_id = egui::Id::unique("stage_text_edit_field");
    let had_focus = ui.ctx().memory(|m| m.has_focus(focused_id));
    crate::rich_edit::watch_clipboard(app, ui.ctx(), had_focus);
    let paper = crate::theme::stage_text_colour(anicraft_engine::doc::Rgba { a: 1.0, ..app.s.doc.stage.background });
    let held = app.text_props_rect.zip(ui.ctx().input(|i| i.pointer.interact_pos())).is_some_and(|(r, p)| r.contains(p)) || egui::Popup::is_any_open(ui.ctx());
    // As wide as the block being edited (at the zoom), so its lines break as they do.
    let block_w = app.text_edit.as_ref().and_then(|te| te.element).and_then(|id| app.s.visible_elements().into_iter().find(|e| e.id == id)).and_then(|e| match &e.kind {
        anicraft_engine::doc::ElementKind::Text(t) => Some(t.width.unwrap_or(t.box_width)),
        _ => None,
    });
    let Some(te) = app.text_edit.as_mut() else { return };
    let at = stage_origin + vec2(te.at.x * zoom, te.at.y * zoom);
    let size = (rt_size(te) * zoom).clamp(12.0, 64.0);
    let width = 260.0f32.max(size * 8.0).max(block_w.unwrap_or(0.0) * zoom + 8.0).min(4000.0);
    let mut done = false;
    let (runs, last) = (te.runs.clone(), te.last.clone());
    egui::Area::new(egui::Id::unique("stage_text_edit")).fixed_pos(at).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
        egui::Frame::new().fill(paper).stroke(Stroke::new(1.0, T.selection)).inner_margin(4.0).show(ui, |ui| {
            // The caret and IME underline sit on the stage's colour here, not the theme's field (#765).
            let ink = crate::theme::stage_ink(paper);
            let v = ui.visuals_mut();
            (v.text_cursor.stroke.color, v.ime_composition.active_underline_stroke.color, v.ime_composition.inactive_underline_stroke.color) = (ink, ink, ink);
            let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
                let job = crate::rich_edit::layout_job(&runs, &last, buf.as_str(), zoom, wrap);
                ui.fonts_mut(|f| f.layout_job(job))
            };
            let r = ui
                .add(egui::TextEdit::multiline(&mut te.text).id(focused_id).font(crate::theme::stage_text_font(size)).desired_rows(1).desired_width(width).background_color(paper).hint_text(tr!("Type text")).layouter(&mut layouter))
                .named(tr!("Text on the stage"));
            if let Some(range) = egui::text_edit::TextEditState::load(ui.ctx(), r.id).and_then(|s| s.cursor.char_range()) {
                te.sel = (range.secondary.index.0 as u32, range.primary.index.0 as u32);
            }
            if te.focus {
                // Back in the editor (after a style was picked): the selection as it was.
                if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), r.id) {
                    let (a, b) = te.sel;
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(a as usize), egui::text::CCursor::new(b as usize))));
                    state.store(ui.ctx(), r.id);
                }
                r.request_focus();
                te.focus = false;
            } else if r.lost_focus() && !held {
                done = true;
            }
        });
    });
    te.sync();
    if done {
        commit_text(app);
    }
}

/// The size the editor's caret line is shown at: the run at the caret's.
fn rt_size(te: &crate::app::TextEditing) -> f32 {
    anicraft_engine::doc::rich_text::style_at(&te.runs, te.sel.1).size
}

// ----- free transform ---------------------------------------------------------------------------

/// The rotate cursor at `at`: an arc with an arrowhead at each end, curving around the box whose
/// centre lies against `outward`. Dark with a light edge, so it shows on any artwork.
fn rotate_cursor(painter: &egui::Painter, at: Pos2, outward: egui::Vec2) {
    const R: f32 = 9.0;
    const SWEEP: f32 = 1.05;
    let dir = if outward.length() > 1e-3 { outward.normalized() } else { vec2(std::f32::consts::FRAC_1_SQRT_2, -std::f32::consts::FRAC_1_SQRT_2) };
    let mid = dir.y.atan2(dir.x);
    // The arc's circle sits towards the box, so the arc passes through the pointer.
    let c = at - dir * R;
    let on = |a: f32| c + vec2(a.cos(), a.sin()) * R;
    let arc: Vec<Pos2> = (0..=12).map(|i| on(mid - SWEEP + 2.0 * SWEEP * i as f32 / 12.0)).collect();
    // An arrowhead at each end, pointing on along the circle.
    let head = |a: f32, sign: f32| {
        let tip = on(a + sign * 0.38);
        let (radial, back) = (vec2(a.cos(), a.sin()), on(a));
        vec![tip, back + radial * 4.0, back - radial * 4.0]
    };
    for (width, colour) in [(4.0, Color32::WHITE), (1.6, Color32::BLACK)] {
        painter.add(egui::Shape::line(arc.clone(), Stroke::new(width, colour)));
    }
    for (a, sign) in [(mid - SWEEP, -1.0), (mid + SWEEP, 1.0)] {
        painter.add(egui::Shape::convex_polygon(head(a, sign), Color32::BLACK, Stroke::new(1.0, Color32::WHITE)));
    }
}

/// Screen-space handle size and the rotation zone just outside each corner.
pub(crate) const HANDLE: f32 = 8.0;
pub(crate) const ROTATE_ZONE: f32 = 22.0;
/// How far from a box edge line (screen space) a press still grabs it to skew.
pub(crate) const SKEW_ZONE: f32 = 5.0;

fn bounds_arr(b: anicraft_engine::geom::Rect) -> Option<[f32; 4]> {
    (!b.is_empty()).then_some([b.min.x, b.min.y, b.max.x, b.max.y])
}

/// Handle centres in screen space with their (hx, hy) codes.
fn handles(r: Rect) -> [(Pos2, i8, i8); 8] {
    let p = |hx: i8, hy: i8| pos2(r.left() + r.width() * (f32::from(hx) + 1.0) / 2.0, r.top() + r.height() * (f32::from(hy) + 1.0) / 2.0);
    [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)].map(|(x, y)| (p(x, y), x, y))
}

/// What dragging from screen point `p` would do to a selection drawn as `r`.
fn xf_zone(r: Rect, p: Pos2) -> Option<XfKind> {
    for (h, hx, hy) in handles(r) {
        if (p.x - h.x).abs() <= HANDLE && (p.y - h.y).abs() <= HANDLE {
            return Some(XfKind::Scale { hx, hy });
        }
    }
    // The line between two handles skews (Animate parity, #174); the handles above win at the ends.
    let near = |a: f32, b: f32| (a - b).abs() <= SKEW_ZONE;
    if (r.left() - SKEW_ZONE..=r.right() + SKEW_ZONE).contains(&p.x) && (r.top() - SKEW_ZONE..=r.bottom() + SKEW_ZONE).contains(&p.y) {
        if near(p.y, r.top()) {
            return Some(XfKind::Skew { hx: 0, hy: -1 });
        } else if near(p.y, r.bottom()) {
            return Some(XfKind::Skew { hx: 0, hy: 1 });
        } else if near(p.x, r.left()) {
            return Some(XfKind::Skew { hx: -1, hy: 0 });
        } else if near(p.x, r.right()) {
            return Some(XfKind::Skew { hx: 1, hy: 0 });
        }
    }
    if !r.contains(p) && [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()].iter().any(|c| c.distance(p) <= ROTATE_ZONE) {
        return Some(XfKind::Rotate);
    }
    r.expand(2.0).contains(p).then_some(XfKind::Move)
}

/// The whole transform of a free-transform drag from `start` to `cur` (stage space).
pub(crate) fn xf_total(kind: XfKind, b: [f32; 4], start: Pos2, cur: Pos2, shift: bool, alt: bool) -> Affine {
    xf_total_about(kind, b, None, start, cur, shift, alt)
}

/// [`xf_total`] with the transformation point `about` (default: the box's centre): what a
/// rotation turns about (Alt turns about the corner opposite `start`), and what Alt scales and
/// skews about (ADR 0111).
pub(crate) fn xf_total_about(kind: XfKind, b: [f32; 4], about: Option<Pos2>, start: Pos2, cur: Pos2, shift: bool, alt: bool) -> Affine {
    let [x0, y0, x1, y1] = b;
    let (cx, cy) = about.map_or(((x0 + x1) / 2.0, (y0 + y1) / 2.0), |p| (p.x, p.y));
    let about = |px: f32, py: f32, m: Affine| Affine::translate(px, py).mul(&m).mul(&Affine::translate(-px, -py));
    match kind {
        // Moving the transformation point transforms nothing.
        XfKind::Pivot => Affine::IDENTITY,
        XfKind::Move => {
            let mut d = cur - start;
            if shift {
                // constrain to the dominant axis
                if d.x.abs() > d.y.abs() {
                    d.y = 0.0;
                } else {
                    d.x = 0.0;
                }
            }
            Affine::translate(d.x, d.y)
        }
        XfKind::Scale { hx, hy } => {
            let px = if alt { cx } else { [x1, cx, x0][(hx + 1) as usize] };
            let py = if alt { cy } else { [y1, cy, y0][(hy + 1) as usize] };
            let factor = |s: f32, c: f32, p: f32| {
                let den = s - p;
                if den.abs() < 1e-3 { 1.0 } else { (c - p) / den }
            };
            let mut sx = if hx != 0 { factor(start.x, cur.x, px) } else { 1.0 };
            let mut sy = if hy != 0 { factor(start.y, cur.y, py) } else { 1.0 };
            if shift {
                if hx != 0 && hy != 0 {
                    let m = sx.abs().max(sy.abs());
                    sx = m.copysign(sx);
                    sy = m.copysign(sy);
                } else if hx != 0 {
                    sy = sx.abs();
                } else {
                    sx = sy.abs();
                }
            }
            let clamp = |s: f32| if s.abs() < 0.01 { 0.01f32.copysign(if s == 0.0 { 1.0 } else { s }) } else { s };
            about(px, py, Affine::scale(clamp(sx), clamp(sy)))
        }
        XfKind::Skew { hx, hy } => {
            // Top and bottom edges slide sideways, left and right edges slide up and down; the
            // opposite edge stays put (Alt: the centre does), so the grabbed edge follows the pointer.
            let k = |moved: f32, arm: f32| if arm.abs() < 1e-3 { 0.0 } else { (moved / arm).clamp(-8.0, 8.0) };
            if hy != 0 {
                let py = if alt { cy } else { [y1, cy, y0][(hy + 1) as usize] };
                let shear = k(cur.x - start.x, start.y - py);
                about(cx, py, Affine { m: [1.0, 0.0, shear, 1.0, 0.0, 0.0] })
            } else {
                let px = if alt { cx } else { [x1, cx, x0][(hx + 1) as usize] };
                let shear = k(cur.y - start.y, start.x - px);
                about(px, cy, Affine { m: [1.0, shear, 0.0, 1.0, 0.0, 0.0] })
            }
        }
        XfKind::Rotate => {
            let (px, py) = if alt {
                let corners = [(pos2(x0, y0), (x1, y1)), (pos2(x1, y0), (x0, y1)), (pos2(x1, y1), (x0, y0)), (pos2(x0, y1), (x1, y0))];
                corners.into_iter().min_by(|(a, _), (b, _)| a.distance_sq(start).total_cmp(&b.distance_sq(start))).map_or((cx, cy), |(_, opp)| opp)
            } else {
                (cx, cy)
            };
            let a0 = (start.y - py).atan2(start.x - px);
            let a1 = (cur.y - py).atan2(cur.x - px);
            let mut a = a1 - a0;
            if shift {
                let step = 15f32.to_radians();
                a = (a / step).round() * step;
            }
            about(px, py, Affine::rotate(a))
        }
    }
}

fn constrain(tool: Tool, start: Pos2, cur: Pos2, shift: bool) -> Pos2 {
    if !shift {
        return cur;
    }
    let d = cur - start;
    match tool {
        Tool::Line => {
            let ang = d.y.atan2(d.x);
            let snap = (ang / std::f32::consts::FRAC_PI_4).round() * std::f32::consts::FRAC_PI_4;
            let len = d.length();
            start + vec2(snap.cos(), snap.sin()) * len
        }
        _ => {
            let m = d.x.abs().max(d.y.abs());
            start + vec2(m * d.x.signum(), m * d.y.signum())
        }
    }
}

/// Bounding box `(origin, size)` for a Rectangle or Oval drag from `start` to `cur`:
/// Shift makes width and height equal, and Alt centres the box on `start` with half-extent
/// `cur - start` (doubling its size).
fn shape_box(tool: Tool, start: Pos2, cur: Pos2, shift: bool, alt: bool) -> (Pos2, egui::Vec2) {
    let end = constrain(tool, start, cur, shift);
    let d = end - start;
    let (a, b) = if alt && tool.draws_box() {
        (start - d, start + d)
    } else {
        (start, end)
    };
    let r = Rect::from_two_pos(a, b);
    (r.min, r.max - r.min)
}

fn create_shape(app: &mut App, start: Pos2, cur: Pos2, shift: bool, alt: bool) {
    let end = constrain(app.tool, start, cur, shift);
    let d = end - start;
    if d.length() < 1.0 {
        return;
    }
    match app.tool {
        Tool::Rect => {
            let (origin, size) = shape_box(app.tool, start, cur, shift, alt);
            app.draw("draw.rect", json!({"x": origin.x, "y": origin.y, "w": size.x, "h": size.y, "radius": app.rect_radius}));
        }
        Tool::Oval => {
            let (origin, size) = shape_box(app.tool, start, cur, shift, alt);
            app.draw("draw.ellipse", json!({"x": origin.x, "y": origin.y, "w": size.x, "h": size.y}));
        }
        Tool::RectPrimitive | Tool::OvalPrimitive => {
            let (origin, size) = shape_box(app.tool, start, cur, shift, alt);
            if let Some((id, p)) = app.primitives.draw(app.tool, origin.x, origin.y, size.x, size.y) {
                app.draw(id, p);
            }
        }
        Tool::Star => {
            let mut p = app.polystar.params();
            p["cx"] = json!(start.x);
            p["cy"] = json!(start.y);
            p["outer"] = json!(d.length());
            app.draw("draw.star", p);
        }
        Tool::Line => {
            app.draw("draw.line", json!({"x0": start.x, "y0": start.y, "x1": end.x, "y1": end.y}));
        }
        _ => {}
    }
}

fn draw_preview(app: &App, painter: &egui::Painter, start: Pos2, cur: Pos2, shift: bool, alt: bool, xf: crate::pathtools::Xf) {
    let st = &app.s.style;
    let zoom = xf.zoom;
    let fill = if st.use_fill { crate::theme::to_color32(st.fill).gamma_multiply(0.6) } else { Color32::TRANSPARENT };
    let stroke = Stroke::new((st.stroke_width * zoom).max(1.0), if st.use_stroke { crate::theme::to_color32(st.stroke) } else { T.selection });
    let screen = |p: Pos2| pos2(xf.origin.x + p.x * zoom, xf.origin.y + p.y * zoom);
    match app.tool {
        Tool::Rect => {
            let (origin, size) = shape_box(app.tool, start, cur, shift, alt);
            let r = Rect::from_two_pos(screen(origin), screen(origin + size));
            let rad = (app.rect_radius * zoom).min(r.width() / 2.0).min(r.height() / 2.0).clamp(0.0, 255.0) as u8;
            painter.rect_filled(r, rad, fill);
            painter.rect_stroke(r, rad, stroke, StrokeKind::Middle);
        }
        Tool::Oval => {
            let (origin, size) = shape_box(app.tool, start, cur, shift, alt);
            let r = Rect::from_two_pos(screen(origin), screen(origin + size));
            let pts: Vec<Pos2> = (0..64)
                .map(|i| {
                    let t = i as f32 / 64.0 * std::f32::consts::TAU;
                    r.center() + vec2(r.width() / 2.0 * t.cos(), r.height() / 2.0 * t.sin())
                })
                .collect();
            painter.add(egui::Shape::convex_polygon(pts, fill, stroke));
        }
        Tool::RectPrimitive | Tool::OvalPrimitive => {
            // The outline the command will draw, from the tool's options (ADR 0142).
            let (origin, size) = shape_box(app.tool, start, cur, shift, alt);
            let centre = origin + size * 0.5;
            if let Some(prim) = app.primitives.primitive(app.tool, size.x, size.y) {
                let place = Affine::translate(centre.x, centre.y);
                for pl in prim.path().flatten(&place, 0.5 / zoom.max(1e-3)) {
                    let pts: Vec<Pos2> = pl.points.iter().map(|v| screen(Pos2::new(v.x, v.y))).collect();
                    painter.add(if pl.closed { egui::Shape::closed_line(pts, stroke) } else { egui::Shape::line(pts, stroke) });
                }
            }
        }
        Tool::Star => {
            // The same corners the command draws (ADR 0080).
            let (a, b) = (screen(start), screen(constrain(app.tool, start, cur, shift)));
            let o = app.polystar;
            let pts: Vec<Pos2> = anicraft_engine::geom::polystar_corners(a.x, a.y, (b - a).length(), o.sides.clamp(3, 32), o.star, o.point_size).into_iter().map(|v| Pos2::new(v.x, v.y)).collect();
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        Tool::Line => {
            let (a, b) = (screen(start), screen(constrain(app.tool, start, cur, shift)));
            painter.line_segment([a, b], stroke);
        }
        _ => {}
    }
}

#[cfg(test)]
mod draw_tests {
    use super::*;

    fn app() -> App {
        let ctx = egui::Context::default();
        App::with_context(&ctx, anicraft_engine::Session::new(anicraft_engine::doc::Document::default()), Some(std::path::PathBuf::from("unused.png")))
    }

    /// #637: Alt draws a rectangle or oval symmetrically about the press point, doubling its
    /// size relative to a corner drag, and combines with Shift for a centred square or circle.
    #[test]
    fn alt_draws_rect_and_oval_from_centre() {
        let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
        let start = pos2(100.0, 100.0);
        for tool in [Tool::Rect, Tool::Oval] {
            for cur in [pos2(160.0, 130.0), pos2(40.0, 70.0), pos2(150.0, 60.0)] {
                let (plain_o, plain_s) = shape_box(tool, start, cur, false, false);
                let plain_r = Rect::from_min_size(plain_o, plain_s);
                assert!(plain_r.min == start || plain_r.max == start || pos2(plain_r.min.x, plain_r.max.y) == start || pos2(plain_r.max.x, plain_r.min.y) == start, "{tool:?} without Alt has a corner at start");
                assert!(near(plain_s.x, (cur.x - start.x).abs()) && near(plain_s.y, (cur.y - start.y).abs()), "{tool:?} without Alt matches drag extent");

                let (alt_o, alt_s) = shape_box(tool, start, cur, false, true);
                let alt_c = alt_o + alt_s * 0.5;
                assert!(near(alt_c.x, start.x) && near(alt_c.y, start.y), "{tool:?} with Alt is centred on start: {alt_c:?}");
                assert!(near(alt_s.x, plain_s.x * 2.0) && near(alt_s.y, plain_s.y * 2.0), "{tool:?} with Alt is twice as wide and high: {alt_s:?} vs {plain_s:?}");

                let (sq_o, sq_s) = shape_box(tool, start, cur, true, true);
                let sq_c = sq_o + sq_s * 0.5;
                assert!(near(sq_c.x, start.x) && near(sq_c.y, start.y), "{tool:?} with Shift+Alt is centred on start: {sq_c:?}");
                assert!(near(sq_s.x, sq_s.y), "{tool:?} with Shift+Alt has equal width and height: {sq_s:?}");
            }
        }
        // Star and Line keep their behaviour when Alt is held.
        let cur = pos2(160.0, 130.0);
        for tool in [Tool::Star, Tool::Line] {
            assert_eq!(shape_box(tool, start, cur, false, true), shape_box(tool, start, cur, false, false), "{tool:?} is unchanged by Alt");
        }
    }

    /// #205, #243: a shape or a line drawn with a tool leaves nothing selected (no box around
    /// the last stroke), in merge drawing and in Object Drawing, and the previous selection
    /// goes too, as in Animate. Undo still takes the shape away in one step.
    #[test]
    fn drawing_tools_leave_nothing_selected() {
        for object in [false, true] {
            let mut app = app();
            app.s.style.object_drawing = object;
            for tool in [Tool::Line, Tool::Rect, Tool::Oval, Tool::Star] {
                app.tool = tool;
                let before = app.s.history_len();
                create_shape(&mut app, pos2(10.0, 10.0), pos2(80.0, 60.0), false, false);
                assert_eq!(app.s.history_len(), before + 1, "{tool:?} drew");
                assert!(app.s.selection.is_empty(), "{tool:?}, object {object}: nothing selected");
            }
            app.pencil = (0..20).map(|i| Vec2::new(100.0 + i as f32 * 4.0, 100.0 + (i % 3) as f32)).collect();
            crate::pathtools::commit_pencil(&mut app, crate::pathtools::Xf { origin: Pos2::ZERO, zoom: 1.0 });
            assert!(app.s.selection.is_empty(), "Pencil, object {object}");
            let n = app.s.visible_elements().len();
            app.s.undo().expect("undo");
            assert!(app.s.visible_elements().len() < n, "one undo takes the stroke away");
        }
    }

    #[test]
    fn free_transform_alt_drag_moves_a_copy_in_one_undo_step() {
        for object in [true, false] {
            let mut app = app();
            app.s.style.object_drawing = object;
            app.run("draw.rect", json!({"x": 10, "y": 20, "w": 100, "h": 80, "fill": "#3366ff", "stroke": "#000000", "object": object}));
            let before_doc = app.s.doc.clone();
            let before: Vec<(u64, Affine)> = app.s.visible_elements().into_iter().map(|e| (e.id.0, e.transform)).collect();
            let original_ids: Vec<u64> = before.iter().map(|(id, _)| *id).collect();
            begin_transform_move(&mut app, true);
            let copies = app.s.selection.id_list();
            assert_eq!(app.s.visible_elements().len(), before.len() * 2, "object {object}: every original piece has a copy");
            assert!(copies.iter().all(|id| !original_ids.contains(id)), "object {object}: the copies are selected");
            let [a, b, c, d, e, f] = Affine::translate(75.0, 25.0).m;
            app.s.execute("modify.transform", &json!({"a": a, "b": b, "c": c, "d": d, "e": e, "f": f})).expect("the stage's move command");
            app.s.end_gesture();
            let now = app.s.visible_elements();
            for (id, transform) in before {
                let original = now.iter().find(|el| el.id.0 == id).expect("the original stays");
                assert_eq!(original.transform, transform, "object {object}: original {id} did not move");
            }
            for id in copies {
                let copy = now.iter().find(|el| el.id.0 == id).expect("the copy stays");
                let at = copy.transform.translation();
                assert!(at.x >= 75.0 && at.y >= 25.0, "object {object}: copy {id} moved with the drag: {at:?}");
            }
            app.s.undo().expect("one undo for the duplicate and its move");
            assert_eq!(app.s.doc, before_doc, "object {object}: one undo restores the whole drawing");
        }
    }

    /// The area of the raw fill (one on the stage).
    fn fill_area(app: &App) -> f32 {
        let fills: Vec<_> = app.s.visible_elements().into_iter().filter(|e| matches!(&e.kind, anicraft_engine::doc::ElementKind::Shape(sh) if sh.merge && sh.fill.is_some())).collect();
        assert_eq!(fills.len(), 1, "one raw fill");
        let anicraft_engine::doc::ElementKind::Shape(sh) = &fills[0].kind else { return 0.0 };
        sh.path
            .flatten(&fills[0].transform, 0.01)
            .iter()
            .map(|pl| {
                let n = pl.points.len();
                (0..n).filter_map(|i| Some(pl.points.get(i)?.cross(*pl.points.get((i + 1) % n)?))).sum::<f32>() * 0.5
            })
            .sum::<f32>()
            .abs()
    }

    /// Presses the top edge of a raw 100 × 80 rectangle in its middle, drags it 30 up and lets
    /// go, as the stage does.
    fn drag_top_edge(ctrl: bool) -> App {
        let mut app = app();
        app.tool = Tool::Select;
        app.s.style.object_drawing = false;
        app.run("draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 80, "fill": "#ff0000", "stroke": "#000000"}));
        app.run("edit.deselect", json!({}));
        app.drag = select_press(&mut app, pos2(50.0, 0.0), false, ctrl, false, 1.0).0;
        let to = pos2(50.0, -30.0);
        match app.drag {
            Drag::RawPoint { .. } => move_raw_point(&mut app, to, 1.0),
            Drag::Bend { id, cmd, t, last } => {
                let d = to - last;
                let v = app.run("path.bend_segment", json!({"id": id.0, "cmd": cmd, "t": t, "x": last.x, "y": last.y, "dx": d.x, "dy": d.y, "merge": false})).expect("bent");
                touched(&mut app, &v["changed"]);
            }
            d => panic!("a press on the edge starts {d:?}"),
        }
        end_raw_drag(&mut app);
        app.drag = Drag::None;
        app
    }

    /// #200: Ctrl-drag on an edge makes a corner point with straight sides (Animate); a plain
    /// drag still bends the edge into a curve. One undo takes either back.
    #[test]
    fn ctrl_drag_on_an_edge_makes_a_corner() {
        let mut app = drag_top_edge(true);
        // The rectangle and the triangle (0, 0), (50, -30), (100, 0).
        assert!((fill_area(&app) - 9500.0).abs() < 1.0, "straight sides up to the peak: {}", fill_area(&app));
        let pts = app.s.execute("raw.points", &json!({"ids": app.s.visible_elements().iter().map(|e| e.id.0).collect::<Vec<_>>()})).expect("points");
        assert!(pts.to_string().contains("-30"), "a point at the peak: {pts}");
        app.s.undo().expect("undo");
        assert!((fill_area(&app) - 8000.0).abs() < 1.0, "one undo: the rectangle again");
        let bent = drag_top_edge(false);
        let a = fill_area(&bent);
        assert!(a > 8000.0 + 100.0 && (a - 9500.0).abs() > 50.0, "a plain drag bends it into a curve: {a}");
    }
}

#[cfg(test)]
mod xf_tests {
    use super::*;

    const B: [f32; 4] = [0.0, 0.0, 100.0, 50.0];

    fn apply(m: &Affine, x: f32, y: f32) -> Vec2 {
        m.apply(Vec2::new(x, y))
    }

    #[test]
    fn shift_keeps_a_move_level_upright_or_at_45_degrees() {
        let near = |a: egui::Vec2, b: egui::Vec2| (a - b).length() < 1e-4;
        assert!(near(constrain_45(vec2(10.0, 2.0)), vec2(10.0, 0.0)));
        assert!(near(constrain_45(vec2(-1.0, -9.0)), vec2(0.0, -9.0)));
        assert!(near(constrain_45(vec2(10.0, 9.0)), vec2(9.5, 9.5)));
        assert!(near(constrain_45(vec2(-10.0, 9.0)), vec2(-9.5, 9.5)));
        assert_eq!(constrain_45(egui::Vec2::ZERO), egui::Vec2::ZERO);
    }

    #[test]
    fn corner_scale_keeps_the_opposite_corner_fixed() {
        let m = xf_total(XfKind::Scale { hx: 1, hy: 1 }, B, pos2(100.0, 50.0), pos2(200.0, 100.0), false, false);
        assert_eq!(apply(&m, 0.0, 0.0), Vec2::new(0.0, 0.0));
        assert_eq!(apply(&m, 100.0, 50.0), Vec2::new(200.0, 100.0));
    }

    #[test]
    fn shift_keeps_proportions_and_alt_scales_from_centre() {
        let m = xf_total(XfKind::Scale { hx: 1, hy: 1 }, B, pos2(100.0, 50.0), pos2(300.0, 60.0), true, false);
        let p = apply(&m, 100.0, 50.0);
        assert!((p.x / 100.0 - p.y / 50.0).abs() < 1e-4, "{p:?}");
        let m = xf_total(XfKind::Scale { hx: 1, hy: 0 }, B, pos2(100.0, 25.0), pos2(150.0, 25.0), false, true);
        assert_eq!(apply(&m, 50.0, 25.0), Vec2::new(50.0, 25.0), "centre stays put");
        assert_eq!(apply(&m, 100.0, 0.0).x, 150.0);
    }

    #[test]
    fn edge_scale_only_changes_one_axis_and_never_collapses() {
        let m = xf_total(XfKind::Scale { hx: 0, hy: 1 }, B, pos2(50.0, 50.0), pos2(50.0, 0.0), false, false);
        assert!(m.determinant().abs() > 0.0, "clamped above zero");
        assert_eq!(m.m[0], 1.0);
    }

    #[test]
    fn rotate_snaps_with_shift_and_keeps_centre() {
        let m = xf_total(XfKind::Rotate, B, pos2(110.0, 25.0), pos2(50.0, 100.0), true, false);
        let c = apply(&m, 50.0, 25.0);
        assert!(c.distance(Vec2::new(50.0, 25.0)) < 1e-3);
        let angle = m.decompose().rotation.to_degrees();
        assert!((angle / 15.0 - (angle / 15.0).round()).abs() < 1e-3, "{angle}");
    }

    #[test]
    fn alt_rotate_pivots_on_the_opposite_corner_for_each_corner() {
        // B is [0, 0, 100, 50]: each corner grabbed just outside, with its opposite corner fixed.
        let cases = [
            ((0.0, 0.0), (100.0, 50.0), pos2(-12.0, -12.0), pos2(20.0, -40.0)),
            ((100.0, 0.0), (0.0, 50.0), pos2(112.0, -12.0), pos2(120.0, 35.0)),
            ((100.0, 50.0), (0.0, 0.0), pos2(112.0, 62.0), pos2(80.0, 95.0)),
            ((0.0, 50.0), (100.0, 0.0), pos2(-12.0, 62.0), pos2(-20.0, 15.0)),
        ];
        for ((gx, gy), (ox, oy), start, cur) in cases {
            let m = xf_total(XfKind::Rotate, B, start, cur, false, true);
            assert!(apply(&m, ox, oy).distance(Vec2::new(ox, oy)) < 1e-3, "opposite corner ({ox}, {oy}) stayed fixed");
            assert!(apply(&m, gx, gy).distance(Vec2::new(gx, gy)) > 1.0, "grabbed corner ({gx}, {gy}) moved");
            let expected = (cur.y - oy).atan2(cur.x - ox) - (start.y - oy).atan2(start.x - ox);
            let diff = (m.decompose().rotation - expected + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            assert!(diff.abs() < 1e-3, "angle matched sweep about ({ox}, {oy}): got {}, expected {expected}", m.decompose().rotation);
        }
        // Without Alt, a given transformation point stays fixed; with Alt, the opposite corner wins.
        let custom = pos2(20.0, 10.0);
        let plain = xf_total_about(XfKind::Rotate, B, Some(custom), pos2(112.0, 62.0), pos2(80.0, 95.0), false, false);
        assert!(apply(&plain, custom.x, custom.y).distance(Vec2::new(custom.x, custom.y)) < 1e-3, "custom pivot stays fixed without Alt");
        assert!(apply(&plain, 0.0, 0.0).distance(Vec2::new(0.0, 0.0)) > 1.0, "corner moves without Alt");
        let with_alt = xf_total_about(XfKind::Rotate, B, Some(custom), pos2(112.0, 62.0), pos2(80.0, 95.0), false, true);
        assert!(apply(&with_alt, 0.0, 0.0).distance(Vec2::new(0.0, 0.0)) < 1e-3, "opposite corner stays fixed with Alt");
        assert!(apply(&with_alt, custom.x, custom.y).distance(Vec2::new(custom.x, custom.y)) > 1.0, "custom pivot moves with Alt");
    }

    #[test]
    fn alt_shift_rotate_snaps_about_the_opposite_corner() {
        let start = pos2(112.0, 62.0);
        let cur = pos2(80.0, 105.0);
        let m = xf_total(XfKind::Rotate, B, start, cur, true, true);
        assert!(apply(&m, 0.0, 0.0).distance(Vec2::new(0.0, 0.0)) < 1e-3, "opposite corner stays fixed");
        assert!(apply(&m, 100.0, 50.0).distance(Vec2::new(100.0, 50.0)) > 1.0, "grabbed corner moves");
        let angle = m.decompose().rotation.to_degrees();
        assert!(angle.abs() > 1.0, "snapped to a non-zero step: {angle}");
        assert!((angle / 15.0 - (angle / 15.0).round()).abs() < 1e-3, "snapped to 15°: {angle}");
        let raw = ((cur.y.atan2(cur.x) - start.y.atan2(start.x)).to_degrees() / 15.0).round() * 15.0;
        let diff = (angle - raw + 180.0).rem_euclid(360.0) - 180.0;
        assert!(diff.abs() < 1e-3, "snapped angle {angle} matched {raw}");
    }

    #[test]
    fn dragging_the_top_edge_shears_sideways_about_the_bottom_edge() {
        // B is 100 x 50: dragging the top edge 10 right moves the top edge 10 right.
        let m = xf_total(XfKind::Skew { hx: 0, hy: -1 }, B, pos2(50.0, 0.0), pos2(60.0, 0.0), false, false);
        assert_eq!(apply(&m, 0.0, 0.0), Vec2::new(10.0, 0.0));
        assert_eq!(apply(&m, 0.0, 50.0), Vec2::new(0.0, 50.0), "the opposite edge stays put");
        assert!((m.determinant() - 1.0).abs() < 1e-5, "a shear keeps the area");
    }

    #[test]
    fn dragging_the_right_edge_shears_vertically_and_alt_pivots_on_the_centre() {
        let m = xf_total(XfKind::Skew { hx: 1, hy: 0 }, B, pos2(100.0, 25.0), pos2(100.0, 35.0), false, false);
        assert_eq!(apply(&m, 100.0, 0.0), Vec2::new(100.0, 10.0));
        assert_eq!(apply(&m, 0.0, 0.0), Vec2::new(0.0, 0.0));
        let m = xf_total(XfKind::Skew { hx: 1, hy: 0 }, B, pos2(100.0, 25.0), pos2(100.0, 35.0), false, true);
        assert_eq!(apply(&m, 50.0, 25.0), Vec2::new(50.0, 25.0), "centre stays put");
        assert_eq!(apply(&m, 100.0, 25.0), Vec2::new(100.0, 35.0));
    }

    #[test]
    fn zones() {
        let r = Rect::from_min_max(pos2(100.0, 100.0), pos2(300.0, 200.0));
        assert_eq!(xf_zone(r, pos2(300.0, 200.0)), Some(XfKind::Scale { hx: 1, hy: 1 }));
        assert_eq!(xf_zone(r, pos2(200.0, 100.0)), Some(XfKind::Scale { hx: 0, hy: -1 }));
        assert_eq!(xf_zone(r, pos2(150.0, 101.0)), Some(XfKind::Skew { hx: 0, hy: -1 }));
        assert_eq!(xf_zone(r, pos2(150.0, 199.0)), Some(XfKind::Skew { hx: 0, hy: 1 }));
        assert_eq!(xf_zone(r, pos2(99.0, 130.0)), Some(XfKind::Skew { hx: -1, hy: 0 }));
        assert_eq!(xf_zone(r, pos2(301.0, 130.0)), Some(XfKind::Skew { hx: 1, hy: 0 }));
        assert_eq!(xf_zone(r, pos2(312.0, 212.0)), Some(XfKind::Rotate));
        assert_eq!(xf_zone(r, pos2(200.0, 150.0)), Some(XfKind::Move));
        assert_eq!(xf_zone(r, pos2(500.0, 500.0)), None);
    }
}

#[cfg(test)]
mod pasteboard_tests {
    use super::*;
    use anicraft_engine::doc::Rgba;

    const BG: Rgba = Rgba { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };

    /// Every device pixel of `px` is in exactly one tile.
    fn covered_once(tiles: &[TileSpec], z: f32, px: [f32; 4]) {
        for y in (px[1] as i32..px[3] as i32).step_by(97) {
            for x in (px[0] as i32..px[2] as i32).step_by(89) {
                let (sx, sy) = ((x as f32 + 0.5) / z, (y as f32 + 0.5) / z);
                let n = tiles.iter().filter(|t| sx >= t.rect[0] && sx < t.rect[2] && sy >= t.rect[1] && sy < t.rect[3]).count();
                assert_eq!(n, 1, "pixel ({x}, {y}) is in {n} tiles");
            }
        }
    }

    #[test]
    fn the_pasteboard_gets_transparent_tiles_that_never_cross_the_stage_edge() {
        // A 1280 × 720 stage at 100 %, seen with 700 px of pasteboard on each side (#245).
        let (z, stage) = (1.0, (1280, 720));
        let view = [-700.0, -300.0, 1980.0, 1020.0];
        let tiles = tiles_for(z, stage, view, 0, Some(BG), true);
        covered_once(&tiles, z, view);
        for t in &tiles {
            let inside = t.rect[0] >= 0.0 && t.rect[1] >= 0.0 && t.rect[2] <= 1280.0 && t.rect[3] <= 720.0;
            let outside = t.rect[2] <= 0.0 || t.rect[0] >= 1280.0 || t.rect[3] <= 0.0 || t.rect[1] >= 720.0;
            assert!(inside ^ outside, "a tile straddles the stage edge: {:?}", t.rect);
            // The stage keeps its colour (and blends against it); the pasteboard is see-through.
            assert_eq!(t.view.background.is_some(), inside, "{:?}", t.rect);
            assert!(t.view.width <= TILE && t.view.height <= TILE);
        }
        // The stage's own tiles are the same with or without the pasteboard.
        let clipped = tiles_for(z, stage, view, 0, Some(BG), false);
        let rects = |ts: &[TileSpec], f: fn(&TileSpec) -> bool| {
            let mut v: Vec<[i32; 4]> = ts.iter().filter(|t| f(t)).map(|t| t.rect.map(|c| c as i32)).collect();
            v.sort_unstable();
            v
        };
        assert_eq!(rects(&tiles, |t| t.view.background.is_some()), rects(&clipped, |_| true));
        // Clipped (#251), nothing is drawn off the stage.
        assert!(clipped.iter().all(|t| t.rect[0] >= 0.0 && t.rect[1] >= 0.0 && t.rect[2] <= 1280.0 && t.rect[3] <= 720.0));
        covered_once(&clipped, z, [0.0, 0.0, 1280.0, 720.0]);
    }

    fn drag_across_stage_edge(app: &mut App, ctx: &egui::Context, gpu: bool) {
        use egui::{Event, PointerButton};
        use std::time::{Duration, Instant};

        app.view.fit = false;
        app.view.zoom = 0.65;
        app.view.clip_to_stage = false;
        app.prefs.render_mode = RenderMode::Immediate;
        app.s.execute("draw.rect", &json!({"x": 110, "y": 130, "w": 96, "h": 72, "fill": "#e84539", "stroke": null})).unwrap();
        app.s.execute("modify.convert_to_symbol", &json!({"name": "Stage edge fixture"})).unwrap();
        app.s.execute("symbol.set_kind", &json!({"kind": "movie_clip"})).unwrap();
        let frame = |app: &mut App, events| {
            app.shot.as_mut().unwrap().frames = 0;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
            out
        };
        let started = Instant::now();
        loop {
            frame(app, vec![]);
            if app.stage_cache.ready.0 == app.stage_cache.ready.1 && app.stage_cache.drawn_by.as_ref().is_some_and(|(used_gpu, _)| *used_gpu == gpu) {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(90), "stage renderer did not start");
            std::thread::sleep(Duration::from_millis(10));
        }
        let zoom = app.view.zoom;
        let size = vec2(app.s.doc.stage.width as f32, app.s.doc.stage.height as f32);
        let raw = app.stage_cache.canvas.center() + app.view.pan - size * zoom * 0.5;
        let origin = pos2(raw.x.round(), raw.y.round());
        let at = |x, y| origin + vec2(x, y) * zoom;
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        let exterior = |t: &TileTex| t.rect[2] == 0.0 && t.rect[1] == 0.0;
        let glow = json!({"type": "glow", "blur_x": 18, "blur_y": 18, "strength": 2, "quality": 3});
        let shadow = json!({"type": "drop_shadow", "blur_x": 16, "blur_y": 16, "distance": 20, "angle": 180, "quality": 3});
        for (label, filters) in [
            ("unfiltered", vec![]), ("glow", vec![glow.clone()]), ("shadow", vec![shadow.clone()]), ("both", vec![glow.clone(), shadow]),
        ] {
            app.stage_cache.forget_document();
            app.prefs.render_mode = RenderMode::Immediate;
            app.s.execute("element.set_filters", &json!({"filters": filters})).unwrap();
            frame(app, vec![]);
            let steps = app.s.history_len();
            let mut previous_exterior = None;
            let mut frame_ms = Vec::new();
            let mut pending_frames = 0;
            for (x, y) in [(8.0, 130.0), (230.0, 285.0), (8.0, 380.0), (220.0, 220.0)] {
                let from = app.s.selection_bounds().center();
                let from = at(from.x, from.y);
                let to = at(x, y);
                assert!(app.stage_cache.canvas.contains(from) && app.stage_cache.canvas.contains(to));
                frame(app, vec![Event::PointerMoved(from)]);
                frame(app, vec![button(from, true)]);
                app.prefs.render_mode = RenderMode::Auto;
                for fraction in [0.25, 0.5, 0.75, 1.0] {
                    let now = Instant::now();
                    frame(app, vec![Event::PointerMoved(from.lerp(to, fraction))]);
                    frame_ms.push(now.elapsed().as_secs_f64() * 1000.0);
                    pending_frames += usize::from(app.stage_cache.ready.0 < app.stage_cache.ready.1);
                }
                // Settle each drag so we can inspect the rendered exterior tile.
                app.prefs.render_mode = RenderMode::Immediate;
                frame(app, vec![button(to, false)]);
                assert!(!app.s.array_preview_active() && app.s.selection.len() == 1);
                assert!((app.s.selection_bounds().center().x - x).abs() < 2.0, "{label}: drag did not reach {x}");
                let slot = app.stage_cache.tiles.iter().enumerate().filter(|(_, t)| exterior(t)).max_by_key(|(_, t)| t.used).unwrap().0;
                let tile = &app.stage_cache.tiles[slot];
                let image = app.stage_cache.service.as_ref().unwrap().cached(tile.key).unwrap();
                assert_eq!(image.gpu, gpu, "{label}: {:?}", image.fallback);
                if !gpu {
                    assert_eq!(image.rgba_premul.as_chunks::<4>().0.iter().any(|px| px[3] != 0), x < 10.0, "{label}: exterior tile at x={x}");
                }
                if x < 10.0 {
                    previous_exterior = Some(app.stage_cache.tiles.swap_remove(slot));
                }
            }
            assert_eq!(app.s.history_len(), steps + 4, "{label}: one Undo per drag");
            let after = app.s.doc.clone();
            app.s.undo().unwrap();
            assert_ne!(app.s.doc, after);
            app.s.redo().unwrap();
            assert_eq!(app.s.doc, after);
            frame_ms.sort_by(f64::total_cmp);
            eprintln!("{label} ({}) Auto pointer frames p50 {:.2} ms, max {:.2} ms, tiles pending on {pending_frames}/16",
                if gpu { "GPU" } else { "CPU" }, frame_ms[8], frame_ms[15]);

            // Present the previous crossing and the new position as a partial view.
            // A settled view drops the previous textures, so keep one real tile from
            // the immediately preceding crossing to control when its replacement arrives.
            let current_slot = app.stage_cache.tiles.iter().position(exterior).unwrap();
            let current = app.stage_cache.tiles.swap_remove(current_slot);
            let previous = previous_exterior.unwrap();
            assert_eq!(previous.rect, current.rect);
            assert_ne!(previous.set, current.set);
            let (old_id, current_id) = (previous.tex.id(), current.tex.id());
            let inside = app.stage_cache.tiles.iter().position(|t| t.rect[0] == 0.0 && t.rect[1] == 0.0).unwrap();
            app.stage_cache.tiles.swap_remove(inside);
            app.stage_cache.tiles.push(previous);

            app.prefs.render_mode = RenderMode::Background;
            let draws = |out: &egui::FullOutput, id| {
                out.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Mesh(m) if m.texture_id == id))
            };
            app.stage_cache.service.as_ref().unwrap().forget_pictures();
            let out = frame(app, vec![]);
            assert!(draws(&out, old_id), "{label}: the missing exterior tile should use its placeholder");

            app.stage_cache.tiles.push(current);
            app.stage_cache.service.as_ref().unwrap().forget_pictures();
            let out = frame(app, vec![]);
            assert!(app.stage_cache.ready.0 < app.stage_cache.ready.1, "test needs a pending interior tile");
            assert!(draws(&out, current_id), "{label}: the current transparent tile must be painted");
            assert!(!draws(&out, old_id), "{label}: an old exterior fragment was painted under the current tile");
        }
    }

    #[test]
    fn ordinary_stage_drag_does_not_paint_old_pasteboard_fragments() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.prefs.stage_renderer = crate::prefs::StageRenderer::Cpu;
        drag_across_stage_edge(&mut app, &ctx, false);
    }

    #[cfg(gpu_stage)]
    #[test]
    #[ignore = "requires a native hardware GPU"]
    fn ordinary_gpu_stage_drag_does_not_paint_old_pasteboard_fragments() {
        let textures = crate::array_panel::test_window_device();
        eprintln!("{} ({:?})", textures.adapter.get_info().name, textures.adapter.get_info().backend);
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.stage_cache.gpu.set_window_device(Some(&textures));
        app.prefs.stage_renderer = crate::prefs::StageRenderer::Gpu;
        drag_across_stage_edge(&mut app, &ctx, true);
    }

    #[test]
    fn ordinary_stage_zoom_keeps_transparent_artwork_until_tiles_arrive() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.prefs.stage_renderer = crate::prefs::StageRenderer::Cpu;
        app.prefs.render_mode = RenderMode::Immediate;
        app.view.fit = false;
        app.view.zoom = 0.75;
        app.view.clip_to_stage = true;
        app.s.execute("view.grid_set", &json!({"show": true, "over_objects": false})).unwrap();
        app.s.execute("draw.rect", &json!({"x": 120, "y": 130, "w": 96, "h": 72, "fill": "#e84539", "stroke": null})).unwrap();
        let frame = |app: &mut App| {
            app.shot.as_mut().unwrap().frames = 0;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
            out
        };
        let mesh = |out: &egui::FullOutput, id| {
            out.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Mesh(m) if m.texture_id == id => Some(m.calc_bounds()),
                _ => None,
            })
        };
        let artwork_tile = |t: &TileTex| t.rect[0] == 0.0 && t.rect[1] == 0.0;
        let settled = frame(&mut app);
        assert_eq!(app.stage_cache.ready.0, app.stage_cache.ready.1);
        let old = app.stage_cache.tiles.iter().find(|t| artwork_tile(t)).unwrap();
        assert!(!old.opaque);
        let image = app.stage_cache.service.as_ref().unwrap().wait_for(old.key, 1000).unwrap();
        assert!(image.rgba_premul.as_chunks::<4>().0.iter().any(|px| px[3] != 0));
        let old_id = old.tex.id();
        let old_rect = old.rect;
        let old_width = mesh(&settled, old_id).unwrap().width();
        let old_scale = app.stage_cache.last_scale;

        app.view.zoom = 1.25;
        let zooming = frame(&mut app);
        assert!(matches!(app.stage_cache.ready, (0, needed) if needed > 1));
        assert!(mesh(&zooming, old_id).expect("the old artwork tile should be painted during zoom").width() > old_width);

        // The zoom has stopped changing, but the background worker still owes us its first tile.
        app.stage_cache.service.as_ref().unwrap().forget_pictures();
        let pending = frame(&mut app);
        assert_eq!(app.stage_cache.ready.0, 0);
        assert!(mesh(&pending, old_id).is_some());

        let old = app.stage_cache.tiles.swap_remove(app.stage_cache.tiles.iter().position(artwork_tile).unwrap());
        app.stage_cache.shown_state = None;
        frame(&mut app);
        let current = app.stage_cache.tiles.iter().find(|t| artwork_tile(t)).unwrap();
        assert!(!current.opaque);
        assert_ne!(current.rect, old_rect);
        let current_id = current.tex.id();

        // Return to this zoom with just one current tile cached.
        app.stage_cache.tiles.retain(|t| t.tex.id() == current_id);
        app.stage_cache.tiles.push(old);
        app.stage_cache.last_scale = old_scale;
        let partial = frame(&mut app);
        assert!(matches!(app.stage_cache.ready, (1, needed) if needed > 1));
        assert!(mesh(&partial, current_id).is_some());
        assert!(mesh(&partial, old_id).is_none(), "the scaled old tile must not show through the replacement");

        app.stage_cache.shown_state = None;
        frame(&mut app);
        assert_eq!(app.stage_cache.ready.0, app.stage_cache.ready.1);
        assert!(app.stage_cache.tiles.iter().all(|t| t.tex.id() != old_id), "the completed view must evict the old zoom's textures");
    }


    #[test]
    fn complete_stage_view_keeps_a_reused_array_tile_across_picture_sets() {
        let ctx = egui::Context::default();
        ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::MIN);
        let mut s = anicraft_engine::Session::default();
        s.doc.stage.width = 2 * TILE;
        s.doc.stage.height = 256;
        s.aids.show_grid = false;
        // The right tile has artwork that the Array never touches.
        s.execute("draw.rect", &json!({"x": 620, "y": 80, "w": 60, "h": 40, "fill": "#ff0000", "stroke": null})).unwrap();
        s.execute("draw.rect", &json!({"x": 100, "y": 80, "w": 24, "h": 14, "fill": "#0000ff", "stroke": null})).unwrap();
        s.execute("modify.convert_to_symbol", &json!({"name": "Array source"})).unwrap();
        let mut app = App::with_context(&ctx, s, Some(std::path::PathBuf::from("unused.png")));
        app.prefs.stage_renderer = crate::prefs::StageRenderer::Cpu;
        app.prefs.render_mode = RenderMode::Immediate;
        app.view.fit = false;
        app.view.zoom = 1.0;
        app.view.clip_to_stage = true;
        app.stage_cache.service = Some(RenderService::without_thread(32 * 1024 * 1024));

        let frame = |app: &mut App, needed| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 640.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| show(app, ui));
            out.textures_delta.clear();
            assert_eq!(app.stage_cache.ready, (needed, needed), "all visible jobs were ready before picture-set pruning");
            out
        };
        let painted = |out: &egui::FullOutput, id| out.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Mesh(mesh) if mesh.texture_id == id)
        });
        let right = |app: &App| app.stage_cache.tiles.iter().find(|t| t.rect[0] == TILE as f32).map(|t| (t.key, t.set, t.tex.id()));

        frame(&mut app, 2);
        let ordinary = right(&app).unwrap();
        app.s.execute("element.translate", &json!({"dx": 8, "dy": 0})).unwrap();
        let edited = frame(&mut app, 2);
        let updated = right(&app).unwrap();
        assert_ne!(updated.0, ordinary.0, "ordinary tiles are keyed by document state");
        assert!(painted(&edited, updated.2));
        assert!(app.stage_cache.tiles.iter().all(|t| t.set != ordinary.1), "prune obsolete ordinary textures");

        let mut params = json!({"mode": "linear", "count": 3, "start_x": 120, "start_y": 100, "dx": 32, "dy": 0});
        app.s.preview_array(&params).unwrap();
        frame(&mut app, 2);
        let generation = app.s.array_translation_generation().unwrap();
        let reused = right(&app).unwrap();
        for dx in [72, 110] {
            let state = app.s.state;
            let left = app.stage_cache.tiles.iter().find(|t| t.rect[0] == 0.0).unwrap().key;
            params["dx"] = json!(dx);
            app.s.preview_array(&params).unwrap();
            assert_ne!(app.s.state, state);
            assert_eq!(app.s.array_translation_generation(), Some(generation));
            let edited = frame(&mut app, 2);
            let changed = app.stage_cache.tiles.iter().find(|t| t.rect[0] == 0.0).unwrap();
            assert_ne!(changed.key, left, "the tile intersecting moved copies needs a new key");
            assert_ne!(changed.set, reused.1, "the visible jobs now belong to a newer picture set");
            assert!(painted(&edited, changed.tex.id()), "the edited tile must be painted");
            assert!(painted(&edited, reused.2), "the ready right tile must be painted even though its set is older");
            assert_eq!(right(&app), Some(reused));
            assert_eq!(app.stage_cache.tiles.len(), app.stage_cache.ready.1, "superseded textures must be pruned");
        }

        // A pan that hides the right tile ends its cross-set retention.
        app.view.pan.x += 700.0;
        let panned = frame(&mut app, 1);
        assert!(!painted(&panned, reused.2));
        assert!(right(&app).is_none());
    }

    #[test]
    fn ordinary_stage_grid_off_keeps_one_placeholder_until_opaque_replacement() {
        let ctx = egui::Context::default();
        ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::MIN);
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.prefs.stage_renderer = crate::prefs::StageRenderer::Cpu;
        app.prefs.render_mode = RenderMode::Background;
        app.view.fit = false;
        app.view.zoom = 0.75;
        app.view.clip_to_stage = true;
        app.s.execute("view.grid_set", &json!({"show": true, "over_objects": false})).unwrap();
        app.s.execute("draw.rect", &json!({"x": 120, "y": 130, "w": 96, "h": 72, "fill": "#e84539", "stroke": null})).unwrap();

        let frame = |app: &mut App| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| show(app, ui));
            out.textures_delta.clear();
            out
        };
        let draws = |out: &egui::FullOutput, id| {
            out.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Mesh(m) if m.texture_id == id)).count()
        };

        let bytes = 32 * 1024 * 1024;
        app.stage_cache.service = Some(RenderService::without_thread(bytes));
        let settled = frame(&mut app);
        assert!(matches!(app.stage_cache.ready, (ready, needed) if ready == needed && needed > 1));
        let art = app.stage_cache.tiles.iter().find(|t| t.rect[0] == 0.0 && t.rect[1] == 0.0).unwrap();
        assert!(!art.opaque);
        let (rect, old_id) = (art.rect, art.tex.id());
        assert_eq!(draws(&settled, old_id), 1);
        let zoom = app.stage_cache.last_scale.unwrap();
        let stage_px = ((app.s.doc.stage.width as f32 * zoom).ceil() as u32, (app.s.doc.stage.height as f32 * zoom).ceil() as u32);
        let px = rect.map(|v| (v * zoom).round());

        // Keep another transparent texture for the same rectangle, as after a nearby edit.
        let pic = app.s.stage_picture();
        let transparent = tiles_for(zoom, stage_px, px, 0, None, false).remove(0);
        let mut older = anicraft_engine::render_service::render_job(&make_job_for(0, pic.state, &pic.doc, pic.frame, transparent.view, None));
        assert!(older.rgba_premul.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0));
        older.key = !older.key;
        assert!(app.stage_cache.upload(&ctx, &older, &transparent, &[], false).is_none());
        let duplicate_id = app.stage_cache.tiles.last().unwrap().tex.id();

        app.s.execute("view.grid_set", &json!({"show": false})).unwrap();
        let svc = RenderService::new(bytes, None);
        assert!(svc.has_thread());
        app.stage_cache.service = Some(svc);
        let pending = frame(&mut app);
        assert_eq!(app.stage_cache.last_scale, Some(zoom));
        assert_eq!(app.stage_cache.ready.0, 0);
        assert_eq!(draws(&pending, old_id) + draws(&pending, duplicate_id), 1, "artwork must remain visible exactly once while the opaque tile is missing");

        let pic = app.s.stage_picture();
        let opaque = tiles_for(zoom, stage_px, px, 0, Some(pic.doc.stage.background), false).remove(0);
        let job = make_job_for(0, pic.state, &pic.doc, pic.frame, opaque.view, None);
        // Install just one finished replacement so the other tiles still need placeholders.
        let svc = RenderService::new(bytes, None);
        assert!(svc.has_thread());
        let replacement = svc.render_now(job);
        let key = replacement.key;
        app.stage_cache.service = Some(svc);
        let partial = frame(&mut app);
        assert_eq!(app.stage_cache.ready.0, 1);
        let current = app.stage_cache.tiles.iter().find(|t| t.key == key).unwrap();
        assert!(current.opaque);
        assert_eq!(draws(&partial, current.tex.id()), 1);
        assert_eq!(draws(&partial, old_id) + draws(&partial, duplicate_id), 0, "a ready replacement removes both old candidates");
    }

    #[test]
    fn ordinary_stage_composites_pixels_across_partial_fallback_overlap() {
        let (clear, red, green, blue, white) = (Color32::TRANSPARENT, Color32::RED, Color32::GREEN, Color32::BLUE, Color32::WHITE);
        for (label, background, opaque_count, replacement, expected) in [
            ("partial opaque", BG, 1, false, [green, red, red, red]),
            ("multiple opaque", BG, 2, false, [green, blue, red, red]),
            ("complete opaque", BG, 4, false, [green, blue, green, blue]),
            ("ready opaque", BG, 2, true, [white; 4]),
            ("transparent background", Rgba { a: 0.0, ..BG }, 2, false, [red; 4]),
            ("ready transparent", Rgba { a: 0.0, ..BG }, 2, true, [blue, clear, clear, clear]),
        ] {
            let ctx = egui::Context::default();
            ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::MIN);
            let mut session = anicraft_engine::Session::default();
            session.doc.stage.height = 1280;
            session.doc.stage.background = background;
            let mut app = App::with_context(&ctx, session, Some(std::path::PathBuf::from("unused.png")));
            app.prefs.stage_renderer = crate::prefs::StageRenderer::Cpu;
            app.view.fit = false;
            app.view.zoom = 0.5;
            app.view.clip_to_stage = true;
            // Seed the textures left by an incomplete grid-under zoom. A frame with changed
            // scale skips render requests, so readiness depends only on the textures we install.
            app.stage_cache.last_scale = Some(1.0);
            let mut cache_tile = |key, spec: &TileSpec, pixels: Vec<Color32>| {
                let size = if pixels.len() == 1 { [1, 1] } else { [2, 2] };
                let tex = ctx.load_texture("stage overlap fixture", egui::ColorImage::new(size, pixels), egui::TextureOptions::NEAREST);
                app.stage_cache.tiles.push(TileTex {
                    key, frame: 0, set: 0, rect: spec.rect, scale: spec.view.transform.m[0], opaque: spec.opaque(), array: false,
                    tex: TileImage::Uploaded(tex), used: key,
                });
            };
            let old = tiles_for(0.5, (640, 640), [0.0, 0.0, 512.0, 512.0], 0, None, false).remove(0);
            cache_tile(1, &old, vec![red]);
            // Each old opaque texture covers a quarter of the matching transparent tile.
            for (i, (x, y, color)) in [(0.0, 0.0, green), (512.0, 0.0, blue), (0.0, 512.0, green), (512.0, 512.0, blue)].into_iter().take(opaque_count).enumerate() {
                let opaque = tiles_for(1.0, (1280, 1280), [x, y, x + 512.0, y + 512.0], 0, Some(BG), false).remove(0);
                cache_tile(i as u64 + 2, &opaque, vec![color]);
            }
            if replacement {
                let current = tiles_for(0.5, (640, 640), [0.0, 0.0, 512.0, 512.0], 0, Some(background), false).remove(0);
                let pic = app.s.stage_picture();
                let job = make_job_for(0, pic.state, &pic.doc, pic.frame, current.view, None);
                let pixels = if current.opaque() { vec![white] } else { vec![blue, clear, clear, clear] };
                cache_tile(job.key, &current, pixels);
            }

            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 900.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| show(&mut app, ui));
            let top_left = app.stage_cache.canvas.center() - vec2(320.0, 320.0);
            let origin = pos2(top_left.x.round(), top_left.y.round());
            // Composite the stage texture meshes at four device-pixel centres. The painter
            // maps the full texture onto each mesh, and the fixture texels are solid or clear.
            let actual = [vec2(64.5, 64.5), vec2(320.5, 64.5), vec2(64.5, 320.5), vec2(320.5, 320.5)].map(|offset| {
                let point = origin + offset;
                let mut pixel = clear;
                for shape in &out.shapes {
                    if !shape.clip_rect.contains(point) {
                        continue;
                    }
                    let egui::Shape::Mesh(mesh) = &shape.shape else { continue };
                    let bounds = mesh.calc_bounds();
                    if !bounds.contains(point) || !app.stage_cache.tiles.iter().any(|t| t.tex.id() == mesh.texture_id) {
                        continue;
                    }
                    let delta = &out.textures_delta.set[&mesh.texture_id][0];
                    let egui::ImageData::Color(image) = &delta.image;
                    let x = ((point.x - bounds.min.x) / bounds.width() * image.width() as f32) as usize;
                    let y = ((point.y - bounds.min.y) / bounds.height() * image.height() as f32) as usize;
                    let texel = image[(x, y)];
                    if texel.is_opaque() {
                        pixel = texel;
                    }
                }
                pixel
            });
            out.textures_delta.clear();
            assert!(matches!(app.stage_cache.ready, (ready, needed) if ready == usize::from(replacement) && needed > 1));
            assert_eq!(actual, expected, "{label} tile pixels");
        }
    }


    #[test]
    fn pasteboard_tiles_work_far_away_zoomed_and_stay_bounded() {
        // Zoomed in, looking only at the pasteboard, left of and below the stage.
        let tiles = tiles_for(4.0, (2000, 1000), [-5000.0, 1500.0, -3000.0, 2600.0], 1, Some(BG), true);
        assert!(!tiles.is_empty());
        assert!(tiles.iter().all(|t| t.view.background.is_none()));
        covered_once(&tiles, 4.0, [-5000.0, 1500.0, -3000.0, 2600.0]);
        // A wild view (zoomed far out on a huge canvas) still makes a bounded number of tiles.
        let n = tiles_for(1.0, (100, 100), [-1e12, -1e12, 1e12, 1e12], 1, Some(BG), true).len();
        assert!(n <= (2 * MAX_TILES_PER_AXIS + 1).pow(2), "{n} tiles");
        // Clipped and looking away from the stage: nothing to draw.
        assert!(tiles_for(1.0, (100, 100), [-900.0, -900.0, -10.0, -10.0], 0, Some(BG), false).is_empty());
    }
}

/// The artwork that hides selection stipple is found once a frame and only where it covers
/// something selected; `selection_overlay_cost` measures the whole overlay
/// (`cargo test selection_overlay_cost -- --ignored --nocapture`).
#[cfg(test)]
mod occluder_tests {
    use super::*;

    #[test]
    fn occluders_are_outlined_once_and_only_where_they_cover() {
        let mut s = anicraft_engine::Session::new(anicraft_engine::doc::Document::default());
        // Two squares apart, then one over the first's corner.
        for (x, y) in [(0, 0), (300, 0), (50, 50)] {
            let p = json!({"x": x, "y": y, "w": 100, "h": 100, "fill": "#ff0000", "stroke": null, "object": true});
            assert!(s.execute("draw.rect", &p).is_ok());
        }
        let dl = s.display_list();
        assert_eq!(dl.items.len(), 3);
        let clip = Rect::from_min_max(pos2(-100.0, -100.0), pos2(1000.0, 1000.0));
        let mut occluders = Occluders::new(&dl.items, &Affine::IDENTITY, clip, GAP);
        let square = |x: f32| vec![Rect::from_min_max(pos2(x, 0.0), pos2(x + 100.0, 100.0))];
        let area = |spans: &[Rect]| spans.iter().map(|r| r.area()).sum::<f32>();
        // The first square is under the third's corner: a quarter of it is hidden.
        for _ in 0..3 {
            let mut spans = square(0.0);
            occluders.exclude(&mut spans, 1);
            assert!((area(&spans) - 7500.0).abs() < 150.0, "{}", area(&spans));
        }
        assert_eq!(occluders.built, 1, "the square between them is never outlined, the one on top once");
        // Nothing is over the second square, and nothing more is outlined to find that out.
        let mut spans = square(300.0);
        occluders.exclude(&mut spans, 2);
        assert_eq!((spans, occluders.built), (square(300.0), 1));
        // Artwork that fades with a group or is clipped hides nothing.
        let mut faded = dl.items.clone();
        if let Some(top) = faded.last_mut() {
            top.group = Some(0);
        }
        let mut spans = square(0.0);
        Occluders::new(&faded, &Affine::IDENTITY, clip, GAP).exclude(&mut spans, 1);
        assert_eq!(spans, square(0.0));
    }

    /// Artwork on a masked layer hides the stipple under it only where its mask shows it
    /// (the idea of outside PR #404's follow-up); under a soft mask it hides nothing, since
    /// how much shows there is not a yes or no.
    #[test]
    fn masked_artwork_hides_only_what_its_mask_shows() {
        let scene = |mask_mode: Option<&str>| {
            let mut s = anicraft_engine::Session::new(anicraft_engine::doc::Document::default());
            let run = |s: &mut anicraft_engine::Session, id: &str, p: serde_json::Value| s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"));
            let rect = |x: i32, w: i32, fill: &str| json!({"x": x, "y": 0, "w": w, "h": 100, "fill": fill, "stroke": null, "object": true});
            // Below: what is selected. Above it: an opaque square, seen through a mask that
            // shows its left half.
            run(&mut s, "draw.rect", rect(0, 100, "#00ff00"));
            let art = run(&mut s, "layer.new", json!({}))["layer"].as_u64().unwrap_or(0);
            run(&mut s, "draw.rect", rect(0, 100, "#ff0000"));
            let mask = run(&mut s, "layer.new", json!({}))["layer"].as_u64().unwrap_or(0);
            run(&mut s, "draw.rect", rect(0, 50, "#000000"));
            let mut props = json!({"layer": mask, "type": "mask"});
            if let Some(mode) = mask_mode {
                props["mask"] = json!(mode);
            }
            run(&mut s, "layer.set_properties", props);
            run(&mut s, "layer.set_properties", json!({"layer": art, "type": "masked"}));
            s.display_list()
        };
        let clip = Rect::from_min_max(pos2(-100.0, -100.0), pos2(1000.0, 1000.0));
        let square = vec![Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 100.0))];
        let area = |spans: &[Rect]| spans.iter().map(|r| r.area()).sum::<f32>();
        let dl = scene(None);
        assert!(dl.items.iter().any(|i| i.clip.is_some()) && dl.items.iter().any(|i| i.masks.is_some()), "a masked item and its mask");
        let mut occluders = Occluders::of(&dl, &Affine::IDENTITY, clip, GAP);
        for _ in 0..3 {
            let mut spans = square.clone();
            occluders.exclude(&mut spans, 1);
            assert!((area(&spans) - 5000.0).abs() < 150.0, "the half the mask shows is hidden: {}", area(&spans));
            assert!(spans.iter().all(|r| r.left() >= 49.0), "and it is the left half: {spans:?}");
        }
        assert_eq!(occluders.built, 2, "the mask and the square, each outlined once");
        // Without the list's masks (or under a soft mask) masked artwork hides nothing.
        let mut spans = square.clone();
        Occluders::new(&dl.items, &Affine::IDENTITY, clip, GAP).exclude(&mut spans, 1);
        assert_eq!(spans, square);
        let soft = scene(Some("alpha"));
        let mut spans = square.clone();
        Occluders::of(&soft, &Affine::IDENTITY, clip, GAP).exclude(&mut spans, 1);
        assert!((area(&spans) - 10_000.0).abs() < 1.0, "{}", area(&spans));
    }

    #[test]
    #[ignore = "a measurement, not a check"]
    fn selection_overlay_cost() {
        let ctx = egui::Context::default();
        let session = anicraft_engine::Session::new(anicraft_engine::doc::Document::default());
        let mut app = App::with_context(&ctx, session, Some(std::path::PathBuf::from("unused.png")));
        app.tool = Tool::Select;
        for i in 0..144 {
            let (x, y) = (20 + (i % 12) * 40, 20 + (i / 12) * 30);
            app.run("draw.rect", json!({"x": x, "y": y, "w": 30, "h": 22, "fill": "#3366ff", "stroke": "#000000", "stroke_width": 2, "object": false}));
        }
        app.run("edit.deselect", json!({}));
        let input = || egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), ..Default::default() };
        let frames = |app: &mut App| {
            for _ in 0..3 {
                ctx.run_ui(input(), |ui| app.frame(ui)).textures_delta.clear();
            }
            let t = std::time::Instant::now();
            for _ in 0..5 {
                ctx.run_ui(input(), |ui| app.frame(ui)).textures_delta.clear();
            }
            t.elapsed().as_secs_f64() * 1000.0 / 5.0
        };
        let idle = frames(&mut app);
        app.run("edit.select_all", json!({}));
        let pieces = app.s.selection.len();
        let selected = frames(&mut app);
        println!("{pieces} raw pieces: {idle:.2} ms a frame unselected, {selected:.2} ms selected");
        // The same drawing under an opaque sheet seen through a mask of 48 shapes.
        app.run("edit.deselect", json!({}));
        let art = app.run("layer.new", json!({})).and_then(|v| v["layer"].as_u64()).unwrap_or(0);
        app.run("draw.rect", json!({"x": 0, "y": 0, "w": 520, "h": 400, "fill": "#ffcc00", "stroke": null, "object": true}));
        let mask = app.run("layer.new", json!({})).and_then(|v| v["layer"].as_u64()).unwrap_or(0);
        for i in 0..48 {
            app.run("draw.oval", json!({"x": 10 + (i % 8) * 60, "y": 10 + (i / 8) * 60, "w": 50, "h": 50, "fill": "#000000", "stroke": null, "object": true}));
        }
        app.run("layer.set_properties", json!({"layer": mask, "type": "mask"}));
        app.run("layer.set_properties", json!({"layer": art, "type": "masked"}));
        app.run("edit.deselect", json!({}));
        let idle = frames(&mut app);
        let first = app.s.timeline().layers.last().map(|l| l.id.0).unwrap_or(0);
        app.run("layer.select", json!({"layer": first}));
        app.run("edit.select_all", json!({}));
        let selected = frames(&mut app);
        println!("under a masked sheet ({} selected): {idle:.2} ms a frame unselected, {selected:.2} ms selected", app.s.selection.len());
    }
}

#[cfg(test)]
mod pointer_tests {
    use super::*;
    use egui::{Event, PointerButton};

    fn run_frame(ctx: &egui::Context, app: &mut App, time: f64, events: Vec<Event>) {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), time: Some(time), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| app.frame(ui));
        out.textures_delta.clear();
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }

    /// A raw rectangle with an outline, nothing selected, the Selection tool; where the stage
    /// point `(x, y)` is on screen.
    fn scene() -> (App, egui::Context, impl Fn(f32, f32) -> Pos2) {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::new(anicraft_engine::doc::Document::default()), Some(std::path::PathBuf::from("unused.png")));
        app.tool = Tool::Select;
        app.s.style.object_drawing = false;
        app.run("draw.rect", json!({"x": 100, "y": 100, "w": 200, "h": 120, "fill": "#ff0000", "stroke": "#000000", "stroke_width": 3}));
        app.run("edit.deselect", json!({}));
        for i in 0..3 {
            run_frame(&ctx, &mut app, i as f64 * 0.1, Vec::new());
        }
        let size = vec2(app.s.doc.stage.width as f32, app.s.doc.stage.height as f32);
        let origin = app.stage_cache.canvas.center() + app.view.pan - size * app.view.zoom * 0.5;
        let zoom = app.view.zoom;
        (app, ctx, move |x, y| origin + vec2(x, y) * zoom)
    }

    #[test]
    fn clicking_small_adjoining_fills_matches_hover_at_high_zoom() {
        for tool in [Tool::Select, Tool::Transform, Tool::Subselect] {
            for zoom in [5.06, 16.0, 25.05] {
                let (mut app, ctx, _) = scene();
                app.tool = tool;
                for (x, color) in [(400, "#00ff00"), (402, "#0000ff")] {
                    app.run("draw.rect", json!({"x": x, "y": 100, "w": 2, "h": 8, "fill": color, "stroke": null, "object": true}));
                }
                app.run("edit.deselect", json!({}));
                let size = vec2(app.s.doc.stage.width as f32, app.s.doc.stage.height as f32);
                app.view.zoom = zoom;
                app.view.pan = (size * 0.5 - vec2(401.5, 104.0)) * app.view.zoom;
                run_frame(&ctx, &mut app, 0.5, Vec::new());
                let p = app.stage_cache.canvas.center();
                let at = Vec2::new(401.5, 104.0);
                let (layer, inside) = app.s.hit_test(at, 0.0).unwrap();
                assert_eq!(app.s.hit_test(at, pick_slop(zoom)), Some((layer, inside)));
                run_frame(&ctx, &mut app, 1.0, vec![Event::PointerMoved(p)]);
                run_frame(&ctx, &mut app, 1.05, vec![button(p, true)]);
                run_frame(&ctx, &mut app, 1.1, vec![button(p, false)]);
                assert!(app.s.selection.contains(layer, inside));
                assert_eq!(app.s.selection.len(), 1);
            }
        }
    }

    /// #1023: the menu of an empty spot offers Document Settings; artwork keeps its own menu.
    #[test]
    fn right_clicking_the_empty_stage_offers_document_settings() {
        let (mut app, ctx, at) = scene();
        ctx.enable_accesskit();
        let mut t = 1.0;
        let mut frame = |app: &mut App, events: Vec<Event>| {
            t += 0.1;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), time: Some(t), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.map(|u| u.nodes).unwrap_or_default()
        };
        let secondary = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
        // The middle of the menu item whose name starts with `name`.
        let find = |nodes: &[(egui::accesskit::NodeId, egui::accesskit::Node)], name: &str| {
            let item = nodes.iter().find(|(_, n)| n.role() == egui::accesskit::Role::Button && n.label().is_some_and(|l| l.starts_with(name)));
            item.and_then(|(_, n)| n.bounds()).map(|b| pos2((b.x0 + b.x1) as f32 * 0.5, (b.y0 + b.y1) as f32 * 0.5))
        };

        // On the rectangle's fill: the selection's menu, without it.
        let p = at(200.0, 160.0);
        frame(&mut app, vec![Event::PointerMoved(p)]);
        frame(&mut app, vec![secondary(p, true)]);
        frame(&mut app, vec![secondary(p, false)]);
        let nodes = frame(&mut app, Vec::new());
        assert!(find(&nodes, "Cut").is_some(), "the artwork's menu is open");
        assert!(find(&nodes, "Document Settings").is_none());
        frame(&mut app, vec![Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        frame(&mut app, Vec::new());

        let p = at(450.0, 350.0);
        frame(&mut app, vec![Event::PointerMoved(p)]);
        frame(&mut app, vec![secondary(p, true)]);
        frame(&mut app, vec![secondary(p, false)]);
        let nodes = frame(&mut app, Vec::new());
        let item = find(&nodes, "Document Settings").expect("the empty stage's menu has Document Settings");
        assert!(app.doc_settings.is_none());
        frame(&mut app, vec![Event::PointerMoved(item)]);
        frame(&mut app, vec![button(item, true)]);
        frame(&mut app, vec![button(item, false)]);
        assert!(app.doc_settings.is_some(), "choosing it opens the dialog");
    }

    /// #343 (P-017): the first click that takes one piece of raw artwork with others joined to it
    /// says in the status bar that a double-click takes them all; later clicks don't say it again,
    /// and a click on artwork that is one piece never says it.

    #[test]
    fn the_first_click_on_one_raw_piece_says_a_double_click_takes_the_rest() {
        let (mut app, ctx, at) = scene();
        let mut t = 1.0;
        // A click, well apart from the one before so it is never a double-click.
        let mut click = |app: &mut App, p: Pos2| {
            t += 2.0;
            run_frame(&ctx, app, t, vec![Event::PointerMoved(p)]);
            run_frame(&ctx, app, t + 0.05, vec![button(p, true)]);
            run_frame(&ctx, app, t + 0.1, vec![button(p, false)]);
            run_frame(&ctx, app, t + 0.15, Vec::new());
        };
        let said = |app: &App| app.status.as_ref().is_some_and(|s| s.text.contains("Double-click"));
        assert!(!app.prefs.pieces_hint_shown);
        // A drawing object is one piece: no hint.
        app.run("draw.rect", json!({"x": 400, "y": 300, "w": 60, "h": 40, "fill": "#00ff00", "stroke": "#000000", "stroke_width": 3, "object": true}));
        app.run("edit.deselect", json!({}));
        app.status = None;
        click(&mut app, at(430.0, 320.0));
        assert_eq!(app.s.selection.len(), 1, "the object is selected");
        assert!(!said(&app) && !app.prefs.pieces_hint_shown, "one piece: nothing to say");
        // The raw rectangle's fill alone: the hint, once.
        click(&mut app, at(200.0, 160.0));
        assert_eq!(app.s.selection.len(), 1, "a click takes the fill alone");
        assert!(said(&app), "the hint: {:?}", app.status.as_ref().map(|s| &s.text));
        assert!(app.prefs.pieces_hint_shown);
        app.status = None;
        app.run("edit.deselect", json!({}));
        click(&mut app, at(200.0, 160.0));
        assert!(!said(&app), "said once only");
    }

    /// #343: a headless pick can still use a wider tolerance. Offer the hint only
    /// when a Stage double-click would select the same piece.
    #[test]
    fn pieces_hint_waits_when_double_click_slop_would_miss_at_high_zoom() {
        let (mut app, ctx, _) = scene();
        let size = vec2(app.s.doc.stage.width as f32, app.s.doc.stage.height as f32);
        app.view.zoom = 10.0;
        // Centre the view on the top edge of the raw rectangle (x: 100..300, y: 100, stroke 3).
        app.view.pan = (size * 0.5 - vec2(200.0, 100.0)) * app.view.zoom;
        run_frame(&ctx, &mut app, 0.5, Vec::new());
        let ppp = ctx.pixels_per_point();
        let raw = app.stage_cache.canvas.center() + app.view.pan - size * app.view.zoom * 0.5;
        let origin = pos2((raw.x * ppp).round() / ppp, (raw.y * ppp).round() / ppp);
        let zoom = app.view.zoom;
        let at = move |x: f32, y: f32| origin + vec2(x, y) * zoom;
        let mut t = 1.0;
        let mut click = |app: &mut App, p: Pos2| {
            t += 2.0;
            run_frame(&ctx, app, t, vec![Event::PointerMoved(p)]);
            run_frame(&ctx, app, t + 0.05, vec![button(p, true)]);
            run_frame(&ctx, app, t + 0.1, vec![button(p, false)]);
            run_frame(&ctx, app, t + 0.15, Vec::new());
        };
        let said = |app: &App| app.status.as_ref().is_some_and(|s| s.text.contains("Double-click"));
        // Outside the outline, only the legacy default reaches the stroke.
        assert!(app.s.hit_test(Vec2::new(200.0, 97.5), pick_slop(zoom)).is_none());
        app.run("element.pick", json!({"x": 200.0, "y": 97.5}));
        assert!(!pieces_hint(&mut app, pos2(200.0, 97.5), zoom));
        assert_eq!(app.s.selection.len(), 1, "element.pick still selects the outline side");
        assert!(!said(&app) && !app.prefs.pieces_hint_shown, "double-click would miss: no hint");
        click(&mut app, at(200.0, 97.5));
        assert!(app.s.selection.is_empty());
        // A stale outline selection must not trigger a hint over the interior fill.
        app.run("element.pick", json!({"x": 200.0, "y": 100.0}));
        assert!(!pieces_hint(&mut app, pos2(200.0, 102.5), zoom));
        assert_eq!(app.s.selection.len(), 1, "element.pick selects the outline side");
        assert!(!said(&app) && !app.prefs.pieces_hint_shown, "double-click would hit a different piece: no hint");
        // Squarely on the outline side: double-click hits the same piece, so the hint shows.
        app.run("edit.deselect", json!({}));
        click(&mut app, at(200.0, 100.0));
        assert_eq!(app.s.selection.len(), 1, "the outline side is selected");
        assert!(said(&app), "the hint: {:?}", app.status.as_ref().map(|s| &s.text));
        assert!(app.prefs.pieces_hint_shown);
    }

    /// #343 (P-017): if a GPU notice replaces the status bar in the same `stage::show` call that
    /// set the raw-pieces hint (after the status bar already drew), `pieces_hint_shown` rolls back
    /// so a later click can show it. A notice on a later frame leaves it set.
    #[test]
    fn gpu_notice_in_the_same_frame_rolls_back_pieces_hint_shown() {
        let (mut app, _ctx, _at) = scene();
        let said = |app: &App| app.status.as_ref().is_some_and(|s| s.text.contains("Double-click"));
        app.run("element.pick", json!({"x": 200.0, "y": 160.0, "add": false}));
        let set_this_frame = pieces_hint(&mut app, pos2(200.0, 160.0), 1.0);
        assert!(set_this_frame && app.prefs.pieces_hint_shown && said(&app));
        show_gpu_notice(&mut app, &crate::gpu_stage::Notice::Stopped { retry_in: Some(3.0) }, set_this_frame);
        assert!(!app.prefs.pieces_hint_shown, "unseen hint must roll back so a later click can show it");
        assert!(app.status.as_ref().is_some_and(|s| s.error && !s.text.contains("Double-click")));
        // A later click shows the hint again; a GPU notice on a subsequent frame keeps it shown.
        let set_again = pieces_hint(&mut app, pos2(200.0, 160.0), 1.0);
        assert!(set_again && app.prefs.pieces_hint_shown && said(&app));
        show_gpu_notice(&mut app, &crate::gpu_stage::Notice::Back, false);
        assert!(app.prefs.pieces_hint_shown, "a notice on a later frame does not reset an already-seen hint");
    }

    /// #194: with Free Transform, just outside a corner of the box the pointer is the app's own
    /// rotate cursor (the system one is hidden and a curved arrow is drawn), not the shortcut
    /// arrow that hid the rotate zone; on the corner it is the scale cursor.
    #[test]
    fn free_transform_shows_a_rotate_cursor_outside_the_corners() {
        let (mut app, ctx, at) = scene();
        app.tool = Tool::Transform;
        app.run("edit.select_all", json!({}));
        let hover = |app: &mut App, p: Pos2, t: f64| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), time: Some(t), events: vec![Event::PointerMoved(p)], ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
            let drawn = out.shapes.iter().filter(|s| s.clip_rect.contains(p) && matches!(&s.shape, egui::Shape::Path(path) if path.closed && path.points.len() == 3 && path.points.iter().all(|q| q.distance(p) < 20.0))).count();
            (out.platform_output.cursor_icon, drawn)
        };
        let b = app.s.selection_bounds();
        let corner = at(b.max.x, b.max.y);
        hover(&mut app, corner, 1.0);
        assert_eq!(hover(&mut app, corner, 1.1).0, CursorIcon::ResizeNwSe, "on the corner handle: scale");
        let (icon, arrowheads) = hover(&mut app, corner + vec2(13.0, 13.0), 1.2);
        assert_eq!(icon, CursorIcon::None, "outside the corner: the app's rotate cursor");
        assert_eq!(arrowheads, 2, "the curved arrow is drawn at the pointer");
        let (icon, arrowheads) = hover(&mut app, corner - vec2(40.0, 30.0), 1.3);
        assert_eq!((icon, arrowheads), (CursorIcon::Move, 0), "inside the box: move");
    }

    /// #117: a symbol instance that is skewed still answers Free Transform on the stage. Its
    /// box is the slanted one its artwork has, the handles are on that box's corners, and a
    /// drag from a corner scales it, one from just outside a corner turns it, and one on an
    /// edge skews it further: each changes the instance, and each is one undo step.
    #[test]
    fn free_transform_handles_work_on_a_skewed_symbol() {
        let (mut app, ctx, at) = scene();
        app.run("edit.select_all", json!({}));
        app.run("edit.delete", json!({}));
        app.run("draw.rect", json!({"x": 300, "y": 200, "w": 200, "h": 100, "fill": "#3366ff", "stroke": null, "object": true}));
        app.run("modify.convert_to_symbol", json!({"name": "Slanted"}));
        // Slant it: the top slides right of the bottom.
        app.run("modify.transform", json!({"a": 1, "b": 0, "c": -0.6, "d": 1, "e": 150, "f": 0}));
        app.tool = Tool::Transform;
        let mut t = 2.0;
        let mut frame = |app: &mut App, events: Vec<Event>| {
            t += 0.05;
            run_frame(&ctx, app, t, events);
        };
        frame(&mut app, Vec::new());
        let instance = |app: &App| app.s.selected_elements().first().map(|(_, e)| e.transform).expect("the instance is selected");
        let box_of = |app: &App| crate::xform::frame(app).expect("a selection has a box");
        let slanted = box_of(&app);
        let [tl, tr, br, bl] = slanted.corners();
        assert!((tl.x - bl.x).abs() > 30.0 && (tl.y - tr.y).abs() < 1.0, "the box slants with the instance: {tl:?} {tr:?} {br:?} {bl:?}");
        let mut drag = |app: &mut App, from: Vec2, to: Vec2| {
            let (a, b) = (at(from.x, from.y), at(to.x, to.y));
            frame(app, vec![Event::PointerMoved(a)]);
            frame(app, vec![button(a, true)]);
            for i in 1..=5 {
                frame(app, vec![Event::PointerMoved(a + (b - a) * (i as f32 / 5.0))]);
            }
            frame(app, vec![button(b, false)]);
            frame(app, Vec::new());
        };
        let steps = |app: &App| app.s.history().undo_len();
        // The bottom right corner, pulled away from the box: larger, and still as slanted.
        let (before, undo) = (instance(&app).decompose(), steps(&app));
        let out = (br - tl).normalized() * 60.0;
        drag(&mut app, br, br + out);
        let after = instance(&app).decompose();
        assert!(after.sx > before.sx * 1.1 && after.sy > before.sy * 1.1, "scaled from the corner handle: {before:?} to {after:?}");
        assert_eq!(steps(&app), undo + 1, "one undo step");
        let now = box_of(&app);
        assert!(now.corners()[0].distance(tl) < 1.0, "the opposite corner stays where it was");
        // Just outside the top right corner: a turn.
        let (before, undo) = (instance(&app).decompose(), steps(&app));
        let [_, tr, _, _] = now.corners();
        let outside = tr + (tr - now.handle(0, 0)).normalized() * (14.0 / app.view.zoom);
        drag(&mut app, outside, outside + Vec2::new(40.0, 120.0));
        let after = instance(&app).decompose();
        assert!((after.rotation - before.rotation).abs().to_degrees() > 5.0, "turned from outside the corner: {before:?} to {after:?}");
        assert_eq!(steps(&app), undo + 1);
        // The top edge between its handles, slid along itself: more slant, the bottom edge kept.
        let now = box_of(&app);
        let (undo, bottom) = (steps(&app), now.handle(0, 1));
        let on_edge = now.handle(-1, -1).lerp(now.handle(0, -1), 0.5);
        let along = (now.handle(1, -1) - now.handle(-1, -1)).normalized() * 50.0;
        drag(&mut app, on_edge, on_edge + along);
        let skewed = box_of(&app);
        assert!(skewed.handle(0, -1).distance(now.handle(0, -1)) > 20.0 && skewed.handle(0, 1).distance(bottom) < 1.0, "the top edge slid, the bottom stayed");
        assert_eq!(steps(&app), undo + 1);
    }

    /// #629: holding Alt while rotating with Free Transform turns the selection about the corner
    /// opposite the one grabbed, and commits that same pivot through `modify.transform`.
    #[test]
    fn alt_rotate_drag_on_stage_pivots_on_the_opposite_corner() {
        let (mut app, ctx, at) = scene();
        app.run("edit.select_all", json!({}));
        app.run("edit.delete", json!({}));
        app.run("draw.rect", json!({"x": 300, "y": 200, "w": 200, "h": 100, "fill": "#3366ff", "stroke": null, "object": true}));
        app.run("modify.convert_to_symbol", json!({"name": "Card"}));
        app.tool = Tool::Transform;
        let mut t = 2.0;
        let mut frame = |app: &mut App, modifiers: Modifiers, events: Vec<Event>| {
            t += 0.05;
            let mut all = vec![Event::ModifiersChanged(modifiers)];
            all.extend(events);
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), time: Some(t), events: all, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
        };
        frame(&mut app, Modifiers::NONE, Vec::new());
        let instance = |app: &App| app.s.selected_elements().first().map(|(_, e)| e.transform).expect("the instance is selected");
        let box_of = |app: &App| crate::xform::frame(app).expect("a selection has a box");
        let before_box = box_of(&app);
        let [_, tr, _, bl] = before_box.corners();
        let outside = tr + (tr - before_box.handle(0, 0)).normalized() * (14.0 / app.view.zoom);
        let (a, b) = (at(outside.x, outside.y), at(outside.x + 40.0, outside.y + 120.0));
        let (before, undo) = (instance(&app).decompose(), app.s.history().undo_len());
        frame(&mut app, Modifiers::ALT, vec![Event::PointerMoved(a)]);
        frame(&mut app, Modifiers::ALT, vec![Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::ALT }]);
        for i in 1..=5 {
            frame(&mut app, Modifiers::ALT, vec![Event::PointerMoved(a + (b - a) * (i as f32 / 5.0))]);
        }
        frame(&mut app, Modifiers::ALT, vec![Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::ALT }]);
        frame(&mut app, Modifiers::NONE, Vec::new());
        let after = instance(&app).decompose();
        let after_box = box_of(&app);
        assert!((after.rotation - before.rotation).abs().to_degrees() > 5.0, "rotated with Alt: {before:?} to {after:?}");
        assert!(after_box.corners()[3].distance(bl) < 1.0, "opposite corner stayed fixed: {:?} vs {bl:?}", after_box.corners()[3]);
        assert!(after_box.corners()[1].distance(tr) > 5.0, "grabbed corner moved: {:?} vs {tr:?}", after_box.corners()[1]);
        assert_eq!(app.s.history().undo_len(), undo + 1, "one undo step");
    }

    /// #629: in Center or Registration mode, Alt while rotating still turns each object about its
    /// own point even past `MAX_ORIGIN_MARKS`, so the overlay must not jump to the opposite corner.
    #[test]
    fn alt_rotate_pivot_overlay_respects_origin_mode_past_marker_limit() {
        let (mut app, ctx, at) = scene();
        app.run("edit.select_all", json!({}));
        app.run("edit.delete", json!({}));
        app.s.begin_gesture("setup");
        for i in 0..=MAX_ORIGIN_MARKS {
            let (x, y) = (100 + (i % 25) * 12, 100 + (i / 25) * 10);
            let _ = app.s.execute("draw.rect", &json!({"x": x, "y": y, "w": 8, "h": 6, "fill": "#3366ff", "stroke": null, "object": true}));
        }
        app.s.end_gesture();
        app.run("edit.select_all", json!({}));
        assert!(app.s.selection.len() > MAX_ORIGIN_MARKS);
        app.tool = Tool::Transform;
        let mut t = 2.0;
        let mut frame = |app: &mut App, modifiers: Modifiers, events: Vec<Event>| {
            t += 0.05;
            let mut all = vec![Event::ModifiersChanged(modifiers)];
            all.extend(events);
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), time: Some(t), events: all, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Circle(c) if (c.radius - 4.0).abs() < 1e-3 && c.fill == Color32::WHITE && c.stroke == Stroke::new(1.0, T.selection) => Some(c.center),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        frame(&mut app, Modifiers::NONE, Vec::new());

        let mut alt_drag_marks = |app: &mut App, mode: anicraft_engine::TransformOrigin| {
            app.run("modify.transform_origin", json!({"mode": mode.key()}));
            frame(app, Modifiers::NONE, Vec::new());
            let before_box = crate::xform::frame(app).expect("a selection has a box");
            let [_, tr, _, bl] = before_box.corners();
            let outside = tr + (tr - before_box.handle(0, 0)).normalized() * (14.0 / app.view.zoom);
            let (a, b) = (at(outside.x, outside.y), at(outside.x + 20.0, outside.y + 40.0));
            frame(app, Modifiers::ALT, vec![Event::PointerMoved(a)]);
            frame(app, Modifiers::ALT, vec![Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::ALT }]);
            let marks = frame(app, Modifiers::ALT, vec![Event::PointerMoved(b)]);
            assert!(matches!(app.drag, Drag::Transform { kind: XfKind::Rotate, .. }), "in rotate drag for {mode:?}");
            let cur_box = crate::xform::frame(app).expect("a selection has a box");
            frame(app, Modifiers::ALT, vec![Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::ALT }]);
            frame(app, Modifiers::NONE, Vec::new());
            app.run("edit.undo", json!({}));
            (marks, at(cur_box.point.x, cur_box.point.y), at(bl.x, bl.y))
        };

        for mode in [anicraft_engine::TransformOrigin::Center, anicraft_engine::TransformOrigin::Registration] {
            let (marks, box_pt, opp) = alt_drag_marks(&mut app, mode);
            assert_eq!(marks.len(), 1, "past MAX_ORIGIN_MARKS one fallback mark shows for {mode:?}");
            assert!(marks[0].distance(box_pt) < marks[0].distance(opp), "{mode:?} must keep the box point, not jump to the opposite corner: mark={:?}, box_pt={box_pt:?}, opp={opp:?}", marks[0]);
        }

        let (marks, box_pt, opp) = alt_drag_marks(&mut app, anicraft_engine::TransformOrigin::Selection);
        assert_eq!(marks.len(), 1, "Selection mode shows the opposite-corner pivot");
        assert!(marks[0].distance(opp) < marks[0].distance(box_pt), "Selection mode shows the opposite corner even past MAX_ORIGIN_MARKS: mark={:?}, box_pt={box_pt:?}, opp={opp:?}", marks[0]);
    }

    /// A double-click: press, release, `gap` seconds, press, release (each its own frame).
    fn double_click(gap: f64) -> App {
        let (mut app, ctx, at) = scene();
        let p = at(200.0, 160.0);
        let mut t = 1.0;
        run_frame(&ctx, &mut app, t, vec![Event::PointerMoved(p)]);
        for click in 0..2 {
            t += 0.01;
            run_frame(&ctx, &mut app, t, vec![button(p, true)]);
            t += 0.04;
            run_frame(&ctx, &mut app, t, vec![button(p, false)]);
            if click == 0 {
                t += gap;
                run_frame(&ctx, &mut app, t, vec![Event::PointerMoved(p)]);
            }
        }
        for _ in 0..3 {
            t += 0.02;
            run_frame(&ctx, &mut app, t, Vec::new());
        }
        app
    }

    /// #192: a double-click on a raw fill selects it with its outline, at any speed a desktop
    /// counts as a double-click. egui's own limit is 0.3 s between the clicks, which a relaxed
    /// double-click misses (and a slow frame after the first click used up), so "sometimes it
    /// took six clicks"; the app now allows the half second Windows and macOS do.
    #[test]
    fn a_double_click_on_a_raw_fill_selects_its_outline_fast_or_relaxed() {
        for gap in [0.02, 0.1, 0.25, 0.4] {
            let app = double_click(gap);
            assert_eq!(app.s.selection.len(), 5, "{gap} s apart: the fill and its four sides");
            assert_eq!(app.s.visible_elements().len(), 5, "nothing moved or merged");
        }
        // Two separate clicks stay two clicks: the fill alone.
        assert_eq!(double_click(0.7).s.selection.len(), 1);
    }

    /// #637: dragging on the stage with Rectangle or Oval while holding Alt centres the drawn
    /// shape on the press point (twice as wide and high as a plain drag), and Shift+Alt draws a
    /// centred square or circle.
    #[test]
    fn alt_drag_draws_rect_and_oval_centred_on_press_point() {
        let drag_bounds = |tool: Tool, modifiers: Modifiers| {
            let (mut app, ctx, at) = scene();
            app.run("edit.select_all", json!({}));
            app.run("edit.delete", json!({}));
            app.s.style.object_drawing = true;
            app.s.style.snap_objects = false;
            app.s.style.use_stroke = false;
            app.tool = tool;
            let mut t = 1.0;
            let mut step = |app: &mut App, events: Vec<Event>| {
                t += 0.05;
                let mut all = vec![Event::ModifiersChanged(modifiers)];
                all.extend(events);
                run_frame(&ctx, app, t, all);
            };
            let (a, b) = (at(200.0, 180.0), at(260.0, 210.0));
            step(&mut app, vec![Event::PointerMoved(a)]);
            step(&mut app, vec![Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers }]);
            for i in 1..=4 {
                step(&mut app, vec![Event::PointerMoved(a + (b - a) * (i as f32 / 4.0))]);
            }
            step(&mut app, vec![Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers }]);
            step(&mut app, Vec::new());
            app.run("edit.select_all", json!({}));
            assert_eq!(app.s.selection.len(), 1, "{tool:?} drew one shape");
            app.s.selection_bounds()
        };
        let press = Vec2::new(200.0, 180.0);
        for tool in [Tool::Rect, Tool::Oval] {
            let plain = drag_bounds(tool, Modifiers::NONE);
            let alt = drag_bounds(tool, Modifiers::ALT);
            let sq = drag_bounds(tool, Modifiers::ALT | Modifiers::SHIFT);

            let plain_c = (plain.min + plain.max) * 0.5;
            let alt_c = (alt.min + alt.max) * 0.5;
            let sq_c = (sq.min + sq.max) * 0.5;
            assert!(plain_c.distance(press) > 10.0, "{tool:?} without Alt is not centred on press: {plain:?}");
            assert!(alt_c.distance(press) < 1.0, "{tool:?} with Alt is centred on press: {alt_c:?} vs {press:?}");
            assert!(((alt.max.x - alt.min.x) - 2.0 * (plain.max.x - plain.min.x)).abs() < 1.0, "{tool:?} with Alt is twice as wide: {alt:?} vs {plain:?}");
            assert!(((alt.max.y - alt.min.y) - 2.0 * (plain.max.y - plain.min.y)).abs() < 1.0, "{tool:?} with Alt is twice as high: {alt:?} vs {plain:?}");
            assert!(sq_c.distance(press) < 1.0, "{tool:?} with Shift+Alt is centred on press: {sq_c:?} vs {press:?}");
            assert!(((sq.max.x - sq.min.x) - (sq.max.y - sq.min.y)).abs() < 1.0, "{tool:?} with Shift+Alt has equal width and height: {sq:?}");
        }
    }
    #[test]
    fn lasso_drag_selects_and_esc_cancels() {
        let (mut app, ctx, at) = scene();
        // scene() has a raw rectangle at (100..300, 100..220). Add two drawing objects: one
        // wholly inside the loop, one outside/crossing.
        app.run("draw.rect", json!({"x": 400, "y": 120, "w": 30, "h": 30, "fill": "#22aa44", "stroke": null, "object": true}));
        let inner_obj = app.s.selection.ids().next().expect("inner object");
        app.run("draw.rect", json!({"x": 460, "y": 120, "w": 80, "h": 80, "fill": "#aa2244", "stroke": null, "object": true}));
        let outer_obj = app.s.selection.ids().next().expect("outer object");
        app.run("edit.deselect", json!({}));

        let mut t = 2.0;
        let mut frame = |app: &mut App, mods: Modifiers, events: Vec<Event>| {
            t += 0.05;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), time: Some(t), events: std::iter::once(Event::ModifiersChanged(mods)).chain(events).collect(), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
        };
        // L shortcut picks the Lasso tool.
        frame(&mut app, Modifiers::NONE, vec![Event::Key { key: Key::L, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        assert_eq!(app.tool, Tool::Lasso);

        // Drag a loop over the right half of the raw rect.
        let drag_poly = |frame: &mut dyn FnMut(&mut App, Modifiers, Vec<Event>), app: &mut App, pts: &[(f32, f32)], shift: bool| {
            let mods = if shift { Modifiers::SHIFT } else { Modifiers::NONE };
            let btn = |pos: Pos2, pressed: bool| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: mods };
            let first = at(pts[0].0, pts[0].1);
            frame(app, mods, vec![Event::PointerMoved(first)]);
            frame(app, mods, vec![btn(first, true)]);
            for &(x, y) in &pts[1..] {
                frame(app, mods, vec![Event::PointerMoved(at(x, y))]);
            }
            let last = at(pts[pts.len() - 1].0, pts[pts.len() - 1].1);
            frame(app, mods, vec![btn(last, false)]);
            frame(app, Modifiers::NONE, Vec::new());
        };

        drag_poly(&mut frame, &mut app, &[(200.0, 80.0), (320.0, 80.0), (320.0, 240.0), (200.0, 240.0)], false);
        assert!(!app.s.selection.is_empty(), "lasso selected cut raw parts");
        assert!(app.s.visible_elements().len() > 7, "raw rectangle was cut by the lasso");
        let after_first = app.s.selection.len();

        // Shift-lasso around the inner object adds it without picking the outer one.
        drag_poly(&mut frame, &mut app, &[(385.0, 105.0), (445.0, 105.0), (445.0, 165.0), (385.0, 165.0)], true);
        assert!(app.s.selection.len() > after_first);
        assert!(app.s.selection.has_id(inner_obj), "inner object added");
        assert!(!app.s.selection.has_id(outer_obj), "outer object not picked");
        let before_esc = app.s.selection.clone();

        // Esc during a drag cancels it without changing the selection.
        let p0 = at(10.0, 10.0);
        frame(&mut app, Modifiers::NONE, vec![Event::PointerMoved(p0)]);
        frame(&mut app, Modifiers::NONE, vec![button(p0, true)]);
        frame(&mut app, Modifiers::NONE, vec![Event::PointerMoved(at(60.0, 10.0))]);
        frame(&mut app, Modifiers::NONE, vec![Event::PointerMoved(at(60.0, 60.0))]);
        assert_eq!(app.drag, Drag::Lasso);
        frame(&mut app, Modifiers::NONE, vec![Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        assert_eq!(app.drag, Drag::None);
        assert!(app.lasso.is_empty());
        frame(&mut app, Modifiers::NONE, vec![button(at(60.0, 60.0), false)]);
        frame(&mut app, Modifiers::NONE, Vec::new());
        assert_eq!(app.s.selection, before_esc, "cancelled lasso leaves selection untouched");

        // A click without dragging on empty stage clears the selection.
        let empty = at(20.0, 20.0);
        frame(&mut app, Modifiers::NONE, vec![Event::PointerMoved(empty)]);
        frame(&mut app, Modifiers::NONE, vec![button(empty, true)]);
        frame(&mut app, Modifiers::NONE, vec![button(empty, false)]);
        frame(&mut app, Modifiers::NONE, Vec::new());
        assert!(app.s.selection.is_empty(), "click on empty stage clears selection");
    }

    #[test]
    fn lasso_reconciles_with_edit_multiple_frames_selection() {
        let (mut app, ctx, at) = scene();
        // Two keyframes with the raw rectangle at (100..300, 100..220), then Edit Multiple Frames on.
        app.run("timeline.goto", json!({"frame": 2}));
        app.run("timeline.insert_keyframe", json!({}));
        app.run("timeline.goto", json!({"frame": 0}));
        crate::onion::toggle_edit_multiple(&mut app);
        crate::onion::select_all(&mut app);
        assert!(crate::onion::editing(&app));
        assert!(!app.onion_ui.sel.is_empty() && app.s.selection.is_empty());

        let mut t = 2.0;
        let mut frame = |app: &mut App, mods: Modifiers, events: Vec<Event>| {
            t += 0.05;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), time: Some(t), events: std::iter::once(Event::ModifiersChanged(mods)).chain(events).collect(), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
        };
        let drag_poly = |frame: &mut dyn FnMut(&mut App, Modifiers, Vec<Event>), app: &mut App, pts: &[(f32, f32)]| {
            let btn = |pos: Pos2, pressed: bool| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            let first = at(pts[0].0, pts[0].1);
            frame(app, Modifiers::NONE, vec![Event::PointerMoved(first)]);
            frame(app, Modifiers::NONE, vec![btn(first, true)]);
            for &(x, y) in &pts[1..] {
                frame(app, Modifiers::NONE, vec![Event::PointerMoved(at(x, y))]);
            }
            let last = at(pts[pts.len() - 1].0, pts[pts.len() - 1].1);
            frame(app, Modifiers::NONE, vec![btn(last, false)]);
            frame(app, Modifiers::NONE, Vec::new());
        };

        // Pick Lasso and drag over the right half of the raw rectangle.
        frame(&mut app, Modifiers::NONE, vec![Event::Key { key: Key::L, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        assert_eq!(app.tool, Tool::Lasso);
        drag_poly(&mut frame, &mut app, &[(200.0, 80.0), (320.0, 80.0), (320.0, 240.0), (200.0, 240.0)]);
        assert!(app.onion_ui.sel.is_empty(), "lasso clears multi-frame selection");
        assert!(!app.s.selection.is_empty(), "lasso selection is active");
        for id in ["edit.delete", "edit.cut", "edit.copy"] {
            assert_ne!(crate::onion::enabled(&app, id), Some(false), "{id} stays enabled for the lasso selection");
        }

        // Arrow keys nudge the lasso selection while Edit Multiple Frames is on.
        let before = app.s.selection_bounds();
        frame(&mut app, Modifiers::NONE, vec![Event::Key { key: Key::ArrowRight, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        let after = app.s.selection_bounds();
        assert!(after.min.x > before.min.x, "arrow key moved lasso selection: {before:?} -> {after:?}");

        // Copy and Delete act on the lasso selection on the playhead.
        app.invoke("edit.copy");
        assert!(!app.s.clipboard.is_empty(), "copy took the lasso selection");
        let count_before_delete = app.s.visible_elements().len();
        app.invoke("edit.delete");
        assert!(app.s.visible_elements().len() < count_before_delete, "delete removed the lasso selection");
        assert!(app.s.selection.is_empty() && app.onion_ui.sel.is_empty());

        // Restore, Lasso again, then run a multi-frame marquee: only the marquee selection stays.
        app.invoke("edit.undo");
        app.invoke("edit.undo");
        drag_poly(&mut frame, &mut app, &[(200.0, 80.0), (320.0, 80.0), (320.0, 240.0), (200.0, 240.0)]);
        assert!(!app.s.selection.is_empty());
        crate::onion::marquee(&mut app, pos2(50.0, 50.0), pos2(350.0, 260.0), false);
        assert!(app.s.selection.is_empty(), "multi-frame marquee clears earlier lasso selection");
        assert!(!app.onion_ui.sel.is_empty(), "multi-frame marquee populated onion_ui.sel");
        app.invoke("edit.delete");
        assert!(app.s.visible_elements().is_empty(), "delete removed marqueed artwork across frames");
        assert!(app.s.selection.is_empty() && app.onion_ui.sel.is_empty());
    }

    /// #592 / #586 (P-057): dragging a symbol instance with the Selection tool leaves a faint
    /// ghost at its press position, hides the selection box, shows a small unfilled pivot circle,
    /// and restores the box (clearing the ghost) on release.
    #[test]
    fn selection_move_drag_shows_ghost_hides_box_and_keeps_pivot_circle() {
        let (mut app, ctx, at) = scene();
        app.run("edit.select_all", json!({}));
        app.run("edit.delete", json!({}));
        app.run("draw.rect", json!({"x": 160, "y": 120, "w": 120, "h": 80, "fill": "#3366ff", "stroke": null, "object": true}));
        app.run("modify.convert_to_symbol", json!({"name": "Hero"}));
        app.tool = Tool::Select;

        let mut t = 2.0;
        let mut frame = |app: &mut App, events: Vec<Event>| {
            t += 0.05;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), time: Some(t), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
            let sel_boxes = out.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.stroke.color == T.selection)).count();
            let pivot_circles = out
                .shapes
                .iter()
                .filter(|s| matches!(&s.shape, egui::Shape::Circle(c) if c.fill == Color32::TRANSPARENT && c.stroke == Stroke::new(1.0, T.ink) && (c.radius - DRAG_PIVOT_RADIUS).abs() < 1e-3))
                .count();
            (sel_boxes, pivot_circles)
        };

        let (boxes_rest, pivots_rest) = frame(&mut app, Vec::new());
        assert!(boxes_rest > 0, "selection box shows at rest");
        assert_eq!(pivots_rest, 0, "drag-only pivot circle is not drawn at rest");
        assert!(show_selection_chrome(app.drag));
        assert!(app.move_ghost.is_none());

        let press_pos = at(220.0, 160.0);
        let moved_pos = at(340.0, 220.0);
        frame(&mut app, vec![Event::PointerMoved(press_pos)]);
        frame(&mut app, vec![button(press_pos, true)]);
        let (boxes_drag, pivots_drag) = frame(&mut app, vec![Event::PointerMoved(moved_pos)]);

        assert!(is_move_drag(app.drag), "in a move drag: {:?}", app.drag);
        assert!(!show_selection_chrome(app.drag), "selection box predicate is false during move drag");
        assert_eq!(boxes_drag, 0, "selection box is hidden while dragging");
        assert_eq!(pivots_drag, 1, "symbol instance keeps an unfilled pivot circle while dragging");
        let ghost = app.move_ghost.as_ref().expect("move ghost captured at press");
        let ghost_pos = ghost.elements[0].1.transform.translation();
        let live_pos = app.s.selected_elements()[0].1.transform.translation();
        assert!(ghost_pos.distance(live_pos) > 10.0, "ghost stays at press position ({ghost_pos:?}) while live moved ({live_pos:?})");
        assert!(!ghost.display_list.items.is_empty(), "ghost display list holds the symbol's artwork");

        frame(&mut app, vec![button(moved_pos, false)]);
        let (boxes_after, pivots_after) = frame(&mut app, Vec::new());
        assert!(app.move_ghost.is_none(), "ghost clears on release");
        assert!(show_selection_chrome(app.drag), "selection chrome predicate returns on release");
        assert!(boxes_after > 0, "selection box comes back on release");
        assert_eq!(pivots_after, 0, "drag-only pivot circle hides on release");
    }

    /// A multi-frame raw move in progress, made with the pointer as a user makes it: the right raw
    /// rectangle (on keyframes 0 and 2) is marqueed, then pressed and dragged left onto the other,
    /// the button still down. The stage starts the move on that press, so a release later goes
    /// through the stage's own release branch.
    struct RawMove {
        app: App,
        ctx: egui::Context,
        t: f64,
        /// The undo steps and the document before the move.
        steps: usize,
        before: anicraft_engine::doc::Document,
        /// The document with the move still in progress, before its finish merges anything.
        unmerged: anicraft_engine::doc::Document,
        /// Where the pointer is when the move is finished.
        end: Pos2,
    }

    fn tick(ctx: &egui::Context, app: &mut App, t: &mut f64, events: Vec<Event>) {
        *t += 0.05;
        run_frame(ctx, app, *t, events);
    }

    /// `copied` is an Alt-drag copy, which shows no ghost: the ghost is cleared by hand, as the
    /// copy would have left it, because a multi-frame drag through Select does not reach the
    /// copy path.
    fn raw_move_in_progress(copied: bool) -> RawMove {
        let (mut app, ctx, at) = scene();
        // A second raw rectangle to the right of the first, then a second keyframe holding both.
        app.run("draw.rect", json!({"x": 330, "y": 100, "w": 60, "h": 40, "fill": "#00ff00", "stroke": "#000000", "stroke_width": 3}));
        app.run("edit.deselect", json!({}));
        app.run("timeline.goto", json!({"frame": 2}));
        app.run("timeline.insert_keyframe", json!({}));
        app.run("timeline.goto", json!({"frame": 0}));
        crate::onion::toggle_edit_multiple(&mut app);
        // The right-hand shape, on both keyframes.
        let right: Vec<_> = crate::onion::items(&mut app).iter().filter(|(_, b)| b.min.x > 320.0).map(|(it, _)| *it).collect();
        assert!(right.iter().any(|it| it.frame == 0) && right.iter().any(|it| it.frame == 2), "the right shape on both keyframes: {right:?}");

        let steps = app.s.history_len();
        let before = app.s.doc.clone();
        let mut t = 1.0;
        // Select the right shape on both keyframes with a marquee around it (the left shape's
        // bounds reach left of the marquee, so it stays out). A press on the shape then keeps that
        // selection: a press on a shape not yet selected would select only its one keyframe's copy.
        let (corner, far) = (at(320.0, 90.0), at(400.0, 160.0));
        tick(&ctx, &mut app, &mut t, vec![Event::PointerMoved(corner)]);
        tick(&ctx, &mut app, &mut t, vec![button(corner, true)]);
        tick(&ctx, &mut app, &mut t, vec![Event::PointerMoved(far)]);
        tick(&ctx, &mut app, &mut t, vec![button(far, false)]);
        for it in &right {
            assert!(app.onion_ui.sel.contains(it), "the marquee selects the right shape on every keyframe: {it:?}");
        }
        // Long enough after the marquee's release that the press is not a double-click.
        t += 2.0;
        let press = at(360.0, 120.0);
        let mid = at(310.0, 120.0);
        let end = at(260.0, 120.0);
        tick(&ctx, &mut app, &mut t, vec![Event::PointerMoved(press)]);
        tick(&ctx, &mut app, &mut t, vec![button(press, true)]);
        tick(&ctx, &mut app, &mut t, vec![Event::PointerMoved(mid)]);
        tick(&ctx, &mut app, &mut t, vec![Event::PointerMoved(end)]);
        assert!(matches!(app.drag, Drag::MultiMove { .. }), "the press on the right shape starts a multi-frame move: {:?}", app.drag);
        if copied {
            app.move_ghost = None;
        }
        let unmerged = app.s.doc.clone();
        RawMove { app, ctx, t, steps, before, unmerged, end }
    }

    /// Changing tool to the Pen, as the user does mid-drag: the tool-change path of the frame.
    fn finish_by_tool_change(m: &mut RawMove) {
        m.app.tool = Tool::Pen;
        tick(&m.ctx, &mut m.app, &mut m.t, Vec::new());
    }

    /// The button let go where the pointer was: the stage's release branch.
    fn finish_by_release(m: &mut RawMove) {
        let end = m.end;
        tick(&m.ctx, &mut m.app, &mut m.t, vec![button(end, false)]);
    }

    /// After a multi-frame raw move is finished, on keyframes 0 and 2 the left shape's span holds
    /// (no shape is left out to the right of it), and the finish changed the document from the
    /// move still in progress: the merge ran. A skipped merge leaves the document as it was.
    fn assert_merged_on_both_keyframes(app: &mut App, unmerged: &anicraft_engine::doc::Document) {
        for frame in [0_u32, 2] {
            let shown = crate::onion::items(app);
            let on_frame: Vec<_> = shown.iter().filter(|(it, _)| it.frame == frame).collect();
            assert!(!on_frame.is_empty() && on_frame.iter().all(|(_, b)| b.max.x < 320.0), "frame {frame} keeps only the left shape's span");
        }
        assert!(app.s.doc != *unmerged, "the finish merged the moved shapes where they landed: the document changed from the move in progress");
    }

    /// The same move, from an identical setup, finished by the button's release instead of a tool
    /// change: the two documents match, so a tool change finishes a move as a release does.
    fn assert_same_document_as_release(tool_changed: &RawMove, copied: bool) {
        let mut released = raw_move_in_progress(copied);
        assert!(released.unmerged == tool_changed.unmerged, "the identical setups match before the finish");
        finish_by_release(&mut released);
        assert_eq!(released.app.drag, Drag::None, "the release finishes the drag");
        assert!(!released.app.s.in_gesture(), "the release closes the move's step");
        assert_eq!(released.app.s.history_len(), released.steps + 1, "the release makes the move one undo step");
        assert_merged_on_both_keyframes(&mut released.app, &released.unmerged);
        assert!(released.app.s.doc == tool_changed.app.s.doc, "a tool change leaves the same document as a release");
    }

    /// Changing tool during a multi-frame raw move finishes it as a release does: the moved raw
    /// shapes merge where they land on each keyframe, the move is one undo step, and the drag and
    /// its ghost clear. A release after that adds no step, and one undo restores the document from
    /// before the move. Before, the tool change dropped the drag without merging.
    #[test]
    fn changing_tool_during_a_multi_frame_raw_move_finishes_it_like_a_release() {
        let mut m = raw_move_in_progress(false);
        assert!(m.app.move_ghost.is_some(), "the move's ghost is showing");

        // Switching tool mid-drag finishes the move.
        finish_by_tool_change(&mut m);
        assert_eq!(m.app.drag, Drag::None, "the drag is finished");
        assert!(m.app.move_ghost.is_none(), "the ghost is cleared");
        assert!(!m.app.s.in_gesture(), "the move's step is closed");
        assert_eq!(m.app.s.history_len(), m.steps + 1, "the move is one undo step");
        assert_merged_on_both_keyframes(&mut m.app, &m.unmerged);
        assert_same_document_as_release(&m, false);

        // A release after the tool change finishes nothing more.
        finish_by_release(&mut m);
        assert_eq!(m.app.drag, Drag::None, "the release leaves no drag");
        assert_eq!(m.app.s.history_len(), m.steps + 1, "the release adds no undo step");

        // One undo takes the whole move back.
        m.app.run("edit.undo", json!({}));
        assert!(m.app.s.doc == m.before, "one undo restores the document from before the move");
    }

    /// The same finish with no ghost to clear, as an Alt-drag copy has (`copied`): a tool change
    /// still merges the moved shapes where they land on each keyframe, in one undo step, matches a
    /// release from the same setup, and a release after it adds nothing.
    #[test]
    fn changing_tool_during_a_multi_frame_raw_move_without_a_ghost_still_finishes_it() {
        let mut m = raw_move_in_progress(true);
        assert!(m.app.move_ghost.is_none(), "an Alt-drag copy shows no ghost");

        finish_by_tool_change(&mut m);
        assert_eq!(m.app.drag, Drag::None, "the drag is finished");
        assert!(!m.app.s.in_gesture(), "the move's step is closed");
        assert_eq!(m.app.s.history_len(), m.steps + 1, "the move is one undo step");
        assert_merged_on_both_keyframes(&mut m.app, &m.unmerged);
        assert_same_document_as_release(&m, true);

        finish_by_release(&mut m);
        assert_eq!(m.app.drag, Drag::None, "the release leaves no drag");
        assert_eq!(m.app.s.history_len(), m.steps + 1, "the release adds no undo step");

        m.app.run("edit.undo", json!({}));
        assert!(m.app.s.doc == m.before, "one undo restores the document from before the move");
    }

    /// #592 / #586: dragging a Free Transform box by its body (`XfKind::Move`) keeps the box and
    /// handles, as Animate does, and captures a move ghost; dragging a scale handle keeps the box
    /// and captures no ghost.
    #[test]
    fn free_transform_body_move_keeps_box_and_ghost_while_scale_handle_keeps_box() {
        let (mut app, ctx, at) = scene();
        app.run("edit.select_all", json!({}));
        app.run("edit.delete", json!({}));
        app.run("draw.rect", json!({"x": 200, "y": 140, "w": 160, "h": 100, "fill": "#3366ff", "stroke": null, "object": true}));
        app.run("modify.convert_to_symbol", json!({"name": "Card"}));
        app.tool = Tool::Transform;

        let mut t = 2.0;
        let mut frame = |app: &mut App, events: Vec<Event>| {
            t += 0.05;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), time: Some(t), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
            let handles = out.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.stroke.color == T.selection)).count();
            let pivots = out
                .shapes
                .iter()
                .filter(|s| matches!(&s.shape, egui::Shape::Circle(c) if c.fill == Color32::TRANSPARENT && c.stroke == Stroke::new(1.0, T.ink) && (c.radius - DRAG_PIVOT_RADIUS).abs() < 1e-3))
                .count();
            (handles, pivots)
        };

        let (handles_rest, _) = frame(&mut app, Vec::new());
        assert!(handles_rest >= 8, "Free Transform handles show at rest: {handles_rest}");

        // Drag inside the box (clear of the centre pivot circle): `XfKind::Move`.
        let inside = at(240.0, 175.0);
        let moved = at(320.0, 215.0);
        frame(&mut app, vec![Event::PointerMoved(inside)]);
        frame(&mut app, vec![button(inside, true)]);
        let (handles_move, pivots_move) = frame(&mut app, vec![Event::PointerMoved(moved)]);
        assert!(matches!(app.drag, Drag::Transform { kind: XfKind::Move, .. }), "body drag is XfKind::Move: {:?}", app.drag);
        assert!(show_selection_chrome(app.drag), "body move keeps selection chrome");
        assert!(handles_move >= 8, "Free Transform box and handles stay during body move: {handles_move}");
        assert_eq!(pivots_move, 0, "the box stays, so no drag-only pivot circle");
        let ghost = app.move_ghost.as_ref().expect("body move captures ghost");
        assert!(ghost.elements[0].1.transform.translation().distance(app.s.selected_elements()[0].1.transform.translation()) > 10.0);

        frame(&mut app, vec![button(moved, false)]);
        let (handles_after, _) = frame(&mut app, Vec::new());
        assert!(app.move_ghost.is_none());
        assert!(handles_after >= 8, "handles return after body move");

        // Drag a corner scale handle: box stays visible and no move ghost is captured.
        let b = crate::xform::frame(&app).expect("transform frame");
        let corner = b.handle(1, 1);
        let corner_s = at(corner.x, corner.y);
        let stretched = at(corner.x + 50.0, corner.y + 30.0);
        frame(&mut app, vec![Event::PointerMoved(corner_s)]);
        frame(&mut app, vec![button(corner_s, true)]);
        let (handles_scale, _) = frame(&mut app, vec![Event::PointerMoved(stretched)]);
        assert!(matches!(app.drag, Drag::Transform { kind: XfKind::Scale { .. }, .. }), "corner drag is Scale: {:?}", app.drag);
        assert!(show_selection_chrome(app.drag), "scale drag keeps selection chrome");
        assert!(app.move_ghost.is_none(), "scale drag has no move ghost");
        assert!(handles_scale >= 8, "scale handle drag keeps the transform box and handles: {handles_scale}");

        frame(&mut app, vec![button(stretched, false)]);
        frame(&mut app, Vec::new());
    }

    /// #592 / #586: Alt-drag copies leave the original in place, so they show no move ghost
    /// (both Selection and Free Transform); plain moves still capture a ghost.
    #[test]
    fn alt_drag_copy_skips_ghost_while_plain_move_keeps_it() {
        let (mut app, ctx, at) = scene();
        app.run("edit.select_all", json!({}));
        app.run("edit.delete", json!({}));
        app.run("draw.rect", json!({"x": 160, "y": 120, "w": 120, "h": 80, "fill": "#3366ff80", "stroke": null, "object": true}));
        app.run("modify.convert_to_symbol", json!({"name": "Card"}));
        app.tool = Tool::Select;

        let mut t = 2.0;
        let mut frame = |app: &mut App, modifiers: Modifiers, events: Vec<Event>| {
            t += 0.05;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), time: Some(t), events: std::iter::once(Event::ModifiersChanged(modifiers)).chain(events).collect(), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
        };
        let btn = |pos: Pos2, pressed: bool, modifiers: Modifiers| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers };

        frame(&mut app, Modifiers::NONE, Vec::new());
        assert_eq!(app.s.visible_elements().len(), 1);

        // Selection tool Alt-drag copy: duplicates and captures no ghost.
        let press = at(220.0, 160.0);
        let moved = at(380.0, 220.0);
        frame(&mut app, Modifiers::ALT, vec![Event::PointerMoved(press)]);
        frame(&mut app, Modifiers::ALT, vec![btn(press, true, Modifiers::ALT)]);
        frame(&mut app, Modifiers::ALT, vec![Event::PointerMoved(moved)]);
        assert!(is_move_drag(app.drag), "Selection Alt-drag is a move drag: {:?}", app.drag);
        assert_eq!(app.s.visible_elements().len(), 2, "Selection Alt-drag created a copy");
        assert!(app.move_ghost.is_none(), "Selection Alt-drag copy shows no ghost");
        frame(&mut app, Modifiers::ALT, vec![btn(moved, false, Modifiers::ALT)]);
        frame(&mut app, Modifiers::NONE, Vec::new());

        // Selection tool plain move on the original: still captures a ghost.
        let moved_plain = at(260.0, 200.0);
        frame(&mut app, Modifiers::NONE, vec![Event::PointerMoved(press)]);
        frame(&mut app, Modifiers::NONE, vec![btn(press, true, Modifiers::NONE)]);
        frame(&mut app, Modifiers::NONE, vec![Event::PointerMoved(moved_plain)]);
        assert!(is_move_drag(app.drag), "Selection plain drag is a move drag: {:?}", app.drag);
        assert_eq!(app.s.visible_elements().len(), 2, "plain drag does not duplicate");
        assert!(app.move_ghost.is_some(), "Selection plain move still captures a ghost");
        frame(&mut app, Modifiers::NONE, vec![btn(moved_plain, false, Modifiers::NONE)]);
        frame(&mut app, Modifiers::NONE, Vec::new());

        // Undo back to one instance, then check Free Transform Alt-drag copy vs plain body move.
        app.invoke("edit.undo");
        app.invoke("edit.undo");
        assert_eq!(app.s.visible_elements().len(), 1);
        app.run("edit.select_all", json!({}));
        app.tool = Tool::Transform;
        frame(&mut app, Modifiers::NONE, Vec::new());

        let inside = at(190.0, 145.0);
        let xf_moved = at(350.0, 205.0);
        frame(&mut app, Modifiers::ALT, vec![Event::PointerMoved(inside)]);
        frame(&mut app, Modifiers::ALT, vec![btn(inside, true, Modifiers::ALT)]);
        frame(&mut app, Modifiers::ALT, vec![Event::PointerMoved(xf_moved)]);
        assert!(matches!(app.drag, Drag::Transform { kind: XfKind::Move, .. }), "Free Transform Alt-drag is XfKind::Move: {:?}", app.drag);
        assert_eq!(app.s.visible_elements().len(), 2, "Free Transform Alt-drag created a copy");
        assert!(app.move_ghost.is_none(), "Free Transform Alt-drag copy shows no ghost");
        frame(&mut app, Modifiers::ALT, vec![btn(xf_moved, false, Modifiers::ALT)]);
        frame(&mut app, Modifiers::NONE, Vec::new());

        // Plain Free Transform body move on the selected copy: still captures a ghost.
        let copy_inside = at(350.0, 205.0);
        let copy_moved = at(410.0, 245.0);
        frame(&mut app, Modifiers::NONE, vec![Event::PointerMoved(copy_inside)]);
        frame(&mut app, Modifiers::NONE, vec![btn(copy_inside, true, Modifiers::NONE)]);
        frame(&mut app, Modifiers::NONE, vec![Event::PointerMoved(copy_moved)]);
        assert!(matches!(app.drag, Drag::Transform { kind: XfKind::Move, .. }), "Free Transform plain body drag is XfKind::Move: {:?}", app.drag);
        assert!(app.move_ghost.is_some(), "Free Transform plain body move still captures a ghost");
        frame(&mut app, Modifiers::NONE, vec![btn(copy_moved, false, Modifiers::NONE)]);
        frame(&mut app, Modifiers::NONE, Vec::new());
    }
}

#[cfg(test)]
mod hide_edges_tests {
    use super::*;

    #[test]
    fn hide_edges_removes_a_selection_box_and_keeps_transform_handles() {
        let ctx = egui::Context::default();
        let session = anicraft_engine::Session::default();
        let mut app = App::with_context(&ctx, session, Some(std::path::PathBuf::from("unused.png")));
        app.s.execute("draw.rect", &serde_json::json!({"x": 160, "y": 80, "w": 100, "h": 60})).unwrap();
        app.tool = Tool::Rect;
        let marks = |app: &mut App| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), ..Default::default() };
            let mut frame = ctx.run_ui(input, |ui| show(app, ui));
            frame.textures_delta.clear();
            frame.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.stroke.color == T.selection)).count()
        };
        assert!(marks(&mut app) > 0, "a drawing tool shows the selection box before Hide Edges");
        assert!(app.run("view.hide_edges", serde_json::json!({})).is_some());
        assert_eq!(marks(&mut app), 0, "the box is hidden");
        assert!(!app.s.selection.is_empty(), "the drawing is still selected");
        app.tool = Tool::Transform;
        assert!(marks(&mut app) > 0, "Free Transform still shows its handles");
    }
}

#[cfg(test)]
mod layer_edge_tests {
    use super::*;
    use anicraft_engine::doc::LayerKind;
    use egui::accesskit::Toggled;

    fn run(s: &mut anicraft_engine::Session, id: &str, p: serde_json::Value) -> serde_json::Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    fn paint(ctx: &egui::Context, app: &mut App) -> Vec<egui::epaint::ClippedShape> {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), ..Default::default() };
        let mut frame = ctx.run_ui(input, |ui| show(app, ui));
        frame.textures_delta.clear();
        frame.shapes
    }

    fn edge_paths(shapes: &[egui::epaint::ClippedShape], color: Color32) -> usize {
        shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Path(p) if p.stroke.color == egui::epaint::ColorMode::Solid(color) && p.stroke.width > 0.0)).count()
    }

    /// A symbol whose own timeline has an unlocked mask, placed on a normal unlocked layer.
    fn symbol_with_inner_mask() -> anicraft_engine::Session {
        let mut s = anicraft_engine::Session::default();
        run(&mut s, "draw.rect", json!({"x": 40, "y": 40, "w": 120, "h": 80, "fill": "#cc8844", "stroke": null, "object": true}));
        run(&mut s, "modify.convert_to_symbol", json!({"name": "Cloud"}));
        let inst = s.selection.ids().next().expect("the instance");
        run(&mut s, "symbol.edit", json!({"id": inst.0}));
        let art = s.layer;
        run(&mut s, "layer.new", json!({"name": "Mask"}));
        let mask = s.layer;
        run(&mut s, "draw.rect", json!({"x": 40, "y": 40, "w": 120, "h": 80, "fill": "#000000", "stroke": null, "object": true}));
        run(&mut s, "layer.set_properties", json!({"layer": mask.0, "type": "mask"}));
        run(&mut s, "layer.set_properties", json!({"layer": art.0, "type": "masked"}));
        run(&mut s, "symbol.exit", json!({"all": true}));
        run(&mut s, "layer.set_color", json!({"color": "#00cc00"}));
        run(&mut s, "edit.deselect", json!({}));
        s
    }

    /// #910: a mask inside a symbol instance is attributed to the instance's layer. That layer
    /// is not a mask on this timeline, so its edge is not drawn in the layer colour. Outline
    /// mode stays off, and the layer stays unlocked.
    #[test]
    fn a_mask_inside_a_symbol_does_not_outline_the_instance_layer() {
        let s = symbol_with_inner_mask();
        let layer_id = s.layer;
        let (kind, outline, locked) = {
            let layer = s.timeline().layer(layer_id).expect("the instance layer");
            (layer.kind, layer.outline, layer.locked)
        };
        assert_eq!(kind, LayerKind::Normal);
        assert!(!outline && !locked, "View as outlines off, unlocked");
        let dl = s.display_list();
        let inner_masks: Vec<_> = dl.items.iter().filter(|i| i.masks.is_some() && i.layer == layer_id).collect();
        assert!(!inner_masks.is_empty(), "the symbol's mask artwork is on the instance's layer");
        let layer = s.timeline().layer(layer_id).expect("the instance layer");
        assert!(inner_masks.iter().all(|i| !layer_colour_edge(layer, i)), "its edge is not this timeline's mask overlay");

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::with_context(&ctx, s, Some(std::path::PathBuf::from("unused.png")));
        let name = app.s.timeline().layer(layer_id).map(|l| l.name.clone()).expect("Layer 1");
        let color = to_color32(app.s.timeline().layer(layer_id).expect("the layer").color);
        for _ in 0..3 {
            paint(&ctx, &mut app);
        }
        assert_eq!(edge_paths(&paint(&ctx, &mut app), color), 0, "no layer-colour edge on the stage");

        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| app.frame(ui));
        out.textures_delta.clear();
        let tree = out.platform_output.accesskit_update.expect("AccessKit tree");
        let node = |label: &str| tree.nodes.iter().map(|(_, n)| n).find(|n| n.label() == Some(label)).unwrap_or_else(|| panic!("no {label}"));
        let outline = node(&format!("Outline {name}"));
        let lock = node(&format!("Lock {name}"));
        assert_eq!(outline.role(), egui::accesskit::Role::CheckBox);
        assert_eq!(lock.role(), egui::accesskit::Role::CheckBox);
        assert_eq!(outline.toggled(), Some(Toggled::False), "View as outlines stays off");
        assert_eq!(lock.toggled(), Some(Toggled::False), "the layer stays unlocked");
    }

    /// An unlocked mask on this timeline still shows its edge; locking it hides the edge.
    #[test]
    fn an_unlocked_mask_on_this_timeline_still_shows_its_edge() {
        let mut s = anicraft_engine::Session::default();
        run(&mut s, "draw.rect", json!({"x": 40, "y": 40, "w": 120, "h": 80, "fill": "#cc8844", "stroke": null, "object": true}));
        let art = s.layer;
        run(&mut s, "layer.new", json!({}));
        let mask = s.layer;
        run(&mut s, "draw.rect", json!({"x": 40, "y": 40, "w": 120, "h": 80, "fill": "#000000", "stroke": null, "object": true}));
        run(&mut s, "layer.set_properties", json!({"layer": mask.0, "type": "mask"}));
        run(&mut s, "layer.set_properties", json!({"layer": art.0, "type": "masked"}));
        run(&mut s, "layer.set_color", json!({"layer": mask.0, "color": "#00cc00"}));
        run(&mut s, "edit.deselect", json!({}));
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, s, Some(std::path::PathBuf::from("unused.png")));
        let color = to_color32(app.s.timeline().layer(mask).expect("the mask").color);
        for _ in 0..3 {
            paint(&ctx, &mut app);
        }
        assert!(edge_paths(&paint(&ctx, &mut app), color) > 0, "the unlocked mask's edge shows");
        assert!(app.run("layer.toggle_lock", json!({"layer": mask.0, "on": true})).is_some());
        assert_eq!(edge_paths(&paint(&ctx, &mut app), color), 0, "locking the mask hides the edge");
    }
}

/// The stage colour as shown: the swatch under the pointer while one is previewed (#436).
fn stage_colour(app: &App) -> anicraft_engine::doc::Rgba {
    match app.s.paint_preview {
        Some(anicraft_engine::paint_preview::PaintPreview::Stage(c)) => c,
        _ => app.s.doc.stage.background,
    }
}

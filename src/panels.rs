//! Tools bar, edit bar, status bar, Properties and Library panels.

use crate::app::{App, Tool, ZoomDraft};
use crate::icons::{self, Icon};
use crate::theme::{Section, T, TARGET, TOOL_BUTTON, TOOL_ICON, Type, color, section, text, to_color32, with_type};
use anicraft_engine::doc::{ColorEffect, ColorStyle, ElementKind, LibraryItem, LineType, MAX_PATH_OFFSET, Paint, Rgba, SymbolKind, TextKind, evaluate_layer_elements};
use crate::a11y::{self, Named};
use egui::{Color32, Id, Rect, Sense, Stroke, StrokeKind, Role, pos2, vec2};
use anicraft_engine::paint_preview::PaintPreview;
use serde_json::{Value, json};

// ----- tools --------------------------------------------------------------------------------

/// The Lucide icon for a tool.
pub(crate) fn tool_icon(tool: Tool) -> Icon {
    match tool {
        Tool::Select => Icon::Select,
        Tool::Subselect => Icon::Subselect,
        Tool::Lasso => Icon::Lasso,
        Tool::Transform => Icon::Transform,
        Tool::GradientTransform => Icon::GradientTransform,
        Tool::Width => Icon::Width,
        Tool::Pen => Icon::Pen,
        Tool::Text => Icon::Type,
        Tool::Pencil => Icon::Pencil,
        Tool::Brush => Icon::Brush,
        Tool::PaintBrush => Icon::PaintBrush,
        Tool::Eraser => Icon::Eraser,
        Tool::Rect => Icon::Rect,
        Tool::Oval => Icon::Oval,
        Tool::RectPrimitive => Icon::RectPrimitive,
        Tool::OvalPrimitive => Icon::OvalPrimitive,
        Tool::Star => Icon::PolyStar,
        Tool::Line => Icon::Line,
        Tool::PaintBucket => Icon::Bucket,
        Tool::InkBottle => Icon::Ink,
        Tool::Eyedropper => Icon::Eyedropper,
        Tool::Camera => Icon::Camera,
        Tool::Bone => Icon::Bone,
        Tool::Bind => Icon::Bind,
        Tool::Warp => Icon::Warp,
        Tool::Hand => Icon::Hand,
        Tool::Zoom => Icon::Zoom,
    }
}

/// The sizes the Properties panel's W and H take, in stage pixels.
const SIZE_RANGE: std::ops::RangeInclusive<f32> = 0.1..=100_000.0;

/// The stage-space affine `[a, b, c, d, e, f]` that makes the box `[x0, y0, x1, y1]` `w` wide and
/// `h` high with its top-left corner where it is (#294). A side with no extent (a level line's
/// height) can't be stretched and stays as it is; `None` when nothing would change or a size
/// isn't a positive number.
pub fn resize_affine(b: [f32; 4], w: f32, h: f32) -> Option<[f32; 6]> {
    let [x0, y0, x1, y1] = b;
    let (w0, h0) = (x1 - x0, y1 - y0);
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 && w0.is_finite() && h0.is_finite()) {
        return None;
    }
    let kx = if w0 > 1e-3 { w / w0 } else { 1.0 };
    let ky = if h0 > 1e-3 { h / h0 } else { 1.0 };
    if (kx - 1.0).abs() < 1e-6 && (ky - 1.0).abs() < 1e-6 {
        return None;
    }
    Some([kx, 0.0, 0.0, ky, x0 * (1.0 - kx), y0 * (1.0 - ky)])
}

/// How the tools are laid out where they are (ADR 0087).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolFlow {
    /// One column: the bar on the left or right of the editor.
    Column,
    /// One row: the bar above or below the stage.
    Row,
    /// As many columns as fit: a panel in a dock or a floating window.
    Grid,
}

pub fn tools(app: &mut App, ui: &mut egui::Ui, flow: ToolFlow) {
    let align = if flow == ToolFlow::Row { egui::RectAlign::BOTTOM_START } else { egui::RectAlign::RIGHT_START };
    tools_aligned(app, ui, flow, align);
}

pub(crate) fn tools_aligned(app: &mut App, ui: &mut egui::Ui, flow: ToolFlow, align: egui::RectAlign) {
    let area = ui.max_rect();
    let visible = egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded;
    let gap = ui.spacing().item_spacing;
    // The magnet and colour wells sit outside the scrolling region.
    let items = |app: &mut App, ui: &mut egui::Ui| {
        let grouped: Vec<_> = crate::tool_flyouts::SLOTS.iter()
            .filter_map(|slot| crate::tool_flyouts::button(app, ui, slot, area, align))
            .collect();
        if app.tool_flyout.is_open(ui.ctx()) {
            // Let a new group take the next press without exposing the stage to it.
            ui.memory_mut(|m| {
                for rect in grouped {
                    m.allow_presses_in(rect);
                }
            });
        }
    };
    match flow {
        ToolFlow::Column => {
            let overflow_id = ui.make_persistent_id("tools_col_overflow");
            let pending_id = overflow_id.with("pending_off");
            let (mut can_up, mut can_down): (bool, bool) = ui.ctx().data(|d| d.get_temp(overflow_id).unwrap_or((false, false)));
            let pending_off: Option<f32> = ui.ctx().data_mut(|d| d.remove_temp(pending_id));
            let arrow_h = TARGET;
            let footer_h = 2.0 * (TOOL_BUTTON + gap.y) + 6.0;
            let room_for_arrows = ui.available_height() >= footer_h + TOOL_BUTTON + (arrow_h + gap.y) + 10.0;
            // Place the up/down overflow bar below the scroll area (never above it) so
            // scrolling off the top never shifts tool buttons under the user's pointer.
            let show_bar = room_for_arrows && (can_up || can_down);
            let bar_h = if show_bar { arrow_h + gap.y } else { 0.0 };
            let height = (ui.available_height() - footer_h - bar_h).max(0.0);
            let mut sa = egui::ScrollArea::vertical()
                .id_salt("tools")
                .max_height(height)
                .scroll_bar_visibility(visible);
            if let Some(target_off) = pending_off {
                sa = sa.vertical_scroll_offset(target_off);
            }
            let out = sa.show(ui, |ui| {
                // Keep 4 px margins inside the scrolling lane so the dedicated 10 px scrollbar
                // never overlaps 36 px tool buttons at any DPI scale.
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 0)).show(ui, |ui| ui.vertical_centered(|ui| items(app, ui)));
            });
            let max_off = (out.content_size.y - out.inner_rect.height()).max(0.0);
            let off = out.state.clamped_offset().y.clamp(0.0, max_off);
            can_up = off > 1.0;
            can_down = max_off > 1.0 && off < max_off - 1.0;
            if show_bar {
                let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), arrow_h), Sense::hover());
                let inset = 1.0;
                let center_gap = 2.0;
                let btn_w = ((strip.width() - 2.0 * inset - center_gap) * 0.5).max(24.0);
                let up_r = Rect::from_min_size(pos2(strip.left() + inset, strip.top()), vec2(btn_w, arrow_h));
                let dn_r = Rect::from_min_size(pos2(up_r.right() + center_gap, strip.top()), vec2(btn_w, arrow_h));
                let up_resp = ui.interact(up_r, overflow_id.with("up"), if can_up { Sense::click() } else { Sense::hover() });
                if can_up {
                    ui.painter().rect_filled(up_r, T.rc(), if up_resp.hovered() { T.hover } else { T.panel_alt });
                    ui.painter().rect_stroke(up_r, T.rc(), Stroke::new(1.0, if up_resp.hovered() { T.text_dim } else { T.control_edge }), StrokeKind::Inside);
                }
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(up_r.center(), vec2(12.0, 12.0)),
                    Icon::ChevronUp,
                    if !can_up { T.text_faint } else if up_resp.hovered() { T.icon_hot } else { T.icon },
                );
                a11y::control(ui, &up_resp, Role::Button, tr!("Scroll tools up"), None);
                if up_resp.on_hover_text(tr!("Scroll tools up")).clicked() && can_up {
                    let next = (off - (TOOL_BUTTON + gap.y) * 3.0).max(0.0);
                    ui.ctx().data_mut(|d| d.insert_temp(pending_id, next));
                    ui.ctx().request_repaint();
                }
                let dn_resp = ui.interact(dn_r, overflow_id.with("dn"), if can_down { Sense::click() } else { Sense::hover() });
                if can_down {
                    ui.painter().rect_filled(dn_r, T.rc(), if dn_resp.hovered() { T.hover } else { T.panel_alt });
                    ui.painter().rect_stroke(dn_r, T.rc(), Stroke::new(1.0, if dn_resp.hovered() { T.text_dim } else { T.control_edge }), StrokeKind::Inside);
                }
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(dn_r.center(), vec2(12.0, 12.0)),
                    Icon::ChevronDown,
                    if !can_down { T.text_faint } else if dn_resp.hovered() { T.icon_hot } else { T.icon },
                );
                a11y::control(ui, &dn_resp, Role::Button, tr!("Scroll tools down"), None);
                if dn_resp.on_hover_text(tr!("More tools below — click or scroll down")).clicked() && can_down {
                    let next = (off + (TOOL_BUTTON + gap.y) * 3.0).min(max_off);
                    ui.ctx().data_mut(|d| d.insert_temp(pending_id, next));
                    ui.ctx().request_repaint();
                }
            }
            ui.ctx().data_mut(|d| {
                d.insert_temp(overflow_id, (can_up, can_down));
            });
            ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0, T.separator));
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 0)).show(ui, |ui| ui.vertical_centered(|ui| tool_footer(app, ui)));
        }
        ToolFlow::Row => {
            let width = (ui.available_width() - 2.0 * (TOOL_BUTTON + gap.x) - 4.0).max(0.0);
            crate::theme::toolbar_scroll_bars(ui);
            egui::ScrollArea::horizontal().id_salt("tools_row").max_width(width).scroll_bar_visibility(visible).show(ui, |ui| {
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(0, 6)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    ui.horizontal(|ui| items(app, ui));
                });
            });
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(0, 6)).show(ui, |ui| ui.horizontal(|ui| tool_footer(app, ui)));
        }
        ToolFlow::Grid => {
            let height = (ui.available_height() - TOOL_BUTTON - gap.y - 4.0).max(0.0);
            egui::ScrollArea::vertical().id_salt("tools_grid").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                    items(app, ui);
                });
            });
            ui.horizontal(|ui| tool_footer(app, ui));
        }
    }
}

fn tool_footer(app: &mut App, ui: &mut egui::Ui) {
    // Snap to Objects (Animate's magnet, ADR 0042): on, dragged points and selections snap
    // to points, lines and fill edges.
    let (rect, resp) = ui.allocate_exact_size(vec2(TOOL_BUTTON, TOOL_BUTTON), Sense::click());
    let on = app.s.style.snap_objects;
    let bg = if on {
        T.active
    } else if resp.hovered() {
        T.header
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, T.rc(), bg);
    let tint = if on { T.on_active } else if resp.hovered() { T.icon_hot } else { T.icon };
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(TOOL_ICON, TOOL_ICON)), Icon::Magnet, tint);
    let name = a11y::with_key(tr!("Snap to Objects"), app.keymap.primary("draw.snap_to_objects"));
    a11y::control(ui, &resp, Role::CheckBox, &name, Some(on));
    let resp = resp.on_hover_text(if on { tr!("{name}: on
Dragged points and selections snap to points, lines and fill edges within 10 pixels.", name = name) } else { tr!("{name}: off
Dragged points and selections snap to points, lines and fill edges within 10 pixels.", name = name) });
    if resp.clicked() {
        app.run("draw.snap_to_objects", json!({}));
    }
    tool_swatches(app, ui);
}

/// The stroke and fill swatches under the tools, as in Animate: the stroke's frame at the top
/// left, the fill behind it. A click on either opens the colour picker (#246); the colour is
/// the tools' (what they draw next) and, with shapes selected, theirs too.
fn tool_swatches(app: &mut App, ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(TOOL_BUTTON, TOOL_BUTTON), Sense::hover());
    let back = Rect::from_min_size(r.left_top() + vec2(14.0, 14.0), vec2(24.0, 24.0));
    let front = Rect::from_min_size(r.left_top() + vec2(2.0, 2.0), vec2(24.0, 24.0));
    // The fill first, so the stroke's frame (on top) takes the clicks where they overlap.
    let fill_resp = ui.interact(back, ui.scope_id().with("tool_fill"), Sense::click());
    let stroke_resp = ui.interact(front, ui.scope_id().with("tool_stroke"), Sense::click());
    #[cfg(test)]
    ui.ctx().data_mut(|d| d.insert_temp(Id::unique("test_toolbar_swatches"), (back, front)));
    let st = &app.s.style;
    let hot = |r: &egui::Response| if r.hovered() { T.selection } else { T.border };
    ui.painter().rect_filled(back, T.rc(), if st.use_fill { to_color32(st.fill) } else { T.field });
    ui.painter().rect_stroke(back, T.rc(), Stroke::new(1.0, hot(&fill_resp)), StrokeKind::Inside);
    ui.painter().rect_filled(front, T.rc(), T.panel);
    ui.painter().rect_stroke(front.shrink(1.0), T.rc(), Stroke::new(5.0, if st.use_stroke { to_color32(st.stroke) } else { T.field }), StrokeKind::Inside);
    ui.painter().rect_stroke(front, T.rc(), Stroke::new(1.0, hot(&stroke_resp)), StrokeKind::Inside);
    for (fill, resp) in [(true, fill_resp), (false, stroke_resp)] {
        let name = if fill { tr!("Fill colour") } else { tr!("Stroke colour") };
        a11y::control(ui, &resp, Role::ColorWell, name, None);
        let resp = resp.on_hover_text(if fill { tr!("Fill colour: click to pick the colour and how clear it is. Each stop of a gradient has its own.") } else { tr!("Stroke colour: click to pick the colour and how clear it is") });
        // As in Animate, the square clicked last is the one swatches set (ADR 0078).
        if resp.clicked() {
            app.colour_target = if fill { crate::swatches_panel::ColourTarget::Fill } else { crate::swatches_panel::ColourTarget::Stroke };
        }
        let st = &app.s.style;
        let (colour, mut none) = if fill { (st.fill, !st.use_fill) } else { (st.stroke, !st.use_stroke) };
        let mut c = rgba(colour);
        let was = none;
        if fill && std::mem::take(&mut app.open_fill_swatch) {
            egui::Popup::open_id(ui.ctx(), resp.id.with("colour_popup"));
        }
        // The fill opens the one colour picker with the fill's type on top (ADR 0074): what the
        // selection is filled with, else the swatch. Solid colours and None go on as below.
        let picked = if fill {
            let (paint, selected) = crate::colour_panel::current(app);
            let shown = (selected || st.use_fill).then_some(paint);
            match crate::colour_panel::popup_for(ui, &resp, resp.id.with("colour_popup"), shown.as_ref(), &crate::colour_panel::bitmaps(app)) {
                Some(crate::colour_panel::FillEdit::Solid(p)) => {
                    c = p;
                    none = false;
                    true
                }
                Some(crate::colour_panel::FillEdit::None(n)) => {
                    none = n;
                    true
                }
                Some(edit) => {
                    app.s.style.use_fill = true;
                    crate::colour_panel::apply_set(app, &edit, true);
                    false
                }
                None => false,
            }
        } else {
            crate::colour::popup_for(ui, &resp, resp.id.with("colour_popup"), &mut c, true, Some(&mut none))
        };
        if picked {
            // No Colour toggled says which; a colour picked turns the colour back on.
            let none = none != was && none;
            let pick = Rgba::new(f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0, f32::from(c[3]) / 255.0);
            let style = &mut app.s.style;
            if fill {
                style.use_fill = !none;
                if !none {
                    style.set_fill_color(pick);
                }
            } else {
                style.use_stroke = !none;
                if !none {
                    style.stroke = pick;
                }
            }
            // Selected shapes take it too (one undo step for a drag in the mixer).
            let shapes = app.s.selected_elements().iter().any(|(_, e)| matches!(e.kind, ElementKind::Shape(_)));
            if shapes {
                let colour = if none { Value::Null } else { json!(crate::colour::to_hex(c, true)) };
                let (label, id, p) = if fill { (tr_noop!("Fill colour"), "element.set_fill", json!({"color": colour})) } else { (tr_noop!("Stroke colour"), "element.set_stroke", json!({"color": colour})) };
                live(app, label, id, p);
            }
        }
    }
}

/// What a gradient or bitmap fill is, for the caption beside its swatch (nothing for a colour).
fn fill_kind_label(p: Option<&Paint>) -> Option<&'static str> {
    match p? {
        Paint::Linear { .. } => Some(tr!("Linear gradient")),
        Paint::Radial { .. } => Some(tr!("Radial gradient")),
        Paint::Bitmap { .. } => Some(tr!("Bitmap fill")),
        Paint::Solid(_) => None,
    }
}

fn rgba(c: Rgba) -> [u8; 4] {
    let c = c.sanitized();
    let b = |v: f32| (v * 255.0).round() as u8;
    [b(c.r), b(c.g), b(c.b), b(c.a)]
}

// ----- edit bar & status ------------------------------------------------------------------

pub fn edit_bar(app: &mut App, ui: &mut egui::Ui) {
    const ZOOM_WIDTH: f32 = 56.0;
    const ZOOM_MENU_LABEL: &str = "   ";
    let stage_size = format!("{} × {} px", app.s.doc.stage.width, app.s.doc.stage.height); // i18n-exempt: stage size, numbers and a unit
    let breadcrumbs = |app: &mut App, ui: &mut egui::Ui| {
        // The scene being edited; the menu switches scenes and manages them.
        let name = app.s.doc.scenes.get(app.s.scene).map_or_else(|| tr!("Scene").to_string(), |s| s.name.clone());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 1.0;
            let inside_symbol = !app.s.editing.is_empty();

            if inside_symbol {
                let label_response = ui.add(
                    egui::Button::new(text(Type::Body, name.clone()).strong())
                        .corner_radius(egui::CornerRadius { nw: T.radius_control, ne: 0, sw: T.radius_control, se: 0 }),
                );

                #[cfg(test)]
                ui.ctx().data_mut(|data| {
                    data.insert_temp(
                        egui::Id::unique("test_scene_label_rect"),
                        label_response.interact_rect,
                    );
                });

                if label_response.gained_focus() {
                    label_response.scroll_to_me(None);
                }
                if label_response.clicked() {
                    app.playing = false;
                    app.frame_sel = None;
                    app.run("symbol.exit", serde_json::json!({"all": true}));
                }
            }

            if inside_symbol {
                let corners = egui::CornerRadius { nw: 0, ne: T.radius_control, sw: 0, se: T.radius_control };

                let widgets = &mut ui.style_mut().visuals.widgets;
                widgets.inactive.corner_radius = corners;
                widgets.hovered.corner_radius = corners;
                widgets.active.corner_radius = corners;
                widgets.open.corner_radius = corners;
            }

            let scene_caption = if inside_symbol { String::new() } else { name };

            let scene_response = egui::ComboBox::from_id_salt("scene")
                .width(if inside_symbol { 32.0 } else { ui.spacing().combo_width })
                .selected_text(text(Type::Body, scene_caption).strong())
                .height(480.0)
                .show_ui(ui, |ui| {
                ui.set_min_width(240.0);
                let scenes: Vec<(String, u32)> = app.s.doc.scenes.iter().map(|s| (s.name.clone(), s.timeline.frame_count())).collect();
                for (i, (n, frames)) in scenes.iter().enumerate() {
                    let r = ui.add(
                        egui::Button::selectable(i == app.s.scene, n.as_str())
                            .right_text(text(Type::DataSmall, format!("{frames} f")).color(T.text_faint))
                            .min_size(egui::vec2(ui.available_width(), ui.spacing().interact_size.y)),
                    );
                    if r.clicked() && i != app.s.scene {
                        app.playing = false;
                        app.frame_sel = None;
                        app.run("scene.select", serde_json::json!({"scene": i}));
                    } else if r.clicked() && !app.s.editing.is_empty() {
                        // The scene itself, from inside a symbol: back to it (ADR 0045).
                        app.playing = false;
                        app.frame_sel = None;
                        app.run("symbol.exit", serde_json::json!({"all": true}));
                    }
                }
                ui.separator();
                for id in ["scene.new", "scene.duplicate", "scene.rename", "scene.delete", "scene.move_up", "scene.move_down"] {
                    crate::menus::cmd_item(app, ui, id);
                }
            })
            .response;

            #[cfg(test)]
            ui.ctx().data_mut(|data| {
                data.insert_temp(
                    egui::Id::unique("test_scene_arrow_rect"),
                    scene_response.interact_rect,
                );
                data.insert_temp(
                    egui::Id::unique("test_scene_arrow_id"),
                    scene_response.id,
                );
            });

            if scene_response.gained_focus() {
                scene_response.scroll_to_me(None);
            }
            scene_response.set_name(tr!("Scene"));
        });
        // The symbols open for editing (ADR 0045), as in Animate's edit bar: a click on one
        // goes back to it; the last is the one being edited.
        // A group (ADR 0073) shows as "Group" and a drawing object (ADR 0080) as "Drawing
        // Object", as Animate's edit bar does.
        let open: Vec<String> = app
            .s
            .editing
            .iter()
            .map(|l| match l.symbol() {
                Some(id) => app.s.doc.symbol(id).map_or_else(String::new, |s| s.name.clone()),
                None if l.open == anicraft_engine::editing::Opened::Drawing => tr!("Drawing Object").to_string(),
                None => tr!("Group").to_string(),
            })
            .collect();
        let mut back: Option<usize> = None;
        for (i, name) in open.iter().enumerate() {
            ui.label(text(Type::Caption, "›"));
            if i + 1 == open.len() {
                ui.label(text(Type::Body, name.clone()).strong());
            } else {
                let link = ui.link(text(Type::Body, name.clone())).on_hover_text(tr!("Back to this symbol"));
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("test_crumb_link"), link.id));
                if link.gained_focus() {
                    link.scroll_to_me(None);
                }
                if link.clicked() {
                    back = Some(i + 1);
                }
            }
        }
        if let Some(keep) = back {
            app.playing = false;
            while app.s.editing.len() > keep && app.run("symbol.exit", serde_json::json!({})).is_some() {}
        }
        ui.label(text(Type::Caption, "›"));
        let layer = app.s.active_layer().map_or("—".to_string(), |l| l.name.clone());
        let _last = ui.label(text(Type::Body, layer).color(T.text_dim));
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("test_last_crumb"), (_last.rect, ui.clip_rect())));
    };
    let view_controls = |app: &mut App, ui: &mut egui::Ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let ppp = ui.ctx().pixels_per_point();
            let z = app.view.zoom * ppp;
            let canvas = app.stage_cache.canvas;
            // The presets arrow alone opens the menu, as in Animate: clicking the text never does.
            // The arrow is an icon drawn over a blank button (the fonts may lack an arrow glyph).
            let arrow = ui.menu_button(ZOOM_MENU_LABEL, |ui| {
                if ui.selectable_label(false, tr!("Fit in window")).clicked() {
                    ui.close();
                    app.view.fit = true;
                }
                for pct in [25.0f32, 50.0, 100.0, 200.0, 400.0, 800.0] {
                    if ui.selectable_label((z * 100.0 - pct).abs() < 0.5, text(Type::Data, format!("{pct:>4.0}%"))).clicked() {
                        ui.close();
                        app.zoom_about(canvas, canvas.center(), pct / (100.0 * ppp), ppp);
                    }
                }
            });
            crate::icons::paint(ui.painter(), Rect::from_center_size(arrow.response.rect.center(), vec2(12.0, 12.0)), Icon::ChevronDown, if arrow.response.hovered() { T.icon_hot } else { T.icon });
            if arrow.response.gained_focus() {
                arrow.response.scroll_to_me(None);
            }
            arrow.response.set_name(tr!("Zoom presets"));
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("zoom_arrow"), arrow.response.rect));
            // Enter submits the displayed percentage; other focus loss applies only edits.
            let was_editing = app.zoom_text.is_some();
            let mut draft = app.zoom_text.take().unwrap_or_else(|| ZoomDraft { text: format!("{:>4.0}%", z * 100.0), edited: false });
            let field = with_type(ui, Type::Data, |ui| {
                ui.add(egui::TextEdit::singleline(&mut draft.text).desired_width(ZOOM_WIDTH).char_limit(7)).named(tr!("Zoom"))
            });
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("zoom_field"), field.rect));
            if field.gained_focus() {
                field.scroll_to_me(None);
            }
            if !was_editing && field.gained_focus() && !field.changed() {
                // Type digits over digits, not over the percent sign.
                draft.text = format!("{:.0}", z * 100.0);
            }
            draft.edited |= field.changed();
            let enter = (field.has_focus() || (was_editing && field.lost_focus())) && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if field.lost_focus() || enter {
                let typed = draft.text.trim();
                let typed = typed.strip_suffix('%').unwrap_or(typed).trim();
                if (draft.edited || enter)
                    && let Ok(pct) = typed.parse::<f32>()
                    && pct.is_finite()
                {
                    app.zoom_about(canvas, canvas.center(), pct / (100.0 * ppp), ppp);
                }
                if enter {
                    ui.memory_mut(|m| m.surrender_focus(field.id));
                }
            } else if field.has_focus() {
                app.zoom_text = Some(draft);
            }
            // Beside the zoom, as in Animate (#251): a toggle, on = the pasteboard is hidden.
            let clip = app.view.clip_to_stage;
            let clip_button = crate::timeline::icon_button(ui, tr!("Clip content outside the stage"), Some(clip), Icon::ClipStage);
            if clip_button.gained_focus() {
                clip_button.scroll_to_me(None);
            }
            if clip_button.clicked() {
                app.view.clip_to_stage = !clip;
            }
            ui.label(text(Type::Data, &stage_size).color(T.text_faint));
        });
    };
    let label_width = |label: &str, font| ui.painter().layout_no_wrap(label.to_owned(), font, T.text).rect.width();
    let spacing = ui.spacing();
    let button_width = |label| {
        (label_width(label, crate::theme::font(Type::Body)) + 2.0 * spacing.button_padding.x).max(spacing.interact_size.x)
    };
    let view_width = label_width(&stage_size, crate::theme::font(Type::Data))
        + button_width(ZOOM_MENU_LABEL)
        + ZOOM_WIDTH + crate::theme::TARGET + 4.0 // Clip button, sized by timeline::icon_button.
        + 3.0 * spacing.item_spacing.x;
    // Reserve the controls first. Even on a very narrow Stage, leave room to
    // scroll each group independently without moving the other one off screen.
    let available = (ui.available_width() - spacing.item_spacing.x).max(0.0);
    let crumb_width = (available - view_width).max((2.0 * crate::theme::TARGET).min(available * 0.5));
    crate::theme::toolbar_scroll_bars(ui);
    ui.horizontal_centered(|ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        let strip = || egui::ScrollArea::horizontal().min_scrolled_width(0.0).auto_shrink([false, false]);
        strip().id_salt("stage_edit_overflow").max_width(crumb_width).show(ui, |ui| {
            breadcrumbs(app, ui);
        });
        strip().id_salt("stage_view_overflow").show(ui, |ui| {
            ui.set_min_width(view_width);
            view_controls(app, ui);
        });
    });
}

pub fn status_bar(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal_centered(|ui| {
        let now = ui.input(|i| i.time);
        // Readouts from the right first; the message takes the rest and is cut short (whole on
        // hover) rather than running under them. Narrow windows and large interface scales drop
        // the render and cache diagnostics before the message.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let wide = ui.available_width() >= 1000.0;
            let diag = app.prefs.show_diagnostics;
            let small = |t: String| text(Type::Data, t).color(T.text_faint);
            let undo_steps = app.s.history().undo_len();
            if diag {
                ui.label(small(tr!("undo {steps} · {size} MB", steps = undo_steps, size = format!("{:.1}", app.s.history().bytes() as f32 / (1024.0 * 1024.0)))));
                ui.add_space(12.0);
            } else if undo_steps > 0 {
                ui.label(small(trn!("{n} undo step", "{n} undo steps", undo_steps)));
                ui.add_space(12.0);
            }
            // An assistant can edit this window (ADR 0104): always in view while that is so.
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(port) = crate::remote::port(app) {
                ui.label(text(Type::Label, tr!("Remote control on (port {port})", port = port)).color(T.text_faint))
                    .on_hover_text(tr!("An assistant can edit this document through a control port on this computer. Its edits appear here at once and undo like your own. Started with --control; close AnimateStrike to turn it off."));
                ui.add_space(12.0);
            }
            // Agents in the open window: in view while they can edit it, and when they can't
            // although they are allowed, with why.
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(status) = crate::remote::agents_status(app) {
                if let Some(problem) = status.problem.as_ref().filter(|p| !matches!(p, craft_automation::agents::LinkProblem::NotAllowed)) {
                    ui.label(text(Type::Label, tr!("AI agents can't connect")).color(T.error)).on_hover_text(problem.to_string());
                    ui.add_space(12.0);
                } else if status.port.is_some() {
                    ui.label(text(Type::Label, tr!("AI agents on")).color(T.text_faint))
                        .on_hover_text(tr!("AI agents can edit this document while enabled in Preferences › Agents. Their edits appear here at once and undo like your own. Only local programs can connect."));
                    ui.add_space(12.0);
                }
            }
            if let Some(a) = crate::autosave::status(app, now) {
                ui.label(small(a)).on_hover_text(tr!("A recovery copy of your unsaved work. If AnimateStrike closes unexpectedly, the next start offers it back."));
                ui.add_space(12.0);
            }
            if diag && wide {
                if let Some((n, mb, hit)) = app.stage_cache.stats() {
                    ui.label(small(tr!("cache {frames} fr · {size} MB · {hit}% hit", frames = n, size = format!("{mb:.0}"), hit = format!("{hit:.0}"))));
                    ui.add_space(12.0);
                }
                let (ready, needed) = app.stage_cache.ready;
                let ms = format!("{:.1}", app.stage_cache.ms);
                let line = match renderer_tag(app) {
                    Some(renderer) => tr!("render {ms} ms · {renderer} · tiles {ready}/{needed}", ms = ms, renderer = renderer, ready = ready, needed = needed),
                    None => tr!("render {ms} ms · tiles {ready}/{needed}", ms = ms, ready = ready, needed = needed),
                };
                ui.label(small(line));
                ui.add_space(12.0);
            }
            if let Some(p) = app.cursor_stage {
                ui.label(small(format!("x {:.0}  y {:.0}", p.x, p.y)));
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let msg = app.status.as_ref().filter(|s| s.error || now - s.at < 8.0 || s.at == 0.0);
                let (line, colour) = match msg {
                    Some(s) => (s.text.as_str(), if s.error { T.error } else { T.text_dim }),
                    None => (crate::i18n::t(app.tool.hint()), color(Type::Label)),
                };
                let r = ui.add(egui::Label::new(text(Type::Label, line).color(colour)).truncate());
                // Screen readers announce what an action did ("Deleted layer — Ctrl+Z to undo")
                // without moving focus (a polite live region).
                ui.ctx().accesskit_node_builder(r.id, |n| n.set_live(egui::accesskit::Live::Polite));
            });
        });
    });
}

/// Who draws the stage, when this build can draw it on the GPU (ADR 0019): "GPU", or "CPU"
/// with what kept the GPU out.
fn renderer_tag(app: &App) -> Option<String> {
    use crate::gpu_stage::State;
    if !crate::gpu_stage::AVAILABLE {
        return None;
    }
    Some(match (app.stage_cache.gpu.state(), &app.stage_cache.drawn_by) {
        (State::Starting, _) => tr!("GPU starting").into(),
        (State::Failed(_), _) => tr!("CPU (GPU unavailable)").into(),
        (State::Stopped { retry_at: Some(_), .. }, _) => tr!("CPU (GPU stopped; trying again soon)").into(),
        (State::Stopped { retry_at: None, .. }, _) => tr!("CPU (GPU stopped)").into(),
        (State::Running { .. }, Some((true, _))) => "GPU".into(), // i18n-exempt: renderer name
        (State::Running { .. }, Some((false, Some(why)))) => tr!("CPU for {reason}", reason = crate::i18n::t_dyn(why)),
        _ => "CPU".into(), // i18n-exempt: renderer name
    })
}

// ----- right dock ---------------------------------------------------------------------------

pub(crate) fn rgb(c: Rgba) -> [u8; 3] {
    let c = c.sanitized();
    [(c.r * 255.0).round() as u8, (c.g * 255.0).round() as u8, (c.b * 255.0).round() as u8]
}

pub(crate) fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// Runs a command from a continuously-edited widget, coalescing into one undo step.
pub(crate) fn live(app: &mut App, label: &str, id: &str, p: Value) {
    app.s.begin_gesture(label);
    app.run(id, p);
}

/// A live edit that moves, sizes or turns the selection (the Position, Size, Scale and Rotation
/// fields): selected raw shapes then float where they land and merge with the drawing under
/// them once deselected, as after a move on the stage (ADR 0122, #571).
/// A refused edit (a scale of zero) moved nothing, so it leaves the selection as it was.
fn live_move(app: &mut App, label: &str, id: &str, p: Value) {
    app.s.begin_gesture(label);
    if app.run(id, p).is_some() {
        app.drop_raw();
    }
}

/// A symbol's 9-slice guides (ADR 0055): Animate's "Enable guides for 9-slice scaling" and,
/// when on, where the four guides are (in the symbol's space; also dragged on the stage while
/// the symbol is open). `place` keeps two copies of the controls apart (Library, Properties).
pub(crate) fn scale_grid_props(app: &mut App, ui: &mut egui::Ui, id: anicraft_engine::doc::SymbolId, place: &str) {
    let Some(grid) = app.s.doc.symbol(id).map(|s| s.scale_grid) else { return };
    let mut on = grid.is_some();
    ui.push_id(place, |ui| {
        let tip = tr!("Scaled instances keep the corners outside the guides unscaled, stretch the edges one way and the centre both ways (for buttons and panels). Edit the symbol to drag the guides");
        if crate::theme::checkbox(ui, &mut on, tr!("Enable guides for 9-slice scaling")).on_hover_text(tip).changed() {
            app.run("symbol.set_scale_grid", json!({"symbol": id.0, "on": on}));
        }
        let Some(g) = grid else { return };
        let limit = anicraft_engine::doc::MAX_GRID_COORD;
        let (mut l, mut r, mut t, mut b) = (g.left, g.right, g.top, g.bottom);
        let mut changed = None;
        row(ui, tr!("Guides x"), |ui| {
            if ui.add(egui::DragValue::new(&mut l).range(-limit..=g.right).speed(0.5).max_decimals(1)).named(tr!("Left 9-slice guide")).changed() {
                changed = Some(("left", l));
            }
            if ui.add(egui::DragValue::new(&mut r).range(g.left..=limit).speed(0.5).max_decimals(1)).named(tr!("Right 9-slice guide")).changed() {
                changed = Some(("right", r));
            }
        });
        row(ui, tr!("Guides y"), |ui| {
            if ui.add(egui::DragValue::new(&mut t).range(-limit..=g.bottom).speed(0.5).max_decimals(1)).named(tr!("Top 9-slice guide")).changed() {
                changed = Some(("top", t));
            }
            if ui.add(egui::DragValue::new(&mut b).range(g.top..=limit).speed(0.5).max_decimals(1)).named(tr!("Bottom 9-slice guide")).changed() {
                changed = Some(("bottom", b));
            }
        });
        if let Some((key, v)) = changed {
            live(app, tr_noop!("Move 9-Slice Guide"), "symbol.set_scale_grid", json!({"symbol": id.0, key: v}));
        }
    });
}

/// A property row for values: proportional label (left-aligned column), monospace fields.
pub(crate) fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    crate::theme::form_row(ui, crate::theme::FORM_LABEL_DOCK, label, |ui| with_type(ui, Type::Data, add));
}

/// A property row whose field holds prose (names, labels, preset choices).
pub(crate) fn row_prose(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    crate::theme::form_row(ui, crate::theme::FORM_LABEL_DOCK, label, add);
}

/// A swatch's colour with the alpha the picker keeps.
fn with_alpha(c: [u8; 3], a: f32) -> Rgba {
    Rgba::new(f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0, a)
}

/// The Colour panel (ADR 0075): the stroke and fill colours new drawing uses, and, with
/// something selected, the selection's (one undo step per change), with Swap and Black and
/// White as in Animate.
pub(crate) fn colour_panel(app: &mut App, ui: &mut egui::Ui) {
    let mut st = app.s.style.clone();
    let to_rgba = |c: [u8; 4]| Rgba::new(f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0, f32::from(c[3]) / 255.0);
    let (mut stroke, mut fill) = (rgba(st.stroke), rgba(st.fill));
    let (mut stroke_changed, mut fill_changed) = (false, false);
    let mut target = app.colour_target;
    // The swatch under the pointer, previewed on the selection (#436).
    let (mut stroke_hover, mut fill_hover) = (None, None);
    row(ui, tr!("Stroke"), |ui| {
        let r = crate::colour::button_alpha(ui, &mut stroke).named(tr!("Stroke colour"));
        stroke_hover = crate::colour::hovered_swatch(ui.ctx(), &r);
        if r.clicked() {
            target = crate::swatches_panel::ColourTarget::Stroke;
        }
        stroke_changed = r.changed();
        ui.label(text(Type::Data, crate::colour::to_hex(stroke, true)).color(T.text_dim));
    });
    row(ui, tr!("Fill"), |ui| {
        let r = crate::colour::button_alpha(ui, &mut fill).named(tr!("Fill colour"));
        fill_hover = crate::colour::hovered_swatch(ui.ctx(), &r);
        if r.clicked() {
            target = crate::swatches_panel::ColourTarget::Fill;
        }
        fill_changed = r.changed();
        ui.label(text(Type::Data, crate::colour::to_hex(fill, true)).color(T.text_dim));
    });
    let mut undo = tr_noop!("Colour");
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr!("Swap")).on_hover_text(tr!("Swap the stroke and fill colours")).clicked() {
            (stroke, fill) = (fill, stroke);
            (stroke_changed, fill_changed, undo) = (true, true, tr_noop!("Swap Colours"));
        }
        if ui.button(tr!("Black and White")).on_hover_text(tr!("A black stroke and a white fill")).clicked() {
            (stroke, fill) = ([0, 0, 0, 255], [255, 255, 255, 255]);
            (stroke_changed, fill_changed, undo) = (true, true, tr_noop!("Black and White"));
        }
    });
    app.colour_target = target;
    if let Some(h) = stroke_hover {
        app.preview_paint(PaintPreview::Stroke(with_alpha(h, f32::from(stroke[3]) / 255.0)));
    }
    if let Some(h) = fill_hover {
        app.preview_paint(PaintPreview::Fill(with_alpha(h, f32::from(fill[3]) / 255.0)));
    }
    crate::swatches_panel::target_toggle(app, ui);
    if !(stroke_changed || fill_changed) {
        ui.label(text(Type::Caption, if app.s.selection.is_empty() { tr!("New shapes and text use these colours.") } else { tr!("Changes apply to the selection and to new drawing.") }));
        return;
    }
    if stroke_changed {
        st.stroke = to_rgba(stroke);
    }
    if fill_changed {
        st.set_fill_color(to_rgba(fill));
    }
    app.s.style = st;
    if !app.s.selection.is_empty() {
        if stroke_changed {
            live(app, undo, "element.set_stroke", json!({"color": crate::colour::to_hex(stroke, true)}));
        }
        if fill_changed {
            live(app, undo, "element.set_fill", json!({"color": crate::colour::to_hex(fill, true)}));
        }
    }
}

/// The Align panel: align edges or centres, distribute, relative to the selection or the stage.
pub(crate) fn align_panel(app: &mut App, ui: &mut egui::Ui) {
    let has_sel = !app.s.selection.is_empty();
    let button = |app: &mut App, ui: &mut egui::Ui, icon: Icon, id: &str| {
        let (rect, resp) = ui.allocate_exact_size(vec2(TARGET + 4.0, TARGET), if has_sel { Sense::click() } else { Sense::hover() });
        if has_sel && resp.hovered() {
            ui.painter().rect_filled(rect, T.rc(), T.hover);
        }
        icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(18.0, 18.0)), icon, if !has_sel { T.text_faint } else if resp.hovered() { T.icon_hot } else { T.icon });
        let spec = anicraft_engine::find_command(id);
        let tip = spec.map_or_else(String::new, |c| match app.keymap.primary(c.id) {
            Some(k) => format!("{} ({})", crate::i18n::t_cmd(c.id, c.label), crate::platform::shortcut_label(k)),
            None => crate::i18n::t_cmd(c.id, c.label).to_string(),
        });
        a11y::control(ui, &resp, Role::Button, &tip, None);
        let tip = if has_sel { tip } else { tr!("{command}\nSelect something to align", command = tip) };
        if resp.on_hover_text(tip).clicked() {
            // Leave it unset when off, so a single shape still aligns to the stage.
            app.run(id, if app.align_to_stage { json!({"to_stage": true}) } else { json!({}) });
        }
    };
    // Rows wrap in a narrow dock (ADR 0087): the vertical alignments go under the horizontal.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (icon, id) in [(Icon::AlignLeft, "align.left"), (Icon::AlignHCenter, "align.hcenter"), (Icon::AlignRight, "align.right")] {
            button(app, ui, icon, id);
        }
        ui.add_space(10.0);
        for (icon, id) in [(Icon::AlignTop, "align.top"), (Icon::AlignVCenter, "align.vcenter"), (Icon::AlignBottom, "align.bottom")] {
            button(app, ui, icon, id);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        button(app, ui, Icon::DistributeH, "align.distribute_h");
        button(app, ui, Icon::DistributeV, "align.distribute_v");
        ui.add_space(10.0);
        button(app, ui, Icon::SpaceH, "align.space_h");
        button(app, ui, Icon::SpaceV, "align.space_v");
    });
    // Match Size (#566): to the largest selected object, or with To stage to the stage.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        button(app, ui, Icon::MatchWidth, "align.match_width");
        button(app, ui, Icon::MatchHeight, "align.match_height");
        button(app, ui, Icon::MatchSize, "align.match_size");
        ui.add_space(12.0);
        crate::theme::checkbox(ui, &mut app.align_to_stage, text(Type::Body, tr!("To stage"))).on_hover_text(tr!("Align to the stage instead of the selection's bounds (a single shape always aligns to the stage)"));
    });
}

/// Undo history: past steps (click to go back), the current state, and redoable steps (dimmed).
/// Ctrl+click picks steps (Shift+click a range) for Save As Command, which keeps them as a
/// saved command in the Commands menu (ADR 0097); so does each step's context menu.
pub(crate) fn history(app: &mut App, ui: &mut egui::Ui) {
    let picked: std::collections::BTreeSet<usize> = crate::macros_ui::picked(app).into_iter().collect();
    let hist = app.s.history();
    let past: Vec<String> = hist.undo_labels().map(str::to_string).collect();
    let future: Vec<String> = hist.redo_labels().map(str::to_string).collect();
    let evicted = hist.evicted;
    let mut target = None;
    // (step, toggle, range)
    let mut pick: Option<(usize, bool, bool)> = None;
    let mut save = false;
    let footer = crate::theme::TARGET + 8.0;
    let tip = tr!("Click to go back to this step · Ctrl+click picks it for Save As Command, Shift+click a range");
    egui::ScrollArea::vertical().id_salt("history").max_height((ui.available_height() - footer).max(crate::theme::TARGET)).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
        let base = if evicted > 0 { tr!("… older steps freed (memory budget)") } else { tr!("Opened document") };
        if ui.selectable_label(past.is_empty() && picked.is_empty(), text(Type::Body, base).color(if evicted > 0 { T.text_faint } else { T.text_dim })).clicked() {
            target = Some(0);
        }
        let rows = past.iter().map(|l| (l, false)).chain(future.iter().map(|l| (l, true)));
        for (i, (label, undone)) in rows.enumerate() {
            let current = i + 1 == past.len();
            let on = picked.contains(&i);
            let shown = crate::i18n::t_dyn(label).into_owned();
            // With steps picked, the picks are highlighted and the current step is marked.
            let shown = if current && !picked.is_empty() { format!("› {shown}") } else { shown };
            let t = if undone { text(Type::Body, shown).color(T.text_faint).italics() } else { text(Type::Body, shown) };
            let r = ui.selectable_label(if picked.is_empty() { current } else { on }, t).on_hover_text(tip);
            if r.clicked() {
                let m = ui.input(|i| i.modifiers);
                if m.command || m.shift {
                    pick = Some((i, m.command, m.shift));
                } else {
                    target = Some(i + 1);
                }
            }
            r.context_menu(|ui| {
                if ui.button(if on { tr!("Unpick Step") } else { tr!("Pick for Save As Command") }).clicked() {
                    pick = Some((i, true, false));
                    ui.close();
                }
                if ui.button(tr!("Save As Command…")).clicked() {
                    if !on {
                        pick = Some((i, true, false));
                    }
                    save = true;
                    ui.close();
                }
            });
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.set_min_height(crate::theme::TARGET);
        if picked.is_empty() {
            ui.add(egui::Label::new(text(Type::Caption, tr!("Ctrl+click steps to save them as a command"))).wrap());
        } else {
            if ui.button(tr!("Save As Command…")).on_hover_text(tr!("Keep the picked steps as a command in the Commands menu, to run on any selection")).clicked() {
                save = true;
            }
            ui.label(text(Type::Caption, trn!("{n} step picked", "{n} steps picked", picked.len())));
            if ui.small_button(tr!("Clear")).on_hover_text(tr!("Unpick every step")).clicked() {
                crate::macros_ui::clear_picks(app);
            }
        }
    });
    if let Some((i, toggle, range)) = pick {
        crate::macros_ui::pick(app, i, toggle, range);
    }
    if save {
        crate::macros_ui::open_save(app);
    }
    if let Some(t) = target
        && let Err(e) = app.s.travel_to(t)
    {
        // The engine's English, translated when a catalog has that exact message.
        app.status_err(crate::i18n::t_dyn(&e.to_string()).into_owned());
    }
}

pub(crate) fn properties(app: &mut App, ui: &mut egui::Ui) {
    // The selection on every layer (ADR 0044).
    let sel: Vec<_> = app.s.selected_elements().into_iter().map(|(_, e)| e).collect();

    // Share the same mixed-value comparisons across the header and the remaining rows.
    let mixed_values = crate::mixed::of(&app.s.doc, &sel);
    let instances = !sel.is_empty() && sel.iter().all(|e| matches!(e.kind, ElementKind::Symbol { .. }));
    // Any artwork beside an instance counts, mergeable or a drawing object: the instance rows
    // must not vanish because the shape beside them does not merge.
    let mixed_art = sel.iter().any(|e| matches!(e.kind, ElementKind::Symbol { .. }))
        && sel.iter().any(|e| !matches!(e.kind, ElementKind::Symbol { .. }));
    let layers = app.s.selected_layers();
    let posed = !layers.is_empty() && layers.iter().all(|id| app.s.timeline().layer(*id).is_some_and(|l| l.kind == anicraft_engine::doc::LayerKind::Armature));
    let header_actions = (instances || mixed_art) && !posed;
    if header_actions {
        // The instances' own rows (Type, name, Swap) stay in a mixed selection: they touch only
        // the instances, so the artwork beside them is left as it is.
        let first_instance = sel.iter().find(|e| matches!(e.kind, ElementKind::Symbol { .. }));
        let instance_count = sel.iter().filter(|e| matches!(e.kind, ElementKind::Symbol { .. })).count();
        ui.push_id("prop_instance_header", |ui| {
            if mixed_art {
                ui.label(text(Type::Heading, tr!("Mixed")));
            }
            if let Some(first) = first_instance {
                instance_header(app, ui, first, instance_count > 1, &mixed_values);
            }
            ui.separator();
            selection_actions(app, ui, &sel);
            ui.separator();
        });
    }

    // ---- while typing on the stage: the selected characters' style (ADR 0085) ----
    app.text_props_rect = None;
    if let Some(title) = app.text_edit.as_ref().map(crate::rich_edit::title) {
        section(ui, "prop_text_selection", Section::Rule, &title, None, |ui| crate::rich_edit::selection_rows(app, ui));
    }
    // ---- tool options first while a drawing tool is in hand: they're what you reach for ----
    // (While typing, the selected characters' section above takes the Text tool's place.)
    let typing = app.text_edit.is_some();
    if (!typing || app.tool != Tool::Text) && matches!(app.tool, Tool::Lasso | Tool::RectPrimitive | Tool::OvalPrimitive | Tool::Rect | Tool::Oval | Tool::Star | Tool::Line | Tool::Pen | Tool::Text | Tool::Pencil | Tool::Brush | Tool::PaintBrush | Tool::Eraser | Tool::PaintBucket | Tool::InkBottle | Tool::Eyedropper) {
        let title = tr!("{tool} tool", tool = crate::i18n::t(app.tool.label()));
        section(ui, "prop_tool", Section::Rule, &title, None, |ui| tool_props(app, ui));
    }
    if app.tool == Tool::Transform {
        let title = tr!("{tool} tool", tool = crate::i18n::t(app.tool.label()));
        section(ui, "prop_tool", Section::Rule, &title, None, |ui| transform_origin_row(app, ui));
    }
    // ---- the camera, with the Camera tool or its layer active (ADR 0027) ----
    let camera_layer = app.s.timeline().camera_layer().map(|l| l.id);
    if camera_layer.is_some() && (app.tool == Tool::Camera || camera_layer == Some(app.s.layer)) {
        section(ui, "prop_camera", Section::Rule, tr!("Camera"), None, |ui| camera_props(app, ui));
    }
    // ---- the bone picked on the stage (ADR 0043) ----
    if let Some(id) = app.bone_sel {
        let name = app.s.timeline().layers.iter().find_map(|l| l.armature.as_ref().and_then(|a| a.bone(id)).map(|b| b.name.clone()));
        if let Some(name) = name {
            let title = if name.is_empty() { tr!("Bone").to_string() } else { tr!("Bone: {name}", name = name) };
            section(ui, "prop_bone", Section::Rule, &title, None, |ui| bone_props(app, ui, id));
        }
    }
    // ---- Asset Warp (ADR 0079): the warped artwork picked with the tool, or selected ----
    let warp_target = app.warp_pin.map(|(e, _)| e).or_else(|| match sel.as_slice() {
        [e] if matches!(&e.kind, ElementKind::Shape(sh) if sh.live_warp().is_some()) => Some(e.id),
        _ => None,
    });
    if app.tool == Tool::Warp || warp_target.is_some() {
        section(ui, "prop_warp", Section::Rule, tr!("Asset Warp"), None, |ui| warp_props(app, ui, warp_target));
    }
    if let Some(e) = sel.first() {
        // One count per template: the layers' phrase is its own plural, with its preposition, so
        // its grammar travels with it, and the outer sentence places it.
        let title = match (sel.len(), app.s.selected_layers().len()) {
            (1, _) => element_title(&app.s.doc, e),
            (n, 0 | 1) => trn!("{n} element", "{n} elements", n),
            (n, l) => trn!("{n} element {on_layers}", "{n} elements {on_layers}", n, on_layers = trn!("on {n} layer", "on {n} layers", l)),
        };
        // A Rectangle or Oval Primitive's own options (ADR 0142), while its outline is theirs:
        // first, because they are what a primitive is selected for.
        if let [one] = sel.as_slice()
            && let ElementKind::Shape(sh) = &one.kind
            && let Some(p) = sh.live_primitive()
        {
            section(ui, "prop_primitive", Section::Rule, crate::i18n::t(crate::primitives::title(&p)), None, |ui| crate::primitives::selected_rows(app, ui, one.id, p));
        }
        // The same section id either way, so its open state survives a change of selection. With
        // header actions the instance header stays outside it, and its rows fold like any other.
        section(ui, "prop_selection", Section::Rule, &title, None, |ui| selection_props(app, ui, e, &sel, header_actions, &mixed_values));
    } else if let Some((id, name)) = app.s.editing_symbol().and_then(|id| app.s.doc.symbol(id).map(|x| (id, x.name.clone()))) {
        // Inside a symbol, nothing selected: the symbol's own settings (ADR 0055).
        section(ui, "prop_symbol", Section::Rule, &tr!("Symbol: {name}", name = name), None, |ui| scale_grid_props(app, ui, id, "open"));
    } else {
        section(ui, "prop_document", Section::Rule, tr!("Document"), None, |ui| document_props(app, ui));
    }
    // ---- frame ----
    let frame = app.s.frame;
    if let Some(layer) = app.s.active_layer().cloned() {
        // Mixed title: prose label, data value.
        let detail = format!("{} · {}", frame + 1, layer.name);
        section(ui, "prop_frame", Section::Rule, tr!("Frame"), Some(&detail), |ui| frame_props(app, ui, &layer, frame));
        // ---- the layer's effects, and the keyframe's (ADR 0141) ----
        let picked = app.s.picked_layers().len();
        let detail = if picked > 1 { trn!("{n} layer", "{n} layers", picked) } else { layer.name.clone() };
        section(ui, "prop_layer_effects", Section::Rule, tr!("Layer effects"), Some(&detail), |ui| {
            // Its rows are the selection's own rows again: their ids are kept apart.
            ui.push_id("layer_effects", |ui| layer_effects(app, ui, &layer, frame));
        });
    }
}

/// Properties › Layer effects (ADR 0141): a colour effect, a blend mode and filters for
/// everything the layer draws, on every frame or over the keyframe at the playhead, as
/// Animate's Frame properties offer them. With several layers selected in the layer list a
/// change applies to them all, and rows where they differ say "mixed".
fn layer_effects(app: &mut App, ui: &mut egui::Ui, layer: &anicraft_engine::doc::Layer, frame: u32) {
    use anicraft_engine::doc::{Effects, takes_effects};
    if !takes_effects(layer.kind) {
        ui.label(text(Type::Caption, tr!("Effects apply to layers that draw artwork: a folder, the camera, a mask or a guide layer takes none.")));
        return;
    }
    let has_key = layer.keyframe_at(frame).is_some();
    let mut scope = if app.effects_scope == EffectOf::Frame && has_key { EffectOf::Frame } else { EffectOf::Layer };
    row_prose(ui, tr!("Apply to"), |ui| {
        if ui.radio(scope == EffectOf::Layer, tr!("Whole layer")).on_hover_text(tr!("The effects apply to everything the layer draws, on every frame")).clicked() {
            scope = EffectOf::Layer;
            app.effects_scope = scope;
        }
        let r = ui.add_enabled(has_key, egui::RadioButton::new(scope == EffectOf::Frame, tr!("This keyframe")));
        let r = r.on_hover_text(tr!("The effects apply over the keyframe at the playhead, inside the layer's own; a classic or shape tween carries them to the next keyframe's")).on_disabled_hover_text(tr!("This frame is empty on the layer: a keyframe's effects need a keyframe"));
        if r.clicked() {
            scope = EffectOf::Frame;
            app.effects_scope = scope;
        }
    });
    // The effects of every selected layer that takes them (the first one's show).
    let all: Vec<Effects> = {
        let tl = app.s.timeline();
        let layers = app.s.picked_layers().into_iter().filter_map(|id| tl.layer(id)).filter(|l| takes_effects(l.kind));
        match scope {
            EffectOf::Frame => layers.filter_map(|l| l.keyframe_at(frame)).map(|k| k.effects.clone()).collect(),
            _ => layers.map(|l| l.effects.clone()).collect(),
        }
    };
    let Some(first) = all.first().cloned() else { return };
    let (colour, blend, filters) = crate::mixed::effects_mixed(&all);
    colour_effect_rows(app, ui, &first.color, colour, scope);
    blend_row(app, ui, first.blend, blend, scope);
    filter_rows(app, ui, &first.filters, filters, scope);
    if all.iter().any(|fx| !fx.is_none()) && ui.button(tr!("Remove Effects")).on_hover_text(tr!("No colour effect, Normal blending and no filters")).named(&scope.name(tr!("Remove Effects"))).clicked() {
        app.run(scope.command(), json!({"clear": true}));
    }
}

/// The Blending row of a movie clip or button instance, or of a layer or keyframe (ADR 0141).
fn blend_row(app: &mut App, ui: &mut egui::Ui, current: anicraft_engine::doc::BlendMode, differs: bool, of: EffectOf) {
    row_prose(ui, tr!("Blending"), |ui| {
        egui::ComboBox::from_id_salt("prop_blend").selected_text(crate::i18n::t(current.label())).show_ui(ui, |ui| {
            for mode in anicraft_engine::doc::BlendMode::ALL {
                if ui.selectable_label(mode == current, crate::i18n::t(mode.label())).clicked() && (mode != current || differs) {
                    match of.of() {
                        None => app.run("element.set_blend", json!({"mode": mode.key()})),
                        Some(_) => app.run(of.command(), json!({"blend": mode.key()})),
                    };
                }
            }
        })
        .response
        .set_name(&of.name(tr!("Blending")));
        mixed(ui, differs);
    });
}

/// A transformation origin's name, as Properties and the status line show it.
pub(crate) fn transform_origin_label(mode: anicraft_engine::TransformOrigin) -> &'static str {
    match mode {
        anicraft_engine::TransformOrigin::Selection => tr!("The whole selection"),
        anicraft_engine::TransformOrigin::Registration => tr!("Each object's own point"),
        anicraft_engine::TransformOrigin::Center => tr!("Each object's centre"),
    }
}

/// What each transformation origin does, for its tooltip.
fn transform_origin_tip(mode: anicraft_engine::TransformOrigin) -> &'static str {
    match mode {
        anicraft_engine::TransformOrigin::Selection => tr!("The selected objects turn, scale and skew together, as one arrangement"),
        anicraft_engine::TransformOrigin::Registration => tr!("Each selected object turns, scales and skews where it stands: a symbol or group about its registration point, anything else about its centre"),
        anicraft_engine::TransformOrigin::Center => tr!("Each selected object turns, scales and skews about the centre of its own box"),
    }
}

/// The Free Transform tool's Transform about row: the mode stays as set from one selection to
/// the next (`modify.transform_origin`; the same command on a key moves to the next mode).
fn transform_origin_row(app: &mut App, ui: &mut egui::Ui) {
    let current = app.s.style.transform_origin;
    let key = app.keymap.primary("modify.transform_origin").map(crate::platform::shortcut_label).filter(|k| !k.is_empty());
    row_prose(ui, tr!("Transform about"), |ui| {
        let tip = match &key {
            Some(k) => tr!("What several selected objects are transformed about. {key} moves to the next choice.", key = k),
            None => tr!("What several selected objects are transformed about. Give Modify › Transform › Next Transformation Origin a key in the shortcut editor to change it from the keyboard.").to_string(),
        };
        egui::ComboBox::from_id_salt("prop_transform_origin")
            .selected_text(transform_origin_label(current))
            .show_ui(ui, |ui| {
                for mode in anicraft_engine::TransformOrigin::ALL {
                    if ui.selectable_label(mode == current, transform_origin_label(mode)).on_hover_text(transform_origin_tip(mode)).clicked() && mode != current {
                        app.run("modify.transform_origin", json!({"mode": mode.key()}));
                    }
                }
            })
            .response
            .on_hover_text(tip)
            .set_name(tr!("Transform about"));
    });
}

/// A symbol type's name, as the Properties panel shows it.
pub(crate) fn symbol_kind_label(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::Graphic => tr!("Graphic"),
        SymbolKind::MovieClip => tr!("Movie clip"),
        SymbolKind::Button => tr!("Button"),
    }
}

/// [`anicraft_engine::element_label`] in the interface language: the selection's title (the
/// same English; `i18n::tests` compares them).
pub(crate) fn element_title(doc: &anicraft_engine::doc::Document, e: &anicraft_engine::doc::Element) -> String {
    let kind = match &e.kind {
        ElementKind::Shape(_) => tr!("Shape").to_string(),
        ElementKind::Symbol { symbol, .. } => match doc.symbol(*symbol) {
            Some(s) => match s.kind {
                SymbolKind::Graphic => tr!("Graphic: {name}", name = s.name),
                SymbolKind::MovieClip => tr!("Movie clip: {name}", name = s.name),
                SymbolKind::Button => tr!("Button: {name}", name = s.name),
            },
            None => tr!("Graphic: missing").to_string(),
        },
        ElementKind::Camera => tr!("Camera").to_string(),
        ElementKind::Group { .. } => tr!("Group").to_string(),
        ElementKind::Text(t) if t.text.trim().is_empty() => text_kind_label(t.kind()).to_string(),
        ElementKind::Text(t) => {
            let first: String = t.text.lines().next().unwrap_or("").chars().take(24).collect();
            let more = if t.text.chars().count() > first.chars().count() { "…" } else { "" };
            tr!("Text: {text}", text = format!("{first}{more}"))
        }
    };
    if e.name.is_empty() { kind } else { tr!("{name} ({kind})", name = e.name, kind = kind) }
}

/// The thinnest stroke the Stroke width field makes (Animate's hairline); the Stroke checkbox
/// removes a stroke (#393).
const STROKE_HAIRLINE: f32 = 0.1;

/// The Scale lock's link (#304): with the lock on, editing one Scale axis (percent, as the
/// Properties panel shows it) adjusts the other so the selection keeps its width:height
/// proportion (multiplicative, not forced equal). `x_changed` says which axis was edited.
/// A degenerate old axis (near zero) cannot divide, so the other axis follows the new value
/// instead. Both sizes are clamped to 1–10000 %, so a typed extreme cannot produce a zero
/// scale; a negative scale is a mirror (#116) and each axis keeps its own direction.
pub(crate) fn linked_scale(old: (f32, f32), now: (f32, f32), x_changed: bool) -> (f32, f32) {
    const MIN: f32 = 1.0;
    const MAX: f32 = 10000.0;
    // The size follows in proportion; each axis keeps its own direction (a mirrored axis stays
    // mirrored, and flipping one axis does not flip the other).
    let size = |v: f32| v.abs().clamp(MIN, MAX);
    let follow = |from: f32, to: f32, other: f32| if from.abs() <= 1e-6 { size(to).copysign(other) } else { size(other * to / from).copysign(other) };
    let (ox, oy) = old;
    let (nx, ny) = now;
    if x_changed { (size(nx).copysign(nx), follow(ox, nx, oy)) } else { (follow(oy, ny, ox), size(ny).copysign(ny)) }
}

/// "mixed" after a value that differs across the selection (the field shows the first one's).
fn mixed(ui: &mut egui::Ui, differs: bool) {
    if differs {
        ui.label(text(Type::Caption, tr!("mixed")).color(T.text_faint)).on_hover_text(tr!("The selected elements differ here; it shows the first one's. A change applies to all of them"));
    }
}

/// Whose colour effect, blend mode and filters the rows edit: the selected elements' (every
/// style), the camera's (ADR 0082: no opacity, so no Alpha style and no alpha channel in
/// Advanced), or those of the layers selected in the layer list or of their keyframes at the
/// playhead (ADR 0141).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EffectOf {
    Selection,
    Camera,
    Layer,
    Frame,
}

impl EffectOf {
    /// The command that sets the colour effect (and, for a layer or keyframe, the blend mode
    /// and the filters).
    fn command(self) -> &'static str {
        match self {
            EffectOf::Selection => "element.set_color_effect",
            EffectOf::Camera => "camera.set",
            EffectOf::Layer => "layer.set_effects",
            EffectOf::Frame => "timeline.set_frame_effects",
        }
    }

    /// The `of` the filter commands take for a layer's or keyframe's list (`None`: the
    /// selection's).
    fn of(self) -> Option<&'static str> {
        match self {
            EffectOf::Selection | EffectOf::Camera => None,
            EffectOf::Layer => Some("layer"),
            EffectOf::Frame => Some("frame"),
        }
    }

    /// `p` with that `of`.
    fn params(self, mut p: Value) -> Value {
        if let Some(k) = self.of() {
            p["of"] = json!(k);
        }
        p
    }

    /// A control's name for assistive technology: its label, saying whose it is for a layer's
    /// or keyframe's rows, so they never share a name with the selection's rows above them.
    fn name(self, label: &str) -> String {
        match self {
            EffectOf::Selection | EffectOf::Camera => label.to_string(),
            EffectOf::Layer => tr!("{name} (layer)", name = label),
            EffectOf::Frame => tr!("{name} (keyframe)", name = label),
        }
    }

    /// A process-wide id of these rows, apart from the same id of another's rows.
    fn id(self, id: egui::Id) -> egui::Id {
        match self.of() {
            None => id,
            Some(k) => id.with(k),
        }
    }
}

pub(crate) fn colour_style_picker(ui: &mut egui::Ui, id: &str, name: &str, current: ColorStyle, allow_alpha: bool) -> Option<ColorStyle> {
    let mut selected = None;
    egui::ComboBox::from_id_salt(id).selected_text(crate::i18n::t(current.label())).show_ui(ui, |ui| {
        for style in ColorStyle::ALL.into_iter().filter(|style| allow_alpha || *style != ColorStyle::Alpha) {
            if ui.selectable_label(style == current, crate::i18n::t(style.label())).clicked() {
                selected = Some(style);
            }
        }
    }).response.set_name(name);
    selected
}

pub(crate) fn advanced_colour_channels() -> [(&'static str, &'static str, &'static str, &'static str); 4] {
    [
        (tr!("Red"), tr!("Red multiplier"), tr!("Red offset"), "red"),
        (tr!("Green"), tr!("Green multiplier"), tr!("Green offset"), "green"),
        (tr!("Blue"), tr!("Blue multiplier"), tr!("Blue offset"), "blue"),
        (tr!("Alpha"), tr!("Alpha multiplier"), tr!("Alpha offset"), "alpha"),
    ]
}

pub(crate) fn advanced_colour_fields(ui: &mut egui::Ui, multiplier: &mut f32, offset: &mut f32, mul_name: &str, off_name: &str) -> (bool, bool) {
    with_type(ui, Type::Data, |ui| {
        let mul = ui.add(egui::DragValue::new(multiplier).suffix(" %").speed(0.5).range(-100.0..=100.0).max_decimals(0)).named(mul_name);
        let add = ui.add(egui::DragValue::new(offset).custom_formatter(|v, _| format!("{v:+.0}")).speed(1.0).range(-255.0..=255.0).max_decimals(0)).named(off_name);
        (mul.changed(), add.changed())
    })
}

/// The colour effect (ADR 0056): Animate's Style menu, then the chosen style's controls. Each
/// change sets that value on every selected element (ADR 0053), or on the camera, as one undo
/// step per drag.
fn colour_effect_rows(app: &mut App, ui: &mut egui::Ui, fx: &ColorEffect, m: crate::mixed::ColorMixed, of: EffectOf) {
    let current = fx.style();
    let cmd = of.command();
    let camera = of == EffectOf::Camera;
    row_prose(ui, tr!("Colour effect"), |ui| {
        let id = if camera { "prop_camera_color_style" } else { "prop_color_style" };
        let name = if camera { tr!("Camera colour effect style").to_string() } else { of.name(tr!("Colour effect style")) };
        if let Some(style) = colour_style_picker(ui, id, &name, current, !camera)
            && (style != current || m.style)
        {
            app.run(cmd, json!({"style": style.key()}));
        }
        mixed(ui, m.style);
    });
    let pct = a11y::SliderLook { suffix: " %", max_decimals: Some(0), ..Default::default() };
    let undo = match of {
        EffectOf::Selection => tr_noop!("Colour Effect"),
        EffectOf::Camera => tr_noop!("Camera Colour Effect"),
        EffectOf::Layer => tr_noop!("Layer Colour Effect"),
        EffectOf::Frame => tr_noop!("Frame Colour Effect"),
    };
    let set = |app: &mut App, p: Value| live(app, undo, cmd, p);
    match *fx {
        ColorEffect::None => {}
        ColorEffect::Alpha(a) => {
            let mut v = a * 100.0;
            row(ui, tr!("Alpha"), |ui| {
                if a11y::slider(ui, &mut v, 0.0..=100.0, &of.name(tr!("Alpha")), pct).changed() {
                    set(app, json!({"alpha": v}));
                }
                mixed(ui, m.alpha);
            });
        }
        ColorEffect::Brightness(b) => {
            let mut v = b * 100.0;
            row(ui, tr!("Brightness"), |ui| {
                if a11y::slider(ui, &mut v, -100.0..=100.0, &of.name(tr!("Brightness")), pct).changed() {
                    set(app, json!({"brightness": v}));
                }
                mixed(ui, m.brightness);
            });
        }
        ColorEffect::Tint { color, amount } => {
            let mut c = rgb(color);
            row(ui, tr!("Tint"), |ui| {
                if crate::colour::button(ui, &mut c).named(&of.name(tr!("Tint colour"))).changed() {
                    set(app, json!({"tint": hex(c)}));
                }
                ui.label(text(Type::Data, hex(c)));
                mixed(ui, m.tint);
            });
            let mut v = amount * 100.0;
            row(ui, tr!("Tint amount"), |ui| {
                if a11y::slider(ui, &mut v, 0.0..=100.0, &of.name(tr!("Tint amount")), pct).changed() {
                    set(app, json!({"tint_amount": v}));
                }
                mixed(ui, m.tint_amount);
            });
        }
        ColorEffect::Advanced(t) => {
            // Each channel: its multiplier in percent, then the offset added (−255..255).
            // The camera has no opacity: its Advanced effect has no alpha channel.
            for (i, (label, mul_name, off_name, key)) in advanced_colour_channels().into_iter().enumerate().take(if camera { 3 } else { 4 }) {
                let mut mv = t.mul.get(i).copied().unwrap_or(1.0) * 100.0;
                let mut ov = t.add.get(i).copied().unwrap_or(0.0) * 255.0;
                row(ui, label, |ui| {
                    let (mul, add) = advanced_colour_fields(ui, &mut mv, &mut ov, &of.name(mul_name), &of.name(off_name));
                    if mul {
                        set(app, json!({format!("{key}_multiplier"): mv}));
                    }
                    if add {
                        set(app, json!({format!("{key}_offset"): ov}));
                    }
                    mixed(ui, m.advanced.get(i).copied().unwrap_or(false) || m.advanced.get(i + 4).copied().unwrap_or(false));
                });
            }
        }
    }
}

fn selection_actions(app: &mut App, ui: &mut egui::Ui, all: &[std::sync::Arc<anicraft_engine::doc::Element>]) {
    ui.horizontal_wrapped(|ui| {
        if all.iter().any(|el| matches!(&el.kind, ElementKind::Shape(sh) if sh.merge))
            && ui.button(tr!("Create Object")).on_hover_text(tr!("Turn the selected raw shapes into a drawing object")).clicked()
        {
            app.invoke("modify.create_object");
        }
        if ui.button(tr!("Convert to Symbol")).clicked() {
            app.invoke("modify.convert_to_symbol");
        }
        // Break Apart stays wherever the selection supports it, mixed selections included:
        // instances, groups, text and drawing objects all break apart in place.
        let breakable = all.iter().any(|el| !matches!(&el.kind, ElementKind::Shape(sh) if sh.merge));
        if breakable && ui.button(tr!("Break Apart")).clicked() {
            app.invoke("modify.break_apart");
        }
    });
}

fn selection_props(app: &mut App, ui: &mut egui::Ui, e: &anicraft_engine::doc::Element, all: &[std::sync::Arc<anicraft_engine::doc::Element>], header_actions: bool, m: &crate::mixed::Mixed) {
    let many = all.len() > 1;
    // Members of an armature (ADR 0084): their bones place them, so only the look is edited
    // here, in place on every pose.
    let tl = app.s.timeline();
    let layers = app.s.selected_layers();
    if !layers.is_empty() && layers.iter().all(|l| tl.layer(*l).is_some_and(|l| l.kind == anicraft_engine::doc::LayerKind::Armature)) {
        colour_effect_rows(app, ui, &e.color, m.color, EffectOf::Selection);
        if let ElementKind::Symbol { symbol, filters, blend, .. } = &e.kind
            && app.s.doc.symbol(*symbol).is_some_and(|x| x.kind != SymbolKind::Graphic)
        {
            filter_rows(app, ui, filters, m.filters, EffectOf::Selection);
            blend_row(app, ui, *blend, m.blend, EffectOf::Selection);
        }
        ui.label(text(Type::Caption, tr!("Posed by its bone: drag it with the Selection tool. Colour effect, blending and filters apply on every pose of the armature.")));
        return;
    }
    // At the top of a shape's properties (#530): the same command as Modify › Shape ›
    // Convert Lines to Fills. A selection with no line leaves the button unavailable, so a
    // click changes nothing and says nothing.
    if matches!(e.kind, ElementKind::Shape(_)) {
        lines_to_fills_button(app, ui);
        ui.add_space(4.0);
    }
    if let ElementKind::Symbol { symbol, events, .. } = &e.kind
        && app.s.doc.symbol(*symbol).is_some_and(|x| x.kind != SymbolKind::Graphic)
    {
        if !header_actions {
            instance_name_row(app, ui, e);
        }
        instance_events(app, ui, events);
    }
    {
        let d = e.transform.decompose();
        let (mut x, mut y, mut sx, mut sy, mut rot) = (d.tx, d.ty, d.sx * 100.0, d.sy * 100.0, d.rotation.to_degrees());
        if many {
            // Several elements: where their combined box is, as in Animate; a change moves them
            // all together.
            let b = app.s.selection_bounds();
            let (ox, oy) = (b.min.x, b.min.y);
            let (mut bx, mut by) = (ox, oy);
            row(ui, tr!("Position"), |ui| {
                let a = ui.add(egui::DragValue::new(&mut bx).prefix("X ").speed(1.0).max_decimals(1)).named(tr!("Position X"));
                let c = ui.add(egui::DragValue::new(&mut by).prefix("Y ").speed(1.0).max_decimals(1)).named(tr!("Position Y"));
                if (a.changed() || c.changed()) && !b.is_empty() {
                    live_move(app, tr_noop!("Move"), "element.translate", json!({"dx": bx - ox, "dy": by - oy}));
                }
            });
        } else {
            row(ui, tr!("Position"), |ui| {
                let a = ui.add(egui::DragValue::new(&mut x).prefix("X ").speed(1.0).max_decimals(1)).named(tr!("Position X"));
                let b = ui.add(egui::DragValue::new(&mut y).prefix("Y ").speed(1.0).max_decimals(1)).named(tr!("Position Y"));
                if a.changed() || b.changed() {
                    live_move(app, tr_noop!("Move"), "element.set_transform", json!({"x": x, "y": y}));
                }
            });
        }
        // Size (#294): the selection's box in stage pixels, as Animate's W and H. A change
        // stretches the artwork from the box's top-left corner, which stays where it is.
        let sb = app.s.selection_bounds();
        if !sb.is_empty() && !matches!(e.kind, ElementKind::Camera) {
            let (w0, h0) = (sb.max.x - sb.min.x, sb.max.y - sb.min.y);
            let (mut w, mut h) = (w0, h0);
            row(ui, tr!("Size"), |ui| {
                let a = ui.add(egui::DragValue::new(&mut w).prefix("W ").speed(1.0).range(SIZE_RANGE).clamp_existing_to_range(false).max_decimals(1)).named(tr!("Width"));
                let c = ui.add(egui::DragValue::new(&mut h).prefix("H ").speed(1.0).range(SIZE_RANGE).clamp_existing_to_range(false).max_decimals(1)).named(tr!("Height"));
                if (a.changed() || c.changed())
                    && let Some(m) = resize_affine([sb.min.x, sb.min.y, sb.max.x, sb.max.y], w, h)
                {
                    live_move(app, tr_noop!("Resize"), "modify.transform", json!({"a": m[0], "b": m[1], "c": m[2], "d": m[3], "e": m[4], "f": m[5]}));
                }
            });
        }
        row(ui, tr!("Scale"), |ui| {
            let (sx0, sy0) = (sx, sy);
            // Negative is a mirror (Flip). Only edits are clamped: a scale merely shown is never
            // rewritten (#116). The engine refuses a scale too near zero.
            // Whole percentages without a decimal ("100 %"), so both fields, the lock and the
            // mixed mark fit beside the label at the dock's default width.
            let percent = |v: f64, _: std::ops::RangeInclusive<usize>| if (v - v.round()).abs() < 0.05 { format!("{v:.0}") } else { format!("{v:.1}") };
            let a = ui
                .add(egui::DragValue::new(&mut sx).suffix(" %").speed(0.5).range(-10000.0..=10000.0).clamp_existing_to_range(false).max_decimals(1).custom_formatter(percent))
                .named(tr!("Scale width"));
            let b = ui
                .add(egui::DragValue::new(&mut sy).suffix(" %").speed(0.5).range(-10000.0..=10000.0).clamp_existing_to_range(false).max_decimals(1).custom_formatter(percent))
                .named(tr!("Scale height"));
            // The Scale lock (#304): view state, off by default. On, editing one axis scales
            // the other so the selection keeps its width:height proportion.
            let locked = app.scale_lock;
            // Narrow and close to the fields, so the row still fits beside its label in the dock.
            ui.spacing_mut().item_spacing.x = 4.0;
            let lock = crate::timeline::icon_button_wide(ui, tr!("Lock scale"), Some(locked), if locked { Icon::Lock } else { Icon::Unlock }, 20.0);
            if lock.clicked() {
                app.scale_lock = !locked;
            }
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("scale_lock_geometry"), (a.rect, b.rect, lock.rect)));
            if a.changed() || b.changed() {
                if locked {
                    (sx, sy) = linked_scale((sx0, sy0), (sx, sy), a.changed());
                }
                live_move(app, tr_noop!("Scale"), "element.set_transform", json!({"sx": sx / 100.0, "sy": sy / 100.0}));
            }
            // Two fields and the lock fill the row: "mixed" as one faint mark (its hover says it
            // in words), so the values stay beside their label instead of wrapping under it.
            if m.scale {
                ui.label(text(Type::Caption, "≠").color(T.text_faint))
                    .on_hover_text(tr!("The selected elements differ here; it shows the first one's. A change applies to all of them"))
                    .named(tr!("mixed"));
            }
        });
        row(ui, tr!("Rotation"), |ui| {
            if ui.add(egui::DragValue::new(&mut rot).suffix("°").speed(0.5).range(-360.0..=360.0).max_decimals(1)).named(tr!("Rotation")).changed() {
                live_move(app, tr_noop!("Rotate"), "element.set_transform", json!({"rotation": rot}));
            }
            mixed(ui, m.rotation);
        });
        // The transformation point (ADR 0111): one symbol instance keeps its own, and the
        // fields above (and Free Transform, and tweens) then turn and scale it about it.
        if !many
            && matches!(e.kind, ElementKind::Symbol { .. })
            && let Some((at, moved)) = app.s.transformation_point()
        {
            let (mut px, mut py) = (at.x, at.y);
            row(ui, tr!("Pivot"), |ui| {
                let tip = tr!("The transformation point (the white circle Free Transform shows): what this instance turns, scales and skews about, on the stage, here and in tweens. Drag the circle with Free Transform, or set it here");
                let a = ui.add(egui::DragValue::new(&mut px).prefix("X ").speed(1.0).max_decimals(1)).named(tr!("Transformation point X")).on_hover_text(tip);
                let b = ui.add(egui::DragValue::new(&mut py).prefix("Y ").speed(1.0).max_decimals(1)).named(tr!("Transformation point Y")).on_hover_text(tip);
                if a.changed() || b.changed() {
                    live(app, tr_noop!("Move Transformation Point"), "modify.transformation_point", json!({"x": px, "y": py}));
                }
                // Back to the centre (double-clicking the circle does the same).
                ui.spacing_mut().item_spacing.x = 4.0;
                if ui.add_enabled(moved, egui::Button::new(text(Type::Label, tr!("Reset")))).on_hover_text(tr!("Put the transformation point back at the centre")).named(tr!("Reset transformation point")).clicked() {
                    app.run("modify.reset_transformation_point", json!({}));
                }
            });
        }
        if !matches!(e.kind, ElementKind::Camera) {
            colour_effect_rows(app, ui, &e.color, m.color, EffectOf::Selection);
        }
        // Blending and filters, on movie clips and buttons; filters on text too (ADR 0099).
        if let ElementKind::Symbol { symbol, filters, .. } = &e.kind
            && app.s.doc.symbol(*symbol).is_some_and(|x| x.kind != SymbolKind::Graphic)
        {
            filter_rows(app, ui, filters, m.filters, EffectOf::Selection);
        }
        if let ElementKind::Text(t) = &e.kind {
            filter_rows(app, ui, &t.filters, m.filters, EffectOf::Selection);
        }
        if let ElementKind::Symbol { symbol, blend, .. } = &e.kind
            && app.s.doc.symbol(*symbol).is_some_and(|x| x.kind != SymbolKind::Graphic)
        {
            blend_row(app, ui, *blend, m.blend, EffectOf::Selection);
        }
        if let ElementKind::Symbol { symbol, loop_mode, first_frame, .. } = &e.kind
            && let Some(sym) = app.s.doc.symbol(*symbol).map(|s| (s.kind, s.timeline.frame_count()))
        {
            use anicraft_engine::doc::LoopMode;
            let (kind, frames) = sym;
            ui.add_space(4.0);
            if !header_actions {
                symbol_type_row(app, ui, *symbol, kind, many, m.kind);
                swap_row(app, ui, *symbol, m.symbol);
            }
            // The class scripts know the symbol by (kept, not run; ADR 0013), in documents
            // that use scripts.
            let linkage = app.s.doc.symbol(*symbol).and_then(|s| s.linkage.clone());
            if linkage.is_some() || crate::actions_panel::scripted(&app.s.doc) {
                let (class, base) = linkage.map_or((String::new(), String::new()), |l| (l.class, l.base));
                let hint = if base.is_empty() { tr!("The class scripts create this symbol by (its linkage). Kept with the document; scripts don't run yet").to_string() } else { tr!("The class scripts create this symbol by (its linkage), extending {base}. Kept with the document; scripts don't run yet", base = base) };
                row_prose(ui, tr!("Class"), |ui| {
                    if let Some(v) = crate::actions_panel::class_field(ui, "prop_symclass", &class, tr!("Linkage class"), &hint) {
                        let base = if v.is_empty() { String::new() } else { base.clone() };
                        app.run("script.set_class", json!({"symbol": symbol.0, "class": v, "base": base}));
                    }
                });
            }
            if kind == SymbolKind::Graphic {
                let names = [(LoopMode::Loop, "loop", tr!("Loop")), (LoopMode::PlayOnce, "play_once", tr!("Play once")), (LoopMode::SingleFrame, "single_frame", tr!("Single frame"))];
                let current = names.iter().find(|(mode, _, _)| mode == loop_mode).map_or(tr!("Loop"), |(_, _, l)| l);
                row_prose(ui, tr!("Looping"), |ui| {
                    egui::ComboBox::from_id_salt("prop_loop").width(crate::theme::fit(ui, 150.0)).selected_text(current).show_ui(ui, |ui| {
                        for (mode, id, l) in names {
                            if ui.selectable_label(mode == *loop_mode, l).clicked() && (mode != *loop_mode || m.looping) {
                                app.run("element.set_loop", json!({"loop": id}));
                            }
                        }
                    })
                    .response
                    .set_name(tr!("Looping"));
                    mixed(ui, m.looping);
                });
                let mut first = first_frame + 1;
                row(ui, tr!("First frame"), |ui| {
                    let r = ui.add(egui::DragValue::new(&mut first).range(1..=frames.max(1)).speed(0.2)).named(tr!("First frame"));
                    if r.changed() {
                        live(app, tr_noop!("First frame"), "element.set_loop", json!({"first_frame": first.saturating_sub(1)}));
                    }
                    ui.label(text(Type::Caption, tr!("of {frames}", frames = frames)));
                    mixed(ui, m.first_frame);
                });
                // Animate's Lip Syncing sits with Looping: the frames of a mouth symbol picked
                // by a sound on the timeline (ADR 0114).
                if app.s.timeline().layers.iter().any(|l| l.has_sounds()) {
                    row_prose(ui, tr!("Lip sync"), |ui| {
                        if ui.small_button(tr!("Lip Sync…")).on_hover_text(tr!("Auto Lip-Sync: a sound on the timeline picks this symbol's frame for each mouth shape")).named(tr!("Auto lip-sync")).clicked() {
                            crate::audio_keys::open(app, crate::audio_keys::Kind::Lips);
                        }
                    });
                }
            } else if kind == SymbolKind::MovieClip {
                ui.label(text(Type::Caption, trn!("Plays its {n}-frame timeline on a loop from when it appears.", "Plays its {n}-frame timeline on a loop from when it appears.", frames)));
            }
            // What a data table drives of this instance (ADR 0118).
            crate::data_ui::instance_section(app, ui, e.id);
        }
        if let ElementKind::Text(t) = &e.kind {
            ui.add_space(4.0);
            text_field_rows(app, ui, e, t);
            let mut st = anicraft_engine::cmds_text::TextStyle { font: t.font.clone(), size: t.size, bold: t.bold, italic: t.italic, color: t.color, align: t.align, letter_spacing: t.letter_spacing, line_spacing: t.line_spacing };
            // A field's lines wrap by its line type, at its box (rows above); static text by width.
            let mut width = t.width;
            let wrap = if t.field.is_some() { None } else { Some(&mut width) };
            // The whole block's characters: what they share, and "mixed" where they differ.
            let n = t.char_count();
            let sum = anicraft_engine::doc::rich_text::summarize(&t.styled_runs(), 0, n);
            let paras = t.paragraph_styles();
            let p0 = paras.first().copied().unwrap_or_default();
            let mx = TextMixed {
                font: sum.font.is_none(),
                size: sum.size.is_none(),
                color: sum.color.is_none(),
                bold: sum.bold.is_none(),
                italic: sum.italic.is_none(),
                letter_spacing: sum.letter_spacing.is_none(),
                align: paras.iter().any(|p| p.align != p0.align),
                line_spacing: paras.iter().any(|p| p.line_spacing != p0.line_spacing),
            };
            if let Some((label, p)) = text_style_rows(app, ui, &mut st, wrap, Some(&mx)) {
                live(app, label, "text.edit", p);
            }
            let mut extra = TextExtra { shift: sum.shift, underline: sum.underline, url: sum.url.clone(), indent: p0.indent, left_margin: p0.left_margin, right_margin: p0.right_margin, layout_mixed: paras.iter().any(|p| p.indent != p0.indent || p.left_margin != p0.left_margin || p.right_margin != p0.right_margin) };
            if let Some((label, p)) = text_more_rows(ui, &mut extra) {
                live(app, label, "text.edit", p);
            }
            row_prose(ui, tr!("Text"), |ui| {
                if ui.button(tr!("Edit Text")).on_hover_text(tr!("Type on the stage (or double-click the text); select characters to style them on their own")).clicked() {
                    let at = e.transform.apply(anicraft_engine::geom::Vec2::ZERO);
                    app.text_edit = Some(crate::app::TextEditing::new(pos2(at.x, at.y), Some(e.id), Some(t), &app.s.text_style));
                }
            });
            text_path_rows(app, ui, e, t);
        }
        if let ElementKind::Shape(sh) = &e.kind {
            ui.add_space(4.0);
            let fill = sh.fill.as_ref().map(Paint::primary_color);
            let bitmaps = crate::colour_panel::bitmaps(app);
            row(ui, tr!("Fill"), |ui| {
                // The one colour picker, with the fill's type (ADR 0074): a gradient shows as its
                // ramp here and is edited in the picker.
                let (r, edit) = crate::colour_panel::swatch(ui, sh.fill.as_ref(), &bitmaps);
                if let (Some(h), Some(Paint::Solid(c))) = (crate::colour::hovered_swatch(ui.ctx(), &r), &sh.fill) {
                    app.preview_paint(PaintPreview::Fill(with_alpha(h, c.a)));
                }
                r.named(tr!("Fill colour")).on_hover_text(tr!("Fill: click for its colour and how clear it is, or a gradient or bitmap fill"));
                match edit {
                    Some(crate::colour_panel::FillEdit::Solid(p)) => live(app, tr_noop!("Fill colour"), "element.set_fill", json!({"color": crate::colour::to_hex(p, true)})),
                    // Off, then on again: the fill it had comes back, not white (#292).
                    Some(crate::colour_panel::FillEdit::None(n)) => {
                        app.run("element.set_fill", json!({"on": !n}));
                    }
                    Some(edit) => crate::colour_panel::apply_set(app, &edit, true),
                    None => {}
                }
                let mut on = fill.is_some();
                if crate::theme::checkbox(ui, &mut on, "").named(tr!("Fill")).on_hover_text(tr!("Fill on/off")).changed() {
                    app.run("element.set_fill", json!({"on": on}));
                }
                if let Some(what) = fill_kind_label(sh.fill.as_ref()) {
                    ui.label(text(Type::Caption, what));
                }
                mixed(ui, m.fill);
            });
            if let Some(Paint::Solid(c)) = sh.fill {
                let mut v = c.sanitized().a * 100.0;
                let pct = a11y::SliderLook { suffix: " %", max_decimals: Some(0), ..Default::default() };
                row(ui, tr!("Fill alpha"), |ui| {
                    let tip = tr!("Fill alpha: 0 % is clear, 100 % opaque");
                    if a11y::slider(ui, &mut v, 0.0..=100.0, tr!("Fill alpha"), pct).on_hover_text(tip).changed() {
                        // Only the opacity: with several shapes selected each keeps its own
                        // colour, and gradient and bitmap fills are not replaced.
                        live(app, tr_noop!("Fill alpha"), "element.set_fill", json!({"alpha": (v / 100.0).clamp(0.0, 1.0)}));
                    }
                    mixed(ui, m.fill_alpha);
                });
            }
            if let Some(Paint::Bitmap { bitmap, .. }) = &sh.fill {
                bitmap_row(app, ui, *bitmap, m.bitmap);
            }
            let mut sc = rgba(sh.stroke.as_ref().map_or(app.s.style.stroke, |s| s.color));
            let mut sw = sh.stroke.as_ref().map_or(app.s.style.stroke_width, |s| s.width);
            row(ui, tr!("Stroke"), |ui| {
                let r = crate::colour::button_alpha(ui, &mut sc);
                if let Some(h) = crate::colour::hovered_swatch(ui.ctx(), &r).filter(|_| sh.stroke.is_some()) {
                    app.preview_paint(PaintPreview::Stroke(with_alpha(h, f32::from(sc[3]) / 255.0)));
                }
                if r.named(tr!("Stroke colour")).on_hover_text(tr!("Stroke colour: click to pick the colour and how clear it is")).changed() {
                    live(app, tr_noop!("Stroke colour"), "element.set_stroke", json!({"color": crate::colour::to_hex(sc, true)}));
                }
                // On/off like the fill, so the width can stop at a hairline: dragging it all the
                // way down lands on 0.1 instead of removing the stroke (#393). A width already
                // below that (an import) shows as it is until it is changed.
                let mut on = sh.stroke.is_some();
                if crate::theme::checkbox(ui, &mut on, "").named(tr!("Stroke")).on_hover_text(tr!("Stroke on/off")).changed() {
                    app.run("element.set_stroke", json!({"on": on}));
                }
                if ui.add(egui::DragValue::new(&mut sw).suffix(" px").speed(0.1).range(STROKE_HAIRLINE..=200.0).clamp_existing_to_range(false).max_decimals(1)).named(tr!("Stroke width")).on_hover_text(tr!("Stroke width: drag all the way down for a hairline")).changed() {
                    live(app, tr_noop!("Stroke width"), "element.set_stroke", json!({"width": sw.max(STROKE_HAIRLINE)}));
                }
                mixed(ui, m.stroke);
            });
            if let Some(st) = &sh.stroke {
                // The width profile, as Animate's Width menu: built-ins with a picture of each.
                let current = st.profile.clone();
                if let Some(pick) = profile_picker(ui, ProfileRow::Selection, current.as_ref(), m.profile) {
                    app.run("stroke.set_profile", json!({"profile": pick.key()}));
                }
                // Style, caps and joins (ADR 0046).
                if let Some(edit) = line_style_rows(ui, ProfileRow::Selection, &st.style, m.style) {
                    if edit.drag {
                        live(app, edit.label, "stroke.set_style", edit.params);
                    } else {
                        app.run("stroke.set_style", edit.params);
                    }
                }
            }
        }
        ui.add_space(6.0);
        if !header_actions {
            selection_actions(app, ui, all);
        }
    }
}

/// Convert Lines to Fills, drawn at the top of a shape's properties (#530). It dispatches
/// `modify.lines_to_fills`. With no line selected the button is unavailable: a click does not
/// run the command, so a fill on its own stays as it is and no error is reported.
fn lines_to_fills_button(app: &mut App, ui: &mut egui::Ui) {
    let has_line = app.s.selected_elements().iter().any(|(_, el)| matches!(&el.kind, ElementKind::Shape(sh) if sh.stroke.is_some()));
    let label = anicraft_engine::find_command("modify.lines_to_fills").map(|c| crate::i18n::t_cmd(c.id, c.label)).unwrap_or_else(|| tr!("Convert Lines to Fills"));
    let resp = ui.add_enabled(has_line, egui::Button::new(label));
    let resp = if has_line {
        resp.on_hover_text(tr!("Turns each selected line into a fill of its outline, in the line's colour, and keeps a fill the shape already has"))
    } else {
        resp.on_disabled_hover_text(tr!("Select a line to turn it into a fill. A fill on its own stays as it is"))
    };
    if has_line
        && resp.clicked()
        && let Some(v) = app.run("modify.lines_to_fills", json!({}))
    {
        let n = v["converted"].as_u64().unwrap_or(1);
        app.status_ok(trn!("Turned {n} line into a fill. {undo} to undo.", "Turned {n} lines into fills. {undo} to undo.", n, undo = app.undo_key()));
    }
}

/// The bitmap a placed bitmap or bitmap fill shows, with Swap Bitmap (ADR 0053): another
/// Library bitmap in its place, for every selected bitmap.
fn bitmap_row(app: &mut App, ui: &mut egui::Ui, current: anicraft_engine::doc::BitmapId, differs: bool) {
    let name = app.s.doc.bitmap(current).map_or_else(|| tr!("missing bitmap").to_string(), |b| format!("{} · {}×{}", b.name, b.width, b.height));
    let mut choices: Vec<(anicraft_engine::doc::BitmapId, String)> = app.s.doc.bitmaps.iter().map(|b| (b.id, app.s.doc.entry_path(anicraft_engine::doc::LibraryEntry::Item(LibraryItem::Bitmap(b.id))))).collect();
    choices.sort_by_key(|(_, p)| p.to_lowercase());
    row_prose(ui, tr!("Bitmap"), |ui| {
        ui.label(text(Type::Body, name));
        ui.menu_button(tr!("Swap…"), |ui| {
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for (id, path) in &choices {
                    if ui.selectable_label(*id == current, path.as_str()).clicked() {
                        ui.close();
                        if *id != current || differs {
                            app.run("element.swap_bitmap", json!({"bitmap": id.0}));
                        }
                    }
                }
            });
        })
        .response
        .on_hover_text(tr!("Show another bitmap from the Library here, keeping its position and transform"))
        .set_name(tr!("Swap Bitmap"));
        mixed(ui, differs);
    });
}

/// Text on a path (ADR 0070): Attach to Path (then a click on a shape) for static text; for text
/// on a path, where it sits along it, its side, and Release.
fn text_path_rows(app: &mut App, ui: &mut egui::Ui, e: &anicraft_engine::doc::Element, t: &anicraft_engine::doc::TextBlock) {
    if t.field.is_some() {
        return;
    }
    let Some(on) = &t.on_path else {
        row_prose(ui, tr!("Path"), |ui| {
            let waiting = app.path_pick == Some(e.id);
            let label = if waiting { tr!("Click a shape…") } else { tr!("Attach to Path") };
            if ui.selectable_label(waiting, label).on_hover_text(tr!("Then click a shape on the stage: the text follows its outline (Esc cancels)")).clicked() {
                if waiting {
                    app.path_pick = None;
                } else {
                    app.path_pick = Some(e.id);
                    app.status_ok(tr!("Click a shape to set the text along its outline. Esc cancels."));
                }
            }
        });
        return;
    };
    let mut offset = on.offset;
    row(ui, tr!("Path"), |ui| {
        if ui.add(egui::DragValue::new(&mut offset).prefix(format!("{} ", tr!("Offset"))).suffix(" px").speed(0.5).range(-MAX_PATH_OFFSET..=MAX_PATH_OFFSET).max_decimals(1)).named(tr!("Offset along the path")).on_hover_text(tr!("Where the text sits along the path: its alignment decides whether it starts, is centred or ends there")).changed() {
            live(app, tr_noop!("Text on Path"), "text.path", json!({"offset": offset}));
        }
    });
    row_prose(ui, tr!("Side"), |ui| {
        let mut flip = on.flip;
        if crate::theme::checkbox(ui, &mut flip, tr!("Flip")).on_hover_text(tr!("Run the text along the path the other way, on its other side")).changed() {
            app.run("text.path", json!({"flip": flip}));
        }
        if ui.button(tr!("Release")).on_hover_text(tr!("Back to lines of text, where the text starts")).clicked() {
            app.run("text.release_path", json!({}));
        }
    });
    // The path is the text's own: the Subselection tool reshapes it in place (ADR 0107).
    row_prose(ui, tr!("Shape"), |ui| {
        let on_tool = app.tool == crate::app::Tool::Subselect;
        let key = app.keymap.primary("tool.subselection").map(crate::platform::shortcut_label).unwrap_or_default();
        if ui.selectable_label(on_tool, tr!("Edit Path")).on_hover_text(tr!("Reshape the path with the Subselection tool ({key}): drag its points and handles, double-click it to add a point; the text follows", key = key)).clicked()
            && !on_tool && app.choose_tool(crate::app::Tool::Subselect)
        {
            app.status_ok(tr!("Drag the path's points to reshape it; the text follows."));
        }
    });
}

/// A text type's name, as the Properties panel shows it.
pub(crate) fn text_kind_label(kind: TextKind) -> &'static str {
    match kind {
        TextKind::Static => tr!("Static text"),
        TextKind::Dynamic => tr!("Dynamic text"),
        TextKind::Input => tr!("Input text"),
    }
}

/// A line type's name, as the Properties panel shows it.
pub(crate) fn line_type_label(lines: LineType) -> &'static str {
    match lines {
        LineType::Single => tr!("Single line"),
        LineType::Multiline => tr!("Multiline"),
        LineType::MultilineNoWrap => tr!("Multiline no wrap"),
        LineType::Password => tr!("Password"),
    }
}

/// Text type (Static, Dynamic, Input) and, for dynamic and input fields, the instance name
/// scripts use, the line type, the box and the options (ADR 0066), where Animate's Properties
/// has them: at the top of a text field's properties.
fn text_field_rows(app: &mut App, ui: &mut egui::Ui, e: &anicraft_engine::doc::Element, t: &anicraft_engine::doc::TextBlock) {
    let kind = t.kind();
    row_prose(ui, tr!("Text type"), |ui| {
        egui::ComboBox::from_id_salt("prop_text_type").selected_text(text_kind_label(kind)).show_ui(ui, |ui| {
            for k in TextKind::ALL {
                if ui.selectable_label(k == kind, text_kind_label(k)).clicked() && k != kind {
                    app.run("text.field", json!({"type": k.key()}));
                }
            }
        })
        .response
        .on_hover_text(tr!("Static text is drawn as laid out. Scripts set dynamic text while the movie plays; viewers type into input text."))
        .set_name(tr!("Text type"));
    });
    let Some(f) = &t.field else { return };
    let mut name = e.name.clone();
    row_prose(ui, tr!("Instance"), |ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(crate::theme::fit(ui, 150.0)).hint_text(tr!("instance name"))).named(tr!("Instance name"));
        if r.on_hover_text(tr!("The name scripts use for the field, as in score_txt.text = \"10\" (letters, digits and _)")).changed() {
            live(app, tr_noop!("Instance name"), "instance.set_name", json!({"element": e.id.0, "name": name}));
        }
    });
    row_prose(ui, tr!("Lines"), |ui| {
        egui::ComboBox::from_id_salt("prop_text_lines").selected_text(line_type_label(f.lines)).show_ui(ui, |ui| {
            for l in LineType::ALL {
                // A password hides what is typed, so only input text has one.
                if l == LineType::Password && kind != TextKind::Input {
                    continue;
                }
                if ui.selectable_label(l == f.lines, line_type_label(l)).clicked() && l != f.lines {
                    app.run("text.field", json!({"lines": l.key()}));
                }
            }
        })
        .response
        .set_name(tr!("Line type"));
    });
    let (mut w, mut h) = (t.box_width, t.box_height);
    row(ui, tr!("Box"), |ui| {
        if ui.add(egui::DragValue::new(&mut w).prefix("W ").suffix(" px").speed(0.5).range(1.0..=100_000.0).max_decimals(1)).named(tr!("Field width")).changed() {
            live(app, tr_noop!("Field size"), "text.field", json!({"width": w}));
        }
        if ui.add(egui::DragValue::new(&mut h).prefix("H ").suffix(" px").speed(0.5).range(1.0..=100_000.0).max_decimals(1)).named(tr!("Field height")).changed() {
            live(app, tr_noop!("Field size"), "text.field", json!({"height": h}));
        }
    });
    ui.horizontal_wrapped(|ui| {
        // Animate's "Show border around text": a line round a filled box.
        let mut border = f.border;
        if crate::theme::checkbox(ui, &mut border, tr!("Show border")).on_hover_text(tr!("Draw a line round the field and fill its box")).changed() {
            app.run("text.field", json!({"border": border, "background": border}));
        }
        if kind == TextKind::Dynamic {
            let mut sel = f.selectable;
            if crate::theme::checkbox(ui, &mut sel, tr!("Selectable")).on_hover_text(tr!("Viewers can select the text while the movie plays")).changed() {
                app.run("text.field", json!({"selectable": sel}));
            }
        }
    });
    if kind == TextKind::Input {
        let mut max = f.max_chars;
        row(ui, tr!("Max characters"), |ui| {
            if ui.add(egui::DragValue::new(&mut max).speed(0.2).range(0..=anicraft_engine::doc::MAX_FIELD_CHARS as u32)).named(tr!("Max characters")).on_hover_text(tr!("Most characters a viewer may type (0: no limit)")).changed() {
                live(app, tr_noop!("Max characters"), "text.field", json!({"max_chars": max}));
            }
            if max == 0 {
                ui.label(text(Type::Caption, tr!("no limit")).color(T.text_faint));
            }
        });
    }
    // Animate's Embed: the characters whose outlines travel with the HTML export, so text a
    // script sets is drawn in this font in any browser (ADR 0107). Dynamic text only: what a
    // viewer types into an input field is drawn by the browser.
    if kind == TextKind::Dynamic {
        let mut embed = f.embed.clone();
        row_prose(ui, tr!("Embed"), |ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut embed).desired_width(crate::theme::fit(ui, 110.0)).hint_text(tr!("characters"))).named(tr!("Characters to embed"));
            if r.on_hover_text(tr!("The HTML export carries these characters' outlines in this field's font, so text a script sets looks the same in every browser. Left out, with a note in the export's report, when the font's licence doesn't allow embedding.")).changed() {
                live(app, tr_noop!("Embed characters"), "text.field", json!({"embed": embed}));
            }
            ui.menu_button(tr!("Add"), |ui| {
                let sets: [(&str, String); 5] = [
                    (tr!("Uppercase (A–Z)"), ('A'..='Z').collect()),
                    (tr!("Lowercase (a–z)"), ('a'..='z').collect()),
                    (tr!("Numerals (0–9)"), ('0'..='9').collect()),
                    (tr!("Punctuation and space"), " !\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~".to_string()),
                    (tr!("The characters in this text"), t.text.clone()),
                ];
                for (label, chars) in sets {
                    if ui.button(label).clicked() {
                        app.run("text.field", json!({"embed": format!("{}{}", f.embed, chars)}));
                        ui.close();
                    }
                }
                if !f.embed.is_empty() && ui.button(tr!("None")).on_hover_text(tr!("Embed nothing: the page draws changed text with the browser's fonts")).clicked() {
                    app.run("text.field", json!({"embed": ""}));
                    ui.close();
                }
            })
            .response
            .on_hover_text(tr!("Add a set of characters to embed"));
        });
        if !f.embed.is_empty() {
            ui.label(text(Type::Caption, trn!("{n} character embedded in the HTML export", "{n} characters embedded in the HTML export", f.embed.chars().count())).color(T.text_faint));
        }
    }
    if !f.variable.is_empty() {
        row(ui, tr!("Variable"), |ui| {
            ui.label(text(Type::Data, f.variable.as_str())).on_hover_text(tr!("Kept from the Animate document: an ActionScript 1.0 or 2.0 variable, which doesn't run here"));
        });
    }
    ui.add_space(4.0);
}

fn instance_header(app: &mut App, ui: &mut egui::Ui, e: &anicraft_engine::doc::Element, many: bool, m: &crate::mixed::Mixed) {
    let ElementKind::Symbol { symbol, .. } = e.kind else { return };
    let Some(definition) = app.s.doc.symbol(symbol) else { return };
    let kind = definition.kind;
    let name = if many { "---".to_owned() } else { definition.name.clone() };
    symbol_type_row(app, ui, symbol, kind, many, m.kind);
    if !many && kind != SymbolKind::Graphic {
        instance_name_row(app, ui, e);
    }
    ui.label(text(Type::Body, tr!("Instance of: {name}", name = name)));
    ui.push_id("prop_swap", |ui| swap_row(app, ui, symbol, m.symbol));
}

fn instance_name_row(app: &mut App, ui: &mut egui::Ui, e: &anicraft_engine::doc::Element) {
    let mut name = e.name.clone();
    row_prose(ui, tr!("Instance name"), |ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut name).id_salt(("prop_instance_name", e.id.0)).desired_width(crate::theme::fit(ui, 150.0)).hint_text(tr!("instance name"))).named(tr!("Instance name"));
        if r.on_hover_text(tr!("The name actions use to address it (letters, digits and _)")).changed() {
            live(app, tr_noop!("Instance name"), "instance.set_name", json!({"element": e.id.0, "name": name}));
        }
    });
}

fn symbol_type_row(app: &mut App, ui: &mut egui::Ui, symbol: anicraft_engine::doc::SymbolId, kind: SymbolKind, many: bool, mixed_kind: bool) {
    row_prose(ui, tr!("Type"), |ui| {
        egui::ComboBox::from_id_salt("prop_symkind").width(crate::theme::fit(ui, 150.0)).selected_text(symbol_kind_label(kind)).show_ui(ui, |ui| {
            for (k, id, tip) in [
                (SymbolKind::MovieClip, "movie_clip", tr!("Plays its own timeline on a loop, from when it appears")),
                (SymbolKind::Button, "button", tr!("Shows its Up frame")),
                (SymbolKind::Graphic, "graphic", tr!("Keeps step with the timeline it is on (looping options below)")),
            ] {
                if ui.selectable_label(kind == k, symbol_kind_label(k)).on_hover_text(tip).clicked() && (kind != k || mixed_kind) {
                    // Every selected instance's symbol (ADR 0053), or just this one's.
                    app.run("symbol.set_kind", if many { json!({"kind": id}) } else { json!({"symbol": symbol.0, "kind": id}) });
                }
            }
        })
        .response
        .set_name(tr!("Symbol type"));
        mixed(ui, mixed_kind);
    });
}

fn swap_row(app: &mut App, ui: &mut egui::Ui, current: anicraft_engine::doc::SymbolId, mixed_symbol: bool) {
    let mut choices: Vec<(anicraft_engine::doc::SymbolId, String)> = app.s.doc.library.iter().map(|x| (x.id, app.s.doc.entry_path(anicraft_engine::doc::LibraryEntry::Item(LibraryItem::Symbol(x.id))))).collect();
    choices.sort_by_key(|(_, p)| p.to_lowercase());
    ui.allocate_ui_with_layout(vec2(ui.available_width(), ui.spacing().interact_size.y), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.menu_button(tr!("Swap…"), |ui| {
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for (id, path) in &choices {
                    if ui.selectable_label(*id == current, path.as_str()).clicked() {
                        ui.close();
                        if *id != current || mixed_symbol {
                            app.run("element.swap_symbol", json!({"symbol": id.0}));
                        }
                    }
                }
            });
        })
        .response
        .on_hover_text(tr!("Show another symbol here, keeping position, colour effect, filters and name"))
        .set_name(tr!("Swap Symbol"));
        mixed(ui, mixed_symbol);
    });
}

fn instance_events(app: &mut App, ui: &mut egui::Ui, events: &[anicraft_engine::doc::EventHandler]) {
    let key = app.keymap.primary("view.actions").map(crate::platform::shortcut_label).unwrap_or_default();
    row_prose(ui, tr!("Events"), |ui| {
        let what = if events.is_empty() { tr!("None").to_string() } else { events.iter().map(|h| crate::i18n::t(h.event.label())).collect::<Vec<_>>().join(", ") };
        ui.label(text(Type::Body, what).color(if events.is_empty() { T.text_faint } else { T.text }));
        if ui.small_button(tr!("Actions…")).on_hover_text(tr!("Edit what it does on clicks and the pointer ({key})", key = key)).clicked() {
            crate::actions_panel::open(app, crate::actions_panel::Tab::Instance);
        }
    });
    ui.add_space(4.0);
}

/// Naming a filter preset in Properties (ADR 0091): saving the list under a new name, or
/// renaming one.
#[derive(Clone, Debug, Default)]
pub(crate) struct FilterNaming {
    /// The name typed so far, and the preset being renamed (`None`: saving a new one).
    pub name: Option<(String, Option<String>)>,
    /// Whose filter rows the name is being typed in (`None`: the selection's).
    pub of: Option<&'static str>,
}

/// Copies the session's filter presets into the preferences when a command changed them, and
/// saves them (not in screenshot or test runs, which never write the user's preferences).
pub fn sync_filter_presets(app: &mut App) {
    if app.s.filter_presets == app.prefs.filter_presets {
        return;
    }
    app.prefs.filter_presets = app.s.filter_presets.clone();
    app.prefs.filter_presets_hidden = app.s.filter_presets.hidden().to_vec();
    app.save_prefs();
}

/// What the filter list was asked to do this frame (done after drawing it), each one command.
enum FilterAct {
    Move(usize, usize),
    Enable(Option<usize>, bool),
    Remove(Option<usize>),
    Copy(Option<usize>),
    Paste,
    Apply(String),
    Delete(String),
    /// Hide a built-in preset from the menu, or show it again.
    Hide(String, bool),
}

/// A filter's grip: drag it up or down the list to reorder, or, focused, Alt+Up and Alt+Down
/// move it.
fn filter_grip(ui: &mut egui::Ui, fname: &str, i: usize, n: usize, act: &mut Option<FilterAct>) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(14.0, crate::theme::TARGET), Sense::click_and_drag());
    let hot = resp.hovered() || resp.dragged() || resp.has_focus();
    let c = if hot { T.icon_hot } else { T.text_faint };
    for (dx, dy) in [(-2.5, -5.0), (2.5, -5.0), (-2.5, 0.0), (2.5, 0.0), (-2.5, 5.0), (2.5, 5.0)] {
        ui.painter().circle_filled(rect.center() + vec2(dx, dy), 1.4, c);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(rect.expand(1.0), 2.0, Stroke::new(1.0, T.text), StrokeKind::Outside);
        let (up, down, alt) = ui.input(|inp| (inp.key_pressed(egui::Key::ArrowUp), inp.key_pressed(egui::Key::ArrowDown), inp.modifiers.alt));
        if alt {
            ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { vertical_arrows: true, ..Default::default() }));
            if up && i > 0 {
                *act = Some(FilterAct::Move(i, i - 1));
            } else if down && i + 1 < n {
                *act = Some(FilterAct::Move(i, i + 1));
            }
        }
    }
    let (up, down) = (crate::platform::shortcut_label("Alt+Up"), crate::platform::shortcut_label("Alt+Down"));
    a11y::control(ui, &resp, Role::Button, &tr!("Move {filter}: drag, or {up} and {down}", filter = fname, up = up.as_str(), down = down.as_str()), None);
    resp.on_hover_text(tr!("Drag to change the order (filters apply from the top down)"))
}

pub(crate) fn filter_blur_fields(ui: &mut egui::Ui, fname: &str, blur_x: &mut f32, blur_y: &mut f32) -> bool {
    let max = anicraft_engine::doc::MAX_BLUR;
    with_type(ui, Type::Data, |ui| {
        let x = ui.add(egui::DragValue::new(blur_x).prefix("X ").suffix(" px").speed(0.25).range(0.0..=max).max_decimals(1))
            .named(&tr!("{filter} blur X", filter = fname));
        let y = ui.add(egui::DragValue::new(blur_y).prefix("Y ").suffix(" px").speed(0.25).range(0.0..=max).max_decimals(1))
            .named(&tr!("{filter} blur Y", filter = fname));
        x.changed() || y.changed()
    })
}

#[derive(Clone, Copy)]
pub(crate) enum FilterRows {
    Properties,
    Array,
}

impl FilterRows {
    fn show(self, ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
        match self {
            Self::Properties => row_prose(ui, label, add),
            // A stop card is already inset. Keep its rows within that width, with stable
            // widget positions before the first frame and as the numeric text changes.
            Self::Array => {
                ui.label(text(Type::Label, label));
                ui.horizontal_wrapped(add);
            }
        }
    }
}

fn blur_quality_rows(ui: &mut egui::Ui, layout: FilterRows, fname: &str, bx: &mut f32, by: &mut f32, quality: &mut u8, changed: &mut Option<&'static str>) {
    layout.show(ui, tr!("Blur"), |ui| {
        if filter_blur_fields(ui, fname, bx, by) {
            *changed = Some(tr_noop!("Filter blur"));
        }
    });
    layout.show(ui, tr!("Quality"), |ui| {
        for (q, name) in (1..).zip([tr!("Low"), tr!("Medium"), tr!("High")]) {
            if ui.selectable_label(*quality == q, name).named(&tr!("{filter} quality {quality}", filter = fname, quality = name)).clicked() {
                *quality = q;
                *changed = Some(tr_noop!("Filter quality"));
            }
        }
    });
}

/// Shared effect settings. The caller owns history and the filter stack.
pub(crate) fn effect_filter_rows(ui: &mut egui::Ui, layout: FilterRows, fname: &str, filter: &mut anicraft_engine::doc::Filter, changed: &mut Option<&'static str>) -> Option<Id> {
    use anicraft_engine::doc::Filter;
    let pin = anicraft_engine::doc::pinned_stop(filter);
    match filter {
        Filter::DropShadow { blur_x, blur_y, strength, quality, angle, distance, color, inner, knockout, hide_object } => {
            blur_quality_rows(ui, layout, fname, blur_x, blur_y, quality, changed);
            let picker = shadow_rows(ui, layout, fname, strength, color, changed);
            offset_row(ui, layout, fname, angle, distance, tr_noop!("Shadow offset"), changed);
            filter_options_row(ui, layout, fname, [(inner, tr!("Inner")), (knockout, tr!("Knockout")), (hide_object, tr!("Hide object"))], tr_noop!("Shadow options"), changed);
            picker
        }
        Filter::Glow { blur_x, blur_y, strength, quality, color, inner, knockout } => {
            blur_quality_rows(ui, layout, fname, blur_x, blur_y, quality, changed);
            let picker = shadow_rows(ui, layout, fname, strength, color, changed);
            filter_options_row(ui, layout, fname, [(inner, tr!("Inner")), (knockout, tr!("Knockout"))], tr_noop!("Glow options"), changed);
            picker
        }
        Filter::Bevel { blur_x, blur_y, strength, quality, angle, distance, shadow_color, highlight_color, side, knockout } => {
            blur_quality_rows(ui, layout, fname, blur_x, blur_y, quality, changed);
            strength_row(ui, layout, fname, strength, changed);
            let mut picker = None;
            layout.show(ui, tr!("Colours"), |ui| {
                let colours = [
                    (shadow_color, tr!("Shadow"), tr!("{filter} shadow colour", filter = fname), tr_noop!("Bevel shadow colour")),
                    (highlight_color, tr!("Highlight"), tr!("{filter} highlight colour", filter = fname), tr_noop!("Bevel highlight colour")),
                ];
                for (c, label, name, undo) in colours {
                    ui.label(label);
                    let swatch = alpha_swatch(ui, c, &name);
                    if swatch.changed() {
                        *changed = Some(undo);
                        picker = Some(crate::colour::swatch_popup_id(swatch.id));
                    }
                }
            });
            offset_row(ui, layout, fname, angle, distance, tr_noop!("Bevel offset"), changed);
            side_rows(ui, layout, fname, side, knockout, changed);
            picker
        }
        Filter::GradientGlow { blur_x, blur_y, strength, quality, angle, distance, stops, side, knockout }
        | Filter::GradientBevel { blur_x, blur_y, strength, quality, angle, distance, stops, side, knockout } => {
            let picker = ramp_editor(ui, layout, fname, stops, pin, changed);
            blur_quality_rows(ui, layout, fname, blur_x, blur_y, quality, changed);
            strength_row(ui, layout, fname, strength, changed);
            offset_row(ui, layout, fname, angle, distance, tr_noop!("Filter offset"), changed);
            side_rows(ui, layout, fname, side, knockout, changed);
            picker
        }
        Filter::AdjustColor { brightness, contrast, saturation, hue } => {
            for (value, label, limit, unit) in [
                (brightness, tr!("Brightness"), 100.0, ""), (contrast, tr!("Contrast"), 100.0, ""),
                (saturation, tr!("Saturation"), 100.0, ""), (hue, tr!("Hue"), 180.0, "°"),
            ] {
                layout.show(ui, label, |ui| with_type(ui, Type::Data, |ui| {
                    let response = match layout {
                        FilterRows::Properties => a11y::slider(ui, value, -limit..=limit, label, a11y::SliderLook {
                            max_decimals: Some(0),
                            ..Default::default()
                        }),
                        FilterRows::Array => {
                            let name = tr!("{filter} {parameter}", filter = fname, parameter = label);
                            ui.add(egui::DragValue::new(value).range(-limit..=limit).suffix(unit).speed(limit / 100.0).max_decimals(0)).named(&name)
                        }
                    };
                    if response.changed() {
                        *changed = Some(tr_noop!("Adjust colour"));
                    }
                }));
            }
            None
        }
        _ => None,
    }
}

fn filter_options_row<const N: usize>(ui: &mut egui::Ui, layout: FilterRows, fname: &str, options: [(&mut bool, &str); N], undo: &'static str, changed: &mut Option<&'static str>) {
    layout.show(ui, tr!("Options"), |ui| {
        for (v, label) in options {
            if crate::theme::checkbox(ui, v, label).named(&tr!("{filter} {option}", filter = fname, option = label)).changed() {
                *changed = Some(undo);
            }
        }
    });
}

/// The Filters rows of a movie clip or button instance, as Animate's Filters section: Add,
/// Presets and an options menu (copy, paste, all on or off, remove all), then each filter with
/// its grip (drag, or Alt+arrows, to reorder), its on/off switch, its name and Remove, and its
/// values. A filter switched off keeps its values. Value changes replace the list
/// (`element.set_filters`, one undo step per gesture); the rest are `filter.*` commands.
///
/// `of`: the selection's list, or a layer's or keyframe's (ADR 0141): the same rows, with the
/// commands' `of` set and the list replaced through the layer's or keyframe's own command.
fn filter_rows(app: &mut App, ui: &mut egui::Ui, current: &[anicraft_engine::doc::FilterEntry], differs: bool, of: EffectOf) {
    use anicraft_engine::doc::{Filter, FilterEntry};
    // As the renderer sees them (a file may hold values or ramps a command would refuse).
    let mut list: Vec<FilterEntry> = current.iter().map(FilterEntry::sanitized).collect();
    let n = list.len();
    let mut changed: Option<&'static str> = None;
    let mut act: Option<FilterAct> = None;
    let what = |p: &anicraft_engine::filter_library::FilterPreset| p.filters.iter().map(|f| crate::i18n::t(f.filter.label())).collect::<Vec<_>>().join(", ");
    let presets: Vec<(String, String)> = app.s.filter_presets.presets().iter().map(|p| (p.name.clone(), what(p))).collect();
    // The built-in presets (ADR 0099): name, what is in it, and whether the menu lists it.
    let builtin: Vec<(&'static str, String, bool)> = anicraft_engine::filter_library::BUILTIN_NAMES.into_iter().zip(anicraft_engine::filter_library::builtins().iter()).map(|(name, p)| (name, what(p), !app.s.filter_presets.is_hidden(name))).collect();
    let copied = app.s.filter_clipboard.as_ref().map_or(0, Vec::len);
    let mut naming = if app.filter_naming.of == of.of() { app.filter_naming.name.clone() } else { None };
    row_prose(ui, tr!("Filters"), |ui| {
        egui::ComboBox::from_id_salt("add_filter").selected_text(if list.is_empty() { tr!("None") } else { tr!("Add filter") }).show_ui(ui, |ui| {
            for (kind, label) in Filter::KINDS {
                if ui.selectable_label(false, crate::i18n::t(label)).clicked()
                    && let Some(f) = Filter::new(kind)
                {
                    list.push(f.into());
                    changed = Some(tr_noop!("Add filter"));
                }
            }
        })
        .response
        .set_name(&of.name(tr!("Add filter")));
        let pr = crate::timeline::icon_button(ui, &of.name(tr!("Filter presets: apply, save, rename, delete, import, export")), None, Icon::Folder);
        egui::Popup::menu(&pr).id(of.id(egui::Id::unique("anicraft.filters.presets"))).show(|ui| {
            // The built-in presets the menu lists, then your own.
            let shown: Vec<&(&'static str, String, bool)> = builtin.iter().filter(|b| b.2).collect();
            if !shown.is_empty() {
                ui.label(text(Type::Caption, tr!("Built-in")));
            }
            for (name, what, _) in shown.iter().copied() {
                if ui.button(crate::i18n::t(name)).on_hover_text(tr!("Apply: {filters} (replaces the filters)", filters = what.as_str())).clicked() {
                    act = Some(FilterAct::Apply((*name).to_string()));
                }
            }
            if !shown.is_empty() {
                ui.separator();
                ui.label(text(Type::Caption, tr!("Yours")));
            }
            if presets.is_empty() {
                ui.label(text(Type::Caption, tr!("No presets yet. Set up filters, then Save as Preset.")));
            }
            for (name, what) in &presets {
                if ui.button(name.as_str()).on_hover_text(tr!("Apply: {filters} (replaces the filters)", filters = what.as_str())).clicked() {
                    act = Some(FilterAct::Apply(name.clone()));
                }
            }
            ui.separator();
            // Built-in presets can't be deleted: untick one to take it off this menu.
            ui.menu_button(tr!("Built-in Presets"), |ui| {
                ui.label(text(Type::Caption, tr!("Untick one to hide it from this menu")));
                for (name, _, listed) in &builtin {
                    let mut on = *listed;
                    if crate::theme::checkbox(ui, &mut on, crate::i18n::t(name)).named(&tr!("Show the built-in preset {name}", name = crate::i18n::t(name))).changed() {
                        act = Some(FilterAct::Hide((*name).to_string(), !on));
                    }
                }
            });
            if ui.add_enabled(n > 0, egui::Button::new(tr!("Save as Preset…"))).on_hover_text(tr!("Keep these filters under a name, for any document")).clicked() {
                naming = Some((String::new(), None));
            }
            ui.add_enabled_ui(!presets.is_empty(), |ui| {
                ui.menu_button(tr!("Rename Preset"), |ui| {
                    for (name, _) in &presets {
                        if ui.button(name.as_str()).clicked() {
                            naming = Some((name.clone(), Some(name.clone())));
                        }
                    }
                });
                ui.menu_button(tr!("Delete Preset"), |ui| {
                    for (name, _) in &presets {
                        if ui.button(name.as_str()).clicked() {
                            act = Some(FilterAct::Delete(name.clone()));
                        }
                    }
                });
            });
            ui.separator();
            if ui.button(tr!("Import Presets…")).on_hover_text(tr!("Add the presets in a filter preset file (.json)")).clicked() {
                app.invoke("filter.preset_import");
            }
            if ui.add_enabled(!presets.is_empty(), egui::Button::new(tr!("Export Presets…"))).on_hover_text(tr!("Write your filter presets to a file, to use on another computer")).clicked() {
                app.invoke("filter.preset_export");
            }
        });
        let more = crate::timeline::icon_button(ui, &of.name(tr!("Filter options: copy, paste, enable, disable, remove")), None, Icon::Ellipsis);
        egui::Popup::menu(&more).id(of.id(egui::Id::unique("anicraft.filters.menu"))).show(|ui| {
            if ui.add_enabled(n > 0, egui::Button::new(tr!("Copy All Filters"))).clicked() {
                act = Some(FilterAct::Copy(None));
            }
            let paste = if copied == 0 { tr!("Paste Filters").to_string() } else { trn!("Paste {n} Filter", "Paste {n} Filters", copied as u64, n = copied) };
            if ui.add_enabled(copied > 0, egui::Button::new(paste)).on_hover_text(tr!("Add the copied filters after these")).clicked() {
                act = Some(FilterAct::Paste);
            }
            ui.separator();
            if ui.add_enabled(list.iter().any(|f| !f.enabled), egui::Button::new(tr!("Enable All"))).clicked() {
                act = Some(FilterAct::Enable(None, true));
            }
            if ui.add_enabled(list.iter().any(|f| f.enabled), egui::Button::new(tr!("Disable All"))).clicked() {
                act = Some(FilterAct::Enable(None, false));
            }
            if ui.add_enabled(n > 0, egui::Button::new(tr!("Remove All"))).clicked() {
                act = Some(FilterAct::Remove(None));
            }
        });
        mixed(ui, differs);
    });
    // Naming a preset, inline: Enter saves, Escape cancels.
    if let Some((buf, renaming)) = naming.as_mut() {
        let mut done: Option<bool> = None;
        let rename = renaming.is_some();
        row_prose(ui, if rename { tr!("Rename") } else { tr!("Preset") }, |ui| {
            let r = ui.add(egui::TextEdit::singleline(buf).desired_width(120.0).hint_text(tr!("Name"))).named(&of.name(tr!("Filter preset name")));
            if !r.has_focus() && !r.lost_focus() && buf.is_empty() {
                r.request_focus();
            }
            let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
            let ok = !buf.trim().is_empty();
            if ui.add_enabled(ok, egui::Button::new(if rename { tr!("Rename") } else { tr!("Save") })).clicked() || (enter && r.lost_focus() && ok) {
                done = Some(true);
            } else if ui.button(tr!("Cancel")).clicked() || esc {
                done = Some(false);
            }
        });
        match done {
            Some(true) => {
                let to = buf.trim().to_string();
                let ok = match renaming.clone() {
                    Some(from) => app.run("filter.preset_rename", json!({"name": from, "to": to})).is_some(),
                    None => {
                        // Asks first when it would replace a preset of that name.
                        app.request("filter.preset_save", of.params(json!({"name": to})));
                        true
                    }
                };
                if ok {
                    naming = None;
                }
            }
            Some(false) => naming = None,
            None => {}
        }
    }
    // One name is typed at a time: in these rows, or in another list's.
    if naming.is_some() || app.filter_naming.of == of.of() {
        app.filter_naming = FilterNaming { name: naming, of: of.of() };
    }
    // Dragging a filter by its grip: which one, and where each header row starts (last frame's,
    // for the drop: rows don't move while one is dragged).
    let drag_id = of.id(egui::Id::unique("anicraft.filters.drag"));
    let mut dragging: Option<usize> = ui.data(|d| d.get_temp(drag_id));
    let last_tops: Vec<f32> = ui.data(|d| d.get_temp(drag_id.with("tops"))).unwrap_or_default();
    let drop_at = |y: f32| last_tops.iter().take(n).rposition(|t| y >= *t).unwrap_or(0);
    let mut tops: Vec<f32> = Vec::with_capacity(n + 1);
    let (list_left, list_w) = (ui.cursor().left(), ui.available_width());
    for (i, entry) in list.iter_mut().enumerate() {
        // Screen readers hear which filter a value belongs to: "Drop Shadow blur X" (and, for
        // a layer's or keyframe's filter, that it is: "Drop Shadow (layer) blur X").
        let shown = crate::i18n::t(entry.filter.label());
        let fname = &of.name(shown);
        let on = entry.enabled;
        ui.push_id(("filter", i), |ui| {
            tops.push(ui.cursor().top());
            // Each filter is a card (#533) that folds to its header (#534); folding is view state.
            let open_id = of.id(egui::Id::unique("anicraft.filters.open")).with(i);
            let mut open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(true);
            egui::Frame::new().stroke(Stroke::new(1.0, T.border)).corner_radius(T.rc()).inner_margin(egui::Margin::symmetric(4, 2)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let header = ui.horizontal(|ui| {
                    let twirl = if open { tr!("Fold {filter}", filter = fname) } else { tr!("Unfold {filter}", filter = fname) };
                    if crate::timeline::icon_button_wide(ui, &twirl, None, if open { Icon::ChevronDown } else { Icon::ChevronRight }, 18.0).clicked() {
                        open = !open;
                        ui.data_mut(|d| d.insert_temp(open_id, open));
                    }
                    let grip = filter_grip(ui, fname, i, n, &mut act);
                    let tip = if on { tr!("Turn {filter} off (it keeps its settings)", filter = fname) } else { tr!("Turn {filter} on", filter = fname) };
                    if crate::timeline::icon_button(ui, &tip, Some(on), if on { Icon::Eye } else { Icon::EyeOff }).clicked() {
                        act = Some(FilterAct::Enable(Some(i), !on));
                    }
                    let name = if on { text(Type::Label, shown) } else { text(Type::Label, tr!("{filter} (off)", filter = shown)).color(T.text_faint) };
                    ui.label(name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::timeline::icon_button(ui, &tr!("Remove {filter}", filter = fname), None, Icon::Trash).clicked() {
                            act = Some(FilterAct::Remove(Some(i)));
                        }
                    });
                    grip
                });
                let grip = header.inner;
                if grip.drag_started() {
                    dragging = Some(i);
                }
                if grip.drag_stopped() && dragging == Some(i) {
                    dragging = None;
                    if let Some(p) = ui.ctx().pointer_interact_pos()
                        && drop_at(p.y) != i
                    {
                        act = Some(FilterAct::Move(i, drop_at(p.y)));
                    }
                }
                header.response.context_menu(|ui| {
                    if ui.add_enabled(i > 0, egui::Button::new(tr!("Move Up"))).clicked() {
                        act = Some(FilterAct::Move(i, i - 1));
                    }
                    if ui.add_enabled(i + 1 < n, egui::Button::new(tr!("Move Down"))).clicked() {
                        act = Some(FilterAct::Move(i, i + 1));
                    }
                    ui.separator();
                    if ui.button(if on { tr!("Turn Off") } else { tr!("Turn On") }).clicked() {
                        act = Some(FilterAct::Enable(Some(i), !on));
                    }
                    if ui.button(tr!("Copy Filter")).clicked() {
                        act = Some(FilterAct::Copy(Some(i)));
                    }
                    if ui.button(tr!("Remove Filter")).clicked() {
                        act = Some(FilterAct::Remove(Some(i)));
                    }
                });
                if !open {
                    return;
                }
                let f = &mut entry.filter;
                match f {
                    Filter::Blur { blur_x, blur_y, quality } => blur_quality_rows(ui, FilterRows::Properties, fname, blur_x, blur_y, quality, &mut changed),
                    _ => {
                        effect_filter_rows(ui, FilterRows::Properties, fname, f, &mut changed);
                    }
                }
            });
            ui.add_space(2.0);
        });
    }
    // Where the rows are, for the next frame's drop, and the drop mark while one is dragged:
    // a bar where it would land.
    tops.push(ui.cursor().top());
    ui.data_mut(|d| d.insert_temp(drag_id.with("tops"), tops.clone()));
    if let (Some(from), Some(p)) = (dragging, ui.ctx().pointer_interact_pos())
        && ui.ctx().dragged_id().is_some()
    {
        let to = drop_at(p.y);
        if to != from
            && let Some(y) = tops.get(if to > from { to + 1 } else { to }).copied()
        {
            ui.painter().line_segment([pos2(list_left, y), pos2(list_left + list_w, y)], Stroke::new(2.0, T.accent));
        }
    } else if ui.ctx().dragged_id().is_none() {
        dragging = None;
    }
    ui.data_mut(|d| match dragging {
        Some(v) => {
            d.insert_temp(drag_id, v);
        }
        None => d.remove::<usize>(drag_id),
    });
    if let Some(a) = act {
        match a {
            FilterAct::Move(from, to) => {
                app.run("filter.move", of.params(json!({"from": from, "to": to})));
            }
            FilterAct::Enable(index, on) => {
                app.run("filter.enable", of.params(json!({"index": index, "enabled": on})));
            }
            FilterAct::Remove(index) => {
                app.run("filter.remove", of.params(json!({"index": index})));
            }
            FilterAct::Copy(index) => {
                if let Some(v) = app.run("filter.copy", of.params(json!({"index": index}))) {
                    let k = v["copied"].as_u64().unwrap_or(0);
                    app.status_ok(trn!("Copied {n} filter.", "Copied {n} filters.", k, n = k));
                }
            }
            FilterAct::Paste => {
                app.run("filter.paste", of.params(json!({})));
            }
            FilterAct::Apply(name) => {
                app.run("filter.preset_apply", of.params(json!({"name": name})));
            }
            FilterAct::Delete(name) => app.request("filter.preset_delete", json!({"name": name})),
            FilterAct::Hide(name, hidden) => {
                app.run("filter.preset_hide", json!({"name": name, "hidden": hidden}));
            }
        }
        return;
    }
    if let Some(label) = changed
        && let Ok(v) = serde_json::to_value(&list)
    {
        live(app, label, if of.of().is_some() { of.command() } else { "element.set_filters" }, json!({"filters": v}));
    }
}

/// Strength and colour rows of a drop shadow or glow.
fn shadow_rows(ui: &mut egui::Ui, layout: FilterRows, fname: &str, strength: &mut f32, color: &mut Rgba, changed: &mut Option<&'static str>) -> Option<Id> {
    let mut picker = None;
    layout.show(ui, tr!("Strength"), |ui| {
        with_type(ui, Type::Data, |ui| strength_field(ui, fname, strength, changed));
        let mut c = rgb(*color);
        let swatch = crate::colour::button(ui, &mut c).named(&tr!("{filter} colour", filter = fname)).on_hover_text(tr!("Colour"));
        if swatch.changed() {
            *color = Rgba::new(f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0, color.a);
            *changed = Some(tr_noop!("Filter colour"));
            picker = Some(crate::colour::swatch_popup_id(swatch.id));
        }
    });
    picker
}

/// The Strength row of a bevel or gradient filter.
fn strength_row(ui: &mut egui::Ui, layout: FilterRows, fname: &str, strength: &mut f32, changed: &mut Option<&'static str>) {
    layout.show(ui, tr!("Strength"), |ui| with_type(ui, Type::Data, |ui| strength_field(ui, fname, strength, changed)));
}

fn strength_field(ui: &mut egui::Ui, fname: &str, strength: &mut f32, changed: &mut Option<&'static str>) {
    let mut pct = *strength * 100.0;
    if ui.add(egui::DragValue::new(&mut pct).suffix(" %").speed(1.0).range(0.0..=1000.0).max_decimals(0)).named(&tr!("{filter} strength", filter = fname)).changed() {
        *strength = pct / 100.0;
        *changed = Some(tr_noop!("Filter strength"));
    }
}

/// Angle and distance of a shadow, bevel or gradient filter.
fn offset_row(ui: &mut egui::Ui, layout: FilterRows, fname: &str, angle: &mut f32, distance: &mut f32, undo: &'static str, changed: &mut Option<&'static str>) {
    layout.show(ui, tr!("Offset"), |ui| with_type(ui, Type::Data, |ui| {
        let a = ui
            .add(egui::DragValue::new(angle).prefix(format!("{} ", tr!("Angle"))).suffix("°").speed(1.0).range(0.0..=360.0).max_decimals(0))
            .named(&tr!("{filter} angle", filter = fname))
            .on_hover_text(tr!("The direction the shadow falls (the light comes from the opposite side)"));
        let b = ui.add(egui::DragValue::new(distance).prefix(format!("{} ", tr!("Distance"))).suffix(" px").speed(0.25).range(-1000.0..=1000.0).max_decimals(1)).named(&tr!("{filter} distance", filter = fname));
        if a.changed() || b.changed() {
            *changed = Some(undo);
        }
    }));
}

/// The Type (inner, outer, full) and Knockout rows of a bevel or gradient filter.
fn side_rows(ui: &mut egui::Ui, layout: FilterRows, fname: &str, side: &mut anicraft_engine::doc::FilterSide, knockout: &mut bool, changed: &mut Option<&'static str>) {
    use anicraft_engine::doc::FilterSide;
    layout.show(ui, tr!("Type"), |ui| {
        for (v, tip) in [(FilterSide::Inner, tr!("Inside the artwork's edge")), (FilterSide::Outer, tr!("Outside the artwork's edge")), (FilterSide::Full, tr!("Inside and outside the edge"))] {
            let label = crate::i18n::t(v.label());
            if ui.selectable_label(*side == v, label).named(&tr!("{filter} type {kind}", filter = fname, kind = label)).on_hover_text(tip).clicked() && *side != v {
                *side = v;
                *changed = Some(tr_noop!("Filter type"));
            }
        }
    });
    layout.show(ui, tr!("Options"), |ui| {
        if crate::theme::checkbox(ui, knockout, tr!("Knockout")).named(&tr!("{filter} knockout", filter = fname)).on_hover_text(tr!("Show only the effect, not the artwork")).changed() {
            *changed = Some(tr_noop!("Filter options"));
        }
    });
}

/// A colour swatch with opacity, including its response for picker gesture tracking.
pub(crate) fn alpha_swatch(ui: &mut egui::Ui, c: &mut Rgba, name: &str) -> egui::Response {
    let s = c.sanitized();
    let b = |v: f32| (v * 255.0).round() as u8;
    let mut px = [b(s.r), b(s.g), b(s.b), b(s.a)];
    let r = crate::colour::button_alpha(ui, &mut px).named(name).on_hover_text(name);
    if r.changed() {
        *c = Rgba::new(f32::from(px[0]) / 255.0, f32::from(px[1]) / 255.0, f32::from(px[2]) / 255.0, f32::from(px[3]) / 255.0);
    }
    r
}

/// A gradient filter's ramp, as Animate's: a strip of its colours over a checkerboard, a
/// marker under it per stop. Click to select a marker, or drag it between its neighbours.
/// The Properties editor also lets the user add and remove stops.
/// The pinned stop (Gradient Glow's start, Gradient Bevel's middle) can't move or go, and
/// stays transparent.
fn ramp_editor(ui: &mut egui::Ui, layout: FilterRows, fname: &str, stops: &mut Vec<anicraft_engine::doc::GradientStop>, pin: Option<f32>, changed: &mut Option<&'static str>) -> Option<Id> {
    use anicraft_engine::doc::{GradientStop, MAX_RAMP_STOPS, REST_SNAP, ramp_at};
    let edits_topology = matches!(layout, FilterRows::Properties);
    let sel_id = ui.scope_id().with("ramp_stop");
    let is_pinned = |s: &GradientStop| pin.is_some_and(|p| (s.offset - p).abs() < 1e-4);
    let mut sel: usize = ui.data(|d| d.get_temp(sel_id)).unwrap_or_else(|| {
        if edits_topology { 0 } else { stops.iter().position(|stop| !is_pinned(stop)).unwrap_or(0) }
    });
    // Where each stop may move (the ramp is in order): between its neighbours, and clear of the
    // pinned stop, so stops keep their order (and the pick, and a drag, stay on the same stop).
    let clear = 2.0 * REST_SNAP;
    let room: Vec<(f32, f32)> = (0..stops.len())
        .map(|i| {
            let prev = i.checked_sub(1).and_then(|j| stops.get(j));
            let next = stops.get(i + 1);
            let lo = prev.map_or(0.0, |s| s.offset + if is_pinned(s) { clear } else { 0.0 });
            let hi = next.map_or(1.0, |s| s.offset - if is_pinned(s) { clear } else { 0.0 });
            let here = stops.get(i).map_or(0.0, |s| s.offset);
            if lo <= hi { (lo, hi) } else { (here, here) }
        })
        .collect();
    layout.show(ui, tr!("Gradient"), |ui| {
        ui.vertical(|ui| {
            let w = ui.available_width().clamp(80.0, 200.0);
            let (strip, resp) = ui.allocate_exact_size(vec2(w, 16.0), if edits_topology { Sense::click() } else { Sense::hover() });
            let resp = if edits_topology {
                a11y::control(ui, &resp, Role::Button, &tr!("{filter} gradient: add a colour stop", filter = fname), None);
                resp.on_hover_text(tr!("Click to add a colour stop"))
            } else {
                resp.on_hover_text(tr!("The source filter sets the number and order of colour stops"))
            };
            let p = ui.painter();
            // A checkerboard under the ramp shows its opacity.
            let cell = 4.0;
            let (cols, rows) = ((strip.width() / cell).ceil() as usize, (strip.height() / cell).ceil() as usize);
            p.rect_filled(strip, 0.0, T.header);
            for (cx, cy) in (0..cols).flat_map(|x| (0..rows).map(move |y| (x, y))).filter(|(x, y)| (x + y) % 2 == 0) {
                let r = Rect::from_min_size(pos2(strip.left() + cx as f32 * cell, strip.top() + cy as f32 * cell), vec2(cell, cell)).intersect(strip);
                p.rect_filled(r, 0.0, T.text_faint);
            }
            let mut mesh = egui::Mesh::default();
            let steps = 48u32;
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let c = to_color32(ramp_at(stops, t));
                let x = strip.left() + t * strip.width();
                mesh.colored_vertex(pos2(x, strip.top()), c);
                mesh.colored_vertex(pos2(x, strip.bottom()), c);
                if i > 0 {
                    let k = 2 * i;
                    mesh.add_triangle(k - 2, k - 1, k);
                    mesh.add_triangle(k - 1, k, k + 1);
                }
            }
            p.add(mesh);
            p.rect_stroke(strip, 0.0, Stroke::new(1.0, T.border), StrokeKind::Outside);
            // Markers: a small pointer per stop, under the strip.
            let (track, _) = ui.allocate_exact_size(vec2(w, 12.0), Sense::hover());
            for (i, st) in stops.iter_mut().enumerate() {
                let x = strip.left() + st.offset * strip.width();
                let hit = Rect::from_center_size(pos2(x, track.center().y), vec2(10.0, 12.0));
                let pinned = is_pinned(st);
                let r = ui.interact(hit, ui.scope_id().with(("ramp_marker", i)), if pinned { Sense::click() } else { Sense::click_and_drag() });
                let at = format!("{:.0}", st.offset * 100.0);
                let label = if pinned { tr!("{filter} colour stop {stop} at {at}% (fixed)", filter = fname, stop = i + 1, at = at) } else { tr!("{filter} colour stop {stop} at {at}%", filter = fname, stop = i + 1, at = at) };
                a11y::control(ui, &r, Role::Button, &label, Some(i == sel));
                if r.clicked() || r.drag_started() {
                    sel = i;
                }
                if r.dragged()
                    && !pinned
                    && let Some(at) = r.interact_pointer_pos()
                {
                    let (lo, hi) = room.get(i).copied().unwrap_or((st.offset, st.offset));
                    st.offset = ((at.x - strip.left()) / strip.width()).clamp(lo, hi);
                    sel = i;
                    *changed = Some(tr_noop!("Move colour stop"));
                }
                let tip = pos2(x, track.top());
                let body = [tip, pos2(x + 5.0, track.top() + 5.0), pos2(x + 5.0, track.bottom()), pos2(x - 5.0, track.bottom()), pos2(x - 5.0, track.top() + 5.0)];
                let edge = if i == sel { T.accent } else if r.hovered() { T.text } else { T.control_edge };
                ui.painter().add(egui::Shape::convex_polygon(body.to_vec(), to_color32(st.color.with_alpha(1.0)), Stroke::new(if i == sel { 2.0 } else { 1.0 }, edge)));
            }
            if edits_topology && resp.clicked() && stops.len() < MAX_RAMP_STOPS {
                // Where the pointer clicked; from the keyboard or a screen reader, the middle of
                // the widest gap. Never on the pinned stop.
                let gap = stops.windows(2).filter_map(|w| if let [a, b] = w { Some((b.offset - a.offset, (a.offset + b.offset) / 2.0)) } else { None }).max_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.5, |g| g.1);
                let mut t = resp.interact_pointer_pos().map_or(gap, |at| ((at.x - strip.left()) / strip.width()).clamp(0.0, 1.0));
                if let Some(p) = pin
                    && (t - p).abs() < clear
                {
                    t = if t < p || p >= 1.0 { p - clear } else { p + clear }.clamp(0.0, 1.0);
                }
                let new = GradientStop { offset: t, color: ramp_at(stops, t).with_alpha(1.0) };
                let i = stops.iter().position(|s| s.offset > t).unwrap_or(stops.len());
                stops.insert(i, new);
                sel = i;
                *changed = Some(tr_noop!("Add colour stop"));
            }
        });
    });
    sel = sel.min(stops.len().saturating_sub(1));
    let mut remove = false;
    let mut picker = None;
    let count = stops.len();
    if let Some(st) = stops.get_mut(sel) {
        let pinned = is_pinned(st);
        layout.show(ui, tr!("Stop"), |ui| with_type(ui, Type::Data, |ui| {
            let swatch = if pinned {
                // Colour only: this stop stays transparent.
                let mut c = rgb(st.color);
                let swatch = crate::colour::button(ui, &mut c).named(&tr!("{filter} stop colour", filter = fname)).on_hover_text(tr!("Stop colour (this stop stays transparent)"));
                if swatch.changed() {
                    st.color = Rgba::new(f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0, 0.0);
                }
                swatch
            } else {
                alpha_swatch(ui, &mut st.color, &tr!("{filter} stop colour", filter = fname))
            };
            if swatch.changed() {
                *changed = Some(tr_noop!("Colour stop"));
                picker = Some(crate::colour::swatch_popup_id(swatch.id));
            }
            let mut pct = st.offset * 100.0;
            let r = ui.add_enabled(!pinned, egui::DragValue::new(&mut pct).suffix(" %").speed(0.5).range(0.0..=100.0).max_decimals(0)).named(&tr!("{filter} stop position", filter = fname));
            if r.changed() {
                let (lo, hi) = room.get(sel).copied().unwrap_or((st.offset, st.offset));
                st.offset = (pct / 100.0).clamp(lo, hi);
                *changed = Some(tr_noop!("Move colour stop"));
            }
            if edits_topology && ui.add_enabled(!pinned && count > 2, egui::Button::new(tr!("Remove")).small()).named(&tr!("Remove {filter} colour stop", filter = fname)).on_hover_text(tr!("Remove this colour stop")).clicked() {
                remove = true;
            }
        }));
    }
    if remove && sel < stops.len() {
        stops.remove(sel);
        sel = sel.saturating_sub(1);
        *changed = Some(tr_noop!("Remove colour stop"));
    }
    ui.data_mut(|d| d.insert_temp(sel_id, sel));
    picker
}

/// Which of the text style rows' values differ across the characters (or paragraphs) they show
/// (ADR 0085): those rows show the first one's and say "mixed".
#[derive(Clone, Copy, Debug, Default)]
pub struct TextMixed {
    pub font: bool,
    pub size: bool,
    pub color: bool,
    pub bold: bool,
    pub italic: bool,
    pub letter_spacing: bool,
    pub align: bool,
    pub line_spacing: bool,
}

/// "mixed" after a text row whose characters differ.
fn mixed_chars(ui: &mut egui::Ui, differs: bool) {
    if differs {
        ui.label(text(Type::Caption, tr!("mixed")).color(T.text_faint)).on_hover_text(tr!("The characters differ here; it shows the first one's. A change applies to all of them"));
    }
}

/// The rest of a text's character and paragraph style (ADR 0085): baseline shift, underline,
/// link, indent and margins. `None` values are mixed.
#[derive(Clone, Debug, Default)]
pub struct TextExtra {
    pub shift: Option<anicraft_engine::doc::BaselineShift>,
    pub underline: Option<bool>,
    pub url: Option<String>,
    pub indent: f32,
    pub left_margin: f32,
    pub right_margin: f32,
    /// The paragraphs' indents or margins differ.
    pub layout_mixed: bool,
}

/// Baseline shift, underline, link, indent and margin rows. Returns the edit made, as params
/// (one key per change), with an undo label.
pub fn text_more_rows(ui: &mut egui::Ui, x: &mut TextExtra) -> Option<(&'static str, Value)> {
    use anicraft_engine::doc::BaselineShift;
    let mut out: Option<(&'static str, Value)> = None;
    row_prose(ui, tr!("Position"), |ui| {
        let label = |s: BaselineShift| match s {
            BaselineShift::Normal => tr!("Normal"),
            BaselineShift::Superscript => tr!("Superscript"),
            BaselineShift::Subscript => tr!("Subscript"),
        };
        let shown = x.shift.map_or_else(|| tr!("mixed").to_string(), |s| label(s).to_string());
        egui::ComboBox::from_id_salt("text_shift").selected_text(shown).show_ui(ui, |ui| {
            for s in BaselineShift::ALL {
                if ui.selectable_label(x.shift == Some(s), label(s)).clicked() {
                    x.shift = Some(s);
                    out = Some((tr_noop!("Superscript and subscript"), json!({"shift": s.key()})));
                }
            }
        })
        .response
        .set_name(tr!("Character position"));
        // The letter on the button is the usual underline mark.
        let on = x.underline == Some(true);
        if ui.selectable_label(on, text(Type::Body, "U").underline()).named(tr!("Underline")).on_hover_text(tr!("Underline")).clicked() {
            x.underline = Some(!on);
            out = Some((tr_noop!("Underline"), json!({"underline": !on})));
        }
        mixed_chars(ui, x.underline.is_none());
    });
    row_prose(ui, tr!("Link"), |ui| {
        let mut url = x.url.clone().unwrap_or_default();
        let r = ui.add(egui::TextEdit::singleline(&mut url).desired_width(170.0).font(crate::theme::font(Type::Path)).hint_text(if x.url.is_none() { tr!("mixed") } else { tr!("https://…") })).named(tr!("Link")).on_hover_text(tr!("Where the characters link to in SVG and other exports; empty for no link"));
        if r.lost_focus() && x.url.as_deref() != Some(url.trim()) {
            x.url = Some(url.trim().to_string());
            out = Some((tr_noop!("Text link"), json!({"url": url.trim()})));
        }
    });
    row(ui, tr!("Indent"), |ui| {
        if ui.add(egui::DragValue::new(&mut x.indent).suffix(" px").speed(0.5).range(-1000.0..=1000.0).max_decimals(1)).named(tr!("First-line indent")).on_hover_text(tr!("First-line indent")).changed() {
            out = Some((tr_noop!("Indent"), json!({"indent": x.indent})));
        }
        mixed_chars(ui, x.layout_mixed);
    });
    row(ui, tr!("Margins"), |ui| {
        if ui.add(egui::DragValue::new(&mut x.left_margin).prefix(format!("{} ", tr!("Left"))).suffix(" px").speed(0.5).range(0.0..=1000.0).max_decimals(1)).named(tr!("Left margin")).changed() {
            out = Some((tr_noop!("Margins"), json!({"left_margin": x.left_margin})));
        }
        if ui.add(egui::DragValue::new(&mut x.right_margin).prefix(format!("{} ", tr!("Right"))).suffix(" px").speed(0.5).range(0.0..=1000.0).max_decimals(1)).named(tr!("Right margin")).changed() {
            out = Some((tr_noop!("Margins"), json!({"right_margin": x.right_margin})));
        }
    });
    out
}

/// Font, size, style, colour, alignment and spacing rows for text. Returns the edit made, as
/// `text.edit` params (one key per change), with an undo label.
pub fn text_style_rows(app: &mut App, ui: &mut egui::Ui, st: &mut anicraft_engine::cmds_text::TextStyle, width: Option<&mut Option<f32>>, mx: Option<&TextMixed>) -> Option<(&'static str, Value)> {
    use anicraft_engine::doc::TextAlign;
    let mx = mx.copied().unwrap_or_default();
    let families = app.font_families.get_or_insert_with(|| anicraft_engine::text::Fonts::get().families().to_vec()).clone();
    let mut out: Option<(&'static str, Value)> = None;
    row_prose(ui, tr!("Font"), |ui| {
        let shown = if st.font.is_empty() { anicraft_engine::text::Fonts::get().resolve("").unwrap_or_default() } else { st.font.clone() };
        egui::ComboBox::from_id_salt("text_font").selected_text(shown.clone()).width(ui.available_width().min(220.0)).height(320.0).show_ui(ui, |ui| {
            if families.is_empty() {
                ui.label(text(Type::Caption, tr!("No fonts found on this computer")));
            }
            for f in &families {
                if ui.selectable_label(*f == shown, f).clicked() {
                    st.font = f.clone();
                    out = Some((tr_noop!("Font"), json!({"font": f})));
                }
            }
        })
        .response
        .set_name(tr!("Font"));
        mixed_chars(ui, mx.font);
    });
    row(ui, tr!("Size"), |ui| {
        if ui.add(egui::DragValue::new(&mut st.size).suffix(" px").speed(0.25).range(1.0..=2000.0).max_decimals(1)).named(tr!("Font size")).changed() {
            out = Some((tr_noop!("Font size"), json!({"size": st.size})));
        }
        let mut c = rgb(st.color);
        if crate::colour::button(ui, &mut c).named(tr!("Text colour")).on_hover_text(tr!("Text colour")).changed() {
            st.color = Rgba::hex(u32::from(c[0]) << 16 | u32::from(c[1]) << 8 | u32::from(c[2]));
            out = Some((tr_noop!("Text colour"), json!({"color": hex(c)})));
        }
        mixed_chars(ui, mx.size || mx.color);
    });
    row_prose(ui, tr!("Style"), |ui| {
        // The letters on the two buttons are the usual bold and italic marks.
        if ui.selectable_label(st.bold, text(Type::Body, "B").strong()).named(tr!("Bold")).on_hover_text(tr!("Bold")).clicked() {
            st.bold = !st.bold;
            out = Some((tr_noop!("Bold"), json!({"bold": st.bold})));
        }
        if ui.selectable_label(st.italic, text(Type::Body, "I").italics()).named(tr!("Italic")).on_hover_text(tr!("Italic")).clicked() {
            st.italic = !st.italic;
            out = Some((tr_noop!("Italic"), json!({"italic": st.italic})));
        }
        mixed_chars(ui, mx.bold || mx.italic);
        ui.separator();
        for (a, label, name, key) in [(TextAlign::Left, tr!("Left"), tr!("Align left"), "left"), (TextAlign::Center, tr!("Centre"), tr!("Align centre"), "center"), (TextAlign::Right, tr!("Right"), tr!("Align right"), "right")] {
            if ui.selectable_label(st.align == a, label).named(name).on_hover_text(name).clicked() {
                st.align = a;
                out = Some((tr_noop!("Text alignment"), json!({"align": key})));
            }
        }
        mixed_chars(ui, mx.align);
    });
    row(ui, tr!("Spacing"), |ui| {
        if ui.add(egui::DragValue::new(&mut st.letter_spacing).prefix(format!("{} ", tr!("Letters"))).suffix(" px").speed(0.1).range(-1000.0..=1000.0).max_decimals(1)).named(tr!("Letter spacing")).changed() {
            out = Some((tr_noop!("Letter spacing"), json!({"letter_spacing": st.letter_spacing})));
        }
        if ui.add(egui::DragValue::new(&mut st.line_spacing).prefix(format!("{} ", tr!("Lines"))).suffix(" px").speed(0.1).range(-1000.0..=1000.0).max_decimals(1)).named(tr!("Line spacing")).changed() {
            out = Some((tr_noop!("Line spacing"), json!({"line_spacing": st.line_spacing})));
        }
        mixed_chars(ui, mx.letter_spacing || mx.line_spacing);
    });
    if let Some(width) = width {
        row(ui, tr!("Width"), |ui| {
            let mut wrap = width.is_some();
            if crate::theme::checkbox(ui, &mut wrap, tr!("Wrap")).on_hover_text(tr!("Wrap lines at a fixed width; off, each paragraph stays on one line")).changed() {
                *width = wrap.then_some(300.0);
                out = Some((tr_noop!("Text width"), json!({"width": *width})));
            }
            if let Some(w) = width.as_mut()
                && ui.add(egui::DragValue::new(w).suffix(" px").speed(1.0).range(1.0..=100_000.0).max_decimals(0)).named(tr!("Text width")).changed()
            {
                out = Some((tr_noop!("Text width"), json!({"width": *w})));
            }
        });
    }
    out
}

/// The camera at the playhead: where it looks, its zoom, turn and colour effect, and the
/// preview switch.
/// Edits key the playhead like any edit of a tweened object.
fn camera_props(app: &mut App, ui: &mut egui::Ui) {
    let Some(cam) = crate::camera_tool::camera(app) else { return };
    let (mut x, mut y) = (cam.center.x, cam.center.y);
    row(ui, tr!("Position"), |ui| {
        let a = ui.add(egui::DragValue::new(&mut x).prefix("x ").suffix(" px").speed(1.0).max_decimals(1)).named(tr!("Camera X"));
        let b = ui.add(egui::DragValue::new(&mut y).prefix("y ").suffix(" px").speed(1.0).max_decimals(1)).named(tr!("Camera Y"));
        if a.changed() || b.changed() {
            live(app, tr_noop!("Move Camera"), "camera.set", json!({"x": x, "y": y}));
        }
    });
    let mut zoom = cam.zoom * 100.0;
    let (lo, hi) = (anicraft_engine::doc::camera::MIN_ZOOM * 100.0, anicraft_engine::doc::camera::MAX_ZOOM * 100.0);
    row(ui, tr!("Zoom"), |ui| {
        ui.spacing_mut().slider_width = 96.0;
        if a11y::slider(ui, &mut zoom, lo..=hi, tr!("Camera zoom"), a11y::SliderLook { suffix: " %", max_decimals: Some(0), logarithmic: true, ..Default::default() }).changed() {
            live(app, tr_noop!("Zoom Camera"), "camera.set", json!({"zoom": zoom}));
        }
    });
    let mut rot = cam.rotation.to_degrees();
    row(ui, tr!("Rotation"), |ui| {
        if ui.add(egui::DragValue::new(&mut rot).suffix("°").speed(0.5).max_decimals(1)).named(tr!("Camera rotation")).changed() {
            live(app, tr_noop!("Rotate Camera"), "camera.set", json!({"rotation": rot}));
        }
    });
    // Brightness, Tint or Advanced over the whole view, as on an instance (ADR 0082).
    colour_effect_rows(app, ui, &cam.color, crate::mixed::ColorMixed::default(), EffectOf::Camera);
    ui.horizontal_wrapped(|ui| {
        let mut on = app.camera_preview;
        if crate::theme::checkbox(ui, &mut on, tr!("Preview through camera")).on_hover_text(tr!("Show the stage as the movie shows it (View › Preview Through Camera)")).changed() {
            app.toggle_camera_preview();
        }
        if ui.button(tr!("Reset")).named(tr!("Reset camera")).on_hover_text(tr!("Back to the stage as it is: centred, 100 %, no turn, no colour effect")).clicked() {
            app.run("camera.set", json!({"reset": true}));
        }
    });
    let hidden = app.s.timeline().camera_layer().is_some_and(|l| !l.visible);
    ui.label(text(Type::Caption, if hidden { tr!("The camera layer is hidden: the movie shows the stage as it is.") } else { tr!("The movie shows what the frame on the stage shows. Deeper layers (Window › Layer Depth) move and zoom less.") }));
}

/// The selected bone: its joint angle at the playhead (editing it keys the pose), the joint's
/// limits, the pin, and removal.
/// A warped shape or bitmap (ADR 0079): its mesh's resolution, its pins, and taking the warp
/// off. Without one, how to start.
fn warp_props(app: &mut App, ui: &mut egui::Ui, target: Option<anicraft_engine::doc::ElementId>) {
    let frame = app.s.frame;
    let warp = target.and_then(|id| {
        app.s.timeline().layers.iter().find_map(|l| {
            let (_, els) = anicraft_engine::doc::evaluate_layer_elements(l, frame)?;
            els.iter().find(|e| e.id == id).and_then(|e| match &e.kind {
                ElementKind::Shape(sh) => sh.live_warp().cloned(),
                _ => None,
            })
        })
    });
    let (Some(id), Some(warp)) = (target, warp) else {
        ui.label(text(Type::Caption, tr!("Click a shape or a bitmap with the Asset Warp tool to pin it; drag a pin to bend it around the others.")));
        return;
    };
    let mut res = warp.resolution;
    let (cols, rows) = warp.grid().map_or((0, 0), |g| (g.nx, g.ny));
    row(ui, tr!("Mesh"), |ui| {
        let r = ui
            .add(egui::DragValue::new(&mut res).range(anicraft_engine::doc::warp::MIN_RESOLUTION..=anicraft_engine::doc::warp::MAX_RESOLUTION).speed(0.1))
            .named(tr!("Mesh resolution"))
            .on_hover_text(tr!("Cells along the artwork's longer side: more bends more smoothly, fewer is faster"));
        if r.changed() {
            live(app, tr_noop!("Warp Mesh Resolution"), "warp.add", json!({"element": id.0, "resolution": res}));
        }
        ui.label(text(Type::Data, format!("{cols} × {rows}")));
    });
    let pins = warp.pins.len();
    row(ui, tr!("Pins"), |ui| {
        ui.label(text(Type::Data, pins.to_string()));
    });
    ui.horizontal_wrapped(|ui| {
        if let Some((el, pin)) = app.warp_pin.filter(|(el, _)| *el == id)
            && ui.button(tr!("Remove Pin")).named(tr!("Remove warp pin")).on_hover_text(tr!("Removes the picked pin from every keyframe (Delete)")).clicked()
        {
            app.run("warp.pin_remove", json!({"element": el.0, "pin": pin.0}));
            app.warp_pin = None;
        }
        if ui.button(tr!("Remove Warp")).named(tr!("Remove warp")).on_hover_text(tr!("Takes the mesh and its pins off the artwork on every keyframe: it shows as drawn again")).clicked() {
            app.run("warp.remove", json!({"element": id.0}));
            app.warp_pin = None;
        }
    });
    ui.label(text(Type::Caption, tr!("Drag pins with the Asset Warp tool to bend the artwork; a pin moved at another frame keys it, and pins tween.")));
}

fn bone_props(app: &mut App, ui: &mut egui::Ui, id: anicraft_engine::doc::BoneId) {
    let tl = app.s.timeline();
    let Some((layer, bone)) = tl.layers.iter().find_map(|l| l.armature.as_ref().and_then(|a| a.bone(id)).map(|b| (l.clone(), b.clone()))) else { return };
    let pose = anicraft_engine::doc::armature::pose_at(&layer, app.s.frame).unwrap_or_default();
    let mut angle = bone.allow(pose.angle(id)).to_degrees();
    row(ui, tr!("Angle"), |ui| {
        if ui.add(egui::DragValue::new(&mut angle).suffix("°").speed(0.5).max_decimals(1)).named(tr!("Bone angle")).on_hover_text(tr!("The joint's turn from where the bone was drawn, measured from the bone it hangs from")).changed() {
            live(app, tr_noop!("Pose Bone"), "bone.pose", json!({"bone": id.0, "angle": angle}));
        }
    });
    let mut constrain = bone.limits.is_some();
    let mut pinned = bone.pinned;
    ui.horizontal_wrapped(|ui| {
        if crate::theme::checkbox(ui, &mut constrain, tr!("Constrain rotation")).on_hover_text(tr!("Limit how far the joint turns, in every pose")).changed() {
            app.run("bone.set_limits", json!({"bone": id.0, "constrain": constrain}));
        }
        if crate::theme::checkbox(ui, &mut pinned, tr!("Pin")).on_hover_text(tr!("A pinned bone, and the bones it hangs from, stay put while you drag the bones below it")).changed() {
            app.run("bone.pin", json!({"bone": id.0, "pinned": pinned}));
        }
    });
    if let Some(l) = bone.limits {
        let (mut min, mut max) = (l.min.to_degrees(), l.max.to_degrees());
        row(ui, tr!("Limits"), |ui| {
            let a = ui.add(egui::DragValue::new(&mut min).prefix("min ").suffix("°").speed(0.5).range(-360.0..=max).max_decimals(0)).named(tr!("Joint minimum angle"));
            let b = ui.add(egui::DragValue::new(&mut max).prefix("max ").suffix("°").speed(0.5).range(min..=360.0).max_decimals(0)).named(tr!("Joint maximum angle"));
            if a.changed() || b.changed() {
                live(app, tr_noop!("Joint Limits"), "bone.set_limits", json!({"bone": id.0, "min": min, "max": max}));
            }
        });
    }
    // Joint translation (ADR 0084): the joint may slide along X and Y, within limits.
    let slide = bone.allow_slide(pose.slide(id));
    for (axis, limits, now) in [("x", bone.slide_x, slide.x), ("y", bone.slide_y, slide.y)] {
        let (label, name, tip) = if axis == "x" {
            (tr!("X translation"), tr!("Joint X translation"), tr!("Lets the joint slide along the x axis of what the bone starts on, so the bone can stretch away from it. Posing slides it only where turning can't reach"))
        } else {
            (tr!("Y translation"), tr!("Joint Y translation"), tr!("Lets the joint slide along the y axis of what the bone starts on, so the bone can stretch away from it. Posing slides it only where turning can't reach"))
        };
        let mut on = limits.is_some();
        let free = anicraft_engine::doc::Limits { min: -anicraft_engine::doc::armature::MAX_SLIDE, max: anicraft_engine::doc::armature::MAX_SLIDE };
        let mut constrain = limits.is_some_and(|l| l != free);
        row_prose(ui, label, |ui| {
            if crate::theme::checkbox(ui, &mut on, tr!("Enable")).named(name).on_hover_text(tip).changed() {
                app.run("bone.set_translation", json!({"bone": id.0, "axis": axis, "enabled": on}));
            }
            if on && crate::theme::checkbox(ui, &mut constrain, tr!("Constrain")).on_hover_text(tr!("Limit how far the joint slides, in every pose")).changed() {
                app.run("bone.set_translation", json!({"bone": id.0, "axis": axis, "constrain": constrain}));
            }
        });
        if let Some(l) = limits {
            let mut v = now;
            row(ui, if axis == "x" { tr!("Slide X") } else { tr!("Slide Y") }, |ui| {
                let r = ui.add(egui::DragValue::new(&mut v).suffix(" px").speed(0.5).range(l.min..=l.max).max_decimals(1)).named(if axis == "x" { tr!("Joint slide X") } else { tr!("Joint slide Y") });
                if r.on_hover_text(tr!("How far the joint has slid at the playhead, from where it was drawn")).changed() {
                    live(app, tr_noop!("Pose Bone"), "bone.pose", json!({"bone": id.0, if axis == "x" { "slide_x" } else { "slide_y" }: v}));
                }
            });
            if l != free {
                row(ui, if axis == "x" { tr!("Limits X") } else { tr!("Limits Y") }, |ui| {
                    let (mut min, mut max) = (l.min, l.max);
                    let a = ui.add(egui::DragValue::new(&mut min).prefix("min ").suffix(" px").speed(0.5).range(-anicraft_engine::doc::armature::MAX_SLIDE..=max).max_decimals(0)).named(if axis == "x" { tr!("Joint X translation minimum") } else { tr!("Joint Y translation minimum") });
                    let b = ui.add(egui::DragValue::new(&mut max).prefix("max ").suffix(" px").speed(0.5).range(min..=anicraft_engine::doc::armature::MAX_SLIDE).max_decimals(0)).named(if axis == "x" { tr!("Joint X translation maximum") } else { tr!("Joint Y translation maximum") });
                    if a.changed() || b.changed() {
                        live(app, tr_noop!("Joint Translation"), "bone.set_translation", json!({"bone": id.0, "axis": axis, "min": min, "max": max}));
                    }
                });
            }
        }
    }
    // Spring (ADR 0084): secondary motion as the bones it hangs from move.
    let sp = bone.spring.unwrap_or(anicraft_engine::doc::armature::Spring { strength: 0.0, damping: 0.0 });
    let (mut strength, mut damping) = (sp.strength * 100.0, sp.damping * 100.0);
    row(ui, tr!("Spring"), |ui| {
        let r = ui.add(egui::DragValue::new(&mut strength).speed(0.5).range(0.0..=100.0).max_decimals(0)).named(tr!("Spring strength"));
        if r.on_hover_text(tr!("How stiff the bone's spring is, 0 to 100: 0 is no spring; a stiffer spring swings faster and lags less")).changed() {
            live(app, tr_noop!("Bone Spring"), "bone.set_spring", json!({"bone": id.0, "strength": strength}));
        }
    });
    row(ui, tr!("Damping"), |ui| {
        let r = ui.add(egui::DragValue::new(&mut damping).speed(0.5).range(0.0..=100.0).max_decimals(0)).named(tr!("Spring damping"));
        if r.on_hover_text(tr!("How quickly the spring's swing dies down, 0 to 100: 0 swings on, 100 absorbs it all")).changed() {
            live(app, tr_noop!("Bone Spring"), "bone.set_spring", json!({"bone": id.0, "damping": damping}));
        }
    });
    let mut springs = layer.armature.as_ref().is_some_and(|a| !a.springs_off);
    row_prose(ui, tr!("Springs"), |ui| {
        if crate::theme::checkbox(ui, &mut springs, tr!("Enable")).named(tr!("Enable springs")).on_hover_text(tr!("Turn off to see and pose the armature's keyed poses without the springs' swing; every export plays them on")).changed() {
            app.run("bone.enable_springs", json!({"layer": layer.id.0, "enabled": springs}));
        }
    });
    // A bone inside a shape (ADR 0071): how many of the shape's points it moves.
    let skin = layer.armature.as_ref().and_then(|a| a.skin_of(id).map(|k| (a.bound_count(id), k.points.len())));
    if let Some((mine, total)) = skin {
        row(ui, tr!("Points"), |ui| {
            ui.label(text(Type::Data, format!("{mine} / {total}"))).on_hover_text(tr!("How many of the shape's points this bone moves. Adjust them with the Bind tool"));
        });
        bind_props(app, ui, id, &layer, total);
    }
    ui.horizontal_wrapped(|ui| {
        if skin.is_some() {
            if ui.button(tr!("Bind Tool")).named(tr!("Bind tool")).on_hover_text(tr!("Choose which points of the shape follow this bone")).clicked() {
                app.choose_tool(crate::app::Tool::Bind);
            }
            if ui.button(tr!("Rebind All")).named(tr!("Rebind all points")).on_hover_text(tr!("Binds every point of the shape to its nearest bones again, dropping changes made with the Bind tool")).clicked() {
                app.run("bone.bind", json!({"bone": id.0, "mode": "auto"}));
            }
        }
        let hint = if skin.is_some() { tr!("Removes the bone and the bones below it; the shape's points follow the bones that are left") } else { tr!("Removes the bone and the bones below it; what they moved stays where it is, on a layer of its own") };
        if ui.button(tr!("Remove Bone")).named(tr!("Remove bone")).on_hover_text(hint).clicked() {
            app.request("bone.remove", json!({"bone": id.0}));
        }
    });
    ui.label(text(Type::Caption, if skin.is_some() { tr!("Drag bones with the Selection tool to bend the shape; a pose at another frame keys it, and poses tween.") } else { tr!("Drag bones or instances with the Selection tool to pose; a pose at another frame keys it, and poses tween.") }));
}

/// A shape bone's weights (ADR 0090): with the Bind tool, Paint Weights and its brush; always, the
/// focused point's share of the bone as a number (keyboard users edit weights here) and the bones
/// the point follows.
fn bind_props(app: &mut App, ui: &mut egui::Ui, id: anicraft_engine::doc::BoneId, layer: &anicraft_engine::doc::Layer, total: usize) {
    use crate::bind_tool::{RADIUS_MAX, RADIUS_MIN, brush_label};
    use anicraft_engine::doc::weights::Brush;
    if app.tool == Tool::Bind {
        let keys = [app.keymap.primary("view.brush_smaller"), app.keymap.primary("view.brush_larger")].into_iter().flatten().map(crate::platform::shortcut_label).collect::<Vec<_>>().join(" / ");
        let o = &mut app.bind;
        row_prose(ui, tr!("Weights"), |ui| {
            crate::theme::checkbox(ui, &mut o.paint, tr!("Paint Weights")).on_hover_text(tr!("Drag over the shape to brush this bone's influence onto its points, shown as a heat map: blue none, red all. Off: click or box points to bind them"));
        });
        if o.paint {
            row(ui, tr!("Brush"), |ui| {
                for b in [Brush::Add, Brush::Subtract, Brush::Smooth] {
                    let (label, hint) = brush_label(b);
                    ui.selectable_value(&mut o.brush, b, crate::i18n::t(label)).on_hover_text(crate::i18n::t(hint));
                }
            });
            row(ui, tr!("Size"), |ui| {
                let r = ui.add(egui::DragValue::new(&mut o.radius).suffix(" px").speed(0.25).range(RADIUS_MIN..=RADIUS_MAX).max_decimals(1)).named(tr!("Weight brush size"));
                if !keys.is_empty() {
                    r.on_hover_text(tr!("The brush's radius on the stage ({keys})", keys = keys));
                }
            });
            row(ui, tr!("Strength"), |ui| {
                ui.add(egui::DragValue::new(&mut o.strength).speed(0.5).range(1.0..=100.0).max_decimals(0)).named(tr!("Weight brush strength")).on_hover_text(tr!("How much one dab changes the weights at the brush's centre, 1 to 100; it fades to nothing at the rim"));
            });
        }
    }
    if total == 0 {
        return;
    }
    let point = app.bind.point.unwrap_or(0).min(total - 1);
    let mut shown = point + 1;
    row(ui, tr!("Point"), |ui| {
        let r = ui.add(egui::DragValue::new(&mut shown).speed(0.1).range(1..=total)).named(tr!("Focused point")).on_hover_text(tr!("The point whose weights show below (ringed on the stage). Click one with the Bind tool, or type its number"));
        if r.changed() {
            app.bind.point = Some(shown.saturating_sub(1).min(total - 1));
        }
    });
    let arm = layer.armature.as_ref();
    let binding = arm.and_then(|a| a.skin_of(id)).and_then(|k| k.points.get(point)).cloned().unwrap_or_default();
    let mut w = binding.weight(id) * 100.0;
    row(ui, tr!("Weight"), |ui| {
        let r = ui.add(egui::DragValue::new(&mut w).suffix(" %").speed(0.5).range(0.0..=100.0).max_decimals(1)).named(tr!("Bone weight at the point"));
        if r.on_hover_text(tr!("How much this bone moves the point, 0 to 100 %; the point's other bones share the rest")).changed() {
            app.bind.point = Some(point);
            live(app, tr_noop!("Set Point Weight"), "bone.set_weight", json!({"bone": id.0, "points": [point], "weight": w}));
        }
    });
    let name = |b: anicraft_engine::doc::BoneId| arm.and_then(|a| a.bone(b)).map(|x| x.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("#{}", b.0));
    // Names and numbers are data; the note for an unbound point is prose.
    let follows = if binding.bones.is_empty() { text(Type::Body, tr!("No bone: the point stays where it was drawn")) } else { text(Type::Data, binding.bones.iter().map(|i| format!("{} {:.0} %", name(i.0), i.1 * 100.0)).collect::<Vec<_>>().join(" · ")) };
    row(ui, tr!("Follows"), |ui| {
        ui.label(follows).on_hover_text(tr!("The bones that move the point, and their shares"));
    });
}

fn document_props(app: &mut App, ui: &mut egui::Ui) {
    {
        let st = app.s.doc.stage;
        let (mut w, mut h, mut fps) = (st.width, st.height, st.fps);
        row(ui, tr!("Size"), |ui| {
            let a = ui.add(egui::DragValue::new(&mut w).suffix(" px").range(1..=8192)).named(tr!("Stage width"));
            let b = ui.add(egui::DragValue::new(&mut h).suffix(" px").range(1..=8192)).named(tr!("Stage height"));
            if a.changed() || b.changed() {
                live(app, tr_noop!("Stage size"), "doc.set_stage", json!({"width": w, "height": h}));
            }
        });
        row(ui, tr!("Frame rate"), |ui| {
            if ui.add(egui::DragValue::new(&mut fps).suffix(" fps").speed(0.1).range(1.0..=120.0).max_decimals(2)).named(tr!("Frame rate")).changed() {
                live(app, tr_noop!("Frame rate"), "doc.set_stage", json!({"fps": fps}));
            }
        });
        let mut bg = rgb(st.background);
        row(ui, tr!("Stage"), |ui| {
            let r = crate::colour::button(ui, &mut bg);
            if let Some(h) = crate::colour::hovered_swatch(ui.ctx(), &r) {
                app.preview_paint(PaintPreview::Stage(with_alpha(h, 1.0)));
            }
            if r.named(tr!("Stage colour")).changed() {
                live(app, tr_noop!("Stage colour"), "doc.set_stage", json!({"background": hex(bg)}));
            }
            ui.label(text(Type::Data, trn!("{n} frame", "{n} frames", app.s.frame_count())).color(T.text_faint));
        });
        // The document class, in documents that use scripts (kept, not run; ADR 0013).
        if crate::actions_panel::scripted(&app.s.doc) {
            let current = app.s.doc.document_class.clone();
            row_prose(ui, tr!("Class"), |ui| {
                if let Some(v) = crate::actions_panel::class_field(ui, "prop_docclass", &current, tr!("Document class"), tr!("The class scripts run the main timeline as (the document class). Kept with the document; scripts don't run yet")) {
                    app.run("script.set_class", json!({"class": v}));
                }
            });
        }
    }
}

fn frame_props(app: &mut App, ui: &mut egui::Ui, layer: &anicraft_engine::doc::Layer, frame: u32) {
    if layer.kind == anicraft_engine::doc::LayerKind::Folder {
        let tl = app.s.timeline();
        let n = tl.layers.iter().position(|l| l.id == layer.id).map_or(0, |i| tl.group_range(i).len().saturating_sub(1));
        ui.label(text(Type::Label, trn!("Folder · {n} layer", "Folder · {n} layers", n)));
        ui.label(text(Type::Caption, tr!("Folders hold layers, not frames. Hiding or locking the folder hides or locks everything in it; move layers in under it with Up and Down.")));
        return;
    }
    // Layer depth matters once the scene has a camera (ADR 0082): deeper layers move and zoom
    // less, and draw behind nearer ones.
    if crate::layer_depth::has_depth(layer.kind) && app.s.timeline().camera_layer().is_some() && app.s.editing.is_empty() {
        crate::layer_depth::depth_row(app, ui, layer, frame);
    }
    {
        match layer.keyframe_at(frame) {
            Some(k) => {
                let n = evaluate_layer_elements(layer, frame).map_or(0, |(_, e)| e.len());
                // One sentence per count: the frames, then the elements, each with its plural.
                let frames = trn!("{n} frame", "{n} frames", k.duration);
                let elements = trn!("{n} element", "{n} elements", n);
                ui.label(text(Type::Label, tr!("Keyframe at {frame} · {frames} · {elements}", frame = k.start + 1, frames = frames, elements = elements)));
                if layer.kind == anicraft_engine::doc::LayerKind::Mask {
                    ui.label(text(Type::Caption, tr!("Mask layer: its fills reveal the masked layers below. Lock it to hide its outline.")));
                }
                let mut label = k.label.clone();
                row_prose(ui, tr!("Label"), |ui| {
                    if ui.add(egui::TextEdit::singleline(&mut label).desired_width(crate::theme::fit(ui, 150.0))).named(tr!("Frame label")).changed() {
                        live(app, tr_noop!("Frame label"), "timeline.set_label", json!({"label": label}));
                    }
                });
                sound_rows(app, ui, k.sound.clone());
                if layer.has_sounds() {
                    volume_row(app, ui, layer);
                }
                let key = app.keymap.primary("view.actions").map(crate::platform::shortcut_label).unwrap_or_default();
                row_prose(ui, tr!("Actions"), |ui| {
                    let what = k.script.as_ref().map_or_else(|| tr!("None").to_string(), |s| crate::i18n::t_dyn(&s.describe()).into_owned());
                    let short: String = what.chars().take(36).collect();
                    let short = if short.len() < what.len() { format!("{short}…") } else { short };
                    ui.label(text(Type::Body, short).color(if k.script.is_none() { T.text_faint } else { T.text })).on_hover_text(what);
                    if ui.small_button(tr!("Edit…")).on_hover_text(tr!("What runs when the playhead enters this keyframe ({key})", key = key)).clicked() {
                        app.actions.symbol = None;
                        crate::actions_panel::open(app, crate::actions_panel::Tab::Frame);
                    }
                });
                if let Some(m) = &k.motion {
                    // A motion tween: what is keyed, and the way to its curves.
                    row_prose(ui, tr!("Tween"), |ui| {
                        ui.label(text(Type::Body, tr!("Motion")));
                    });
                    let keyed: Vec<&str> = m.tracks.iter().map(|t| crate::i18n::t(t.property.label())).collect();
                    let n = m.key_frames().len();
                    ui.label(text(Type::Caption, if keyed.is_empty() { tr!("No property keyframes yet: move or change the object at a later frame to add some.").to_string() } else { trn!("{properties} · {n} key frame", "{properties} · {n} key frames", n, properties = keyed.join(", ")) }));
                    // The motion path (ADR 0030): bent on the stage, straightened here.
                    let segments = m.path.as_ref().map(|p| p.cmds.len().saturating_sub(1));
                    row_prose(ui, tr!("Path"), |ui| {
                        let what = match segments {
                            Some(n) => trn!("Curved · {n} segment", "Curved · {n} segments", n),
                            None => tr!("Straight").to_string(),
                        };
                        let how = tr!(
                            "Select the object to see its path on the stage. Drag the path to bend it and its ends to move them; {drag} the path or the object to move the whole path. With the Subselection tool (A), drag points and handles, double-click the path to add a point (or Alt-click it with the Pen), Delete removes points, and right-click makes them smooth or corners.",
                            drag = crate::platform::shortcut_label("Ctrl+Drag")
                        );
                        ui.label(text(Type::Body, what)).on_hover_text(how);
                        if segments.is_some() && ui.small_button(tr!("Straighten")).on_hover_text(tr!("Back to the straight path the X and Y curves trace")).named(tr!("Straighten motion path")).clicked() {
                            app.run("motion.clear_path", json!({}));
                        }
                    });
                    // Where the path starts; changing it moves the whole path (ADR 0038).
                    let base = m.target_index(&k.elements).and_then(|i| k.elements.get(i)).map(|e| anicraft_engine::doc::Props::of(e));
                    let start = m.path.clone().or_else(|| base.and_then(|b| m.path_from_tracks(&b))).and_then(|p| anicraft_engine::doc::motion::path_ends(&p)).map(|(a, _)| a);
                    if let Some(a) = start {
                        let (mut x, mut y) = (a.x, a.y);
                        row(ui, tr!("Path start"), |ui| {
                            let hint = tr!("Where the motion starts. Changing it moves the whole path, and the object with it; the timing stays.");
                            let rx = ui.add(egui::DragValue::new(&mut x).prefix("X ").speed(1.0).max_decimals(1)).named(tr!("Motion path start X")).on_hover_text(hint);
                            let ry = ui.add(egui::DragValue::new(&mut y).prefix("Y ").speed(1.0).max_decimals(1)).named(tr!("Motion path start Y")).on_hover_text(hint);
                            if rx.changed() || ry.changed() {
                                live(app, tr_noop!("Move Motion Path"), "motion.move_path", json!({"dx": x - a.x, "dy": y - a.y}));
                            }
                        });
                    }
                    // Points pinned to frames (ADR 0049), and the keyboard route to pinning at the
                    // playhead.
                    let pins = base.map(|b| m.pinned_anchors(&b)).unwrap_or_default();
                    if let (Some(&first), Some(&last)) = (pins.first(), pins.last()) {
                        let offset = frame.saturating_sub(k.start);
                        let n = pins.len().saturating_sub(2);
                        row_prose(ui, tr!("Pinned"), |ui| {
                            let how = tr!("Points of the motion path pinned to frames: the object passes each one exactly then, and the X and Y keyframes there are its place. The ends are always pinned. Moving the object on the stage at a frame pins a point there; with the Subselection tool (A), right-click a point to pin or unpin it.");
                            ui.label(text(Type::Body, trn!("{n} point", "{n} points", n))).on_hover_text(how);
                            match pins.iter().find(|q| q.frame == offset) {
                                Some(&q) if q != first && q != last => {
                                    let tip = tr!("Point {anchor} shapes the path only again; the X and Y keyframes of frame {frame} go", anchor = q.anchor, frame = frame + 1);
                                    if ui.add(egui::Button::new(tr!("Unpin")).min_size(vec2(0.0, TARGET))).on_hover_text(tip).named(tr!("Unpin the motion path point at this frame")).clicked() {
                                        app.run("motion.unpin_point", json!({"frame": frame}));
                                    }
                                }
                                Some(_) => {}
                                None if first.frame < offset && offset < last.frame => {
                                    let tip = tr!("Add a point where the object is on frame {frame}, pinned to it: nothing moves now, and the object passes the point then however the path is edited", frame = frame + 1);
                                    if ui.add(egui::Button::new(tr!("Pin Here")).min_size(vec2(0.0, TARGET))).on_hover_text(tip).named(tr!("Pin the motion path at this frame")).clicked() {
                                        app.run("motion.pin_point", json!({"frame": frame}));
                                    }
                                }
                                None => {}
                            }
                        });
                    }
                    let mut orient = m.orient;
                    if crate::theme::checkbox(ui, &mut orient, tr!("Orient to path")).on_hover_text(tr!("Turn the object as its motion path turns")).named(tr!("Orient to path")).changed() {
                        app.run("motion.orient", json!({"orient": orient}));
                    }
                    // Keep area (ADR 0115): squash and stretch that doesn't grow.
                    let mut keep = m.keep_area;
                    if crate::theme::checkbox(ui, &mut keep, tr!("Keep area")).on_hover_text(tr!("Squash and stretch without growing: scale goes geometrically between keys, and a scale axis without keys follows the other so the area stays")).named(tr!("Keep area")).changed() {
                        app.run("timeline.set_keep_area", json!({"keep_area": keep}));
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr!("Motion Editor")).on_hover_text(tr!("Edit the property curves and eases")).clicked() {
                            app.show_panel(crate::dock::Panel::MotionEditor);
                        }
                        if ui.button(tr!("Remove Tween")).on_hover_text(tr!("The object stays as it is on the span's first frame")).clicked() {
                            app.run("timeline.remove_tween", json!({}));
                        }
                    });
                    return;
                }
                match k.tween.clone() {
                    Some(t) => {
                        row_prose(ui, tr!("Ease"), |ui| {
                            match crate::ease_editor::picker(app, ui, "prop_ease", &t.easing, 150.0, tr!("Easing")) {
                                Some(crate::ease_editor::Picked::Ease(e)) => {
                                    app.run("timeline.set_easing", json!({"easing": e}));
                                }
                                Some(crate::ease_editor::Picked::Edit) => crate::ease_editor::open_here(app),
                                None => {}
                            }
                            if crate::timeline::icon_button(ui, tr!("Edit Ease…"), None, Icon::Pencil).clicked() {
                                crate::ease_editor::open_here(app);
                            }
                        });
                        // Classic Ease: its strength, as Animate's Ease field.
                        if let anicraft_engine::doc::Easing::Classic(s) = t.easing {
                            let mut v = s;
                            row(ui, tr!("Strength"), |ui| {
                                if ui.add(egui::Slider::new(&mut v, -100.0..=100.0).step_by(1.0)).named(tr!("Classic ease strength")).changed() {
                                    live(app, tr_noop!("Ease"), "timeline.set_easing", json!({"easing": {"classic": v}}));
                                }
                            });
                        }
                        // Property groups eased their own way (ADR 0081), named.
                        if !t.groups.is_empty() {
                            let groups: Vec<String> = t.groups.iter().map(|(g, e)| format!("{} {}", crate::i18n::t(g.label()), crate::ease_editor::label(&app.s.doc, e))).collect();
                            ui.label(text(Type::Caption, tr!("Eased separately: {groups}", groups = groups.join(", "))));
                        }
                        let shape = t.kind == anicraft_engine::doc::TweenKind::Shape;
                        row_prose(ui, tr!("Kind"), |ui| {
                            egui::ComboBox::from_id_salt("prop_kind").width(crate::theme::fit(ui, 150.0)).selected_text(if shape { tr!("Shape") } else { tr!("Classic") }).show_ui(ui, |ui| {
                                if ui.selectable_label(!shape, tr!("Classic")).clicked() && shape {
                                    app.run("timeline.create_tween", json!({}));
                                }
                                if ui.selectable_label(shape, tr!("Shape")).on_hover_text(tr!("Morphs one shape into another")).clicked() && !shape {
                                    app.run("timeline.create_shape_tween", json!({}));
                                }
                            })
                            .response
                            .set_name(tr!("Tween kind"));
                        });
                        // On a layer a motion guide steers: turn with the path.
                        let guided = layer.parent.is_some_and(|p| app.s.timeline().layer(p).is_some_and(|g| g.kind == anicraft_engine::doc::LayerKind::Guide));
                        if guided {
                            let mut orient = t.orient;
                            if crate::theme::checkbox(ui, &mut orient, tr!("Orient to path")).on_hover_text(tr!("Turn with the motion guide as it bends")).changed() {
                                app.run("timeline.set_orient", json!({"orient": orient}));
                            }
                        }
                        // Keep area (ADR 0115): squash and stretch that doesn't grow.
                        let mut keep = t.keep_area;
                        if crate::theme::checkbox(ui, &mut keep, tr!("Keep area")).on_hover_text(tr!("Squash and stretch without growing: scale goes geometrically between keys, so keys of one area keep it on every frame")).named(tr!("Keep area")).changed() {
                            app.run("timeline.set_keep_area", json!({"keep_area": keep}));
                        }
                        crate::ease_editor::preview(app, ui, &t.easing);
                    }
                    None => {
                        ui.horizontal_wrapped(|ui| {
                            if ui.button(tr!("Create Motion Tween")).on_hover_text(tr!("Animate this span's object property by property")).clicked() {
                                app.invoke("timeline.create_motion_tween");
                            }
                            if ui.button(tr!("Create Classic Tween")).clicked() {
                                app.run("timeline.create_tween", json!({}));
                            }
                            if ui.button(tr!("Create Shape Tween")).on_hover_text(tr!("Morph this keyframe's shapes into the next keyframe's")).clicked() {
                                app.run("timeline.create_shape_tween", json!({}));
                            }
                        });
                    }
                }
            }
            None => {
                ui.label(text(Type::Caption, tr!("Empty frame — press F7 for a blank keyframe")));
            }
        }
    }
}

/// A layer with sounds: their volume, and Mute (ADR 0039).
fn volume_row(app: &mut App, ui: &mut egui::Ui, layer: &anicraft_engine::doc::Layer) {
    let (mut pct, mut muted) = (f64::from(layer.volume) * 100.0, layer.muted);
    let id = layer.id.0;
    row_prose(ui, tr!("Volume"), |ui| {
        let r = with_type(ui, Type::Data, |ui| ui.add_enabled(!muted, egui::DragValue::new(&mut pct).range(0.0..=100.0).speed(0.5).max_decimals(0).suffix(" %")));
        if r.named(tr!("Layer volume")).on_hover_text(tr!("The volume of this layer's sounds, and of the sounds in the symbols on it")).changed() {
            live(app, tr_noop!("Layer Volume"), "layer.set_volume", json!({"layer": id, "volume": (pct / 100.0).clamp(0.0, 1.0)}));
        }
        if crate::theme::checkbox(ui, &mut muted, tr!("Mute")).on_hover_text(tr!("Silence this layer's sounds while you work and in every export")).named(tr!("Mute layer")).changed() {
            app.run("layer.set_volume", json!({"layer": id, "muted": muted}));
        }
    });
}

/// The keyframe's sound, as Animate's Sound section: which sound (or none), its sync, whether
/// it repeats a number of times or loops, and its effect.
fn sound_rows(app: &mut App, ui: &mut egui::Ui, current: Option<anicraft_engine::doc::FrameSound>) {
    use anicraft_engine::doc::{SoundEffect, SoundSync};
    let sounds: Vec<(u64, String)> = app.s.doc.sounds.iter().map(|x| (x.id.0, x.name.clone())).collect();
    if sounds.is_empty() && current.is_none() {
        return;
    }
    let name = current.as_ref().and_then(|f| app.s.doc.sound(f.sound)).map_or_else(|| tr!("None").to_string(), |x| x.name.clone());
    row_prose(ui, tr!("Sound"), |ui| {
        egui::ComboBox::from_id_salt("prop_sound").width(crate::theme::fit(ui, 150.0)).selected_text(name).show_ui(ui, |ui| {
            if ui.selectable_label(current.is_none(), tr!("None")).clicked() && current.is_some() {
                app.run("sound.remove", json!({}));
            }
            for (id, n) in &sounds {
                if ui.selectable_label(current.as_ref().is_some_and(|f| f.sound.0 == *id), n.as_str()).clicked() {
                    app.run("sound.set", json!({"sound": id}));
                }
            }
        })
        .response
        .set_name(tr!("Sound"));
    });
    let Some(f) = current else { return };
    row_prose(ui, tr!("Sync"), |ui| {
        egui::ComboBox::from_id_salt("prop_sync").width(crate::theme::fit(ui, 150.0)).selected_text(crate::i18n::t(f.sync.label())).show_ui(ui, |ui| {
            for m in SoundSync::ALL {
                if ui.selectable_label(f.sync == m, crate::i18n::t(m.label())).on_hover_text(crate::i18n::t(m.hint())).clicked() {
                    app.run("sound.set", json!({"sync": m.key()}));
                }
            }
        })
        .response
        .set_name(tr!("Sound sync"));
    });
    if f.sync == SoundSync::Stop {
        return;
    }
    row_prose(ui, tr!("Repeat"), |ui| {
        egui::ComboBox::from_id_salt("prop_repeat").width(crate::theme::fit(ui, 90.0)).selected_text(if f.looping { tr!("Loop") } else { tr!("Repeat") }).show_ui(ui, |ui| {
            if ui.selectable_label(!f.looping, tr!("Repeat")).clicked() && f.looping {
                app.run("sound.set", json!({"loop": false}));
            }
            if ui.selectable_label(f.looping, tr!("Loop")).on_hover_text(tr!("Plays again and again: to the end of the movie (event) or of this span (stream)")).clicked() && !f.looping {
                app.run("sound.set", json!({"loop": true}));
            }
        })
        .response
        .set_name(tr!("Repeat or loop"));
        if !f.looping {
            let mut n = f.repeat;
            let r = with_type(ui, Type::Data, |ui| ui.add(egui::DragValue::new(&mut n).range(1..=anicraft_engine::doc::sound::MAX_REPEAT).suffix(" ×")));
            if r.named(tr!("Times it plays")).on_hover_text(tr!("Times it plays in a row")).changed() {
                live(app, tr_noop!("Sound repeat"), "sound.set", json!({"repeat": n}));
            }
        }
    });
    // The effect, as Animate's Effect menu, with the envelope editor beside it (ADR 0039).
    row_prose(ui, tr!("Effect"), |ui| {
        egui::ComboBox::from_id_salt("prop_effect").width(crate::theme::fit(ui, 150.0)).selected_text(crate::i18n::t(f.effect.label())).show_ui(ui, |ui| {
            for e in SoundEffect::PRESETS {
                if ui.selectable_label(f.effect == e, crate::i18n::t(e.label())).on_hover_text(crate::i18n::t(e.hint())).clicked() && f.effect != e {
                    app.run("sound.set", json!({"effect": e.key()}));
                }
            }
            let custom = matches!(f.effect, SoundEffect::Custom(_));
            if ui.selectable_label(custom, tr!("Custom")).on_hover_text(crate::i18n::t(SoundEffect::Custom(Vec::new()).hint())).clicked() {
                if !custom {
                    app.run("sound.set", json!({"effect": "custom"}));
                }
                crate::envelope::open(app);
            }
        })
        .response
        .set_name(tr!("Sound effect"));
        if ui.small_button(tr!("Edit…")).on_hover_text(tr!("Edit Envelope: the volume of each channel over the sound's time, and its in and out points")).named(tr!("Edit sound envelope")).clicked() {
            crate::envelope::open(app);
        }
    });
    // The part of the sound it plays (ADR 0140), and Split Audio at the playhead.
    row_prose(ui, tr!("Plays"), |ui| {
        let part = app.s.doc.sound(f.sound).map(|x| (f.window(x.frames), f64::from(x.rate.max(1)), x.frames));
        let shown = match part {
            Some(((first, len), rate, total)) if (first, len) != (0, total) => tr!("{from} s to {to} s", from = format!("{:.2}", first as f64 / rate), to = format!("{:.2}", (first + len) as f64 / rate)),
            _ => tr!("All of it").to_string(),
        };
        ui.label(text(Type::Body, shown)).on_hover_text(tr!("The sound's in and out points: set them in Edit Envelope"));
        let can = crate::menus::enabled(app, "sound.split");
        let tip = if can { tr!("Cut the sound at the playhead into two keyframes, each with its own sound settings") } else { tr!("Put the playhead inside a Stream sound, after its first frame") };
        if ui.add_enabled(can, egui::Button::new(tr!("Split Audio")).small()).on_hover_text(tip).on_disabled_hover_text(tip).clicked() {
            app.run("sound.split", json!({}));
        }
    });
    // What the sound can drive (ADR 0114): an object's property by its loudness, or a mouth.
    row_prose(ui, tr!("Animate"), |ui| {
        if ui.small_button(tr!("To Keyframes…")).on_hover_text(tr!("Convert Audio to Keyframes: the sound's loudness keys an object's scale, alpha, position, rotation or first frame")).named(tr!("Convert audio to keyframes")).clicked() {
            crate::audio_keys::open(app, crate::audio_keys::Kind::Keys);
        }
        if ui.small_button(tr!("Lip Sync…")).on_hover_text(tr!("Auto Lip-Sync: the speech picks the frames of a graphic symbol of mouth poses")).named(tr!("Auto lip-sync")).clicked() {
            crate::audio_keys::open(app, crate::audio_keys::Kind::Lips);
        }
    });
    if let Some(x) = app.s.doc.sound(f.sound) {
        let (seconds, khz, format) = (format!("{:.2}", x.seconds()), format!("{:.1}", f64::from(x.rate) / 1000.0), crate::i18n::t(x.format.label()));
        let line = if x.channels == 2 { tr!("{seconds} s · {khz} kHz stereo · {format}", seconds = seconds, khz = khz, format = format) } else { tr!("{seconds} s · {khz} kHz mono · {format}", seconds = seconds, khz = khz, format = format) };
        ui.label(text(Type::Data, line).color(T.text_faint));
    }
}

/// Tools that only ever draw or paint a line, in the stroke colour: Properties shows no fill
/// for them, nor a stroke on/off (#252).
pub(crate) fn stroke_only(tool: Tool) -> bool {
    matches!(tool, Tool::InkBottle | Tool::PaintBrush | Tool::Pencil | Tool::Line)
}

/// The fill swatch of a tool's options, and the one edit path every Fill row shares (ADR 0074):
/// a solid colour or None is written into `st` here; a type, stops or bitmap comes back for
/// `colour_panel::apply_set`, which the caller runs once `st` is in the app's style. `fills`: the
/// tool always fills (the Paint Bucket and the Brush), so the swatch shows its paint whatever
/// `use_fill` says and None is not theirs to choose.
pub(crate) fn fill_swatch(ui: &mut egui::Ui, st: &mut anicraft_engine::ToolStyle, bitmaps: &[(u64, String)], fills: bool) -> Option<crate::colour_panel::FillEdit> {
    // What new shapes, the Paint Bucket and the Brush pour, in the one colour picker with the
    // fill's type.
    let paint = st.fill_paint();
    let shown = (st.use_fill || fills).then_some(&paint);
    let (r, edit) = crate::colour_panel::swatch(ui, shown, bitmaps);
    let r = r.named(tr!("Fill colour")).on_hover_text(tr!("Fill: click for its colour and how clear it is, or a gradient or bitmap fill"));
    // The colour well has no text of its own: its value says what it holds, No fill included.
    let value = fill_value(shown);
    ui.ctx().accesskit_node_builder(r.id, |node| node.set_value(value.as_str()));
    a11y::focus_ring(ui, &r);
    let set = settle_fill_edit(st, edit, fills);
    if let Some(what) = fill_kind_label(st.fill_paint.as_ref()) {
        ui.label(text(Type::Caption, what))
            .on_hover_text(tr!("Set in the colour picker or picked with the Eyedropper. Choose Solid in the picker to fill with a colour again."));
    }
    set
}

/// What the fill swatch holds, for assistive technology: No fill, or the kind of paint it shows.
fn fill_value(paint: Option<&Paint>) -> String {
    match paint {
        None => tr!("No fill").to_string(),
        Some(Paint::Solid(c)) => tr!("Solid colour {hex}", hex = c.to_hex_alpha()),
        Some(Paint::Linear { .. }) => tr!("Linear gradient").to_string(),
        Some(Paint::Radial { .. }) => tr!("Radial gradient").to_string(),
        Some(Paint::Bitmap { .. }) => tr!("Bitmap fill").to_string(),
    }
}

/// Applies a Fill row's edit to `st`: a solid colour or None is written here, and a type, stops
/// or bitmap is returned for `colour_panel::apply_set`. None (true) keeps the paint, so the Fill
/// checkbox restores it. A solid picked from None (false) replaces a kept gradient or bitmap with
/// the colour the swatch held; it does not bring the gradient back.
fn settle_fill_edit(
    st: &mut anicraft_engine::ToolStyle,
    edit: Option<crate::colour_panel::FillEdit>,
    fills: bool,
) -> Option<crate::colour_panel::FillEdit> {
    match edit {
        Some(crate::colour_panel::FillEdit::Solid(p)) => {
            st.set_fill_color(Rgba::new(f32::from(p[0]) / 255.0, f32::from(p[1]) / 255.0, f32::from(p[2]) / 255.0, f32::from(p[3]) / 255.0));
            st.use_fill = true;
            None
        }
        Some(crate::colour_panel::FillEdit::None(n)) => {
            if !n {
                let held = st.fill;
                st.set_fill_color(held);
            }
            st.use_fill = !n || fills;
            None
        }
        other => other,
    }
}

fn tool_props(app: &mut App, ui: &mut egui::Ui) {
    if app.tool == Tool::Eraser {
        eraser_props(app, ui);
        return;
    }
    if app.tool == Tool::Lasso {
        crate::lasso::props(app, ui);
        return;
    }
    if app.tool == Tool::Text {
        // What new text gets (the last style used).
        let mut st = app.s.text_style.clone();
        if text_style_rows(app, ui, &mut st, None, None).is_some() {
            app.s.text_style = st;
        }
        return;
    }
    let mut st = app.s.style.clone();
    // Each tool shows only what it uses: the bucket and the brush always fill; the ink bottle,
    // the Pencil and the Line tool always stroke and never fill (#252).
    // The Paint Brush (ADR 0068) draws in the stroke colour at its own size and profile.
    let (fills, ink) = (matches!(app.tool, Tool::PaintBucket | Tool::Brush), stroke_only(app.tool));
    let brush_line = app.tool == Tool::PaintBrush;
    if !ink {
        let bitmaps = crate::colour_panel::bitmaps(app);
        let mut set = None;
        row(ui, tr!("Fill"), |ui| {
            set = fill_swatch(ui, &mut st, &bitmaps, fills);
            if !fills {
                crate::theme::checkbox(ui, &mut st.use_fill, "").named(tr!("Fill")).on_hover_text(tr!("Fill on/off"));
            }
        });
        // A type, stops or bitmap: the swatch through the command (the rest of the options go
        // on from what it set).
        if let Some(edit) = set {
            app.s.style = st;
            crate::colour_panel::apply_set(app, &edit, false);
            st = app.s.style.clone();
        }
    }
    if !fills {
        row(ui, tr!("Stroke"), |ui| {
            let mut c = rgba(st.stroke);
            if crate::colour::button_alpha(ui, &mut c).named(tr!("Stroke colour")).on_hover_text(tr!("Stroke colour: click to pick the colour and how clear it is")).changed() {
                st.stroke = Rgba::new(f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0, f32::from(c[3]) / 255.0);
            }
            if !ink {
                crate::theme::checkbox(ui, &mut st.use_stroke, "").named(tr!("Stroke")).on_hover_text(tr!("Stroke on/off"));
            }
            if !brush_line {
                ui.add(egui::DragValue::new(&mut st.stroke_width).suffix(" px").speed(0.1).range(0.0..=100.0).max_decimals(1)).set_name(tr!("Stroke width"));
            }
        });
    }
    if !fills && !brush_line {
        // The width profile new strokes get.
        let current = st.profile();
        if let Some(pick) = profile_picker(ui, ProfileRow::Tool, current.as_ref(), false) {
            st.set_profile(pick);
        }
        // And their style, caps and joins (with the params the commands take).
        if let Some(edit) = line_style_rows(ui, ProfileRow::Tool, &st.line, false)
            && let Ok(Some(line)) = anicraft_engine::params::opt_stroke_style(&edit.params, &st.line, st.stroke_width)
        {
            st.line = line;
        }
    }
    // Lock Fill (ADR 0074): a gradient or bitmap runs on across shapes instead of being fitted
    // to each one. The Eyedropper turns it on for what it picks, as in Animate.
    if matches!(app.tool, Tool::PaintBucket | Tool::Brush) {
        row_prose(ui, tr!("Lock fill"), |ui| {
            crate::theme::checkbox(ui, &mut st.lock_fill, "").named(tr!("Lock fill")).on_hover_text(tr!("On: a gradient or bitmap is poured where it lies on the stage, so it runs on across shapes. Off: each shape gets it fitted to its own bounds."));
        });
    }
    // Merge drawing (ADR 0031) or drawing objects, for the tools that draw shapes.
    if matches!(app.tool, Tool::Rect | Tool::Oval | Tool::Star | Tool::Line | Tool::Pen | Tool::Pencil | Tool::Brush | Tool::PaintBrush) {
        let key = anicraft_engine::find_command("draw.object_drawing").and_then(|c| c.shortcut).map(crate::platform::shortcut_label).unwrap_or_default();
        row_prose(ui, tr!("Drawing"), |ui| {
            crate::theme::checkbox(ui, &mut st.object_drawing, tr!("Object drawing"))
                .on_hover_text(tr!("On: each shape is an object of its own. Off: shapes cut and merge with the shapes they touch ({key})", key = key));
        });
    }
    app.s.style = st;
    match app.tool {
        Tool::Rect => row(ui, tr!("Corners"), |ui| {
            ui.add(egui::DragValue::new(&mut app.rect_radius).suffix(" px").range(0.0..=500.0)).set_name(tr!("Corner radius"));
        }),
        Tool::Star => polystar_props(app, ui),
        Tool::RectPrimitive | Tool::OvalPrimitive => crate::primitives::tool_rows(app, ui),
        Tool::PaintBucket => row_prose(ui, tr!("Gap size"), |ui| {
            egui::ComboBox::from_id_salt("bucket_gap").width(crate::theme::fit(ui, 170.0)).selected_text(crate::i18n::t(app.bucket_gap.label())).show_ui(ui, |ui| {
                for g in crate::app::GapSize::ALL {
                    ui.selectable_value(&mut app.bucket_gap, g, crate::i18n::t(g.label()));
                }
            })
            .response
            .set_name(tr!("Gap size"));
        }),
        Tool::Pencil => row(ui, tr!("Mode"), |ui| {
            use crate::pathtools::PencilMode;
            for m in [PencilMode::Smooth, PencilMode::Straighten, PencilMode::Ink] {
                ui.selectable_value(&mut app.pencil_mode, m, crate::i18n::t(m.label())).on_hover_text(crate::i18n::t(m.hint()));
            }
        }),
        Tool::Brush | Tool::PaintBrush => brush_props(app, ui),
        _ => {}
    }
}

/// PolyStar's Tool Settings (ADR 0080), inline as the other tools' options: the style, the number
/// of sides (or points) and, for a star, its point size.
fn polystar_props(app: &mut App, ui: &mut egui::Ui) {
    let o = &mut app.polystar;
    // "Shape", not Animate's "Style": the line style's row above is Style.
    row_prose(ui, tr!("Shape"), |ui| {
        ui.selectable_value(&mut o.star, false, tr!("Polygon")).on_hover_text(tr!("Draws a regular polygon."));
        ui.selectable_value(&mut o.star, true, tr!("Star")).on_hover_text(tr!("Draws a star."));
    });
    row(ui, if o.star { tr!("Points") } else { tr!("Sides") }, |ui| {
        ui.add(egui::DragValue::new(&mut o.sides).range(3..=32)).set_name(if o.star { tr!("Number of points") } else { tr!("Number of sides") });
    });
    if o.star {
        row(ui, tr!("Point size"), |ui| {
            ui.add(egui::DragValue::new(&mut o.point_size).range(0.0..=1.0).speed(0.01).fixed_decimals(2))
                .on_hover_text(tr!("How deep the points are: near 0 they are thin spikes, at 1 the star is the polygon through its tips."))
                .set_name(tr!("Star point size"));
        });
    }
}

/// The Eraser's options (ADR 0034): the Faucet, matching the Brush's tip, size, shape and erase
/// mode.
fn eraser_props(app: &mut App, ui: &mut egui::Ui) {
    use crate::brushtool::{SIZE_MAX, SIZE_MIN};
    use anicraft_engine::cmds_erase::EraseMode;
    use anicraft_engine::geom::brush::TipShape;
    let keys = [app.keymap.primary("view.brush_smaller"), app.keymap.primary("view.brush_larger")].into_iter().flatten().map(crate::platform::shortcut_label).collect::<Vec<_>>().join(" / ");
    row_prose(ui, tr!("Faucet"), |ui| {
        crate::theme::checkbox(ui, &mut app.eraser.faucet, tr!("Delete whole fills and lines")).on_hover_text(tr!("On: a click deletes the whole fill or line under it. Off: drag to erase"));
    });
    ui.add_enabled_ui(!app.eraser.faucet, |ui| {
        row_prose(ui, tr!("Tip"), |ui| {
            crate::theme::checkbox(ui, &mut app.eraser.match_brush, tr!("Match Brush tip"))
                .on_hover_text(tr!("Erase with the Brush tool's size, shape, angle and roundness; changing the size with either tool changes both"));
        });
        let (size, shape) = if app.eraser.match_brush { (&mut app.brush.size, &mut app.brush.shape) } else { (&mut app.eraser.size, &mut app.eraser.shape) };
        row(ui, tr!("Size"), |ui| {
            let r = ui.add(egui::DragValue::new(size).suffix(" px").speed(0.25).range(SIZE_MIN..=SIZE_MAX).max_decimals(1)).named(tr!("Eraser size"));
            if !keys.is_empty() {
                r.on_hover_text(tr!("Eraser size ({keys})", keys = keys));
            }
        });
        row(ui, tr!("Shape"), |ui| {
            for (s, label, hint) in [(TipShape::Round, tr!("Round"), tr!("A round eraser")), (TipShape::Square, tr!("Square"), tr!("A square eraser"))] {
                ui.selectable_value(shape, s, label).on_hover_text(hint);
            }
        });
        row_prose(ui, tr!("Mode"), |ui| {
            egui::ComboBox::from_id_salt("erase_mode").width(crate::theme::fit(ui, 170.0)).selected_text(crate::i18n::t(app.eraser.mode.label())).show_ui(ui, |ui| {
                for m in EraseMode::ALL {
                    ui.selectable_value(&mut app.eraser.mode, m, crate::i18n::t(m.label())).on_hover_text(crate::i18n::t(m.hint()));
                }
            })
            .response
            .set_name(tr!("Erase mode"));
        });
    });
    row_prose(ui, tr!("Stage"), |ui| {
        if ui.button(tr!("Erase Everything…")).on_hover_text(tr!("Clears every visible, unlocked layer at this frame, as double-clicking the Eraser tool does. You can undo it")).clicked() {
            crate::erasertool::erase_everything(app);
        }
    });
}

/// The Brush's and the Paint Brush's options (ADR 0033, 0068): the brush, its tip, pressure
/// and shaping. The tip's shape and the paint mode are the Brush's only (the Paint Brush draws
/// a round line).
fn brush_props(app: &mut App, ui: &mut egui::Ui) {
    crate::brush_panel::props(app, ui, |ui, l, f| row(ui, l, |ui| f(ui)), |ui, l, f| row_prose(ui, l, |ui| f(ui)));
    let paint_brush = app.tool == Tool::PaintBrush;
    use crate::brushtool::{SIZE_MAX, SIZE_MIN};
    use anicraft_engine::cmds_brush::PaintMode;
    use anicraft_engine::geom::brush::TipShape;
    let keys = [app.keymap.primary("view.brush_smaller"), app.keymap.primary("view.brush_larger")].into_iter().flatten().map(crate::platform::shortcut_label).collect::<Vec<_>>().join(" / ");
    let b = crate::brushtool::options_mut(app);
    row(ui, tr!("Size"), |ui| {
        let r = ui.add(egui::DragValue::new(&mut b.size).suffix(" px").speed(0.25).range(SIZE_MIN..=SIZE_MAX).max_decimals(1)).named(tr!("Brush size"));
        if !keys.is_empty() {
            r.on_hover_text(tr!("Brush size ({keys})", keys = keys));
        }
    });
    if paint_brush {
        row(ui, tr!("Smoothing"), |ui| {
            ui.add(egui::DragValue::new(&mut b.smoothing).speed(0.5).range(0.0..=100.0).max_decimals(0)).named(tr!("Brush smoothing")).on_hover_text(tr!("How much the stroke is smoothed: 0 follows the hand closely"));
        });
        return;
    }
    row(ui, tr!("Shape"), |ui| {
        for (shape, label, hint) in [(TipShape::Round, tr!("Round"), tr!("A round or oval tip")), (TipShape::Square, tr!("Square"), tr!("A square or flat tip"))] {
            ui.selectable_value(&mut b.shape, shape, label).on_hover_text(hint);
        }
    });
    row(ui, tr!("Angle"), |ui| {
        ui.add(egui::DragValue::new(&mut b.angle).suffix("°").speed(1.0).range(0.0..=180.0).max_decimals(0)).named(tr!("Brush angle")).on_hover_text(tr!("Turns a flattened tip (clockwise)"));
    });
    row(ui, tr!("Roundness"), |ui| {
        ui.add(egui::DragValue::new(&mut b.roundness).suffix(" %").speed(0.5).range(5.0..=100.0).max_decimals(0)).named(tr!("Brush roundness")).on_hover_text(tr!("100 %: as wide as it is tall. Less flattens the tip, for calligraphic strokes"));
    });
    row(ui, tr!("Smoothing"), |ui| {
        ui.add(egui::DragValue::new(&mut b.smoothing).speed(0.5).range(0.0..=100.0).max_decimals(0)).named(tr!("Brush smoothing")).on_hover_text(tr!("How much the stroke is smoothed: 0 follows the hand closely"));
    });
    row_prose(ui, tr!("Mode"), |ui| {
        egui::ComboBox::from_id_salt("brush_mode").width(crate::theme::fit(ui, 170.0)).selected_text(crate::i18n::t(b.mode.label())).show_ui(ui, |ui| {
            for m in PaintMode::ALL {
                ui.selectable_value(&mut b.mode, m, crate::i18n::t(m.label())).on_hover_text(crate::i18n::t(m.hint()));
            }
        })
        .response
        .set_name(tr!("Paint mode"));
    });
}

/// A small picture of a width profile: the stroke's outline, left side up.
/// `name`: a clickable preview (in the profile menu) named for assistive technology; `None`:
/// a decoration beside the menu, not a control.
fn profile_preview(ui: &mut egui::Ui, profile: Option<&anicraft_engine::doc::WidthProfile>, size: egui::Vec2, color: Color32, name: Option<&str>) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(size, if name.is_some() { Sense::click() } else { Sense::hover() });
    if let Some(name) = name {
        crate::a11y::control(ui, &resp, egui::Role::Button, name, None);
    }
    let p = ui.painter();
    let n = 32;
    let half = r.height() * 0.5 / profile.map_or(1.0, |pr| pr.max_factor().max(1.0));
    let at = |i: usize| {
        let t = i as f32 / n as f32;
        let (l, rr) = profile.map_or((1.0, 1.0), |pr| pr.at(t));
        let x = r.left() + t * r.width();
        (pos2(x, r.center().y - l * half), pos2(x, r.center().y + rr * half))
    };
    // Each slice is a convex quad, so any profile (a pinch too) fills correctly.
    for i in 0..n {
        let ((a0, b0), (a1, b1)) = (at(i), at(i + 1));
        p.add(egui::Shape::convex_polygon(vec![a0, a1, b1, b0], color, Stroke::NONE));
    }
    resp
}

/// Which place a profile or line style menu is in (each needs its own popup).
#[derive(Clone, Copy, Debug, Hash)]
enum ProfileRow {
    Selection,
    Tool,
}

/// The Width row: a profile menu with a picture of each built-in. Returns the one picked.
fn profile_picker(ui: &mut egui::Ui, which: ProfileRow, current: Option<&anicraft_engine::doc::WidthProfile>, differs: bool) -> Option<anicraft_engine::doc::ProfilePreset> {
    use anicraft_engine::doc::ProfilePreset;
    let preset = match current {
        None => Some(ProfilePreset::Uniform),
        Some(p) => p.preset(),
    };
    let label = preset.map_or_else(|| trn!("Custom ({n} point)", "Custom ({n} points)", current.map_or(0, |p| p.points().len())), |p| crate::i18n::t(p.label()).to_string());
    let mut picked = None;
    row_prose(ui, tr!("Width"), |ui| {
        profile_preview(ui, current, vec2(44.0, 12.0), T.text_dim, None);
        let menu = ui.scope_id().with(which);
        egui::ComboBox::from_id_salt(menu).width(crate::theme::fit(ui, 150.0)).selected_text(label).show_ui(ui, |ui| {
            for pr in ProfilePreset::ALL {
                let on = preset == Some(pr);
                let r = ui.horizontal(|ui| {
                    let name = crate::i18n::t(pr.label());
                    let pic = profile_preview(ui, pr.profile().as_ref(), vec2(44.0, 12.0), if on { T.text } else { T.text_dim }, Some(name));
                    let lab = ui.selectable_label(on, name);
                    pic.clicked() || lab.clicked()
                });
                if r.inner && (!on || differs) {
                    picked = Some(pr);
                }
            }
        })
        .response
        .on_hover_text(tr!("How the stroke's width varies along it. Shape it by hand with the Width tool (U)."))
        .set_name(tr!("Stroke width profile"));
        mixed(ui, differs);
    });
    picked
}

/// A picture of a line style: solid, dashed or dotted, as the Style menu shows them.
fn line_preview(ui: &mut egui::Ui, kind: anicraft_engine::doc::DashKind, size: egui::Vec2, color: Color32) {
    use anicraft_engine::doc::DashKind;
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    let y = r.center().y;
    let line = Stroke::new(2.0, color);
    match kind {
        DashKind::Solid => {
            p.line_segment([pos2(r.left(), y), pos2(r.right(), y)], line);
        }
        DashKind::Dashed => {
            p.extend(egui::Shape::dashed_line(&[pos2(r.left(), y), pos2(r.right(), y)], line, 6.0, 3.0));
        }
        DashKind::Dotted => {
            let mut x = r.left() + 1.5;
            while x < r.right() {
                p.circle_filled(pos2(x, y), 1.5, color);
                x += 5.0;
            }
        }
    }
}

/// A change made in the line style rows: its undo label, the `stroke.set_style` params, and
/// whether it is a drag (coalesced into one undo step) rather than a pick.
struct LineEdit {
    label: &'static str,
    params: Value,
    drag: bool,
}

/// The rows under Stroke that shape the line, as in Animate's Properties: Style (solid, dashed,
/// dotted) with its lengths, Cap, Join and, for miter joins, the miter limit. `which` keeps each
/// place's menus apart. Returns the change, if any.
fn line_style_rows(ui: &mut egui::Ui, which: ProfileRow, st: &anicraft_engine::doc::StrokeStyle, differs: bool) -> Option<LineEdit> {
    use anicraft_engine::doc::{Cap, Dash, DashKind, Join};
    let mut edit = None;
    let kind = st.dash_kind();
    row_prose(ui, tr!("Style"), |ui| {
        line_preview(ui, kind, vec2(44.0, 12.0), T.text_dim);
        egui::ComboBox::from_id_salt((which, "line_style")).width(crate::theme::fit(ui, 110.0)).selected_text(crate::i18n::t(kind.label())).show_ui(ui, |ui| {
            for k in DashKind::ALL {
                let on = k == kind;
                let r = ui.horizontal(|ui| {
                    line_preview(ui, k, vec2(44.0, 12.0), if on { T.text } else { T.text_dim });
                    ui.selectable_label(on, crate::i18n::t(k.label())).clicked()
                });
                if r.inner && !on {
                    edit = Some(LineEdit { label: tr_noop!("Stroke style"), params: json!({"style": k.key()}), drag: false });
                }
            }
        })
        .response
        .on_hover_text(tr!("Solid, dashed or dotted"))
        .set_name(tr!("Stroke style"));
        mixed(ui, differs);
    });
    // The small dash editor: the first dash and gap (an imported pattern keeps the rest).
    match &st.dash {
        Some(Dash::Dashed { lengths, .. }) => {
            let mut v = lengths.to_vec();
            row(ui, tr!("Dash"), |ui| {
                let mut changed = false;
                for (i, name, hint) in [(0usize, tr!("Dash length"), tr!("Length of each dash")), (1, tr!("Gap length"), tr!("Length of each gap"))] {
                    if let Some(x) = v.get_mut(i) {
                        let r = ui.add(egui::DragValue::new(x).suffix(" px").speed(0.1).range(0.0..=1000.0).max_decimals(1)).named(name);
                        changed |= r.on_hover_text(hint).changed();
                    }
                }
                if lengths.len() > 2 {
                    ui.label(text(Type::Caption, trn!("+{n} more", "+{n} more", lengths.len() - 2))).on_hover_text(tr!("This pattern has more dashes and gaps than these two; they stay as they are"));
                }
                // Without any gap the line would be solid: that is the Style menu's job.
                if changed && v.iter().skip(1).step_by(2).sum::<f32>() > 0.0 {
                    edit = Some(LineEdit { label: tr_noop!("Dash length"), params: json!({"dash": v}), drag: true });
                }
            });
        }
        Some(Dash::Dotted { spacing }) => {
            let mut sp = *spacing;
            row(ui, tr!("Spacing"), |ui| {
                let r = ui.add(egui::DragValue::new(&mut sp).suffix(" px").speed(0.1).range(0.0..=1000.0).max_decimals(1)).named(tr!("Dot spacing"));
                if r.on_hover_text(tr!("Space between the dots")).changed() {
                    edit = Some(LineEdit { label: tr_noop!("Dot spacing"), params: json!({"dot_spacing": sp}), drag: true });
                }
            });
        }
        None => {}
    }
    row_prose(ui, tr!("Cap"), |ui| {
        egui::ComboBox::from_id_salt((which, "line_cap")).width(crate::theme::fit(ui, 110.0)).selected_text(crate::i18n::t(st.cap.label())).show_ui(ui, |ui| {
            for c in Cap::ALL {
                if ui.selectable_label(c == st.cap, crate::i18n::t(c.label())).clicked() && c != st.cap {
                    edit = Some(LineEdit { label: tr_noop!("Stroke cap"), params: json!({"cap": c.key()}), drag: false });
                }
            }
        })
        .response
        .on_hover_text(tr!("How open ends finish: flat at the end (None), rounded, or squared off past it"))
        .set_name(tr!("Stroke cap"));
        if kind == DashKind::Dotted {
            ui.label(text(Type::Caption, tr!("dots are round")));
        }
    });
    row_prose(ui, tr!("Join"), |ui| {
        egui::ComboBox::from_id_salt((which, "line_join")).width(crate::theme::fit(ui, 110.0)).selected_text(crate::i18n::t(st.join.label())).show_ui(ui, |ui| {
            for j in Join::ALL {
                if ui.selectable_label(j == st.join, crate::i18n::t(j.label())).clicked() && j != st.join {
                    edit = Some(LineEdit { label: tr_noop!("Stroke join"), params: json!({"join": j.key()}), drag: false });
                }
            }
        })
        .response
        .on_hover_text(tr!("How corners turn: sharp (Miter), rounded, or cut across (Bevel)"))
        .set_name(tr!("Stroke join"));
    });
    if st.join == Join::Miter {
        let mut m = st.miter_limit;
        row(ui, tr!("Miter"), |ui| {
            let r = ui.add(egui::DragValue::new(&mut m).speed(0.05).range(1.0..=100.0).max_decimals(1)).named(tr!("Miter limit"));
            if r.on_hover_text(tr!("Corners sharper than this are bevelled: how far a point may reach, in stroke widths")).changed() {
                edit = Some(LineEdit { label: tr_noop!("Miter limit"), params: json!({"miter": m}), drag: true });
            }
        });
    }
    edit
}

pub(crate) fn library(app: &mut App, ui: &mut egui::Ui) {
    // Where the panel is, for files dropped on it (ADR 0059).
    let r = ui.scope(|ui| crate::library::panel(app, ui)).response.rect;
    app.library.drop_zone.panel = Some(r);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_properties_order_and_selection_actions() {
        fn labels(app: &mut App) -> Vec<String> {
            nodes(app, 2400.0).into_iter().map(|(name, _, _)| name).collect()
        }
        // Each named control, its top edge and its role, on a panel `height` points high.
        fn nodes(app: &mut App, height: f32) -> Vec<(String, f64, egui::accesskit::Role)> {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(230.0, height))),
                ..Default::default()
            };
            let mut right = 0.0;
            let mut out = ctx.run_ui(raw, |ui| {
                right = ui.available_rect_before_wrap().right();
                properties(app, ui);
            });
            out.textures_delta.clear();
            // AccessKit updates are keyed by widget ID. Compare visual reading order.
            let nodes = out.platform_output.accesskit_update.unwrap().nodes;
            if let Some((_, swap)) = nodes.iter().find(|(_, node)| node.label() == Some("Swap Symbol")) {
                assert!((swap.bounds().unwrap().x1 - f64::from(right)).abs() <= 1.0);
                assert!(swap.supports_action(egui::accesskit::Action::Focus));
            }
            let mut controls: Vec<_> = nodes.into_iter()
                .filter_map(|(_, node)| Some((node.bounds()?, node.label().or(node.value())?.to_owned(), node.role())))
                .collect();
            controls.sort_by(|(a, _, _), (b, _, _)| a.y0.total_cmp(&b.y0).then(a.x0.total_cmp(&b.x0)));
            controls.into_iter().map(|(rect, name, role)| (name, rect.y0, role)).collect()
        }
        for raw_first in [false, true] {
            let ctx = egui::Context::default();
            let mut app = App::with_context(&ctx, Session::default(), Some("unused.png".into()));
            let raw = |app: &mut App| {
                app.run("draw.rect", json!({"x":300,"y":0,"w":20,"h":20,"object":false})).unwrap();
                app.s.selected_elements()[0].1.id
            };
            let first = raw_first.then(|| raw(&mut app));
            app.run("draw.rect", json!({"x":0,"y":0,"w":20,"h":20,"object":true})).unwrap();
            app.run("modify.convert_to_symbol", json!({"name":"Sprite"})).unwrap();
            let instance = app.s.selected_elements()[0].1.id;
            for kind in ["graphic", "movie_clip", "button"] {
                app.run("symbol.set_kind", json!({"kind":kind})).unwrap();
                let names = labels(&mut app);
                for hidden in ["Enable guides for 9-slice scaling", "Duplicate", "Delete", "Snap to objects", "Create Object"] {
                    assert!(!names.iter().any(|s| s == hidden), "{names:?}");
                }
                let index = |name| names.iter().position(|s| s == name).unwrap_or_else(|| panic!("{name} missing: {names:?}"));
                let mut order = vec![index("Symbol type")];
                if kind == "graphic" {
                    assert!(!names.iter().any(|s| s == "Instance name"));
                } else {
                    order.push(index("Instance name"));
                }
                order.extend(["Instance of: Sprite", "Swap Symbol", "Convert to Symbol", "Break Apart"].map(index));
                assert!(order.windows(2).all(|w| w[0] < w[1]), "{names:?}");
            }
            app.run("edit.duplicate", json!({})).unwrap();
            let other = app.s.selected_elements()[0].1.id;
            app.s.select_only([instance, other]);
            let names = labels(&mut app);
            assert!(names.iter().any(|s| s == "Instance of: ---"));
            assert!(!names.iter().any(|s| s == "Instance name"));
            let artwork = first.unwrap_or_else(|| raw(&mut app));
            app.s.select_only([artwork, instance]);
            let names = labels(&mut app);
            for shown in ["Mixed", "Symbol type", "Instance of: Sprite", "Swap Symbol", "Create Object", "Convert to Symbol", "Break Apart"] {
                assert!(names.iter().any(|s| s == shown), "{names:?}");
            }
            let index = |name| names.iter().position(|s| s == name).unwrap_or_else(|| panic!("{name} missing: {names:?}"));
            assert!(index("Mixed") < index("Symbol type") && index("Symbol type") < index("Instance of: Sprite"), "{names:?}");
            assert!(index("Instance of: Sprite") < index("Swap Symbol") && index("Swap Symbol") < index("Create Object"), "{names:?}");
            for hidden in ["Duplicate", "Delete", "Snap to objects"] {
                assert!(!names.iter().any(|s| s == hidden), "{names:?}");
            }
            // One instance beside artwork: its kind and symbol are the only ones compared, so no
            // "mixed" marker shows beside Type, Swap or the other rows.
            assert!(!names.iter().any(|s| s == "mixed"), "{names:?}");
            // On a short panel (230 pt high) the header stays at the top, in reach, and the rows
            // sit in their own section below it, which folds.
            let short = nodes(&mut app, 230.0);
            let top = |name: &str| short.iter().find(|(s, _, _)| s == name).unwrap_or_else(|| panic!("{name} missing at 230 pt: {short:?}")).1;
            for shown in ["Symbol type", "Instance of: Sprite", "Swap Symbol", "Break Apart"] {
                assert!(top(shown) < 230.0, "{shown} starts below the panel: {short:?}");
            }
            let section = short
                .iter()
                .find(|(_, _, role)| *role == egui::accesskit::Role::DisclosureTriangle)
                .unwrap_or_else(|| panic!("no section header at 230 pt: {short:?}"));
            assert!(section.1 > top("Break Apart"), "the rows must sit below the header: {short:?}");
            // Activating that header folds its rows away while the headers stay in place, and a
            // second activation brings them back. One context across frames keeps the open state.
            {
                use egui::Event;
                use egui::accesskit::{Action, ActionRequest, Node, Role, TreeId};
                let folding = egui::Context::default();
                folding.enable_accesskit();
                let mut last = Vec::new();
                let mut frame = |app: &mut App, events: Vec<Event>| {
                    let raw =
                        egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(230.0, 230.0))), events, ..Default::default() };
                    let mut out = folding.run_ui(raw, |ui| properties(app, ui));
                    out.textures_delta.clear();
                    if let Some(update) = out.platform_output.accesskit_update {
                        last = update.nodes;
                    }
                    last.clone()
                };
                let press = |target: egui::accesskit::NodeId| Event::AccessKitActionRequest(ActionRequest { action: Action::Click, target_tree: TreeId::ROOT, target_node: target, data: None });
                // The section header is the first disclosure triangle below Break Apart: the
                // instance header above it has none.
                let headers = |nodes: &[(egui::accesskit::NodeId, Node)], below: f64| {
                    let mut found: Vec<_> = nodes
                        .iter()
                        .filter(|(_, n)| n.role() == Role::DisclosureTriangle)
                        .filter_map(|(id, n)| Some((*id, n.bounds()?.y0)))
                        .filter(|(_, y)| *y > below)
                        .collect();
                    found.sort_by(|(_, a), (_, b)| a.total_cmp(b));
                    found.first().copied()
                };
                // A plain label keeps its text as the AccessKit value (a Label role), a control as its label.
                let text_of = |n: &Node| n.label().or(n.value()).map(str::to_owned);
                let shows = |nodes: &[(egui::accesskit::NodeId, Node)], name: &str| nodes.iter().any(|(_, n)| text_of(n).as_deref() == Some(name));
                let y_of = |nodes: &[(egui::accesskit::NodeId, Node)], name: &str| {
                    nodes.iter().find(|(_, n)| text_of(n).as_deref() == Some(name)).and_then(|(_, n)| n.bounds()).map(|b| b.y0)
                };
                let texts = |nodes: &[(egui::accesskit::NodeId, Node)]| nodes.iter().filter_map(|(_, n)| text_of(n)).collect::<Vec<_>>();
                // Instance rows sit above the section header and stay while it folds; the
                // selection's own rows sit inside the section and fold with it.
                let outside = ["Instance of: Sprite", "Swap Symbol", "Break Apart"];
                let inside = ["Position X", "Position Y"];
                // Settle frames first: the panel's first pass may size its sections late.
                for _ in 0..2 {
                    frame(&mut app, Vec::new());
                }
                let open = frame(&mut app, Vec::new());
                let below = y_of(&open, "Break Apart").unwrap_or_else(|| panic!("Break Apart missing at 230 pt; shown: {:?}", texts(&open)));
                let (header, top_open) =
                    headers(&open, below).unwrap_or_else(|| panic!("no section header below Break Apart; shown: {:?}", texts(&open)));
                let missing: Vec<_> = inside.iter().chain(outside.iter()).filter(|r| !shows(&open, r)).collect();
                assert!(missing.is_empty(), "rows missing while open: {missing:?}; shown: {:?}", texts(&open));
                let inside_open = inside.iter().all(|r| y_of(&open, r).is_some_and(|y| y > top_open));
                assert!(inside_open, "Position X and Y must sit below the header: {:?}; shown: {:?}", top_open, texts(&open));
                frame(&mut app, vec![press(header)]);
                let closed = frame(&mut app, Vec::new());
                let (same, top_closed) =
                    headers(&closed, below).unwrap_or_else(|| panic!("the header stays after folding; shown: {:?}", texts(&closed)));
                assert!(same == header && top_closed == top_open, "the header stays in place when folded: {top_open} → {top_closed}");
                let still_inside: Vec<_> = inside.iter().filter(|r| shows(&closed, r)).collect();
                assert!(still_inside.is_empty(), "folding hides the rows: {still_inside:?}; shown: {:?}", texts(&closed));
                let gone_outside: Vec<_> = outside.iter().filter(|r| !shows(&closed, r)).collect();
                assert!(gone_outside.is_empty(), "rows above the header stay while folded: {gone_outside:?}; shown: {:?}", texts(&closed));
                frame(&mut app, vec![press(header)]);
                let reopened = frame(&mut app, Vec::new());
                let back: Vec<_> = inside.iter().filter(|r| !shows(&reopened, r)).collect();
                assert!(back.is_empty(), "a second press brings the rows back: {back:?}; shown: {:?}", texts(&reopened));
            }
            // Several instances beside the artwork: their name is "---", as for instances alone.
            app.s.select_only([artwork, instance, other]);
            let names = labels(&mut app);
            assert!(names.iter().any(|s| s == "Instance of: ---") && names.iter().any(|s| s == "Swap Symbol"), "{names:?}");
            assert!(!names.iter().any(|s| s == "Instance name" || s == "Instance of: Sprite"), "{names:?}");
            // A drawing object (non-mergeable) beside the instance, in both selection orders:
            // the symbol name and Swap stay, Break Apart is offered (the instance supports it),
            // and no Create Object, since a drawing object has no raw shapes to merge.
            app.run("draw.rect", json!({"x":600,"y":0,"w":20,"h":20,"object":true})).unwrap();
            let object = app.s.selected_elements()[0].1.id;
            for order in [[object, instance], [instance, object]] {
                app.s.select_only(order);
                let names = labels(&mut app);
                for shown in ["Mixed", "Symbol type", "Instance name", "Instance of: Sprite", "Swap Symbol", "Convert to Symbol", "Break Apart"] {
                    assert!(names.iter().any(|s| s == shown), "{names:?}");
                }
                assert!(!names.iter().any(|s| s == "Create Object"), "{names:?}");
            }
            // A Graphic instance beside the object: no Instance name row, name and Swap stay.
            app.s.select_only([instance]);
            app.run("symbol.set_kind", json!({"kind":"graphic"})).unwrap();
            app.s.select_only([object, instance]);
            let names = labels(&mut app);
            assert!(names.iter().any(|s| s == "Instance of: Sprite") && names.iter().any(|s| s == "Swap Symbol"), "{names:?}");
            assert!(!names.iter().any(|s| s == "Instance name"), "{names:?}");
            app.s.select_only([instance]);
            app.run("symbol.set_kind", json!({"kind":"button"})).unwrap();
            // Raw artwork alone supports no Break Apart, so it is not offered.
            app.s.select_only([artwork]);
            assert!(!labels(&mut app).iter().any(|s| s == "Break Apart"));
        }
    }

    #[test]
    fn double_clicking_the_hand_tool_fits_the_stage_but_a_single_click_only_selects_it() {
        for flow in [ToolFlow::Column, ToolFlow::Row, ToolFlow::Grid] {
            for zoom in [0.1, 8.0] {
                let ctx = egui::Context::default();
                let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
                app.view.fit = false;
                app.view.fitted = None;
                app.view.zoom = zoom;
                app.view.pan = vec2(120.0, -80.0);
                let state = app.s.state;
                let mut time = 0.0;
                let mut draw = |app: &mut App, events| {
                    time += 0.05;
                    let input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 1400.0))),
                        time: Some(time),
                        events,
                        ..Default::default()
                    };
                    ctx.run_ui(input, |ui| tools(app, ui, flow)).textures_delta.clear();
                };
                draw(&mut app, Vec::new());
                let rect = ctx.data(|data| data.get_temp::<Rect>(egui::Id::unique("test_hand_tool_rect"))).expect("Hand tool drawn");
                let at = rect.center();
                let event = |pressed| vec![
                    egui::Event::PointerMoved(at),
                    egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE },
                ];
                draw(&mut app, event(true));
                draw(&mut app, event(false));
                assert_eq!(app.tool, Tool::Hand);
                assert!(!app.view.fit, "a single click must not fit the view");
                assert_eq!(app.view.zoom, zoom);
                assert_eq!(app.view.pan, vec2(120.0, -80.0));
                draw(&mut app, event(true));
                draw(&mut app, event(false));
                assert!(app.view.fit, "double-click must request Fit in Window ({flow:?})");
                for _ in 0..3 {
                    let input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 1400.0))),
                        ..Default::default()
                    };
                    ctx.run_ui(input, |ui| app.frame(ui)).textures_delta.clear();
                }
                assert_eq!(app.view.pan, egui::Vec2::ZERO);
                let canvas = app.stage_cache.canvas;
                let size = vec2(app.s.doc.stage.width as f32, app.s.doc.stage.height as f32);
                assert!(size.x * app.view.zoom <= canvas.width() && size.y * app.view.zoom <= canvas.height());
                assert_eq!(app.s.state, state, "fitting is view state, not a document edit");
            }
        }
    }

    /// #252: the Pencil and the Line tool never fill, whatever the fill swatch says, so their
    /// Properties show no Fill row; the Pen and the shape tools still fill.
    #[test]
    fn stroke_only_tools_never_fill() {
        let mut s = anicraft_engine::Session::default();
        s.style.use_fill = true;
        let pts: Vec<[f32; 2]> = (0..20).map(|i| [i as f32 * 5.0, (i % 4) as f32 * 6.0]).collect();
        // A loop back to where it began, too.
        let loop_pts: Vec<[f32; 2]> = (0..=24).map(|i| { let a = i as f32 / 24.0 * std::f32::consts::TAU; [200.0 + 40.0 * a.cos(), 200.0 + 40.0 * a.sin()] }).collect();
        for (id, p) in [("draw.freehand", json!({"points": pts})), ("draw.freehand", json!({"points": loop_pts})), ("draw.line", json!({"x0": 0, "y0": 0, "x1": 90, "y1": 40}))] {
            s.execute(id, &p).expect("drawn");
        }
        assert!(s.visible_elements().iter().all(|e| matches!(&e.kind, ElementKind::Shape(sh) if sh.fill.is_none() && sh.stroke.is_some())));
        assert!(stroke_only(Tool::Pencil) && stroke_only(Tool::Line) && stroke_only(Tool::InkBottle) && stroke_only(Tool::PaintBrush));
        for t in [Tool::Pen, Tool::Rect, Tool::Oval, Tool::Star, Tool::Brush, Tool::PaintBucket] {
            assert!(!stroke_only(t), "{t:?} fills");
        }
    }

    #[test]
    fn scene_breadcrumb_padding_click_exits_symbol() {
        let ctx = egui::Context::default();
        let session = anicraft_engine::Session::new(
            anicraft_engine::doc::sample::demo()
        );
        let mut app = App::with_context(
            &ctx,
            session,
            Some(std::path::PathBuf::from("unused.png")),
        );

        // Open a REAL library symbol for editing.
        let symbol = app.s.doc.library.first()
            .expect("Demo should contain a symbol")
            .id.0;

        assert!(app.run("symbol.edit", json!({"symbol": symbol})).is_some());
        assert_eq!(app.s.editing.len(), 1);

        let input = |events| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            events,
            ..Default::default()
        };

        // Draw the REAL edit bar so egui can measure its controls.
        ctx.run_ui(input(vec![]), |ui| edit_bar(&mut app, ui))
            .textures_delta.clear();

        // Get the actual scene control's interaction rectangle.
        let label_rect = ctx.data(|data| {
            data.get_temp::<egui::Rect>(
                egui::Id::unique("test_scene_label_rect")
            )
        }).expect("Scene control rectangle should exist");

        // Click near the scene button's left edge, away from the text.
        let click = egui::pos2(
            label_rect.left() + 2.0,
            label_rect.center().y,
        );
        assert!(label_rect.contains(click));

        // A real click involves a press and a release.
        for pressed in [true, false] {
            let events = vec![
                egui::Event::PointerMoved(click),
                egui::Event::PointerButton {
                    pos: click,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ];

            ctx.run_ui(input(events), |ui| edit_bar(&mut app, ui))
                .textures_delta.clear();
        }

        // Clicking the scene name should leave symbol-editing mode.
        assert!(
            app.s.editing.is_empty(),
            "Clicking scene-label padding should return to the scene"
        );
    }

    #[test]
    fn scene_breadcrumb_arrow_opens_menu_without_exiting_symbol() {
        let ctx = egui::Context::default();
        let session = anicraft_engine::Session::new(
            anicraft_engine::doc::sample::demo()
        );
        let mut app = App::with_context(
            &ctx,
            session,
            Some(std::path::PathBuf::from("unused.png")),
        );

        // Open a REAL library symbol for editing.
        let symbol = app.s.doc.library.first()
            .expect("Demo should contain a symbol")
            .id.0;

        assert!(app.run("symbol.edit", json!({"symbol": symbol})).is_some());
        assert_eq!(app.s.editing.len(), 1);

        let input = |events| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            events,
            ..Default::default()
        };

        // Draw the edit bar once so egui can measure the dropdown arrow.
        ctx.run_ui(input(vec![]), |ui| edit_bar(&mut app, ui))
            .textures_delta.clear();

        // Get the actual dropdown arrow's rectangle and widget ID.
        let arrow_rect = ctx.data(|data| {
            data.get_temp::<egui::Rect>(
                egui::Id::unique("test_scene_arrow_rect")
            )
        }).expect("Scene arrow rectangle should exist");

        let arrow_id = ctx.data(|data| {
            data.get_temp::<egui::Id>(
                egui::Id::unique("test_scene_arrow_id")
            )
        }).expect("Scene arrow ID should exist");

        // Click the centre of the arrow control.
        let click = arrow_rect.center();
        assert!(arrow_rect.contains(click));

        // A real click involves a press and a release.
        for pressed in [true, false] {
            let events = vec![
                egui::Event::PointerMoved(click),
                egui::Event::PointerButton {
                    pos: click,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ];

            ctx.run_ui(input(events), |ui| edit_bar(&mut app, ui))
                .textures_delta.clear();
        }

        // Clicking the arrow should open the menu without leaving the symbol.
        assert_eq!(
            app.s.editing.len(),
            1,
            "Clicking the arrow must not exit symbol-editing mode"
        );

        assert!(
            egui::ComboBox::is_open(&ctx, arrow_id),
            "Clicking the arrow should open the scene dropdown"
        );
    }

    /// #304: the Scale lock keeps the width:height proportion (multiplicative).
    #[test]
    fn linked_scale_keeps_the_proportion() {
        // 100x50, X edited to 200: the height doubles too.
        assert_eq!(linked_scale((100.0, 50.0), (200.0, 50.0), true), (200.0, 100.0));
        // 100x50, Y edited to 25: the width halves too.
        assert_eq!(linked_scale((100.0, 50.0), (100.0, 25.0), false), (50.0, 25.0));
        // A degenerate old axis cannot divide: the other axis follows the new value.
        assert_eq!(linked_scale((0.0, 50.0), (200.0, 50.0), true), (200.0, 200.0));
        assert_eq!(linked_scale((100.0, 0.0), (100.0, 25.0), false), (25.0, 25.0));
        // Clamped to the DragValues' range, so an extreme cannot make a zero/negative scale.
        assert_eq!(linked_scale((100.0, 100.0), (20000.0, 100.0), true), (10000.0, 10000.0));
        assert_eq!(linked_scale((100.0, 200.0), (100.0, 0.01), false), (1.0, 1.0));
        // A mirror (#116): the edited axis flips, the other keeps its direction and follows in size.
        assert_eq!(linked_scale((100.0, 100.0), (-5.0, 100.0), true), (-5.0, 5.0));
        assert_eq!(linked_scale((-100.0, 50.0), (-200.0, 50.0), true), (-200.0, 100.0));
        assert_eq!(linked_scale((100.0, -50.0), (200.0, -50.0), true), (200.0, -100.0));
    }

    /// #304, headless: the lock toggle flips view state (one click), and the row's edit path
    /// scales both axes proportionally in a single undo step; with the lock off only the
    /// edited axis changes. Typing a value into a DragValue is not driven here (that needs a
    /// focused text field plus key events): the value link itself is covered by
    /// `linked_scale_keeps_the_proportion`, and this test drives the same helper plus the
    /// same `element.set_transform` the row sends.
    #[test]
    fn scale_lock_toggle_links_the_axes_in_one_undo_step() {
        use egui::{Event, Modifiers, PointerButton, Pos2};
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.run("draw.rect", json!({"x": 10, "y": 10, "w": 100, "h": 50, "fill": "#ff0000", "stroke": null}));
        app.run("edit.select_all", json!({}));
        assert!(!app.s.selection.is_empty());
        assert!(!app.scale_lock, "the lock defaults off");
        let screen = || egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 1400.0))), ..Default::default() };
        let frames = |ctx: &egui::Context, app: &mut App| {
            for _ in 0..2 {
                let mut out = ctx.run_ui(screen(), |ui| app.frame(ui));
                out.textures_delta.clear();
            }
        };
        frames(&ctx, &mut app);
        let (_, _, lock_rect) = ctx.data(|d| d.get_temp::<(Rect, Rect, Rect)>(egui::Id::unique("scale_lock_geometry"))).expect("the Scale row drew");
        // Click the lock: view state only (no document change, no undo step).
        let at = lock_rect.center();
        let press = |pressed: bool| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        let steps = app.s.history_len();
        let mut out = ctx.run_ui(screen(), |ui| app.frame(ui));
        out.textures_delta.clear();
        let mut out = ctx.run_ui(egui::RawInput { events: vec![Event::PointerMoved(at), press(true)], ..screen() }, |ui| app.frame(ui));
        out.textures_delta.clear();
        let mut out = ctx.run_ui(egui::RawInput { events: vec![press(false)], ..screen() }, |ui| app.frame(ui));
        out.textures_delta.clear();
        frames(&ctx, &mut app);
        assert!(app.scale_lock, "one click turns the lock on");
        assert_eq!(app.s.history_len(), steps, "toggling the lock is view state, not undoable");
        // The row's locked path: X 100 % -> 200 % keeps the 1:1 proportion.
        let (sx, sy) = linked_scale((100.0, 100.0), (200.0, 100.0), true);
        let steps = app.s.history_len();
        live(&mut app, tr_noop!("Scale"), "element.set_transform", json!({"sx": sx / 100.0, "sy": sy / 100.0}));
        app.s.end_gesture();
        assert_eq!(app.s.history_len(), steps + 1, "one undo step for the live edit");
        let check = |app: &App| {
            let els = app.s.selected_elements();
            let d = els.first().expect("selected").1.transform.decompose();
            (d.sx, d.sy)
        };
        let (sx, sy) = check(&app);
        assert!((sx - 2.0).abs() < 1e-4 && (sy - 2.0).abs() < 1e-4, "both axes doubled, got ({sx}, {sy})");
        app.s.undo().expect("undo");
        let (sx, sy) = check(&app);
        assert!((sx - 1.0).abs() < 1e-4 && (sy - 1.0).abs() < 1e-4, "one undo restores both, got ({sx}, {sy})");
        // Lock off: the same row sends only the edited axis's change through.
        app.scale_lock = false;
        let steps = app.s.history_len();
        live(&mut app, tr_noop!("Scale"), "element.set_transform", json!({"sx": 3.0, "sy": 1.0}));
        app.s.end_gesture();
        assert_eq!(app.s.history_len(), steps + 1);
        let (sx, sy) = check(&app);
        assert!((sx - 3.0).abs() < 1e-4 && (sy - 1.0).abs() < 1e-4, "only X changed, got ({sx}, {sy})");
        app.s.undo().expect("undo");
    }

    /// #571: a raw shape moved onto another with the Position fields replaces it there once it
    /// is deselected, as a move on the stage does: drawn on top, the same size, it leaves nothing
    /// of the shape under it.
    #[test]
    fn a_raw_shape_moved_by_the_position_fields_merges_when_deselected() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        let fills = |app: &App, c: &str| {
            let want = anicraft_engine::doc::Rgba::hex(u32::from_str_radix(c, 16).unwrap_or(0));
            app.s.visible_elements().iter().filter(|e| matches!(&e.kind, ElementKind::Shape(sh) if sh.merge && sh.fill.as_ref().is_some_and(|f| f.primary_color() == want))).count()
        };
        app.run("draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 100, "fill": "#0000ff", "stroke": "#000000", "object": false}));
        app.run("edit.deselect", json!({}));
        app.run("draw.rect", json!({"x": 300, "y": 300, "w": 100, "h": 100, "fill": "#ff00ff", "stroke": "#000000", "object": false}));
        assert_eq!((fills(&app, "0000ff"), fills(&app, "ff00ff")), (1, 1));
        // The pink square, selected as drawn, moved onto the blue one through Position.
        live_move(&mut app, tr_noop!("Move"), "element.translate", json!({"dx": -300, "dy": -300}));
        app.s.end_gesture();
        app.run("edit.deselect", json!({}));
        assert_eq!((fills(&app, "0000ff"), fills(&app, "ff00ff")), (0, 1), "the pink square replaced the blue one");
    }

    /// #533, #534: each filter in Properties is a card whose header folds it: folded, its
    /// values are gone from the panel (and from the accessibility tree); unfolded, they are back.
    #[test]
    fn a_filter_folds_to_its_header() {
        use egui::{Event, Modifiers, PointerButton, Pos2};
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::with_context(&ctx, anicraft_engine::Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.show_panel(crate::dock::Panel::Properties);
        app.run("draw.rect", json!({"x": 10, "y": 10, "w": 100, "h": 50, "fill": "#ff0000", "stroke": null}));
        app.run("edit.select_all", json!({}));
        app.run("modify.convert_to_symbol", json!({"name": "Clip", "kind": "movie_clip"}));
        app.run("element.set_filters", json!({"filters": [{"type": "blur"}]}));
        let screen = |events: Vec<Event>| egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 1400.0))), events, ..Default::default() };
        let mut run = |app: &mut App, events: Vec<Event>| {
            let mut out = ctx.run_ui(screen(events), |ui| app.frame(ui));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.expect("the accessibility tree")
        };
        let find = |t: &egui::accesskit::TreeUpdate, label: &str| {
            t.nodes.iter().map(|(_, n)| n).find(|n| n.label().is_some_and(|l| l.starts_with(label))).and_then(|n| n.bounds()).map(|b| Pos2::new(((b.x0 + b.x1) * 0.5) as f32, ((b.y0 + b.y1) * 0.5) as f32))
        };
        let click = |run: &mut dyn FnMut(&mut App, Vec<Event>) -> egui::accesskit::TreeUpdate, app: &mut App, at: Pos2| {
            let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            run(app, vec![Event::PointerMoved(at)]);
            run(app, vec![press(true)]);
            run(app, vec![press(false)]);
            run(app, Vec::new());
            run(app, Vec::new())
        };
        run(&mut app, Vec::new());
        let t = run(&mut app, Vec::new());
        assert!(find(&t, "Blur blur X").is_some(), "the filter's values show");
        let fold = find(&t, "Fold Blur").expect("the filter's fold button");
        let t = click(&mut run, &mut app, fold);
        assert!(find(&t, "Blur blur X").is_none(), "folded: only its header shows");
        let unfold = find(&t, "Unfold Blur").expect("and it can be unfolded");
        let t = click(&mut run, &mut app, unfold);
        assert!(find(&t, "Blur blur X").is_some(), "unfolded: its values are back");
    }

    use crate::app::App;
    use anicraft_engine::Session;
    use anicraft_engine::geom::Affine;
    use serde_json::json;

    /// A few headless frames of the whole window, Properties panel included.
    fn frames(ctx: &egui::Context, app: &mut App) {
        let input =
            || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 940.0))), ..Default::default() };
        for _ in 0..3 {
            let mut out = ctx.run_ui(input(), |ui| app.frame(ui));
            out.textures_delta.clear();
        }
    }

    fn transform(app: &App) -> Affine {
        app.s.visible_elements().first().map(|e| e.transform).unwrap_or_default()
    }

    /// #116: the Scale fields show a flipped (negative) or very large scale as it is. Showing
    /// it never writes a clamped value back (that squashed a flipped shape to 1 %).
    #[test]
    fn showing_a_flipped_or_huge_scale_leaves_it_alone() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.run("draw.rect", json!({"x": 100, "y": 100, "w": 200, "h": 80}));
        frames(&ctx, &mut app);
        let b0 = app.s.selection_bounds();
        app.run("modify.flip_v", json!({}));
        frames(&ctx, &mut app);
        let t = transform(&app);
        assert!((t.m[0] - 1.0).abs() < 1e-4 && (t.m[3] + 1.0).abs() < 1e-4, "flipped vertically, not squashed: {t:?}");
        app.run("modify.flip_h", json!({}));
        frames(&ctx, &mut app);
        let t = transform(&app);
        assert!((t.m[0] + 1.0).abs() < 1e-4 && (t.m[3] + 1.0).abs() < 1e-4, "flipped both ways: {t:?}");
        let b1 = app.s.selection_bounds();
        assert!((b1.width() - b0.width()).abs() < 0.5 && (b1.height() - b0.height()).abs() < 0.5, "same size: {b0:?} vs {b1:?}");
        // Bigger than the fields' range (10000 %): kept too.
        app.run("modify.transform", json!({"a": 150, "b": 0, "c": 0, "d": 150, "e": 0, "f": 0}));
        frames(&ctx, &mut app);
        let t = transform(&app);
        assert!((t.m[0] + 150.0).abs() < 1e-2 && (t.m[3] + 150.0).abs() < 1e-2, "{t:?}");
        // A scale of zero is still refused, and leaves the shape as it was.
        assert!(app.s.execute("element.set_transform", &json!({"sy": 0})).is_err());
        assert!(app.s.execute("modify.transform", &json!({"a": 1, "b": 0, "c": 0, "d": 0, "e": 0, "f": 0})).is_err());
        assert_eq!(transform(&app), t);
    }

    /// #310, #371: a flipped symbol instance (a "sprite") keeps its flip with Properties
    /// showing, closed and opened again, and one undo takes the flip back for good. In 0.2.1
    /// the panel wrote Scale Y = 1 % back every frame, squashing it and undoing the undo.
    #[test]
    fn a_flipped_symbol_instance_survives_the_properties_panel_and_undoes() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.run("draw.rect", json!({"x": 100, "y": 100, "w": 200, "h": 80}));
        app.run("modify.convert_to_symbol", json!({"name": "Sprite"}));
        frames(&ctx, &mut app);
        let (t0, b0) = (transform(&app), app.s.selection_bounds());
        app.run("modify.flip_h", json!({}));
        frames(&ctx, &mut app);
        let flipped = transform(&app);
        assert!((flipped.determinant() + t0.determinant()).abs() < 1e-4, "mirrored, same size: {flipped:?}");
        // Properties closed, the instance picked again, Properties opened: nothing changes.
        app.toggle_panel(crate::dock::Panel::Properties);
        frames(&ctx, &mut app);
        app.run("edit.deselect", json!({}));
        app.run("edit.select_all", json!({}));
        app.toggle_panel(crate::dock::Panel::Properties);
        frames(&ctx, &mut app);
        frames(&ctx, &mut app);
        assert_eq!(transform(&app), flipped, "showing the panel left the flip alone");
        let b1 = app.s.selection_bounds();
        assert!((b1.width() - b0.width()).abs() < 0.5 && (b1.height() - b0.height()).abs() < 0.5, "not squashed: {b0:?} vs {b1:?}");
        // One undo, and it stays undone with the panel on screen.
        app.run("edit.undo", json!({}));
        frames(&ctx, &mut app);
        assert_eq!(transform(&app), t0);
        frames(&ctx, &mut app);
        assert_eq!(transform(&app), t0, "the panel does not squash it again after the undo");
    }

    /// #393: the Stroke row has a checkbox like Fill, and the width stops at a hairline. A
    /// stroke thinner than that (an import) is shown, never written back thicker.
    #[test]
    fn showing_a_stroke_thinner_than_a_hairline_leaves_it_alone() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.run("draw.rect", json!({"x": 100, "y": 100, "w": 200, "h": 80, "stroke": "#000000", "stroke_width": 0.05, "object": true}));
        let width = |app: &App| match app.s.visible_elements().first().map(|e| e.kind.clone()) {
            Some(ElementKind::Shape(sh)) => sh.stroke.map(|s| s.width),
            _ => None,
        };
        let state = app.s.state;
        frames(&ctx, &mut app);
        assert_eq!(width(&app), Some(0.05));
        assert_eq!(app.s.state, state, "showing it is not an edit");
        // The checkbox's command: off, and on again with the same stroke.
        app.run("element.set_stroke", json!({"on": false}));
        frames(&ctx, &mut app);
        assert_eq!(width(&app), None);
        app.run("element.set_stroke", json!({"on": true}));
        frames(&ctx, &mut app);
        assert_eq!(width(&app), Some(0.05));
    }

    /// #116: dragging the bottom edge of the transform box up past the top edge mirrors the
    /// shape; the Properties panel doesn't squash it back to 1 %.
    #[test]
    fn dragging_an_edge_past_the_opposite_one_mirrors() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.run("draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 50}));
        frames(&ctx, &mut app);
        // The bottom edge goes from y 50 to y -50, past the top edge.
        let m = crate::stage::xf_total(
            crate::app::XfKind::Scale { hx: 0, hy: 1 },
            [0.0, 0.0, 100.0, 50.0],
            egui::pos2(50.0, 50.0),
            egui::pos2(50.0, -50.0),
            false,
            false,
        );
        assert!(m.m[3] < -0.5, "the drag itself mirrors: {m:?}");
        let [a, b, c, d, e, f] = m.m;
        assert!(app.s.execute("modify.transform", &json!({"a": a, "b": b, "c": c, "d": d, "e": e, "f": f})).is_ok());
        frames(&ctx, &mut app);
        let t = transform(&app);
        assert!((t.m[0] - 1.0).abs() < 1e-4 && (t.m[3] - m.m[3]).abs() < 1e-3, "still mirrored as dragged: {t:?}");
    }

    /// #530: the button at the top of a shape's properties turns a selected line into a fill
    /// of that line, and leaves a fill that has no line as it is (no error, no undo step).
    #[test]
    fn the_shape_properties_button_turns_a_line_into_a_fill_and_leaves_a_fill_alone() {
        use egui::accesskit::{Action, ActionRequest, Node, Role, TreeId};
        use egui::{Event, Modifiers};

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::with_context(&ctx, Session::default(), Some(std::path::PathBuf::from("unused.png")));
        let input = |events: Vec<Event>| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1200.0))),
            events,
            ..Default::default()
        };
        let frame = |ctx: &egui::Context, app: &mut App, extra: Vec<Event>| -> Vec<(egui::accesskit::NodeId, Node)> {
            let mut events = vec![Event::ModifiersChanged(Modifiers::NONE)];
            events.extend(extra);
            let mut out = ctx.run_ui(input(events), |ui| app.frame(ui));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.map(|u| u.nodes).unwrap_or_default()
        };
        let settle = |ctx: &egui::Context, app: &mut App| {
            let mut nodes = Vec::new();
            for _ in 0..4 {
                nodes = frame(ctx, app, Vec::new());
            }
            nodes
        };
        // The History panel names a step after its command, so once the button has been used
        // there are two controls of this name: the one in Properties is the upper one.
        let button = |nodes: &[(egui::accesskit::NodeId, Node)]| {
            let named = nodes.iter().filter(|(_, n)| n.role() == Role::Button && n.label() == Some("Convert Lines to Fills"));
            named.min_by(|a, b| a.1.bounds().map_or(f64::MAX, |r| r.y0).total_cmp(&b.1.bounds().map_or(f64::MAX, |r| r.y0))).map(|(id, n)| {
                (*id, n.is_disabled(), n.supports_action(Action::Click) && n.supports_action(Action::Focus))
            })
        };
        // The first shape's stroke, fill, and the size of its path on the stage.
        let measured = |app: &App| {
            let shown = app.s.visible_elements();
            let e = shown.iter().find(|e| matches!(e.kind, ElementKind::Shape(_))).expect("a shape");
            match &e.kind {
                ElementKind::Shape(sh) => {
                    let b = sh.path.bounds().transformed(&e.transform);
                    (sh.stroke.is_some(), sh.fill.is_some(), b.width(), b.height())
                }
                _ => (false, false, 0.0, 0.0),
            }
        };

        app.run("draw.line", json!({"x0": 40.0, "y0": 80.0, "x1": 240.0, "y1": 80.0, "stroke": "#112233", "stroke_width": 8, "cap": "none"})).expect("a line");
        let nodes = settle(&ctx, &mut app);
        let (id, disabled, pressable) = button(&nodes).expect("a shape's properties offer Convert Lines to Fills");
        assert!(!disabled, "a selected line can be turned into a fill");
        assert!(pressable, "reachable from the keyboard");
        let (had_stroke, had_fill, w0, h0) = measured(&app);
        assert!(had_stroke && !had_fill && h0 < w0, "a line, wider than it is tall: {w0} by {h0}");
        let steps = app.s.history().undo_len();
        let press = Event::AccessKitActionRequest(ActionRequest { action: Action::Click, target_tree: TreeId::ROOT, target_node: id, data: None });
        frame(&ctx, &mut app, vec![press]);
        settle(&ctx, &mut app);
        let (stroke, fill, w1, h1) = measured(&app);
        assert!(!stroke && fill, "the line is a fill");
        assert!(h1 > h0 && w1 + 0.5 >= w0, "the fill covers a band around the line: {w0}×{h0} → {w1}×{h1}");
        assert_eq!(app.s.history().undo_len(), steps + 1, "one undo step");
        assert!(app.status.as_ref().is_some_and(|s| !s.error && s.text.contains("fill")), "the change is announced: {:?}", app.status.as_ref().map(|s| s.text.clone()));

        // A fill on its own: the button stays, unavailable, and pressing it changes nothing.
        app.run("edit.delete", json!({})).expect("removed");
        app.run("draw.rect", json!({"x": 30.0, "y": 40.0, "w": 80.0, "h": 50.0, "fill": "#cc3333", "stroke": null})).expect("a fill");
        let nodes = settle(&ctx, &mut app);
        let (id, disabled, _) = button(&nodes).expect("a fill's properties still offer the button");
        assert!(disabled, "a fill with no line cannot run it");
        let doc = app.s.doc.clone();
        let steps = app.s.history().undo_len();
        let press = Event::AccessKitActionRequest(ActionRequest { action: Action::Click, target_tree: TreeId::ROOT, target_node: id, data: None });
        frame(&ctx, &mut app, vec![press]);
        settle(&ctx, &mut app);
        assert_eq!(app.s.doc, doc, "the fill is unchanged");
        assert_eq!(app.s.history().undo_len(), steps, "no undo step");
        assert!(!app.status.as_ref().is_some_and(|s| s.error), "a fill is not reported as an error: {:?}", app.status.as_ref().map(|s| s.text.clone()));
    }

    /// #645: a selected shape with a solid fill shows a Fill alpha slider directly under Fill in
    /// Properties; dragging it changes only the selected shape's fill alpha (RGB and other shapes
    /// stay untouched) in one undo step, and the row hides for no fill or gradient fills.
    #[test]
    fn fill_alpha_row_changes_only_selected_solid_fill_alpha_and_undoes() {
        use egui::accesskit::{Action, Node, Role};
        use egui::{Event, Modifiers, PointerButton, Pos2};

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::with_context(&ctx, Session::default(), Some(std::path::PathBuf::from("unused.png")));
        app.show_panel(crate::dock::Panel::Properties);

        let other_id = app.run("draw.rect", json!({"x": 200.0, "y": 40.0, "w": 60.0, "h": 60.0, "fill": "#cc4422", "stroke": null, "object": true})).expect("other rect")["element"].as_u64().expect("id");
        let sel_id = app.run("draw.rect", json!({"x": 40.0, "y": 40.0, "w": 80.0, "h": 60.0, "fill": "#336699", "stroke": null, "object": true})).expect("selected rect")["element"].as_u64().expect("id");
        app.run("element.select", json!({"ids": [sel_id]})).expect("selected");

        let input = |events: Vec<Event>| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 1200.0))),
            events,
            ..Default::default()
        };
        let frame = |ctx: &egui::Context, app: &mut App, events: Vec<Event>| -> Vec<(egui::accesskit::NodeId, Node)> {
            let mut out = ctx.run_ui(input(events), |ui| app.frame(ui));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.map(|u| u.nodes).unwrap_or_default()
        };
        let settle = |ctx: &egui::Context, app: &mut App| {
            let mut nodes = Vec::new();
            for _ in 0..4 {
                nodes = frame(ctx, app, Vec::new());
            }
            nodes
        };
        let slider_node = |nodes: &[(egui::accesskit::NodeId, Node)]| {
            nodes.iter().map(|(_, n)| n).find(|n| n.role() == Role::Slider && n.label().is_some_and(|l| l.starts_with("Fill alpha"))).cloned()
        };
        let solid_fill = |app: &App, id: u64| -> Option<anicraft_engine::doc::Rgba> {
            app.s.visible_elements().into_iter().find(|e| e.id.0 == id).and_then(|e| match &e.kind {
                ElementKind::Shape(sh) => match sh.fill {
                    Some(Paint::Solid(c)) => Some(c),
                    _ => None,
                },
                _ => None,
            })
        };

        let before_sel = solid_fill(&app, sel_id).expect("selected has solid fill");
        let before_other = solid_fill(&app, other_id).expect("other has solid fill");

        let nodes = settle(&ctx, &mut app);
        let slider = slider_node(&nodes).expect("Fill alpha slider appears for a selected solid fill");
        assert!(slider.supports_action(Action::Focus), "Fill alpha slider is keyboard-focusable");
        let b = slider.bounds().expect("slider bounds");
        let y = ((b.y0 + b.y1) * 0.5) as f32;
        let mid = Pos2::new((b.x0 + (b.x1 - b.x0) * 0.5) as f32, y);
        let lower = Pos2::new((b.x0 + (b.x1 - b.x0) * 0.35) as f32, y);

        let steps = app.s.history().undo_len();
        frame(&ctx, &mut app, vec![Event::PointerMoved(mid)]);
        frame(&ctx, &mut app, vec![Event::PointerButton { pos: mid, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
        frame(&ctx, &mut app, vec![Event::PointerMoved(lower)]);
        frame(&ctx, &mut app, vec![Event::PointerButton { pos: lower, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
        settle(&ctx, &mut app);

        let after_sel = solid_fill(&app, sel_id).expect("selected still has solid fill");
        let after_other = solid_fill(&app, other_id).expect("other still has solid fill");
        assert!(after_sel.a < before_sel.a && after_sel.a > 0.0, "alpha lowered without clearing: {before_sel:?} -> {after_sel:?}");
        assert!((after_sel.r - before_sel.r).abs() < 1e-4 && (after_sel.g - before_sel.g).abs() < 1e-4 && (after_sel.b - before_sel.b).abs() < 1e-4, "RGB unchanged: {before_sel:?} -> {after_sel:?}");
        assert_eq!(after_other, before_other, "unselected shape unchanged");
        assert_eq!(app.s.history().undo_len(), steps + 1, "dragging Fill alpha coalesces into one undo step");

        // Undo restores the original alpha.
        app.run("edit.undo", json!({})).expect("undo");
        settle(&ctx, &mut app);
        let undone_sel = solid_fill(&app, sel_id).expect("selected has solid fill after undo");
        assert!((undone_sel.a - before_sel.a).abs() < 1e-4, "undo restores alpha: {before_sel:?} vs {undone_sel:?}");

        // Turning fill off hides the Fill alpha row; turning it back on shows it again.
        app.run("element.set_fill", json!({"on": false})).expect("fill off");
        let nodes = settle(&ctx, &mut app);
        assert!(slider_node(&nodes).is_none(), "no Fill alpha slider when fill is off");
        app.run("element.set_fill", json!({"on": true})).expect("fill on");
        let nodes = settle(&ctx, &mut app);
        assert!(slider_node(&nodes).is_some(), "Fill alpha slider returns when solid fill is back");

        // A gradient fill hides the Fill alpha row too.
        app.run("paint.set_fill", json!({"type": "linear", "stops": [{"offset": 0, "color": "#ff0000"}, {"offset": 1, "color": "#0000ff"}]})).expect("gradient fill");
        let nodes = settle(&ctx, &mut app);
        assert!(slider_node(&nodes).is_none(), "no Fill alpha slider for a gradient fill");
    }

    /// Gradient, then None, then Solid: the Solid is the colour the swatch held, not the gradient
    /// the Fill checkbox would restore. None alone keeps the gradient for that checkbox.
    #[test]
    fn a_solid_picked_after_no_fill_replaces_the_gradient_it_kept() {
        let mut s = anicraft_engine::Session::default();
        s.execute("paint.set_fill", &json!({"type": "linear", "selection": false})).unwrap_or_else(|e| panic!("paint.set_fill: {e}"));
        let mut st = s.style.clone();
        assert!(matches!(st.fill_paint(), Paint::Linear { .. }));

        assert!(settle_fill_edit(&mut st, Some(crate::colour_panel::FillEdit::None(true)), false).is_none());
        assert!(!st.use_fill && matches!(st.fill_paint, Some(Paint::Linear { .. })), "None keeps the gradient for the checkbox");

        assert!(settle_fill_edit(&mut st, Some(crate::colour_panel::FillEdit::None(false)), false).is_none());
        assert!(st.use_fill, "a solid turns the fill on");
        assert!(matches!(st.fill_paint(), Paint::Solid(_)) && st.fill_paint.is_none(), "a solid replaces the kept gradient");
    }

    /// The swatch's value tells No fill apart from a solid and from a gradient.
    #[test]
    fn the_fill_swatch_value_tells_no_fill_from_each_paint() {
        let mut s = anicraft_engine::Session::default();
        let solid = fill_value(Some(&s.style.fill_paint()));
        s.execute("paint.set_fill", &json!({"type": "linear", "selection": false})).unwrap_or_else(|e| panic!("paint.set_fill: {e}"));
        let gradient = fill_value(Some(&s.style.fill_paint()));
        let none = fill_value(None);
        assert!(none != solid && solid != gradient && none != gradient);
    }
}

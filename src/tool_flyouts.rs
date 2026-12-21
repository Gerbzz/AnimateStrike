//! Tools panel slots and viewport-local flyout interaction.

use crate::app::{App, Tool};
use crate::theme::{T, TOOL_BUTTON, TOOL_ICON, Type};
use crate::{a11y, icons, keymap, platform};
use egui::accesskit::Action;
use egui::{Context, Id, Key, Modifiers, PointerButton, Popup, Pos2, Rect, RectAlign, Response, Role, Sense, ViewportId, vec2};
use std::collections::BTreeMap;
use std::time::Duration;

pub(crate) type Faces = BTreeMap<String, String>;

pub(crate) struct Slot {
    pub id: &'static str,
    pub tools: &'static [Tool],
}

// Stable IDs are independent of slot order and default member.
pub(crate) const SLOTS: &[Slot] = {
    use Tool::*;
    &[
        Slot { id: "selection", tools: &[Select, Subselect] },
        Slot { id: "transform", tools: &[Transform, GradientTransform, Width] },
        Slot { id: "lasso", tools: &[Lasso] },
        Slot { id: "brush", tools: &[Brush] },
        Slot { id: "stroke-drawing", tools: &[PaintBrush, Pencil] },
        Slot { id: "eraser", tools: &[Eraser] },
        Slot { id: "shapes", tools: &[Oval, Rect, RectPrimitive, OvalPrimitive, Star] },
        Slot { id: "line", tools: &[Line] },
        Slot { id: "pen", tools: &[Pen] },
        Slot { id: "text", tools: &[Text] },
        Slot { id: "apply-paint", tools: &[PaintBucket, InkBottle] },
        Slot { id: "eyedropper", tools: &[Eyedropper] },
        Slot { id: "warp", tools: &[Warp] },
        Slot { id: "rigging", tools: &[Bone, Bind] },
        Slot { id: "camera", tools: &[Camera] },
        Slot { id: "navigation", tools: &[Hand] },
        Slot { id: "zoom", tools: &[Zoom] },
    ]
};

impl Slot {
    pub fn face(&self, faces: &Faces) -> Tool {
        faces.get(self.id).and_then(|id| keymap::tool_for(id))
            .filter(|tool| self.tools.contains(tool)).unwrap_or(self.tools[0])
    }
}

pub(crate) fn remember(faces: &mut Faces, tool: Tool) -> Option<&'static str> {
    let slot = SLOTS.iter().find(|s| s.tools.len() > 1 && s.tools.contains(&tool))?;
    if slot.face(faces) != tool {
        if tool == slot.tools[0] {
            faces.remove(slot.id);
        } else {
            faces.insert(slot.id.to_owned(), keymap::tool_id(tool).to_owned());
        }
    }
    Some(slot.id)
}

/// Skip malformed entries independently so valid faces and other settings survive.
pub(crate) fn read_faces<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Faces, D::Error> {
    let value = <serde_json::Value as serde::Deserialize>::deserialize(d)?;
    Ok(SLOTS.iter().filter_map(|slot| {
        let id = value.get(slot.id)?.as_str()?;
        let tool = keymap::tool_for(id)?;
        (slot.tools.len() > 1 && slot.tools.contains(&tool)).then(|| (slot.id.to_owned(), id.to_owned()))
    }).collect())
}

fn consume_exact(input: &mut egui::InputState, modifiers: Modifiers, key: Key) -> bool {
    consume_chord(input, key, |event| event.matches_exact(modifiers))
}

pub(crate) fn consume_shortcut(
    input: &mut egui::InputState, modifiers: Modifiers, key: Key, reserved: &impl Fn(Modifiers, Key) -> bool,
) -> bool {
    consume_chord(input, key, |event| !reserved(event, key) && event.matches_logically(modifiers))
}

fn consume_chord(input: &mut egui::InputState, key: Key, matches: impl Fn(Modifiers) -> bool) -> bool {
    let mut consumed = false;
    input.events.retain(|event| {
        let matched = matches!(event, egui::Event::Key { key: pressed, modifiers: mods, pressed: true, .. }
            if *pressed == key && matches(*mods));
        consumed |= matched;
        !matched
    });
    consumed
}

fn primary_event(input: &egui::InputState, pressed: bool) -> Option<Pos2> {
    let mut positions = input.events.iter().filter_map(|event| match event {
        egui::Event::PointerButton { pos, button: PointerButton::Primary, pressed: down, .. }
            if *down == pressed => Some(*pos),
        _ => None,
    });
    if pressed { positions.next_back() } else { positions.next() }
}

fn global_rect(response: &Response) -> Rect {
    response.ctx.layer_transform_to_global(response.layer_id)
        .map_or(response.interact_rect, |transform| transform * response.interact_rect)
}

const GROUP_ANCHOR: &str = "tool-group-anchor";
const HOLD: f64 = 0.4;
const PRESS_SLOP: f32 = 8.0;

#[derive(Clone, Copy)]
struct Press {
    id: Id,
    viewport: ViewportId,
    origin: Pos2,
    started: f64,
}

#[derive(Clone, Copy)]
struct Flyout {
    id: Id,
    viewport: ViewportId,
    face: Rect,
    menu: Rect,
    held: bool,
    focus_row: bool,
}

#[derive(Default)]
pub(crate) struct Interaction {
    press: Option<Press>,
    open: Option<Flyout>,
    pending_close: egui::ViewportIdMap<Id>,
    blocked: Option<(ViewportId, u64)>,
    pub(crate) screenshot_slot: Option<(&'static str, bool)>,
}

impl Interaction {
    pub fn is_open(&self, ctx: &Context) -> bool {
        self.open.is_some_and(|m| m.viewport == ctx.viewport_id() && Popup::is_id_open(ctx, m.id.with("flyout")))
    }

    pub fn reserved_shortcuts(&self, ctx: &Context) -> impl Fn(Modifiers, Key) -> bool + use<> {
        let open = self.is_open(ctx);
        // Shortcut dispatch runs before drawing Tools. Look up the focused face from
        // the last layout in this viewport, even if it has no popup.
        let (viewport, frame) = (ctx.viewport_id(), ctx.cumulative_frame_nr());
        let anchor_focused = ctx.memory(|m| m.focused()).is_some_and(|id| {
            ctx.data(|d| d.get_temp::<(ViewportId, u64)>(id.with(GROUP_ANCHOR)))
                .is_some_and(|(owner, seen)| owner == viewport && seen >= frame.saturating_sub(1))
        });
        move |modifiers, key| match key {
            Key::ArrowDown | Key::ArrowUp => open && !modifiers.any(),
            Key::Menu => anchor_focused && !modifiers.any(),
            Key::F10 => anchor_focused && modifiers.matches_exact(Modifiers::SHIFT),
            _ => false,
        }
    }

    pub fn blocks_stage(&mut self, ctx: &Context) -> bool {
        if let Some((viewport, frame)) = self.blocked
            && viewport == ctx.viewport_id()
        {
            if frame == ctx.cumulative_frame_nr() || ctx.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
                return true;
            }
            self.blocked = None;
        }
        self.is_open(ctx)
    }

    /// Layout changes can come from a different viewport than the popup.
    pub fn cancel(&mut self) {
        self.press = None;
        if let Some(menu) = self.open.take() {
            self.pending_close.insert(menu.viewport, menu.id);
        }
    }

    fn close(&mut self, ctx: &Context, menu: Flyout, restore: bool) {
        self.open = None;
        self.press = None;
        Popup::close_id(ctx, menu.id.with("flyout"));
        if restore {
            ctx.memory_mut(|m| m.request_focus(menu.id));
        }
    }

    /// Run before the stage and other Escape handlers.
    pub fn prepare(&mut self, ctx: &Context, cancel: bool) {
        if let Some(id) = self.pending_close.remove(&ctx.viewport_id()) {
            Popup::close_id(ctx, id.with("flyout"));
        }
        // egui clears popup memory for viewports that are no longer present.
        if !self.pending_close.is_empty() {
            ctx.input(|i| self.pending_close.retain(|id, _| i.raw.viewports.contains_key(id)));
        }
        let (focused, gone) = ctx.input(|i| (i.focused,
            i.pointer.latest_pos().is_none() && primary_event(i, false).is_none()));
        if self.press.is_some_and(|p| p.viewport == ctx.viewport_id())
            && (cancel || !focused || gone || ctx.input_mut(|i| consume_exact(i, Modifiers::NONE, Key::Escape)))
        {
            self.press = None;
        }
        let Some(menu) = self.open.filter(|m| m.viewport == ctx.viewport_id()) else { return };
        if cancel || (!focused && self.screenshot_slot.is_none()) || (menu.held && gone)
            || !Popup::is_id_open(ctx, menu.id.with("flyout"))
        {
            self.close(ctx, menu, false);
            return;
        }
        let (escape, tab) = ctx.input_mut(|i| {
            let escape = consume_exact(i, Modifiers::NONE, Key::Escape);
            let tab = if consume_exact(i, Modifiers::SHIFT, Key::Tab) {
                Some(egui::FocusDirection::Previous)
            } else if consume_exact(i, Modifiers::NONE, Key::Tab) {
                Some(egui::FocusDirection::Next)
            } else {
                None
            };
            (escape, tab)
        });
        if let Some(direction) = tab {
            // Restore the anchor before it registers for focus so egui can traverse from it.
            self.close(ctx, menu, true);
            ctx.memory_mut(|m| m.move_focus(direction));
            return;
        }
        let outside = !menu.held && ctx.input(|i| i.pointer.any_pressed() && i.pointer.press_origin()
            .is_some_and(|p| !menu.face.contains(p) && !menu.menu.contains(p)));
        if escape || outside {
            // Also keep a collapsed parent dock open for this same dismissal event.
            self.blocked = Some((ctx.viewport_id(), ctx.cumulative_frame_nr()));
            self.close(ctx, menu, true);
        }
    }

    pub fn finish_choice(&mut self, ctx: &Context) {
        if let Some(menu) = self.open.filter(|m| m.viewport == ctx.viewport_id()) {
            self.close(ctx, menu, true);
        }
    }

    pub fn dismissed_here(&self, ctx: &Context) -> bool {
        self.blocked == Some((ctx.viewport_id(), ctx.cumulative_frame_nr()))
    }

    fn open(&mut self, r: &Response, held: bool) {
        let ctx = &r.ctx;
        if let Some(menu) = self.open.filter(|menu| menu.viewport != ctx.viewport_id()) {
            self.cancel();
            ctx.request_repaint_of(menu.viewport);
        }
        Popup::open_id(ctx, r.id.with("flyout"));
        self.press = None;
        self.open = Some(Flyout {
            id: r.id, viewport: ctx.viewport_id(), face: global_rect(r), menu: Rect::NOTHING,
            held, focus_row: true,
        });
    }
}

/// The pinned Craft rail owns command activation and exposes no release over a tool row.
/// Keep the toolbar's existing egui controls and use an anchored egui popup for the choices.
pub(crate) fn button(app: &mut App, ui: &mut egui::Ui, slot: &Slot, area: Rect, align: RectAlign) -> Option<Rect> {
    let active = slot.tools.contains(&app.tool);
    let tool = if active { app.tool } else { slot.face(&app.prefs.tool_faces) };
    let grouped = slot.tools.len() > 1;
    let (_, rect) = ui.allocate_space(vec2(TOOL_BUTTON, TOOL_BUTTON));
    let id = ui.scope_id().with(("tool-slot", slot.id));
    let r = ui.interact(rect, id, Sense::click());
    #[cfg(test)]
    ui.ctx().data_mut(|d| d.insert_temp(Id::unique(("test_tool_face", slot.id)), (id, rect)));
    let ctx = ui.ctx().clone();
    let group_anchor = grouped && r.visible() && r.enabled() && r.interact_rect.is_positive();
    if group_anchor {
        let stamp = (ctx.viewport_id(), ctx.cumulative_frame_nr());
        ctx.data_mut(|d| d.insert_temp(id.with(GROUP_ANCHOR), stamp));
    }
    let expanded = |app: &App| app.tool_flyout.open.is_some_and(|m| m.id == id && m.viewport == ctx.viewport_id());
    let mark = Rect::from_min_max(rect.right_bottom() - vec2(13.0, 13.0), rect.right_bottom());
    let name = label(app, tool);
    let bg = if active { T.active } else if r.hovered() || expanded(app) { T.header } else { egui::Color32::TRANSPARENT };
    let tint = if active { T.on_active } else if r.hovered() { T.icon_hot } else { T.icon };
    ui.painter().rect_filled(rect, T.rc(), bg);
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(TOOL_ICON, TOOL_ICON)), crate::panels::tool_icon(tool), tint);
    if grouped {
        let p = rect.right_bottom() - vec2(3.0, 3.0);
        ui.painter().add(egui::Shape::convex_polygon(vec![p, p - vec2(7.0, 0.0), p - vec2(0.0, 7.0)], tint, egui::Stroke::NONE));
    }
    describe(ui, &r, app, tool, Role::Button, &name, active);
    if active {
        a11y::anchor(ui, a11y::Region::Tools, area, &r);
    }
    #[cfg(test)]
    if tool == Tool::Hand {
        ctx.data_mut(|data| data.insert_temp(Id::unique("test_hand_tool_rect"), rect));
    }
    if r.hovered() || r.has_focus() {
        crate::context_help::offer(app, &ctx, crate::context_help::Subject::Tool(tool));
    }
    if !expanded(app) && app.tool_flyout.press.is_none() {
        let hint = crate::i18n::t(tool.hint());
        let tip = if grouped { format!("{name}\n{hint}\n{}", tr!("Hold or open the tool menu for more tools.")) }
            else { format!("{name}\n{hint}") };
        r.clone().on_hover_text(tip);
    }

    let select = if grouped {
        if let Some((slot_id, open_menu)) = app.tool_flyout.screenshot_slot
            && slot_id == slot.id && !expanded(app) && ctx.cumulative_frame_nr() > 3
            && r.visible() && r.interact_rect.is_positive()
        {
            if open_menu {
                app.tool_flyout.open(&r, false);
            } else {
                r.request_focus();
            }
        }
        let select = group_input(app, &r, mark, expanded(app));
        let open = expanded(app);
        ctx.accesskit_node_builder(id, |node| {
            node.set_has_popup(egui::accesskit::HasPopup::Menu);
            node.set_expanded(open);
            node.add_action(if open { Action::Collapse } else { Action::Expand });
        });
        if open {
            menu(app, ui, &r, slot, align);
        }
        select
    } else {
        r.clicked()
    };
    if select {
        app.choose_tool(tool);
        if r.double_clicked() {
            match tool {
                Tool::Hand => app.view.fit = true,
                Tool::Eraser => crate::erasertool::erase_everything(app),
                _ => {}
            }
        }
    }
    group_anchor.then(|| global_rect(&r))
}

fn group_input(app: &mut App, r: &Response, mark: Rect, open: bool) -> bool {
    let ctx = &r.ctx;
    let focused = r.has_focus();
    let (expand, collapse, pressed_at, down, pointer, now) = ctx.input_mut(|i| {
        let expand = i.has_accesskit_action_request(r.id, Action::Expand);
        let collapse = i.has_accesskit_action_request(r.id, Action::Collapse);
        i.consume_accesskit_action_requests(r.id, |req| matches!(req.action, Action::Expand | Action::Collapse));
        let key = focused && (consume_exact(i, Modifiers::NONE, Key::Menu) || consume_exact(i, Modifiers::SHIFT, Key::F10));
        // Motion and the press can arrive together. Anchor the hold where the press actually
        // landed, as egui does for hit testing, and use subsequent motion only for cancellation.
        let pressed_at = primary_event(i, true);
        let down = i.pointer.primary_down();
        let pointer = if down { i.pointer.latest_pos() } else { primary_event(i, false).or_else(|| i.pointer.latest_pos()) };
        (expand || key, collapse, pressed_at, down, pointer, i.time)
    });
    let to_local = ctx.layer_transform_from_global(r.layer_id).unwrap_or_default();
    let pressed_at = pressed_at.map(|pos| to_local * pos);
    let pointer = pointer.map(|pos| to_local * pos);
    if collapse && open && let Some(menu) = app.tool_flyout.open {
        app.tool_flyout.close(ctx, menu, true);
        return false;
    }
    if !r.enabled() || !r.visible() || !r.interact_rect.is_positive() || !ctx.input(|i| i.focused) {
        return false;
    }
    let click = r.clicked_by(PointerButton::Primary);
    if expand || r.secondary_clicked() {
        app.tool_flyout.open(r, false);
        return false;
    }
    if open {
        return false;
    }
    // The corner is part of the hold target. A short click there still explicitly opens the menu.
    if down && r.is_pointer_button_down_on() && let Some(origin) = pressed_at {
        app.tool_flyout.press = Some(Press { id: r.id, viewport: ctx.viewport_id(), origin, started: now });
    }
    let mut click_origin = pressed_at;
    if let Some(p) = app.tool_flyout.press.filter(|p| p.id == r.id && p.viewport == ctx.viewport_id()) {
        if !r.interact_rect.contains(p.origin) || pointer.is_none_or(|at| at.distance(p.origin) > PRESS_SLOP) {
            app.tool_flyout.press = None;
            return false;
        }
        let remaining = p.started + HOLD - now;
        if down {
            if remaining <= 0.0 {
                app.tool_flyout.open(r, true);
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(remaining));
            }
            return false;
        }
        app.tool_flyout.press = None;
        if remaining <= 0.0 {
            return false;
        }
        click_origin = Some(p.origin);
    }
    if click && let Some(origin) = click_origin {
        if mark.contains(origin) && pointer.is_some_and(|at| mark.contains(at)) {
            app.tool_flyout.open(r, false);
            return false;
        }
        return true;
    }
    // Keyboard and AccessKit clicks have no pointer press.
    r.clicked() && !click
}

fn label(app: &App, tool: Tool) -> String {
    a11y::with_key(&tr!("{tool} tool", tool = crate::i18n::t(tool.label())), app.keymap.primary(keymap::tool_id(tool)))
}

fn describe(ui: &egui::Ui, r: &Response, app: &App, tool: Tool, role: Role, name: &str, selected: bool) {
    a11y::control_info(r, role, name, Some(selected));
    let ctx = ui.ctx();
    if r.has_focus() || (app.tool_flyout.screenshot_slot.is_some() && ctx.memory(|m| m.has_focus(r.id))) {
        // A scroll area can clip right at the first row or through a partly visible face.
        let outline = r.interact_rect.shrink(2.0);
        if outline.width() > 4.0 && outline.height() > 4.0 {
            ui.painter().rect_stroke(outline, T.rc(), egui::Stroke::new(2.0, T.accent), egui::StrokeKind::Inside);
            if role == Role::Button && selected && crate::theme::contrast(T.accent, T.active) < 3.0 {
                // High contrast uses the same yellow for the selected face and the focus accent.
                ui.painter().rect_stroke(outline, T.rc(), egui::Stroke::new(1.0, T.on_active), egui::StrokeKind::Inside);
            }
        }
    }
    if let Some(key) = app.keymap.primary(keymap::tool_id(tool)) {
        ui.ctx().accesskit_node_builder(r.id, |node| node.set_keyboard_shortcut(platform::shortcut_label(key)));
    }
}

fn menu(app: &mut App, ui: &mut egui::Ui, face: &Response, slot: &Slot, align: RectAlign) {
    let Some(mut open) = app.tool_flyout.open else { return };
    let ctx = ui.ctx();
    if !face.visible() || !face.interact_rect.is_positive() || !face.enabled() || !Popup::is_id_open(ctx, face.id.with("flyout")) {
        app.tool_flyout.close(ctx, open, false);
        return;
    }
    open.face = global_rect(face);
    let (release, pointer, step) = ui.input_mut(|i| {
        let step = if consume_exact(i, Modifiers::NONE, Key::ArrowDown) { 1 }
            else if consume_exact(i, Modifiers::NONE, Key::ArrowUp) { -1 } else { 0 };
        (if open.held { primary_event(i, false) } else { None }, i.pointer.latest_pos(), step)
    });
    let mut selected = None;
    let mut rows = Vec::with_capacity(slot.tools.len());
    let bounds = ctx.content_rect();
    let width = (bounds.width() - 24.0).clamp(56.0, 270.0);
    let shown = Popup::from_response(face).id(face.id.with("flyout"))
        .open_memory(None).close_behavior(egui::PopupCloseBehavior::IgnoreClicks).swallow_outside_press(true)
        .kind(egui::PopupKind::Menu).accessible_name(tr!("Choose a tool"))
        .align(align).width(width).max_height_from_constrain(true)
        .show(|ui| {
            ui.set_width(width);
            let height = ui.available_height().min((bounds.height() - 32.0).max(28.0));
            egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                for &tool in slot.tools {
                    let r = menu_row(app, ui, tool, open.held, pointer);
                    let chose_row = if open.held {
                        release.is_some_and(|p| !open.face.contains(p) && global_rect(&r).contains(p))
                    } else {
                        r.clicked()
                    };
                    if chose_row {
                        selected = Some(tool);
                    }
                    rows.push(r);
                }
            });
        });
    if let Some(shown) = shown {
        open.menu = shown.response.rect;
    }
    if let Some(tool) = selected {
        app.tool_flyout.close(ctx, open, true);
        app.choose_tool(tool);
    } else if release.is_some() || !Popup::is_id_open(ctx, open.id.with("flyout")) {
        app.tool_flyout.close(ctx, open, true);
    } else {
        let focused = rows.iter().position(Response::has_focus);
        let start = slot.tools.iter().position(|&t| t == app.tool).unwrap_or(0);
        if !rows.is_empty() && (open.focus_row || step != 0) {
            let at = (focused.unwrap_or(start) as isize + step).rem_euclid(rows.len() as isize) as usize;
            ctx.memory_mut(|m| m.request_focus_with_filter(rows[at].id, egui::EventFilter {
                tab: true, vertical_arrows: true, horizontal_arrows: true, escape: true,
            }));
            rows[at].scroll_to_me(None);
        }
        open.focus_row = rows.iter().all(|r| !r.visible());
        app.tool_flyout.open = Some(open);
    }
}

fn menu_row(app: &mut App, ui: &mut egui::Ui, tool: Tool, held: bool, pointer: Option<Pos2>) -> Response {
    let name = label(app, tool);
    let colour = crate::theme::color(Type::Body);
    let width = ui.available_width();
    let title = ui.painter().layout(name.clone(), crate::theme::font(Type::Body), colour, (width - 54.0).max(16.0));
    let (rect, r) = ui.allocate_exact_size(vec2(width, (title.size().y + 8.0).max(28.0)), Sense::click());
    let active = app.tool == tool;
    if r.hovered() || r.has_focus() || (held && pointer.is_some_and(|p| global_rect(&r).contains(p))) {
        ui.painter().rect_filled(rect, T.rc(), T.header);
    }
    if active {
        let at = rect.left_center() + vec2(9.0, 0.0);
        ui.painter().add(egui::Shape::line(vec![at - vec2(4.0, 0.0), at + vec2(-1.0, 3.0), at + vec2(5.0, -4.0)], egui::Stroke::new(1.5, colour)));
    }
    icons::paint(ui.painter(), Rect::from_center_size(rect.left_center() + vec2(31.0, 0.0), vec2(TOOL_ICON, TOOL_ICON)), crate::panels::tool_icon(tool), T.icon);
    ui.painter().galley(rect.left_center() + vec2(46.0, -title.size().y * 0.5), title, colour);
    describe(ui, &r, app, tool, Role::MenuItem, &name, active);
    #[cfg(test)]
    ui.ctx().data_mut(|d| d.insert_temp(Id::unique(("test_tool_row", keymap::tool_id(tool))), (r.id, rect)));
    if r.hovered() || r.has_focus() {
        crate::context_help::offer(app, ui.ctx(), crate::context_help::Subject::Tool(tool));
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, RawInput, pos2};

    struct Harness {
        ctx: Context,
        app: App,
        time: f64,
        rect: Rect,
        flow: Option<crate::panels::ToolFlow>,
        native_shortcuts: bool,
        shapes: Vec<egui::epaint::ClippedShape>,
    }

    impl Harness {
        fn new(screen: egui::Vec2) -> Self {
            let ctx = Context::default();
            ctx.enable_accesskit();
            let app = App::with_context(&ctx, anicraft_engine::Session::default(), Some("unused.png".into()));
            Self { ctx, app, time: 0.0, rect: Rect::from_min_size(Pos2::ZERO, screen), flow: None, native_shortcuts: false, shapes: Vec::new() }
        }

        fn frame(&mut self, delay: f64, events: Vec<Event>) -> egui::accesskit::TreeUpdate {
            self.time += delay;
            let raw = RawInput { screen_rect: Some(self.rect), time: Some(self.time), events, ..Default::default() };
            let mut out = self.ctx.run_ui(raw, |ui| {
                if let Some(flow) = self.flow {
                    self.app.tool_flyout.prepare(ui.ctx(), false);
                    if self.native_shortcuts {
                        let shortcuts = self.app.shortcuts.clone();
                        crate::dock_float::tools_shortcut(&mut self.app, ui, &shortcuts);
                    }
                    crate::panels::tools(&mut self.app, ui, flow);
                } else {
                    self.app.frame(ui);
                }
            });
            out.textures_delta.clear();
            self.shapes = out.shapes;
            out.platform_output.accesskit_update.expect("Accessibility is enabled")
        }

        fn face(&self, slot: &'static str) -> (Id, Rect) {
            self.ctx.data(|d| d.get_temp(Id::unique(("test_tool_face", slot)))).expect("face drawn")
        }

        fn row(&self, tool: Tool) -> (Id, Rect) {
            self.ctx.data(|d| d.get_temp(Id::unique(("test_tool_row", keymap::tool_id(tool))))).expect("row drawn")
        }

        fn pointer(&mut self, pos: Pos2, pressed: bool) {
            self.frame(0.025, vec![Event::PointerMoved(pos), Event::PointerButton {
                pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            }]);
        }

        fn key(&mut self, key: Key, modifiers: Modifiers) -> egui::accesskit::TreeUpdate {
            self.frame(0.025, vec![Event::ModifiersChanged(modifiers), Event::Key {
                key, physical_key: Some(key), pressed: true, repeat: false, modifiers,
            }])
        }
    }

    #[test]
    fn holding_opens_without_switching_and_release_over_a_row_picks_it_once() {
        let mut h = Harness::new(vec2(1390.0, 960.0));
        h.app.choose_tool(Tool::Text);
        h.frame(0.01, vec![]);
        h.frame(0.01, vec![]);
        let (id, rect) = h.face("selection");
        h.pointer(rect.center(), true);
        h.pointer(rect.center(), false);
        assert_eq!(h.app.tool, Tool::Select, "ordinary clicks select the displayed tool");
        h.app.choose_tool(Tool::Text);
        h.pointer(rect.center(), true);
        h.frame(HOLD * 1.2, vec![]);
        assert_eq!(h.app.tool, Tool::Text);
        let (_, row) = h.row(Tool::Subselect);
        h.pointer(row.center(), false);
        assert_eq!(h.app.tool, Tool::Subselect);
        assert!(!h.app.tool_flyout.is_open(&h.ctx));
        assert_eq!(h.ctx.memory(|m| m.focused()), Some(id));
        let (_, rect) = h.face("selection");
        h.app.choose_tool(Tool::Text);
        for release in [rect.center(), h.app.stage_cache.canvas.center()] {
            h.pointer(rect.center(), true);
            h.frame(HOLD * 1.2, vec![]);
            assert!(h.app.tool_flyout.is_open(&h.ctx));
            h.pointer(release, false);
            assert!(!h.app.tool_flyout.is_open(&h.ctx));
            assert_eq!(h.app.tool, Tool::Text, "a release away from the choices preserves the tool");
            assert_eq!(h.ctx.memory(|m| m.focused()), Some(id));
        }
    }

    #[test]
    fn held_release_targets_its_event_position_before_later_motion() {
        held_release(|h| Event::PointerMoved(h.row(Tool::Select).1.center()));
    }

    #[test]
    fn held_touch_release_is_processed_before_pointer_gone() {
        held_release(|_| Event::PointerGone);
    }

    #[test]
    fn a_held_flyout_cancels_when_the_pointer_vanishes_without_a_release() {
        let mut h = Harness::new(vec2(1390.0, 960.0));
        h.app.choose_tool(Tool::Text);
        h.frame(0.025, vec![]);
        let (id, face) = h.face("selection");
        h.pointer(face.center(), true);
        h.frame(HOLD * 1.2, vec![]);
        let (_, row) = h.row(Tool::Subselect);
        h.frame(0.025, vec![Event::PointerGone]);
        assert!(!h.app.tool_flyout.is_open(&h.ctx));
        assert!(!Popup::is_id_open(&h.ctx, id.with("flyout")));
        h.pointer(row.center(), false);
        assert_eq!(h.app.tool, Tool::Text);
    }

    fn held_release(after: impl FnOnce(&Harness) -> Event) {
        let mut h = Harness::new(vec2(1390.0, 960.0));
        h.app.choose_tool(Tool::Text);
        h.frame(0.025, vec![]);
        let (_, face) = h.face("selection");
        h.pointer(face.center(), true);
        h.frame(HOLD * 1.2, vec![]);
        let (_, row) = h.row(Tool::Subselect);
        let mut events = vec![Event::PointerMoved(row.center()), Event::PointerButton {
            pos: row.center(), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE,
        }];
        events.push(after(&h));
        h.frame(0.025, events);
        assert_eq!(h.app.tool, Tool::Subselect);
        assert!(!h.app.tool_flyout.is_open(&h.ctx));
    }

    #[test]
    fn stage_dismissal_keeps_an_unfinished_pen_path_unchanged() {
        let mut h = Harness::new(vec2(1390.0, 960.0));
        h.app.choose_tool(Tool::Pen);
        h.frame(0.025, vec![]);
        let a = anicraft_engine::geom::Vec2::new(20.0, 30.0);
        let b = anicraft_engine::geom::Vec2::new(80.0, 40.0);
        let knots = vec![[a; 3], [b; 3]];
        h.app.pen = Some(crate::pathtools::PenPath { knots: knots.clone(), ..Default::default() });
        let (id, _) = h.face("selection");
        h.ctx.memory_mut(|m| m.request_focus(id));
        h.key(Key::Menu, Modifiers::NONE);
        assert!(h.app.tool_flyout.is_open(&h.ctx));
        let canvas = h.app.stage_cache.canvas;
        let at = canvas.center();
        h.frame(0.025, vec![Event::PointerMoved(at)]);
        h.pointer(at, true);
        h.pointer(at, false);
        assert_eq!(h.app.pen.as_ref().unwrap().knots, knots);
        let another = at + vec2(70.0, 0.0);
        h.frame(0.025, vec![Event::PointerMoved(another)]);
        h.pointer(another, true);
        h.pointer(another, false);
        let pen = h.app.pen.as_ref().unwrap();
        assert_eq!(pen.knots.len(), knots.len() + 1);
        assert!(!pen.dragging, "the ordinary release still completes the Pen gesture");
    }

    #[test]
    fn pen_ignores_blocked_raw_presses_but_still_processes_releases() {
        let mut h = Harness::new(vec2(420.0, 300.0));
        h.app.choose_tool(Tool::Pen);
        let at = h.rect.center();
        let canvas = Rect::from_center_size(at, vec2(200.0, 150.0));
        let frame = |app: &mut App, pressed: Option<bool>, blocked| {
            let mut events = vec![Event::PointerMoved(at)];
            if let Some(pressed) = pressed {
                events.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            }
            let raw = RawInput { screen_rect: Some(h.rect), events, ..Default::default() };
            h.ctx.run_ui(raw, |ui| {
                let mut response = ui.allocate_rect(canvas, Sense::hover());
                // Deliver the raw hover even when egui would suppress it during a press.
                response.flags.insert(egui::response::Flags::HOVERED);
                crate::pathtools::pen_input(app, ui, &response, crate::pathtools::Xf { origin: Pos2::ZERO, zoom: 1.0 }, blocked);
            }).textures_delta.clear();
        };
        frame(&mut h.app, None, true);
        frame(&mut h.app, Some(true), true);
        assert!(h.app.pen.is_none());
        frame(&mut h.app, Some(false), true);
        frame(&mut h.app, Some(true), false);
        assert!(h.app.pen.as_ref().unwrap().dragging);
        frame(&mut h.app, Some(false), true);
        let pen = h.app.pen.as_ref().unwrap();
        assert!(!pen.dragging);
        assert_eq!(pen.knots.len(), 1);
    }

    #[test]
    fn the_active_group_face_names_the_tool_actually_in_use() {
        let mut h = Harness::new(vec2(1390.0, 960.0));
        h.app.prefs = crate::prefs::Prefs::from_json(r#"{"tool_faces":{"selection":"tool.subselection","transform":"tool.width"}}"#);
        assert_eq!(h.app.tool, Tool::Select);
        for (slot, active, remembered) in [
            ("selection", Tool::Select, Tool::Subselect),
            ("transform", Tool::Transform, Tool::Width),
        ] {
            h.app.tool = active;
            let tree = h.frame(0.025, vec![]);
            let (face, _) = h.face(slot);
            let node = tree.nodes.iter().find(|(id, _)| id.0 == face.value()).unwrap();
            assert_eq!(node.1.label(), Some(label(&h.app, active).as_str()));
            assert_eq!(SLOTS.iter().find(|s| s.id == slot).unwrap().face(&h.app.prefs.tool_faces), remembered);
        }
    }

    #[test]
    fn closed_docked_group_reserves_menu_opening_chords() {
        check_closed_group_shortcuts(false);
    }

    #[test]
    fn closed_native_floating_group_reserves_menu_opening_chords() {
        check_closed_group_shortcuts(true);
    }

    fn check_closed_group_shortcuts(native: bool) {
        for (binding, key, modifiers) in [("Shift+F10", Key::F10, Modifiers::SHIFT), ("Menu", Key::Menu, Modifiers::NONE)] {
            let mut h = Harness::new(vec2(1390.0, 960.0));
            if native {
                h.flow = Some(crate::panels::ToolFlow::Column);
                h.native_shortcuts = true;
            }
            h.app.prefs.shortcuts.insert("tool.brush".into(), vec![binding.into()]);
            h.app.apply_prefs(&h.ctx);
            h.frame(0.025, vec![]);
            let (group, _) = h.face("selection");
            h.ctx.memory_mut(|m| m.request_focus(group));
            assert!(!h.app.tool_flyout.is_open(&h.ctx));
            h.key(key, modifiers);
            assert_eq!(h.app.tool, Tool::Select, "{binding} should open the focused group");
            assert!(h.app.tool_flyout.is_open(&h.ctx));
            assert_eq!(h.ctx.memory(|m| m.focused()), Some(h.row(Tool::Select).0));

            h.key(Key::Escape, Modifiers::NONE);
            assert!(!h.app.tool_flyout.is_open(&h.ctx));
            assert_eq!(h.ctx.memory(|m| m.focused()), Some(group));

            h.key(key, modifiers | Modifiers::ALT);
            assert!(!h.app.tool_flyout.is_open(&h.ctx), "extra modifiers do not open a flyout");

            h.app.choose_tool(Tool::Select);
            let (singleton, _) = h.face("lasso");
            h.ctx.memory_mut(|m| m.request_focus(singleton));
            h.key(key, modifiers);
            assert_eq!(h.app.tool, Tool::Brush, "{binding} still runs outside grouped focus");
            assert!(!h.app.tool_flyout.is_open(&h.ctx));
        }
    }

    #[test]
    fn modified_navigation_keys_still_run_live_bindings_with_a_flyout_open() {
        let mut h = Harness::new(vec2(1390.0, 960.0));
        h.app.shortcuts.push((Modifiers::SHIFT, Key::ArrowDown, "tool.brush"));
        h.frame(0.025, vec![]);
        let (id, _) = h.face("selection");
        h.ctx.memory_mut(|m| m.request_focus(id));
        h.key(Key::Menu, Modifiers::NONE);
        assert!(h.app.tool_flyout.is_open(&h.ctx));
        h.key(Key::ArrowDown, Modifiers::SHIFT);
        assert_eq!(h.app.tool, Tool::Brush);
    }

    #[test]
    fn a_prior_error_does_not_silence_a_tool_shortcut() {
        let mut h = Harness::new(vec2(1390.0, 960.0));
        h.app.status_err("Earlier error");
        h.frame(0.025, vec![]);
        let tree = h.key(Key::B, Modifiers::NONE);
        assert_eq!(h.app.tool, Tool::Brush);
        let status = h.app.status.as_ref().unwrap();
        assert_eq!(status.text, "Brush tool selected");
        assert!(!status.error);
        assert!(tree.nodes.iter().any(|(_, node)| node.live() == Some(egui::accesskit::Live::Polite)
            && node.value() == Some(status.text.as_str())));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn failed_face_save_is_retried_on_reselection_but_a_saved_face_needs_no_write() {
        let mut h = Harness::new(vec2(1390.0, 960.0));
        let profile = crate::prefs::TempProfile::new("tool-face-retry");
        let prefs = profile.dir.join("prefs.json");
        let temporary_file = profile.dir.join("prefs.json.tmp");
        h.app.shot = None;
        std::fs::create_dir(&temporary_file).unwrap();
        h.app.choose_tool(Tool::Subselect);
        assert!(h.app.status.as_ref().unwrap().error);
        h.app.keyboard_tool(&h.ctx, Tool::Brush);
        assert_eq!(h.app.status.as_ref().unwrap().text, "Brush tool selected");
        assert!(!prefs.exists(), "a singleton shortcut does not retry an unrelated face");
        std::fs::remove_dir(&temporary_file).unwrap();
        h.app.choose_tool(Tool::Subselect);
        let saved = crate::prefs::Prefs::from_json(&std::fs::read_to_string(prefs).unwrap());
        assert_eq!(SLOTS[0].face(&saved.tool_faces), Tool::Subselect);
        std::fs::create_dir(&temporary_file).unwrap();
        h.app.status = None;
        h.app.choose_tool(Tool::Subselect);
        assert!(h.app.status.is_none(), "selecting a saved face does not try another write");

        h.app.choose_tool(Tool::Select);
        assert!(h.app.status.as_ref().unwrap().error);
        std::fs::remove_dir(&temporary_file).unwrap();
        assert!(h.app.save_prefs(), "another preference write saves the pending face too");
        std::fs::create_dir(&temporary_file).unwrap();
        h.app.status = None;
        h.app.choose_tool(Tool::Select);
        assert!(h.app.status.is_none(), "the other preference write cleared the pending face");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn edit_path_keeps_the_preference_write_error_and_enters_subselection() {
        let mut h = Harness::new(vec2(1390.0, 960.0));
        h.app.open_panel(Some("pathedit"));
        h.app.tool = Tool::Select;
        let tree = h.frame(0.025, vec![]);
        let button = tree.nodes.iter().find(|(_, n)| n.label() == Some("Edit Path")).unwrap().0;
        let profile = crate::prefs::TempProfile::new("edit-path-save");
        std::fs::create_dir(profile.dir.join("prefs.json.tmp")).unwrap();
        h.app.shot = None;
        h.frame(0.025, vec![Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
            action: Action::Click, target_tree: egui::accesskit::TreeId::ROOT, target_node: button, data: None,
        })]);
        assert_eq!(h.app.tool, Tool::Subselect);
        let status = h.app.status.as_ref().unwrap();
        assert!(status.error && status.text.starts_with("Could not save preferences"));
    }

    #[test]
    fn native_tools_shortcuts_leave_array_preview_and_remembered_faces_alone() {
        let mut h = Harness::new(vec2(1390.0, 960.0));
        crate::array_panel::screenshot(&mut h.app, "array");
        assert!(h.app.s.array_preview_active());
        let tool = h.app.tool;
        let saved = h.app.prefs.tool_faces.clone();
        let shortcuts = h.app.shortcuts.clone();
        let raw = RawInput { events: vec![Event::Key {
            key: Key::A, physical_key: Some(Key::A), pressed: true, repeat: false, modifiers: Modifiers::NONE,
        }], ..Default::default() };
        h.ctx.run_ui(raw, |ui| crate::dock_float::tools_shortcut(&mut h.app, ui, &shortcuts)).textures_delta.clear();
        assert_eq!(h.app.tool, tool);
        assert_eq!(h.app.prefs.tool_faces, saved);
    }

    #[test]
    fn floating_placement_keeps_the_menu_and_redocking_closes_it() {
        use crate::dock::{Panel, Target};
        use crate::dock_ui::{Act, apply};
        let mut h = Harness::new(vec2(1390.0, 960.0));
        h.app.dock_view.inside = true;
        h.app.dock.move_to(Panel::Tools, Target::Float(Some([220.0, 180.0])));
        let window = h.app.dock.floating.last().unwrap().id;
        h.app.dock_changed();
        for _ in 0..4 {
            h.frame(0.025, vec![]);
        }
        let (id, _) = h.face("selection");
        h.ctx.memory_mut(|m| m.request_focus(id));
        h.key(Key::Menu, Modifiers::NONE);
        assert!(Popup::is_id_open(&h.ctx, id.with("flyout")));
        apply(&mut h.app, vec![Act::Placed(window, [250.0, 210.0], [300.0, 490.0])]);
        assert_eq!(h.app.prefs.workspaces.layout().floating.last().unwrap().at, Some([250.0, 210.0]));
        assert!(h.app.tool_flyout.is_open(&h.ctx));
        apply(&mut h.app, vec![Act::DockBackWindow(window)]);
        h.frame(0.025, vec![]);
        assert!(!h.app.tool_flyout.is_open(&h.ctx));
        assert!(!Popup::is_id_open(&h.ctx, id.with("flyout")));
    }

    #[test]
    fn a_press_on_another_group_transfers_the_hold_in_either_direction() {
        let mut h = Harness::new(vec2(1390.0, 960.0));
        h.app.choose_tool(Tool::Text);
        h.frame(0.025, vec![]);
        h.frame(0.025, vec![]);
        for (from, to, member) in [
            ("selection", "transform", Tool::Width),
            ("transform", "selection", Tool::Subselect),
        ] {
            let (source, face) = h.face(from);
            let (destination, other) = h.face(to);
            let corner = face.right_bottom() - vec2(5.0, 5.0);
            h.pointer(corner, true);
            h.pointer(corner, false);
            h.frame(0.025, vec![]);
            assert_eq!(h.app.tool_flyout.open.map(|m| m.id), Some(source));
            let active = h.app.tool;
            h.pointer(other.center(), true);
            assert!(!h.app.tool_flyout.is_open(&h.ctx));
            h.frame(HOLD * 1.2, vec![]);
            assert_eq!(h.app.tool_flyout.open.map(|m| m.id), Some(destination));
            assert_eq!(h.app.tool, active);
            let (_, row) = h.row(member);
            h.pointer(row.center(), false);
            assert_eq!(h.app.tool, member);
        }
    }

    #[test]
    fn fresh_hold_also_opens_from_the_corner_indicator() {
        let mut h = Harness::new(vec2(1390.0, 960.0));
        h.app.choose_tool(Tool::Text);
        for _ in 0..3 {
            h.frame(0.025, vec![]);
        }
        let (id, face) = h.face("selection");
        let corner = face.right_bottom() - vec2(6.0, 6.0);
        h.pointer(corner, true);
        h.frame(HOLD * 1.2, vec![]);
        assert_eq!(h.app.tool_flyout.open.map(|flyout| flyout.id), Some(id));
        h.pointer(corner, false);
        assert!(!h.app.tool_flyout.is_open(&h.ctx));
        assert_eq!(h.app.tool, Tool::Text);
        h.pointer(corner, true);
        h.pointer(corner, false);
        assert!(h.app.tool_flyout.is_open(&h.ctx), "a short corner click is explicit");
    }

    #[test]
    fn fresh_hold_uses_the_primary_press_position_when_motion_shares_its_frame() {
        let mut h = Harness::new(vec2(1390.0, 960.0));
        for _ in 0..3 {
            h.frame(0.025, vec![]);
        }
        let (id, face) = h.face("selection");
        let press = face.right_bottom() - vec2(14.0, 6.0);
        let moved = press + vec2(2.0, 0.0);
        h.frame(0.025, vec![
            Event::PointerMoved(press),
            Event::PointerButton { pos: press, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
            Event::PointerMoved(moved),
        ]);
        h.frame(HOLD * 1.2, vec![]);
        assert_eq!(h.app.tool_flyout.open.map(|flyout| flyout.id), Some(id), "motion inside the slop must not lose the press");
    }

    #[test]
    fn fresh_hold_after_layout_changes_and_scrolling_targets_the_visible_button() {
        use crate::dock::{Panel, Side, Target};
        let mut h = Harness::new(vec2(1000.0, 650.0));
        h.app.dock_view.inside = true;
        for target in [Target::Float(Some([220.0, 180.0])), Target::Bar(Side::Left)] {
            h.app.dock.move_to(Panel::Tools, target);
            h.app.dock_changed();
            for _ in 0..4 {
                h.frame(0.025, vec![]);
            }
            let (id, face) = h.face("selection");
            h.pointer(face.center(), true);
            h.frame(HOLD * 1.2, vec![]);
            assert_eq!(h.app.tool_flyout.open.map(|flyout| flyout.id), Some(id));
            h.pointer(face.center(), false);
        }
        let (_, before) = h.face("transform");
        h.frame(0.025, vec![Event::PointerMoved(before.center()), Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -10.0), modifiers: Modifiers::NONE,
            phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
        }]);
        h.frame(0.025, vec![]);
        let (id, face) = h.face("transform");
        assert!(face.top() < before.top(), "the wheel scrolled the bar");
        h.pointer(face.center(), true);
        h.frame(HOLD * 1.2, vec![]);
        assert_eq!(h.app.tool_flyout.open.map(|flyout| flyout.id), Some(id));
    }

    #[test]
    fn keyboard_menu_uses_real_focus_and_remapped_shortcuts_update_the_remembered_face() {
        let mut h = Harness::new(vec2(1390.0, 960.0));
        h.app.prefs.shortcuts.insert("tool.subselection".into(), vec!["Shift+J".into()]);
        h.app.apply_prefs(&h.ctx);
        h.frame(0.01, vec![]);
        let (face, _) = h.face("selection");
        h.ctx.memory_mut(|m| m.request_focus(face));
        h.key(Key::Menu, Modifiers::NONE);
        let (first, _) = h.row(Tool::Select);
        assert_eq!(h.ctx.memory(|m| m.focused()), Some(first));
        let tree = h.key(Key::ArrowDown, Modifiers::NONE);
        let (second, _) = h.row(Tool::Subselect);
        assert_eq!(h.ctx.memory(|m| m.focused()), Some(second));
        assert!(tree.nodes.iter().any(|(_, n)| n.role() == egui::accesskit::Role::MenuItem
            && n.keyboard_shortcut().is_some_and(|k| k.contains('J'))));
        h.key(Key::Enter, Modifiers::NONE);
        assert_eq!(h.app.tool, Tool::Subselect);
        assert_eq!(h.ctx.memory(|m| m.focused()), Some(face));
        let (next_face, _) = h.face("transform");
        h.key(Key::F10, Modifiers::SHIFT);
        assert!(h.app.tool_flyout.is_open(&h.ctx));
        h.key(Key::Tab, Modifiers::NONE);
        assert!(!h.app.tool_flyout.is_open(&h.ctx));
        assert_eq!(h.ctx.memory(|m| m.focused()), Some(next_face));
        h.key(Key::F10, Modifiers::SHIFT);
        h.key(Key::Tab, Modifiers::SHIFT);
        h.frame(0.025, vec![]);
        assert!(!h.app.tool_flyout.is_open(&h.ctx));
        assert_eq!(h.ctx.memory(|m| m.focused()), Some(face));
        h.key(Key::V, Modifiers::NONE);
        h.key(Key::J, Modifiers::SHIFT);
        h.key(Key::B, Modifiers::NONE);
        assert_eq!(h.app.tool, Tool::Brush);
        let prefs = crate::prefs::Prefs::from_json(&serde_json::to_string(&h.app.prefs).unwrap());
        assert_eq!(SLOTS[0].face(&prefs.tool_faces), Tool::Subselect);
    }

    #[test]
    fn opening_a_tool_menu_leaves_an_unfinished_pen_path_alone() {
        let mut h = Harness::new(vec2(1390.0, 960.0));
        h.app.choose_tool(Tool::Pen);
        h.frame(0.01, vec![]);
        let a = anicraft_engine::geom::Vec2::new(20.0, 30.0);
        let b = anicraft_engine::geom::Vec2::new(80.0, 40.0);
        h.app.pen = Some(crate::pathtools::PenPath { knots: vec![[a; 3], [b; 3]], ..Default::default() });
        let (_, face) = h.face("selection");
        h.pointer(face.center(), true);
        h.frame(HOLD * 1.2, vec![]);
        assert_eq!(h.app.tool, Tool::Pen);
        assert!(h.app.pen.is_some());
        let (_, row) = h.row(Tool::Subselect);
        h.pointer(row.center(), false);
        h.frame(0.025, vec![]);
        assert_eq!(h.app.tool, Tool::Subselect);
        assert!(h.app.pen.is_none(), "choosing the new tool still finishes the Pen path");
    }

    #[test]
    fn dismissing_a_tool_menu_over_artwork_does_not_draw() {
        let mut h = Harness::new(vec2(1390.0, 960.0));
        h.app.choose_tool(Tool::Brush);
        h.frame(0.01, vec![]);
        h.frame(0.01, vec![]);
        let (_, r) = h.face("selection");
        let corner = r.right_bottom() - vec2(5.0, 5.0);
        h.pointer(corner, true);
        h.pointer(corner, false);
        assert!(h.app.tool_flyout.is_open(&h.ctx));
        let at = h.app.stage_cache.canvas.center();
        let state = h.app.s.state;
        h.pointer(at, true);
        h.pointer(at, false);
        h.frame(0.025, vec![]);
        assert_eq!(h.app.tool, Tool::Brush);
        assert_eq!(h.app.s.state, state);
        assert!(!h.app.tool_flyout.is_open(&h.ctx));

        h.pointer(r.center(), true);
        h.frame(HOLD * 1.2, vec![]);
        assert!(h.app.tool_flyout.is_open(&h.ctx));
        h.ctx.run_ui(RawInput {
            screen_rect: Some(h.rect), time: Some(h.time + 0.025), focused: false, ..Default::default()
        }, |ui| h.app.frame(ui)).textures_delta.clear();
        assert!(!h.app.tool_flyout.is_open(&h.ctx));
        h.time += 0.025;
        h.pointer(r.center(), false);
        assert_eq!(h.app.tool, Tool::Brush, "the release after a blur does not select a tool");
    }

    #[test]
    fn the_focus_stroke_stays_inside_the_toolbar_and_popup_clips_at_multiple_scales() {
        for scale in [1.0, 1.25, 2.0] {
            let mut h = Harness::new(vec2(1390.0, 960.0));
            h.ctx.set_zoom_factor(scale);
            h.flow = Some(crate::panels::ToolFlow::Column);
            h.frame(0.01, vec![]);
            h.frame(0.01, vec![]);
            let (face, face_rect) = h.face("selection");
            h.ctx.memory_mut(|m| m.request_focus(face));
            h.frame(0.025, vec![]);
            assert_eq!(h.ctx.memory(|m| m.focused()), Some(face));
            check_focus_stroke(&h, face_rect, "face", scale);
            h.key(Key::Menu, Modifiers::NONE);
            // Sample after egui's foreground area has finished its fade-in.
            for _ in 0..4 {
                h.frame(0.1, vec![]);
            }
            let (row, row_rect) = h.row(Tool::Select);
            assert_eq!(h.ctx.memory(|m| m.focused()), Some(row));
            check_focus_stroke(&h, row_rect, "first menu row", scale);
        }
    }

    fn check_focus_stroke(h: &Harness, target: Rect, control: &str, scale: f32) {
        let accent = T.accent;
        let (clip, ring) = h.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(r) if r.stroke.color == accent && target.contains(r.rect.center())
                && r.stroke.width > 0.0 => Some((shape.clip_rect, r)),
            _ => None,
        }).unwrap_or_else(|| panic!("the focused {control} paints its accent outline at scale {scale}"));
        let painted = match ring.stroke_kind {
            egui::StrokeKind::Inside => ring.rect,
            egui::StrokeKind::Middle => ring.rect.expand(ring.stroke.width * 0.5),
            egui::StrokeKind::Outside => ring.rect.expand(ring.stroke.width),
        };
        assert!(clip.contains_rect(painted), "the full stroke {painted:?} must fit in {clip:?}");
    }

    #[test]
    fn every_tool_stays_reachable_through_a_slot() {
        for tool in Tool::ALL {
            assert_eq!(SLOTS.iter().filter(|slot| slot.tools.contains(&tool)).count(), 1, "{tool:?}");
        }
        for slot in SLOTS {
            assert_eq!(SLOTS.iter().filter(|other| other.id == slot.id).count(), 1, "{}", slot.id);
        }
    }

    #[test]
    fn obsolete_saved_members_fall_back_without_discarding_valid_faces_or_other_settings() {
        let prefs = crate::prefs::Prefs::from_json(r#"{
            "ui_scale": 1.5,
            "tool_faces": {
                "selection": "tool.subselection",
                "transform": "tool.nonexistent",
                "shapes": "tool.hand",
                "apply-paint": [4],
                "old-slot": "tool.oval"
            }
        }"#);
        assert_eq!(prefs.ui_scale, 1.5);
        let face = |id| SLOTS.iter().find(|s| s.id == id).unwrap().face(&prefs.tool_faces);
        assert_eq!(face("selection"), Tool::Subselect);
        assert_eq!(face("transform"), Tool::Transform);
        assert_eq!(face("shapes"), Tool::Oval);
        assert_eq!(face("apply-paint"), Tool::PaintBucket);
        assert!(!prefs.tool_faces.contains_key("old-slot"));
        for json in [r#"{"ui_scale":1.5}"#, r#"{"ui_scale":1.5,"tool_faces":42}"#] {
            let prefs = crate::prefs::Prefs::from_json(json);
            assert_eq!(prefs.ui_scale, 1.5);
            assert_eq!(SLOTS[0].face(&prefs.tool_faces), Tool::Select);
        }
    }

    #[test]
    fn the_swatch_footer_and_tool_menu_fit_short_and_narrow_hosts() {
        use crate::panels::ToolFlow;
        for (flow, size) in [(ToolFlow::Column, vec2(200.0, 240.0)), (ToolFlow::Row, vec2(290.0, 170.0)), (ToolFlow::Grid, vec2(120.0, 230.0))] {
            let mut h = Harness::new(size);
            h.flow = Some(flow);
            h.frame(0.01, vec![]);
            h.frame(0.01, vec![]);
            let (fill, stroke) = h.ctx.data(|d| d.get_temp::<(Rect, Rect)>(Id::unique("test_toolbar_swatches"))).unwrap();
            assert!(h.rect.contains_rect(fill) && h.rect.contains_rect(stroke), "{flow:?}: {fill:?} {stroke:?}");
            let (_, face) = h.face("selection");
            h.pointer(face.right_bottom() - vec2(5.0, 5.0), true);
            h.pointer(face.right_bottom() - vec2(5.0, 5.0), false);
            h.frame(0.025, vec![]);
            let open = h.app.tool_flyout.open.expect("the corner opens the tool menu");
            assert!(h.rect.expand(1.0).contains_rect(open.menu), "{flow:?}: {:?}", open.menu);
            h.pointer(pos2(size.x - 2.0, size.y - 2.0), true);
            h.pointer(pos2(size.x - 2.0, size.y - 2.0), false);
            assert!(!h.app.tool_flyout.is_open(&h.ctx));
        }
    }
}

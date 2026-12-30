//! Floating windows: every `egui::Window` the shell opens comes from [`new`], which keeps it
//! inside the work area below the menu bar, so no dialog's title bar covers File, Edit, View
//! (a window dragged up stops under the bar; one placed or anchored over it is moved down).
//! `guidelines_tests` checks that no other code opens a window directly.

/// Where the area below the menu bar is kept for this frame.
fn key() -> egui::Id {
    egui::Id::unique("anicraft_work_area")
}

/// Records the work area: the window's content below the menu bar (`bar_bottom`).
pub fn set_work_area(ctx: &egui::Context, bar_bottom: f32) {
    let mut r = ctx.content_rect();
    if bar_bottom.is_finite() {
        r.min.y = bar_bottom.clamp(r.min.y, r.max.y);
    }
    ctx.data_mut(|d| d.insert_temp(key(), r));
}

/// The area floating windows stay in (the whole window before the menu bar has been laid out).
pub fn work_area(ctx: &egui::Context) -> egui::Rect {
    ctx.data(|d| d.get_temp::<egui::Rect>(key())).unwrap_or_else(|| ctx.content_rect())
}

/// A floating window kept below the menu bar.
pub fn new(ctx: &egui::Context, title: impl Into<egui::WidgetText>) -> egui::Window<'static> {
    egui::Window::new(title).constrain_to(work_area(ctx))
}

/// Paints a subtle darkened backdrop scrim over the work area below the menu bar so modal and
/// focus dialogs lift cleanly off bright stage artwork. Uses an unregistered `Order::Background`
/// layer painter, which egui composites strictly AFTER all `Order::Background` dock panels and
/// stage artwork, and strictly BEFORE every `Order::Middle` `egui::Window` and `Order::Foreground`
/// popup/menu — ensuring modal controls and `#F97316` primary CTAs render at full un-veiled contrast.
pub fn scrim(ctx: &egui::Context, id: egui::Id) {
    let area = work_area(ctx);
    let layer = egui::LayerId::new(egui::Order::Background, id.with("backdrop_scrim"));
    ctx.layer_painter(layer).rect_filled(area, crate::theme::SQUARE, crate::theme::modal_backdrop());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs one frame of a 800 × 600 window with a 24 px bar, a window asked to sit at the very
    /// top, and returns where it was drawn.
    fn frame(ctx: &egui::Context, at: egui::Pos2) -> egui::Rect {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))), ..Default::default() };
        let mut shown = egui::Rect::NOTHING;
        let mut out = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            set_work_area(&ctx, 24.0);
            if let Some(r) = new(&ctx, "Custom Ease").id(egui::Id::unique("t")).current_pos(at).show(&ctx, |ui| {
                ui.label("graph");
            }) {
                shown = r.response.rect;
            }
        });
        out.textures_delta.clear();
        shown
    }

    #[test]
    fn windows_never_open_over_the_menu_bar() {
        let ctx = egui::Context::default();
        for at in [egui::pos2(100.0, 0.0), egui::pos2(100.0, -50.0), egui::pos2(-20.0, 10.0)] {
            let r = frame(&ctx, at);
            let r = frame(&ctx, at).union(r);
            assert!(r.min.y >= 24.0 - 0.5, "{at:?} → {r:?}");
            assert!(r.min.x >= -0.5);
        }
        // Lower down, a window stays where it was put.
        let lower = egui::Context::default();
        frame(&lower, egui::pos2(100.0, 200.0));
        let r = frame(&lower, egui::pos2(100.0, 200.0));
        assert!((r.min.y - 200.0).abs() < 1.0, "{r:?}");
        // Before a bar was laid out, the whole window is the area.
        assert_eq!(work_area(&egui::Context::default()), egui::Context::default().content_rect());
    }

    #[test]
    fn scrim_paints_above_panels_and_strictly_below_modal_windows() {
        let ctx = egui::Context::default();
        crate::theme::apply_reduced_motion(&ctx, true);
        let panel_marker = crate::theme::T.panel;
        let stage_marker = crate::theme::T.pasteboard;
        let dialog_cta = crate::theme::T.accent;
        let palette_marker = crate::theme::T.accent_text;
        let scrim_color = crate::theme::modal_backdrop();

        let run_frame = |time: f64| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
                time: Some(time),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                let ctx = ui.ctx().clone();
                set_work_area(&ctx, 24.0);
                egui::Panel::left("test_rail").show(ui, |ui| {
                    ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(0.0, 24.0), egui::vec2(40.0, 40.0)), crate::theme::SQUARE, panel_marker);
                });
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(100.0, 100.0)), crate::theme::SQUARE, stage_marker);
                });
                let win_id = egui::Id::unique("test_publish_modal");
                scrim(&ctx, win_id);
                new(&ctx, "Publish Settings").id(win_id).fade_in(false).current_pos(egui::pos2(160.0, 120.0)).show(&ctx, |ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(120.0, 32.0), egui::Sense::click());
                    ui.painter().rect_filled(rect, crate::theme::SQUARE, dialog_cta);
                });
                egui::Area::new(egui::Id::unique("test_palette")).order(egui::Order::Foreground).fade_in(false).fixed_pos(egui::pos2(200.0, 80.0)).show(&ctx, |ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(80.0, 24.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, crate::theme::SQUARE, palette_marker);
                });
            })
        };

        // Frame 1 sizes the new egui::Window; frame 2 paints all layers in compositing order.
        let mut first = run_frame(0.0);
        first.textures_delta.clear();
        let mut out = run_frame(1.0);
        out.textures_delta.clear();

        fn has_fill(shape: &egui::epaint::Shape, target: egui::Color32) -> bool {
            match shape {
                egui::epaint::Shape::Rect(r) => r.fill == target,
                egui::epaint::Shape::Vec(v) => v.iter().any(|s| has_fill(s, target)),
                _ => false,
            }
        }
        let first_fill = |target: egui::Color32| out.shapes.iter().position(|cs| has_fill(&cs.shape, target));
        let last_fill = |target: egui::Color32| out.shapes.iter().rposition(|cs| has_fill(&cs.shape, target));

        let panel_idx = last_fill(panel_marker).expect("panel marker painted");
        let stage_idx = last_fill(stage_marker).expect("stage marker painted");
        let scrim_first = first_fill(scrim_color).expect("scrim rect painted");
        let scrim_last = last_fill(scrim_color).expect("scrim rect painted");
        let cta_idx = first_fill(dialog_cta).expect("dialog Strike Orange CTA painted");
        let palette_idx = first_fill(palette_marker).expect("foreground palette painted");

        assert!(panel_idx < scrim_first, "scrim ({scrim_first}) must paint ABOVE side panel ({panel_idx})");
        assert!(stage_idx < scrim_first, "scrim ({scrim_first}) must paint ABOVE stage ({stage_idx})");
        assert!(scrim_last < cta_idx, "scrim ({scrim_last}) must paint STRICTLY BELOW modal dialog CTA ({cta_idx})");
        assert!(scrim_last < palette_idx, "scrim ({scrim_last}) must paint STRICTLY BELOW foreground palette ({palette_idx})");
    }
}

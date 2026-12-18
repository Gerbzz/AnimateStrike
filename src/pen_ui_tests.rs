//! A pen's pressure reaches the Brush stroke as craft-tablet's adapter hands it over: the frame's pen force.

use crate::app::{App, Drag, Tool};
use egui::{Event, Modifiers, PointerButton, Pos2, Rect, vec2};

/// The Brush's samples after a drag across the stage, each frame carrying `force` when given.
fn stroke(force: Option<f32>) -> Vec<Option<f32>> {
    let ctx = egui::Context::default();
    let mut app =
        App::with_context(&ctx, anicraft_engine::Session::new(anicraft_engine::doc::sample::demo()), Some(std::path::PathBuf::from("unused.png")));
    app.tool = Tool::Brush;
    app.brush.velocity = false;
    let mut t = 0.0;
    let mut frame = |app: &mut App, events: Vec<Event>| {
        t += 0.05;
        craft_tablet::egui::set_pen_force(&ctx, force);
        let input =
            egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 940.0))), time: Some(t), events, ..Default::default() };
        ctx.run_ui(input, |ui| app.frame(ui)).textures_delta.clear();
    };
    for _ in 0..3 {
        frame(&mut app, Vec::new());
    }
    let a = app.stage_cache.canvas.center();
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    frame(&mut app, vec![Event::PointerMoved(a)]);
    frame(&mut app, vec![button(a, true)]);
    for i in 1..=4 {
        let p = a + vec2(30.0, 18.0) * i as f32;
        frame(&mut app, vec![Event::PointerMoved(p)]);
    }
    assert_eq!(app.drag, Drag::Brush, "the press began a stroke");
    app.brush_samples.iter().map(|(_, p)| *p).collect()
}

#[test]
fn a_pens_pressure_reaches_the_brush_stroke() {
    let light = stroke(Some(0.2));
    assert!(light.len() > 1, "the drag added samples: {light:?}");
    assert!(light.iter().all(|p| p.is_some_and(|p| p < 0.5)), "every sample has the pen's light pressure: {light:?}");
    let firm = stroke(Some(0.9));
    assert!(firm.len() > 1, "the firm drag added samples: {firm:?}");
    assert!(firm.iter().all(|p| p.is_some_and(|p| p > 0.5)), "and a firm pen's: {firm:?}");
    let mouse = stroke(None);
    assert!(mouse.len() > 1, "the mouse drag added samples: {mouse:?}");
    assert!(mouse.iter().all(Option::is_none), "the mouse stroke has no pressure: {mouse:?}");
}

#[test]
fn only_a_pen_seen_by_the_wayland_reader_moves_windows_inside() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut done = false;
    // The reader started (the compositor offers the protocol) but only a mouse is used.
    for _ in 0..3 {
        crate::app::embed_viewports_for_pen(&ctx, &mut done, true, false);
    }
    assert!(!ctx.embed_viewports(), "a mouse-only session keeps its floating windows");
    // A pen on another window system never embeds.
    crate::app::embed_viewports_for_pen(&ctx, &mut done, false, true);
    assert!(!ctx.embed_viewports(), "without the Wayland reader the pen reaches every window");
    // The first pen sample through the reader embeds them.
    crate::app::embed_viewports_for_pen(&ctx, &mut done, true, true);
    assert!(ctx.embed_viewports(), "a pen over the main window moves the other viewports inside");
}

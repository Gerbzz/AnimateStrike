use super::*;
use anicraft_engine::Session;
use anicraft_engine::doc::sample as docs;
use egui::{Event, Modifiers, Pos2};

fn app(ctx: &egui::Context) -> App {
    App::with_context(ctx, Session::new(docs::demo()), Some(std::path::PathBuf::from("unused.png")))
}

/// One repaint of the panel alone, with `events`.
fn frame(ctx: &egui::Context, app: &mut App, events: Vec<Event>) {
    let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420.0, 640.0))), events, ..Default::default() };
    ctx.run_ui(input, |ui| panel(app, ui)).textures_delta.clear();
}

fn key(k: Key) -> Vec<Event> {
    vec![Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]
}

/// The selected instance's first frame.
fn first_frame(app: &App) -> u32 {
    selected_instance(app).map(|p| p.first).expect("an instance is selected")
}

#[test]
fn the_frames_are_listed_when_something_changes_not_on_every_repaint() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    sample(&mut app).expect("the sample is made");
    for _ in 0..6 {
        frame(&ctx, &mut app, Vec::new());
    }
    assert_eq!(app.frame_picker.listed, 1, "six repaints, one list");
    // Moving the playhead changes nothing the list shows.
    app.s.set_frame(3);
    frame(&ctx, &mut app, Vec::new());
    assert_eq!(app.frame_picker.listed, 1);
    // The filter does, and so does an edit to the document.
    app.frame_picker.keys_only = true;
    frame(&ctx, &mut app, Vec::new());
    assert_eq!(app.frame_picker.listed, 2);
    assert_eq!(app.frame_picker.listing.as_ref().map(|l| l.rows.iter().map(|r| r.frame).collect::<Vec<_>>()), Some(vec![0, 2, 4, 6]), "one row per pose");
    app.run("layer.rename", json!({"name": "Lips"}));
    frame(&ctx, &mut app, Vec::new());
    assert_eq!(app.frame_picker.listed, 3);
}

#[test]
fn arrow_keys_move_focus_through_the_frames_and_enter_picks_the_focused_one() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    sample(&mut app).expect("the sample is made");
    assert_eq!(first_frame(&app), 4);
    // Focus on the first frame, as Tab would put it there.
    app.frame_picker.focus = Some(0);
    frame(&ctx, &mut app, Vec::new());
    frame(&ctx, &mut app, Vec::new());
    let at_first = ctx.memory(|m| m.focused()).expect("a frame has keyboard focus");
    // Right moves egui's focus to the next frame (two repaints: the key, then the focus).
    frame(&ctx, &mut app, key(Key::ArrowRight));
    frame(&ctx, &mut app, Vec::new());
    frame(&ctx, &mut app, Vec::new());
    let at_second = ctx.memory(|m| m.focused()).expect("focus stays in the grid");
    assert_ne!(at_first, at_second, "the focus itself moved, not a painted highlight");
    // Enter picks the focused frame: the second one. Nothing was picked on the way.
    assert_eq!(first_frame(&app), 4);
    frame(&ctx, &mut app, key(Key::Enter));
    frame(&ctx, &mut app, Vec::new());
    assert_eq!(first_frame(&app), 1);
    // End goes to the last frame of the page, and Left back one from there.
    frame(&ctx, &mut app, key(Key::End));
    frame(&ctx, &mut app, Vec::new());
    frame(&ctx, &mut app, key(Key::ArrowLeft));
    frame(&ctx, &mut app, Vec::new());
    frame(&ctx, &mut app, key(Key::Enter));
    frame(&ctx, &mut app, Vec::new());
    assert_eq!(first_frame(&app), 6);
}

#[test]
fn a_pick_with_create_keyframe_starts_at_the_playhead_and_a_pinned_symbol_finds_its_instance() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    let symbol = sample(&mut app).expect("the sample is made");
    let layer = app.s.layer;
    let keys = |app: &App| app.s.timeline().layer(layer).map_or(0, |l| l.keyframes.len());
    let before = keys(&app);
    app.s.set_frame(10);
    app.frame_picker.create_keyframe = true;
    pick(&mut app, symbol, 2, "Frame 3");
    assert_eq!(keys(&app), before + 1, "a keyframe at the playhead");
    assert_eq!(first_frame(&app), 2);
    // Pinned, with the selection gone: the pick finds the symbol's instance at the playhead.
    app.frame_picker.create_keyframe = false;
    app.frame_picker.pinned = Some(symbol);
    app.run("edit.deselect", json!({}));
    pick(&mut app, symbol, 6, "Frame 7");
    assert_eq!(first_frame(&app), 6);
    assert_eq!(keys(&app), before + 1, "no more keyframes without the option");
}

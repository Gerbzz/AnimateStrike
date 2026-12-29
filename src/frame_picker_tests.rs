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

/// Repaints until the pictures are drawn, then what is painted under the middle of each: the
/// topmost filled rectangle there before the picture itself.
fn backgrounds(ctx: &egui::Context, app: &mut App) -> Vec<egui::Color32> {
    for _ in 0..8 {
        frame(ctx, app, Vec::new());
    }
    let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420.0, 640.0))), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| panel(app, ui));
    out.textures_delta.clear();
    let pictures: Vec<egui::TextureId> = app.frame_picker.thumbs.values().map(egui::TextureHandle::id).collect();
    let mut under = Vec::new();
    for (i, shape) in out.shapes.iter().enumerate() {
        if !pictures.contains(&shape.shape.texture_id()) {
            continue;
        }
        let middle = shape.shape.visual_bounding_rect().center();
        let fill = out.shapes[..i].iter().rev().find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.rect.contains(middle) && r.fill.a() > 0 => Some(r.fill),
            _ => None,
        });
        under.extend(fill);
    }
    assert!(!under.is_empty(), "pictures are drawn");
    under
}

#[test]
fn a_picture_sits_on_the_stage_colour_and_follows_it_at_once() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    sample(&mut app).expect("the sample is made");
    for colour in ["#2040c0", "#10a050"] {
        app.run("doc.set_stage", json!({"background": colour})).expect("the stage takes a colour");
        let want = crate::theme::to_color32(app.s.doc.stage.background);
        assert!(backgrounds(&ctx, &mut app).iter().all(|c| *c == want), "{colour} behind every picture");
    }
}

#[test]
fn each_choice_puts_its_own_background_behind_the_pictures() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    sample(&mut app).expect("the sample is made");
    for (choice, want) in [(ThumbnailBackground::Light, THUMB_LIGHT), (ThumbnailBackground::Dark, THUMB_DARK)] {
        set_background(&mut app, &ctx, choice);
        assert!(backgrounds(&ctx, &mut app).iter().all(|c| *c == want), "{choice:?} behind every picture");
    }
    set_background(&mut app, &ctx, ThumbnailBackground::Checkerboard);
    assert!(backgrounds(&ctx, &mut app).iter().all(|c| THUMB_CHECKER.contains(c)), "a square under each picture");
}

#[test]
fn choosing_a_background_changes_neither_the_document_nor_the_history() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    sample(&mut app).expect("the sample is made");
    let (state, steps) = (app.s.state, app.s.history_len());
    let exported = anicraft_engine::cmds_recent::thumbnail_png(&app.s.doc).expect("the first frame exports");
    for (choice, _) in ThumbnailBackground::ALL {
        set_background(&mut app, &ctx, choice);
        frame(&ctx, &mut app, Vec::new());
    }
    assert_eq!((app.s.state, app.s.history_len()), (state, steps));
    assert!(anicraft_engine::cmds_recent::thumbnail_png(&app.s.doc).expect("still exports") == exported);
}

#[test]
fn the_background_is_the_stage_until_chosen_and_an_unknown_one_reads_as_the_stage() {
    let read = |json: &str| serde_json::from_str::<crate::prefs::Prefs>(json).expect("preferences read");
    assert_eq!(read("{}").thumbnail_background, ThumbnailBackground::Stage);
    let chosen = crate::prefs::Prefs { thumbnail_background: ThumbnailBackground::Checkerboard, ..Default::default() };
    let written = serde_json::to_string(&chosen).expect("preferences write");
    assert_eq!(read(&written).thumbnail_background, ThumbnailBackground::Checkerboard);
    let unknown = read(r#"{"thumbnail_background":"Plaid","timeline_short_rows":true}"#);
    assert_eq!(unknown.thumbnail_background, ThumbnailBackground::Stage);
    assert!(unknown.timeline_short_rows, "the other preferences are kept");
}

#[test]
fn a_new_stage_colour_keeps_the_pictures_and_new_artwork_draws_them_again() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    let symbol = sample(&mut app).expect("the sample is made");
    app.frame_picker.pinned = Some(symbol);
    let drawn = |app: &mut App| {
        backgrounds(&ctx, app);
        let mut ids: Vec<(u32, egui::TextureId)> = app.frame_picker.thumbs.iter().map(|(f, t)| (*f, t.id())).collect();
        ids.sort_by_key(|(f, _)| *f);
        ids
    };
    let before = drawn(&mut app);
    app.run("doc.set_stage", json!({"background": "#2040c0"})).expect("the stage takes a colour");
    assert_eq!(drawn(&mut app), before, "the same pictures on the new colour");
    app.run("symbol.edit", json!({})).expect("the symbol opens");
    app.run("edit.select_all", json!({})).expect("its artwork is selected");
    app.run("element.set_transform", json!({"sy": 3.0})).expect("the artwork changes");
    app.run("symbol.exit", json!({"all": true})).expect("back to the scene");
    let after = drawn(&mut app);
    assert!(after.iter().all(|a| !before.contains(a)), "changed artwork is drawn again");
}

#[test]
fn a_closed_document_is_not_held_for_its_pictures() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    sample(&mut app).expect("the sample is made");
    backgrounds(&ctx, &mut app);
    assert!(app.frame_picker.holds_document(), "pictures of the open document");
    // Closing the last tab: an empty document takes its place, and the panel lists nothing.
    crate::tabs::close_active(&mut app);
    crate::tabs::answer(&mut app, crate::tabs::Answer::Discard);
    crate::tabs::tick(&mut app, &ctx);
    assert!(app.s.doc.library.is_empty(), "the document was closed");
    assert!(!app.frame_picker.holds_document(), "nothing of the closed document is kept");
}

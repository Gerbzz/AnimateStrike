//! Pre-paint recovery across ordinary editor frames, with real autosave writers.
use super::*;
use crate::{app::App, tabs};
use anicraft_engine::{Session, format, recovery};
use serde_json::json;

fn with_app(name: &str, test: impl FnOnce(&mut App, &egui::Context, &std::path::Path)) {
    let dir = std::env::temp_dir().join(format!("anicraft-reconcile-{name}-{}", std::process::id()));
    crate::platform::set_recovery_dir_for_tests(Some(dir.clone()));
    let ctx = egui::Context::default();
    let mut app = App::with_context(&ctx, Session::default(), Some(dir.join("shot.png")));
    crate::platform::set_recovery_dir_for_tests(None);
    test(&mut app, &ctx, &dir);
    finished_window();
    drop(app);
    std::fs::remove_dir_all(dir).unwrap();
}

// The allocation belongs to the boxed document, so moving a checkpoint preserves its identity.
fn copies() -> Vec<*mut anicraft_engine::doc::Document> {
    BEFORE_PAINT.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .unwrap()
            .snapshot
            .as_mut()
            .unwrap()
            .tabs
            .iter_mut()
            .filter_map(|tab| match &mut tab.recovery {
                TabRecovery::Checkpoint { copy: c, .. } => Some(std::ptr::from_mut(c.document_mut())),
                _ => None,
            })
            .collect()
    })
}

fn edit(app: &mut App) {
    app.run("draw.rect", json!({"x": 10, "y": 10, "w": 24, "h": 14})).unwrap();
}

fn handoff() -> Snapshot {
    let (_, window) = take_recovery(Some("loss".into())).unwrap();
    let mut snapshot = window.snapshot.unwrap();
    assert_eq!(snapshot.flush(), 0);
    snapshot
}

#[test]
fn edits_undo_and_redo_refresh_the_flushed_document() {
    with_app("history", |app, _, dir| {
        edit(app);
        let path = recovery::document_path(dir, &app.recovery.doc.id().unwrap());
        for action in ["layer.new", "edit.undo", "edit.redo"] {
            begin_window(app, Default::default(), || {});
            let before = app.s.doc.clone();
            app.run(action, json!({})).unwrap();
            assert_ne!(before, app.s.doc);
            prepare_paint(app);
            handoff();
            assert_eq!(format::load(&path).unwrap(), app.s.doc, "{action}");
        }
    });
}

#[test]
fn save_as_changes_the_recovery_target_even_when_redo_returns_to_the_cached_state() {
    with_app("save", |app, _, dir| {
        let old = dir.join("first.anicraft");
        let new = dir.join("second.anicraft");
        edit(app);
        begin_window(app, Default::default(), || {});
        app.run("file.save", json!({"path": old})).unwrap();
        prepare_paint(app);
        assert!(copies().is_empty());
        assert_eq!(handoff().files, std::slice::from_ref(&old));

        app.run("layer.new", json!({})).unwrap();
        let state = app.s.state;
        begin_window(app, Default::default(), || {});
        app.s.undo().unwrap();
        app.run("file.save_as", json!({"path": new})).unwrap();
        app.s.redo().unwrap();
        assert_eq!(app.s.state, state);
        prepare_paint(app);
        assert!(handoff().files.is_empty());
        let id = app.recovery.doc.id().unwrap();
        app.recovery.doc.release_checkpoint();
        let (doc, meta) = recovery::load(dir, &id).unwrap();
        assert_eq!(meta.original, Some(new.clone()));
        assert_eq!(doc, app.s.doc);
        assert_eq!(format::load(&old).unwrap(), format::load(&new).unwrap());
        assert_ne!(doc, format::load(&new).unwrap());
    });
}

#[test]
fn changing_or_losing_a_writer_invalidates_its_checkpoint() {
    with_app("writers", |app, _, dir| {
        edit(app);
        let id = app.recovery.doc.id().unwrap();
        begin_window(app, Default::default(), || {});
        let other = dir.join("new-target");
        app.recovery.dir = Some(other.clone());
        let replacement = app.recovery.for_new_document();
        let previous = std::mem::replace(&mut app.recovery.doc, replacement);
        prepare_paint(app);
        handoff();
        assert!(!recovery::document_path(dir, &id).exists());
        assert_eq!(format::load(&recovery::document_path(&other, &app.recovery.doc.id().unwrap())).unwrap(), app.s.doc);
        begin_window(app, Default::default(), || {});
        app.recovery.doc.release_checkpoint();
        prepare_paint(app);
        assert!(copies().is_empty());
        app.recovery.doc = previous;
        prepare_paint(app);
        handoff();
        assert_eq!(format::load(&recovery::document_path(dir, &id)).unwrap(), app.s.doc);
    });
}

#[test]
fn array_preview_never_replaces_committed_artwork_until_acceptance() {
    with_app("array", |app, _, dir| {
        app.run("draw.rect", json!({"x": 10, "y": 10, "w": 24, "h": 14, "object": true})).unwrap();
        app.run("modify.convert_to_symbol", json!({"name": "Source"})).unwrap();
        let original = app.s.doc.clone();
        let path = recovery::document_path(dir, &app.recovery.doc.id().unwrap());
        app.s.preview_array(&json!({"count": 2})).unwrap();
        begin_window(app, Default::default(), || {});
        let before = copies();
        app.s.preview_array(&json!({"count": 3})).unwrap();
        prepare_paint(app);
        assert_eq!(copies(), before);
        handoff();
        assert_ne!(app.s.doc, original);
        assert_eq!(format::load(&path).unwrap(), original);

        begin_window(app, Default::default(), || {});
        app.s.finish_array_preview(true);
        prepare_paint(app);
        handoff();
        assert_eq!(format::load(&path).unwrap(), app.s.doc);
    });
}

#[test]
fn closing_and_replacing_tabs_retire_their_old_copies() {
    with_app("close", |app, ctx, dir| {
        edit(app);
        app.request("file.new", json!({}));
        edit(app);
        let ids = tabs::recovery_sessions(app);
        begin_window(app, Default::default(), || {});
        for remaining in [1, 0] {
            tabs::close_active(app);
            tabs::tick(app, ctx);
            tabs::answer(app, tabs::Answer::Discard);
            tabs::tick(app, ctx);
            prepare_paint(app);
            assert_eq!(copies().len(), remaining);
        }
        app.run("layer.new", json!({})).unwrap();
        prepare_paint(app);
        handoff();
        assert!(ids.iter().all(|id| !recovery::document_path(dir, id).exists()));
        assert_eq!(format::load(&recovery::document_path(dir, &app.recovery.doc.id().unwrap())).unwrap(), app.s.doc);
    });
}

fn queue(
    app: &mut App,
    ctx: &egui::Context,
    y: f32,
) -> (std::sync::mpsc::Sender<anicraft_engine::cmds_brush::PreparedStroke>, anicraft_engine::cmds_brush::StrokeRequest) {
    use crate::ink;
    use anicraft_engine::{
        cmds_brush::{PaintMode, stroke_request},
        geom::Vec2,
    };
    let samples: Vec<_> = (0..ink::DEFER_SAMPLES).map(|x| (Vec2::new(x as f32, y), None)).collect();
    let params = json!({"points": crate::brushtool::points(&samples), "object": true});
    assert!(ink::defer(app, ctx, &samples, &params, PaintMode::Normal));
    let sender = ink::control_trace_for_tests(app.ink.last_mut().unwrap());
    (sender, stroke_request(&app.s, &params).unwrap())
}

#[test]
fn a_partially_painted_queue_replays_only_the_remaining_strokes() {
    use crate::ink;

    with_app("partial", |app, ctx, dir| {
        app.s.style.object_drawing = true;
        let (first, a) = queue(app, ctx, 30.0);
        begin_window(app, Default::default(), || {});
        let original = copies();
        let (second, b) = queue(app, ctx, 60.0);
        prepare_paint(app);
        assert_eq!(copies(), original, "appending ink reuses the clean base");

        first.send(a.prepare()).unwrap();
        ink::poll(app);
        assert_eq!(app.s.visible_elements().len(), 1);
        assert_eq!(app.ink.len(), 1);
        let (third, c) = queue(app, ctx, 90.0);
        third.send(c.prepare()).unwrap();
        prepare_paint(app);
        let partial = copies();
        assert_ne!(partial, original);
        prepare_paint(app);
        assert_eq!(copies(), partial);
        handoff();
        let file = recovery::document_path(dir, &app.recovery.doc.id().unwrap());
        let recovered = format::load(&file).unwrap();
        second.send(b.prepare()).unwrap();
        ink::flush(app);
        assert_eq!(app.s.visible_elements().len(), 3);
        assert_eq!(recovered, app.s.doc);
    });
}

#[test]
fn equal_length_ink_replacement_and_changed_paint_inputs_refresh_only_the_replay() {
    use crate::ink;
    with_app("replacement", |app, ctx, dir| {
        let _ = queue(app, ctx, 20.0);
        begin_window(app, Default::default(), || {});
        let original = copies();
        let replay = || {
            BEFORE_PAINT.with(|slot| {
                let slot = slot.borrow();
                let tab = &slot.as_ref().unwrap().snapshot.as_ref().unwrap().tabs[0];
                let TabRecovery::Checkpoint { ink: Some(ink), .. } = &tab.recovery else { panic!("no deferred ink") };
                std::ptr::from_ref(ink.as_ref())
            })
        };
        // Isolate queue identity from document state and queue length.
        let previous = replay();
        app.ink.clear();
        let _ = queue(app, ctx, 70.0);
        prepare_paint(app);
        let saved = replay();
        assert_ne!(saved, previous);
        prepare_paint(app);
        assert_eq!(replay(), saved);
        app.s.style.fill = anicraft_engine::doc::Rgba::hex(0xff00ff);
        prepare_paint(app);
        assert_ne!(replay(), saved);
        assert_eq!(copies(), original);
        handoff();
        ink::flush(app);
        assert_eq!(format::load(&recovery::document_path(dir, &app.recovery.doc.id().unwrap())).unwrap(), app.s.doc);
    });
}

#[test]
fn idle_frames_and_tab_moves_reuse_dirty_documents() {
    with_app("idle", |app, _, dir| {
        let mut expected = Vec::new();
        for n in 0..3 {
            if n > 0 {
                app.request("file.new", json!({}));
            }
            app.run("draw.rect", json!({"x": n * 20, "y": 3, "w": 10, "h": 10})).unwrap();
            expected.push((app.recovery.doc.id().unwrap(), app.s.doc.clone()));
        }
        begin_window(app, Default::default(), || {});
        let first = copies();
        assert_eq!(first.len(), 3);
        for _ in 0..3 {
            prepare_paint(app);
            assert_eq!(copies(), first);
        }
        tabs::move_tab(app, 0, 1);
        prepare_paint(app);
        assert_eq!(copies(), [first[1], first[0], first[2]]);
        assert!(tabs::activate(app, 0));
        prepare_paint(app);
        assert_eq!(copies(), [first[0], first[2], first[1]]);
        let (_, window) = take_recovery(Some("loss".into())).unwrap();
        assert_eq!(window.snapshot.unwrap().flush(), 0);
        for (id, doc) in expected {
            assert_eq!(format::load(&recovery::document_path(dir, &id)).unwrap(), doc);
        }
    });
}

#[test]
fn a_stuck_surface_close_still_allows_a_confirmed_device_handoff() {
    with_app("stalled", |app, ctx, dir| {
        edit(app);
        begin_window(app, Default::default(), || {});
        close_for_stuck_surface(app, ctx);
        assert!(app.allow_close);
        prepare_paint(app);
        assert_eq!(copies().len(), 1);
        handoff();
        assert_eq!(format::load(&recovery::document_path(dir, &app.recovery.doc.id().unwrap())).unwrap(), app.s.doc);
    });
}

#[test]
fn only_final_quit_retires_discarded_copies_before_the_last_paint() {
    with_app("quit", |app, ctx, dir| {
        edit(app);
        app.request("file.new", json!({}));
        edit(app);
        begin_window(app, Default::default(), || {});
        tabs::quit(app);
        tabs::tick(app, ctx);
        tabs::answer(app, tabs::Answer::Cancel);
        prepare_paint(app);
        assert_eq!(copies().len(), 2);
        handoff();
        begin_window(app, Default::default(), || {});
        let ids = tabs::recovery_sessions(app);
        assert!(ids.iter().all(|id| recovery::document_path(dir, id).exists()));

        tabs::quit(app);
        tabs::tick(app, ctx);
        tabs::answer(app, tabs::Answer::Discard);
        tabs::tick(app, ctx);
        assert!(app.allow_close);
        prepare_paint(app);
        let (_, window) = take_painter_recovery(Some("late loss".into()), "egui-wgpu-0.37/src/renderer.rs", "").unwrap();
        assert!(window.snapshot.is_none(), "a late painter loss can only exit, never reopen");
        assert!(ids.iter().all(|id| !recovery::document_path(dir, id).exists()));
    });
}

/// Saving under a new name from the background tick (the window covered, #1096)
/// moves the saved path without an edit, so the revision stands still: the
/// recovery snapshot must still follow the document to its new file, or a
/// device-loss handoff would reopen the old one.
#[test]
fn a_background_save_as_moves_the_recovery_target() {
    with_app("background-save", |app, ctx, dir| {
        let old = dir.join("first.anicraft");
        let new = dir.join("second.anicraft");
        edit(app);
        app.run("file.save", json!({"path": old})).unwrap();
        begin_window(app, Default::default(), || {});
        let revision = app.s.revision;
        // An assistant saves under the new name while no frame is painted: only
        // the background tick runs its call.
        let file = dir.join("control.json");
        crate::remote::start_at(app, ctx, 0, Some(file.clone()));
        let port = crate::remote::port(app).expect("the port is open");
        let save_to = new.clone();
        let folder = dir.to_path_buf();
        let client = std::thread::spawn(move || {
            let addr = anicraft_cli::control::parse_bridge_target(&port.to_string()).unwrap();
            // An assistant may only save inside its automation folders (ADR 0124):
            // without roots the call is refused and the path never moves.
            let roots = anicraft_engine::access::Roots::new(std::slice::from_ref(&folder), Some(&folder)).unwrap();
            let mut bridge = anicraft_cli::control::Bridge::with_token_file(addr, Some(file)).with_roots(&roots).unwrap();
            bridge.call_tool("anicraft_run", &json!({"command": "file.save_as", "params": {"path": save_to, "confirm": true}}))
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !client.is_finished() && std::time::Instant::now() < deadline {
            app.background_tick(ctx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let saved = client.join().unwrap().expect("the call answered");
        assert_eq!(saved["isError"], false, "{saved}");
        assert_eq!(app.s.path.as_ref(), Some(&new), "the document now lives in the new file");
        assert_eq!(app.s.revision, revision, "saving is not an edit: the revision stands still");
        assert_eq!(handoff().files, std::slice::from_ref(&new), "the handoff reopens the new file, not the old one");
        crate::remote::finish(app);
    });
}

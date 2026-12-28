use super::*;
use anicraft_doc::sample;
use serde_json::json;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    match s.execute(id, &p) {
        Ok(v) => v,
        Err(e) => panic!("{id} {p}: {e}"),
    }
}

#[test]
fn command_ids_are_unique_and_well_formed() {
    let cmds = commands();
    let mut ids: Vec<&str> = cmds.iter().map(|c| c.id).collect();
    ids.sort_unstable();
    let n = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), n, "duplicate command ids");
    for c in &cmds {
        assert!(c.id.contains('.'), "{}", c.id);
        assert!(!c.label.is_empty());
    }
}

#[test]
fn draw_undo_redo() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 10, "y": 10, "w": 100, "h": 50}));
    assert_eq!(s.visible_elements().len(), 1);
    assert_eq!(s.selection.len(), 1);
    let rev = s.revision;
    run(&mut s, "edit.undo", json!({}));
    assert!(s.visible_elements().is_empty());
    assert!(s.revision > rev);
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(s.visible_elements().len(), 1);
}

#[test]
fn gestures_coalesce_into_one_undo_step() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10}));
    let steps = s.history_len();
    s.begin_gesture("Move");
    for _ in 0..30 {
        run(&mut s, "element.translate", json!({"dx": 1, "dy": 0}));
    }
    s.end_gesture();
    assert_eq!(s.history_len(), steps + 1);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.visible_elements()[0].transform.translation().x, 5.0);
}

#[test]
fn undo_step_in_a_large_document_costs_only_what_changed() {
    // 20 layers × 500 shapes × 120 frames: 200k element instances.
    let mut s = Session::new(sample::stress(20, 500, 120));
    let total = history::document_bytes(&s.doc);
    run(&mut s, "layer.select", json!({"index": 3}));
    s.set_frame(30);
    let id = s.visible_elements()[0].id.0;
    run(&mut s, "element.select", json!({"ids": [id]}));
    run(&mut s, "element.translate", json!({"dx": 5, "dy": 0}));
    let step = s.history().bytes();
    assert!(step * 100 < total, "one edit kept {step} bytes of a {total}-byte document");
    // Untouched layers are shared with the undo snapshot, pointer-for-pointer.
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "edit.redo", json!({}));
    let before = s.doc.clone();
    run(&mut s, "element.translate", json!({"dx": 1, "dy": 0}));
    let shared = before.timeline(0).layers.iter().zip(&s.doc.timeline(s.scene).layers).filter(|(a, b)| std::sync::Arc::ptr_eq(a, b)).count();
    assert_eq!(shared, before.timeline(0).layers.len() - 1, "every layer but the edited one");
}

#[test]
fn dirty_tracks_the_save_point_through_undo() {
    let mut s = Session::default();
    assert!(!s.is_dirty());
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10}));
    assert!(s.is_dirty());
    run(&mut s, "edit.undo", json!({}));
    assert!(!s.is_dirty(), "undoing back to the saved state is clean");
    run(&mut s, "edit.redo", json!({}));
    assert!(s.is_dirty());
    s.mark_saved();
    run(&mut s, "edit.undo", json!({}));
    assert!(s.is_dirty());
}

#[test]
fn state_ids_identify_content() {
    let mut s = Session::default();
    let a = s.state;
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10}));
    let b = s.state;
    assert_ne!(a, b);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.state, a, "undo returns to the earlier state id (render cache hit)");
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(s.state, b);
    // a no-op command keeps the state
    let _ = s.execute("timeline.goto", &json!({"frame": 0}));
    assert_eq!(s.state, b);
}

#[test]
fn history_is_bounded_by_memory() {
    let mut s = Session::default();
    s.set_history_budget(64 * 1024);
    for i in 0..400 {
        run(&mut s, "draw.rect", json!({"x": i, "y": 0, "w": 10, "h": 10}));
    }
    assert!(s.history().bytes() <= 64 * 1024 + 8 * 1024, "{}", s.history().bytes());
    assert!(s.history().evicted > 0);
    assert!(s.can_undo());
}

/// A History click on a step ahead while an edit is still open (a slider held): the open edit
/// becomes a step, which leaves nothing ahead, and the click is not an error.
#[test]
fn travel_to_ahead_with_an_open_gesture_is_not_an_error() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10}));
    run(&mut s, "draw.rect", json!({"x": 20, "y": 0, "w": 10, "h": 10}));
    s.undo().unwrap();
    assert!(s.can_redo());
    s.begin_gesture("Move");
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "element.translate", json!({"dx": 5, "dy": 0}));
    let v = s.travel_to(2).expect("no error");
    assert!(!s.can_redo(), "the open edit replaced what was ahead");
    assert_eq!(v["position"].as_u64(), Some(s.history_len() as u64));
}

#[test]
fn travel_to_moves_through_history() {
    let mut s = Session::default();
    for i in 0..5 {
        run(&mut s, "draw.rect", json!({"x": i * 20, "y": 0, "w": 10, "h": 10}));
    }
    s.travel_to(2).unwrap();
    assert_eq!(s.visible_elements().len(), 2);
    assert_eq!(s.history().redo_len(), 3);
    s.travel_to(5).unwrap();
    assert_eq!(s.visible_elements().len(), 5);
}

#[test]
fn display_list_cache_follows_state_and_frame() {
    let mut s = Session::new(sample::demo());
    let a = s.display_list();
    assert!(std::sync::Arc::ptr_eq(&a, &s.display_list()), "same state+frame is cached");
    s.set_frame(5);
    let b = s.display_list();
    assert!(!std::sync::Arc::ptr_eq(&a, &b));
    run(&mut s, "layer.toggle_visible", json!({}));
    assert_ne!(s.display_list().items.len(), b.items.len());
}

#[test]
fn parallel_sequence_export_matches_single_frames() {
    let dir = std::env::temp_dir().join(format!("anicraft-seq-{}", std::process::id()));
    let mut s = Session::new(sample::demo());
    run(&mut s, "file.export_png_sequence", json!({"dir": dir.display().to_string(), "from": 0, "to": 5, "scale": 0.2}));
    for f in 0..=5u32 {
        let on_disk = std::fs::read(dir.join(format!("frame_{:05}.png", f + 1))).unwrap();
        assert_eq!(on_disk, cmds_file::render_png(&s.doc, f, 0.2).unwrap());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn discarding_unsaved_work_needs_confirmation() {
    let mut s = Session::default();
    // clean document: no confirmation
    assert!(s.confirmation("file.new", &json!({})).is_none());
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10}));
    let c = s.confirmation("file.new", &json!({})).unwrap();
    assert!(c.irreversible);
    // refused without consent, document untouched
    let err = s.execute("file.new", &json!({})).unwrap_err();
    assert!(matches!(err, EngineError::NeedsConfirmation(_)));
    assert_eq!(s.visible_elements().len(), 1);
    assert!(s.execute("file.new_sample", &json!({})).is_err());
    // explicit consent proceeds
    run(&mut s, "file.new", json!({"confirm": true}));
    assert!(s.visible_elements().is_empty());
}

#[test]
fn overwriting_files_needs_confirmation() {
    let dir = std::env::temp_dir().join(format!("anicraft-confirm-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let png = dir.join("f.png");
    let mut s = Session::new(sample::demo());
    let p = json!({"path": png.display().to_string(), "scale": 0.1});
    assert!(s.confirmation("file.export_png", &p).is_none());
    run(&mut s, "file.export_png", p.clone());
    assert!(s.confirmation("file.export_png", &p).unwrap().irreversible);
    assert!(s.execute("file.export_png", &p).is_err());
    run(&mut s, "file.export_png", json!({"path": png.display().to_string(), "scale": 0.1, "confirm": true}));
    // saving over the document's own file is a normal save
    let doc = dir.join("d.anicraft");
    run(&mut s, "file.save_as", json!({"path": doc.display().to_string()}));
    assert!(s.confirmation("file.save", &json!({"path": doc.display().to_string()})).is_none());
    let mut t = Session::default();
    assert!(t.execute("file.save_as", &json!({"path": doc.display().to_string()})).is_err(), "another document must not silently replace it");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn undoable_bulk_deletions_ask_but_are_not_blocked() {
    let mut s = Session::new(sample::demo());
    let c = s.confirmation("layer.delete", &json!({})).unwrap();
    assert!(!c.irreversible);
    assert!(c.message.contains("Ball"));
    // headless callers may proceed without consent; undo restores
    run(&mut s, "layer.delete", json!({}));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc.timeline(s.scene).layers.len(), 5);
    // empty layer: no question
    run(&mut s, "layer.new", json!({}));
    assert!(s.confirmation("layer.delete", &json!({})).is_none());
    // clearing a keyframe with artwork asks; routine element delete does not
    run(&mut s, "layer.select", json!({"index": 1}));
    assert!(s.confirmation("timeline.clear_keyframe", &json!({"frame": 0})).is_some());
    assert!(s.confirmation("edit.delete", &json!({})).is_none());
}

#[test]
fn copy_paste_cut_and_paste_in_place() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 10, "y": 10, "w": 20, "h": 20}));
    let orig = s.selection.ids().next().unwrap();
    run(&mut s, "edit.copy", json!({}));
    run(&mut s, "edit.paste", json!({}));
    let els = s.visible_elements();
    assert_eq!(els.len(), 2);
    assert_ne!(s.selection.ids().next().unwrap(), orig, "pasted elements get fresh ids");
    let pasted = els.iter().find(|e| e.id == s.selection.ids().next().unwrap()).unwrap();
    assert_eq!(pasted.transform.translation(), Vec2::new(30.0, 30.0));
    run(&mut s, "edit.paste_in_place", json!({}));
    let last = s.visible_elements().into_iter().find(|e| e.id == s.selection.ids().next().unwrap()).unwrap();
    assert_eq!(last.transform.translation(), Vec2::new(20.0, 20.0));
    // paste centred on a point
    run(&mut s, "edit.paste", json!({"x": 500, "y": 400}));
    assert_eq!(s.selection_bounds().center(), Vec2::new(500.0, 400.0));
    // cut removes, undo restores
    run(&mut s, "edit.cut", json!({}));
    assert_eq!(s.visible_elements().len(), 3);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.visible_elements().len(), 4);
    assert!(Session::default().execute("edit.paste", &json!({})).is_err(), "empty clipboard");
}

#[test]
fn clipboard_carries_symbols_into_another_document() {
    let mut s = Session::new(sample::demo());
    run(&mut s, "layer.select", json!({"index": 0}));
    // Select All takes every unlocked layer's artwork (ADR 0044).
    run(&mut s, "edit.select_all", json!({}));
    let copied = run(&mut s, "edit.copy", json!({}));
    let used = s.doc.library.len();
    run(&mut s, "file.new", json!({"confirm": true}));
    assert!(s.doc.library.is_empty());
    run(&mut s, "edit.paste_in_place", json!({}));
    assert!(s.doc.library.iter().any(|x| x.name == "Ball"), "the Ball symbol came along");
    assert_eq!(s.doc.library.len(), used);
    // Each copied layer lands on a layer of its own, made for it here.
    assert_eq!(s.doc.timeline(0).layers.len() as u64, copied["layers"].as_u64().unwrap());
    assert!(!anicraft_doc::evaluate(&s.doc, 0).items.is_empty(), "and it renders");
    let ids: Vec<u64> = s.doc.library.iter().map(|x| x.id.0).collect();
    assert!(s.doc.next_id > *ids.iter().max().unwrap());
}

#[test]
fn rotate_flip_and_free_transform() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 20}));
    let b0 = s.selection_bounds();
    run(&mut s, "modify.rotate_cw", json!({}));
    let b1 = s.selection_bounds();
    assert!((b1.width() - b0.height()).abs() < 0.5 && (b1.height() - b0.width()).abs() < 0.5, "{b1:?}");
    assert!(b1.center().distance(b0.center()) < 0.01, "rotates about the centre");
    run(&mut s, "modify.rotate_ccw", json!({}));
    run(&mut s, "modify.flip_h", json!({}));
    run(&mut s, "modify.flip_h", json!({}));
    let t = s.visible_elements()[0].transform;
    assert!((t.m[0] - 1.0).abs() < 1e-4 && t.m[1].abs() < 1e-4, "{t:?}");
    run(&mut s, "modify.transform", json!({"a": 2, "b": 0, "c": 0, "d": 1, "e": 5, "f": 0}));
    assert!((s.selection_bounds().width() - 2.0 * b0.width()).abs() < 1.0);
    assert!(s.execute("modify.transform", &json!({"a": 0, "b": 0, "c": 0, "d": 0, "e": 0, "f": 0})).is_err(), "degenerate");
    assert!(s.execute("modify.transform", &json!({"a": 1e6, "b": 0, "c": 0, "d": 1e6, "e": 0, "f": 0})).is_err(), "absurd scale");
}

#[test]
fn align_and_distribute() {
    let mut s = Session::default();
    for (x, y) in [(10, 50), (200, 10), (90, 120)] {
        run(&mut s, "draw.rect", json!({"x": x, "y": y, "w": 20, "h": 20, "stroke": null}));
    }
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "align.left", json!({}));
    let lefts: Vec<f32> = s.selection.ids().map(|id| s.element_bounds(id).min.x).collect();
    assert!(lefts.iter().all(|x| (x - 10.0).abs() < 1e-3), "{lefts:?}");
    run(&mut s, "align.distribute_v", json!({}));
    let mut ys: Vec<f32> = s.selection.ids().map(|id| s.element_bounds(id).center().y).collect();
    ys.sort_by(f32::total_cmp);
    assert!(((ys[1] - ys[0]) - (ys[2] - ys[1])).abs() < 1e-3, "{ys:?}");
    // a single element aligns to the stage
    run(&mut s, "edit.deselect", json!({}));
    let id = s.visible_elements()[0].id.0;
    run(&mut s, "element.select", json!({"ids": [id]}));
    run(&mut s, "align.right", json!({}));
    assert!((s.selection_bounds().max.x - s.doc.stage.width as f32).abs() < 1e-3);
}

/// #517: Distribute to Layers puts each selected object on a new layer of its own above its
/// layer, named after its symbol, stacked as they were; raw shapes stay.
#[test]
fn distribute_to_layers_gives_each_object_its_own_layer() {
    let mut s = Session::default();
    let home = s.layer;
    for (name, x) in [("Back", 10), ("Front", 200)] {
        run(&mut s, "draw.rect", json!({"x": x, "y": 10, "w": 50, "h": 50, "stroke": null, "object": true}));
        run(&mut s, "modify.convert_to_symbol", json!({"name": name}));
        run(&mut s, "edit.deselect", json!({}));
    }
    run(&mut s, "draw.rect", json!({"x": 400, "y": 10, "w": 50, "h": 50, "stroke": null, "object": false}));
    run(&mut s, "edit.select_all", json!({}));
    let layers_before = s.timeline().layers.len();
    let v = run(&mut s, "modify.distribute_to_layers", json!({}));
    assert_eq!(v["left_raw"].as_u64(), Some(1), "{v}");
    let tl = s.timeline();
    assert_eq!(tl.layers.len(), layers_before + 2);
    let names: Vec<&str> = tl.layers.iter().map(|l| l.name.as_str()).collect();
    let at = |n: &str| names.iter().position(|x| *x == n).unwrap_or_else(|| panic!("a layer named {n}: {names:?}"));
    let src = tl.layers.iter().position(|l| l.id == home).expect("the old layer");
    assert!(at("Front") < at("Back") && at("Back") < src, "the front instance on the top layer, both above their old layer: {names:?}");
    let left = tl.layer(home).and_then(|l| l.keyframe_at(0)).map(|k| k.elements.len());
    assert_eq!(left, Some(1), "only the raw square stays");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.timeline().layers.len(), layers_before, "one undo step");

    // A layer's camera depth goes with it; a faded layer and the end of a tween are refused.
    run(&mut s, "layer.set_depth", json!({"layer": home.0, "depth": 40}));
    run(&mut s, "edit.select_all", json!({}));
    let v = run(&mut s, "modify.distribute_to_layers", json!({}));
    let first = anicraft_doc::LayerId(v["layers"][0].as_u64().unwrap_or(0));
    assert_eq!(s.timeline().layer(first).map(|l| l.depth), Some(40.0));
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "layer.set_opacity", json!({"layer": home.0, "opacity": 50}));
    run(&mut s, "edit.select_all", json!({}));
    let e = s.execute("modify.distribute_to_layers", &json!({})).expect_err("a faded layer");
    assert!(e.to_string().contains("opacity"), "{e}");
    run(&mut s, "layer.set_opacity", json!({"layer": home.0, "opacity": 100}));
    run(&mut s, "timeline.insert_frame", json!({"layer": home.0, "frame": 0, "count": 9}));
    run(&mut s, "timeline.insert_keyframe", json!({"layer": home.0, "frame": 10}));
    run(&mut s, "timeline.create_tween", json!({"layer": home.0, "frame": 0}));
    run(&mut s, "timeline.goto", json!({"frame": 10}));
    run(&mut s, "edit.select_all", json!({}));
    let e = s.execute("modify.distribute_to_layers", &json!({})).expect_err("the end of a tween");
    assert!(e.to_string().contains("tweened"), "{e}");
}

/// #566: Match Size makes every selected object the largest one's size (or the stage's),
/// each keeping its top-left corner; Space Evenly makes the gaps between neighbours equal,
/// leaving the outer two where they are.
#[test]
fn match_size_and_space_evenly() {
    let mut s = Session::default();
    for (x, y, w, h) in [(10, 50, 20, 40), (200, 10, 60, 10), (90, 120, 30, 30)] {
        run(&mut s, "draw.rect", json!({"x": x, "y": y, "w": w, "h": h, "stroke": null}));
    }
    run(&mut s, "edit.select_all", json!({}));
    let boxes = |s: &Session| s.selection.ids().map(|id| s.element_bounds(id)).collect::<Vec<_>>();
    let before = boxes(&s);
    run(&mut s, "align.match_width", json!({}));
    let after = boxes(&s);
    let widest = before.iter().map(|b| b.width()).fold(0.0, f32::max);
    for (a, b) in after.iter().zip(&before) {
        assert!((a.width() - widest).abs() < 1e-3 && (a.height() - b.height()).abs() < 1e-3, "as wide as the widest, as tall as before: {a:?}");
        assert!((a.min - b.min).length() < 1e-3, "the left and top edges stay");
    }
    run(&mut s, "align.match_size", json!({"to_stage": true}));
    let (w, h) = (s.doc.stage.width as f32, s.doc.stage.height as f32);
    assert!(boxes(&s).iter().all(|b| (b.width() - w).abs() < 1e-2 && (b.height() - h).abs() < 1e-2), "the stage's size");
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "edit.undo", json!({}));

    // Space evenly: equal gaps between neighbours across, the outer two unmoved.
    run(&mut s, "align.space_h", json!({}));
    let mut b = boxes(&s);
    b.sort_by(|p, q| p.min.x.total_cmp(&q.min.x));
    let gaps: Vec<f32> = b.windows(2).map(|w| w[1].min.x - w[0].max.x).collect();
    assert!((gaps[0] - gaps[1]).abs() < 1e-3, "{gaps:?}");
    let mut was = before.clone();
    was.sort_by(|p, q| p.min.x.total_cmp(&q.min.x));
    assert!((b[0].min.x - was[0].min.x).abs() < 1e-3 && (b[2].max.x - was[2].max.x).abs() < 1e-3, "the outer two stay");
    run(&mut s, "align.space_v", json!({}));
    let mut b = boxes(&s);
    b.sort_by(|p, q| p.min.y.total_cmp(&q.min.y));
    let gaps: Vec<f32> = b.windows(2).map(|w| w[1].min.y - w[0].max.y).collect();
    assert!((gaps[0] - gaps[1]).abs() < 1e-3, "{gaps:?}");
    // Two objects have no gap between others to share.
    run(&mut s, "edit.deselect", json!({}));
    let ids: Vec<u64> = s.visible_elements().iter().take(2).map(|e| e.id.0).collect();
    run(&mut s, "element.select", json!({"ids": ids}));
    assert!(s.execute("align.space_h", &json!({})).is_err());
    // One long object over two short ones: no even spacing keeps their order, so nothing moves.
    let mut s = Session::default();
    for (x, w) in [(0, 200), (20, 20), (80, 20)] {
        run(&mut s, "draw.rect", json!({"x": x, "y": 0, "w": w, "h": 10, "stroke": null, "object": true}));
    }
    run(&mut s, "edit.select_all", json!({}));
    let before = boxes(&s);
    assert!(s.execute("align.space_h", &json!({})).is_err());
    assert_eq!(boxes(&s), before);
}

/// #301, #297: a raw rectangle (one fill and one stroke per side, ADR 0042) aligns, distributes,
/// turns and scales as one shape, so its outline stays on its fill.
#[test]
fn a_raw_drawing_aligns_distributes_and_turns_as_one() {
    use anicraft_geom::Rect;
    fn raw_rect(s: &mut Session) {
        run(
            s,
            "draw.rect",
            json!({"x": 100, "y": 100, "w": 200, "h": 100, "fill": "#3366ff", "stroke": "#000000", "stroke_width": 4, "object": false}),
        );
    }
    fn pieces(s: &Session) -> Vec<Rect> {
        s.visible_elements().iter().filter(|e| crate::merge::mergeable(e).is_some()).map(|e| s.element_bounds(e.id)).collect()
    }
    // Where each piece sits in the drawing's box: what aligning and distributing must keep.
    fn layout(s: &Session) -> Vec<[f32; 4]> {
        let p = pieces(s);
        let all = p.iter().fold(Rect::EMPTY, |r, b| r.union(b));
        p.iter().map(|b| [b.min.x - all.min.x, b.min.y - all.min.y, b.max.x - all.min.x, b.max.y - all.min.y]).collect()
    }
    fn same(a: &[[f32; 4]], b: &[[f32; 4]]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.iter().zip(y).all(|(p, q)| (p - q).abs() < 0.01))
    }
    for cmd in
        ["align.left", "align.hcenter", "align.right", "align.top", "align.vcenter", "align.bottom", "align.distribute_h", "align.distribute_v"]
    {
        let mut s = Session::default();
        raw_rect(&mut s);
        let shape = layout(&s);
        assert_eq!(shape.len(), 5, "one fill and four sides");
        for (x, y) in [(400, 300), (600, 40)] {
            run(&mut s, "draw.rect", json!({"x": x, "y": y, "w": 50, "h": 50, "fill": "#ff0000", "stroke": null, "object": true}));
        }
        run(&mut s, "edit.select_all", json!({}));
        let v = run(&mut s, cmd, json!({}));
        assert!(same(&layout(&s), &shape), "{cmd} {v}: the rectangle came apart: {:?}", pieces(&s));
    }
    // Alone, the drawing is one element: it aligns to the stage.
    let mut s = Session::default();
    raw_rect(&mut s);
    let shape = layout(&s);
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "align.left", json!({}));
    assert!(same(&layout(&s), &shape));
    // Its outline goes to the stage's edge, with its stroke over it (#569).
    let outline = s.selected_elements().iter().fold(Rect::EMPTY, |r, (l, e)| r.union(&s.element_outline_bounds_on(*l, e.id)));
    assert!(outline.min.x.abs() < 1e-3 && s.selection_bounds().min.x < outline.min.x, "{outline:?} {:?}", s.selection_bounds());

    // The Properties panel's Rotation and Scale fields: about the drawing's centre, as Rotate 90°
    // does.
    let mut s = Session::default();
    raw_rect(&mut s);
    run(&mut s, "edit.select_all", json!({}));
    let mut turned = Session::default();
    raw_rect(&mut turned);
    run(&mut turned, "edit.select_all", json!({}));
    run(&mut turned, "modify.rotate_cw", json!({}));
    run(&mut s, "element.set_transform", json!({"rotation": 90}));
    let (got, want) = (pieces(&s), pieces(&turned));
    assert!(got.iter().zip(&want).all(|(a, b)| (a.min - b.min).length() < 0.01 && (a.max - b.max).length() < 0.01), "{got:?} vs {want:?}");
    assert!(s.visible_elements().iter().all(|e| (e.transform.decompose().rotation.to_degrees() - 90.0).abs() < 1e-3), "each piece reads 90°");
    run(&mut s, "element.set_transform", json!({"rotation": 0}));
    run(&mut s, "element.set_transform", json!({"sx": 2}));
    let fill =
        s.visible_elements().iter().find(|e| matches!(&e.kind, ElementKind::Shape(sh) if sh.fill.is_some())).map(|e| s.element_bounds(e.id)).unwrap();
    assert!(
        (fill.min.x - 0.0).abs() < 0.01 && (fill.max.x - 400.0).abs() < 0.01 && (fill.min.y - 100.0).abs() < 0.01,
        "twice as wide about its centre: {fill:?}"
    );
    run(&mut s, "element.set_transform", json!({"sx": 1}));
    let mut fresh = Session::default();
    raw_rect(&mut fresh);
    assert!(same(&layout(&s), &layout(&fresh)) && (s.selection_bounds().min - fresh.selection_bounds().min).length() < 0.01, "back where it was");
}

/// #568: inside a symbol, To Stage aligns to the symbol's own space: centring puts the
/// artwork's centre on the symbol's registration point, not the middle of the document's stage.
#[test]
fn align_to_stage_inside_a_symbol_centres_on_its_registration_point() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 40, "y": 60, "w": 100, "h": 100, "stroke": null}));
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "modify.convert_to_symbol", json!({"name": "Box"}));
    let inst = s.selection.ids().next().unwrap();
    run(&mut s, "symbol.edit", json!({"id": inst.0}));
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "align.hcenter", json!({"to_stage": true}));
    run(&mut s, "align.vcenter", json!({"to_stage": true}));
    let c = s.selection_bounds().center();
    assert!(c.x.abs() < 0.01 && c.y.abs() < 0.01, "centred on the registration point: {c:?}");
    // A group opened inside the symbol is still inside it.
    run(&mut s, "element.translate", json!({"dx": 70, "dy": 30}));
    run(&mut s, "modify.group", json!({}));
    let group = s.selection.ids().next().unwrap();
    run(&mut s, "symbol.edit", json!({"id": group.0}));
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "align.hcenter", json!({"to_stage": true}));
    let c = s.selection_bounds().center();
    assert!(c.x.abs() < 0.01, "inside a group in the symbol, still its registration point: {c:?}");
    // On the stage itself, To Stage is still the document's stage.
    run(&mut s, "symbol.exit", json!({"all": true}));
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "align.hcenter", json!({"to_stage": true}));
    let c = s.selection_bounds().center();
    assert!((c.x - s.doc.stage.width as f32 / 2.0).abs() < 0.01, "{c:?}");
}

/// #569: align lines up where a shape's outline is, not the edge of its stroke, so a thick
/// stroke hangs over the edge it is aligned to, and changing its width moves nothing.
#[test]
fn align_lines_up_outlines_not_stroke_edges() {
    use anicraft_geom::Rect;
    for object in [false, true] {
        let mut s = Session::default();
        run(&mut s, "draw.rect", json!({"x": 100, "y": 100, "w": 200, "h": 100, "fill": "#3366ff", "stroke": "#000000", "stroke_width": 16, "object": object}));
        run(&mut s, "edit.select_all", json!({}));
        let outline = |s: &Session| s.selected_elements().iter().fold(Rect::EMPTY, |r, (l, e)| r.union(&s.element_outline_bounds_on(*l, e.id)));
        let covered = |s: &Session| s.selected_elements().iter().fold(Rect::EMPTY, |r, (l, e)| r.union(&s.element_bounds_on(*l, e.id)));
        run(&mut s, "align.left", json!({"to_stage": true}));
        run(&mut s, "align.top", json!({"to_stage": true}));
        let (o, c) = (outline(&s), covered(&s));
        assert!(o.min.x.abs() < 0.01 && o.min.y.abs() < 0.01, "the outline's corner is on the stage's (object: {object}): {o:?}");
        assert!(c.min.x < o.min.x && c.min.y < o.min.y, "the stroke hangs over the edge (object: {object})");
    }
    // A turned outline is measured by its own points, not by its unturned box turned with it.
    let mut s = Session::default();
    run(&mut s, "draw.ellipse", json!({"x": 100, "y": 100, "w": 200, "h": 40, "stroke": null, "object": true}));
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "element.set_transform", json!({"rotation": 45}));
    let (l, e) = s.selected_elements()[0].clone();
    let outline = s.element_outline_bounds_on(l, e.id);
    let boxed = s.display_list().items.iter().filter(|i| i.element == e.id).fold(Rect::EMPTY, |r, i| r.union(&i.path.bounds().transformed(&i.transform)));
    assert!(outline.width() < boxed.width() - 1.0, "{outline:?} inside {boxed:?}");
}

#[test]
fn svg_frame_export_writes_vectors_and_asks_before_replacing() {
    let dir = std::env::temp_dir().join(format!("anicraft-svg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("frame.svg");
    let _ = std::fs::remove_file(&path);
    let mut s = Session::new(sample::demo());
    let p = json!({"path": path.display().to_string(), "frame": 10});
    let v = run(&mut s, "file.export_svg", p.clone());
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(v["bytes"].as_u64().unwrap() as usize, text.len());
    assert!(text.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1280\" height=\"720\""));
    assert!(text.contains("radialGradient") || text.contains("linearGradient"), "the sample's gradients stay vector");
    assert_eq!(text, crate::cmds_file::frame_svg(&s.doc, 10));
    assert!(s.execute("file.export_svg", &p).is_err(), "replacing a file needs consent");
    run(&mut s, "file.export_svg", json!({"path": path.display().to_string(), "frame": 10, "confirm": true}));
    assert!(s.execute("file.export_svg", &json!({"path": dir.join("x.svg").display().to_string(), "frame": 9999})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn svg_round_trip_looks_the_same_and_imports_as_one_undo_step() {
    let dir = std::env::temp_dir().join(format!("anicraft-svg-rt-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let svg = dir.join("scene.svg");
    let _ = std::fs::remove_file(&svg);
    let mut src = Session::new(sample::demo());
    run(&mut src, "file.export_svg", json!({"path": svg.display().to_string(), "frame": 10}));

    // Import it into an empty document of the same size, at the playhead (frame 3).
    let mut s = Session::default();
    run(&mut s, "timeline.insert_frame", json!({"count": 5}));
    run(&mut s, "timeline.goto", json!({"frame": 3}));
    let layers_before = s.doc.timeline(s.scene).layers.len();
    let v = run(&mut s, "file.import", json!({"path": svg.display().to_string()}));
    assert!(v["elements"].as_u64().unwrap() >= 5);
    assert_eq!(s.doc.timeline(s.scene).layers.len(), layers_before + 1);
    assert_eq!(s.active_layer().unwrap().name, "scene");
    assert_eq!(s.selection.len() as u64, v["elements"].as_u64().unwrap(), "the imported shapes are selected");
    assert!(anicraft_doc::evaluate(&s.doc, 2).items.is_empty(), "nothing before the playhead");

    // Pixel for pixel (nearly): the same picture comes back.
    let a = anicraft_render::render_frame(&src.doc, 10, 0.25).unwrap().to_rgba8();
    let b = anicraft_render::render_frame(&s.doc, 3, 0.25).unwrap().to_rgba8();
    let diff = a.iter().zip(&b).map(|(x, y)| (i32::from(*x) - i32::from(*y)).unsigned_abs() as f64).sum::<f64>() / a.len() as f64;
    assert!(diff < 1.0, "mean difference {diff:.3} of 255");

    // One undo step removes the whole import.
    s.undo().unwrap();
    assert_eq!(s.doc.timeline(s.scene).layers.len(), layers_before);
    // Anything but SVG, or a file that is not SVG, is refused cleanly.
    assert!(s.execute("file.import", &json!({"path": dir.join("x.png").display().to_string()})).is_err());
    let fake = dir.join("fake.svg");
    std::fs::write(&fake, "<html/>").unwrap();
    assert!(s.execute("file.import", &json!({"path": fake.display().to_string()})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn svg_import_matches_stage_only_when_requested_and_undoes_together() {
    let dir = std::env::temp_dir().join(format!("anicraft-svg-stage-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let svg = dir.join("badge.svg");
    std::fs::write(&svg, r#"<svg width="40.5" height="20.25"><rect width="40.5" height="20.25"/></svg>"#).unwrap();
    let mut s = Session::default();
    run(&mut s, "file.new", json!({"width": 160, "height": 80, "fps": 30}));
    let previous = s.doc.stage;
    let name = svg.display().to_string();
    run(&mut s, "file.import", json!({"path": name}));
    assert_eq!(s.doc.stage, previous);
    let centered = s.visible_elements()[0].transform.translation();
    assert!(centered.x > 0.0 && centered.y > 0.0, "the default import still centres the file");
    s.undo().unwrap();

    let report = run(&mut s, "file.import", json!({"path": name, "match_stage": true}));
    let stage = s.doc.stage;
    assert_eq!(stage.width, report["width"].as_f64().unwrap().ceil() as u32);
    assert_eq!(stage.height, report["height"].as_f64().unwrap().ceil() as u32);
    assert_eq!(stage.fps, previous.fps);
    let offset = s.visible_elements()[0].transform.translation();
    assert!(offset.x.abs() < 1e-5 && offset.y.abs() < 1e-5, "the SVG starts at the new stage's origin: {offset:?}");
    s.undo().unwrap();
    assert_eq!(s.doc.stage, previous);
    assert!(s.visible_elements().is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn animated_gif_export() {
    let dir = std::env::temp_dir().join(format!("anicraft-gif-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ball.gif");
    let mut s = Session::new(sample::demo());
    let v = run(&mut s, "file.export_gif", json!({"path": path.display().to_string(), "scale": 0.125}));
    assert_eq!(v["frames"], 48);
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..6], b"GIF89a");
    // decode: 48 frames, 160×90, total delay ≈ 2 s at 24 fps
    let info = craft_gif::scan(&bytes, 1024).unwrap();
    assert_eq!((info.width, info.height), (160, 90));
    let n = info.frames.len();
    let total: u32 = info.frames.iter().map(|f| u32::from(f.delay_cs)).sum();
    assert_eq!(n, 48);
    assert_eq!(total, 200, "delays sum to exactly 2 s");
    // overwriting asks; absurd sizes are refused
    assert!(s.execute("file.export_gif", &json!({"path": path.display().to_string()})).is_err());
    assert!(s.execute("file.export_gif", &json!({"path": dir.join("big.gif").display().to_string(), "scale": 8})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gif_delays_are_exact_on_average() {
    let d = cmds_file::gif_delays(30, 30.0);
    assert_eq!(d.iter().map(|&x| u32::from(x)).sum::<u32>(), 100);
    assert!(d.iter().all(|&x| x == 3 || x == 4));
    assert!(cmds_file::gif_delays(5, f32::NAN).iter().all(|&x| x >= 2));
}

#[test]
fn failed_command_is_atomic() {
    let mut s = Session::default();
    let before = s.doc.clone();
    assert!(s.execute("draw.rect", &json!({"x": 0, "y": 0, "w": 10})).is_err());
    assert_eq!(s.doc, before);
    assert!(!s.can_undo());
}

#[test]
fn keyframes_and_tween_from_commands() {
    let mut s = Session::default();
    run(&mut s, "draw.ellipse", json!({"x": 0, "y": 0, "w": 20, "h": 20}));
    run(&mut s, "timeline.goto", json!({"frame": 10}));
    run(&mut s, "timeline.insert_keyframe", json!({}));
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "element.translate", json!({"dx": 100, "dy": 0}));
    run(&mut s, "timeline.goto", json!({"frame": 0}));
    run(&mut s, "timeline.create_tween", json!({"easing": "Linear"}));
    assert_eq!(s.frame_count(), 11);
    s.set_frame(5);
    let el = &s.visible_elements()[0];
    assert!((el.transform.translation().x - 60.0).abs() < 1e-3, "{:?}", el.transform);
    // F6 inside the tween keeps the motion unchanged.
    run(&mut s, "timeline.insert_keyframe", json!({}));
    let el2 = &s.visible_elements()[0];
    assert!((el2.transform.translation().x - 60.0).abs() < 1e-3);
    s.set_frame(7);
    assert!((s.visible_elements()[0].transform.translation().x - 80.0).abs() < 1e-3);
}

#[test]
fn editing_inside_tween_auto_keys() {
    let mut s = Session::new(sample::demo());
    let ball = s.doc.timeline(s.scene).layers[0].id;
    run(&mut s, "layer.select", json!({"layer": ball.0}));
    s.set_frame(6);
    run(&mut s, "edit.select_all", json!({}));
    let keys_before = s.active_layer().map_or(0, |l| l.keyframes.len());
    run(&mut s, "element.translate", json!({"dx": 0, "dy": -50}));
    assert_eq!(s.active_layer().map_or(0, |l| l.keyframes.len()), keys_before + 1);
}

#[test]
fn insert_and_remove_frames() {
    let mut s = Session::default();
    run(&mut s, "timeline.insert_frame", json!({"frame": 9}));
    assert_eq!(s.frame_count(), 10);
    run(&mut s, "timeline.insert_frame", json!({"frame": 3}));
    assert_eq!(s.frame_count(), 11);
    run(&mut s, "timeline.remove_frame", json!({"frame": 0}));
    assert_eq!(s.frame_count(), 10);
    assert!(s.execute("timeline.remove_frame", &json!({"frame": 50})).is_err());
}

#[test]
fn layers() {
    let mut s = Session::default();
    run(&mut s, "layer.new", json!({"name": "Top"}));
    assert_eq!(s.doc.timeline(s.scene).layers[0].name, "Top");
    run(&mut s, "layer.toggle_lock", json!({}));
    assert!(s.execute("draw.rect", &json!({"x": 0, "y": 0, "w": 10, "h": 10})).is_err());
    run(&mut s, "layer.delete", json!({}));
    assert!(s.execute("layer.delete", &json!({})).is_err(), "last layer must stay");
}

#[test]
fn convert_to_symbol_and_break_apart_preserve_pixels() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 10, "y": 10, "w": 60, "h": 40, "fill": "#ff0000"}));
    run(&mut s, "draw.ellipse", json!({"x": 50, "y": 30, "w": 60, "h": 60, "fill": "#00ff00"}));
    let before = commands_png(&s);
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "modify.convert_to_symbol", json!({"name": "Thing"}));
    assert_eq!(s.doc.library.len(), 1);
    assert_eq!(s.visible_elements().len(), 1);
    assert_eq!(commands_png(&s), before, "converting must not move anything");
    run(&mut s, "modify.break_apart", json!({}));
    assert_eq!(s.visible_elements().len(), 2);
    assert_eq!(commands_png(&s), before);
}

fn commands_png(s: &Session) -> Vec<u8> {
    match anicraft_render::render_frame(&s.doc, s.frame, 0.25) {
        Ok(p) => p.to_rgba8(),
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn pick_selects_topmost() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 100}));
    let a = s.selection.ids().next().unwrap();
    run(&mut s, "draw.rect", json!({"x": 50, "y": 50, "w": 100, "h": 100}));
    let b = s.selection.ids().next().unwrap();
    run(&mut s, "element.pick", json!({"x": 75, "y": 75}));
    assert_eq!(s.selection.ids().collect::<Vec<_>>(), vec![b]);
    run(&mut s, "element.pick", json!({"x": 10, "y": 10}));
    assert_eq!(s.selection.ids().collect::<Vec<_>>(), vec![a]);
    run(&mut s, "element.pick", json!({"x": 500, "y": 500}));
    assert!(s.selection.is_empty());
}

#[test]
fn save_load_round_trip() {
    let dir = std::env::temp_dir().join(format!("anicraft-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("demo.anicraft");
    let mut s = Session::new(sample::demo());
    run(&mut s, "file.save", json!({"path": path.display().to_string()}));
    let mut t = Session::default();
    run(&mut t, "file.open", json!({"path": path.display().to_string()}));
    assert_eq!(s.doc, t.doc);
    let _ = std::fs::remove_dir_all(&dir);
}

/// One test per starting document, `panic_hunt_every_command::<start>`, so the test runner
/// runs them side by side: as one test the sweep took 318 s of the 319 s the engine's tests
/// take (docs/reviews/2026-11-principal-review.md). The names are the starting documents in
/// the order [`panic_hunt`] lists them.
macro_rules! panic_hunts {
    ($($start:ident),*) => {
        const HUNTS: &[&str] = &[$(stringify!($start)),*];
        mod panic_hunt_every_command {
            $(
                #[test]
                fn $start() {
                    super::panic_hunt(stringify!($start));
                }
            )*
        }
    };
}
panic_hunts!(blank, demo, with_sound, arm, on_path, raw, rig, shaped, mixed, warped, layered, in_symbol, keyed, library, button, grouped, eased);

/// Adversarial params for every command, from the starting document called `only`: must return
/// Ok or Err, never panic. Every start gets the whole hostile list, whichever is run.
fn panic_hunt(only: &str) {
    let mut hostile: Vec<Value> = vec![
        Value::Null,
        json!({}),
        json!([]),
        json!("x"),
        json!({"x": null, "y": "a", "w": -1e30, "h": f64::MAX}),
        json!({"x": 1e300, "y": -1e300, "w": 0, "h": 0}),
        json!({"x": 0, "y": 0, "w": 1e7, "h": 1e7, "fill": "#zzzzzz"}),
        json!({"x": 1, "y": 1, "w": 10, "h": 10, "radius": -5, "stroke_width": 1e9}),
        json!({"frame": u64::MAX, "layer": u64::MAX}),
        json!({"frame": 99_999, "layer": 0}),
        json!({"frame": -1, "index": 1e9}),
        json!({"ids": [1, 2, 3, u64::MAX], "add": "yes"}),
        json!({"ids": "nope"}),
        json!({"dx": f64::MIN_POSITIVE, "dy": 1e-30, "alpha": 2.0}),
        json!({"sx": 0, "sy": 1e9, "rotation": 1e9}),
        json!({"easing": {"bezier": [1, 2]}, "label": ""}),
        json!({"easing": {"classic": "a"}}),
        json!({"easing": 7}),
        json!({"cx": 0, "cy": 0, "outer": 1e9, "points": 2}),
        json!({"cx": 0, "cy": 0, "outer": 10, "inner": -10, "points": 64}),
        json!({"x0": 0, "y0": 0, "x1": 0, "y1": 0}),
        json!({"name": "", "symbol": 0}),
        json!({"color": null, "width": -1}),
        json!({"width": 0, "height": 999_999, "fps": 0}),
        json!({"background": "#12345"}),
        json!({"layers": [1, 2, 3], "from": 0, "to": 100, "by": -5, "layer_by": -9999999}),
        json!({"from": 0, "to": 50, "by": 2, "layer_by": 1}),
        json!({"x": 0, "y": 0, "gap": 1e9, "color": "#zz", "width": 0}),
        json!({"x": 50, "y": 50, "gap": 999, "width": 999}),
        json!({"layers": [0, 1, 2, u64::MAX], "frame": 3, "count": 10_000, "from": 0, "to": 100_000, "by": -100_000}),
        json!({"layers": [], "from": 99_999, "by": 1e30, "count": 0}),
        json!({"d": "M0 0 L1e30 1e30 Z", "points": [[0, 0], [1e30, 1]], "mode": "ink"}),
        json!({"d": "M 0 0 C", "points": [[0, 0]], "mode": "straighten", "tolerance": 0}),
        json!({"id": 3, "points": [[0, 0], [99, 9], [1, 2]], "dx": 1e30, "dy": 0, "cmds": [0, 1, 2, 3, 4, 5, 99], "cmd": 0, "smooth": true}),
        json!({"id": 5, "points": [[1, 1]], "dx": 3, "dy": 4, "x": 0, "y": 0, "slop": 1e9, "cmds": [1, 1, 0], "cmd": 1, "smooth": false}),
        json!({"id": 3, "profile": [[0, 1e30, -5], ["x"], [0.5, 16, 16]], "index": u64::MAX, "t": -0.5, "left": 1e9, "width": f64::MAX}),
        json!({"id": 3, "profile": "taper_both", "index": 0, "t": 1, "x": 1e30, "y": -1e30, "left": 0, "right": 16}),
        json!({"profile": (0..500).map(|i| json!([f64::from(i) / 500.0, 2, 2])).collect::<Vec<_>>()}),
        json!({"mode": "grid", "rows": 0, "columns": u64::MAX, "spacing_x": -1e38, "flip_on_reverse": "yes"}),
        json!({"mode": "grid", "rows": 3, "columns": 2, "spacing_x": -50, "spacing_y": -25}),
        // Brush presets, curves and the Paint Brush (ADR 0068): junk, extremes, both modes.
        json!({"points": [[0, 0, 0.5], [300, 40, 1], [600, 0, 0]], "preset": "chalk", "as_stroke": true, "curve": [[0, 1], [0.5, 0], [1, 1]], "taper_start": 50, "taper_end": 50}),
        json!({"points": [[0, 0], [1e5, 1e5]], "preset": "dotted", "spacing": 5, "jitter": 50, "size": 2000, "name": "x", "to": "y"}),
        json!({"points": [[0, 0], [10, 0]], "preset": "nope", "curve": "wobbly", "spacing": 1, "jitter": -1, "name": "", "from": "missing", "names": [1, 2]}),
        json!({"points": [[f64::MAX, 0]], "curve": [[f64::NAN, 2]], "pressure_size": "yes", "pressure_opacity": 1, "as_stroke": "no", "name": "Chalk", "to": "Pencil"}),
        json!({"points": (0..2000).map(|i| json!([f64::from(i), f64::from(i % 7) * 3.0, f64::from(i % 3) * 0.5])).collect::<Vec<_>>(), "preset": "ink_pen", "as_stroke": true, "name": "a".repeat(5000)}),
        // Swatches (ADR 0078): junk kinds, indices and paints, both targets, a missing file.
        json!({"index": 0, "from": 18, "to": 0, "target": "stroke", "name": "a".repeat(5000)}),
        json!({"index": 12, "target": "stroke", "selection": false, "type": "radial", "stops": [{"offset": 0, "color": "#000000"}, {"offset": 1, "color": "#ffffff"}], "focal": 0.98, "at": 0}),
        json!({"index": u64::MAX, "from": "nowhere", "target": 3, "type": "conic", "stops": [{"offset": 2, "color": "#00"}], "spread": "wrap", "path": "no/such/palette.gpl"}),
        json!({"color": "#ff000000", "name": "\u{0}\n", "at": u64::MAX, "replace": true, "path": ""}),
        // Stroke styles (ADR 0046): junk, extremes and patterns that would be very fine.
        json!({"cap": "none", "join": "miter", "miter": 100, "dash": [0, 1e-30], "dash_offset": -1e4, "style": "dashed"}),
        json!({"cap": 7, "join": "mitre", "miter": f64::NAN, "dash": vec![1e4; 16], "dot_spacing": 0, "style": "dotted"}),
        json!({"style": "dotted", "dot_spacing": 0, "x0": 0, "y0": 0, "x1": 1e6, "y1": 1, "stroke_width": 1000}),
        json!({"dash": [0.001, 0.001], "x0": -1e6, "y0": 0, "x1": 1e6, "y1": 0, "x": 0, "y": 0}),
        json!({"dash": "x", "cap": "square", "style": "ragged", "dash_offset": 1e30}),
        json!({"sound": SOUND, "sync": "stream", "repeat": 9999, "loop": true, "extend": true, "frame": 99_999}),
        json!({"sound": SOUND, "sync": "nope", "repeat": 0, "loop": "x", "name": ""}),
        json!({"sound": SOUND, "frame": 3, "extend": true, "name": "renamed"}),
        json!({"sound": u64::MAX, "repeat": 1e9}),
        json!({"sound": "a", "sync": 3}),
        // Audio to keyframes and lip-sync (ADR 0114): every property at its limits, ranges
        // past the sound, mouths that aren't frames, on whatever layer and object is there.
        json!({"property": "scale", "min": 1, "max": 10_000, "threshold": 0, "smoothing": 24, "step": 1, "output": "keyframes", "to": 99_999}),
        json!({"property": "rotation", "min": -3600, "max": 3600, "output": "motion", "channel": "left", "step": 240, "layer": 2}),
        json!({"property": "first_frame", "min": 0, "max": 100_000, "threshold": 0.99, "from": 0, "to": 0, "mouths": {"rest": u64::MAX, "open": "nope"}}),
        json!({"property": "alpha", "min": 100, "max": 0, "sound_layer": u64::MAX, "sound_frame": u64::MAX, "hold": 12, "what": "visemes"}),
        json!({"property": "x", "min": -1e5, "max": 1e5, "from": 5, "to": 2, "element": u64::MAX, "mouths": [1, 2], "hold": 0, "what": 7}),
        json!({"property": "y", "min": f64::NAN, "max": 1e30, "threshold": -1, "smoothing": 1e9, "channel": "middle", "step": 0, "output": "film", "mouths": {"grin": 1}}),
        json!({"property": "scale_x", "min": 100, "max": 150, "sound_layer": 1, "sound_frame": 0, "layer": 1, "from": 0, "to": 100_000, "hold": 2, "mouths": {"closed": 0, "wide": 0}}),
        // Effects, envelopes and layer volumes (ADR 0039).
        json!({"effect": "custom", "envelope": [{"at": 1e300, "left": 2, "right": -1}], "volume": 1e30, "muted": "x"}),
        json!({"effect": "fade_in", "envelope": (0..40).map(|i| json!([i, 0.5, 0.5])).collect::<Vec<_>>(), "volume": -0.5}),
        json!({"effect": "nope", "envelope": [[0, 1]], "volume": 0.5, "muted": true}),
        json!({"effect": "custom", "sync": "stream", "loop": true, "envelope": [[0, 0, 1], [86_400, 1, 0]]}),
        json!({"effect": 7, "envelope": "x", "volume": f64::NAN}),
        json!({"hint": "a", "x": 1e7, "y": -1e7, "side": "end"}),
        json!({"hint": u64::MAX, "side": "middle", "x": 0, "y": 0}),
        json!({"hint": "zz", "frame": 0}),
        json!({"filters": [{"type": "bevel", "blur_x": 1e30, "distance": -1e30, "angle": f64::MAX, "side": "full", "shadow_color": "#zz"}]}),
        json!({"filters": [{"type": "gradient_glow", "stops": [1, "x", null]}, {"type": "gradient_bevel", "stops": "x"}]}),
        json!({"filters": [{"type": "gradient_bevel", "stops": [{"offset": 1e30, "color": {"r": 9, "g": -9, "b": 0, "a": 2}}], "strength": -1, "quality": 255}]}),
        json!({"orient": true, "d": "M0 0 C 1e5 -1e5 -1e5 1e5 10 10 Q 5 5 0 0 Z M 9 9 L 1 1"}),
        json!({"orient": "x", "d": 5, "property": "x", "value": 1e6}),
        json!({"orient": false, "d": "M 1e6 1e6 L -1e6 -1e6", "dx": 1e6, "dy": -1e6}),
        // Motion path points (ADR 0038): ends, repeats and out-of-range anchors, segments.
        json!({"anchors": [0, 1, 2, 3, u64::MAX], "anchor": 1, "smooth": true, "segment": 1, "t": 0.5}),
        json!({"anchors": [1, 1, 1], "anchor": u64::MAX, "smooth": false, "segment": u64::MAX, "t": f64::NAN}),
        json!({"x": 75, "y": 0, "slop": 1000, "anchors": [1], "anchor": 0, "smooth": true, "dx": -0.5, "dy": 3}),
        // Brush strokes: huge tips over long drags, specks, pressure at the limits.
        json!({"points": [[0, 0, 0.0], [99_999, 99_999, 1.0], [-99_999, 5, 0.5]], "size": 2000, "shape": "square", "angle": 1e6, "roundness": 5, "smoothing": 0, "mode": "behind", "unit": 0.001}),
        json!({"points": (0..3000).map(|i| json!([i % 7, (i * 13) % 11, f64::from(i % 3) * 0.5])).collect::<Vec<_>>(), "size": 0.1, "mode": "fills", "smoothing": 100, "unit": 1000}),
        json!({"points": [[5, 5, -1], [6, 6, "x"]], "shape": 3, "mode": null, "roundness": f64::NAN}),
        // Eraser and Eyedropper (ADR 0034): strokes over the raw shapes, a tip larger than the
        // stage, picks into the other swatch, styles applied to whatever is selected.
        json!({"points": [[0, 0], [40, 40], [90, 5]], "size": 30, "mode": "selected_fills", "x": 30, "y": 30, "slop": 0}),
        json!({"points": [[45, 45]], "size": 2000, "mode": "inside", "x": 45, "y": 45, "other": true, "fill": false, "stroke": true}),
        json!({"points": [[5, 5], [55, 55]], "size": 4, "mode": "lines", "shape": "square", "x": 1, "y": 1, "fill": "yes"}),
        // The Selection tool on raw shapes (ADR 0041): corners and edges of the raw rectangles,
        // stale and hostile point lists, huge snaps and marquees, segments that aren't there.
        json!({"x": 30, "y": 30, "to_x": 1e7, "to_y": -1e7, "snap": 1e9, "merge": false, "dx": 1e7, "dy": -1e7}),
        json!({"x": 60, "y": 45, "to_x": 30.1, "to_y": 30, "snap": 10, "points": [[1, 99_999], [u64::MAX, 0]], "cmd": 1, "t": 2}),
        json!({"x": 45, "y": 30, "dx": 5, "dy": 5, "cmd": u64::MAX, "t": f64::NAN, "id": 2, "slop": 1e9}),
        json!({"x0": 10, "y0": 10, "x1": 45, "y1": 75, "add": true, "from": [1, 2, 3], "snap": 3}),
        json!({"x0": -1e7, "y0": 1e7, "x1": 1e7, "y1": -1e7, "add": false, "from": [45, 45], "snap": 0.2}),
        json!({"x0": 30, "y0": 30, "x1": 30, "y1": 30, "point_slop": -5, "ids": [u64::MAX], "points": "x"}),
        // Lasso selection (`raw.select_area`, #515): empty, NaN, huge, degenerate, self-crossing and over-limit loops.
        json!({"points": [], "add": false}),
        json!({"points": [[0, 0], [f64::NAN, 10], [10, 10]], "add": true}),
        json!({"points": [[-1e30, 0], [1e30, 1e30], [0, -1e30]], "add": false}),
        json!({"points": [[0, 0], [100, 100], [100, 0], [0, 100]], "add": false}),
        json!({"points": (0..10_005).map(|i| json!([i, i % 3])).collect::<Vec<_>>()}),
        // Distort, the primitives and the Magic Wand (ADR 0142): frames folded, far away and
        // short of corners, radii and angles out of range, wands at the limits.
        json!({"corners": [[1e6, -1e6], [0, 0], [0, 0], [-1e6, 1e6]], "index": 9, "x": 30, "y": 30, "tolerance": 0.001, "below": 0, "above": 180}),
        json!({"corners": [[0, 0], [f64::NAN, 1]], "index": 2, "x": -1e6, "y": 1e6, "radii": [1e30, -1e30, 0, "x"], "radius": -1e6, "w": 1e6, "h": 0.5}),
        json!({"x": 30, "y": 30, "w": 40, "h": 40, "radii": [-500, 500, 3, 0], "start": 359.99, "end": 0.01, "inner": 99, "close": false, "threshold": 200, "smoothing": "pixels", "add": true}),
        json!({"x": 45, "y": 45, "w": -1e6, "h": 1e6, "start": 360, "end": 360, "inner": 100, "close": "no", "threshold": u64::MAX, "smoothing": 3, "id": 3}),
        // Subselection on raw shapes (ADR 0042): handles that aren't there or move too far,
        // anchors to move along that are hostile, connected sets of anything.
        json!({"id": 3, "cmd": 1, "slot": 2, "dx": 1e30, "dy": 0, "x": 30, "y": 30, "to_x": 31, "to_y": 30, "with": [[30, 30], [1e30, 0]]}),
        json!({"id": 5, "cmd": u64::MAX, "slot": 9, "dx": 1, "dy": 1, "with": "x", "x0": 0, "y0": 0, "x1": 1e9, "y1": 1e9}),
        json!({"id": 4, "cmd": 2, "slot": 1, "dx": -3, "dy": 2, "x": 60, "y": 60, "to_x": 61, "to_y": 61, "with": [[60, 60], [30, 90], [90, 30]], "merge": false}),
        // Styled text (ADR 0085): thousands of runs, hostile sizes, ranges and links.
        json!({"text": "ab
cd", "start": 1, "end": 99_999, "runs": (0..12_000).map(|i| json!({"chars": i % 3, "size": 10 + i % 5})).collect::<Vec<_>>(), "paragraphs": [{"indent": 1e9}], "shift": "superscript", "url": "javascript:x", "underline": "y"}),
        json!({"start": u64::MAX, "end": 0, "size": 12, "shift": "sub", "runs": "x", "paragraphs": 3}),
        json!({"text": "Hi
there", "runs": [{"chars": 1, "bold": true, "shift": "superscript", "color": "#ff0000", "url": "https://a.b"}, {"chars": u32::MAX, "size": 2000, "letter_spacing": -1000}], "paragraphs": [{"align": "right", "left_margin": 1000, "right_margin": 1000}, {"indent": -1000}, {}], "start": 0, "end": 1, "underline": true, "indent": -1000}),
        // Kept scripts (ADR 0013 tier 1): odd text, unknown languages, class names that aren't.
        json!({"text": "\u{0}\r\n]]>\u{202e}stop();", "language": "other", "class": "a.b", "base": "c", "symbol": 1}),
        json!({"text": "x".repeat(1 << 20), "language": 3, "class": "not a class", "base": ""}),
        json!({"text": "", "language": "ActionScript3", "class": "", "base": "Orphan"}),
        // Bones (ADR 0043): the rigged session's bones are 100 and 102 (its armature layer 101),
        // its instances 10–12.
        json!({"bone": 102, "x": 1e30, "y": -1e30, "local": [1e9, "a"], "frame": 99_999}),
        json!({"bone": 102, "x": 0, "y": 0, "local": [f64::MAX, 0], "angle": 1e9, "rotate_by": -1e9, "dx": 1e7, "dy": -1e7}),
        json!({"bone": 100, "min": 400, "max": -400, "constrain": true, "pinned": "x"}),
        json!({"bone": 100, "min": 10, "max": 10, "constrain": "yes", "pinned": true, "x": 250, "y": 250}),
        json!({"from": 10, "to": 12, "head": [0, 0], "tail": [1e30, 0], "name": "x".repeat(300)}),
        json!({"from": 12, "to": 10, "head": [5], "tail": "x", "bone": u64::MAX}),
        json!({"from": 11, "to": 13, "head": [-1e6, 1e6], "layer": 101}),
        // Springs and joint translation (ADR 0084): hostile strengths, damping and limits.
        json!({"bone": 102, "axis": "x", "enabled": true, "constrain": true, "min": 1e30, "max": -1e30, "strength": 1e30, "damping": -1e30, "slide_x": 1e30, "slide_y": f64::NAN}),
        json!({"bone": 102, "axis": "y", "enabled": "yes", "constrain": false, "min": -10_000, "max": 10_000, "strength": 100, "damping": 0, "slide_y": -10_000, "x": 1e5, "y": -1e5}),
        json!({"bone": 100, "axis": 7, "min": 0, "max": 0, "strength": 0.000_001, "damping": 99.999_99, "slide_x": 0.5, "enabled": false}),
        json!({"bone": u64::MAX, "axis": "x", "strength": f64::MAX, "damping": f64::MIN, "enabled": true, "layer": 101}),
        // Shape armatures (ADR 0071): the shaped session's tail is 3, its bones 100 and 103.
        json!({"shape": 3, "head": [1e30, 0], "tail": [-1e30, 0], "parent": 103, "points": [0, 1, u64::MAX], "mode": "add"}),
        json!({"shape": 3, "head": [150, 150], "tail": [150, 150], "bone": 103, "points": (0..30).collect::<Vec<_>>(), "mode": "remove"}),
        json!({"parent": 100, "tail": [250, 290], "bone": 100, "points": [], "mode": "auto", "points_": true}),
        json!({"bone": 100, "points": ["a", -1, 1e30], "mode": 7}),
        // Edit Multiple Frames (ADR 0047): ranges past the end or reversed, items that aren't
        // there or aren't triples, moves at the limits.
        json!({"first": 0, "last": 99_999, "dx": 1e7, "dy": -1e7, "items": [[0, 0, 1], "x", [u64::MAX, u64::MAX, u64::MAX]]}),
        json!({"first": u64::MAX, "last": 0, "dx": 5, "dy": 5, "items": []}),
        json!({"first": 40, "last": 0, "dx": 3, "dy": -2}),
        json!({"first": 0, "last": 100_001, "dx": f64::NAN, "dy": 0, "items": [[1, 2]]}),
        // Edit Multiple Frames, complete (ADR 0051): transforms at the limits, pivots and edges
        // that aren't, pastes onto ranges with nothing in them, merges of what isn't raw.
        json!({"first": 0, "last": 99_999, "a": 0, "b": 0, "c": 0, "d": 0, "e": 1e30, "f": 0, "merge": "x"}),
        json!({"first": 0, "last": 50, "a": 1e9, "b": 1, "c": 1, "d": 1e-9, "e": 0, "f": f64::NAN}),
        json!({"first": 0, "last": 50, "rotate": 1e9, "scale_x": 1e-9, "scale_y": -1e9, "skew_x": 90, "skew_y": -90, "pivot": [1e30, 0]}),
        json!({"first": 0, "last": 50, "rotate": 45, "skew_x": 89.999, "pivot": [5], "edge": "nope", "to_stage": "x"}),
        json!({"first": 0, "last": 50, "scale_x": -1, "pivot": [0, 0], "edge": "vcenter", "to_stage": true, "merge": false}),
        json!({"first": 3, "last": 1, "edge": "right", "layer": u64::MAX, "items": [[0, 0, 0]]}),
        json!({"first": 0, "last": 99_999, "layer": 0, "items": (0..200).map(|i| json!([i, i, i])).collect::<Vec<_>>()}),
        // 9-slice guides (ADR 0055): crossed, huge, not numbers, moved while turned off.
        json!({"on": true, "left": 90, "right": 10, "top": 1e30, "bottom": -1e30, "symbol": 1}),
        json!({"on": false, "left": 5}),
        json!({"on": "x", "left": f64::NAN, "right": "y", "top": null}),
        json!({"left": -1e7, "right": 1e7, "top": -1e7, "bottom": 1e7}),
        json!({"on": true, "symbol": u64::MAX}),
        // Publish Settings (ADR 0060): ends past the movie, junk scales and names, whole
        // profiles out of range.
        json!({"format": "gif", "from": u64::MAX, "to": -1, "scale": f64::NAN, "output": "{name}\u{0}.gif"}),
        json!({"format": "png", "frame": u64::MAX, "scale": 1e-30, "output": "a/b/c/../../{name}"}),
        json!({"format": "sprite_sheet", "columns": u64::MAX, "padding": 256, "from": null, "to": null, "output": "{name}{name}{name}.png"}),
        json!({"profile": {"gif": {"scale": 1e30, "range": {"from": 5, "to": 1}, "output": ""}, "audio": {"bits": 3, "rate": 0}, "html": {"title": "x"}}}),
        json!({"profile": {"png": {"frame": 99_999, "enabled": true}}, "format": "svg", "enabled": true}),
        // Desktop integration (ADR 0094): system folders, missing files, line breaks, junk.
        json!({"appimage": "/no/such/AniCraft.AppImage", "data_home": "/usr/share", "refresh": "x"}),
        json!({"appimage": "/a
Exec=evil", "data_home": "relative/share", "refresh": false}),
        // Modify › Shape (ADR 0109): distances and steps at and past the limits, on whatever is
        // selected, and samples far from the stage.
        json!({"distance": 1000, "steps": 50, "direction": "inset", "id": 2}),
        json!({"distance": 400, "steps": 6, "direction": "inset"}),
        json!({"distance": 1000, "steps": 3}),
        json!({"distance": 0.0001, "steps": 1, "direction": "expand"}),
        json!({"distance": 37.5, "direction": "inset", "id": 3}),
        json!({"distance": 1e30, "steps": u64::MAX, "direction": 7}),
        json!({"distance": f64::NAN, "steps": -3, "direction": "sideways", "id": "x"}),
        json!({"x": 1e7, "y": -1e7, "scale": 64, "origin": "center"}),
        json!({"x": 12.5, "y": 40, "scale": 0.01, "origin": "registration", "a": 2, "b": 0, "c": 0, "d": 0.5, "e": 1e30, "f": 0}),
        json!({"a": 0.3, "b": 1, "c": -1, "d": 0.3, "e": 5, "f": 5, "origin": "nowhere", "mode": "center"}),
        json!({"mode": 9, "origin": 4}),
    ];
    // File commands are exercised separately (they touch the disk).
    let skip = |id: &str| id.starts_with("file.");
    // A document with a sound in the library and on a keyframe.
    const SOUND: u64 = 900_000;
    let mut with_sound = sample::demo();
    let wav = crate::cmds_sound::test_wav(8000, &[0.25; 4000]);
    with_sound.sounds.push(Arc::new(anicraft_doc::Sound::from_data(anicraft_doc::SoundId(SOUND), "t.wav", wav).unwrap()));
    if let Some(k) = Arc::make_mut(&mut with_sound.timeline_mut(0).layers[0]).keyframe_mut(0) {
        k.sound = Some(anicraft_doc::FrameSound { effect: anicraft_doc::SoundEffect::FadeOut, ..anicraft_doc::FrameSound::new(anicraft_doc::SoundId(SOUND)) });
    }
    // ...and a stream with a custom envelope inside every symbol (sounds in symbols, ADR 0039).
    for sym in &mut with_sound.library {
        let tl = &mut Arc::make_mut(sym).timeline;
        if let Some(l) = tl.layers.first_mut()
            && let Some(k) = Arc::make_mut(l).keyframe_mut(0)
        {
            let env = anicraft_doc::SoundEffect::Custom(vec![anicraft_doc::EnvelopePoint::new(0.0, 0.0, 1.0), anicraft_doc::EnvelopePoint::new(0.1, 1.0, 0.0)]);
            k.sound = Some(anicraft_doc::FrameSound { sync: anicraft_doc::SoundSync::Stream, looping: true, effect: env, ..anicraft_doc::FrameSound::new(anicraft_doc::SoundId(SOUND)) });
        }
    }
    // A motion tween on an oriented motion path, playhead mid-span (ADR 0030).
    let mut on_path = Session::default();
    for (id, p) in [("draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10})), ("timeline.create_motion_tween", json!({})), ("motion.set_path", json!({"d": "M0 0 C 50 -80 100 80 150 0"})), ("motion.orient", json!({"orient": true}))] {
        on_path.execute(id, &p).unwrap();
    }
    on_path.set_frame(9);
    // Merge drawing (ADR 0031): every drawing command cuts into raw shapes already there.
    let mut raw = Session::default();
    raw.style.object_drawing = false;
    for p in [json!({"x": 0, "y": 0, "w": 60, "h": 60}), json!({"x": 30, "y": 30, "w": 60, "h": 60, "fill": "#ff0000"}), json!({"x": 1, "y": 1, "w": 10, "h": 10, "radius": 5})] {
        raw.execute("draw.rect", &p).unwrap();
    }
    // An armature: two bones, posed at two frames with a limit and a pin (ADR 0043).
    let (mut rig, b1, b2) = crate::tests_bone::rigged();
    for (id, p) in [("bone.pose", json!({"bone": b1, "angle": 30, "frame": 8})), ("bone.set_limits", json!({"bone": b2, "min": -30, "max": 30})), ("bone.pin", json!({"bone": b1, "pinned": true}))] {
        rig.execute(id, &p).unwrap();
    }
    // A bouncy, sliding elbow (ADR 0084), the root moving under it.
    for (id, p) in [("bone.set_spring", json!({"bone": b2, "strength": 100, "damping": 0})), ("bone.set_translation", json!({"bone": b2, "axis": "x", "min": -40, "max": 40})), ("bone.pose", json!({"dx": 0, "dy": 90, "frame": 12}))] {
        rig.execute(id, &p).unwrap();
    }
    assert_eq!((b1, b2), (100, 102), "the hostile params name these bones");
    rig.set_frame(4);
    // A shape armature: a tail with two bones, bent at frame 8, a point bound by hand (ADR 0071).
    let mut shaped = Session::default();
    shaped.style.object_drawing = false;
    shaped.execute("draw.rect", &json!({"x": 100, "y": 140, "w": 200, "h": 20})).unwrap();
    shaped.doc.next_id = 100;
    let tail = shaped.doc.timeline(0).layers[0].keyframes[0].elements[0].id.0;
    let sb1 = shaped.execute("bone.add_in_shape", &json!({"shape": tail, "head": [100, 150], "tail": [200, 150]})).unwrap()["bone"].as_u64().unwrap();
    let sb2 = shaped.execute("bone.add_in_shape", &json!({"parent": sb1, "tail": [300, 150]})).unwrap()["bone"].as_u64().unwrap();
    for (id, p) in [("bone.pose", json!({"bone": sb2, "angle": 60, "frame": 8})), ("bone.bind", json!({"bone": sb1, "points": [0], "mode": "add"}))] {
        shaped.execute(id, &p).unwrap();
    }
    assert_eq!((tail, sb1, sb2), (3, 100, 103), "the hostile params name these");
    shaped.set_frame(4);
    // A mixed armature (ADR 0098): bones inside a body shape, an instance head on its neck
    // joint, a plume shape on the head with a bone of its own; posed at frame 8.
    let (mut mixed, mr) = crate::tests_mixed_bone::character();
    for (id, p) in [("bone.pose", json!({"bone": mr.spine2, "angle": 40, "frame": 8})), ("bone.set_spring", json!({"bone": mr.neck, "strength": 60, "damping": 10})), ("bone.set_translation", json!({"bone": mr.neck, "axis": "y", "enabled": true}))] {
        mixed.execute(id, &p).unwrap();
    }
    assert_eq!((mr.spine1, mr.spine2, mr.neck, mr.crest, mr.feather), (100, 103, 105, 106, 107), "the hostile params name these");
    mixed.set_frame(4);
    let (body, head, plume) = (crate::tests_mixed_bone::BODY, crate::tests_mixed_bone::HEAD, crate::tests_mixed_bone::PLUME);
    hostile.extend([
        json!({"parent": 103, "to": head, "from": plume, "bone": 105, "shape": plume, "head": [200, 90], "tail": [1e30, -1e30], "points": [0, 9, 10, 17], "at": [[200, 140]], "weight": 50, "angle": 720, "x": 260, "y": 150, "frame": 3}),
        json!({"bone": 107, "parent": 106, "to": body, "tail": [200, 40], "head": [200, 60], "mode": "auto", "confirm": true, "dx": 1e6, "x": -1e6, "y": 1e6}),
        json!({"bone": 106, "parent": 107, "to": 108, "shape": body, "head": [200, 200], "tail": [200, 201.5], "confirm": true, "points": [0], "weight": 100, "at": [[200, 60], [200, 300]], "radius": 2000, "strength": 100, "mode": "subtract"}),
        json!({"bone": 100, "from": 104, "to": plume, "parent": u64::MAX, "confirm": true, "axis": "x", "slide_x": 1e9, "strength": 100, "damping": 0, "local": [1e9, -1e9]}),
        json!({"bone": 103, "from": head, "to": 101, "confirm": true, "layer": 102, "enabled": false, "pinned": true, "points": "all"}),
    ]);
    // Asset Warp (ADR 0079): a warped rectangle and bitmap, a pin moved at frame 8 inside a
    // tween, the playhead mid-tween, the rectangle selected.
    let (mut warped, wr, wb) = crate::tests_warp::warped();
    let pin = |s: &mut Session, el: u64, x: f32, y: f32| s.execute("warp.pin_add", &json!({"element": el, "x": x, "y": y})).unwrap()["pin"].as_u64().unwrap();
    let (wp1, wp2) = (pin(&mut warped, wr, 110.0, 140.0), pin(&mut warped, wr, 290.0, 140.0));
    let wp3 = pin(&mut warped, wb, 290.0, 230.0);
    for (id, p) in [("timeline.goto", json!({"frame": 8})), ("timeline.insert_keyframe", json!({})), ("timeline.goto", json!({"frame": 0})), ("timeline.create_tween", json!({})), ("warp.pin_move", json!({"element": wr, "pin": wp2, "x": 300, "y": 220, "frame": 8}))] {
        warped.execute(id, &p).unwrap();
    }
    warped.selection = crate::Selection::only(warped.layer, [anicraft_doc::ElementId(wr)]);
    warped.set_frame(4);
    hostile.extend([
        json!({"element": wr, "pin": wp2, "x": 1e30, "y": -1e30, "dx": 1e7, "dy": -1e7, "frame": 99_999, "resolution": 0}),
        json!({"element": wr, "pin": wp1, "x": 200, "y": 140, "dx": f64::NAN, "resolution": 48}),
        json!({"element": wb, "pin": wp3, "x": 0, "y": 0, "dx": -1e6, "dy": 1e6, "resolution": u64::MAX}),
        json!({"element": wb, "pin": u64::MAX, "x": 290, "y": 231, "frame": 4, "resolution": 2}),
        json!({"element": u64::MAX, "pin": "a", "x": "b", "y": [1], "resolution": -3}),
        json!({"element": wr, "x": 299.9, "y": 179.9, "pin": wp1, "dx": 0.0001}),
    ]);
    // Raw drawings and an object on two layers, selected on both through a marquee's cut that
    // is still provisional (ADR 0041, 0044).
    let mut layered = Session::default();
    layered.style.object_drawing = false;
    for (id, p) in [
        ("draw.rect", json!({"x": 0, "y": 0, "w": 60, "h": 60})),
        ("layer.new", json!({})),
        ("draw.rect", json!({"x": 30, "y": 30, "w": 60, "h": 60, "fill": "#ff0000"})),
        ("draw.rect", json!({"x": 200, "y": 0, "w": 20, "h": 20, "object": true})),
        ("raw.select_rect", json!({"x0": 20, "y0": 20, "x1": 250, "y1": 50})),
    ] {
        layered.execute(id, &p).unwrap();
    }
    assert_eq!(layered.selected_layers().len(), 2, "the fuzz starts with a selection on two layers");
    // Raw drawings inside a symbol open for editing in place (ADR 0045), with a point added.
    let mut in_symbol = Session::default();
    in_symbol.style.object_drawing = false;
    for (id, p) in [
        ("draw.rect", json!({"x": 0, "y": 0, "w": 60, "h": 60})),
        ("modify.convert_to_symbol", json!({"name": "Inner"})),
        ("element.translate", json!({"dx": 30, "dy": 15})),
        ("symbol.edit", json!({})),
        ("draw.rect", json!({"x": 30, "y": 30, "w": 60, "h": 60, "fill": "#ff0000"})),
        ("raw.add_point", json!({"x": 45, "y": 90})),
    ] {
        in_symbol.execute(id, &p).unwrap();
    }
    assert_eq!(in_symbol.editing.len(), 1, "the fuzz starts inside a symbol");
    // Raw drawings on several keyframes, artwork copied from two of them (ADR 0051).
    let mut keyed = Session::default();
    keyed.style.object_drawing = false;
    for (id, p) in [
        ("draw.rect", json!({"x": 0, "y": 0, "w": 60, "h": 60})),
        ("draw.rect", json!({"x": 100, "y": 0, "w": 60, "h": 60, "fill": "#ff0000"})),
        ("timeline.goto", json!({"frame": 4})),
        ("timeline.insert_keyframe", json!({})),
        ("timeline.goto", json!({"frame": 8})),
        ("timeline.insert_keyframe", json!({})),
        ("frames.copy", json!({"first": 0, "last": 8})),
        ("timeline.goto", json!({"frame": 4})),
    ] {
        keyed.execute(id, &p).unwrap();
    }
    // Library folders, nested, with items in them (ADR 0050); the fuzz moves, renames and
    // deletes them, folders into themselves, names that clash or hold a slash.
    let mut library = Session::new(sample::demo());
    let outer = library.execute("library.new_folder", &json!({"name": "Characters"})).unwrap()["folder"].as_u64().unwrap();
    let inner = library.execute("library.new_folder", &json!({"name": "Hero", "parent": outer})).unwrap()["folder"].as_u64().unwrap();
    let ball = library.doc.library.first().map(|x| x.id.0).unwrap();
    library.execute("library.move", &json!({"items": [{"symbol": ball}], "to": inner})).unwrap();
    library.execute("library.duplicate", &json!({"symbol": ball})).unwrap();
    // ...and a bitmap placed on the stage, for Swap Bitmap (ADR 0053).
    let bm = anicraft_doc::BitmapId(library.doc.alloc_id());
    let png = anicraft_render::encode_png(3, 2, &[0, 0, 255, 255].repeat(6)).unwrap();
    library.doc.bitmaps.push(Arc::new(anicraft_doc::Bitmap::from_png(bm, "b.png", png).unwrap()));
    library.execute("library.place", &json!({"bitmap": bm.0})).unwrap();
    hostile.push(json!({"bitmap": bm.0, "items": [{"bitmap": bm.0}, {"symbol": ball}], "x": 3, "y": 4}));
    hostile.extend([
        json!({"items": [{"folder": outer}], "to": inner, "folder": outer, "name": "Hero", "parent": inner, "confirm": true}),
        json!({"items": [{"folder": inner}, {"symbol": ball}, {"folder": inner}], "to": null, "folder": inner, "name": "a/b", "symbol": ball}),
        json!({"items": [{"symbol": ball, "folder": outer}, "x", {"sound": u64::MAX}], "to": u64::MAX, "parent": "x", "name": " "}),
        json!({"items": (0..200).map(|i| json!({"folder": i})).collect::<Vec<_>>(), "to": outer, "symbol": ball, "name": "x".repeat(300), "on": "x", "bitmap": 1}),
        json!({"items": [{"symbol": ball}], "to": outer, "symbol": ball, "name": "Ball copy", "confirm": true}),
        // Drops from the Library and Swap Bitmap (ADR 0053): mixed lists, two sounds, far points.
        json!({"items": [{"symbol": ball}, {"sound": SOUND}, {"bitmap": u64::MAX}], "x": 1e300, "y": -1e300}),
        json!({"items": [{"sound": SOUND}, {"sound": SOUND}, {"symbol": ball}], "x": 999_999, "y": -999_999, "bitmap": 0}),
        json!({"items": [{"symbol": ball}, {"symbol": ball}, {"folder": inner}, null], "x": "a"}),
        json!({"items": (0..1500).map(|_| json!({"symbol": ball})).collect::<Vec<_>>(), "x": 0, "y": 0}),
        json!({"sound": SOUND, "symbol": ball, "x": 10, "y": 10}),
        // Find and Replace and the Movie Explorer (ADR 0058): patterns that are slow in
        // backtracking engines or too large, replacements that would nest a symbol in itself,
        // stale hits, junk paths, rows and pages.
        json!({"kind": "text", "text": "(a+)+$", "regex": true, "with": "$1$1$1${x}", "in": ["text", "labels", "layers", "instances", "scripts"], "scope": "document"}),
        json!({"kind": "text", "text": "a{1000}{1000}", "regex": true, "with": ""}),
        json!({"kind": "text", "text": "", "with": "x"}),
        json!({"kind": "text", "text": "[a-z]", "regex": true, "with": "", "whole_word": false, "match_case": true, "confirm": true}),
        json!({"kind": "text", "text": "L", "with": "", "at": {"scene": 0, "layer": 1, "field": "layer_name", "start": u64::MAX}}),
        json!({"kind": "text", "text": "e", "with": "x".repeat(1000), "at": {"symbol": ball, "layer": u64::MAX, "field": "text", "frame": -1}}),
        json!({"kind": "color", "color": "#ff0000", "with": "#00ff00", "in": ["fills", "strokes", "text", "nope"]}),
        json!({"kind": "color", "color": "#3d8bfd", "with": "#000000", "scope": "document"}),
        json!({"kind": "font", "font": "Inter", "with": "No Such Font"}),
        json!({"kind": "symbol", "symbol": ball, "with": ball, "scope": "document"}),
        json!({"kind": "sound", "sound": SOUND, "with": SOUND}),
        json!({"kind": "bitmap", "bitmap": bm.0, "with": bm.0, "scope": "document"}),
        json!({"kind": "nope", "layer": u64::MAX, "path": [{"layer": 1, "frame": u32::MAX, "element": u64::MAX}], "symbol": ball, "scene": 0}),
        json!({"path": (0..100).map(|i| json!({"layer": i, "frame": i, "element": i})).collect::<Vec<_>>(), "layer": 1}),
        json!({"all": true, "filter": "a", "show": {"frames": false, "symbols": "x"}, "expanded": ["s0", 5], "offset": u64::MAX, "limit": u64::MAX}),
        json!({"all": true, "scope": "scene", "definitions": false, "show": {"frames": false}, "limit": 0}),
    ]);
    // Eases (ADR 0081): a classic tween with a custom ease of several segments and property
    // groups of their own, an ease saved and one copied; the fuzz edits, saves and pastes them
    // with hostile curves (NaN-like and reversed points, thousands of them, ends that move).
    let mut eased = Session::new(sample::demo());
    let tl = eased.doc.timeline(0).layers.iter().find(|l| l.keyframes.first().is_some_and(|k| k.tween.is_some() && k.motion.is_none())).map(|l| l.id.0).unwrap();
    for (id, p) in [
        ("timeline.set_easing", json!({"easing": {"custom": [[0, 0], [0.2, 1.4], [0.3, 1.4], [0.4, 1.4], [0.5, 1.4], [0.6, 0.8], [0.7, 0.8], [0.8, 0.8], [0.9, 1], [1, 1]]}, "frame": 0, "layer": tl})),
        ("ease.separate", json!({"separate": true, "frame": 0, "layer": tl})),
        ("ease.set", json!({"easing": "ElasticOut", "group": "rotation", "frame": 0, "layer": tl})),
        ("ease.save", json!({"name": "Wobble", "easing": "BounceOut"})),
        ("ease.copy", json!({"frame": 0, "layer": tl})),
        ("timeline.goto", json!({"frame": 5})),
        ("layer.select", json!({"layer": tl})),
    ] {
        eased.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"));
    }
    hostile.extend([
        json!({"easing": {"custom": (0..30_000).map(|i| json!([f64::from(i) / 30_000.0, f64::from(i % 7) * 1e30])).collect::<Vec<_>>()}, "t": 0.5, "index": 1, "x": 0.5, "y": 1e30, "handle": "out", "smooth": true, "name": "Wobble", "group": "position"}),
        json!({"easing": {"custom": {"points": [{"at": {"x": 1, "y": 1}}, {"at": {"x": -5, "y": 1e30}, "in": {"x": 9, "y": -1e30}}, {"at": {"x": 0.5, "y": 0.5}, "out": {"x": -9, "y": 0}}]}}, "saved": "Wobble", "index": 0, "handle": "sideways", "t": 2}),
        json!({"easing": {"custom": {"points": (0..20_000).map(|i| json!({"at": {"x": f64::from(20_000 - i) / 20_000.0, "y": 0.5}})).collect::<Vec<_>>()}}, "saved": "Wobble", "index": u64::MAX, "x": f64::MAX, "y": f64::MIN}),
        json!({"easing": {"saved": 3}, "group": "sparkle", "to": "", "name": "a".repeat(500), "replace": "yes", "separate": true}),
        json!({"easing": {"saved": "Wobble"}, "group": "filters", "name": "Wobble", "replace": true, "to": "wobble", "separate": false, "property": "x", "index": 1, "smooth": false}),
        json!({"easing": {"custom": [[0, 0], [1, 1]]}, "t": f64::NAN, "index": 1, "handle": "in", "x": -1e7, "y": 1e7, "property": "nope", "saved": ""}),
    ]);
    // A button open for editing, its hit area drawn over its other states (ADR 0057).
    let mut button = Session::new(sample::interactive());
    if let Some(id) = button.doc.library.iter().find(|x| x.kind == anicraft_doc::SymbolKind::Button).map(|x| x.id) {
        button.execute("symbol.edit", &json!({"symbol": id.0})).unwrap();
    }
    // Groups (ADR 0073): raw shapes, an object and a symbol instance in a group inside a group,
    // the outer one moved and translucent, the inner one open for editing in place.
    let mut grouped = Session::new(sample::demo());
    grouped.style.object_drawing = false;
    for (id, p) in [
        ("draw.rect", json!({"x": 0, "y": 0, "w": 60, "h": 60})),
        ("draw.ellipse", json!({"x": 20, "y": 20, "w": 60, "h": 60, "fill": "#ff0000", "object": true})),
        ("edit.select_all", json!({})),
        ("modify.group", json!({})),
        ("draw.rect", json!({"x": 100, "y": 0, "w": 60, "h": 60, "object": true})),
        ("edit.select_all", json!({})),
        ("modify.group", json!({})),
        ("element.translate", json!({"dx": 30, "dy": 15})),
        ("element.set_alpha", json!({"alpha": 0.5})),
        ("symbol.edit", json!({})),
        ("edit.select_all", json!({})),
    ] {
        grouped.execute(id, &p).unwrap();
    }
    let inner = grouped.visible_elements().into_iter().find(|e| matches!(e.kind, anicraft_doc::ElementKind::Group { .. })).map(|e| e.id.0).unwrap();
    grouped.execute("symbol.edit", &json!({"id": inner})).unwrap();
    assert_eq!(grouped.editing.len(), 2, "the fuzz starts inside a group inside a group");
    // Layer parenting (ADR 0113): an arm of three parented layers, the playhead mid-tween; links
    // to missing layers, to themselves and round cycles, wrong-typed parents.
    let mut arm = Session::new(sample::arm());
    arm.set_frame(12);
    let limbs: Vec<u64> = arm.timeline().layers.iter().map(|l| l.id.0).collect();
    hostile.extend([
        json!({"parent": limbs.first(), "layer": limbs.last(), "keep": true, "dx": 40, "dy": -40, "rotation": 90}),
        json!({"parent": limbs.last(), "layers": limbs, "keep": "no", "type": "guide"}),
        json!({"parent": u64::MAX, "layer": limbs.get(1), "keep": false, "sx": 0, "sy": 0}),
        json!({"parent": null, "layers": [u64::MAX, 0], "frame": 4_000_000_000u64}),
    ]);
    // A start added here needs its name in `panic_hunts!` (the array's length says so).
    let starts: [Session; HUNTS.len()] = [Session::default(), Session::new(sample::demo()), Session::new(with_sound), arm, on_path, raw, rig, shaped, mixed, warped, layered, in_symbol, keyed, library, button, grouped, eased];
    let which = HUNTS.iter().position(|n| *n == only).unwrap_or_else(|| panic!("no starting document is called {only}"));
    for start in starts.into_iter().skip(which).take(1) {
        let mut s = start;
        for spec in commands().iter().filter(|c| !skip(c.id)) {
            for p in &hostile {
                let _ = s.execute(spec.id, p);
            }
            // and with a selection present
            let _ = s.execute("edit.select_all", &json!({}));
            for p in &hostile {
                let _ = s.execute(spec.id, p);
            }
        }
        // The document must still evaluate and render, and so must what the stage shows.
        for f in [0, 1, 5, 47, 1000] {
            let _ = anicraft_render::render_frame(&s.doc, f, 0.1);
        }
        s.hit_area = Some((anicraft_doc::Rgba::WHITE, 0.4));
        let pic = s.stage_picture();
        // ...and every button's hit area draws, under a pointer that goes over and presses.
        let mut ns = anicraft_doc::player::NoScripts;
        let st = anicraft_doc::player::start(&s.doc, &mut ns).state;
        let p = anicraft_geom::Vec2::new(640.0, 400.0);
        let st = anicraft_doc::player::input(&s.doc, &st, &[anicraft_doc::player::Event::Move(p), anicraft_doc::player::Event::Down(p), anicraft_doc::player::Event::Up(p)], &mut ns).state;
        let _ = anicraft_render::render(&anicraft_doc::player::hit_overlay(&s.doc, &st, anicraft_doc::Rgba::WHITE, 0.4), &anicraft_render::View { transform: anicraft_geom::Affine::scale(0.1, 0.1), width: 128, height: 72, background: None });
        let _ = anicraft_render::render_frame(&pic.doc, pic.frame, 0.1);
        // ...and its sounds lay out and mix.
        let voices = anicraft_doc::sound::voices(&s.doc, 8000);
        let mut out = vec![0.0; 2 * 4096];
        anicraft_doc::audio::mix(&voices, 8000, Default::default(), 0, &mut out);
        // ...and its Library tree stays whole: nothing a load would have to repair.
        let mut loaded = s.doc.clone();
        loaded.sanitize();
        assert_eq!(loaded.library_tree, s.doc.library_tree);
    }
}

#[test]
fn file_commands_reject_bad_params() {
    let mut s = Session::default();
    for id in ["file.open", "file.save", "file.export_png", "file.export_png_sequence"] {
        assert!(s.execute(id, &json!({"path": 5, "dir": []})).is_err(), "{id}");
    }
    assert!(s.execute("file.open", &json!({"path": "/definitely/not/here.anicraft"})).is_err());
    assert!(s.execute("file.new", &json!({"width": 0})).is_err());
    assert!(s.execute("no.such.command", &json!({})).is_err());
}

// ----- crash recovery (ADR 0015) -------------------------------------------------------------

/// A crash simulated end to end: a session autosaves unsaved work and dies without a clean
/// exit; the next session finds the copy, restores it as unsaved work with its original path,
/// and the copy can then be discarded (only with consent).
#[test]
fn crash_recovery_round_trip() {
    use crate::recovery::{Autosaver, Outcome, SessionLock};
    let dir = std::env::temp_dir().join(format!("anicraft-crash-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let original = dir.join("walk.anicraft");
    let d = dir.display().to_string();

    // Session 1: saves, keeps working, autosaves in the background, then "crashes".
    let mut s1 = Session::new(sample::demo());
    run(&mut s1, "file.save", json!({"path": original.display().to_string()}));
    run(&mut s1, "draw.rect", json!({"x": 10, "y": 10, "w": 50, "h": 40}));
    assert!(s1.is_dirty());
    let mut saver = Autosaver::start(SessionLock::acquire(&dir).unwrap()).unwrap();
    saver.write(s1.doc.clone(), s1.path.as_deref());
    let mut done = false;
    for _ in 0..500 {
        if saver.poll().iter().any(|o| matches!(o, Outcome::Written { .. })) {
            done = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(done, "autosave finished");
    // While it runs, nobody else is offered its copy.
    let mut s2 = Session::default();
    assert_eq!(run(&mut s2, "file.recovery_list", json!({"dir": d}))["documents"].as_array().unwrap().len(), 0);
    drop(saver); // the crash: no clean finish, the OS drops the lock

    // Session 2 (the next start) finds it.
    let list = run(&mut s2, "file.recovery_list", json!({"dir": d}));
    let docs = list["documents"].as_array().unwrap();
    assert_eq!(docs.len(), 1, "{list}");
    assert_eq!(docs[0]["name"], "walk.anicraft");
    assert_eq!(docs[0]["original_newer"], false);
    let id = docs[0]["session"].as_str().unwrap().to_string();

    // Restoring over unsaved work asks first (irreversible), like Open.
    run(&mut s2, "draw.rect", json!({"x": 0, "y": 0, "w": 5, "h": 5}));
    assert!(matches!(s2.execute("file.recover", &json!({"dir": d, "session": id})), Err(EngineError::NeedsConfirmation(_))));
    let v = run(&mut s2, "file.recover", json!({"dir": d, "session": id, "confirm": true}));
    assert_eq!(v["recovered"], json!(id));
    assert_eq!(s2.doc, s1.doc, "the work is back exactly");
    assert!(s2.is_dirty(), "restored work is unsaved");
    assert_eq!(s2.path.as_deref(), Some(original.as_path()), "Save goes back to the original");
    assert_eq!(s2.history_len(), 0);

    // Discarding needs explicit consent, whoever asks.
    assert!(matches!(s2.execute("file.discard_recovery", &json!({"dir": d, "session": id})), Err(EngineError::NeedsConfirmation(_))));
    assert!(s2.confirmation("file.discard_recovery", &json!({"dir": d, "session": id})).is_some_and(|c| c.irreversible));
    run(&mut s2, "file.discard_recovery", json!({"dir": d, "session": id, "confirm": true}));
    assert_eq!(run(&mut s2, "file.recovery_list", json!({"dir": d}))["documents"].as_array().unwrap().len(), 0);
    assert!(original.exists(), "the user's own file is untouched");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The original was saved after the autosave (a save just before the crash): restoring must
/// not point Save at it, or older work would replace newer work.
#[test]
fn recovery_never_replaces_a_newer_original() {
    let dir = std::env::temp_dir().join(format!("anicraft-crash-newer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let original = dir.join("a.anicraft");
    let d = dir.display().to_string();
    let mut s = Session::new(sample::demo());
    s.path = Some(original.clone());
    let mut meta = crate::recovery::RecoveryMeta::describe("old", &s.doc, Some(&original));
    meta.saved_at = 1; // long ago
    crate::recovery::write(&dir, "old", &s.doc, &meta).unwrap();
    std::fs::write(&original, b"newer").unwrap();
    let mut s2 = Session::default();
    let v = run(&mut s2, "file.recover", json!({"dir": d, "session": "old"}));
    assert_eq!(v["original_newer"], true);
    assert!(s2.path.is_none(), "Save asks for a name instead");
    assert!(s2.is_dirty());
    assert_eq!(std::fs::read(&original).unwrap(), b"newer");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn recovery_commands_survive_hostile_params() {
    let dir = std::env::temp_dir().join(format!("anicraft-crash-hostile-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let d = dir.display().to_string();
    let mut s = Session::new(sample::demo());
    let hostile = [
        Value::Null,
        json!({}),
        json!({"dir": 5}),
        json!({"dir": ""}),
        json!({"dir": "   "}),
        json!({"dir": d, "session": "../../etc/passwd"}),
        json!({"dir": d, "session": "a\\..\\b"}),
        json!({"dir": d, "session": ""}),
        json!({"dir": d, "session": "x".repeat(10_000)}),
        json!({"dir": d, "session": 7, "confirm": "yes"}),
        json!({"dir": d, "session": "missing", "confirm": true}),
        json!({"dir": "/no/such/folder/at/all", "session": "abc", "confirm": true}),
    ];
    for id in ["file.recovery_list", "file.recover", "file.discard_recovery", "file.autosave"] {
        for p in &hostile {
            let _ = s.execute(id, p);
        }
    }
    // Nothing escaped the folder, and the document is intact.
    assert!(!dir.join("..").join("etc").exists() || std::path::Path::new("/etc").exists());
    // Headless autosave writes a copy that lists (no lock: headless sessions are not "live").
    let v = run(&mut s, "file.autosave", json!({"dir": d}));
    assert!(v["bytes"].as_u64().unwrap() > 0);
    let list = run(&mut s, "file.recovery_list", json!({"dir": d}));
    let ids: Vec<&str> = list["documents"].as_array().unwrap().iter().filter_map(|e| e["session"].as_str()).collect();
    assert!(ids.contains(&format!("headless-{}", std::process::id()).as_str()), "{ids:?}");
    assert!(ids.iter().all(|i| crate::recovery::valid_id(i)));
    let _ = std::fs::remove_dir_all(&dir);
}


// ----- paths: pen, pencil, point editing ---------------------------------------------------

fn shape_path(s: &Session, id: u64) -> anicraft_geom::Path {
    let el = s.visible_elements().into_iter().find(|e| e.id.0 == id).expect("element");
    match &el.kind {
        ElementKind::Shape(sh) => (*sh.path).clone(),
        _ => panic!("not a shape"),
    }
}

fn stage_anchor(s: &Session, id: u64, cmd: usize) -> Vec2 {
    let el = s.visible_elements().into_iter().find(|e| e.id.0 == id).expect("element");
    el.transform.apply(shape_path(s, id).point(cmd, 0).expect("anchor"))
}

#[test]
fn pen_paths_are_centred_and_closed_explicitly() {
    let mut s = Session::default();
    let id = run(&mut s, "draw.path", json!({"d": "M 100 100 L 200 100 C 220 150 180 200 150 200 Z"}))["element"].as_u64().unwrap();
    let el = s.visible_elements().into_iter().find(|e| e.id.0 == id).unwrap();
    let b = s.element_bounds(el.id);
    assert!((b.min.x - 99.0).abs() < 1.5 && (b.max.y - 201.0).abs() < 1.5, "{b:?}");
    let p = shape_path(&s, id);
    assert!(p.bounds().center().length() < 1e-3, "local origin is the centre");
    assert_eq!(p.editable_anchors().len(), 3, "the closing edge is a segment, the start is one anchor");
    // Open paths have no fill.
    let open = run(&mut s, "draw.path", json!({"d": "M 0 0 L 50 50 L 100 0"}))["element"].as_u64().unwrap();
    let el = s.visible_elements().into_iter().find(|e| e.id.0 == open).unwrap();
    assert!(matches!(&el.kind, ElementKind::Shape(sh) if sh.fill.is_none() && sh.stroke.is_some()));
    for bad in ["", "M 0 0", "M 0 0 L 0.1 0.1", "nonsense"] {
        assert!(s.execute("draw.path", &json!({"d": bad})).is_err(), "{bad}");
    }
}

#[test]
fn moving_an_anchor_brings_its_handles_and_is_one_undo_step_in_a_gesture() {
    let mut s = Session::default();
    let id = run(&mut s, "draw.path", json!({"d": "M 0 0 C 10 -20 30 -20 40 0 C 50 20 70 20 80 0"}))["element"].as_u64().unwrap();
    let before = shape_path(&s, id);
    let a0 = stage_anchor(&s, id, 1);
    let steps = s.history_len();
    s.begin_gesture("Move Points");
    for _ in 0..5 {
        run(&mut s, "path.move_points", json!({"id": id, "points": [[1, 0]], "dx": 2, "dy": 1}));
    }
    s.end_gesture();
    assert_eq!(s.history_len(), steps + 1, "one undo step");
    let a1 = stage_anchor(&s, id, 1);
    assert!((a1 - a0 - Vec2::new(10.0, 5.0)).length() < 1e-3);
    let after = shape_path(&s, id);
    for (cmd, slot) in [(1usize, 2u8), (2, 1)] {
        let d = after.point(cmd, slot).unwrap() - before.point(cmd, slot).unwrap();
        assert!((d - Vec2::new(10.0, 5.0)).length() < 1e-3, "handle ({cmd},{slot}) moved with the anchor");
    }
    assert_eq!(after.point(1, 1), before.point(1, 1), "the far handle stays");
    // A handle alone moves alone.
    run(&mut s, "path.move_points", json!({"id": id, "points": [[2, 2]], "dx": 0, "dy": 7}));
    assert_eq!(shape_path(&s, id).point(2, 0), after.point(2, 0));
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(shape_path(&s, id), before);
    assert!(s.execute("path.move_points", &json!({"id": id, "points": [[0, 2]], "dx": 1, "dy": 1})).is_err(), "MoveTo has no handles");
}

#[test]
fn moves_follow_the_element_transform() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 100}));
    let id = s.selection.ids().next().unwrap().0;
    run(&mut s, "element.set_transform", json!({"sx": 2, "rotation": 90}));
    let a0 = stage_anchor(&s, id, 0);
    run(&mut s, "path.move_points", json!({"id": id, "points": [[0, 0]], "dx": 10, "dy": 0}));
    assert!((stage_anchor(&s, id, 0) - a0 - Vec2::new(10.0, 0.0)).length() < 1e-3, "the point follows the pointer in stage space");
}

#[test]
fn add_delete_and_convert_points() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 100}));
    let id = s.selection.ids().next().unwrap().0;
    let area = |s: &Session| shape_path(s, id).flatten(&anicraft_geom::Affine::IDENTITY, 0.1)[0].points.len();
    let n0 = shape_path(&s, id).editable_anchors().len();
    // The closing edge (left side, x = 0) can take a point too.
    let r = run(&mut s, "path.add_point", json!({"id": id, "x": 0.5, "y": 50}));
    assert!(r["cmd"].is_u64());
    assert_eq!(shape_path(&s, id).editable_anchors().len(), n0 + 1);
    assert!(s.execute("path.add_point", &json!({"id": id, "x": 50, "y": 50})).is_err(), "nowhere near an edge");
    let cmd = r["cmd"].as_u64().unwrap();
    run(&mut s, "path.convert_point", json!({"id": id, "cmd": cmd, "smooth": true}));
    run(&mut s, "path.move_points", json!({"id": id, "points": [[cmd, 0]], "dx": -30, "dy": 0}));
    assert!(area(&s) > 8, "the edge is now a curve");
    run(&mut s, "path.convert_point", json!({"id": id, "cmd": cmd, "smooth": false}));
    run(&mut s, "path.delete_points", json!({"id": id, "cmds": [cmd]}));
    assert_eq!(shape_path(&s, id).editable_anchors().len(), n0);
    // Deleting all but two works; the last two stay.
    let all: Vec<u64> = shape_path(&s, id).editable_anchors().iter().map(|(i, _)| *i as u64).collect();
    let r = run(&mut s, "path.delete_points", json!({"id": id, "cmds": all}));
    assert_eq!(r["deleted"].as_u64(), Some(n0 as u64 - 2));
    assert!(s.execute("path.delete_points", &json!({"id": id, "cmds": [0]})).is_err());
    // Symbols are not point-editable.
    run(&mut s, "modify.convert_to_symbol", json!({}));
    let inst = s.selection.ids().next().unwrap().0;
    assert!(s.execute("path.add_point", &json!({"id": inst, "x": 0, "y": 0})).is_err());
}

#[test]
fn convert_point_with_handle_pulls_mirrored_curves_and_undoes() {
    use anicraft_geom::edit::{ANCHOR, C1, C2};
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 80, "object": true}));
    let id = s.selection.ids().next().unwrap().0;
    let before = shape_path(&s, id);
    let a0 = stage_anchor(&s, id, 0);
    // Zero vector makes no change and adds no undo step.
    let z = run(&mut s, "path.convert_point", json!({"id": id, "cmd": 0, "smooth": true, "handle": [0, 0]}));
    assert_eq!(z["changed"], json!(false));
    assert_eq!(shape_path(&s, id), before);
    // Bad handle input is rejected.
    for bad in [json!("nope"), json!([1]), json!([1, null]), json!([1e9, 0])] {
        assert!(s.execute("path.convert_point", &json!({"id": id, "cmd": 0, "smooth": true, "handle": bad})).is_err(), "{bad}");
    }
    // Pull handles on corner 0 (also exercises the implicit closing edge of a rectangle).
    let drag = Vec2::new(20.0, 30.0);
    let r = run(&mut s, "path.convert_point", json!({"id": id, "cmd": 0, "smooth": true, "handle": [drag.x, drag.y]}));
    assert_eq!(r["changed"], json!(true));
    assert!((stage_anchor(&s, id, 0) - a0).length() < 1e-4, "the anchor did not move");
    let el = s.visible_elements().into_iter().find(|e| e.id.0 == id).unwrap();
    let ElementKind::Shape(sh) = &el.kind else { panic!() };
    let (Some(i), Some(o)) = sh.path.anchor_segments(0) else { panic!("two segments at corner: {:?}", sh.path.cmds) };
    assert!(matches!(sh.path.cmds[i], anicraft_geom::PathCmd::CubicTo(..)) && matches!(sh.path.cmds[o], anicraft_geom::PathCmd::CubicTo(..)));
    let h_in = el.transform.apply(sh.path.point(i, C2).unwrap());
    let h_out = el.transform.apply(sh.path.point(o, C1).unwrap());
    let (v_in, v_out) = (h_in - a0, h_out - a0);
    assert!(v_out.dot(drag) > 0.0 && v_in.dot(drag) < 0.0, "opposite sides along drag: {v_in:?} {v_out:?}");
    assert!(v_out.cross(drag).abs() < 1e-3 && v_in.cross(drag).abs() < 1e-3, "collinear with drag: {v_in:?} {v_out:?}");
    assert!((v_out.length() - drag.length()).abs() < 1e-3 && (v_in.length() - drag.length()).abs() < 1e-3);
    // Undo restores the straight rectangle in one step.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(shape_path(&s, id), before);
    // Ends of an open path get one curve handle each.
    let open = run(&mut s, "draw.path", json!({"d": "M0 0 L100 0 L100 80", "object": true}))["element"].as_u64().unwrap();
    let start_a = stage_anchor(&s, open, 0);
    let end_a = stage_anchor(&s, open, 2);
    run(&mut s, "path.convert_point", json!({"id": open, "cmd": 0, "smooth": true, "handle": [15, -20]}));
    run(&mut s, "path.convert_point", json!({"id": open, "cmd": 2, "smooth": true, "handle": [10, 25]}));
    let el = s.visible_elements().into_iter().find(|e| e.id.0 == open).unwrap();
    let ElementKind::Shape(sh) = &el.kind else { panic!() };
    assert!(matches!(sh.path.cmds[1], anicraft_geom::PathCmd::CubicTo(..)) && matches!(sh.path.cmds[2], anicraft_geom::PathCmd::CubicTo(..)));
    assert!((el.transform.apply(sh.path.point(1, C1).unwrap()) - (start_a + Vec2::new(15.0, -20.0))).length() < 1e-3);
    assert!((el.transform.apply(sh.path.point(2, C2).unwrap()) - (end_a - Vec2::new(10.0, 25.0))).length() < 1e-3);
    assert!((el.transform.apply(sh.path.point(0, ANCHOR).unwrap()) - start_a).length() < 1e-3);
    assert!((el.transform.apply(sh.path.point(2, ANCHOR).unwrap()) - end_a).length() < 1e-3);
}

#[test]
fn pencil_modes() {
    let mut s = Session::default();
    let wave: Vec<[f32; 2]> = (0..=200).map(|i| [100.0 + i as f32, 100.0 + (i as f32 * 0.05).sin() * 30.0]).collect();
    let count = |s: &mut Session, mode: &str| {
        let id = run(s, "draw.freehand", json!({"points": wave, "mode": mode, "tolerance": 1.0}))["element"].as_u64().unwrap();
        let el = s.visible_elements().into_iter().find(|e| e.id.0 == id).unwrap();
        let ElementKind::Shape(sh) = &el.kind else { panic!() };
        assert!(sh.fill.is_none() && sh.stroke.is_some(), "a pencil stroke is a line");
        sh.path.cmds.len()
    };
    let smooth = count(&mut s, "smooth");
    let ink = count(&mut s, "ink");
    let straight = count(&mut s, "straighten");
    assert!(smooth < 16, "smooth: {smooth}");
    assert!(straight < ink, "straighten {straight} < ink {ink}");
    assert!(s.execute("draw.freehand", &json!({"points": wave, "mode": "felt"})).is_err());
    assert!(s.execute("draw.freehand", &json!({"points": [[0, 0], [0, 0]]})).is_err());
}

// ----- timeline frame ranges ---------------------------------------------------------------

fn starts(s: &Session, layer: anicraft_doc::LayerId) -> Vec<(u32, u32)> {
    s.doc.timeline(s.scene).layer(layer).unwrap().keyframes.iter().map(|k| (k.start, k.duration)).collect()
}

#[test]
fn range_insert_and_remove_frames_across_layers() {
    let mut s = Session::default();
    let a = s.layer;
    run(&mut s, "timeline.insert_frame", json!({"frame": 0, "count": 9}));
    let b = anicraft_doc::LayerId(run(&mut s, "layer.new", json!({}))["layer"].as_u64().unwrap());
    assert_eq!(starts(&s, b), vec![(0, 10)], "a new layer spans the timeline");
    run(&mut s, "timeline.insert_keyframe", json!({"layers": [a.0, b.0], "frame": 4}));
    assert_eq!(starts(&s, a), vec![(0, 4), (4, 6)]);
    assert_eq!(starts(&s, b), vec![(0, 4), (4, 6)]);
    // F5 over frames 2�4 of both layers: three frames each, keys after move right.
    run(&mut s, "timeline.insert_frame", json!({"layers": [a.0, b.0], "frame": 1, "count": 3}));
    assert_eq!(starts(&s, a), vec![(0, 7), (7, 6)]);
    assert_eq!(starts(&s, b), starts(&s, a));
    // Shift+F5 takes them out again; one undo step restores both layers.
    let before = starts(&s, a);
    run(&mut s, "timeline.remove_frame", json!({"layers": [a.0, b.0], "frame": 1, "count": 3}));
    assert_eq!(starts(&s, a), vec![(0, 4), (4, 6)]);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(starts(&s, a), before);
    // Removing more frames than a layer has stops at its last frame instead of failing.
    let r = run(&mut s, "timeline.remove_frame", json!({"layers": [a.0], "frame": 0, "count": 500}));
    assert!(r["removed"].as_u64().unwrap() >= 12);
    assert!(!starts(&s, a).is_empty());
    assert!(s.execute("timeline.insert_frame", &json!({"layers": [], "frame": 0})).is_err());
    assert!(s.execute("timeline.insert_frame", &json!({"layers": [u64::MAX], "frame": 0})).is_err());
    assert!(s.execute("timeline.insert_frame", &json!({"count": 0})).is_err());
}

#[test]
fn range_clear_removes_every_key_in_the_span() {
    let mut s = Session::default();
    let a = s.layer;
    run(&mut s, "timeline.insert_frame", json!({"frame": 0, "count": 19}));
    for f in [5, 8, 12] {
        run(&mut s, "timeline.insert_keyframe", json!({"frame": f}));
    }
    run(&mut s, "timeline.clear_keyframe", json!({"frame": 4, "count": 6}));
    assert_eq!(starts(&s, a), vec![(0, 12), (12, 8)], "keys at 5 and 8 merged into the span before");
    assert!(s.execute("timeline.clear_keyframe", &json!({"frame": 1, "count": 3})).is_err(), "nothing to clear");
}

#[test]
fn moving_keyframes_by_drag() {
    let mut s = Session::default();
    let a = s.layer;
    run(&mut s, "timeline.insert_frame", json!({"frame": 0, "count": 19}));
    run(&mut s, "draw.rect", json!({"x": 10, "y": 10, "w": 20, "h": 20}));
    run(&mut s, "timeline.insert_keyframe", json!({"frame": 5}));
    run(&mut s, "timeline.insert_keyframe", json!({"frame": 10}));
    // Right: the span before grows into the frames left behind; the layer keeps its length.
    run(&mut s, "timeline.move_keyframes", json!({"from": 5, "by": 3}));
    assert_eq!(starts(&s, a), vec![(0, 8), (8, 2), (10, 10)]);
    // Onto another key: that key is replaced.
    run(&mut s, "timeline.move_keyframes", json!({"from": 8, "by": 2}));
    assert_eq!(starts(&s, a), vec![(0, 10), (10, 10)]);
    // A range moves together, left; nothing is lost at the end.
    run(&mut s, "timeline.insert_keyframe", json!({"frame": 14}));
    run(&mut s, "timeline.move_keyframes", json!({"from": 10, "to": 14, "by": -4}));
    assert_eq!(starts(&s, a), vec![(0, 6), (6, 4), (10, 10)]);
    assert_eq!(s.doc.frame_count(), 20);
    // Content travels with its key.
    s.set_frame(6);
    assert_eq!(s.visible_elements().len(), 1);
    assert!(s.execute("timeline.move_keyframes", &json!({"from": 0, "by": -1})).is_err(), "not before frame 1");
    assert!(s.execute("timeline.move_keyframes", &json!({"from": 5, "to": 2, "by": 1})).is_err());
    assert_eq!(run(&mut s, "timeline.move_keyframes", json!({"from": 1, "to": 3, "by": 2}))["moved"], 0);
}

#[test]
fn range_deletions_ask_when_artwork_would_go() {
    let mut s = Session::default();
    run(&mut s, "timeline.insert_frame", json!({"frame": 0, "count": 9}));
    run(&mut s, "timeline.insert_blank_keyframe", json!({"frame": 3}));
    s.set_frame(3);
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10}));
    run(&mut s, "timeline.insert_blank_keyframe", json!({"frame": 5}));
    // Frames 4–5 hold the key 3..5 entirely: removing them deletes its artwork.
    let c = s.confirmation("timeline.remove_frame", &json!({"frame": 3, "count": 2})).expect("asks");
    assert!(!c.irreversible && c.action == "Remove Frames", "{c:?}");
    assert!(s.confirmation("timeline.remove_frame", &json!({"frame": 3, "count": 1})).is_none(), "the key keeps a frame");
    assert!(s.confirmation("timeline.clear_keyframe", &json!({"frame": 0, "count": 10})).is_some());
    assert!(s.confirmation("timeline.clear_keyframe", &json!({"frame": 5, "count": 5})).is_none(), "only empty keys");
}

// ----- frame clipboard ---------------------------------------------------------------------

#[test]
fn copy_and_paste_frames_inserts_and_cuts_at_the_selection_edges() {
    let mut s = Session::default();
    let a = s.layer;
    run(&mut s, "timeline.insert_frame", json!({"frame": 0, "count": 9}));
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10}));
    run(&mut s, "timeline.insert_keyframe", json!({"frame": 9}));
    run(&mut s, "element.translate", json!({"dx": 90, "dy": 0}));
    s.set_frame(0);
    run(&mut s, "timeline.create_tween", json!({}));
    // Frames 4–6, mid-tween: the copy starts with the tweened state at frame 4.
    run(&mut s, "timeline.copy_frames", json!({"frame": 3, "count": 3}));
    let clip = s.frame_clipboard.clone();
    assert_eq!(clip.count, 3);
    assert_eq!(clip.layers[0].keys.len(), 1);
    assert_eq!((clip.layers[0].keys[0].start, clip.layers[0].keys[0].duration), (0, 3));
    let x_at_3 = { s.set_frame(3); s.visible_elements()[0].transform.translation().x };
    let copied_x = clip.layers[0].keys[0].elements[0].transform.translation().x;
    assert!((copied_x - x_at_3).abs() < 1e-3, "{copied_x} vs {x_at_3}");
    // Paste at frame 1: inserts three frames, later keys move right, ids are fresh.
    let before = s.doc.frame_count();
    let old_ids: Vec<u64> = s.doc.timeline(s.scene).layer(a).unwrap().keyframes.iter().flat_map(|k| k.elements.iter().map(|e| e.id.0)).collect();
    run(&mut s, "timeline.paste_frames", json!({"frame": 0}));
    assert_eq!(s.doc.frame_count(), before + 3);
    let l = s.doc.timeline(s.scene).layer(a).unwrap();
    assert_eq!(l.keyframes[0].start, 0);
    assert!(l.keyframe_starting_at(12).is_some(), "the key at frame 10 moved to frame 13");
    assert!(!old_ids.contains(&l.keyframes[0].elements[0].id.0), "fresh ids");
    // One undo step.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc.frame_count(), before);
    // Cut removes what it copied.
    run(&mut s, "timeline.cut_frames", json!({"frame": 0, "count": 2}));
    assert_eq!(s.doc.frame_count(), before - 2);
    assert!(s.execute("timeline.copy_frames", &json!({"frame": 500})).is_err(), "nothing there");
}

#[test]
fn a_failed_cut_keeps_previously_copied_frames() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10}));
    run(&mut s, "timeline.copy_frames", json!({"frame": 0}));
    run(&mut s, "layer.new", json!({}));

    let err = s.execute("timeline.cut_frames", &json!({"frame": 0})).unwrap_err();
    assert!(matches!(err, EngineError::State(message) if message == "cannot remove the layer's only frame"));

    run(&mut s, "timeline.paste_frames", json!({"frame": 0}));
    let pasted = s.active_layer().unwrap().keyframe_at(0).unwrap();
    assert_eq!(pasted.elements.len(), 1);
}

#[test]
fn pasting_several_layers_fills_the_layers_below_and_creates_missing_ones() {
    let mut s = Session::new(anicraft_doc::sample::demo());
    let layers: Vec<u64> = s.doc.timeline(s.scene).layers.iter().map(|l| l.id.0).collect();
    let n = layers.len();
    run(&mut s, "timeline.copy_frames", json!({"layers": [layers[1], layers[0]], "frame": 0, "count": 5}));
    assert_eq!(s.frame_clipboard.layers.len(), 2);
    assert_eq!(s.frame_clipboard.layers[0].name, s.doc.timeline(s.scene).layers[0].name, "kept top to bottom");
    // Onto the bottom layer: the second copied layer needs a new layer under it.
    run(&mut s, "timeline.paste_frames", json!({"layer": layers[n - 1], "frame": 0}));
    assert_eq!(s.doc.timeline(s.scene).layers.len(), n + 1);
    let fresh = s.doc.timeline(s.scene).layers.last().unwrap();
    assert_eq!(fresh.keyframes.first().map(|k| k.start), Some(0));
    assert!(s.doc.frame_count() >= 5);
    // Every element id in the document stays unique per layer.
    for l in &s.doc.timeline(s.scene).layers {
        let mut ids: Vec<u64> = l.keyframes.iter().filter(|k| k.start == 0).flat_map(|k| k.elements.iter().map(|e| e.id.0)).collect();
        let before = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), before);
    }
    let empty = Session::default().execute("timeline.paste_frames", &json!({}));
    assert!(empty.is_err(), "nothing copied");
}

// ----- paint bucket / ink bottle -----------------------------------------------------------

fn shapes_on_layer(s: &Session) -> Vec<(u64, Option<anicraft_doc::Paint>, Option<anicraft_doc::Stroke>)> {
    s.visible_elements()
        .iter()
        .filter_map(|e| match &e.kind {
            ElementKind::Shape(sh) => Some((e.id.0, sh.fill.clone(), sh.stroke.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn bucket_recolours_a_fill_and_fills_a_closed_outline_underneath() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 50, "h": 50, "fill": "#ff0000"}));
    let r = run(&mut s, "paint.bucket", json!({"x": 25, "y": 25, "color": "#00ff00"}));
    assert!(r["recolored"].is_u64());
    assert!(matches!(shapes_on_layer(&s)[0].1, Some(anicraft_doc::Paint::Solid(c)) if c == anicraft_doc::Rgba::hex(0x00ff00)));
    // An outline with no fill (a closed pen path): the bucket adds a fill below it.
    run(&mut s, "draw.path", json!({"d": "M 100 100 L 200 100 L 200 180 L 100 180 Z", "fill": null, "stroke": "#000000", "stroke_width": 2}));
    let r = run(&mut s, "paint.bucket", json!({"x": 150, "y": 140, "color": "#0000ff"}));
    let id = r["element"].as_u64().expect("a new fill");
    let first = s.visible_elements()[0].clone();
    assert_eq!(first.id.0, id, "inserted at the bottom of the layer");
    let b = s.element_bounds(first.id);
    assert!((b.min.x - 100.0).abs() < 2.5 && (b.max.x - 200.0).abs() < 2.5 && (b.min.y - 100.0).abs() < 2.5 && (b.max.y - 180.0).abs() < 2.5, "fills the inside, tucked under the line: {b:?}");
    let ElementKind::Shape(sh) = &first.kind else { panic!() };
    assert!(sh.stroke.is_none());
    // One undo step removes it.
    run(&mut s, "edit.undo", json!({}));
    assert!(s.visible_elements().iter().all(|e| e.id.0 != id));
}

#[test]
fn bucket_closes_small_gaps_only_when_asked() {
    let mut s = Session::default();
    // Four separate lines forming a square with a 4 px opening in the top edge.
    for (x0, y0, x1, y1) in [(0, 0, 48, 0), (52, 0, 100, 0), (100, 0, 100, 100), (100, 100, 0, 100), (0, 100, 0, 0)] {
        run(&mut s, "draw.line", json!({"x0": x0 + 100, "y0": y0 + 100, "x1": x1 + 100, "y1": y1 + 100, "stroke_width": 2}));
    }
    let n = s.visible_elements().len();
    let e = s.execute("paint.bucket", &json!({"x": 150, "y": 150}));
    assert!(e.is_err() && e.unwrap_err().to_string().contains("isn't closed"), "open without a gap size");
    assert_eq!(s.visible_elements().len(), n, "nothing added");
    run(&mut s, "paint.bucket", json!({"x": 150, "y": 150, "gap": 8}));
    assert_eq!(s.visible_elements().len(), n + 1, "a larger gap size closes it");
    // Outside everything: not enclosed.
    assert!(s.execute("paint.bucket", &json!({"x": 10, "y": 10})).is_err());
}

#[test]
fn ink_bottle_strokes_the_clicked_shape() {
    let mut s = Session::default();
    run(&mut s, "draw.ellipse", json!({"x": 0, "y": 0, "w": 40, "h": 40, "stroke": null}));
    assert!(shapes_on_layer(&s)[0].2.is_none());
    run(&mut s, "paint.ink", json!({"x": 20, "y": 20, "color": "#123456", "width": 4}));
    let st = shapes_on_layer(&s)[0].2.clone().expect("stroked");
    assert_eq!((st.color, st.width), (anicraft_doc::Rgba::hex(0x123456), 4.0));
    assert!(s.execute("paint.ink", &json!({"x": 300, "y": 300})).is_err(), "nothing there");
    // Symbols keep their colours.
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "modify.convert_to_symbol", json!({}));
    assert!(s.execute("paint.ink", &json!({"x": 20, "y": 20})).is_err());
}

#[test]
fn ink_bottle_on_raw_fill_restyles_its_outline_without_adding_one() {
    let mut s = Session::new(anicraft_doc::Document::default());
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 80, "fill": "#ff0000", "stroke": "#000000", "stroke_width": 2, "object": false}));
    assert_eq!(shapes_on_layer(&s).len(), 5, "one fill and four sides");
    let r = run(&mut s, "paint.ink", json!({"x": 50, "y": 40, "color": "#123456", "width": 4}));
    let all = shapes_on_layer(&s);
    assert_eq!(all.len(), 5, "no element added");
    let fills: Vec<_> = all.iter().filter(|(_, f, _)| f.is_some()).collect();
    let lines: Vec<_> = all.iter().filter(|(_, f, _)| f.is_none()).collect();
    assert_eq!((fills.len(), lines.len()), (1, 4));
    assert!(fills[0].2.is_none(), "the fill element has no stroke of its own");
    assert!(lines.iter().all(|(_, _, st)| st.as_ref().is_some_and(|st| st.color == anicraft_doc::Rgba::hex(0x123456) && st.width == 4.0)));
    assert!(r["element"].is_u64());
    assert_eq!(r["elements"].as_array().map(Vec::len), Some(4));
    // Clicking one line still restyles only that line.
    let one = run(&mut s, "paint.ink", json!({"x": 50, "y": 0, "color": "#00ff00", "width": 6}));
    assert!(one["element"].is_u64() && one["elements"].is_null());
    let green = shapes_on_layer(&s).iter().filter(|(_, f, st)| f.is_none() && st.as_ref().is_some_and(|st| st.color == anicraft_doc::Rgba::hex(0x00ff00) && st.width == 6.0)).count();
    assert_eq!(green, 1);
    // One undo restores the single-line edit; another restores the original black outline.
    run(&mut s, "edit.undo", json!({}));
    assert!(shapes_on_layer(&s).iter().filter(|(_, f, _)| f.is_none()).all(|(_, _, st)| st.as_ref().is_some_and(|st| st.color == anicraft_doc::Rgba::hex(0x123456) && st.width == 4.0)));
    run(&mut s, "edit.undo", json!({}));
    let restored = shapes_on_layer(&s);
    assert_eq!(restored.len(), 5);
    assert!(restored.iter().filter(|(_, f, _)| f.is_some()).all(|(_, _, st)| st.is_none()));
    assert!(restored.iter().filter(|(_, f, _)| f.is_none()).all(|(_, _, st)| st.as_ref().is_some_and(|st| st.color == anicraft_doc::Rgba::hex(0x000000) && st.width == 2.0)));
}

#[test]
fn ink_bottle_on_raw_fill_without_lines_adds_an_outline() {
    let mut s = Session::new(anicraft_doc::Document::default());
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 80, "fill": "#ff0000", "stroke": null, "object": false}));
    assert_eq!(shapes_on_layer(&s).len(), 1);
    run(&mut s, "paint.ink", json!({"x": 50, "y": 40, "color": "#123456", "width": 4}));
    let all = shapes_on_layer(&s);
    let fills: Vec<_> = all.iter().filter(|(_, f, _)| f.is_some()).collect();
    let lines: Vec<_> = all.iter().filter(|(_, f, _)| f.is_none()).collect();
    assert_eq!((fills.len(), lines.len()), (1, 4), "raw outline added on top of bare fill");
    assert!(fills[0].2.is_none(), "fill stays bare");
    assert!(lines.iter().all(|(_, _, st)| st.as_ref().is_some_and(|st| st.color == anicraft_doc::Rgba::hex(0x123456) && st.width == 4.0)));
    // Inking again restyles those lines without adding more.
    run(&mut s, "paint.ink", json!({"x": 50, "y": 40, "color": "#00aa00", "width": 2}));
    assert_eq!(shapes_on_layer(&s).len(), 5);
    assert!(shapes_on_layer(&s).iter().filter(|(_, f, _)| f.is_none()).all(|(_, _, st)| st.as_ref().is_some_and(|st| st.color == anicraft_doc::Rgba::hex(0x00aa00) && st.width == 2.0)));
    // Undo takes each step back cleanly.
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(shapes_on_layer(&s).len(), 1);
    assert!(shapes_on_layer(&s)[0].2.is_none());
    // Partial outline: delete one side of a stroked raw rect, then ink inside the fill.
    run(&mut s, "draw.rect", json!({"x": 200, "y": 0, "w": 100, "h": 80, "fill": "#0000ff", "stroke": "#000000", "stroke_width": 2, "object": false}));
    run(&mut s, "edit.deselect", json!({}));
    run(&mut s, "element.pick", json!({"x": 250, "y": 0}));
    run(&mut s, "edit.delete", json!({}));
    let before = shapes_on_layer(&s).len();
    assert_eq!(before, 5, "first bare fill + second bare fill + 3 remaining sides");
    run(&mut s, "paint.ink", json!({"x": 250, "y": 40, "color": "#ff00ff", "width": 5}));
    let after = shapes_on_layer(&s);
    assert_eq!(after.len(), 6, "the missing side was added as raw line work");
    assert!(after.iter().filter(|(_, f, _)| f.is_some()).all(|(_, _, st)| st.is_none()), "no fill carries a hidden outline");
    let magenta = after.iter().filter(|(_, f, st)| f.is_none() && st.as_ref().is_some_and(|st| st.color == anicraft_doc::Rgba::hex(0xff00ff) && st.width == 5.0)).count();
    assert_eq!(magenta, 4, "all four sides carry the new stroke");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(shapes_on_layer(&s).len(), before);
}

#[test]
fn ink_bottle_on_adjacent_raw_shapes_changes_only_the_clicked_outline() {
    let mut s = Session::new(anicraft_doc::Document::default());
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 100, "fill": "#ff0000", "stroke": "#000000", "stroke_width": 2, "object": false}));
    run(&mut s, "draw.rect", json!({"x": 100, "y": 0, "w": 100, "h": 100, "fill": "#0000ff", "stroke": "#000000", "stroke_width": 2, "object": false}));
    // A whisker touching the left fill only at one point.
    run(&mut s, "draw.line", json!({"x0": -40, "y0": 50, "x1": 0, "y1": 50, "stroke": "#000000", "stroke_width": 2, "object": false}));
    let before = shapes_on_layer(&s).len();
    run(&mut s, "paint.ink", json!({"x": 50, "y": 50, "color": "#00aa00", "width": 5}));
    let all = shapes_on_layer(&s);
    assert_eq!(all.len(), before, "no element added");
    assert!(all.iter().filter(|(_, f, _)| f.is_some()).all(|(_, _, st)| st.is_none()), "neither fill carries a stroke");
    let stroke_at = |s: &Session, x: f32, y: f32| {
        let (_, id) = s.hit_test(anicraft_geom::Vec2::new(x, y), 2.0).unwrap_or_else(|| panic!("nothing at ({x}, {y})"));
        let el = s.visible_elements().into_iter().find(|e| e.id == id).unwrap();
        let ElementKind::Shape(sh) = &el.kind else { panic!() };
        sh.stroke.clone().unwrap()
    };
    let green = (anicraft_doc::Rgba::hex(0x00aa00), 5.0);
    let black = (anicraft_doc::Rgba::hex(0x000000), 2.0);
    // Left fill's outline (including the shared edge at x = 100) changed.
    for (x, y) in [(50.0, 0.0), (50.0, 100.0), (0.0, 25.0), (0.0, 75.0), (100.0, 50.0)] {
        let st = stroke_at(&s, x, y);
        assert_eq!((st.color, st.width), green, "expected green at ({x}, {y})");
    }
    // Right fill's other three sides and the whisker stayed black.
    for (x, y) in [(150.0, 0.0), (200.0, 50.0), (150.0, 100.0), (-20.0, 50.0)] {
        let st = stroke_at(&s, x, y);
        assert_eq!((st.color, st.width), black, "expected black at ({x}, {y})");
    }
}

#[test]
fn ink_bottle_on_raw_fill_with_hole_restyles_the_hole_lines() {
    let mut s = Session::new(anicraft_doc::Document::default());
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 200, "h": 200, "fill": "#ff0000", "stroke": "#000000", "stroke_width": 2, "object": false}));
    run(&mut s, "draw.rect", json!({"x": 50, "y": 50, "w": 100, "h": 100, "fill": "#0000ff", "stroke": "#000000", "stroke_width": 2, "object": false}));
    // Delete the inner blue fill, leaving a hole with its four black lines.
    run(&mut s, "edit.deselect", json!({}));
    run(&mut s, "element.pick", json!({"x": 100, "y": 100}));
    run(&mut s, "edit.delete", json!({}));
    assert_eq!(shapes_on_layer(&s).len(), 9, "one fill with a hole + 4 outer + 4 inner lines");
    run(&mut s, "paint.ink", json!({"x": 25, "y": 25, "color": "#6600cc", "width": 6}));
    let all = shapes_on_layer(&s);
    assert_eq!(all.len(), 9, "no element added");
    assert!(all.iter().filter(|(_, f, _)| f.is_some()).all(|(_, _, st)| st.is_none()), "fill stays bare");
    let lines: Vec<_> = all.iter().filter(|(_, f, _)| f.is_none()).collect();
    assert_eq!(lines.len(), 8);
    assert!(lines.iter().all(|(_, _, st)| st.as_ref().is_some_and(|st| st.color == anicraft_doc::Rgba::hex(0x6600cc) && st.width == 6.0)), "outer and hole lines all changed");
}

#[test]
fn ink_bottle_restyles_a_line_past_the_outline_as_a_whole() {
    // A raw line along the top side that runs 40 units past the top-left corner: its tail lies
    // outside the contour. The line is one element, so the Ink Bottle restyles all of it (#1042).
    let mut s = Session::new(anicraft_doc::Document::default());
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 80, "fill": "#ff0000", "stroke": null, "object": false}));
    let fill = s.visible_elements().iter().find(|e| matches!(&e.kind, ElementKind::Shape(sh) if sh.fill.is_some())).map(|e| e.id).expect("a fill");
    push_shape(&mut s, line_path((-40.0, 0.0), (100.0, 0.0)), None, black(2.0), anicraft_geom::Affine::IDENTITY, true);
    let before = ink_state(&s);
    let stroke = anicraft_doc::Stroke::new(anicraft_doc::Rgba::hex(0x123456), 4.0);
    // The tail line is tested against the fill's four sides, so a budget of three refuses, changing nothing.
    assert!(crate::cmds_paint::ink_raw_fill_within(&mut s, fill, stroke, 3, usize::MAX, usize::MAX).is_err());
    assert_eq!(ink_state(&s), before, "refused before any change, tail included");
    run(&mut s, "paint.ink", json!({"x": 50, "y": 40, "color": "#123456", "width": 4}));
    let stroke_at = |s: &Session, x: f32, y: f32| {
        let (_, id) = s.hit_test(anicraft_geom::Vec2::new(x, y), 2.0).unwrap_or_else(|| panic!("nothing at ({x}, {y})"));
        let el = s.visible_elements().into_iter().find(|e| e.id == id).unwrap();
        let ElementKind::Shape(sh) = &el.kind else { panic!() };
        sh.stroke.clone().unwrap()
    };
    // The tail outside the contour takes the new stroke, as the part on the outline does.
    for (x, y) in [(-38.0, 0.0), (-20.0, 0.0), (50.0, 0.0)] {
        let st = stroke_at(&s, x, y);
        assert_eq!((st.color, st.width), (anicraft_doc::Rgba::hex(0x123456), 4.0), "expected the new stroke at ({x}, {y})");
    }
    // The fill stays bare.
    assert!(shapes_on_layer(&s).iter().filter(|(_, f, _)| f.is_some()).all(|(_, _, st)| st.is_none()));
}

/// A closed raw outline (or fill) of the rectangle `x0..x1` by `y0..y1`, in its own space.
fn rect_path(x0: f32, y0: f32, x1: f32, y1: f32) -> anicraft_geom::Path {
    let mut p = anicraft_geom::Path::new();
    p.move_to(anicraft_geom::Vec2::new(x0, y0)).line_to(anicraft_geom::Vec2::new(x1, y0)).line_to(anicraft_geom::Vec2::new(x1, y1)).line_to(anicraft_geom::Vec2::new(x0, y1)).close();
    p
}

/// A straight raw line from `a` to `b`.
fn line_path(a: (f32, f32), b: (f32, f32)) -> anicraft_geom::Path {
    let mut p = anicraft_geom::Path::new();
    p.move_to(anicraft_geom::Vec2::new(a.0, a.1)).line_to(anicraft_geom::Vec2::new(b.0, b.1));
    p
}

/// Puts a shape on the active keyframe as it is, without merging it with anything.
fn push_shape(s: &mut Session, path: anicraft_geom::Path, fill: Option<anicraft_doc::Paint>, stroke: Option<anicraft_doc::Stroke>, transform: anicraft_geom::Affine, merge: bool) -> anicraft_doc::ElementId {
    let id = anicraft_doc::ElementId(s.doc.alloc_id());
    let shape = anicraft_doc::Shape { path: std::sync::Arc::new(path), fill, stroke, fill_rule: Default::default(), merge, warp: None, primitive: None };
    let el = anicraft_doc::Element { id, name: String::new(), transform, color: anicraft_doc::ColorEffect::default(), kind: ElementKind::Shape(shape) };
    s.editable_keyframe().unwrap().elements.push(std::sync::Arc::new(el));
    id
}

fn red() -> Option<anicraft_doc::Paint> {
    Some(anicraft_doc::Paint::Solid(anicraft_doc::Rgba::hex(0xff0000)))
}

fn black(width: f32) -> Option<anicraft_doc::Stroke> {
    Some(anicraft_doc::Stroke::new(anicraft_doc::Rgba::hex(0), width))
}

fn order(s: &Session) -> Vec<u64> {
    s.visible_elements().iter().map(|e| e.id.0).collect()
}

#[test]
fn ink_bottle_refuses_an_outline_it_cannot_finish_before_changing_anything() {
    let mut s = Session::new(anicraft_doc::Document::default());
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 80, "fill": "#ff0000", "stroke": "#000000", "stroke_width": 2, "object": false}));
    let fill = s.visible_elements().iter().find(|e| matches!(&e.kind, ElementKind::Shape(sh) if sh.fill.is_some())).map(|e| e.id).expect("a fill");
    let before = shapes_on_layer(&s);
    let stroke = anicraft_doc::Stroke::new(anicraft_doc::Rgba::hex(0x123456), 4.0);
    // Four sides make sixteen segment pairs; a budget of three cannot finish, so nothing moves.
    assert!(crate::cmds_paint::ink_raw_fill_within(&mut s, fill, stroke.clone(), 3, usize::MAX, usize::MAX).is_err());
    assert_eq!(shapes_on_layer(&s), before, "refused before any change");
    // The same outline with room to finish is restyled.
    assert!(crate::cmds_paint::ink_raw_fill_within(&mut s, fill, stroke, 16, usize::MAX, usize::MAX).is_ok());
    assert!(shapes_on_layer(&s).iter().filter(|(_, f, _)| f.is_none()).all(|(_, _, st)| st.as_ref().is_some_and(|st| st.color == anicraft_doc::Rgba::hex(0x123456))));
}

/// What an Ink Bottle refusal must leave as it was: the stacking, the strokes, the selection and
/// the undo history.
type ShapeRow = (u64, Option<anicraft_doc::Paint>, Option<anicraft_doc::Stroke>);
type InkState = (Vec<u64>, Vec<ShapeRow>, crate::selection::Selection, usize);

fn ink_state(s: &Session) -> InkState {
    (order(s), shapes_on_layer(s), s.selection.clone(), s.history_len())
}

/// Inks `fill` with the preflight limited to `preflight` (discovery isn't limited), expecting a
/// refusal that leaves everything as it was.
fn assert_preflight_refuses(s: &mut Session, fill: anicraft_doc::ElementId, preflight: usize) {
    let before = ink_state(s);
    let stroke = anicraft_doc::Stroke::new(anicraft_doc::Rgba::hex(0x123456), 4.0);
    let err = crate::cmds_paint::ink_raw_fill_within(s, fill, stroke, usize::MAX, preflight, usize::MAX).expect_err("the preflight refuses");
    assert!(err.to_string().contains("too busy"), "refused by the preflight: {err}");
    assert_eq!(ink_state(s), before, "order, strokes, selection and history unchanged");
}

/// Whether the same ink goes through with the preflight limited to `preflight`.
fn preflight_passes(s: &mut Session, fill: anicraft_doc::ElementId, preflight: usize) -> bool {
    let stroke = anicraft_doc::Stroke::new(anicraft_doc::Rgba::hex(0x123456), 4.0);
    crate::cmds_paint::ink_raw_fill_within(s, fill, stroke, usize::MAX, preflight, usize::MAX).is_ok()
}

#[test]
fn ink_bottle_refuses_a_costly_selection_scan_before_changing_anything() {
    // A fill with half its top side drawn, and a line of 1000 commands far away from it.
    let drawing = |selected: bool| {
        let mut s = Session::new(anicraft_doc::Document::default());
        let fill = push_shape(&mut s, rect_path(0.0, 0.0, 100.0, 80.0), red(), None, anicraft_geom::Affine::IDENTITY, true);
        push_shape(&mut s, line_path((0.0, 0.0), (50.0, 0.0)), None, black(2.0), anicraft_geom::Affine::IDENTITY, true);
        let mut long = anicraft_geom::Path::new();
        long.move_to(anicraft_geom::Vec2::new(500.0, 500.0));
        for i in 1..1000 {
            long.line_to(anicraft_geom::Vec2::new(500.0 + i as f32, 500.0 + (i % 2) as f32));
        }
        let long = push_shape(&mut s, long, None, black(2.0), anicraft_geom::Affine::IDENTITY, true);
        if selected {
            let layer = s.layer;
            s.selection.extend_on(layer, [long]);
        }
        (s, fill)
    };
    // Finding every shape's reach scans the long line once; looking for a selected line at the
    // two ends of the missing outline scans it twice more. 1500 covers the first alone.
    let (mut s, fill) = drawing(false);
    assert!(preflight_passes(&mut s, fill, 1500), "nothing selected: only the reach scan is charged");
    let (mut s, fill) = drawing(true);
    assert_preflight_refuses(&mut s, fill, 1500);
    assert!(preflight_passes(&mut s, fill, 3500), "the same ink goes through with room");
    // The reach scan is charged by the commands it reads.
    let (mut s, fill) = drawing(false);
    assert_preflight_refuses(&mut s, fill, 500);
}

#[test]
fn ink_bottle_refuses_a_costly_reach_closure_before_changing_anything() {
    // A fill, a line over its top side that runs on to the right, and twelve links leading away
    // from that line's end, each reaching only the one before it. Nothing is selected.
    let drawing = |between: bool| {
        let mut s = Session::new(anicraft_doc::Document::default());
        let id = anicraft_geom::Affine::IDENTITY;
        let fill = push_shape(&mut s, rect_path(0.0, 0.0, 100.0, 80.0), red(), None, id, true);
        let top = line_path((0.0, 0.0), (300.0, 0.0));
        if !between {
            push_shape(&mut s, top.clone(), None, black(2.0), id, true);
        }
        for i in 0..12 {
            let x = 290.0 + 100.0 * i as f32;
            push_shape(&mut s, line_path((x, -5.0), (x + 110.0, 5.0)), None, black(2.0), id, true);
        }
        if between {
            push_shape(&mut s, top, None, black(2.0), id, true);
        }
        (s, fill)
    };
    // With the links above both, none lies between the merged shapes and there is no closure.
    let (mut s, fill) = drawing(false);
    assert!(preflight_passes(&mut s, fill, 100), "the scans alone fit in 100");
    // Between them, each pass takes in one more link: about 1400 for the passes and 440 for the
    // reaches compared. The scans and the stacking check come to about 230, so 1750 is refused
    // only while the passes and the comparisons are both charged.
    let (mut s, fill) = drawing(true);
    assert_preflight_refuses(&mut s, fill, 1750);
    assert!(preflight_passes(&mut s, fill, 2500), "the same ink goes through with room");
}

#[test]
fn ink_bottle_checks_a_dash_only_on_what_it_strokes() {
    let dash = json!({"color": "#123456", "width": 4, "dash": [9000, 9000]});
    let at = |x: f32, y: f32| {
        let mut p = dash.clone();
        p["x"] = json!(x);
        p["y"] = json!(y);
        p
    };
    let half = anicraft_geom::Affine::scale(0.5, 0.5);
    // A half-scale raw fill can't store that dash, but its outline is new line work that can.
    let mut s = Session::new(anicraft_doc::Document::default());
    push_shape(&mut s, rect_path(0.0, 0.0, 200.0, 160.0), red(), None, half, true);
    s.execute("paint.ink", &at(50.0, 40.0)).expect("the new outline stores the dash");
    let lines: Vec<_> = shapes_on_layer(&s).into_iter().filter(|(_, f, _)| f.is_none()).collect();
    assert!(!lines.is_empty() && lines.iter().all(|(_, _, st)| st.as_ref().is_some_and(|st| st.style.dash == anicraft_doc::Dash::dashed(9000.0, 9000.0))));
    // A half-scale drawing object is stroked itself: refused rather than shortened.
    let mut s = Session::new(anicraft_doc::Document::default());
    push_shape(&mut s, rect_path(0.0, 0.0, 200.0, 160.0), red(), None, half, false);
    let before = ink_state(&s);
    let err = s.execute("paint.ink", &at(50.0, 40.0)).expect_err("the dash would be shortened");
    assert!(err.to_string().contains("too long"), "{err}");
    assert_eq!(ink_state(&s), before);
}

#[test]
fn ink_bottle_refuses_a_dash_the_scaled_line_would_clamp_before_changing_anything() {
    let mut s = Session::new(anicraft_doc::Document::default());
    let fill = push_shape(&mut s, rect_path(0.0, 0.0, 100.0, 80.0), red(), None, anicraft_geom::Affine::IDENTITY, true);
    // The top side at half scale: a dash of 9000 stage units is stored as 18000 there, past the
    // longest stored dash, so the line would draw shorter dashes than asked.
    push_shape(&mut s, line_path((0.0, 0.0), (100.0, 0.0)), None, black(2.0), anicraft_geom::Affine::scale(0.5, 0.5), true);
    let before = ink_state(&s);
    let dashed = |on: f32| {
        let mut st = anicraft_doc::Stroke::new(anicraft_doc::Rgba::hex(0x123456), 4.0);
        st.style.dash = anicraft_doc::Dash::dashed(on, on);
        st
    };
    let err =
        crate::cmds_paint::ink_raw_fill_within(&mut s, fill, dashed(9000.0), usize::MAX, usize::MAX, usize::MAX).expect_err("the dash would clamp");
    assert!(err.to_string().contains("too long"), "{err}");
    assert_eq!(ink_state(&s), before, "refused before any change");
    // A dash that fits the stored range at that scale is restyled.
    assert!(crate::cmds_paint::ink_raw_fill_within(&mut s, fill, dashed(4000.0), usize::MAX, usize::MAX, usize::MAX).is_ok());
}

/// A red raw fill of a 100 by 80 rectangle with its four sides drawn as lines (a complete
/// outline), and `far` more lines a long way off that the outline has to be looked for past.
fn walled_fill(far: usize) -> (Session, anicraft_doc::ElementId) {
    let mut s = Session::new(anicraft_doc::Document::default());
    let id = anicraft_geom::Affine::IDENTITY;
    let fill = push_shape(&mut s, rect_path(0.0, 0.0, 100.0, 80.0), red(), None, id, true);
    for (a, b) in [((0.0, 0.0), (100.0, 0.0)), ((100.0, 0.0), (100.0, 80.0)), ((100.0, 80.0), (0.0, 80.0)), ((0.0, 80.0), (0.0, 0.0))] {
        push_shape(&mut s, line_path(a, b), None, black(2.0), id, true);
    }
    for i in 0..far {
        let x = 1000.0 + 10.0 * i as f32;
        push_shape(&mut s, line_path((x, 1000.0), (x + 5.0, 1000.0)), None, black(2.0), id, true);
    }
    (s, fill)
}

/// Inks the fill of [`walled_fill`] with the lookup budget `scan` (pairs and merge unlimited).
fn ink_with_scan(s: &mut Session, fill: anicraft_doc::ElementId, scan: usize) -> crate::Result<serde_json::Value> {
    let stroke = anicraft_doc::Stroke::new(anicraft_doc::Rgba::hex(0x123456), 4.0);
    crate::cmds_paint::ink_raw_fill_within(s, fill, stroke, usize::MAX, usize::MAX, scan)
}

/// The least lookup budget that lets [`walled_fill`]`(far)` through, found by bisection so the
/// test follows the meter rather than a figure chosen in advance.
fn least_scan(far: usize) -> usize {
    let (mut lo, mut hi) = (0usize, 1usize << 20);
    let (mut s, fill) = walled_fill(far);
    assert!(ink_with_scan(&mut s, fill, hi).is_ok());
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        let (mut s, fill) = walled_fill(far);
        if ink_with_scan(&mut s, fill, mid).is_ok() { hi = mid } else { lo = mid }
    }
    hi
}

#[test]
fn ink_bottle_refuses_a_lookup_past_its_bound_before_changing_anything() {
    let least = least_scan(40);
    // Just short of the bound: refused, and the artwork, selection and history are as they were.
    let (mut s, fill) = walled_fill(40);
    let before = ink_state(&s);
    let err = ink_with_scan(&mut s, fill, least - 1).expect_err("the lookups refuse");
    assert!(err.to_string().contains("too busy"), "refused by the lookups: {err}");
    assert_eq!(ink_state(&s), before, "refused before any change");
    // At the bound it goes through.
    let (mut s, fill) = walled_fill(40);
    assert!(ink_with_scan(&mut s, fill, least).is_ok(), "the bound is enough");
    // The lookups over the drawing are charged: more lines to read need a bigger budget.
    assert!(least > least_scan(0), "the far lines are read, so they cost budget");
}

#[test]
fn ink_bottle_authors_a_complete_outline_the_same_way_each_time() {
    let run = || {
        let (mut s, fill) = walled_fill(40);
        let out = ink_with_scan(&mut s, fill, usize::MAX).expect("the complete outline is within the bound");
        (out, ink_state(&s))
    };
    let first = run();
    let outline = first.0["elements"].as_array().map_or(0, |a| a.len());
    assert!(outline > 1, "the four sides are named: {}", first.0);
    assert_eq!(run(), first, "the same output and the same drawing on every run");
}

#[test]
fn ink_bottle_will_not_lift_an_outline_over_a_drawing_object() {
    let mut s = Session::new(anicraft_doc::Document::default());
    // Bottom to top: the fill, a drawing object far off, then a line touching the fill's top side.
    let fill = push_shape(&mut s, rect_path(0.0, 0.0, 100.0, 80.0), red(), None, anicraft_geom::Affine::IDENTITY, true);
    push_shape(&mut s, rect_path(300.0, 0.0, 340.0, 40.0), red(), None, anicraft_geom::Affine::IDENTITY, false);
    push_shape(&mut s, line_path((0.0, 0.0), (50.0, 0.0)), None, black(2.0), anicraft_geom::Affine::IDENTITY, true);
    let (order_before, shapes_before) = (order(&s), shapes_on_layer(&s));
    assert_eq!(order_before[0], fill.0);
    // Merging would drop the line below the object; the Ink Bottle refuses and changes nothing.
    assert!(s.execute("paint.ink", &json!({"x": 50, "y": 40, "color": "#123456", "width": 4})).is_err());
    assert_eq!(order(&s), order_before, "stacking kept");
    assert_eq!(shapes_on_layer(&s), shapes_before, "no stroke changed");
}

#[test]
fn ink_bottle_on_an_outline_below_an_object_keeps_the_object_on_top_and_undoes_in_one_step() {
    let mut s = Session::new(anicraft_doc::Document::default());
    push_shape(&mut s, rect_path(0.0, 0.0, 100.0, 80.0), red(), None, anicraft_geom::Affine::IDENTITY, true);
    push_shape(&mut s, line_path((0.0, 0.0), (50.0, 0.0)), None, black(2.0), anicraft_geom::Affine::IDENTITY, true);
    let object = push_shape(&mut s, rect_path(300.0, 0.0, 340.0, 40.0), red(), None, anicraft_geom::Affine::IDENTITY, false);
    let (order_before, shapes_before) = (order(&s), shapes_on_layer(&s));
    run(&mut s, "paint.ink", json!({"x": 50, "y": 40, "color": "#123456", "width": 4}));
    assert_eq!(order(&s).last(), Some(&object.0), "the object stays on top");
    assert!(shapes_on_layer(&s).iter().filter(|(_, f, _)| f.is_none()).all(|(_, _, st)| st.as_ref().is_some_and(|st| st.color == anicraft_doc::Rgba::hex(0x123456))));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(order(&s), order_before, "one undo step restores the stacking");
    assert_eq!(shapes_on_layer(&s), shapes_before);
}

#[test]
fn ink_bottle_keeps_the_selection_of_a_line_it_joins() {
    let mut s = Session::new(anicraft_doc::Document::default());
    push_shape(&mut s, rect_path(0.0, 0.0, 100.0, 80.0), red(), None, anicraft_geom::Affine::IDENTITY, true);
    let line = push_shape(&mut s, line_path((0.0, 0.0), (50.0, 0.0)), None, black(2.0), anicraft_geom::Affine::IDENTITY, true);
    let layer = s.layer;
    s.selection.extend_on(layer, [line]);
    run(&mut s, "paint.ink", json!({"x": 50, "y": 40, "color": "#123456", "width": 4}));
    // The new stretch joins the selected top side into one run, which stays selected.
    let (hit_layer, hit) = s.hit_test(anicraft_geom::Vec2::new(25.0, 0.0), 2.0).expect("the top side");
    assert!(s.selection.contains(hit_layer, hit), "the joined run stays selected");
}

#[test]
fn ink_bottle_gives_scaled_lines_and_objects_their_local_width() {
    let mut s = Session::new(anicraft_doc::Document::default());
    // A raw rectangle drawn at half size and scaled twofold: its fill and four sides.
    let scale = anicraft_geom::Affine::scale(2.0, 2.0);
    push_shape(&mut s, rect_path(0.0, 0.0, 50.0, 40.0), red(), None, scale, true);
    for (a, b) in [((0.0, 0.0), (50.0, 0.0)), ((50.0, 0.0), (50.0, 40.0)), ((50.0, 40.0), (0.0, 40.0)), ((0.0, 40.0), (0.0, 0.0))] {
        push_shape(&mut s, line_path(a, b), None, black(2.0), scale, true);
    }
    run(&mut s, "paint.ink", json!({"x": 50, "y": 40, "color": "#123456", "width": 4}));
    // Local width times the scale is what draws: the requested 4 on every side.
    let lines: Vec<_> = s.visible_elements().iter().filter_map(|e| match &e.kind {
        ElementKind::Shape(sh) if sh.fill.is_none() => sh.stroke.clone(),
        _ => None,
    }).collect();
    assert_eq!(lines.len(), 4);
    assert!(lines.iter().all(|st| st.width * 2.0 == 4.0), "drawn widths: {:?}", lines.iter().map(|st| st.width * 2.0).collect::<Vec<_>>());
    // A drawing object at the same scale gets its local width too.
    let obj = push_shape(&mut s, rect_path(150.0, 0.0, 190.0, 40.0), red(), None, scale, false);
    run(&mut s, "paint.ink", json!({"x": 340.0, "y": 40.0, "color": "#654321", "width": 4}));
    let st = s.visible_elements().iter().find(|e| e.id == obj).and_then(|e| match &e.kind {
        ElementKind::Shape(sh) => sh.stroke.clone(),
        _ => None,
    });
    assert!(st.is_some_and(|st| st.width * 2.0 == 4.0));
}

#[test]
fn ink_bottle_on_drawing_object_restyles_it_in_place() {
    let mut s = Session::new(anicraft_doc::Document::default());
    let created = run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 60, "h": 60, "fill": "#ff0000", "stroke": "#000000", "stroke_width": 2, "object": true}));
    let id = created["element"].as_u64().unwrap();
    let r = run(&mut s, "paint.ink", json!({"x": 30, "y": 30, "color": "#123456", "width": 4}));
    assert_eq!(r["element"].as_u64(), Some(id));
    assert!(r["elements"].is_null());
    let all = shapes_on_layer(&s);
    assert_eq!(all.len(), 1);
    let st = all[0].2.clone().expect("stroked");
    assert_eq!((st.color, st.width), (anicraft_doc::Rgba::hex(0x123456), 4.0));
}

#[test]
fn ink_bottle_on_curved_raw_fill_restyles_and_outlines_smooth_loops() {
    let mut s = Session::new(anicraft_doc::Document::default());
    // Stroked raw ellipse: 1 fill + 1 closed curved stroke loop.
    run(&mut s, "draw.ellipse", json!({"x": 0, "y": 0, "w": 80, "h": 60, "fill": "#ff0000", "stroke": "#000000", "stroke_width": 2, "object": false}));
    assert_eq!(shapes_on_layer(&s).len(), 2);
    let r = run(&mut s, "paint.ink", json!({"x": 40, "y": 30, "color": "#123456", "width": 5}));
    assert!(r["element"].is_u64() && r["elements"].is_null(), "one stroke element changed: {r}");
    let all = shapes_on_layer(&s);
    assert_eq!(all.len(), 2, "no element added");
    assert!(all.iter().filter(|(_, f, _)| f.is_some()).all(|(_, _, st)| st.is_none()), "fill stays bare");
    assert!(all.iter().filter(|(_, f, _)| f.is_none()).all(|(_, _, st)| st.as_ref().is_some_and(|st| st.color == anicraft_doc::Rgba::hex(0x123456) && st.width == 5.0)));
    // Bare raw ellipse: gets a single raw curved stroke loop on top.
    run(&mut s, "draw.ellipse", json!({"x": 120, "y": 0, "w": 80, "h": 60, "fill": "#0000ff", "stroke": null, "object": false}));
    run(&mut s, "paint.ink", json!({"x": 160, "y": 30, "color": "#00aa00", "width": 3}));
    let all = shapes_on_layer(&s);
    assert_eq!(all.len(), 4, "two bare fills + two curved stroke loops");
    assert!(all.iter().filter(|(_, f, _)| f.is_some()).all(|(_, _, st)| st.is_none()));
    assert!(all.iter().any(|(_, f, st)| f.is_none() && st.as_ref().is_some_and(|st| st.color == anicraft_doc::Rgba::hex(0x00aa00) && st.width == 3.0)));
}

#[test]
fn dragging_keyframes_onto_another_layer() {
    let mut s = Session::default();
    let a = s.layer;
    run(&mut s, "timeline.insert_frame", json!({"frame": 0, "count": 19}));
    s.set_frame(5);
    run(&mut s, "timeline.insert_blank_keyframe", json!({"frame": 5}));
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10}));
    run(&mut s, "timeline.insert_blank_keyframe", json!({"frame": 10}));
    let b = anicraft_doc::LayerId(run(&mut s, "layer.new", json!({}))["layer"].as_u64().unwrap());
    // New layers go above the active one: b is row 0, a is row 1. Drag a's frames 6–10 up a row.
    let content = |s: &Session, l| s.doc.timeline(s.scene).layer(l).unwrap().keyframe_at(5).map_or(0, |k| k.elements.len());
    assert_eq!((content(&s, a), content(&s, b)), (1, 0));
    run(&mut s, "timeline.move_keyframes", json!({"layers": [a.0], "from": 5, "to": 9, "by": 0, "layer_by": -1}));
    assert_eq!((content(&s, a), content(&s, b)), (0, 1), "the artwork moved up");
    assert_eq!(s.doc.timeline(s.scene).layer(a).unwrap().end_frame(), 20, "the source keeps its frames, now empty");
    assert!(s.doc.timeline(s.scene).layer(b).unwrap().keyframe_at(12).is_some(), "the target keeps the frames after the landing range");
    // One undo step puts it all back.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!((content(&s, a), content(&s, b)), (1, 0));
    // With a frame shift too, and no layer there: an error, nothing changes.
    run(&mut s, "timeline.move_keyframes", json!({"layers": [a.0], "from": 5, "to": 9, "by": 3, "layer_by": -1}));
    assert!(s.doc.timeline(s.scene).layer(b).unwrap().keyframe_starting_at(8).is_some_and(|i| !s.doc.timeline(s.scene).layer(b).unwrap().keyframes[i].elements.is_empty()));
    assert!(s.execute("timeline.move_keyframes", &json!({"layers": [b.0], "from": 0, "to": 30, "by": 0, "layer_by": -1})).is_err());
    assert!(s.execute("timeline.move_keyframes", &json!({"layers": [a.0], "from": 0, "by": 0, "layer_by": "x"})).is_err());
}

#[test]
fn opening_an_xfl_folder_imports_it_untitled() {
    let dir = std::env::temp_dir().join(format!("anicraft-open-xfl-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("DOMDocument.xml"),
        r##"<DOMDocument width="320" height="240" frameRate="12"><timelines><DOMTimeline name="Scene 1"><layers><DOMLayer name="Art"><frames><DOMFrame index="0" duration="6"><elements>
        <DOMShape><fills><FillStyle index="1"><SolidColor color="#FF8800"/></FillStyle></fills><edges><Edge fillStyle1="1" edges="!0 0|2000 0|2000 2000|0 2000|0 0"/></edges></DOMShape>
        <DOMDynamicText name="title" width="200"><matrix><Matrix tx="20" ty="30"/></matrix><textRuns><DOMTextRun><characters>Hello</characters><textAttrs><DOMTextAttrs face="NoSuchFamilyAtAll-Bold" size="20" fillColor="#0000FF"/></textAttrs></DOMTextRun></textRuns></DOMDynamicText>
        </elements></DOMFrame></frames></DOMLayer></layers></DOMTimeline></timelines></DOMDocument>"##,
    )
    .unwrap();
    let mut s = Session::default();
    let v = run(&mut s, "file.open", json!({"path": dir.display().to_string()}));
    assert_eq!((s.doc.stage.width, s.doc.stage.fps), (320, 12.0));
    assert_eq!(s.doc.timeline(s.scene).layers[0].name, "Art");
    assert_eq!(s.doc.frame_count(), 6);
    assert!(v["report"].as_str().unwrap().contains("Runs in Test Movie: 1 dynamic text fields"), "{v}");
    assert!(s.path.is_none(), "imported documents are untitled: Save never writes over the original");
    assert!(s.execute("file.save", &json!({})).is_err());
    // It renders.
    let dl = s.display_list();
    assert!(dl.items.iter().any(|i| matches!(i.fill, Some(anicraft_doc::Paint::Solid(c)) if c == anicraft_doc::Rgba::hex(0xff8800))));
    // Text comes across as an editable text block when this computer has fonts (ADR 0014),
    // with the missing family named.
    if !anicraft_text::Fonts::get().families().is_empty() {
        assert!(v["report"].as_str().unwrap().contains("Fonts not on this computer"), "{v}");
        assert_eq!(v["missing_fonts"], json!(["No Such Family At All"]));
        let text = s.doc.timeline(s.scene).layers[0].keyframes[0].elements.iter().find(|e| matches!(e.kind, ElementKind::Text(_))).cloned().expect("a text element");
        assert_eq!(text.name, "title");
        assert!(dl.items.iter().any(|i| matches!(i.fill, Some(anicraft_doc::Paint::Solid(c)) if c == anicraft_doc::Rgba::hex(0x0000ff))), "the text renders");
        s.select_only([text.id]);
        run(&mut s, "text.edit", json!({"text": "Hello again"}));
        // Saved and opened again, it is the same text.
        let file = dir.join("imported.anicraft");
        run(&mut s, "file.save", json!({"path": file.display().to_string()}));
        let mut back = Session::default();
        run(&mut back, "file.open", json!({"path": file.display().to_string()}));
        let ElementKind::Text(t) = &back.doc.timeline(0).layers[0].keyframes[0].elements.iter().find(|e| e.id == text.id).unwrap().kind else { panic!("text") };
        assert_eq!((t.text.as_str(), t.size, t.bold), ("Hello again", 20.0, true));
        assert_eq!(t.kind(), anicraft_doc::TextKind::Dynamic, "a dynamic field stays one (ADR 0066)");
        assert_eq!((t.box_width, t.field.as_ref().map(|f| f.lines)), (200.0, Some(anicraft_doc::LineType::Single)));
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn animate_default_keys_map_to_the_same_commands() {
    // Muscle memory: Animate's default keys (as its documentation lists them) do the same here.
    let expected = [
        ("Ctrl+Z", "edit.undo"),
        ("Ctrl+Y", "edit.redo"),
        ("Ctrl+X", "edit.cut"),
        ("Ctrl+C", "edit.copy"),
        ("Ctrl+V", "edit.paste"),
        ("Ctrl+Shift+V", "edit.paste_in_place"),
        ("Ctrl+D", "edit.duplicate"),
        ("Ctrl+A", "edit.select_all"),
        ("Ctrl+Shift+A", "edit.deselect"),
        ("Delete", "edit.delete"),
        ("Backspace", "edit.delete"),
        ("F5", "timeline.insert_frame"),
        ("Shift+F5", "timeline.remove_frame"),
        ("F6", "timeline.insert_keyframe"),
        ("Shift+F6", "timeline.clear_keyframe"),
        ("F7", "timeline.insert_blank_keyframe"),
        ("Ctrl+Alt+X", "timeline.cut_frames"),
        ("Ctrl+Alt+C", "timeline.copy_frames"),
        ("Ctrl+Alt+V", "timeline.paste_frames"),
        (".", "timeline.next_frame"),
        (",", "timeline.prev_frame"),
        ("Shift+,", "timeline.first_frame"),
        ("Shift+.", "timeline.last_frame"),
        ("F8", "modify.convert_to_symbol"),
        ("Ctrl+F8", "library.new_symbol"),
        ("Ctrl+Enter", "control.test_movie"),
        ("Ctrl+B", "modify.break_apart"),
        ("Ctrl+Shift+Z", "modify.remove_transform"),
        ("Ctrl+Shift+9", "modify.rotate_cw"),
        ("Ctrl+Shift+7", "modify.rotate_ccw"),
        ("Ctrl+Shift+Up", "arrange.bring_to_front"),
        ("Ctrl+Up", "arrange.bring_forward"),
        ("Ctrl+Down", "arrange.send_backward"),
        ("Ctrl+Shift+Down", "arrange.send_to_back"),
        ("Ctrl+Alt+1", "align.left"),
        ("Ctrl+Alt+2", "align.hcenter"),
        ("Ctrl+Alt+3", "align.right"),
        ("Ctrl+Alt+4", "align.top"),
        ("Ctrl+Alt+5", "align.vcenter"),
        ("Ctrl+Alt+6", "align.bottom"),
        ("Ctrl+N", "file.new"),
        ("Ctrl+O", "file.open"),
        ("Ctrl+S", "file.save"),
        ("Ctrl+Shift+S", "file.save_as"),
    ];
    let cmds = commands();
    for (keys, id) in expected {
        let c = cmds.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("{id} missing"));
        let alias = SHORTCUT_ALIASES.iter().any(|(k, i)| *k == keys && *i == id);
        assert!(c.shortcut == Some(keys) || alias, "{id}: {:?}, expected {keys}", c.shortcut);
    }
    // No chord does two things.
    let mut all: Vec<&str> = cmds.iter().filter_map(|c| c.shortcut).chain(SHORTCUT_ALIASES.iter().map(|(k, _)| *k)).collect();
    all.sort_unstable();
    let n = all.len();
    all.dedup();
    assert_eq!(all.len(), n, "a key chord is bound twice");
}

#[test]
fn bring_forward_send_backward_and_remove_transform() {
    let mut s = Session::default();
    let ids: Vec<u64> = (0..3).map(|i| run(&mut s, "draw.rect", json!({"x": i * 10, "y": 0, "w": 50, "h": 50}))["element"].as_u64().unwrap()).collect();
    let order = |s: &Session| s.visible_elements().iter().map(|e| e.id.0).collect::<Vec<_>>();
    run(&mut s, "element.select", json!({"ids": [ids[0]]}));
    run(&mut s, "arrange.bring_forward", json!({}));
    assert_eq!(order(&s), vec![ids[1], ids[0], ids[2]], "one step up");
    run(&mut s, "arrange.bring_forward", json!({}));
    run(&mut s, "arrange.bring_forward", json!({}));
    assert_eq!(order(&s), vec![ids[1], ids[2], ids[0]], "stops at the top");
    run(&mut s, "arrange.send_backward", json!({}));
    assert_eq!(order(&s), vec![ids[1], ids[0], ids[2]]);
    // Remove Transform keeps the position, drops scale and rotation.
    run(&mut s, "element.set_transform", json!({"sx": 2, "rotation": 30}));
    let before = s.visible_elements().iter().find(|e| e.id.0 == ids[0]).unwrap().transform.translation();
    run(&mut s, "modify.remove_transform", json!({}));
    let t = s.visible_elements().iter().find(|e| e.id.0 == ids[0]).unwrap().transform;
    assert_eq!(t.m[..4], [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(t.translation(), before);
}

#[test]
fn masked_frames_round_trip_through_svg_onto_mask_layers() {
    // A drawing with a mask: a background, artwork under an ellipse mask, a layer on top.
    let mut src = Session::default();
    run(&mut src, "draw.rect", json!({"x": 0, "y": 0, "w": 640, "h": 360, "fill": "#20304a"}));
    run(&mut src, "layer.new", json!({"name": "Art"}));
    run(&mut src, "draw.rect", json!({"x": 100, "y": 60, "w": 400, "h": 240, "fill": "#ff6b4a"}));
    run(&mut src, "draw.star", json!({"cx": 300, "cy": 180, "outer": 150, "inner": 60, "points": 5, "fill": "#ffd54a"}));
    run(&mut src, "layer.new", json!({"name": "Mask"}));
    run(&mut src, "draw.ellipse", json!({"x": 180, "y": 80, "w": 260, "h": 200}));
    run(&mut src, "layer.toggle_mask", json!({}));
    run(&mut src, "layer.new", json!({"name": "Top"}));
    run(&mut src, "draw.rect", json!({"x": 20, "y": 20, "w": 60, "h": 60, "fill": "#66bb6a"}));
    let dir = std::env::temp_dir().join(format!("anicraft-svg-mask-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let svg = dir.join("masked.svg");
    std::fs::write(&svg, crate::cmds_file::frame_svg(&src.doc, 0)).unwrap();

    // Import it at the origin of an empty document of the same size.
    let mut s = Session::default();
    let before = s.doc.timeline(s.scene).layers.len();
    let v = run(&mut s, "file.import", json!({"path": svg.display().to_string(), "x": 0, "y": 0}));
    assert_eq!((v["masks"].as_u64(), v["layers"].as_u64()), (Some(1), Some(5)), "{v}");
    let tl = s.doc.timeline(s.scene);
    use anicraft_doc::LayerKind;
    let kinds: Vec<(LayerKind, usize)> = tl.layers.iter().take(5).map(|l| (l.kind, tl.depth(tl.layers.iter().position(|x| x.id == l.id).unwrap()))).collect();
    assert_eq!(kinds, [(LayerKind::Folder, 0), (LayerKind::Normal, 1), (LayerKind::Mask, 1), (LayerKind::Normal, 2), (LayerKind::Normal, 1)], "folder › top art, mask › masked art, background");
    assert_eq!(tl.layers[0].name, "masked");
    assert_eq!(tl.layers.len(), before + 5);
    assert_eq!(s.selection.len(), 2, "the top layer's artwork (exported as a fill and a stroke) is selected");

    // The same picture comes back.
    let a = anicraft_render::render_frame(&src.doc, 0, 0.5).unwrap().to_rgba8();
    let b = anicraft_render::render_frame(&s.doc, 0, 0.5).unwrap().to_rgba8();
    let worst = a.iter().zip(&b).map(|(x, y)| (i32::from(*x) - i32::from(*y)).unsigned_abs()).max().unwrap();
    let mean = a.iter().zip(&b).map(|(x, y)| (i32::from(*x) - i32::from(*y)).unsigned_abs() as f64).sum::<f64>() / a.len() as f64;
    assert!(mean < 0.01 && worst <= 2, "mean {mean:.3}, worst {worst} of 255");
    // Exporting the import again gives the same masks.
    assert_eq!(crate::cmds_file::frame_svg(&s.doc, 0).matches("<clipPath").count(), 1);

    // One undo step removes the folder and all its layers.
    s.undo().unwrap();
    assert_eq!(s.doc.timeline(s.scene).layers.len(), before);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn soft_masks_round_trip_through_svg_onto_soft_mask_layers() {
    // A grey ellipse as a luminance mask (ADR 0070) over an orange rect, on a dark background.
    let mut src = Session::default();
    run(&mut src, "draw.rect", json!({"x": 0, "y": 0, "w": 640, "h": 360, "fill": "#20304a"}));
    run(&mut src, "layer.new", json!({"name": "Art"}));
    run(&mut src, "draw.rect", json!({"x": 100, "y": 60, "w": 400, "h": 240, "fill": "#ff6b4a"}));
    run(&mut src, "layer.new", json!({"name": "Mask"}));
    run(&mut src, "draw.ellipse", json!({"x": 180, "y": 80, "w": 260, "h": 200, "fill": "#808080", "stroke": null}));
    run(&mut src, "layer.toggle_mask", json!({}));
    run(&mut src, "layer.set_mask", json!({"mask": "luminance"}));
    // The middle shows half the orange (grey #808080 is 0.502 bright) over the background.
    let pm = anicraft_render::render_frame(&src.doc, 0, 1.0).unwrap();
    let px = pm.pixel(310, 180).unwrap();
    let k = 128.0 / 255.0;
    let want = [k * 1.0 + (1.0 - k) * 0x20 as f32 / 255.0, k * 0x6b as f32 / 255.0 + (1.0 - k) * 0x30 as f32 / 255.0];
    assert!((px[0] - want[0]).abs() < 2e-3 && (px[1] - want[1]).abs() < 2e-3, "{px:?} vs {want:?}");
    let svg_text = crate::cmds_file::frame_svg(&src.doc, 0);
    assert!(svg_text.contains("<mask id=\"c0\"") && !svg_text.contains("mask-type"), "{svg_text}");

    let dir = std::env::temp_dir().join(format!("anicraft-svg-soft-mask-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let svg = dir.join("soft.svg");
    std::fs::write(&svg, &svg_text).unwrap();
    let mut s = Session::default();
    let v = run(&mut s, "file.import", json!({"path": svg.display().to_string(), "x": 0, "y": 0}));
    assert_eq!(v["masks"].as_u64(), Some(1), "{v}");
    let tl = s.doc.timeline(s.scene);
    let mask = tl.layers.iter().find(|l| l.kind == anicraft_doc::LayerKind::Mask).unwrap();
    assert_eq!(mask.mask_mode, anicraft_doc::MaskMode::Luminance);
    let mask_id = mask.id;
    // The same picture comes back, and exports the same mask again.
    let a = anicraft_render::render_frame(&src.doc, 0, 0.5).unwrap().to_rgba8();
    let b = anicraft_render::render_frame(&s.doc, 0, 0.5).unwrap().to_rgba8();
    let worst = a.iter().zip(&b).map(|(x, y)| (i32::from(*x) - i32::from(*y)).unsigned_abs()).max().unwrap();
    let mean = a.iter().zip(&b).map(|(x, y)| (i32::from(*x) - i32::from(*y)).unsigned_abs() as f64).sum::<f64>() / a.len() as f64;
    assert!(mean < 0.01 && worst <= 2, "mean {mean:.3}, worst {worst} of 255");
    assert_eq!(crate::cmds_file::frame_svg(&s.doc, 0).matches("<mask ").count(), 1);
    // As an alpha mask the opaque grey ellipse reveals fully: it comes back as a plain mask.
    run(&mut s, "layer.select", json!({"layer": mask_id.0}));
    run(&mut s, "layer.set_mask", json!({"mask": "alpha"}));
    std::fs::write(&svg, crate::cmds_file::frame_svg(&s.doc, 0)).unwrap();
    let mut t = Session::default();
    run(&mut t, "file.import", json!({"path": svg.display().to_string(), "x": 0, "y": 0}));
    let tl = t.doc.timeline(t.scene);
    assert_eq!(tl.layers.iter().find(|l| l.kind == anicraft_doc::LayerKind::Mask).unwrap().mask_mode, anicraft_doc::MaskMode::Coverage);
    let a = anicraft_render::render_frame(&s.doc, 0, 0.5).unwrap().to_rgba8();
    let b = anicraft_render::render_frame(&t.doc, 0, 0.5).unwrap().to_rgba8();
    assert!(a.iter().zip(&b).all(|(x, y)| (i32::from(*x) - i32::from(*y)).abs() <= 2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_soft_mask_and_text_path_fixture_imports_with_its_goldens() {
    // crates/svg/fixtures/soft-masks-text-paths.svg (ADR 0070): pixel values worked out from
    // the drawing itself.
    let dir = std::env::temp_dir().join(format!("anicraft-svg-fixture-0070-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let svg = dir.join("fixture.svg");
    std::fs::write(&svg, include_str!("../../svg/fixtures/soft-masks-text-paths.svg")).unwrap();
    let mut s = Session::default();
    run(&mut s, "file.new", json!({"width": 200, "height": 100}));
    run(&mut s, "file.import", json!({"path": svg.display().to_string(), "x": 0, "y": 0}));
    let tl = s.doc.timeline(s.scene);
    let mut modes: Vec<anicraft_doc::MaskMode> = tl.layers.iter().filter(|l| l.kind == anicraft_doc::LayerKind::Mask).map(|l| l.mask_mode).collect();
    modes.sort_by_key(|m| m.key());
    assert_eq!(modes, [anicraft_doc::MaskMode::Alpha, anicraft_doc::MaskMode::Luminance]);
    let pm = anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap();
    let px = |x, y| pm.pixel(x, y).unwrap();
    // Alpha mask: red fades out left to right, x 25 → 1 − 25.5 / 100.
    for (x, y) in [(25u32, 10u32), (75, 10)] {
        let want = 1.0 - (x as f32 + 0.5) / 100.0;
        assert!((px(x, y)[0] - want).abs() < 6e-3 && px(x, y)[1] < 1e-3, "({x}, {y}): {:?} vs {want}", px(x, y));
    }
    // Luminance mask: #808080 shows 128 / 255 of the green.
    assert!((px(150, 95)[1] - 128.0 / 255.0).abs() < 3e-3 && px(150, 95)[0] < 1e-3, "{:?}", px(150, 95));
    // The text follows the arc, centred on it, when this computer has fonts.
    if !anicraft_text::Fonts::get().families().is_empty() {
        let els: Vec<std::sync::Arc<anicraft_doc::Element>> = s.timeline().layers.iter().filter_map(|l| anicraft_doc::evaluate_layer_elements(l, 0)).flat_map(|(_, e)| e.into_owned()).collect();
        let text = els.into_iter().find_map(|e| match &e.kind {
            anicraft_doc::ElementKind::Text(t) => Some((e.transform, t.clone())),
            _ => None,
        });
        let (xf, t) = text.expect("the text");
        assert_eq!(t.text, "on the arc");
        let on = t.on_path.as_ref().expect("on its path");
        assert!(t.align == anicraft_doc::TextAlign::Center && on.offset > 50.0);
        let b = t.outline.bounds().transformed(&xf);
        assert!((b.center().x - 100.0).abs() < 4.0 && b.min.y > 20.0 && b.max.y < 70.0, "{b:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn imported_svg_text_is_editable_text() {
    if anicraft_text::Fonts::get().families().is_empty() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("anicraft-svg-text-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let svg = dir.join("title.svg");
    std::fs::write(&svg, r##"<svg width="300" height="80"><text x="150" y="50" text-anchor="middle" font-family="Zz Not Installed" font-size="32" fill="#ff0000">Title</text><rect width="10" height="10"/></svg>"##).unwrap();
    let mut s = Session::default();
    let v = run(&mut s, "file.import", json!({"path": svg.display().to_string()}));
    assert_eq!((v["texts"].as_u64(), v["elements"].as_u64(), v["layers"].as_u64()), (Some(1), Some(2), Some(1)));
    assert_eq!(v["missing_fonts"], json!(["Zz Not Installed"]));
    assert!(v["report"].as_str().unwrap().contains("Fonts not on this computer"));
    let text = s.visible_elements().into_iter().find(|e| matches!(e.kind, anicraft_doc::ElementKind::Text(_))).unwrap();
    run(&mut s, "element.select", json!({"ids": [text.id.0]}));
    run(&mut s, "text.edit", json!({"text": "Longer title"}));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mask_layers_reveal_hide_pick_and_move_as_a_group() {
    let mut s = Session::default();
    let art = s.layer;
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 200, "h": 200}));
    let mask = run(&mut s, "layer.new", json!({"name": "Mask"}))["layer"].as_u64().map(LayerId).unwrap();
    run(&mut s, "draw.rect", json!({"x": 50, "y": 50, "w": 20, "h": 20}));
    let r = run(&mut s, "layer.toggle_mask", json!({}));
    assert_eq!(r["type"], "mask");
    assert_eq!(s.doc.timeline(s.scene).layer(art).unwrap().parent, Some(mask), "the layer under it is masked");

    // Only the mask's area shows, and only it can be picked.
    let px = |s: &Session, x, y| anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap().pixel(x, y).unwrap();
    let bg = px(&s, 500, 500);
    assert_eq!(px(&s, 10, 10), bg, "masked away");
    assert_ne!(px(&s, 60, 60), bg, "revealed");
    // A new mask is locked, as Animate leaves it (#429): its edge stays off the stage and its
    // shapes can't be picked until it is unlocked.
    assert_eq!(r["locked"], true);
    assert!(s.timeline().layer(mask).is_some_and(|l| l.locked));
    assert_eq!(s.hit_test(Vec2::new(10.0, 10.0), 0.0), None);
    assert_eq!(s.hit_test(Vec2::new(60.0, 60.0), 0.0).map(|(l, _)| l), Some(art));

    // A layer added above a masked layer is masked too; the mask moves with its group.
    run(&mut s, "layer.select", json!({"layer": art.0}));
    let extra = run(&mut s, "layer.new", json!({}))["layer"].as_u64().map(LayerId).unwrap();
    assert_eq!(s.doc.timeline(s.scene).layer(extra).unwrap().parent, Some(mask));
    let top = run(&mut s, "layer.new", json!({"name": "Top"}))["layer"].as_u64().map(LayerId).unwrap();
    run(&mut s, "layer.move_up", json!({"layer": top.0}));
    let names = |s: &Session| s.doc.timeline(s.scene).layers.iter().map(|l| l.id).collect::<Vec<_>>();
    // `Top` was added inside the group too (above `extra`); moving it up leaves the group.
    assert_eq!(s.doc.timeline(s.scene).layer(top).unwrap().parent, None);
    assert_eq!(names(&s), vec![top, mask, extra, art]);
    run(&mut s, "layer.move_up", json!({"layer": mask.0}));
    assert_eq!(names(&s), vec![mask, extra, art, top], "the whole group moved above Top");
    run(&mut s, "layer.move_down", json!({"layer": mask.0}));
    assert_eq!(names(&s), vec![top, mask, extra, art]);
    // Moving the last masked layer up past its mask frees it; undo puts it back.
    run(&mut s, "layer.move_up", json!({"layer": extra.0}));
    assert_eq!(s.doc.timeline(s.scene).layer(extra).unwrap().parent, None);
    s.undo().unwrap();
    assert_eq!(s.doc.timeline(s.scene).layer(extra).unwrap().parent, Some(mask));

    // `masked` needs a mask above; unknown types are refused.
    assert!(s.execute("layer.set_type", &json!({"type": "masked", "layer": top.0})).is_err());
    assert!(s.execute("layer.set_type", &json!({"type": "wobbly"})).is_err());
    // Turning the mask off frees its layers; deleting a mask does the same.
    run(&mut s, "layer.toggle_mask", json!({"layer": mask.0}));
    assert!(s.doc.timeline(s.scene).layers.iter().all(|l| l.parent.is_none()));
    assert_ne!(px(&s, 10, 10), bg, "everything shows again");
    s.undo().unwrap();
    run(&mut s, "layer.delete", json!({"layer": mask.0, "confirm": true}));
    assert!(s.doc.timeline(s.scene).layers.iter().all(|l| l.parent.is_none()));
}
#[test]
fn create_shape_tween_morphs_and_keeps_the_easing() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 100}));
    run(&mut s, "timeline.goto", json!({"frame": 9}));
    run(&mut s, "timeline.insert_blank_keyframe", json!({}));
    run(&mut s, "draw.star", json!({"cx": 300, "cy": 50, "outer": 50, "inner": 20, "points": 5}));
    run(&mut s, "timeline.goto", json!({"frame": 0}));
    run(&mut s, "timeline.create_tween", json!({"easing": "ease-in"}));
    let v = run(&mut s, "timeline.create_shape_tween", json!({}));
    assert_eq!(v["kind"], "shape");
    let t = s.active_layer().unwrap().keyframes[0].tween.clone().unwrap();
    assert_eq!(t.kind, anicraft_doc::TweenKind::Shape);
    assert_ne!(t.easing, anicraft_doc::Easing::Linear, "switching kinds keeps the easing");
    // Midway the shape has moved off the square.
    let item = &anicraft_doc::evaluate(&s.doc, 5).items[0];
    let mid = item.path.bounds().transformed(&item.transform);
    assert!(mid.max.x > 110.0, "{mid:?}");
    s.undo().unwrap();
    assert_eq!(s.active_layer().unwrap().keyframes[0].tween.clone().unwrap().kind, anicraft_doc::TweenKind::Classic);
}

/// The flattened outlines of `items` (stage space), as line segments.
fn outline_segments<'a>(items: impl Iterator<Item = &'a anicraft_doc::DisplayItem>) -> Vec<(Vec2, Vec2)> {
    let mut segs = Vec::new();
    for it in items {
        for pl in it.path.flatten(&it.transform, 0.05) {
            segs.extend(pl.points.windows(2).map(|w| (w[0], w[1])));
            if let (true, Some(&a), Some(&b)) = (pl.closed, pl.points.last(), pl.points.first()) {
                segs.push((a, b));
            }
        }
    }
    segs
}

/// How far `p` is from the nearest of `segs`.
fn distance_to(segs: &[(Vec2, Vec2)], p: Vec2) -> f32 {
    segs.iter()
        .map(|&(a, b)| {
            let ab = b - a;
            let t = if ab.dot(ab) > 0.0 { ((p - a).dot(ab) / ab.dot(ab)).clamp(0.0, 1.0) } else { 0.0 };
            p.distance(a + ab * t)
        })
        .fold(f32::INFINITY, f32::min)
}

#[test]
fn shape_tweens_carry_the_stroke_round_shapes_with_more_or_fewer_sides() {
    // Issue #119. A stroked triangle into a stroked hexagon and back (raw shapes: Merge Drawing
    // makes one stroke piece per side, 3 and 6 of them). In between, the stroke must follow the
    // whole morphing fill outline: no side left bare, no line left standing off it.
    let mut s = Session::default();
    let polygon = |s: &mut Session, sides: u32| {
        let inner = 60.0 * (std::f32::consts::PI / sides as f32).cos(); // on the edges: a polygon
        run(s, "draw.star", json!({"cx": 100, "cy": 100, "outer": 60, "inner": inner, "points": sides, "fill": "#ff0000", "stroke": "#000000", "stroke_width": 2, "object": false}));
    };
    polygon(&mut s, 3);
    let strokes = |s: &Session| s.active_layer().unwrap().keyframes.last().unwrap().elements.iter().filter(|e| matches!(&e.kind, ElementKind::Shape(sh) if sh.fill.is_none())).count();
    assert_eq!(strokes(&s), 3, "one stroke piece per side");
    run(&mut s, "timeline.goto", json!({"frame": 10}));
    run(&mut s, "timeline.insert_blank_keyframe", json!({}));
    polygon(&mut s, 6);
    assert_eq!(strokes(&s), 6);
    run(&mut s, "timeline.goto", json!({"frame": 20}));
    run(&mut s, "timeline.insert_blank_keyframe", json!({}));
    polygon(&mut s, 3);
    for frame in [0, 10] {
        run(&mut s, "timeline.create_shape_tween", json!({"frame": frame}));
    }
    for frame in [3, 5, 8, 13, 15, 18] {
        let list = anicraft_doc::evaluate(&s.doc, frame);
        let fill = outline_segments(list.items.iter().filter(|i| i.fill.is_some()));
        let stroke = outline_segments(list.items.iter().filter(|i| i.stroke.is_some()));
        assert!(!fill.is_empty() && !stroke.is_empty(), "frame {frame}");
        // Every point of the fill's outline has the stroke on it, and every point of the stroke
        // lies on the outline.
        let bare = fill.iter().flat_map(|&(a, b)| (0..=8).map(move |k| a.lerp(b, k as f32 / 8.0))).map(|p| distance_to(&stroke, p)).fold(0.0, f32::max);
        let stray = stroke.iter().flat_map(|&(a, b)| (0..=8).map(move |k| a.lerp(b, k as f32 / 8.0))).map(|p| distance_to(&fill, p)).fold(0.0, f32::max);
        assert!(bare < 0.5, "frame {frame}: part of the outline is {bare} from the stroke");
        assert!(stray < 0.5, "frame {frame}: a stroke is {stray} off the outline");
    }
}

#[test]
fn scenes_play_in_order_edit_separately_and_survive_save_and_undo() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10}));
    run(&mut s, "timeline.insert_frame", json!({"count": 4})); // scene 1: 5 frames
    let v = run(&mut s, "scene.new", json!({}));
    assert_eq!((v["scene"].as_u64(), v["name"].as_str()), (Some(1), Some("Scene 2")));
    assert_eq!(s.frame_count(), 1, "the new scene starts empty, with one layer");
    assert!(s.visible_elements().is_empty());
    run(&mut s, "draw.ellipse", json!({"x": 0, "y": 0, "w": 20, "h": 20}));
    run(&mut s, "timeline.insert_frame", json!({"count": 2})); // scene 2: 3 frames
    // The movie is both scenes in order; the editor shows one scene.
    assert_eq!(s.doc.frame_count(), 8);
    assert_eq!(s.doc.locate(6), (1, 1));
    let kind = |f| anicraft_doc::evaluate(&s.doc, f).items.len();
    assert_eq!((kind(4), kind(5)), (1, 1));
    assert_ne!(anicraft_doc::evaluate(&s.doc, 4).items[0].path, anicraft_doc::evaluate(&s.doc, 5).items[0].path, "frame 6 of the movie is scene 2");
    // Navigation.
    run(&mut s, "scene.prev", json!({}));
    assert_eq!((s.scene, s.frame_count()), (0, 5));
    run(&mut s, "scene.next", json!({}));
    assert_eq!(s.scene, 1);
    // Duplicating copies the artwork with fresh ids, so picking stays unambiguous.
    run(&mut s, "scene.duplicate", json!({}));
    assert_eq!((s.scene, s.doc.scenes[2].name.as_str()), (2, "Scene 2 copy"));
    let ids = |i: usize| s.doc.timeline(i).layers.iter().flat_map(|l| l.keyframes.iter().flat_map(|k| k.elements.iter().map(|e| e.id))).collect::<Vec<_>>();
    assert!(ids(2).iter().all(|id| !ids(1).contains(id)));
    // Save and load keep the scenes; a sequence export covers the whole movie.
    let dir = std::env::temp_dir().join(format!("anicraft-scenes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("two.anicraft");
    run(&mut s, "file.save", json!({"path": path.display().to_string()}));
    let mut t = Session::default();
    run(&mut t, "file.open", json!({"path": path.display().to_string()}));
    assert_eq!(t.doc.scenes.iter().map(|sc| sc.name.as_str()).collect::<Vec<_>>(), ["Scene 1", "Scene 2", "Scene 2 copy"]);
    let v = run(&mut t, "file.export_png_sequence", json!({"dir": dir.join("seq").display().to_string(), "scale": 0.05}));
    assert_eq!(v["frames"], 11);
    // Deleting a scene with artwork asks first (undoable), and undo brings it back.
    assert!(s.confirmation("scene.delete", &json!({})).is_some_and(|c| !c.irreversible));
    run(&mut s, "scene.delete", json!({}));
    assert_eq!((s.doc.scenes.len(), s.scene), (2, 1));
    s.undo().unwrap();
    assert_eq!((s.doc.scenes.len(), s.scene), (3, 2), "undo returns to the restored scene");
    // Reorder and rename.
    run(&mut s, "scene.move_up", json!({}));
    assert_eq!((s.scene, s.doc.scenes[1].name.as_str()), (1, "Scene 2 copy"));
    run(&mut s, "scene.rename", json!({"name": "Ending"}));
    assert_eq!(s.doc.scenes[1].name, "Ending");
    assert!(s.execute("scene.rename", &json!({"name": " "})).is_err());
    assert!(s.execute("scene.select", &json!({"scene": 99})).is_err());
    // The last scene can't be deleted.
    let mut one = Session::default();
    assert!(one.execute("scene.delete", &json!({})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn files_from_before_scenes_open_as_one_scene() {
    let v2 = r#"{"format":"anicraft","version":2,"paths":["M0 0L5 0L5 5Z"],"document":{"timeline":{"layers":[{"id":1,"name":"Art","keyframes":[{"start":0,"duration":3,"elements":[{"id":2,"kind":{"Shape":{"path":0,"fill":{"Solid":{"r":1,"g":0,"b":0,"a":1}}}}}]}]}]},"next_id":3}}"#;
    let d = crate::format::from_json(v2).unwrap();
    assert_eq!(d.scenes.len(), 1);
    assert_eq!(d.scenes[0].name, "Scene 1");
    assert_eq!(d.frame_count(), 3);
    assert_eq!(anicraft_doc::evaluate(&d, 0).items.len(), 1);
}

#[test]
fn layer_folders_hold_hide_lock_move_and_delete_their_layers() {
    let mut s = Session::default();
    let art = s.layer;
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 50, "h": 50}));
    let bg = run(&mut s, "layer.new", json!({"name": "Background"}))["layer"].as_u64().map(LayerId).unwrap();
    // Background sits above Layer 1; move it below so the order is: Layer 1, Background.
    run(&mut s, "layer.move_down", json!({"layer": bg.0}));
    run(&mut s, "layer.select", json!({"layer": art.0}));
    let folder = run(&mut s, "layer.new_folder", json!({}))["layer"].as_u64().map(LayerId).unwrap();
    let tl = |s: &Session| s.doc.timeline(s.scene).clone();
    let names = |s: &Session| tl(s).layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&s), ["Folder 1", "Layer 1", "Background"]);
    assert!(tl(&s).layers[0].keyframes.is_empty(), "a folder has no frames");
    // A new folder is empty; a layer moved in under it goes inside.
    assert_eq!(tl(&s).layers[1].parent, None);
    run(&mut s, "layer.move_up", json!({"layer": art.0}));
    run(&mut s, "layer.move_down", json!({"layer": art.0}));
    assert_eq!(tl(&s).layers[1].parent, Some(folder), "moved in under the folder: inside it");
    assert_eq!(tl(&s).depth(1), 1);

    // A hidden folder hides what's in it; a locked folder locks it.
    let items = |s: &Session| anicraft_doc::evaluate_scene(&s.doc, s.scene, 0).items.len();
    assert_eq!(items(&s), 1);
    run(&mut s, "layer.toggle_visible", json!({"layer": folder.0}));
    assert_eq!(items(&s), 0);
    run(&mut s, "layer.toggle_visible", json!({"layer": folder.0}));
    run(&mut s, "layer.toggle_lock", json!({"layer": folder.0}));
    assert_eq!(s.hit_test(Vec2::new(10.0, 10.0), 0.0), None, "locked by its folder");
    run(&mut s, "layer.select", json!({"layer": art.0}));
    assert!(s.execute("draw.rect", &json!({"x": 0, "y": 0, "w": 5, "h": 5})).is_err());
    run(&mut s, "layer.toggle_lock", json!({"layer": folder.0}));
    // Nothing draws on a folder, and frame commands refuse it.
    run(&mut s, "layer.select", json!({"layer": folder.0}));
    assert!(s.execute("draw.rect", &json!({"x": 0, "y": 0, "w": 5, "h": 5})).is_err());
    assert!(s.execute("timeline.insert_frame", &json!({})).is_err());

    // The folder moves with its contents, past a whole sibling.
    run(&mut s, "layer.move_down", json!({"layer": folder.0}));
    assert_eq!(names(&s), ["Background", "Folder 1", "Layer 1"]);
    assert_eq!(tl(&s).layers[2].parent, Some(folder));
    run(&mut s, "layer.move_up", json!({"layer": folder.0}));
    assert_eq!(names(&s), ["Folder 1", "Layer 1", "Background"]);

    // A mask inside the folder; turning it back into a normal layer keeps both in the folder.
    run(&mut s, "layer.select", json!({"layer": art.0}));
    let spot = run(&mut s, "layer.new", json!({"name": "Spot"}))["layer"].as_u64().map(LayerId).unwrap();
    assert_eq!(tl(&s).layer(spot).unwrap().parent, Some(folder), "added inside the folder");
    run(&mut s, "layer.toggle_mask", json!({"layer": spot.0}));
    assert_eq!(tl(&s).layer(art).unwrap().parent, Some(spot), "masked by the mask in the folder");
    run(&mut s, "layer.toggle_mask", json!({"layer": spot.0}));
    assert_eq!((tl(&s).layer(art).unwrap().parent, tl(&s).layer(spot).unwrap().parent), (Some(folder), Some(folder)));

    // Moving the first layer up and out of the folder.
    run(&mut s, "layer.move_up", json!({"layer": spot.0}));
    assert_eq!(names(&s), ["Spot", "Folder 1", "Layer 1", "Background"]);
    assert_eq!(tl(&s).layer(spot).unwrap().parent, None);

    // Deleting a folder takes its contents (it asks first), and undo brings them back.
    let c = s.confirmation("layer.delete", &json!({"layer": folder.0})).expect("asks");
    assert!(!c.irreversible && c.message.contains("1 layer"));
    let v = run(&mut s, "layer.delete", json!({"layer": folder.0}));
    assert_eq!(v["layers"], 2);
    assert_eq!(names(&s), ["Spot", "Background"]);
    s.undo().unwrap();
    assert_eq!(names(&s), ["Spot", "Folder 1", "Layer 1", "Background"]);
    // Folders save and load.
    let back = crate::format::from_json(&crate::format::to_json(&s.doc).unwrap()).unwrap();
    assert_eq!(back.timeline(0).layers[1].kind, anicraft_doc::LayerKind::Folder);
    assert_eq!(back.timeline(0).layers[2].parent, Some(folder));
    // A folder never becomes another kind of layer.
    assert!(s.execute("layer.set_type", &json!({"layer": folder.0, "type": "normal"})).is_err());
}

#[test]
fn add_motion_guide_steers_the_tween_and_stays_out_of_exports() {
    let mut s = Session::default();
    let art = s.layer;
    run(&mut s, "draw.ellipse", json!({"x": -10, "y": -10, "w": 20, "h": 20}));
    run(&mut s, "timeline.goto", json!({"frame": 9}));
    run(&mut s, "timeline.insert_keyframe", json!({}));
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "element.translate", json!({"dx": 200, "dy": 0}));
    run(&mut s, "timeline.goto", json!({"frame": 0}));
    run(&mut s, "timeline.create_tween", json!({}));
    // Add the guide and draw an arch on it: up from (0,0) over to (200,0).
    let v = run(&mut s, "layer.add_motion_guide", json!({"layer": art.0}));
    let guide = LayerId(v["guide"].as_u64().unwrap());
    assert_eq!(s.layer, guide, "the new guide is active, ready to draw on");
    assert_eq!(s.doc.timeline(s.scene).layer(art).unwrap().parent, Some(guide));
    run(&mut s, "draw.path", json!({"d": "M0 0 C0 -150 200 -150 200 0"}));
    let y_at = |s: &Session, f| anicraft_doc::evaluate_scene(&s.doc, s.scene, f).items.iter().find(|i| i.layer == art).unwrap().transform.translation().y;
    assert!(y_at(&s, 5) < -60.0, "midway the ball is up on the arch: {}", y_at(&s, 5));
    // The guide line shows for editing but never in a rendered frame.
    let px = |s: &Session, x, y| anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap().pixel(x, y).unwrap();
    assert_eq!(px(&s, 100, 300), px(&s, 600, 600), "no trace of the guide stroke in output");
    // Orient to path, and the guided type.
    run(&mut s, "layer.select", json!({"layer": art.0}));
    assert_eq!(run(&mut s, "timeline.set_orient", json!({"orient": true}))["orient"], true);
    assert!(s.active_layer().unwrap().keyframes[0].tween.clone().unwrap().orient);
    assert_eq!(run(&mut s, "layer.set_type", json!({"type": "normal"}))["type"], "normal");
    assert_eq!(run(&mut s, "layer.set_type", json!({"type": "guided"}))["type"], "guided");
    // A masked layer can't also follow a guide.
    let mask = run(&mut s, "layer.new", json!({"name": "M"}))["layer"].as_u64().unwrap();
    run(&mut s, "layer.toggle_mask", json!({"layer": mask}));
    let masked = s.doc.timeline(s.scene).layers.iter().find(|l| l.parent == Some(LayerId(mask))).map(|l| l.id);
    let masked = masked.expect("the mask took the layer below it");
    assert!(s.execute("layer.add_motion_guide", &json!({"layer": masked.0})).is_err());
    // Undo takes back one step at a time: here, the mask.
    let n = s.doc.timeline(s.scene).layers.len();
    s.undo().unwrap();
    assert_eq!(s.doc.timeline(s.scene).layers.len(), n);
    assert!(s.doc.timeline(s.scene).layers.iter().all(|l| l.kind != anicraft_doc::LayerKind::Mask));
}

#[test]
fn sprite_sheet_export_lays_frames_in_a_grid_with_a_frame_map() {
    let dir = std::env::temp_dir().join(format!("anicraft-sheet-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sheet = dir.join("ball.png");
    let _ = std::fs::remove_file(&sheet);
    let _ = std::fs::remove_file(dir.join("ball.json"));
    let mut s = Session::new(sample::demo());
    let p = json!({"path": sheet.display().to_string(), "from": 0, "to": 4, "scale": 0.1, "padding": 2});
    let v = run(&mut s, "file.export_sprite_sheet", p.clone());
    // 5 frames of 128×72 in 3 columns × 2 rows, 2 px apart.
    assert_eq!((v["columns"].as_u64(), v["rows"].as_u64()), (Some(3), Some(2)));
    assert_eq!((v["width"].as_u64(), v["height"].as_u64()), (Some(3 * 128 + 4), Some(2 * 72 + 2)));
    let map: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("ball.json")).unwrap()).unwrap();
    let frames = map["frames"].as_object().unwrap();
    assert_eq!(frames.len(), 5);
    assert_eq!(frames["ball_0005"]["frame"], json!({"x": 130, "y": 74, "w": 128, "h": 72}));
    assert_eq!(map["meta"]["image"], "ball.png");
    let total: u64 = frames.values().map(|f| f["duration"].as_u64().unwrap()).sum();
    assert!((200..=220).contains(&total), "5 frames at 24 fps ≈ 208 ms: {total}");
    // The PNG is that size, transparent between frames, and each cell matches a plain render.
    let img = craft_image_codecs::decode_as(craft_image_codecs::Format::Png, &std::fs::read(&sheet).unwrap()).unwrap();
    assert_eq!(img.dimensions(), (388, 146));
    let buf = img.to_rgba8();
    let at = |x: usize, y: usize| buf[(y * 388 + x) * 4 + 3];
    assert_eq!(at(129, 10), 0, "the padding is transparent");
    // Replacing either file asks first; an impossible sheet is refused.
    assert!(s.execute("file.export_sprite_sheet", &p).is_err());
    assert!(s.execute("file.export_sprite_sheet", &json!({"path": dir.join("huge.png").display().to_string(), "scale": 8})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn symbol_type_and_graphic_looping_commands() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10}));
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "modify.convert_to_symbol", json!({"name": "Box"}));
    let v = run(&mut s, "symbol.set_kind", json!({"kind": "movie_clip"}));
    assert_eq!(v["kind"], "MovieClip");
    assert_eq!(s.doc.library[0].kind, anicraft_doc::SymbolKind::MovieClip);
    assert!(s.execute("symbol.set_kind", &json!({"kind": "sprite"})).is_err());
    run(&mut s, "symbol.set_kind", json!({"kind": "graphic"}));
    run(&mut s, "element.set_loop", json!({"loop": "single_frame", "first_frame": 3}));
    let el = s.visible_elements()[0].clone();
    assert!(matches!(el.kind, ElementKind::Symbol { loop_mode: anicraft_doc::LoopMode::SingleFrame, first_frame: 3, .. }));
    assert!(s.execute("element.set_loop", &json!({})).is_err());
    assert!(s.execute("element.set_loop", &json!({"loop": "sometimes"})).is_err());
    // Undo restores the previous looping in one step.
    s.undo().unwrap();
    assert!(matches!(s.visible_elements()[0].kind, ElementKind::Symbol { loop_mode: anicraft_doc::LoopMode::Loop, first_frame: 0, .. }));
    // Shapes have no looping.
    run(&mut s, "draw.ellipse", json!({"x": 50, "y": 50, "w": 10, "h": 10}));
    assert!(s.execute("element.set_loop", &json!({"loop": "loop"})).is_err());
}

#[test]
fn video_export_streams_frames_to_ffmpeg_or_explains_how_to_get_it() {
    let dir = std::env::temp_dir().join(format!("anicraft-video-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new(sample::demo());
    // Without ffmpeg: a clear message, no file.
    let missing = dir.join("none.webm");
    let e = s.execute("file.export_video", &json!({"path": missing.display().to_string(), "ffmpeg": dir.join("no-such-ffmpeg").display().to_string(), "to": 2, "scale": 0.1})).unwrap_err();
    assert!(e.to_string().contains("ffmpeg"), "{e}");
    assert!(!missing.exists());
    assert!(s.execute("file.export_video", &json!({"path": dir.join("x.avi").display().to_string()})).is_err(), "only .mp4 and .webm");
    // With an ffmpeg (on the PATH or in ANICRAFT_FFMPEG), real files; skipped where there is none.
    let program = std::env::var("ANICRAFT_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
    let have = std::process::Command::new(&program).arg("-version").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|st| st.success());
    if !have {
        eprintln!("no ffmpeg here: only the missing-ffmpeg path was tested");
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    for (name, magic_at, magic) in [("clip.webm", 0usize, &[0x1A, 0x45, 0xDF, 0xA3][..]), ("clip.mp4", 4, b"ftyp")] {
        let out = dir.join(name);
        let _ = std::fs::remove_file(&out);
        // Scale 0.1 makes a 128×72 picture; 0.105 an odd 134×76 → padded to even.
        let v = run(&mut s, "file.export_video", json!({"path": out.display().to_string(), "from": 0, "to": 5, "scale": 0.105}));
        assert_eq!(v["frames"], 6, "{name}");
        let bytes = std::fs::read(&out).unwrap();
        assert!(bytes.len() > 200, "{name}: {} bytes", bytes.len());
        assert_eq!(&bytes[magic_at..magic_at + magic.len()], magic, "{name} container");
        // Replacing it needs consent.
        assert!(s.execute("file.export_video", &json!({"path": out.display().to_string(), "to": 1, "scale": 0.1})).is_err());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn video_encoder_settings_that_cant_encode_are_refused_before_ffmpeg_starts() {
    let dir = std::env::temp_dir().join(format!("anicraft-video-refuse-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new(sample::demo());
    // A missing ffmpeg: a refusal that names the setting, not ffmpeg, comes first.
    let nowhere = dir.join("no-such-ffmpeg").display().to_string();
    for (name, extra, says) in [
        ("a.webm", json!({"h264_profile": "high"}), "h264_profile"),
        ("a.mp4", json!({"crf": 52}), "crf"),
        ("a.mp4", json!({"crf": 0, "max_bitrate": 800}), "lossless"),
        ("a.mp4", json!({"h264_profile": "baseline", "pixel_format": "yuv422p"}), "h264_profile"),
        ("a.mp4", json!({"pixel_format": "rgb24"}), "pixel_format"),
        ("a.mp4", json!({"keyframe_interval": -1}), "keyframe_interval"),
    ] {
        let out = dir.join(name);
        let mut p = json!({"path": out.display().to_string(), "to": 2, "scale": 0.1, "ffmpeg": nowhere});
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let e = s.execute("file.export_video", &p).unwrap_err().to_string();
        assert!(e.contains(says) && !e.contains("could not be started"), "{extra}: {e}");
        assert!(!out.exists(), "{extra}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn video_encoder_settings_reach_the_file() {
    let program = std::env::var("ANICRAFT_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
    // ffprobe reads the result: beside that ffmpeg, else on the PATH.
    let beside = std::path::Path::new(&program).with_file_name(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" });
    let probe = if beside.is_file() { beside.display().to_string() } else { "ffprobe".to_string() };
    let runs = |p: &str| std::process::Command::new(p).arg("-version").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|st| st.success());
    if !runs(&program) || !runs(&probe) {
        eprintln!("no ffmpeg and ffprobe here: encoder settings not checked in a real file");
        return;
    }
    let dir = std::env::temp_dir().join(format!("anicraft-video-encoding-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new(sample::demo());
    let ask = |args: &[&str], file: &std::path::Path| -> String {
        let out = std::process::Command::new(&probe).args(["-v", "error", "-select_streams", "v:0"]).args(args).args(["-of", "csv=p=0"]).arg(file).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    // The frames that are keyframes, from the packets' flags, at the demo's 24 fps.
    let keyframes = |file: &std::path::Path| -> Vec<u32> {
        ask(&["-show_entries", "packet=pts_time,flags"], file).lines().filter(|l| l.contains('K')).filter_map(|l| l.split(',').next()?.parse::<f64>().ok()).map(|t| (t * 24.0).round() as u32).collect()
    };
    let mut export = |name: &str, extra: Value| -> (std::path::PathBuf, Value) {
        let out = dir.join(name);
        let _ = std::fs::remove_file(&out);
        let mut p = json!({"path": out.display().to_string(), "from": 0, "to": 23, "scale": 0.1, "audio": false});
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let v = run(&mut s, "file.export_video", p);
        (out, v)
    };
    for ext in ["mp4", "webm"] {
        // Left to the encoder, one second gets one keyframe; asked for one every 6 frames, it
        // gets one at least that often.
        let (plain, _) = export(&format!("plain.{ext}"), json!({}));
        let (often, _) = export(&format!("often.{ext}"), json!({"keyframe_interval": 6}));
        let (k_plain, k_often) = (keyframes(&plain), keyframes(&often));
        assert!(k_often.len() > k_plain.len(), "{ext}: {k_plain:?} {k_often:?}");
        assert!(k_often.windows(2).all(|w| w[1] - w[0] <= 6) && 23 - k_often.last().unwrap() < 6, "{ext}: {k_often:?}");
        // Lower crf: better and bigger.
        let (fine, _) = export(&format!("fine.{ext}"), json!({"crf": 5}));
        let (coarse, _) = export(&format!("coarse.{ext}"), json!({"crf": 45}));
        assert!(std::fs::metadata(&fine).unwrap().len() > std::fs::metadata(&coarse).unwrap().len(), "{ext}");
        // A bitrate limit holds a fine quality down to it (at 640 × 360, where crf 5 is well over it).
        let (big, _) = export(&format!("big.{ext}"), json!({"crf": 5, "scale": 0.5}));
        let (limited, _) = export(&format!("limited.{ext}"), json!({"crf": 5, "scale": 0.5, "max_bitrate": 100}));
        let (big, limited) = (std::fs::metadata(&big).unwrap().len(), std::fs::metadata(&limited).unwrap().len());
        assert!(limited < big, "{ext}: {limited} bytes with the limit, {big} without");
        // All the colour detail, when asked.
        let (full, _) = export(&format!("full.{ext}"), json!({"pixel_format": "yuv444p"}));
        assert_eq!(ask(&["-show_entries", "stream=pix_fmt"], &full).trim(), "yuv444p", "{ext}");
    }
    // The H.264 profile is the one asked for.
    let (base, _) = export("baseline.mp4", json!({"h264_profile": "baseline"}));
    assert!(ask(&["-show_entries", "stream=profile"], &base).contains("Baseline"));
    let (more, _) = export("high422.mp4", json!({"h264_profile": "high422", "pixel_format": "yuv422p"}));
    assert!(ask(&["-show_entries", "stream=profile"], &more).contains("4:2:2"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn video_export_failed_or_cancelled_leaves_existing_file_intact() {
    struct Dir(std::path::PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = Dir(std::env::temp_dir().join(format!("anicraft-video-atomic-{}-{}", std::process::id(), crate::vfs::random_suffix())));
    std::fs::create_dir_all(&dir.0).unwrap();
    let leftovers = || -> Vec<String> {
        std::fs::read_dir(&dir.0)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(".anicraft-video-"))
            .collect()
    };
    let mut s = Session::new(sample::demo());
    let kept = dir.0.join("kept.webm");
    let sentinel = b"keep-me-intact";
    std::fs::write(&kept, sentinel).unwrap();

    // A failing program that writes partial output to its last argument and exits non-zero must
    // leave the existing file unchanged and clean up its temporary sibling file.
    #[cfg(any(unix, windows))]
    {
        #[cfg(windows)]
        let fail_prog = {
            let p = dir.0.join("fail-ffmpeg.cmd");
            std::fs::write(&p, "@echo off\r\n:loop\r\nif \"%~2\"==\"\" goto done\r\nshift\r\ngoto loop\r\n:done\r\necho partial>\"%~1\"\r\necho encoder failed 1>&2\r\nexit /b 1\r\n").unwrap();
            p
        };
        #[cfg(unix)]
        let fail_prog = {
            let p = dir.0.join("fail-ffmpeg.sh");
            std::fs::write(&p, "#!/bin/sh\nlast=\"\"\nfor a in \"$@\"; do last=\"$a\"; done\nprintf 'partial' > \"$last\"\necho 'encoder failed' >&2\nexit 1\n").unwrap();
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o700)).unwrap();
            p
        };
        let err = s.execute("file.export_video", &json!({"path": kept.display().to_string(), "ffmpeg": fail_prog.display().to_string(), "from": 0, "to": 1, "scale": 0.1, "confirm": true})).unwrap_err();
        assert!(err.to_string().contains("encoder failed"), "{err}");
        assert_eq!(std::fs::read(&kept).unwrap(), sentinel, "a failing export must leave the existing file intact");
        assert!(leftovers().is_empty(), "leftover temp files after failure: {:?}", leftovers());
    }

    // Missing ffmpeg also leaves the existing file intact and creates no temporary sibling.
    let missing_prog = dir.0.join("no-such-ffmpeg");
    assert!(s.execute("file.export_video", &json!({"path": kept.display().to_string(), "ffmpeg": missing_prog.display().to_string(), "from": 0, "to": 1, "scale": 0.1, "confirm": true})).is_err());
    assert_eq!(std::fs::read(&kept).unwrap(), sentinel);
    assert!(leftovers().is_empty(), "leftover temp files after missing ffmpeg: {:?}", leftovers());

    // Where ffmpeg is available, verify cancellation keeps the existing file and success replaces it.
    let program = std::env::var("ANICRAFT_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
    let have = std::process::Command::new(&program).arg("-version").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|st| st.success());
    if !have {
        eprintln!("no ffmpeg here: only the failing-export path was tested");
        return;
    }

    let stop = std::sync::Arc::new(crate::publish::Control::default());
    stop.cancel();
    s.job = Some(stop);
    let cancelled = s.execute("file.export_video", &json!({"path": kept.display().to_string(), "from": 0, "to": 5, "scale": 0.1, "confirm": true}));
    s.job = None;
    assert!(matches!(cancelled, Err(EngineError::Cancelled)), "{cancelled:?}");
    assert_eq!(std::fs::read(&kept).unwrap(), sentinel, "a cancelled export must leave the existing file intact");
    assert!(leftovers().is_empty(), "leftover temp files after cancel: {:?}", leftovers());

    let v = run(&mut s, "file.export_video", json!({"path": kept.display().to_string(), "from": 0, "to": 2, "scale": 0.1, "confirm": true}));
    assert_eq!(v["frames"], 3);
    let bytes = std::fs::read(&kept).unwrap();
    assert_ne!(bytes.as_slice(), sentinel, "a successful export replaces the existing file");
    assert!(bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]), "replaced file should be a WebM container");
    assert!(leftovers().is_empty(), "leftover temp files after success: {:?}", leftovers());
}

/// An 8×8 solid red JPEG (made with ffmpeg for this test).
const TINY_JPEG_HEX: &str = "ffd8ffe000104a46494600010200000100010000fffe000f4c61766336332e322e31303000ffdb0043000804040404040505050505050606060606060606060606060607070708080807070706060707080808080909090808080809090a0a0a0c0c0b0b0e0e0e111114ffc4004c0001010000000000000000000000000000000601010100000000000000000000000000000607100100000000000000000000000000000000110100000000000000000000000000000000ffc00011080008000803012200021100031100ffda000c03010002110311003f008b004d7f7fffd9";

#[test]
fn images_import_as_bitmaps_render_save_and_export() {
    let dir = std::env::temp_dir().join(format!("anicraft-bitmap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // A 4×2 PNG: left half red, right half translucent blue.
    let mut rgba = Vec::new();
    for _y in 0..2 {
        for x in 0..4 {
            rgba.extend_from_slice(if x < 2 { &[255, 0, 0, 255] } else { &[0, 0, 255, 128] });
        }
    }
    let png_path = dir.join("tile.png");
    std::fs::write(&png_path, anicraft_render::encode_png(4, 2, &rgba).unwrap()).unwrap();
    let jpg_path = dir.join("red.jpg");
    let jpg: Vec<u8> = (0..TINY_JPEG_HEX.len()).step_by(2).map(|i| u8::from_str_radix(&TINY_JPEG_HEX[i..i + 2], 16).unwrap()).collect();
    std::fs::write(&jpg_path, jpg).unwrap();

    let mut s = Session::default();
    let v = run(&mut s, "file.import", json!({"path": png_path.display().to_string(), "x": 10, "y": 20}));
    assert_eq!((v["width"].as_f64(), v["height"].as_f64()), (Some(4.0), Some(2.0)));
    assert_eq!(s.doc.bitmaps.len(), 1);
    // Scaled up 10× the left half renders red and the right half translucent blue over white.
    run(&mut s, "element.set_transform", json!({"sx": 10, "sy": 10}));
    let px = |s: &Session, x, y| anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap().pixel(x, y).unwrap();
    let left = px(&s, 15, 25);
    assert!(left[0] > 0.99 && left[1] < 0.01 && left[2] < 0.01, "{left:?}");
    let right = px(&s, 45, 25);
    assert!((right[0] - 0.5).abs() < 0.05 && (right[2] - 1.0).abs() < 0.05, "half blue over white: {right:?}");
    assert_eq!(px(&s, 5, 5), [1.0, 1.0, 1.0, 1.0], "outside the image is untouched");

    // A JPEG imports too (kept as PNG).
    let v = run(&mut s, "file.import", json!({"path": jpg_path.display().to_string()}));
    assert_eq!(v["width"].as_f64(), Some(8.0));
    assert_eq!(s.doc.bitmaps.len(), 2);
    assert!(s.doc.bitmaps[1].png.starts_with(b"\x89PNG"));
    let c = s.doc.bitmaps[1].pixels().unwrap().at(4, 4);
    assert!(c[0] > 0.9 && c[1] < 0.1, "red: {c:?}");

    // Bitmaps save and load, and SVG export embeds each image once.
    let doc_path = dir.join("pics.anicraft");
    run(&mut s, "file.save", json!({"path": doc_path.display().to_string()}));
    let back = crate::format::load(&doc_path).unwrap();
    assert_eq!(back.bitmaps.len(), 2);
    assert_eq!(back.bitmaps[0].pixels().unwrap().rgba, rgba);
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "edit.duplicate", json!({}));
    let svg = crate::cmds_file::frame_svg(&s.doc, 0);
    // Two images, four instances (Select All took both layers, ADR 0044): each image is
    // embedded once.
    assert_eq!(svg.matches("data:image/png;base64,").count(), 2);
    assert_eq!(svg.matches("<pattern ").count(), 4);
    // Undo takes an import back, bitmap and all.
    let n = s.doc.bitmaps.len();
    s.undo().unwrap();
    s.undo().unwrap();
    assert!(s.doc.bitmaps.len() < n);
    // Anything else is refused cleanly.
    std::fs::write(dir.join("fake.png"), b"not an image").unwrap();
    assert!(s.execute("file.import", &json!({"path": dir.join("fake.png").display().to_string()})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bmp_webp_and_gif_import_to_stage_and_library() {
    use craft_image_codecs::{ChannelLayout, EncodeOptions, Format, Image};
    let dir = std::env::temp_dir().join(format!("anicraft-bmp-import-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rgba = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255];
    let rgb: Vec<u8> = rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let bmp_path = dir.join("sprite.bmp");
    std::fs::write(&bmp_path, craft_image_codecs::encode(&Image::from_u8(2, 2, ChannelLayout::Rgb, rgb).unwrap(), Format::Bmp, &EncodeOptions::default()).unwrap()).unwrap();
    let webp_path = dir.join("sprite.webp");
    std::fs::write(&webp_path, craft_image_codecs::encode(&Image::from_u8(2, 2, ChannelLayout::Rgba, rgba.to_vec()).unwrap(), Format::WebP, &EncodeOptions::default()).unwrap()).unwrap();
    let gif_path = dir.join("sprite.gif");
    std::fs::write(&gif_path, craft_image_codecs::encode(&Image::from_u8(2, 2, ChannelLayout::Rgba, rgba.to_vec()).unwrap(), Format::Gif, &EncodeOptions::default()).unwrap()).unwrap();

    let mut s = Session::default();
    let v = run(&mut s, "file.import", json!({"path": bmp_path.display().to_string(), "x": 10, "y": 20}));
    assert_eq!((v["width"].as_f64(), v["height"].as_f64()), (Some(2.0), Some(2.0)));
    assert_eq!(s.doc.bitmaps.len(), 1);
    assert!(s.doc.bitmaps[0].png.starts_with(b"\x89PNG"));
    assert_eq!(s.doc.bitmaps[0].pixels().unwrap().rgba, rgba);

    let v = run(&mut s, "file.import_to_library", json!({"path": webp_path.display().to_string()}));
    assert_eq!((v["width"].as_u64(), v["height"].as_u64()), (Some(2), Some(2)));
    let v = run(&mut s, "file.import_to_library", json!({"path": gif_path.display().to_string()}));
    assert_eq!((v["width"].as_u64(), v["height"].as_u64()), (Some(2), Some(2)));
    assert_eq!(s.doc.bitmaps.len(), 3);

    let v = run(&mut s, "file.drop", json!({"path": bmp_path.display().to_string(), "to": "stage", "x": 50, "y": 40}));
    assert_eq!(v["elements"].as_array().map(Vec::len), Some(1), "{v}");
    assert_eq!(s.doc.bitmaps.len(), 4);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn library_bitmaps_place_centred_on_the_stage() {
    let dir = std::env::temp_dir().join(format!("anicraft-libbitmap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let png_path = dir.join("dot.png");
    std::fs::write(&png_path, anicraft_render::encode_png(6, 4, &[0, 128, 0, 255].repeat(24)).unwrap()).unwrap();
    let mut s = Session::default();
    let v = run(&mut s, "file.import", json!({"path": png_path.display().to_string()}));
    let bitmap = v["bitmap"].as_u64().expect("the new bitmap's id");
    assert_eq!(s.doc.bitmaps[0].id.0, bitmap);
    // Placing it again from the Library adds a second picture, centred, on the current layer.
    let v = run(&mut s, "library.place", json!({"bitmap": bitmap, "x": 100, "y": 50}));
    let id = anicraft_doc::ElementId(v["element"].as_u64().unwrap());
    assert_eq!(s.selection.ids().collect::<Vec<_>>(), vec![id]);
    let el = s.active_layer().unwrap().keyframe_at(s.frame).unwrap().elements.iter().find(|e| e.id == id).unwrap().clone();
    assert_eq!(el.name, "dot.png");
    assert_eq!(el.transform.apply(anicraft_geom::Vec2::new(3.0, 2.0)), anicraft_geom::Vec2::new(100.0, 50.0), "centred on x/y");
    match &el.kind {
        anicraft_doc::ElementKind::Shape(sh) => assert_eq!(sh.fill, Some(anicraft_doc::Paint::Bitmap { bitmap: anicraft_doc::BitmapId(bitmap), repeat: false, matrix: anicraft_geom::Affine::IDENTITY })),
        k => panic!("{k:?}"),
    }
    assert_eq!(s.doc.bitmaps.len(), 1, "placing shares the bitmap");
    // Unknown bitmaps and missing params are refused.
    assert!(s.execute("library.place", &json!({"bitmap": 999_999})).is_err());
    assert!(s.execute("library.place", &json!({})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn lottie_export_writes_the_movie_and_asks_before_replacing() {
    let dir = std::env::temp_dir().join(format!("anicraft-lottie-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("walk.json");
    let mut s = Session::new(sample::demo());
    let frames = s.doc.frame_count();
    let v = run(&mut s, "file.export_lottie", json!({"path": path.display().to_string()}));
    assert_eq!(v["frames"].as_u64(), Some(u64::from(frames)));
    let lottie: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(lottie["nm"], "walk");
    assert_eq!(lottie["op"].as_u64(), Some(u64::from(frames)));
    assert_eq!(lottie["layers"].as_array().unwrap().len() as u64, v["layers"].as_u64().unwrap(), "transparent by default");
    // Replacing needs consent; ranges are checked.
    let p = json!({"path": path.display().to_string(), "from": 5, "to": 9, "background": true});
    assert!(s.execute("file.export_lottie", &p).is_err());
    let mut p = p;
    p["confirm"] = json!(true);
    assert_eq!(run(&mut s, "file.export_lottie", p)["frames"], 5);
    assert!(s.execute("file.export_lottie", &json!({"path": dir.join("x.json").display().to_string(), "from": 9, "to": 5})).is_err());

    // A masked shape carries its mask; a bitmap fill is reported, not exported.
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 200, "h": 200, "fill": "#3366ff"}));
    run(&mut s, "layer.new", json!({"name": "Mask"}));
    run(&mut s, "draw.ellipse", json!({"x": 50, "y": 50, "w": 40, "h": 40}));
    run(&mut s, "layer.toggle_mask", json!({}));
    let out = anicraft_render::lottie::to_lottie(&s.doc, "m", 0, 0, false);
    let v: Value = serde_json::from_str(&out.json).unwrap();
    let layers = v["layers"].as_array().unwrap();
    assert_eq!(layers.len(), 1, "the mask's own artwork is not drawn");
    assert_eq!(layers[0]["hasMask"], true);
    assert_eq!(layers[0]["masksProperties"][0]["mode"], "a");
    assert!(out.report.is_empty(), "{:?}", out.report);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn html_export_writes_one_page_that_holds_the_interactive_movie() {
    let dir = std::env::temp_dir().join(format!("anicraft-html-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("menu.html");
    let mut s = Session::new(sample::interactive());
    let v = run(&mut s, "file.export_html", json!({"path": path.display().to_string()}));
    let html = std::fs::read_to_string(&path).unwrap();
    assert_eq!(v["bytes"].as_u64(), Some(html.len() as u64));
    assert!(html.starts_with("<!DOCTYPE html>") && html.contains("<title>menu</title>"), "the title defaults to the file name");
    assert!(html.contains("\"op\":\"goto_and_play\"") && html.contains("new AniCraft.Player"), "actions and the player are in the page");
    assert_eq!((v["scenes"].as_u64(), v["frames"].as_u64()), (Some(1), Some(u64::from(s.doc.frame_count()))));
    assert!(v["timelines"].as_u64().unwrap() >= 3, "the scene, the button and the spinner: {v}");
    assert_eq!(v["report"], "");
    // Replacing needs consent; params are checked.
    let p = json!({"path": path.display().to_string(), "title": "Menu", "fit": false, "sound": false});
    assert!(s.execute("file.export_html", &p).is_err());
    let mut p = p;
    p["confirm"] = json!(true);
    run(&mut s, "file.export_html", p);
    assert!(std::fs::read_to_string(&path).unwrap().contains("<title>Menu</title>"));
    assert!(s.execute("file.export_html", &json!({"path": dir.join("x.html").display().to_string(), "title": "t".repeat(300)})).is_err());
    assert!(s.execute("file.export_html", &json!({"path": dir.join("x.html").display().to_string(), "fit": "yes"})).is_err());
    assert!(s.execute("file.export_html", &json!({})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn text_lays_out_renders_edits_saves_and_breaks_apart() {
    if anicraft_text::Fonts::get().families().is_empty() {
        eprintln!("no fonts on this computer: text test skipped");
        return;
    }
    let mut s = Session::default();
    let v = run(&mut s, "text.create", json!({"text": "Hello", "x": 100, "y": 50, "size": 64, "color": "#cc2200"}));
    let id = ElementId(v["element"].as_u64().unwrap());
    assert_eq!(s.selection.ids().collect::<Vec<_>>(), vec![id]);
    assert!(v["width"].as_f64().unwrap() > 64.0);
    let text = |s: &Session| match &s.visible_elements().iter().find(|e| e.id == id).unwrap().kind {
        ElementKind::Text(t) => t.clone(),
        k => panic!("{k:?}"),
    };
    let t = text(&s);
    assert_eq!(t.text, "Hello");
    assert!(!t.font.is_empty() && !t.outline.cmds.is_empty());
    // It renders: red ink inside its box, nothing outside.
    let frame = anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap();
    let mut red = 0;
    for y in 50..(50 + t.box_height as u32) {
        for x in 100..(100 + t.box_width as u32) {
            let p = frame.pixel(x, y).unwrap();
            if p[0] > 0.5 && p[1] < 0.3 {
                red += 1;
            }
        }
    }
    assert!(red > 200, "{red} red pixels");
    assert_eq!(frame.pixel(90, 40).unwrap(), [1.0, 1.0, 1.0, 1.0]);
    // Bounds and picking follow the box.
    assert!(s.hit_test(Vec2::new(100.0 + t.box_width * 0.5, 50.0 + t.box_height * 0.5), 0.0).is_some());

    // Editing re-lays it out; undo brings the old words back; the style is remembered.
    run(&mut s, "text.edit", json!({"text": "Hello, world", "bold": true, "align": "center", "width": 400}));
    let edited = text(&s);
    assert_eq!((edited.text.as_str(), edited.bold, edited.width), ("Hello, world", true, Some(400.0)));
    assert_eq!(edited.box_width, 400.0);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(text(&s).text, "Hello");
    run(&mut s, "edit.redo", json!({}));
    assert!(s.execute("text.edit", &json!({"text": "  "})).is_err());
    assert!(s.execute("text.edit", &json!({"align": "justify"})).is_err());
    assert!(s.execute("text.create", &json!({"text": "x", "size": 0})).is_err());
    let next = run(&mut s, "text.create", json!({"text": "again"}));
    let next_id = ElementId(next["element"].as_u64().unwrap());
    let again = s.visible_elements().iter().find(|e| e.id == next_id).map(|e| e.kind.clone()).unwrap();
    assert!(matches!(again, ElementKind::Text(t) if t.bold && t.size == 64.0), "new text takes the last style");
    // Asking for a missing family falls back and says so.
    let v = run(&mut s, "text.create", json!({"text": "fallback", "font": "No Such Family 12345"}));
    assert!(v["note"].as_str().unwrap().contains("isn't installed"));

    // Text saves with its outlines, and breaks apart into the same shape.
    let dir = std::env::temp_dir().join(format!("anicraft-text-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.anicraft");
    run(&mut s, "file.save", json!({"path": path.display().to_string()}));
    let back = crate::format::load(&path).unwrap();
    assert_eq!(back, s.doc);
    run(&mut s, "element.select", json!({"ids": [id.0]}));
    let before = anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap();
    run(&mut s, "modify.break_apart", json!({}));
    assert!(matches!(s.visible_elements().iter().find(|e| s.selection.has_id(e.id)).unwrap().kind, ElementKind::Shape(_)));
    assert_eq!(anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap().data, before.data, "a shape exactly like the text");
    let fonts = run(&mut s, "text.fonts", json!({}));
    assert!(fonts["families"].as_array().is_some_and(|f| !f.is_empty()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn blend_modes_apply_to_movie_clips_and_survive_a_save() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 200, "h": 100, "fill": "#8080ff"}));
    run(&mut s, "layer.new", json!({}));
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 100, "fill": "#ff0000"}));
    run(&mut s, "modify.convert_to_symbol", json!({"name": "Red"}));
    // A graphic can't blend; a movie clip can.
    assert!(s.execute("element.set_blend", &json!({"mode": "multiply"})).unwrap_err().to_string().contains("movie clip"));
    run(&mut s, "symbol.set_kind", json!({"kind": "movie_clip"}));
    assert!(s.execute("element.set_blend", &json!({"mode": "sparkle"})).is_err());
    let v = run(&mut s, "element.set_blend", json!({"mode": "Multiply"}));
    assert_eq!(v["mode"], "multiply");
    let px = |s: &Session| anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap().pixel(50, 50).unwrap();
    let p = px(&s);
    assert!((p[0] - 128.0 / 255.0).abs() < 0.01 && p[1] < 0.01 && p[2] < 0.01, "red × lavender: {p:?}");
    // Undo returns to normal; it saves and loads; SVG export writes the CSS blend mode.
    run(&mut s, "edit.undo", json!({}));
    assert!(px(&s)[0] > 0.99);
    run(&mut s, "edit.redo", json!({}));
    let text = crate::format::to_json(&s.doc).unwrap();
    assert!(text.contains("\"blend\": \"multiply\"") || text.contains("\"blend\":\"multiply\""));
    assert_eq!(crate::format::from_json(&text).unwrap(), s.doc);
    assert!(crate::cmds_file::frame_svg(&s.doc, 0).contains("mix-blend-mode:multiply"));
    let lottie = anicraft_render::lottie::to_lottie(&s.doc, "b", 0, 0, false);
    assert!(lottie.json.contains("\"bm\":1"), "Lottie multiply");
    assert!(lottie.report.contains_key("blend modes (applied shape by shape)"));
}

#[test]
fn filters_render_on_movie_clips_clip_after_masks_and_save() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 100, "y": 100, "w": 100, "h": 100, "fill": "#ff0000", "stroke": null}));
    run(&mut s, "modify.convert_to_symbol", json!({"name": "Box"}));
    let shadow = json!({"filters": [{"type": "drop_shadow", "blur_x": 0, "blur_y": 0, "distance": 20, "angle": 0, "color": "#000000"}]});
    assert!(s.execute("element.set_filters", &shadow).unwrap_err().to_string().contains("movie clip"), "graphics can't");
    run(&mut s, "symbol.set_kind", json!({"kind": "movie_clip"}));
    assert!(s.execute("element.set_filters", &json!({"filters": [{"type": "sparkle"}]})).is_err());
    run(&mut s, "element.set_filters", shadow);
    let px = |s: &Session, x, y| anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap().pixel(x, y).unwrap();
    assert_eq!(px(&s, 150, 150), [1.0, 0.0, 0.0, 1.0], "the box on top");
    assert_eq!(px(&s, 210, 150), [0.0, 0.0, 0.0, 1.0], "its shadow 20 px to the right");
    assert_eq!(px(&s, 230, 150), [1.0, 1.0, 1.0, 1.0]);
    // A blur spreads past the edge.
    run(&mut s, "element.set_filters", json!({"filters": [{"type": "blur", "blur_x": 20, "blur_y": 20, "quality": 2}]}));
    let edge = px(&s, 95, 150);
    assert!(edge[1] < 0.95 && edge[1] > 0.2, "pink just outside: {edge:?}");
    // Adjust Color: greyscale.
    run(&mut s, "element.set_filters", json!({"filters": [{"type": "adjust_color", "saturation": -100}]}));
    let g = px(&s, 150, 150);
    assert!((g[0] - g[1]).abs() < 1e-3 && g[0] < 0.6, "grey: {g:?}");
    // It saves, loads and exports.
    let text = crate::format::to_json(&s.doc).unwrap();
    assert_eq!(crate::format::from_json(&text).unwrap(), s.doc);
    run(&mut s, "element.set_filters", json!({"filters": [{"type": "glow", "color": "#00ff00", "blur_x": 8, "blur_y": 8}]}));
    assert!(crate::cmds_file::frame_svg(&s.doc, 0).contains("<feDropShadow dx=\"0\" dy=\"0\""));
    assert!(anicraft_render::lottie::to_lottie(&s.doc, "f", 0, 0, false).report.keys().any(|k| k.starts_with("filters")));

    // Under a mask, the blur is clipped by the mask after filtering.
    run(&mut s, "element.set_filters", json!({"filters": [{"type": "blur", "blur_x": 40, "blur_y": 40, "quality": 3}]}));
    run(&mut s, "layer.new", json!({"name": "Mask"}));
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 150, "h": 400}));
    run(&mut s, "layer.toggle_mask", json!({}));
    let inside = px(&s, 95, 150);
    assert!(inside[1] < 0.99, "blurred colour inside the mask: {inside:?}");
    assert_eq!(px(&s, 160, 150), [1.0, 1.0, 1.0, 1.0], "nothing past the mask's edge");
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "edit.undo", json!({}));
    assert!(px(&s, 160, 150)[1] < 0.5, "unmasked again: the box shows");
}

/// Extreme values in every new filter, on a movie clip: sanitized, rendered at several scales
/// and exported, never a panic or a non-number.
#[test]
fn hostile_bevel_and_gradient_filters_render_and_export() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 10, "y": 10, "w": 30, "h": 20, "fill": "#ff0000", "stroke": null}));
    run(&mut s, "modify.convert_to_symbol", json!({"name": "Box"}));
    run(&mut s, "symbol.set_kind", json!({"kind": "movie_clip"}));
    let stops = json!([{"offset": -5, "color": "#ff000000"}, {"offset": 0.5, "color": "#00ff00"}, {"offset": 0.5, "color": "#0000ff"}, {"offset": 99, "color": "#ffffff"}]);
    for side in ["inner", "outer", "full"] {
        for knockout in [false, true] {
            // Huge values once (they clamp to the largest reach, which is slow to draw).
            let huge = side == "full" && knockout;
            let cases: &[(f64, f64, f64)] = if huge { &[(1e30, 1e30, 1e30), (255.0, -1000.0, 10.0)] } else { &[(0.0, 0.0, 0.0), (0.5, 0.3, 0.001), (12.0, -40.0, 3.0)] };
            for &(blur, distance, strength) in cases {
                let common = json!({"blur_x": blur, "blur_y": blur / 3.0, "distance": distance, "strength": strength, "quality": 3, "angle": -720, "side": side, "knockout": knockout});
                let with = |t: &str| {
                    let mut f = common.clone();
                    f["type"] = json!(t);
                    f["stops"] = stops.clone();
                    f
                };
                run(&mut s, "element.set_filters", json!({"filters": [with("bevel"), with("gradient_glow"), with("gradient_bevel")]}));
                for scale in [0.05, if huge { 0.25 } else { 1.0 }] {
                    let img = anicraft_render::render_frame(&s.doc, 0, scale).unwrap();
                    assert!(img.pixel(0, 0).unwrap().iter().all(|v| v.is_finite()));
                }
                let svg = crate::cmds_file::frame_svg(&s.doc, 0);
                assert!(!svg.contains("NaN") && !svg.contains("inf"));
            }
        }
    }
}

/// A filtered instance on a surface as wide as the renderer allows keeps its shadow: the reach
/// is cut only where the buffer would outgrow the renderer, not around the artwork.
#[test]
fn filters_keep_their_reach_on_large_surfaces() {
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 100, "y": 100, "w": 100, "h": 100, "fill": "#ff0000", "stroke": null}));
    run(&mut s, "modify.convert_to_symbol", json!({"name": "Box"}));
    run(&mut s, "symbol.set_kind", json!({"kind": "movie_clip"}));
    run(&mut s, "element.set_filters", json!({"filters": [{"type": "drop_shadow", "blur_x": 0, "blur_y": 0, "distance": 20, "angle": 0, "color": "#000000"}]}));
    // The stage at 3.2× is 4096 px wide.
    let img = anicraft_render::render_frame(&s.doc, 0, 3.2).unwrap();
    assert_eq!(img.pixel(670, 480).unwrap(), [0.0, 0.0, 0.0, 1.0], "the shadow 20 px (64 px here) right of the box");
}

#[test]
fn bevel_and_gradient_filters_render_save_and_export() {
    use anicraft_doc::{ElementKind, Filter, FilterSide};
    let mut s = Session::default();
    run(&mut s, "draw.rect", json!({"x": 100, "y": 100, "w": 100, "h": 100, "fill": "#ff0000", "stroke": null}));
    run(&mut s, "modify.convert_to_symbol", json!({"name": "Box"}));
    run(&mut s, "symbol.set_kind", json!({"kind": "movie_clip"}));
    let px = |s: &Session, x, y| anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap().pixel(x, y).unwrap();
    // A bevel lit from the top left, hex colours as in every command.
    run(&mut s, "element.set_filters", json!({"filters": [{"type": "bevel", "blur_x": 0, "blur_y": 0, "distance": 6, "highlight_color": "#00ff00", "shadow_color": "#0000ff"}]}));
    assert_eq!(px(&s, 102, 102), [0.0, 1.0, 0.0, 1.0], "highlight inside the top-left corner");
    assert_eq!(px(&s, 197, 197), [0.0, 0.0, 1.0, 1.0], "shadow inside the bottom-right corner");
    assert_eq!(px(&s, 150, 150), [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(px(&s, 95, 95), [1.0, 1.0, 1.0, 1.0], "inner: nothing outside");
    run(&mut s, "element.set_filters", json!({"filters": [{"type": "bevel", "blur_x": 0, "blur_y": 0, "distance": 6, "side": "outer", "knockout": true, "highlight_color": "#00ff00"}]}));
    assert_eq!(px(&s, 97, 97), [0.0, 1.0, 0.0, 1.0], "outer: highlight outside the lit corner");
    assert_eq!(px(&s, 150, 150), [1.0, 1.0, 1.0, 1.0], "knocked out");
    // A gradient glow whose ramp ends in blue; its start stays transparent whatever is sent.
    run(&mut s, "element.set_filters", json!({"filters": [{"type": "gradient_glow", "blur_x": 0, "blur_y": 0, "distance": 0, "stops": [{"offset": 0, "color": "#ff00ffff"}, {"offset": 1, "color": "#0000ff"}]}]}));
    let ElementKind::Symbol { filters, .. } = &s.doc.timeline(s.scene).layers[0].keyframes[0].elements[0].kind else { panic!() };
    let Some(Filter::GradientGlow { stops, side: FilterSide::Outer, .. }) = filters.first().map(|e| &e.filter) else { panic!("{filters:?}") };
    assert_eq!(stops[0].color.a, 0.0, "pinned transparent");
    assert_eq!(px(&s, 150, 150), [1.0, 0.0, 0.0, 1.0]);
    assert!(s.execute("element.set_filters", &json!({"filters": [{"type": "gradient_bevel", "stops": vec![json!({"offset": 0.5, "color": "#ffffff"}); 16]}]})).is_err(), "too many stops");
    assert!(s.execute("element.set_filters", &json!({"filters": [{"type": "bevel", "side": "sideways"}]})).is_err());
    assert!(s.execute("element.set_filters", &json!({"filters": [{"type": "gradient_glow", "stops": [{"offset": 0, "color": "red"}]}]})).is_err());
    // All three save, load and export to SVG with standard primitives.
    run(&mut s, "element.set_filters", json!({"filters": [{"type": "bevel", "side": "full"}, {"type": "gradient_glow", "side": "full", "knockout": true}, {"type": "gradient_bevel"}]}));
    let text = crate::format::to_json(&s.doc).unwrap();
    assert_eq!(crate::format::from_json(&text).unwrap(), s.doc);
    let svg = crate::cmds_file::frame_svg(&s.doc, 0);
    for want in ["operator=\"arithmetic\" k2=\"1\" k3=\"-1\"", "<feFuncA type=\"table\"", "operator=\"atop\"", "k4=\"0.5\"", "result=\"ei1\"", "result=\"eo1\""] {
        assert!(svg.contains(want), "{want} in {svg}");
    }
    assert!(!svg.contains("NaN") && !svg.contains("inf"));
    // The filter region is the stage grown by the filters' reach (in stage units), so a far
    // bevel isn't cut; each margin is blur 5 × 0.5 + distance 5 + 1 = 8.5.
    assert!(svg.contains("filterUnits=\"userSpaceOnUse\" x=\"-25.5\" y=\"-25.5\" width=\"1331\" height=\"771\""), "{svg}");
    // A narrow ramp peak survives in the tables (one sample per CPU table step).
    run(&mut s, "element.set_filters", json!({"filters": [{"type": "gradient_glow", "stops": [{"offset": 0, "color": "#00000000"}, {"offset": 0.015625, "color": "#ff0000"}, {"offset": 0.03125, "color": "#00000000"}, {"offset": 1, "color": "#00000000"}]}]}));
    let svg = crate::cmds_file::frame_svg(&s.doc, 0);
    let alpha = svg.split("<feFuncA type=\"table\" tableValues=\"").nth(1).and_then(|t| t.split('"').next()).unwrap_or("");
    let values: Vec<&str> = alpha.split(' ').collect();
    assert_eq!(values.len(), 257);
    assert_eq!(values[4], "1", "the peak at 4/256");
    // Lottie reports them, as it does every filter.
    assert!(anicraft_render::lottie::to_lottie(&s.doc, "f", 0, 0, false).report.keys().any(|k| k.starts_with("filters")));
}

/// The stage-space anchors of shape `id`.
fn stage_anchors(s: &Session, id: u64) -> Vec<(f32, f32)> {
    let p = shape_path(s, id);
    (0..p.cmds.len()).filter(|&c| p.point(c, 0).is_some()).map(|c| stage_anchor(s, id, c)).map(|q| (q.x.round(), q.y.round())).collect()
}

#[test]
fn path_extend_continues_an_open_path_from_either_end_and_closes_it() {
    // ADR 0115: the Pen picks an open drawing object up at an end and draws on.
    let mut s = Session::default();
    run(&mut s, "draw.path", json!({"d": "M0 0 L100 0 L100 50", "object": true}));
    let id = s.selection.ids().next().unwrap().0;
    // Moved and turned, so stage space isn't the shape's own.
    run(&mut s, "element.translate", json!({"dx": 20, "dy": 10}));
    assert_eq!(stage_anchors(&s, id), [(20.0, 10.0), (120.0, 10.0), (120.0, 60.0)]);
    // From its end: the piece's start is the end point, and its segments are appended.
    let v = run(&mut s, "path.extend", json!({"id": id, "d": "M120 60 C120 90 90 110 60 110 L20 110"}));
    assert_eq!(v["closed"], false);
    assert_eq!(stage_anchors(&s, id), [(20.0, 10.0), (120.0, 10.0), (120.0, 60.0), (60.0, 110.0), (20.0, 110.0)]);
    assert!(matches!(shape_path(&s, id).cmds[3], anicraft_geom::PathCmd::CubicTo(..)), "the curve is kept");
    // From its start: drawn away from it, joined so the path keeps its direction.
    run(&mut s, "path.extend", json!({"id": id, "d": "M20 10 L-30 10 C-30 30 -30 50 -30 60", "end": "start"}));
    assert_eq!(stage_anchors(&s, id), [(-30.0, 60.0), (-30.0, 10.0), (20.0, 10.0), (120.0, 10.0), (120.0, 60.0), (60.0, 110.0), (20.0, 110.0)]);
    assert!(matches!(shape_path(&s, id).cmds[1], anicraft_geom::PathCmd::CubicTo(..)));
    // One undo step each.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(stage_anchors(&s, id).len(), 5);
    // Onto its own other end, closing it.
    let v = run(&mut s, "path.extend", json!({"id": id, "d": "M20 110 L20 10", "close": true}));
    assert_eq!(v["closed"], true);
    let p = shape_path(&s, id);
    assert!(matches!(p.cmds.last(), Some(anicraft_geom::PathCmd::Close)));
    assert_eq!(p.editable_anchors().len(), 5, "the closing point is the start, once");
    // A closed path has no end to continue, and hostile pieces are refused without a change.
    let before = shape_path(&s, id);
    for bad in [json!({"id": id, "d": "M0 0 L10 10"}), json!({"id": id, "d": "L10 10"}), json!({"id": id, "d": "M0 0"}), json!({"id": id, "d": "M0 0 L1 1 M5 5 L6 6"}), json!({"id": id, "d": "M0 0 L10 10", "end": "middle"}), json!({"d": "M0 0 L10 10"}), json!({"id": id, "d": 5})] {
        assert!(s.execute("path.extend", &bad).is_err(), "{bad}");
    }
    assert_eq!(shape_path(&s, id), before);
    let mut s = Session::default();
    run(&mut s, "draw.path", json!({"d": "M0 0 L100 0", "object": true}));
    let id = s.selection.ids().next().unwrap().0;
    assert!(s.execute("path.extend", &json!({"id": id, "d": "M100 0 L1e30 0"})).is_err(), "too large");
    assert!(s.execute("path.extend", &json!({"id": id, "d": "M100 0 L100 0 Z"})).is_err(), "a closed piece");
    assert_eq!(stage_anchors(&s, id), [(0.0, 0.0), (100.0, 0.0)]);
}

/// #454: the registry is rebuilt by every caller (the menu bar asks each frame), so nothing in a
/// spec may be made afresh per call and kept forever. Each text of every command is the same
/// allocation from one call to the next.
#[test]
fn building_the_registry_again_allocates_no_new_static_text() {
    let (a, b) = (crate::commands(), crate::commands());
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(&b) {
        assert_eq!(x.id, y.id);
        for (what, p, q) in [("id", x.id, y.id), ("label", x.label, y.label), ("menu", x.menu, y.menu), ("params", x.params, y.params)] {
            assert!(std::ptr::eq(p.as_ptr(), q.as_ptr()), "{}: its {what} is a new string on every call (leaked each frame)", x.id);
        }
    }
}

/// #438: F5 with no frame selection extends every layer at the playhead, so Shift+F5 there takes
/// the frame off every layer too, and Shift+F6 clears the keyframes there on every layer
/// (`all_layers`, as the editor sends with no frame selection). One undo step each.
#[test]
fn removing_frames_and_clearing_keys_on_every_layer_at_the_playhead() {
    let mut s = Session::default();
    let a = s.layer;
    let b = anicraft_doc::LayerId(run(&mut s, "layer.new", json!({}))["layer"].as_u64().unwrap());
    let c = anicraft_doc::LayerId(run(&mut s, "layer.new", json!({}))["layer"].as_u64().unwrap());
    run(&mut s, "timeline.insert_frame", json!({"frame": 0, "count": 5, "all_layers": true}));
    for l in [a, b, c] {
        assert_eq!(starts(&s, l), vec![(0, 6)]);
    }
    // Shift+F5 three times: every layer loses the frames, not only the active one.
    for _ in 0..3 {
        run(&mut s, "timeline.remove_frame", json!({"frame": 2, "all_layers": true}));
    }
    for l in [a, b, c] {
        assert_eq!(starts(&s, l), vec![(0, 3)], "layer {l:?}");
    }
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(starts(&s, a), vec![(0, 4)], "each press is one undo step, on every layer");
    assert_eq!(starts(&s, c), vec![(0, 4)]);
    run(&mut s, "edit.redo", json!({}));
    // Without it, as before: the one layer.
    run(&mut s, "timeline.remove_frame", json!({"layer": a.0, "frame": 1}));
    assert_eq!((starts(&s, a), starts(&s, b)), (vec![(0, 2)], vec![(0, 3)]));
    run(&mut s, "edit.undo", json!({}));

    // A layer that ends before the frame is left alone; one whose frames start later closes up.
    run(&mut s, "timeline.remove_frame", json!({"layer": a.0, "frame": 2}));
    assert_eq!(starts(&s, a), vec![(0, 2)]);
    let r = run(&mut s, "timeline.remove_frame", json!({"frame": 2, "all_layers": true}));
    assert_eq!(r["removed"], 2);
    assert_eq!((starts(&s, a), starts(&s, b), starts(&s, c)), (vec![(0, 2)], vec![(0, 2)], vec![(0, 2)]));

    // Shift+F6: keyframes at the playhead on two of the three layers are cleared together; the
    // layer without one is skipped.
    run(&mut s, "timeline.insert_frame", json!({"frame": 0, "count": 6, "all_layers": true}));
    run(&mut s, "timeline.insert_keyframe", json!({"layers": [a.0, c.0], "frame": 4}));
    assert_eq!(starts(&s, a), vec![(0, 4), (4, 4)]);
    let r = run(&mut s, "timeline.clear_keyframe", json!({"frame": 4, "all_layers": true}));
    assert_eq!(r["cleared"], 2);
    for l in [a, b, c] {
        assert_eq!(starts(&s, l), vec![(0, 8)]);
    }
    run(&mut s, "edit.undo", json!({}));
    assert_eq!((starts(&s, a), starts(&s, c)), (vec![(0, 4), (4, 4)], vec![(0, 4), (4, 4)]));
    assert!(s.execute("timeline.clear_keyframe", &json!({"frame": 2, "all_layers": true})).is_err(), "no keyframe starts there on any layer");
    assert!(s.execute("timeline.remove_frame", &json!({"all_layers": "yes"})).is_err());

    // The question before artwork is lost counts every layer the key acts on (ADR 0004).
    run(&mut s, "timeline.goto", json!({"frame": 4}));
    run(&mut s, "layer.select", json!({"layer": c.0}));
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10}));
    run(&mut s, "layer.select", json!({"layer": b.0}));
    assert!(s.confirmation("timeline.clear_keyframe", &json!({"frame": 4})).is_none(), "the active layer has no keyframe there");
    assert!(s.confirmation("timeline.clear_keyframe", &json!({"frame": 4, "all_layers": true})).is_some(), "another layer's artwork would go");
}

/// #490: a guide drawn as a zigzag with the Line tool is several raw strokes (one per straight
/// run between corners). The guided object stopped at the first sharp peak, since only the
/// first stroke was followed. The strokes that meet end to end are one path.
#[test]
fn a_motion_guide_with_sharp_corners_is_followed_to_its_end() {
    let mut s = Session::default();
    let art = s.layer;
    run(&mut s, "draw.ellipse", json!({"x": -10, "y": -10, "w": 20, "h": 20}));
    run(&mut s, "timeline.goto", json!({"frame": 20}));
    run(&mut s, "timeline.insert_keyframe", json!({}));
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "element.translate", json!({"dx": 400, "dy": 0}));
    run(&mut s, "timeline.goto", json!({"frame": 0}));
    run(&mut s, "timeline.create_tween", json!({}));
    run(&mut s, "layer.add_motion_guide", json!({"layer": art.0}));
    // A zigzag as the editor draws it (merge drawing): peak at (100,-100), valley at (200,0),
    // peak at (300,-100). Drawn out of order, and one run backwards.
    for (a, b) in [((100, -100), (200, 0)), ((0, 0), (100, -100)), ((400, 0), (300, -100)), ((200, 0), (300, -100))] {
        run(&mut s, "draw.line", json!({"x0": a.0, "y0": a.1, "x1": b.0, "y1": b.1, "object": false}));
    }
    let at = |s: &Session, f| anicraft_doc::evaluate_scene(&s.doc, s.scene, f).items.iter().find(|i| i.layer == art).unwrap().transform.translation();
    let (first, last) = (at(&s, 0), at(&s, 20));
    assert!(first.distance(anicraft_geom::Vec2::new(0.0, 0.0)) < 1.0 && last.distance(anicraft_geom::Vec2::new(400.0, 0.0)) < 1.0, "{first:?} → {last:?}");
    // Even speed along the whole zigzag (four runs of the same length): a quarter of the way
    // is the first peak, half the valley, three quarters the second peak.
    for (f, want) in [(5, (100.0, -100.0)), (10, (200.0, 0.0)), (15, (300.0, -100.0))] {
        let p = at(&s, f);
        assert!(p.distance(anicraft_geom::Vec2::new(want.0, want.1)) < 1.5, "frame {f}: {p:?}, not {want:?}");
    }
    // And it keeps moving past each corner.
    let mut prev = at(&s, 0);
    for f in 1..=20 {
        let p = at(&s, f);
        assert!(p.distance(prev) > 10.0, "it stopped at frame {f}: {prev:?} → {p:?}");
        prev = p;
    }
}

/// ADR 0128: a frame cut short by its allowance of work is still written, and every command
/// that writes it says so; a whole frame's results are as they always were. (The symbols hold
/// thousands of empty layers, so the allowance goes on looking at them and little is drawn.)
#[test]
fn exports_of_a_frame_too_large_to_draw_say_artwork_was_left_out() {
    let dir = std::env::temp_dir().join(format!("anicraft-left-out-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut large = anicraft_doc::sample::doubling(31);
    for sym in &mut large.library {
        let tl = &mut std::sync::Arc::make_mut(sym).timeline;
        for i in 0..5_000 {
            tl.layers.push(std::sync::Arc::new(anicraft_doc::Layer::new(anicraft_doc::LayerId(9_000 + i), "empty")));
        }
    }
    for (doc, cut) in [(large, true), (anicraft_doc::sample::doubling(6), false)] {
        let mut s = Session::new(doc);
        let at = |name: &str| dir.join(format!("{cut}-{name}")).display().to_string();
        let results = [
            s.info(),
            run(&mut s, "file.export_png", json!({"path": at("f.png"), "scale": 0.1})),
            run(&mut s, "file.export_svg", json!({"path": at("f.svg")})),
            run(&mut s, "file.export_png_sequence", json!({"dir": at("png"), "scale": 0.1})),
            run(&mut s, "file.export_svg_sequence", json!({"dir": at("svg")})),
            run(&mut s, "file.export_sprite_sheet", json!({"path": at("sheet.png"), "scale": 0.1})),
            run(&mut s, "file.export_gif", json!({"path": at("f.gif"), "scale": 0.1})),
            run(&mut s, "file.export_apng", json!({"path": at("a.png"), "scale": 0.1})),
        ];
        for v in &results {
            assert_eq!(v.get("left_out").and_then(Value::as_bool).unwrap_or(false), cut, "{v}");
            assert_eq!(v.get("warning").is_some(), cut, "{v}");
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// P-011: two raw fills side by side, their outlines joined along the edge they share, on a
/// shape tween that follows a motion guide. A guide places every element by its own origin, so
/// the stroke runs used to leave the fills and cross them. Each run rides with the fill it
/// edges, the same number of runs on both keys or not; the shared edge goes with the lower fill.
#[test]
fn guided_shape_tweens_keep_each_raw_outline_on_its_fill() {
    let mut s = Session::default();
    for (x, fill) in [(100, "#e63946"), (180, "#457b9d")] {
        run(&mut s, "draw.rect", json!({"x": x, "y": 240, "w": 80, "h": 80, "fill": fill, "stroke": "#000000", "stroke_width": 4, "object": false}));
    }
    let art = s.active_layer().unwrap().id;
    run(&mut s, "timeline.goto", json!({"frame": 20}));
    run(&mut s, "timeline.insert_keyframe", json!({}));
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "element.translate", json!({"dx": 440, "dy": 0}));
    run(&mut s, "timeline.goto", json!({"frame": 0}));
    run(&mut s, "timeline.create_shape_tween", json!({}));
    run(&mut s, "layer.add_motion_guide", json!({"layer": art.0}));
    for (a, b) in [((140, 280), (400, 80)), ((400, 80), (660, 280))] {
        run(&mut s, "draw.line", json!({"x0": a.0, "y0": a.1, "x1": b.0, "y1": b.1, "object": false}));
    }
    let length = |segs: &[(Vec2, Vec2)]| segs.iter().map(|(a, b)| a.distance(*b)).sum::<f32>();
    let on_art = |list: &anicraft_doc::DisplayList| (outline_segments(list.items.iter().filter(|i| i.layer == art && i.fill.is_some())), outline_segments(list.items.iter().filter(|i| i.layer == art && i.stroke.is_some())));
    let drawn = length(&on_art(&anicraft_doc::evaluate_scene(&s.doc, s.scene, 0)).1);
    assert!(drawn > 500.0, "seven sides of 80: {drawn}");
    for frame in [3, 5, 10, 15, 18] {
        let (fill, stroke) = on_art(&anicraft_doc::evaluate_scene(&s.doc, s.scene, frame));
        let stray = stroke.iter().flat_map(|&(a, b)| (0..=8).map(move |k| a.lerp(b, k as f32 / 8.0))).map(|p| distance_to(&fill, p)).fold(0.0, f32::max);
        assert!(stray < 0.5, "frame {frame}: a stroke is {stray} off the fills' outlines");
        assert!((length(&stroke) - drawn).abs() < 1.0, "frame {frame}: every run is still drawn: {} of {drawn}", length(&stroke));
    }
}

//! F5, F6 and F7 as the keys work in the editor (user reports #242 and #254).

use super::*;
use anicraft_doc::{Keyframe, LayerId};
use serde_json::json;
use std::sync::Arc;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    match s.execute(id, &p) {
        Ok(v) => v,
        Err(e) => panic!("{id} {p}: {e}"),
    }
}

fn spans(s: &Session, layer: LayerId) -> Vec<(u32, u32)> {
    s.timeline().layer(layer).unwrap().keyframes.iter().map(|k| (k.start, k.duration)).collect()
}

/// A layer whose keyframes are exactly `keys` (start, duration).
fn layer_with(s: &mut Session, keys: &[(u32, u32)]) -> LayerId {
    let id = LayerId(run(s, "layer.new", json!({}))["layer"].as_u64().unwrap());
    let l = s.layer_mut(Some(id)).unwrap();
    l.keyframes = keys.iter().map(|&(a, d)| Arc::new(Keyframe::new(a, d))).collect();
    id
}

#[test]
fn f5_with_no_frame_selection_extends_every_layer_that_reaches_the_playhead() {
    // The report's example: playhead at frame 5 (index 4).
    let mut s = Session::default();
    let l1 = layer_with(&mut s, &[(0, 8)]);
    let l2 = layer_with(&mut s, &[(0, 4)]);
    let l3 = layer_with(&mut s, &[(0, 6)]);
    let l4 = layer_with(&mut s, &[(0, 2), (2, 7)]);
    // Content only after the playhead, and a gap under it: both move along.
    let later = layer_with(&mut s, &[(6, 3)]);
    let gap = layer_with(&mut s, &[(0, 2), (7, 2)]);
    let first = s.timeline().layers.iter().find(|l| ![l1, l2, l3, l4, later, gap].contains(&l.id)).map(|l| l.id).unwrap();
    s.layer_mut(Some(first)).unwrap().keyframes = vec![Arc::new(Keyframe::new(0, 1))];
    s.layer = l2;
    s.set_frame(4);
    let v = run(&mut s, "timeline.insert_frame", json!({"all_layers": true}));
    assert_eq!(spans(&s, l1), vec![(0, 9)], "frames 1–8: extended");
    assert_eq!(spans(&s, l2), vec![(0, 4)], "frames 1–4 end before the playhead: unchanged, even when active");
    assert_eq!(spans(&s, l3), vec![(0, 7)], "frames 1–6: extended");
    assert_eq!(spans(&s, l4), vec![(0, 2), (2, 8)], "frames 1–9: extended");
    assert_eq!(spans(&s, later), vec![(7, 3)], "a key after the playhead moves one frame later");
    assert_eq!(spans(&s, gap), vec![(0, 2), (8, 2)], "a gap under the playhead grows by one");
    assert_eq!(spans(&s, first), vec![(0, 1)]);
    assert_eq!(v["layers"].as_array().unwrap().len(), 5);
    assert_eq!(s.frame, 4, "without advance the playhead stays");
    // One undo step takes it back on every layer.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(spans(&s, l1), vec![(0, 8)]);
    assert_eq!(spans(&s, l4), vec![(0, 2), (2, 7)]);
    assert_eq!(spans(&s, gap), vec![(0, 2), (7, 2)]);
}

#[test]
fn f5_past_every_layer_lengthens_the_active_one() {
    let mut s = Session::default();
    let a = layer_with(&mut s, &[(0, 3)]);
    let b = layer_with(&mut s, &[(0, 5)]);
    s.layer = a;
    s.set_frame(9);
    run(&mut s, "timeline.insert_frame", json!({"all_layers": true, "advance": true}));
    assert_eq!(spans(&s, a), vec![(0, 10)], "extended up to the playhead");
    assert_eq!(spans(&s, b), vec![(0, 5)]);
    assert_eq!(s.frame, 9, "the frame made is the playhead's own");
}

#[test]
fn f5_does_not_add_frames_to_the_active_folder() {
    let mut s = Session::default();
    let artwork = s.layer;
    let folder = LayerId(run(&mut s, "layer.new_folder", json!({}))["layer"].as_u64().unwrap());
    let params = json!({"all_layers": true, "advance": true});

    let v = run(&mut s, "timeline.insert_frame", params.clone());
    assert_eq!(v["layers"], json!([artwork.0]));
    assert_eq!(spans(&s, artwork), [(0, 2)]);
    assert!(spans(&s, folder).is_empty());

    s.set_frame(9);
    let err = s.execute("timeline.insert_frame", &params).unwrap_err();
    assert!(matches!(err, EngineError::State(message) if message == "a folder holds layers, not frames; pick a layer inside it"));
    assert!(spans(&s, folder).is_empty());
    assert_eq!(spans(&s, artwork), [(0, 2)]);
}

#[test]
fn f5_advance_moves_the_playhead_onto_the_new_frame() {
    let mut s = Session::default();
    let a = layer_with(&mut s, &[(0, 1)]);
    s.layer = a;
    for want in 1..4 {
        let v = run(&mut s, "timeline.insert_frame", json!({"layer": a.0, "advance": true}));
        assert_eq!(s.frame, want);
        assert_eq!(v["playhead"], json!(want));
    }
    assert_eq!(spans(&s, a), vec![(0, 4)], "holding F5 walks along, one frame each");
}

#[test]
fn f6_on_a_keyframe_keys_the_next_frame_and_follows() {
    let mut s = Session::default();
    let a = layer_with(&mut s, &[(0, 1)]);
    s.layer = a;
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10}));
    for want in 1..4 {
        run(&mut s, "timeline.insert_keyframe", json!({"advance": true}));
        assert_eq!(s.frame, want, "F6 on a keyframe makes the next one and goes there");
    }
    assert_eq!(spans(&s, a), vec![(0, 1), (1, 1), (2, 1), (3, 1)]);
    assert_eq!(s.timeline().layer(a).unwrap().keyframes[3].elements.len(), 1, "a copy of the drawing");
    // Inside a span (not on its key) F6 keys the playhead's own frame.
    run(&mut s, "timeline.insert_frame", json!({"layer": a.0, "frame": 3, "count": 3}));
    s.set_frame(5);
    run(&mut s, "timeline.insert_keyframe", json!({"advance": true}));
    assert_eq!(s.frame, 5);
    assert_eq!(spans(&s, a), vec![(0, 1), (1, 1), (2, 1), (3, 2), (5, 2)]);
    // Without advance (scripts), the old behaviour: nothing new on a keyframe.
    run(&mut s, "timeline.insert_keyframe", json!({}));
    assert_eq!(s.frame, 5);
    assert_eq!(spans(&s, a).len(), 5);
}

#[test]
fn f7_on_a_keyframe_makes_a_blank_one_next_instead_of_clearing() {
    let mut s = Session::default();
    let a = layer_with(&mut s, &[(0, 1)]);
    s.layer = a;
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10}));
    run(&mut s, "timeline.insert_blank_keyframe", json!({"advance": true}));
    assert_eq!(s.frame, 1);
    let l = s.timeline().layer(a).unwrap();
    assert_eq!(l.keyframes[0].elements.len(), 1, "the drawing is kept");
    assert!(l.keyframes[1].elements.is_empty(), "a blank key on the next frame");
    // Across two layers it advances only when both are on a keyframe.
    let b = layer_with(&mut s, &[(0, 4)]);
    run(&mut s, "timeline.insert_blank_keyframe", json!({"layers": [a.0, b.0], "frame": 1, "advance": true}));
    assert_eq!(s.frame, 1);
    assert_eq!(spans(&s, b), vec![(0, 1), (1, 3)]);
}

/// #272: with frames 3..=5 selected, F7 makes each of them a blank keyframe and F6 makes each a
/// keyframe of what it showed, on every selected layer, in one undo step. Keyframes already in
/// the range keep their drawings.
#[test]
fn f6_and_f7_over_a_range_key_every_frame() {
    let mut s = Session::default();
    let a = layer_with(&mut s, &[(0, 10)]);
    let b = layer_with(&mut s, &[(0, 4), (4, 6)]);
    for (layer, frame) in [(a, 0), (b, 0), (b, 4)] {
        s.layer = layer;
        s.set_frame(frame);
        run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10}));
    }
    let drawings = |s: &Session, id| s.timeline().layer(id).unwrap().keyframes.iter().map(|k| k.elements.len()).collect::<Vec<_>>();
    let before = s.doc.clone();
    run(&mut s, "timeline.insert_blank_keyframe", json!({"layers": [a.0, b.0], "frame": 3, "count": 3}));
    assert_eq!(spans(&s, a), vec![(0, 3), (3, 1), (4, 1), (5, 5)]);
    assert_eq!(drawings(&s, a), vec![1, 0, 0, 0], "the frames before the range keep the drawing");
    // Layer b already had a keyframe at 4: it stays, with its drawing.
    assert_eq!(spans(&s, b), vec![(0, 3), (3, 1), (4, 1), (5, 5)]);
    assert_eq!(drawings(&s, b), vec![1, 0, 1, 0]);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc, before, "one undo step for the whole range");

    // F6 over the same range: each frame is a keyframe showing what it showed.
    run(&mut s, "timeline.insert_keyframe", json!({"layers": [a.0, b.0], "frame": 3, "count": 3}));
    assert_eq!(spans(&s, a), vec![(0, 3), (3, 1), (4, 1), (5, 5)]);
    assert_eq!(drawings(&s, a), vec![1, 1, 1, 1]);
    assert_eq!(spans(&s, b), vec![(0, 3), (3, 1), (4, 1), (5, 5)]);
    assert_eq!(drawings(&s, b), vec![1, 1, 1, 1]);

    // The range is checked, and stops at the last frame the timeline allows.
    assert!(s.execute("timeline.insert_blank_keyframe", &json!({"frame": 0, "count": 0})).is_err());
    assert!(s.execute("timeline.insert_keyframe", &json!({"frame": 0, "count": 10_001})).is_err());
    let _ = s.execute("timeline.insert_blank_keyframe", &json!({"layer": a.0, "frame": MAX_FRAME - 1, "count": 50}));
    assert!(s.timeline().layer(a).unwrap().end_frame() <= MAX_FRAME + 1);
}

#[test]
fn advance_at_the_last_frame_stays_in_range() {
    let mut s = Session::default();
    let a = layer_with(&mut s, &[(MAX_FRAME - 1, 2)]);
    s.layer = a;
    s.set_frame(MAX_FRAME);
    assert!(s.execute("timeline.insert_frame", &json!({"advance": true})).is_err());
    s.layer_mut(Some(a)).unwrap().keyframes = vec![Arc::new(Keyframe::new(MAX_FRAME, 1))];
    let _ = s.execute("timeline.insert_keyframe", &json!({"advance": true}));
    assert!(s.frame <= MAX_FRAME);
}

/// #561: Next and Previous Frame (`.` and `,`) stop at the last and the first frame instead of
/// going round to the other end.
#[test]
fn stepping_stops_at_the_ends() {
    let mut s = Session::default();
    let l = s.layer;
    run(&mut s, "timeline.insert_frame", json!({"layer": l.0, "frame": 0, "count": 4}));
    let last = s.frame_count() - 1;
    run(&mut s, "timeline.goto", json!({"frame": last}));
    run(&mut s, "timeline.next_frame", json!({}));
    assert_eq!(s.frame, last, "the last frame stays");
    run(&mut s, "timeline.goto", json!({"frame": 0}));
    run(&mut s, "timeline.prev_frame", json!({}));
    assert_eq!(s.frame, 0, "the first frame stays");
    run(&mut s, "timeline.next_frame", json!({}));
    assert_eq!(s.frame, 1, "in between, one frame on");
}

/// Previous and Next Keyframe (#51; the test follows the one in outside PR #619): the active
/// layer's keyframes by default, any layer's when asked, and no move past the first or last.
#[test]
fn keyframe_stepping_follows_the_active_layer_or_every_layer_and_stops_at_the_ends() {
    let mut s = Session::default();
    let a = layer_with(&mut s, &[(0, 5), (5, 9), (14, 6)]);
    let b = layer_with(&mut s, &[(0, 9), (9, 11)]);
    run(&mut s, "layer.select", json!({"layer": a.0}));
    let go = |s: &mut Session, id: &str, p: Value| run(s, id, p)["frame"].as_u64().unwrap();

    run(&mut s, "timeline.goto", json!({"frame": 2}));
    assert_eq!(go(&mut s, "timeline.next_keyframe", json!({})), 5, "from inside a span, its end");
    assert_eq!(go(&mut s, "timeline.next_keyframe", json!({})), 14, "layer b's keyframe at 9 is not the active layer's");
    let stay = run(&mut s, "timeline.next_keyframe", json!({}));
    assert_eq!((stay["frame"].as_u64(), stay["moved"].as_bool()), (Some(14), Some(false)), "after the last keyframe it stays, and says so");
    assert_eq!(go(&mut s, "timeline.prev_keyframe", json!({"all_layers": true})), 9);
    assert_eq!(go(&mut s, "timeline.prev_keyframe", json!({"layer": b.0})), 0);
    assert_eq!(go(&mut s, "timeline.prev_keyframe", json!({})), 0, "before the first keyframe it stays");
    assert_eq!(s.frame, 0);

    // A folder has no keyframes: asked for alone it is refused with the reason, and among
    // every layer it changes nothing.
    let folder = run(&mut s, "layer.new_folder", json!({}))["layer"].as_u64().unwrap();
    assert!(s.execute("timeline.next_keyframe", &json!({"layer": folder})).is_err());
    assert_eq!(go(&mut s, "timeline.next_keyframe", json!({"all_layers": true})), 5);
}

/// #985: Create Classic Tween and Create Shape Tween act on every selected layer whose span
/// meets the selected frames, skipping folders and layers with no keyframe in range, in one
/// undo step.
#[test]
fn create_tween_over_range_tweens_every_selected_layer() {
    let mut s = Session::default();
    let a = s.layer;
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 20, "h": 20}));
    run(&mut s, "timeline.insert_keyframe", json!({"layer": a.0, "frame": 10}));

    let b = LayerId(run(&mut s, "layer.new", json!({}))["layer"].as_u64().unwrap());
    s.layer = b;
    s.set_frame(0);
    run(&mut s, "draw.rect", json!({"x": 40, "y": 0, "w": 20, "h": 20}));
    run(&mut s, "timeline.insert_keyframe", json!({"layer": b.0, "frame": 10}));

    // Third layer only has frame 0 (empty at frames 1..); plus a folder.
    let empty = layer_with(&mut s, &[(0, 1)]);
    let folder = LayerId(run(&mut s, "layer.new_folder", json!({"wrap": false}))["layer"].as_u64().unwrap());

    let tween_kind = |s: &Session, id: LayerId, idx: usize| s.timeline().layer(id).unwrap().keyframes[idx].tween.as_ref().map(|t| t.kind);
    let before = s.doc.clone();

    // Selecting frames 3..=5 (inside both 0..10 spans, not covering them whole) tweens both
    // artwork layers, skips the empty layer and ignores the folder.
    let v = run(&mut s, "timeline.create_tween", json!({"layers": [a.0, b.0, empty.0, folder.0], "frame": 3, "count": 3}));
    assert_eq!(v["tweened"], json!(2));
    assert_eq!(v["tween"], json!(0));
    assert_eq!(v["kind"], json!("classic"));
    assert_eq!(v["easing"], json!("Linear"));
    assert_eq!(tween_kind(&s, a, 0), Some(anicraft_doc::TweenKind::Classic));
    assert_eq!(tween_kind(&s, a, 1), None, "keyframe at 10 is outside frames 3..=5");
    assert_eq!(tween_kind(&s, b, 0), Some(anicraft_doc::TweenKind::Classic));
    assert_eq!(tween_kind(&s, b, 1), None);
    assert_eq!(tween_kind(&s, empty, 0), None, "layer with no keyframe in 3..=5 is skipped");

    // One undo restores every layer.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc, before, "one undo restores both layers");

    // A range with no eligible keyframe on any target layer errors and changes nothing.
    let err = s.execute("timeline.create_tween", &json!({"layers": [empty.0, folder.0], "frame": 3, "count": 3})).unwrap_err();
    assert!(matches!(err, EngineError::State(_)), "expected state error, got {err:?}");
    assert_eq!(s.doc, before, "a refused range tween changes nothing");

    // A range covering two spans on one layer tweens both.
    run(&mut s, "timeline.insert_keyframe", json!({"layer": a.0, "frame": 5}));
    let v = run(&mut s, "timeline.create_tween", json!({"layer": a.0, "frame": 3, "count": 5}));
    assert_eq!(v["tweened"], json!(2));
    assert_eq!(tween_kind(&s, a, 0), Some(anicraft_doc::TweenKind::Classic));
    assert_eq!(tween_kind(&s, a, 1), Some(anicraft_doc::TweenKind::Classic));
    assert_eq!(tween_kind(&s, a, 2), None, "keyframe at 10 is outside frames 3..=7");
}

#[test]
fn create_tween_over_a_range_longer_than_ten_thousand_frames() {
    let mut s = Session::default();
    let a = s.layer;
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 20, "h": 20}));
    run(&mut s, "timeline.insert_keyframe", json!({"layer": a.0, "frame": 12_000}));
    run(&mut s, "timeline.insert_keyframe", json!({"layer": a.0, "frame": 12_005}));
    let tween_kind = |s: &Session, idx: usize| s.timeline().layer(a).unwrap().keyframes[idx].tween.as_ref().map(|t| t.kind);

    // A 12,001-frame selection is above insertion's 10,000 cap but inside the timeline.
    let v = run(&mut s, "timeline.create_tween", json!({"layers": [a.0], "frame": 0, "count": 12_001}));
    assert_eq!(v["tweened"], json!(2));
    assert_eq!(tween_kind(&s, 0), Some(anicraft_doc::TweenKind::Classic));

    // Past the timeline length is still refused.
    let err = s.execute("timeline.create_shape_tween", &json!({"layers": [a.0], "frame": 0, "count": crate::MAX_FRAME + 2})).unwrap_err();
    assert!(matches!(err, EngineError::Param(_)), "expected param error, got {err:?}");
}

#[test]
fn create_shape_tween_over_range_tweens_every_selected_layer_and_clears_hints_on_classic() {
    let mut s = Session::default();
    let a = s.layer;
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 20, "h": 20}));
    run(&mut s, "timeline.insert_blank_keyframe", json!({"layer": a.0, "frame": 10}));
    s.set_frame(10);
    run(&mut s, "draw.ellipse", json!({"x": 100, "y": 0, "w": 20, "h": 20}));

    let b = LayerId(run(&mut s, "layer.new", json!({}))["layer"].as_u64().unwrap());
    s.layer = b;
    s.set_frame(0);
    run(&mut s, "draw.rect", json!({"x": 0, "y": 40, "w": 20, "h": 20}));
    run(&mut s, "timeline.insert_blank_keyframe", json!({"layer": b.0, "frame": 10}));
    s.set_frame(10);
    run(&mut s, "draw.ellipse", json!({"x": 100, "y": 40, "w": 20, "h": 20}));

    let before = s.doc.clone();
    let v = run(&mut s, "timeline.create_shape_tween", json!({"layers": [a.0, b.0], "frame": 4, "count": 2, "easing": "QuadIn"}));
    assert_eq!(v["tweened"], json!(2));
    assert_eq!(v["tween"], json!(0));
    assert_eq!(v["kind"], json!("shape"));
    assert_eq!(v["easing"], json!("Quad In"));
    for id in [a, b] {
        let t = s.timeline().layer(id).unwrap().keyframes[0].tween.as_ref().expect("shape tween");
        assert_eq!(t.kind, anicraft_doc::TweenKind::Shape);
        assert_eq!(t.easing, anicraft_doc::Easing::QuadIn);
    }

    // Add shape hints to both layers, then switch both back to classic tween over the range:
    // hints are cleared on both layers, matching the single-layer case.
    for id in [a, b] {
        s.layer = id;
        s.set_frame(0);
        run(&mut s, "tween.add_hint", json!({}));
        assert_eq!(s.timeline().layer(id).unwrap().keyframes[0].hints.len(), 1);
    }
    let v = run(&mut s, "timeline.create_tween", json!({"layers": [a.0, b.0], "frame": 4, "count": 2}));
    assert_eq!(v["tweened"], json!(2));
    assert_eq!(v["kind"], json!("classic"));
    for id in [a, b] {
        let k = &s.timeline().layer(id).unwrap().keyframes[0];
        assert_eq!(k.tween.as_ref().map(|t| t.kind), Some(anicraft_doc::TweenKind::Classic));
        assert!(k.hints.is_empty(), "switching to classic clears shape hints on layer {}", id.0);
    }

    // Undoing the classic switch restores shape tweens and hints; undoing again to before.
    run(&mut s, "edit.undo", json!({}));
    for id in [a, b] {
        let k = &s.timeline().layer(id).unwrap().keyframes[0];
        assert_eq!(k.tween.as_ref().map(|t| t.kind), Some(anicraft_doc::TweenKind::Shape));
        assert_eq!(k.hints.len(), 1);
    }
    // Undo the two hint additions and the initial shape tween creation.
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc, before);
}

#[test]
fn create_tween_single_layer_keeps_its_result_json() {
    let mut s = Session::default();
    let a = s.layer;
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 20, "h": 20}));
    run(&mut s, "timeline.insert_keyframe", json!({"layer": a.0, "frame": 10}));

    let v = run(&mut s, "timeline.create_tween", json!({"layer": a.0, "frame": 3}));
    assert_eq!(v, json!({"tween": 0, "easing": "Linear", "kind": "classic"}));

    let v = run(&mut s, "timeline.create_shape_tween", json!({"layer": a.0, "frame": 3, "easing": "QuadOut"}));
    assert_eq!(v, json!({"tween": 0, "easing": "Quad Out", "kind": "shape"}));
}

/// #985: Remove Tween acts on every selected layer whose span in range has a tween (classic,
/// shape or motion), leaving untweened layers, out-of-range spans and folders alone, in one
/// undo step.
#[test]
fn remove_tween_over_range_removes_tweens_from_every_selected_layer() {
    let mut s = Session::default();
    let a = s.layer;
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 20, "h": 20}));
    run(&mut s, "timeline.insert_keyframe", json!({"layer": a.0, "frame": 10}));
    run(&mut s, "timeline.insert_keyframe", json!({"layer": a.0, "frame": 15}));
    run(&mut s, "timeline.create_tween", json!({"layer": a.0, "frame": 0}));
    run(&mut s, "timeline.create_tween", json!({"layer": a.0, "frame": 10}));

    let b = LayerId(run(&mut s, "layer.new", json!({}))["layer"].as_u64().unwrap());
    s.layer = b;
    s.set_frame(0);
    run(&mut s, "draw.rect", json!({"x": 40, "y": 0, "w": 20, "h": 20}));
    run(&mut s, "timeline.insert_blank_keyframe", json!({"layer": b.0, "frame": 10}));
    s.set_frame(10);
    run(&mut s, "draw.ellipse", json!({"x": 100, "y": 0, "w": 20, "h": 20}));
    run(&mut s, "timeline.create_shape_tween", json!({"layer": b.0, "frame": 0}));
    s.set_frame(0);
    run(&mut s, "tween.add_hint", json!({}));

    let m = LayerId(run(&mut s, "layer.new", json!({}))["layer"].as_u64().unwrap());
    s.layer = m;
    s.set_frame(0);
    run(&mut s, "draw.rect", json!({"x": 0, "y": 40, "w": 20, "h": 20}));
    run(&mut s, "timeline.create_motion_tween", json!({"layer": m.0, "frame": 0}));
    run(&mut s, "motion.set_key", json!({"layer": m.0, "property": "x", "frame": 0, "value": 50}));
    run(&mut s, "motion.set_key", json!({"layer": m.0, "property": "x", "frame": 10, "value": 150}));

    // Untweened layer covering the range, empty layer ending before it, and a folder.
    let plain = LayerId(run(&mut s, "layer.new", json!({}))["layer"].as_u64().unwrap());
    s.layer = plain;
    s.set_frame(0);
    run(&mut s, "draw.rect", json!({"x": 80, "y": 40, "w": 20, "h": 20}));
    run(&mut s, "timeline.insert_keyframe", json!({"layer": plain.0, "frame": 10}));
    let empty = layer_with(&mut s, &[(0, 1)]);
    let folder = LayerId(run(&mut s, "layer.new_folder", json!({"wrap": false}))["layer"].as_u64().unwrap());

    let plain_before = s.timeline().layer(plain).unwrap().clone();
    let before = s.doc.clone();
    let v = run(&mut s, "timeline.remove_tween", json!({"layers": [a.0, b.0, m.0, plain.0, empty.0, folder.0], "frame": 3, "count": 3}));
    assert_eq!(v, json!({"removed": 0, "removed_count": 3}));
    assert!(s.timeline().layer(a).unwrap().keyframes[0].tween.is_none(), "in-range classic tween removed");
    assert!(s.timeline().layer(a).unwrap().keyframes[1].tween.is_some(), "out-of-range tween at frame 10 stays");
    assert!(s.timeline().layer(b).unwrap().keyframes[0].tween.is_none(), "shape tween removed");
    assert!(s.timeline().layer(b).unwrap().keyframes[0].hints.is_empty(), "shape hints cleared");
    assert!(s.timeline().layer(m).unwrap().keyframes[0].motion.is_none(), "motion tween removed");
    assert_eq!(s.timeline().layer(m).unwrap().keyframes[0].elements[0].transform.translation().x, 50.0, "motion tween baked its first frame");
    assert_eq!(s.timeline().layer(plain).unwrap(), &plain_before, "untweened layer unchanged");

    // One undo restores every removed tween, shape hint and motion tween.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc, before, "one undo restores all removed tweens");

    // A selection with no tween on any selected layer refuses and changes nothing.
    let err = s.execute("timeline.remove_tween", &json!({"layers": [plain.0, empty.0, folder.0], "frame": 3, "count": 3})).unwrap_err();
    assert!(matches!(err, EngineError::State(ref msg) if msg == "no tween in the selected frames to remove"), "got {err:?}");
    assert_eq!(s.doc, before);

    // Count bounds match create_tween, and a range spanning two tweens on one layer removes both.
    assert!(matches!(s.execute("timeline.remove_tween", &json!({"layers": [a.0], "frame": 0, "count": 0})), Err(EngineError::Param(_))));
    assert!(matches!(s.execute("timeline.remove_tween", &json!({"layers": [a.0], "frame": 0, "count": MAX_FRAME + 2})), Err(EngineError::Param(_))));
    let v = run(&mut s, "timeline.remove_tween", json!({"layer": a.0, "frame": 3, "count": 10}));
    assert_eq!(v, json!({"removed": 0, "removed_count": 2}));
    assert!(s.timeline().layer(a).unwrap().keyframes[0].tween.is_none());
    assert!(s.timeline().layer(a).unwrap().keyframes[1].tween.is_none());
}

#[test]
fn remove_tween_single_layer_keeps_its_behaviour_and_errors() {
    let mut s = Session::default();
    let a = s.layer;
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 20, "h": 20}));
    run(&mut s, "timeline.insert_keyframe", json!({"layer": a.0, "frame": 10}));
    run(&mut s, "timeline.create_tween", json!({"layer": a.0, "frame": 0}));

    let b = LayerId(run(&mut s, "layer.new", json!({}))["layer"].as_u64().unwrap());
    s.layer = b;
    s.set_frame(0);
    run(&mut s, "draw.rect", json!({"x": 40, "y": 0, "w": 20, "h": 20}));
    run(&mut s, "timeline.insert_keyframe", json!({"layer": b.0, "frame": 10}));
    run(&mut s, "timeline.create_tween", json!({"layer": b.0, "frame": 0}));

    // Single-layer mode (no layers/count) returns {"removed": start} and leaves other layers alone.
    let v = run(&mut s, "timeline.remove_tween", json!({"layer": a.0, "frame": 3}));
    assert_eq!(v, json!({"removed": 0}));
    assert!(s.timeline().layer(a).unwrap().keyframes[0].tween.is_none());
    assert!(s.timeline().layer(b).unwrap().keyframes[0].tween.is_some());

    // Calling again on the untweened keyframe still succeeds in single-layer mode, and an empty frame still errors.
    assert_eq!(run(&mut s, "timeline.remove_tween", json!({"layer": a.0, "frame": 3})), json!({"removed": 0}));
    assert!(matches!(s.execute("timeline.remove_tween", &json!({"layer": a.0, "frame": 25})), Err(EngineError::State(_))));
}

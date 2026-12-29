//! Structural regression tests for Stagger Frames.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::{MAX_FRAME, Session, format};
use anicraft_doc::{
    Easing, Element, ElementId, ElementKind, FrameScript, FrameSound, Keyframe, Layer, LayerId, LayerKind, MotionTween, Paint, Property, Rgba, Shape,
    SoundId, Tween, TweenKind, evaluate_layer_elements,
};
use anicraft_geom::{Affine, Path};
use serde_json::{Value, json};
use std::sync::Arc;

fn layer(s: &mut Session, name: &str, kind: LayerKind, keys: Vec<Keyframe>) -> LayerId {
    let id = LayerId(s.doc.alloc_id());
    let mut layer = Layer::new(id, name);
    layer.kind = kind;
    layer.keyframes = keys.into_iter().map(Arc::new).collect();
    s.doc.timeline_mut(0).layers.push(Arc::new(layer));
    id
}

fn drawing(start: u32, duration: u32, id: u64, x: f32) -> Keyframe {
    let mut key = Keyframe::new(start, duration);
    key.elements.push(Arc::new(Element {
        id: ElementId(id),
        name: String::new(),
        transform: Affine::translate(x, 0.0),
        color: Default::default(),
        kind: ElementKind::Shape(Shape::filled(Path::rect(0.0, 0.0, 5.0, 5.0), Paint::Solid(Rgba::BLACK))),
    }));
    key
}

fn stagger(s: &mut Session, ids: &[LayerId], frame: u32, count: u32, interval: i64, hold: bool, overwrite: bool) -> crate::Result<Value> {
    let layers: Vec<_> = ids.iter().map(|id| id.0).collect();
    s.execute(
        "timeline.stagger_frames",
        &json!({"layers": layers, "frame": frame, "count": count, "interval": interval, "hold_first": hold, "overwrite": overwrite}),
    )
}

fn spans(s: &Session, id: LayerId) -> Vec<(u32, u32)> {
    s.timeline().layer(id).unwrap().keyframes.iter().map(|k| (k.start, k.duration)).collect()
}

#[test]
fn stagger_preview_matches_committed_exposures_across_cuts_gaps_and_padding() {
    for interval in [-3_i32, 3] {
        for overwrite in [false, true] {
            for hold in [false, true] {
                for padding in ["none", "empty", "held"] {
                    for selection in [0..15, 2..10, 2..19, 13..16, 18..20] {
                        check_projection(selection, interval, overwrite, hold, padding);
                    }
                }
            }
        }
    }
}

fn check_projection(selection: std::ops::Range<u32>, interval: i32, overwrite: bool, hold: bool, padding: &str) {
    use crate::cmds_stagger::{RowEdit, displaced_end};
    let mut s = Session::default();
    let anchor = layer(&mut s, "Long", LayerKind::Normal, vec![drawing(0, 41, 100, 0.0)]);
    let mixed = layer(&mut s, "Mixed", LayerKind::Normal, vec![
        drawing(0, 4, 101, 0.0), Keyframe::new(4, 3), drawing(7, 4, 102, 5.0), Keyframe::new(11, 2), drawing(16, 10, 103, 9.0),
    ]);
    let short = layer(&mut s, "Short", LayerKind::Normal, vec![drawing(0, 3, 104, 0.0)]);
    let dense = layer(&mut s, "Dense", LayerKind::Normal, (0..36).map(|f| Keyframe::new(f, 1)).collect());
    let ids = [anchor, mixed, short, dense];
    let rows = ids.iter().enumerate().map(|(i, &id)| {
        let rank = if interval < 0 { ids.len() - 1 - i } else { i };
        let edit = RowEdit { selection: selection.clone(), delay: rank as u32 * interval.unsigned_abs(), hold, overwrite, stretch_tweens: false };
        (s.timeline().layer(id).unwrap().clone(), edit)
    }).collect::<Vec<_>>();
    let target = rows.iter().map(|(l, edit)| displaced_end(l, selection.start, selection.end, edit.delay, overwrite)).max().unwrap();
    let pad = (padding != "none").then_some((target, padding == "held"));
    let mut projections = Vec::new();
    for (original, edit) in rows {
        for window in [0..6, 6..16, 16..23, 23..40, 40..55] {
            let projected = edit.preview(&s, &original, window.clone(), pad).unwrap();
            if original.id == dense && window.start == 0 {
                assert!(projected.len() < original.keyframes.len(), "a narrow view must omit distant keys");
            }
            projections.push((original.id, window, projected));
        }
    }
    s.execute("timeline.stagger_frames", &json!({
        "layers": ids.map(|id| id.0), "frame": selection.start, "count": selection.end - selection.start,
        "interval": interval, "hold_first": hold, "overwrite": overwrite, "padding": padding,
    })).unwrap();
    for (id, window, projected) in projections {
        let committed = s.timeline().layer(id).unwrap();
        let spans = |keys: &[Arc<Keyframe>]| keys.iter().filter(|k| k.start < window.end && k.end() > window.start)
            .map(|k| (k.start, k.end(), k.elements.is_empty())).collect::<Vec<_>>();
        assert_eq!(spans(&projected), spans(&committed.keyframes), "{id:?} {selection:?} {interval} {overwrite} {hold} {padding} {window:?}");
    }
}

#[test]
fn stagger_guided_cut_keeps_the_displayed_position_in_the_hold_and_moved_key() {
    for overwrite in [false, true] {
        let mut s = Session::default();
        let mut path = Path::new();
        path.move_to(anicraft_geom::Vec2::ZERO).line_to(anicraft_geom::Vec2::new(80.0, 0.0)).line_to(anicraft_geom::Vec2::new(80.0, 80.0));
        let mut line = drawing(0, 20, 101, 0.0);
        Arc::make_mut(&mut line.elements[0]).kind = ElementKind::Shape(Shape::filled(path, Paint::Solid(Rgba::BLACK)).with_stroke(Rgba::BLACK, 1.0));
        let guide = layer(&mut s, "Guide", LayerKind::Guide, vec![line]);
        let mut first = drawing(0, 10, 102, 0.0);
        first.tween = Some(Tween { easing: Easing::Linear, ..Default::default() });
        let mut last = drawing(10, 1, 102, 80.0);
        Arc::make_mut(&mut last.elements[0]).transform = Affine::translate(80.0, 80.0);
        let moving = layer(&mut s, "Moving", LayerKind::Normal, vec![first, last]);
        s.doc.timeline_mut(0).layer_mut(moving).unwrap().parent = Some(guide);
        stagger(&mut s, &[guide, moving], 5, 6, 2, true, overwrite).unwrap();
        let row = s.timeline().layer(moving).unwrap();
        for frame in [5, 7] {
            let pos = row.keyframe_at(frame).unwrap().elements[0].transform.translation();
            assert!((pos.x - 80.0).abs() < 0.001 && pos.y.abs() < 0.001, "{pos:?}");
        }
    }
}

#[test]
fn stagger_canonical_overwrite_and_ripple_for_both_directions_and_holds() {
    for interval in [-1, 1] {
        for overwrite in [false, true] {
            for hold in [false, true] {
                let mut s = Session::default();
                let anchor = s.layer;
                let mut first = drawing(9, 3, 100, 10.0);
                first.label = "Source".into();
                first.sound = Some(FrameSound::new(SoundId(1)));
                first.script = Some(FrameScript::Actions(vec![anicraft_doc::Action::Stop { target: anicraft_doc::actions::Target::this() }]));
                let middle = drawing(12, 3, 101, 20.0);
                let last = drawing(15, 1, 102, 30.0);
                let edited = layer(&mut s, "Edited", LayerKind::Normal, vec![first.clone(), middle, last]);
                if interval < 0 {
                    s.doc.timeline_mut(0).layers.swap(0, 1);
                }
                let last = s.timeline().layer(edited).unwrap().keyframes[2].clone();
                let original = s.doc.clone();
                let anchor_arc = s.timeline().layers.iter().find(|l| l.id == anchor).unwrap().clone();
                s.mark_saved();
                assert_eq!(stagger(&mut s, &[edited, anchor], 9, 3, interval, hold, overwrite).unwrap()["changed"], 1);
                let expected = if overwrite { vec![(9, 1), (10, 5), (15, 1)] } else { vec![(9, 1), (10, 3), (13, 3), (16, 1)] };
                assert_eq!(spans(&s, edited), expected);
                let l = s.timeline().layer(edited).unwrap();
                let fill = l.keyframe_at(9).unwrap();
                assert_eq!(fill.elements.len(), usize::from(hold));
                assert!(fill.label.is_empty() && fill.sound.is_none() && fill.script.is_none());
                let moved = l.keyframe_at(10).unwrap();
                assert_eq!((&moved.label, &moved.sound, &moved.script), (&first.label, &first.sound, &first.script));
                assert_eq!(l.keyframe_at(14).unwrap().elements[0].id, ElementId(if overwrite { 100 } else { 101 }));
                if overwrite {
                    assert!(Arc::ptr_eq(&l.keyframes[2], &last));
                }
                assert!(Arc::ptr_eq(s.timeline().layers.iter().find(|l| l.id == anchor).unwrap(), &anchor_arc));
                assert_eq!(s.history().undo_len(), 1);
                assert!(s.is_dirty());
                let changed = s.doc.clone();
                s.undo().unwrap();
                assert_eq!(s.doc, original);
                assert!(!s.is_dirty());
                s.redo().unwrap();
                assert_eq!(s.doc, changed);
            }
        }
    }
}

#[test]
fn stagger_counts_deliberately_selected_rows_and_preserves_blank_timing() {
    let mut s = Session::default();
    let anchor = s.layer;
    let folder = layer(&mut s, "Folder", LayerKind::Folder, vec![]);
    let void = layer(&mut s, "Void", LayerKind::Normal, vec![]);
    let mask = layer(&mut s, "Mask", LayerKind::Mask, vec![Keyframe::new(0, 2), Keyframe::new(7, 2), Keyframe::new(11, 1)]);
    let guide = layer(&mut s, "Guide", LayerKind::Guide, vec![Keyframe::new(7, 2)]);
    let unrelated = layer(&mut s, "Unrelated", LayerKind::Normal, vec![Keyframe::new(7, 1)]);
    let mask_layer = s.doc.timeline_mut(0).layer_mut(mask).unwrap();
    mask_layer.locked = true;
    mask_layer.visible = false;
    assert_eq!(stagger(&mut s, &[guide, mask, void, folder, anchor, guide], 3, 5, 2, true, false).unwrap()["changed"], 2);
    assert_eq!(spans(&s, mask), [(0, 2), (3, 4), (11, 2), (15, 1)]);
    assert_eq!(spans(&s, guide), [(3, 6), (13, 2)]);
    assert_eq!(spans(&s, unrelated), [(7, 1)]);
    assert!(spans(&s, folder).is_empty() && spans(&s, void).is_empty());
}

#[test]
fn stagger_marker_free_overwrite_handles_overlap_touching_and_disjoint_ranges() {
    for (delay, expected) in
        [(1, vec![(0, 2), (2, 1), (3, 7), (10, 1)]), (3, vec![(0, 2), (2, 3), (5, 5), (10, 1)]), (5, vec![(0, 2), (2, 5), (7, 3), (10, 1)])]
    {
        let mut s = Session::default();
        let a = s.layer;
        s.doc.next_id = s.doc.next_id.max(102);
        let b = layer(&mut s, "No key start in selection", LayerKind::Normal, vec![drawing(0, 10, 100, 20.0), drawing(10, 1, 101, 70.0)]);
        stagger(&mut s, &[a, b], 2, 3, delay, false, true).unwrap();
        assert_eq!(spans(&s, b), expected);
        assert!(s.timeline().layer(b).unwrap().keyframe_at(2).unwrap().elements.is_empty());
        assert_eq!(s.timeline().layer(b).unwrap().keyframe_at(2 + u32::try_from(delay).unwrap()).unwrap().elements[0].id, ElementId(100));
        assert_eq!(format::from_json(&format::to_json(&s.doc).unwrap()).unwrap(), s.doc);
    }
}

#[test]
fn stagger_overwrites_with_real_blank_exposures_and_uncovered_cells() {
    let mut s = Session::default();
    let a = s.layer;
    let b = layer(&mut s, "Gaps", LayerKind::Normal, vec![Keyframe::new(1, 1), drawing(4, 5, 100, 0.0), drawing(10, 1, 101, 0.0)]);
    stagger(&mut s, &[a, b], 0, 3, 5, true, true).unwrap();
    let l = s.timeline().layer(b).unwrap();
    assert_eq!(spans(&s, b), [(0, 5), (6, 1), (10, 1)]);
    assert!(l.keyframe_at(4).unwrap().elements.is_empty());
    assert!(l.keyframe_at(5).is_none() && l.keyframe_at(7).is_none());
    assert!(l.keyframe_at(6).unwrap().elements.is_empty());
}

#[test]
fn stagger_creates_native_starts_inside_tweens() {
    for kind in [Some(TweenKind::Classic), Some(TweenKind::Shape), None] {
        let mut s = Session::default();
        let a = s.layer;
        let mut first = drawing(0, 8, 100, 0.0);
        if let Some(kind) = kind {
            first.tween = Some(Tween::new(Easing::QuadInOut, kind));
        } else {
            let mut motion = MotionTween::new(ElementId(100));
            motion.set_key(Property::X, 7, 70.0, 0.0);
            first.motion = Some(motion);
        }
        let b = layer(&mut s, "Tween", LayerKind::Normal, vec![first, drawing(8, 2, 100, 80.0)]);
        stagger(&mut s, &[a, b], 3, 3, 2, true, false).unwrap();
        assert_eq!(spans(&s, b), [(0, 3), (3, 2), (5, 5), (10, 2)]);
        let l = s.timeline().layer(b).unwrap();
        let inserted = l.keyframe_at(3).unwrap();
        assert!(inserted.tween.is_none() && inserted.motion.is_none());
        let moved = l.keyframe_at(5).unwrap();
        assert_eq!(moved.tween.as_ref().map(|t| t.kind), kind);
        assert_eq!(moved.motion.is_some(), kind.is_none());
        assert_eq!(inserted.elements[0].id, moved.elements[0].id);
        let x = |frame| evaluate_layer_elements(l, frame).unwrap().1[0].transform.translation().x;
        assert!(x(7) > x(5));
    }
}

#[test]
fn stagger_stretches_only_the_tween_in_a_mixed_ripple_and_undo_restores_both_rows() {
    for interval in [-7, 7] {
        for kind in [Some(TweenKind::Classic), Some(TweenKind::Shape), None] {
            let mut s = Session::default();
            let anchor = s.layer;
            let mut first = drawing(0, 8, 100, 0.0);
            if let Some(kind) = kind {
                first.tween = Some(Tween::new(Easing::QuadInOut, kind));
            } else {
                let mut motion = MotionTween::new(ElementId(100));
                motion.set_key(Property::X, 3, 30.0, 0.0);
                motion.set_key(Property::X, 7, 70.0, 0.0);
                first.motion = Some(motion);
            }
            let tween = layer(&mut s, "Tween", LayerKind::Normal, vec![first, drawing(8, 2, 100, 80.0), drawing(14, 2, 100, 20.0)]);
            let still = layer(&mut s, "Still", LayerKind::Normal, vec![drawing(3, 4, 101, 5.0)]);
            if interval < 0 {
                s.doc.timeline_mut(0).layers.reverse();
            }
            let original = s.doc.clone();
            let history = s.history_len();
            let edit = crate::cmds_stagger::RowEdit { selection: 3..6, delay: 7, hold: true, overwrite: false, stretch_tweens: true };
            let preview = edit.preview(&s, s.timeline().layer(tween).unwrap(), 0..25, None).unwrap();
            s.execute("timeline.stagger_frames", &json!({
                "layers": [anchor.0, tween.0, still.0], "frame": 3, "count": 3, "interval": interval,
                "hold_first": true, "stretch_tweens": true
            })).unwrap();
            let row = s.timeline().layer(tween).unwrap();
            assert_eq!(preview, row.keyframes);
            assert_eq!(spans(&s, tween), [(0, 15), (15, 2), (21, 2)]);
            assert_eq!(row.keyframes[0].tween, original.timeline(0).layer(tween).unwrap().keyframes[0].tween);
            if kind.is_none() {
                let motion = row.keyframes[0].motion.as_ref().unwrap();
                assert_eq!(motion.key_frames(), [0, 6, 14], "motion keys follow the resized span");
            }
            let held = s.timeline().layer(still).unwrap().keyframe_at(3).unwrap();
            assert_eq!(held.duration, 14);
            assert!(!held.elements.is_empty());
            assert_eq!(s.history_len(), history + 1);
            s.undo().unwrap();
            assert_eq!(s.doc, original);
        }
    }
}

#[test]
fn stagger_stretch_ignores_authored_boundaries_and_overwrite() {
    for (frame, overwrite) in [(0, false), (8, false), (3, true)] {
        let mut s = Session::default();
        let anchor = s.layer;
        let mut first = drawing(0, 8, 100, 0.0);
        first.tween = Some(Tween::new(Easing::Linear, TweenKind::Classic));
        let tween = layer(&mut s, "Tween", LayerKind::Normal, vec![first, drawing(8, 3, 100, 80.0)]);
        stagger(&mut s, &[anchor, tween], frame, 2, 2, false, overwrite).unwrap();
        let ordinary = s.doc.clone();
        s.undo().unwrap();
        s.execute("timeline.stagger_frames", &json!({
            "layers": [anchor.0, tween.0], "frame": frame, "count": 2, "interval": 2,
            "overwrite": overwrite, "stretch_tweens": true
        })).unwrap();
        assert_eq!(s.doc, ordinary);
    }
}

#[test]
fn stagger_limit_failure_leaves_no_partial_edit_and_zero_keeps_redo() {
    let mut s = Session::default();
    let a = s.layer;
    let b = layer(&mut s, "Editable", LayerKind::Normal, vec![Keyframe::new(0, 5)]);
    let c = layer(&mut s, "At the limit", LayerKind::Normal, vec![Keyframe::new(0, MAX_FRAME + 1)]);
    s.mark_saved();
    s.execute("layer.rename", &json!({"layer": b.0, "name": "After"})).unwrap();
    s.undo().unwrap();
    let original = s.doc.clone();
    let state = (s.state, s.revision, s.history().undo_len(), s.history().redo_len(), s.is_dirty());
    for (hold, overwrite) in [(false, false), (true, false), (false, true), (true, true)] {
        assert_eq!(stagger(&mut s, &[a, b, c], 0, 3, 0, hold, overwrite).unwrap()["changed"], 0);
    }
    assert!(stagger(&mut s, &[a, b, c], 0, 3, 1, false, false).is_err());
    assert!(stagger(&mut s, &[a, b, c], MAX_FRAME, 2, 1, false, true).is_err());
    assert!(stagger(&mut s, &[a, b, c], 0, 3, i64::MIN, false, true).is_err());
    assert_eq!(s.doc, original);
    assert_eq!((s.state, s.revision, s.history().undo_len(), s.history().redo_len(), s.is_dirty()), state);
    s.redo().unwrap();
    assert_eq!(s.timeline().layer(b).unwrap().name, "After");
}

#[test]
fn stagger_rejects_nonzero_on_button_timelines_but_allows_zero() {
    let mut s = Session::new(anicraft_doc::sample::interactive());
    let button = s.doc.library.iter().find(|sym| sym.kind == anicraft_doc::SymbolKind::Button).unwrap().id;
    s.execute("symbol.edit", &json!({"symbol": button.0})).unwrap();
    let original = s.doc.clone();
    let id = s.layer;
    assert!(stagger(&mut s, &[id], 0, 1, 1, false, false).unwrap_err().to_string().contains("Button timeline"));
    assert_eq!(stagger(&mut s, &[id], 0, 1, 0, true, true).unwrap()["changed"], 0);
    assert_eq!(s.doc, original);
}

#[test]
fn stagger_camera_uses_ordinary_camera_exposures() {
    let mut s = Session::default();
    let a = s.layer;
    s.execute("timeline.insert_frame", &json!({"count": 5})).unwrap();
    let b = LayerId(s.execute("camera.add", &json!({})).unwrap()["layer"].as_u64().unwrap());
    let camera = s.timeline().layer(b).unwrap().keyframes[0].elements[0].id;
    stagger(&mut s, &[a, b], 2, 2, -2, true, false).unwrap();
    assert_eq!(spans(&s, b), [(0, 2), (2, 2), (4, 4)]);
    let l = s.timeline().layer(b).unwrap();
    assert!(l.keyframes.iter().all(|k| k.elements[0].id == camera && matches!(k.elements[0].kind, ElementKind::Camera)));
}

#[test]
fn stagger_padding_extends_after_downstream_material_and_preserves_internal_gaps() {
    for (padding, held) in [("empty", false), ("held", true)] {
        for overwrite in [false, true] {
            let mut s = Session::default();
            let a = layer(&mut s, "Anchor", LayerKind::Normal, vec![drawing(9, 1, 100, 10.0), drawing(12, 3, 101, 20.0)]);
            let mut last = drawing(9, 1, 102, 30.0);
            last.label = "Only on moved key".into();
            let mut motion = MotionTween::new(ElementId(102));
            motion.set_key(Property::X, 0, 30.0, 0.0);
            last.motion = Some(motion.clone());
            let b = layer(&mut s, "Short", LayerKind::Normal, vec![last]);
            let c = layer(&mut s, "Latest", LayerKind::Normal, vec![drawing(9, 1, 103, 40.0)]);
            let original = s.doc.clone();
            let result = s
                .execute(
                    "timeline.stagger_frames",
                    &json!({
                        "layers": [a.0, b.0, c.0], "frame": 9, "count": 1, "interval": 4, "overwrite": overwrite, "padding": padding
                    }),
                )
                .unwrap();
            assert_eq!(result["changed"], 3);
            let delay_exposure = (9, 4);
            if held {
                assert_eq!(spans(&s, a), [(9, 1), (12, 6)]);
                assert_eq!(spans(&s, b), [delay_exposure, (13, 5)]);
            } else {
                assert_eq!(spans(&s, a), [(9, 1), (12, 3), (15, 3)]);
                assert_eq!(spans(&s, b), [delay_exposure, (13, 1), (14, 4)]);
            }
            assert_eq!(spans(&s, c).last(), Some(&(17, 1)));
            let short = s.timeline().layer(b).unwrap();
            let pad = short.keyframe_at(14).unwrap();
            let moved = short.keyframe_at(13).unwrap();
            assert_eq!(moved.motion.as_ref(), Some(&motion));
            assert_eq!(moved.label, "Only on moved key");
            if held {
                assert!(std::ptr::eq(moved, pad));
            } else {
                assert!(pad.elements.is_empty() && pad.label.is_empty() && pad.motion.is_none());
            }
            assert_eq!(s.timeline().layer(a).unwrap().keyframe_at(13).unwrap().elements[0].id, ElementId(101));
            assert!(s.timeline().layer(a).unwrap().keyframe_at(10).is_none());
            assert_eq!(s.timeline().layer(a).unwrap().keyframe_at(17).unwrap().elements.len(), usize::from(held));
            let result_doc = s.doc.clone();
            assert_eq!(s.history().undo_len(), 1);
            s.undo().unwrap();
            assert_eq!(s.doc, original);
            s.redo().unwrap();
            assert_eq!(s.doc, result_doc);
        }
    }
}

#[test]
fn stagger_padding_respects_covering_exposures_and_the_frame_limit() {
    let mut s = Session::default();
    let a = layer(&mut s, "Covering exposure", LayerKind::Normal, vec![drawing(0, MAX_FRAME + 1, 100, 10.0)]);
    let b = layer(&mut s, "Latest", LayerKind::Normal, vec![drawing(MAX_FRAME - 3, 1, 101, 30.0)]);
    let original = s.doc.clone();
    let mut params = json!({"layers": [a.0, b.0], "frame": MAX_FRAME - 3, "count": 1, "interval": 4,
        "hold_first": true, "overwrite": true, "padding": "empty"});
    assert!(s.execute("timeline.stagger_frames", &params).is_err());
    params["interval"] = 0.into();
    assert_eq!(s.execute("timeline.stagger_frames", &params).unwrap()["changed"], 0);
    assert_eq!(s.doc, original);
    assert_eq!(s.history().undo_len(), 0);
    params["interval"] = 3.into();
    s.execute("timeline.stagger_frames", &params).unwrap();
    assert_eq!(spans(&s, a), [(0, MAX_FRAME + 1)]);
    assert_eq!(spans(&s, b), [(MAX_FRAME - 3, 3), (MAX_FRAME, 1)]);
}

#[test]
fn stagger_overwrite_replaces_every_intervening_key_with_one_exposure() {
    for hold in [false, true] {
        let mut s = Session::default();
        let a = s.layer;
        let b = layer(
            &mut s,
            "Disjoint",
            LayerKind::Normal,
            vec![drawing(9, 1, 100, 10.0), drawing(10, 2, 101, 20.0), drawing(12, 4, 102, 30.0), drawing(16, 1, 103, 40.0)],
        );
        stagger(&mut s, &[a, b], 9, 1, 5, hold, true).unwrap();
        let edited = s.timeline().layer(b).unwrap();
        if hold {
            assert_eq!(spans(&s, b), [(9, 5), (14, 2), (16, 1)]);
            for frame in 9..14 {
                let pose = edited.keyframe_at(frame).unwrap();
                assert_eq!((pose.start, pose.elements[0].id), (9, ElementId(100)));
            }
        } else {
            assert_eq!(spans(&s, b), [(9, 5), (14, 2), (16, 1)]);
            assert!(edited.keyframe_at(13).unwrap().elements.is_empty());
        }
        assert_eq!(edited.keyframe_at(14).unwrap().elements[0].id, ElementId(100));
        assert_eq!(edited.keyframe_at(16).unwrap().elements[0].id, ElementId(103));
    }
}

#[test]
fn held_padding_does_not_activate_a_tween_across_a_gap() {
    let mut s = Session::default();
    let mut key = drawing(9, 2, 100, 10.0);
    key.tween = Some(Tween::new(Easing::Linear, TweenKind::Classic));
    let a = layer(&mut s, "Tween", LayerKind::Normal, vec![key, drawing(14, 1, 100, 80.0)]);
    let b = layer(&mut s, "Delayed", LayerKind::Normal, vec![drawing(9, 2, 101, 10.0)]);
    let old = s.timeline().layer(a).unwrap().keyframe_at(9).unwrap().tween.clone();
    s.execute(
        "timeline.stagger_frames",
        &json!({
            "layers": [a.0, b.0], "frame": 9, "count": 2, "interval": 4, "padding": "held"
        }),
    )
    .unwrap();
    assert_eq!(spans(&s, a), [(9, 2), (14, 1)]);
    let row = s.timeline().layer(a).unwrap();
    assert_eq!(row.keyframe_at(9).unwrap().tween, old);
    assert_eq!(evaluate_layer_elements(row, 10).unwrap().1[0].transform, Affine::translate(10.0, 0.0));
    assert!(row.keyframe_at(13).is_none());
}

#[test]
fn stagger_three_layer_partial_tween_overwrite_clears_the_whole_lead_in() {
    for magnitude in [2_i64, 7] {
        for direction in [-1_i64, 1] {
            for hold in [false, true] {
                let mut s = Session::default();
                let ids: Vec<_> = (0..3)
                    .map(|row| {
                        let object = 100 + row;
                        let mut tween = drawing(0, 12, object, 10.0);
                        tween.tween = Some(Tween::new(Easing::Linear, TweenKind::Classic));
                        layer(&mut s, "Tween", LayerKind::Normal, vec![tween, drawing(12, 1, object, 70.0), drawing(24, 2, object, 90.0)])
                    })
                    .collect();
                let last = ids[if direction > 0 { 2 } else { 0 }];
                let original = s.timeline().layer(last).unwrap();
                let downstream = original.keyframes[2].clone();
                let source_tween = original.keyframes[0].tween.clone();
                stagger(&mut s, &ids, 0, 7, direction * magnitude, hold, true).unwrap();
                let row = s.timeline().layer(last).unwrap();
                let dest = (2 * magnitude) as u32;
                assert_eq!((row.keyframes[0].start, row.keyframes[0].duration), (0, dest));
                assert_eq!(row.keyframes[0].elements.len(), usize::from(hold));
                assert!(row.keyframes[0].tween.is_none());
                let moved = &row.keyframes[1];
                assert_eq!(moved.start, dest);
                assert_eq!(moved.tween, source_tween);
                if magnitude == 7 {
                    assert_eq!(spans(&s, last), [(0, 14), (14, 7), (24, 2)]);
                } else {
                    assert!(row.keyframe_starting_at(12).is_some());
                }
                assert!(Arc::ptr_eq(row.keyframes.last().unwrap(), &downstream));
            }
        }
    }
}

#[test]
fn stagger_trailing_padding_includes_the_anchored_tween_in_either_direction() {
    for (padding, anchor_tail) in [("none", vec![(12, 1)]), ("empty", vec![(12, 1), (13, 12)]), ("held", vec![(12, 13)])] {
        for interval in [-9, 9] {
            let mut s = Session::default();
            let ids: Vec<_> = (0..3)
                .map(|i| {
                    let mut first = drawing(0, 12, 100 + i, 10.0);
                    first.tween = Some(Tween::new(Easing::Linear, TweenKind::Classic));
                    layer(&mut s, "Tween", LayerKind::Normal, vec![first, drawing(12, 1, 100 + i, 60.0)])
                })
                .collect();
            let anchor = ids[if interval > 0 { 0 } else { 2 }];
            let latest = ids[if interval > 0 { 2 } else { 0 }];
            let original = s.doc.clone();
            let mut params = json!({"layers": ids.iter().map(|id| id.0).collect::<Vec<_>>(), "frame": 0,
                "count": 7, "overwrite": true, "padding": padding, "interval": 0});
            assert_eq!(s.execute("timeline.stagger_frames", &params).unwrap()["changed"], 0);
            assert_eq!(s.doc, original);
            assert_eq!(s.history().undo_len(), 0);
            params["interval"] = interval.into();
            s.execute("timeline.stagger_frames", &params).unwrap();
            assert_eq!(spans(&s, anchor)[0], (0, 12));
            assert_eq!(&spans(&s, anchor)[1..], anchor_tail.as_slice());
            assert_eq!(spans(&s, latest), [(0, 18), (18, 7)]);
            if padding != "none" {
                assert_eq!(s.timeline().layer(ids[1]).unwrap().end_frame(), 25);
            }
            let anchor_row = s.timeline().layer(anchor).unwrap();
            assert_eq!(
                evaluate_layer_elements(anchor_row, 6).unwrap().1,
                evaluate_layer_elements(original.timeline(0).layer(anchor).unwrap(), 6).unwrap().1
            );
            let changed = s.doc.clone();
            assert_eq!(s.history().undo_len(), 1);
            s.undo().unwrap();
            assert_eq!(s.doc, original);
            s.redo().unwrap();
            assert_eq!(s.doc, changed);
        }
    }
}

#[test]
fn stagger_ripple_hold_extends_static_interiors_and_keeps_authored_keys() {
    let mut s = Session::default();
    let a = s.layer;
    let first = drawing(0, 13, 100, 10.0);
    let b = layer(&mut s, "Single exposure", LayerKind::Normal, vec![first.clone()]);
    let mut identical = first.clone();
    identical.start = 13;
    identical.duration = 2;
    let c = layer(&mut s, "Authored second key", LayerKind::Normal, vec![first.clone(), identical]);
    let mut labeled = first;
    labeled.label = "Authored".into();
    let d = layer(&mut s, "Authored metadata", LayerKind::Normal, vec![labeled]);
    let before = s.doc.clone();
    stagger(&mut s, &[a, b, c, d], 4, 3, 4, true, false).unwrap();
    assert_eq!(spans(&s, b), [(0, 17)]);
    assert_eq!(spans(&s, c), [(0, 21), (21, 2)]);
    assert_eq!(spans(&s, d), [(0, 4), (4, 12), (16, 9)]);
    assert_eq!(s.timeline().layer(d).unwrap().keyframe_at(0).unwrap().label, "Authored");
    s.undo().unwrap();
    assert_eq!(s.doc, before);
}

#[test]
fn stagger_overwrite_hold_keeps_an_unchanged_static_exposure() {
    let mut s = Session::default();
    let a = s.layer;
    let b = layer(&mut s, "Single exposure", LayerKind::Normal, vec![drawing(0, 15, 100, 10.0)]);
    let before = s.doc.clone();
    assert_eq!(stagger(&mut s, &[a, b], 4, 3, 4, true, true).unwrap()["changed"], 0);
    assert_eq!(s.doc, before);
    assert_eq!(s.history().undo_len(), 0);
    stagger(&mut s, &[a, b], 4, 3, 4, false, true).unwrap();
    assert_eq!(spans(&s, b), [(0, 4), (4, 4), (8, 7)]);
    assert!(s.timeline().layer(b).unwrap().keyframe_at(4).unwrap().elements.is_empty());
}

#[test]
fn review_sample_held_stagger_matches_f5_on_star_and_hills() {
    // The Windows review opens this document with Ball through Hills selected at frames 6–15.
    let doc = anicraft_doc::sample::demo();
    let mut staggered = Session::new(doc.clone());
    let mut f5 = Session::new(doc);
    let rows: Vec<_> = staggered.timeline().layers.iter().take(4).map(|layer| layer.id).collect();
    let names: Vec<_> = staggered.timeline().layers.iter().take(4).map(|layer| layer.name.clone()).collect();
    assert_eq!(names, ["Ball", "Star", "Sun", "Hills"]);
    assert!(matches!(staggered.timeline().layer(rows[1]).unwrap().keyframes[0].elements[0].kind, ElementKind::Symbol { .. }));
    assert!(matches!(staggered.timeline().layer(rows[3]).unwrap().keyframes[0].elements[0].kind, ElementKind::Shape(_)));
    stagger(&mut staggered, &rows, 5, 10, 4, true, false).unwrap();
    for (row, count) in [(1, 4), (3, 12)] {
        let id = rows[row];
        f5.execute("timeline.insert_frame", &json!({"layer": id.0, "frame": 5, "count": count})).unwrap();
        assert_eq!(spans(&staggered, id), spans(&f5, id), "{}", names[row]);
        assert_eq!(spans(&staggered, id), [(0, 48 + count)]);
        assert_eq!(staggered.timeline().layer(id), f5.timeline().layer(id));
    }
}

#[test]
fn review_sample_padding_reaches_the_longest_displaced_layer() {
    let original = anicraft_doc::sample::demo();
    for (interval, natural) in [(4, [48, 52, 56, 60]), (-4, [60, 56, 52, 48])] {
        for padding in ["none", "empty", "held"] {
            let mut s = Session::new(original.clone());
            let ids: Vec<_> = s.timeline().layers.iter().take(4).map(|layer| layer.id).collect();
            let sky = s.timeline().layers[4].clone();
            let mut params = json!({"layers": ids.iter().map(|id| id.0).collect::<Vec<_>>(), "frame": 5, "count": 10,
                "hold_first": true, "overwrite": false, "padding": padding, "interval": 0});
            assert_eq!(s.execute("timeline.stagger_frames", &params).unwrap()["changed"], 0);
            assert_eq!(s.doc, original);
            assert_eq!(s.history().undo_len(), 0);

            params["interval"] = interval.into();
            s.execute("timeline.stagger_frames", &params).unwrap();
            for (id, end) in ids.into_iter().zip(natural) {
                let row = s.timeline().layer(id).unwrap();
                assert_eq!(row.end_frame(), if padding == "none" { end } else { 60 }, "{}", row.name);
                if end < 60 && padding != "none" {
                    let tail = row.keyframe_at(59).unwrap();
                    if padding == "empty" {
                        assert_eq!((tail.start, tail.duration), (end, 60 - end));
                        assert!(tail.elements.is_empty());
                    } else {
                        assert!(std::ptr::eq(tail, row.keyframe_at(end - 1).unwrap()));
                        assert!(!tail.elements.is_empty());
                    }
                }
            }
            assert!(Arc::ptr_eq(&s.timeline().layers[4], &sky));
            let committed = s.doc.clone();
            assert_eq!(s.history().undo_len(), 1);
            s.undo().unwrap();
            assert_eq!(s.doc, original);
            s.redo().unwrap();
            assert_eq!(s.doc, committed);
        }
    }
}

#[test]
fn stagger_pads_short_rows_without_compressing_rank() {
    for interval in [4_i32, -4] {
        for short in 0..4 {
            for padding in ["none", "empty", "held"] {
                let mut s = Session::default();
                let ids: Vec<_> = (0..4)
                    .map(|row| {
                        layer(
                            &mut s,
                            "Participant",
                            LayerKind::Normal,
                            vec![drawing(0, if row == short { if row == 1 { 5 } else { 3 } } else { 48 }, 100 + row as u64, 1.0)],
                        )
                    })
                    .collect();
                let void = layer(&mut s, "No exposures", LayerKind::Normal, vec![]);
                let neighbor = layer(&mut s, "Unselected", LayerKind::Normal, vec![drawing(0, 80, 105, 0.0)]);
                let ordered: Vec<_> = ids.iter().enumerate().map(|(i, id)| (*id, if interval > 0 { i } else { 3 - i })).collect();
                let natural: Vec<_> = ordered
                    .iter()
                    .enumerate()
                    .map(|(i, (_, rank))| if i == short { if i == 1 { 5 } else { 3 } } else { 48 + *rank as u32 * 4 })
                    .collect();
                let target = *natural.iter().max().unwrap();
                s.execute(
                    "timeline.stagger_frames",
                    &json!({"layers": ids.iter().chain([&void]).map(|id| id.0).collect::<Vec<_>>(),
                    "frame":5, "count":10, "interval":interval, "hold_first":true, "padding":padding}),
                )
                .unwrap();
                // The keyless row is last for positive rank and first for negative rank.
                let extra = if interval < 0 { 4 } else { 0 };
                let target = target + extra;
                for (i, (id, _)) in ordered.iter().enumerate() {
                    let end = natural[i] + if i == short { 0 } else { extra };
                    let row = s.timeline().layer(*id).unwrap();
                    assert_eq!(row.end_frame(), if padding == "none" { end } else { target });
                    if i == short {
                        let want = match padding {
                            "held" => vec![(0, target)],
                            "empty" => vec![(0, end), (end, target - end)],
                            _ => vec![(0, end)],
                        };
                        assert_eq!(spans(&s, *id), want);
                    }
                }
                assert!(spans(&s, void).is_empty());
                assert_eq!(spans(&s, neighbor), [(0, 80)]);
            }
        }
    }
}

#[test]
fn stagger_held_overwrite_preserves_uninterrupted_graphic_exposures() {
    for padding in ["none", "empty", "held"] {
        for (mixed, distinct) in [(false, false), (true, false), (true, true)] {
            let mut s = Session::new(anicraft_doc::sample::demo());
            let ids: Vec<_> = s.timeline().layers.iter().take(4).map(|row| row.id).collect();
            let star = ids[1];
            let row = s.layer_mut(Some(star)).unwrap();
            if mixed {
                row.keyframe_mut(0).unwrap().elements.extend(drawing(0, 1, 1000, 1.0).elements);
            }
            if distinct {
                row.keyframe_mut(0).unwrap().duration = 16;
                row.keyframes.push(Arc::new(drawing(16, 2, 1001, 30.0)));
                row.keyframes.push(Arc::new(drawing(44, 4, 1002, 40.0)));
            }
            let original = s.timeline().layer(star).unwrap().clone();
            s.execute(
                "timeline.stagger_frames",
                &json!({"layers":ids.iter().map(|id|id.0).collect::<Vec<_>>(),
                "frame":5,"count":10,"interval":4,"hold_first":true,"overwrite":true,"padding":padding}),
            )
            .unwrap();
            let after = s.timeline().layer(star).unwrap();
            if distinct {
                assert!(after.keyframe_starting_at(16).is_none());
                assert!(after.keyframe_starting_at(44).is_some());
            } else {
                assert_eq!(after, &original);
                assert_eq!(spans(&s, star), [(0, 48)]);
            }
        }
    }
}

#[test]
fn stagger_direct_limit_accepts_both_endpoints_and_rejects_beyond_them() {
    for sign in [-1, 1] {
        let mut s = Session::new(anicraft_doc::sample::demo());
        let ids: Vec<_> = s.timeline().layers.iter().take(2).map(|row| row.id).collect();
        let original = s.doc.clone();
        assert!(stagger(&mut s, &ids, 5, 10, sign * 101, true, false).unwrap_err().to_string().contains("±100"));
        assert_eq!(s.doc, original);
        assert_eq!(s.history().undo_len(), 0);
        assert_eq!(stagger(&mut s, &ids, 5, 10, sign * 100, true, false).unwrap()["changed"], 1);
    }
}

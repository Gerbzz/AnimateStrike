//! Reverse Frames, Convert to Frame-by-Frame and Distribute to Keyframes (ADR 0140), checked
//! on what each frame shows before and after.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use anicraft_doc::{Easing, Element, ElementId, ElementKind, Keyframe, LayerId, MotionTween, Paint, Property, Rgba, Shape, ShapeHint, Tween, TweenKind, evaluate_layer_elements};
use anicraft_geom::{Affine, Path, Vec2};
use serde_json::json;
use std::sync::Arc;

fn el(id: u64, x: f32) -> Arc<Element> {
    Arc::new(Element { id: ElementId(id), name: String::new(), transform: Affine::translate(x, 2.0 * x), color: Default::default(), kind: ElementKind::Shape(Shape::filled(Path::rect(0.0, 0.0, 10.0, 10.0), Paint::Solid(Rgba::BLACK))) })
}

fn key(start: u32, len: u32, els: Vec<Arc<Element>>) -> Keyframe {
    let mut k = Keyframe::new(start, len);
    k.elements = els;
    k
}

fn tweened(mut k: Keyframe, easing: Easing) -> Keyframe {
    k.tween = Some(Tween::new(easing, TweenKind::Classic));
    k
}

/// A key whose one object moves, turns and fades along eased curves over its span.
fn moving(start: u32, len: u32, id: u64) -> Keyframe {
    let mut k = key(start, len, vec![el(id, 5.0)]);
    let mut m = MotionTween::new(ElementId(id));
    m.set_key(Property::X, len - 1, 240.0, 5.0);
    m.set_key(Property::Y, len / 2, 90.0, 10.0);
    m.set_key(Property::Rotation, len - 1, 135.0, 0.0);
    for t in &mut m.tracks {
        for k in &mut t.keys {
            k.ease = Easing::QuadIn;
        }
    }
    k.motion = Some(m);
    k
}

/// A session whose first layer holds `keys`.
fn session(keys: Vec<Keyframe>) -> Session {
    let mut s = Session::default();
    Arc::make_mut(&mut s.doc.timeline_mut(0).layers[0]).keyframes = keys.into_iter().map(Arc::new).collect();
    s.layer = s.doc.timeline(0).layers[0].id;
    s
}

/// What frame `f` of the first layer shows: each object's id and where it is.
fn shown(s: &Session, f: u32) -> Vec<(u64, [f32; 6])> {
    evaluate_layer_elements(&s.doc.timeline(0).layers[0], f).map(|(_, e)| e.iter().map(|e| (e.id.0, e.transform.m)).collect()).unwrap_or_default()
}

fn spans(s: &Session) -> Vec<(u32, u32)> {
    s.doc.timeline(0).layers[0].keyframes.iter().map(|k| (k.start, k.duration)).collect()
}

fn close(a: &[(u64, [f32; 6])], b: &[(u64, [f32; 6])]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.0 == b.0 && a.1.iter().zip(b.1).all(|(x, y)| (x - y).abs() < 0.05))
}

fn motion_with_timing_boundary([from_rotation, to_rotation]: [f32; 2], turn: f32) -> Keyframe {
    let mut k = key(0, 19, vec![el(2, 5.0)]);
    let base = anicraft_doc::Props::of(&k.elements[0]);
    let mut path = Path::new();
    path.move_to(Vec2::new(5.0, 10.0)).line_to(Vec2::new(105.0, 10.0));
    let mut motion = MotionTween::new(ElementId(2));
    assert!(motion.set_path(&path, &base, 10));
    assert!(motion.set_path_timing(vec![(0.0, Easing::Linear)], turn));
    assert!(motion.extend_to(18, Vec2::new(145.0, 50.0), &base));
    motion.set_key(Property::Rotation, 18, to_rotation, from_rotation);
    assert!(motion.has_path_timing_boundary() && motion.is_sane());
    k.motion = Some(motion);
    k
}

#[test]
fn split_motion_refuses_to_clip_rotation_in_the_tail() {
    for (cut, rotation, turn) in [
        (10, [99_990.0; 2], 90.0),
        (5, [-99_990.0; 2], -90.0),
        (13, [99_990.0; 2], 90.0),
        (5, [99_900.0, 99_990.0], 90.0), // The first tail value fits, but a later key would clip.
    ] {
        let mut s = session(vec![motion_with_timing_boundary(rotation, turn)]);
        let original = s.doc.clone();
        let before: Vec<_> = (0..19).map(|f| shown(&s, f)).collect();
        let result = s.execute("motion.split", &json!({"frame": cut}));
        // Check the first tail frame first so a regression reports the discontinuity at the cut.
        for f in std::iter::once(cut).chain((0..19).filter(|&f| f != cut)) {
            let after = shown(&s, f);
            let before = &before[f as usize];
            assert!(close(&after, before), "cut {cut}, frame {f}, split result {result:?}: {before:?} became {after:?}");
        }
        let error = result.expect_err("an out-of-range tail must be refused");
        assert!(matches!(&error, EngineError::State(message)
            if message.contains("Rotation key outside its range") && message.contains("Convert to Frame-by-Frame Animation")), "cut {cut}: {error}");
        assert_eq!(s.doc, original, "cut {cut}: a refused split changed the document");
    }
}

#[test]
fn split_motion_keeps_representable_poses_across_the_timing_boundary() {
    // At frame ten, the full 90° turn takes 99,910° to the inclusive upper bound.
    for (cut, rotation) in [(1, 99_990.0), (5, 30.0), (10, 30.0), (10, 99_910.0), (13, 30.0)] {
        let mut s = session(vec![motion_with_timing_boundary([rotation; 2], 90.0)]);
        let before: Vec<_> = (0..19).map(|f| shown(&s, f)).collect();
        s.execute("motion.split", &json!({"frame": cut})).unwrap();
        assert_eq!(spans(&s), [(0, cut), (cut, 19 - cut)]);
        for (f, before) in before.iter().enumerate() {
            let after = shown(&s, f as u32);
            assert!(close(&after, before), "cut {cut}, frame {f}: {before:?} became {after:?}");
        }
    }
}

#[test]
fn frame_range_commands_refuse_a_lossy_split_atomically_across_layers() {
    let mut s = session(vec![key(0, 19, vec![el(1, 0.0)])]);
    let ordinary = s.layer;
    let extended = LayerId(s.doc.alloc_id());
    let mut layer = anicraft_doc::Layer::new(extended, "Explicit timing");
    layer.keyframes = vec![Arc::new(motion_with_timing_boundary([99_990.0; 2], 90.0))];
    s.doc.timeline_mut(0).layers.push(Arc::new(layer));
    let saved = s.doc.clone();
    s.mark_saved();
    s.execute("layer.rename", &json!({"layer": ordinary.0, "name": "First edit"})).unwrap();
    let changed = s.doc.clone();
    s.execute("layer.rename", &json!({"layer": ordinary.0, "name": "Second edit"})).unwrap();
    let redo = s.doc.clone();
    s.undo().unwrap();
    assert!(s.is_dirty() && s.can_undo() && s.can_redo());
    s.set_frame(7);
    s.selection.insert(ordinary, ElementId(1));
    s.selection.insert(extended, ElementId(2));
    let selection = s.selection.clone();
    let state = (s.state, s.revision, s.layer, s.frame);
    let layers = [ordinary.0, extended.0];
    s.execute("timeline.copy_frames", &json!({"layers": layers, "frame": 0, "count": 19})).unwrap();
    let poses = |s: &Session| (0..19).map(|f| {
        s.timeline().layers.iter().map(|layer| {
            evaluate_layer_elements(layer, f).unwrap().1.iter().map(|e| e.transform).collect::<Vec<_>>()
        }).collect::<Vec<_>>()
    }).collect::<Vec<_>>();
    let before = poses(&s);

    // Copy and Cut split at the far edge. Paste splits the first layer before hitting the second.
    let range = json!({"layers": layers, "frame": 0, "count": 10});
    let paste = json!({"layer": ordinary.0, "frame": 10});
    for (command, params) in [("timeline.copy_frames", &range), ("timeline.cut_frames", &range), ("timeline.paste_frames", &paste)] {
        let error = s.execute(command, params).unwrap_err();
        assert!(matches!(error, EngineError::State(ref message) if message.contains("Convert to Frame-by-Frame Animation")), "{command}: {error}");
        assert_eq!(s.doc, changed, "{command}");
        assert_eq!(poses(&s), before, "{command}");
        assert_eq!(s.selection, selection, "{command}");
        assert_eq!((s.state, s.revision, s.layer, s.frame), state, "{command}");
        assert!(s.is_dirty(), "{command}");
        assert_eq!(s.frame_clipboard.count, 19, "{command}");
    }
    s.undo().unwrap();
    assert_eq!(s.doc, saved);
    assert!(s.execute("motion.split", &json!({"layer": extended.0, "frame": 10})).is_err());
    assert_eq!(s.doc, saved);
    assert!(!s.is_dirty());
    s.redo().unwrap();
    assert_eq!(s.doc, changed);
    s.redo().unwrap();
    assert_eq!(s.doc, redo);
}

/// Reverses `from..=to` and checks the frames in it play backwards, frame for frame, and the
/// frames before it show what they did.
fn reverse_mirrors(s: &mut Session, p: Value, from: u32, to: u32) {
    let before: Vec<_> = (0..=to).map(|f| shown(s, f)).collect();
    let v = s.execute("timeline.reverse_frames", &p).unwrap();
    assert_eq!((v["from"].as_u64(), v["to"].as_u64()), (Some(u64::from(from)), Some(u64::from(to))), "{v}");
    for f in from..=to {
        assert!(close(&shown(s, f), &before[(from + to - f) as usize]), "frame {f} shows {:?}, not what frame {} showed: {:?}", shown(s, f), from + to - f, before[(from + to - f) as usize]);
    }
    for f in 0..from {
        assert!(close(&shown(s, f), &before[f as usize]), "frame {f}, before the range, changed");
    }
}

#[test]
fn reverse_frames_keeps_a_long_last_hold_at_the_end() {
    // #527: three keyframes, the last held for 14 frames; the three frames are reversed.
    let mut k1 = key(0, 1, vec![el(1, 0.0)]);
    k1.label = "first".into();
    let mut s = session(vec![k1, key(1, 1, vec![el(2, 10.0)]), key(2, 14, vec![el(3, 20.0)])]);
    reverse_mirrors(&mut s, json!({"frame": 0, "count": 3}), 0, 2);
    assert_eq!(spans(&s), [(0, 1), (1, 1), (2, 14)], "the keyframes stay on the frames they were on");
    assert_eq!((shown(&s, 0)[0].0, shown(&s, 15)[0].0), (3, 1), "the frames after hold what is last now");
    assert_eq!(s.doc.timeline(0).layers[0].keyframes[2].label, "first", "a keyframe moves whole");
    // The whole layer: now the long hold is part of what plays backwards.
    reverse_mirrors(&mut s, json!({}), 0, 15);
    assert_eq!(spans(&s), [(0, 14), (14, 1), (15, 1)]);
    // Twice is back where it was; one undo each.
    let once = s.doc.clone();
    s.execute("timeline.reverse_frames", &json!({})).unwrap();
    s.execute("timeline.reverse_frames", &json!({})).unwrap();
    assert_eq!(s.doc, once);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_ne!(s.doc, once);
}

#[test]
fn reverse_frames_runs_tweens_the_other_way_with_their_eases() {
    let chain = || vec![tweened(key(0, 4, vec![el(1, 0.0)]), Easing::QuadIn), tweened(key(4, 6, vec![el(1, 100.0)]), Easing::Classic(60.0)), key(10, 3, vec![el(1, 30.0)])];
    let mut s = session(chain());
    reverse_mirrors(&mut s, json!({}), 0, 12);
    let l = &s.doc.timeline(0).layers[0];
    let eases: Vec<Option<Easing>> = l.keyframes.iter().map(|k| k.tween.as_ref().map(|t| t.easing.clone())).collect();
    assert_eq!(eases, [None, Some(Easing::Classic(-60.0)), Some(Easing::QuadOut), None], "a hold, then each tween back: {:?}", spans(&s));
    // A range that cuts a tween part-way grows to its keyframes; the tween out of the range's
    // last keyframe still runs, from the artwork that is there now.
    let mut s = session(chain());
    reverse_mirrors(&mut s, json!({"frame": 2, "count": 3}), 0, 4);
    let l = &s.doc.timeline(0).layers[0];
    assert_eq!(spans(&s), [(0, 4), (4, 6), (10, 3)]);
    assert_eq!(l.keyframes[1].tween.as_ref().map(|t| t.easing.clone()), Some(Easing::Classic(60.0)));
    assert!(close(&shown(&s, 12), &[(1, el(1, 30.0).transform.m)]), "the keyframe after the range is untouched");
    // A shape tween's hints change ends with it.
    let mut a = tweened(key(0, 5, vec![el(1, 0.0)]), Easing::Linear);
    a.tween.as_mut().unwrap().kind = TweenKind::Shape;
    a.hints = vec![ShapeHint { start: Vec2::new(1.0, 2.0), end: Vec2::new(3.0, 4.0) }];
    let mut s = session(vec![a, key(5, 1, vec![el(1, 50.0)])]);
    s.execute("timeline.reverse_frames", &json!({})).unwrap();
    let k = &s.doc.timeline(0).layers[0].keyframes[0];
    assert_eq!((k.hints.clone(), k.tween.as_ref().map(|t| t.kind)), (vec![ShapeHint { start: Vec2::new(3.0, 4.0), end: Vec2::new(1.0, 2.0) }], Some(TweenKind::Shape)));
}

#[test]
fn reverse_frames_plays_motion_tweens_backwards_inside_their_spans() {
    // A motion tween alone, between holds, and with a classic tween leading into it.
    let mut s = session(vec![moving(0, 12, 1)]);
    reverse_mirrors(&mut s, json!({}), 0, 11);
    assert!(s.doc.timeline(0).layers[0].keyframes[0].motion.is_some());
    let mut s = session(vec![key(0, 2, vec![el(1, 0.0)]), moving(2, 10, 1), key(12, 3, vec![el(1, 70.0)])]);
    reverse_mirrors(&mut s, json!({}), 0, 14);
    let mut s = session(vec![tweened(key(0, 4, vec![el(1, 60.0)]), Easing::CubicOut), moving(4, 6, 1), key(10, 2, vec![el(1, 70.0)])]);
    reverse_mirrors(&mut s, json!({}), 0, 11);
    // A range inside a motion tween takes the whole of it.
    let mut s = session(vec![key(0, 2, vec![el(1, 0.0)]), moving(2, 10, 1), key(12, 3, vec![el(1, 70.0)])]);
    reverse_mirrors(&mut s, json!({"frame": 5, "count": 2}), 2, 11);
    // A motion tween whose range ends on a held keyframe: the frames after hold its rest.
    let mut s = session(vec![moving(0, 6, 1), key(6, 5, vec![el(1, 70.0)])]);
    reverse_mirrors(&mut s, json!({"frame": 0, "count": 7}), 0, 6);
    assert_eq!(s.doc.timeline(0).layers[0].end_frame(), 11, "no frames added or lost");
    assert_eq!(shown(&s, 10)[0].1, shown(&s, 7)[0].1);
}

#[test]
fn reverse_frames_mirrors_an_ordinary_motion_path() {
    let mut k = key(0, 12, vec![el(1, 5.0)]);
    let base = anicraft_doc::Props::of(&k.elements[0]);
    let mut path = Path::new();
    path.move_to(Vec2::new(5.0, 10.0));
    path.line_to(Vec2::new(105.0, 10.0));
    path.line_to(Vec2::new(105.0, 110.0));
    let mut motion = MotionTween::new(ElementId(1));
    assert!(motion.set_path(&path, &base, 11));
    k.motion = Some(motion);
    let mut s = session(vec![k]);
    reverse_mirrors(&mut s, json!({"frame": 3, "count": 2}), 0, 11);
    assert!(s.doc.timeline(0).layers[0].keyframes[0].motion.as_ref().unwrap().path.is_some());
}

#[test]
fn reverse_frames_rejects_extended_paths_across_layers_before_editing() {
    // Cover explicit timing without a boundary, v6 timing, and the affine opt-in alone.
    for (timing, extended, exact) in [(true, false, false), (true, true, false), (false, false, true)] {
        let mut k = key(0, 12, vec![el(2, 5.0)]);
        let base = anicraft_doc::Props::of(&k.elements[0]);
        let mut path = Path::new();
        path.move_to(Vec2::new(5.0, 10.0));
        path.line_to(Vec2::new(105.0, 10.0));
        let mut m = MotionTween::new(ElementId(2));
        assert!(m.set_path(&path, &base, if extended { 6 } else { 11 }));
        if timing {
            assert!(m.set_path_timing(vec![(0.0, Easing::QuadOut)], 80.0));
        }
        if extended {
            assert!(m.extend_to(11, Vec2::new(205.0, 10.0), &base));
        }
        if exact {
            m.preserve_path_affine();
        }
        assert_eq!(m.has_path_timing_boundary(), extended);
        assert!(m.reversed(&k.elements[0], 11).is_none(), "model API must also refuse");
        k.motion = Some(m);

        let mut adjacent = k.clone();
        adjacent.start = 4;
        let mut expanded = session(vec![tweened(key(0, 4, vec![el(2, 0.0)]), Easing::Linear), adjacent]);
        let before = expanded.doc.clone();
        // A range ending inside the Classic Tween expands to the first frame of the next tween.
        assert!(expanded.execute("timeline.reverse_frames", &json!({"frame": 2, "count": 1})).is_err());
        assert_eq!(expanded.doc, before);

        let mut s = session(vec![moving(0, 12, 1)]);
        let ordinary = s.layer;
        let extended_layer = LayerId(s.doc.alloc_id());
        let mut layer = (*s.doc.timeline(0).layers[0]).clone();
        layer.id = extended_layer;
        layer.keyframes = vec![Arc::new(k)];
        s.doc.timeline_mut(0).layers.push(Arc::new(layer));
        let saved = s.doc.clone();
        s.mark_saved();
        let ordinary_only = json!({"layer": ordinary.0});
        s.execute("timeline.reverse_frames", &ordinary_only).unwrap();
        let changed = s.doc.clone();
        s.execute("timeline.reverse_frames", &ordinary_only).unwrap();
        let redo = s.doc.clone();
        s.undo().unwrap();
        assert_eq!(s.doc, changed);
        assert!(s.is_dirty() && s.can_undo() && s.can_redo());
        s.set_frame(4);
        s.selection.insert(ordinary, ElementId(1));
        s.selection.insert(extended_layer, ElementId(2));
        let selection = s.selection.clone();
        let state = (s.state, s.revision, s.layer, s.frame);
        let history = (s.history().undo_len(), s.history().redo_len());
        let poses = |s: &Session| (0..12).map(|frame| {
            s.doc.timeline(0).layers.iter()
                .map(|layer| evaluate_layer_elements(layer, frame).unwrap().1.into_owned())
                .collect::<Vec<_>>()
        }).collect::<Vec<_>>();
        let before = poses(&s);

        let error = s.execute("timeline.reverse_frames", &json!({"layers": [ordinary.0, extended_layer.0], "frame": 3, "count": 2})).unwrap_err();
        assert!(matches!(error, EngineError::State(ref message) if message.contains("Convert to Frame-by-Frame Animation")));
        assert_eq!(s.doc, changed);
        assert_eq!(poses(&s), before);
        assert_eq!(s.selection, selection);
        assert_eq!((s.state, s.revision, s.layer, s.frame), state);
        assert_eq!((s.history().undo_len(), s.history().redo_len()), history);
        assert!(s.is_dirty());
        s.undo().unwrap();
        assert_eq!(s.doc, saved);
        assert!(!s.is_dirty());
        assert!(s.execute("timeline.reverse_frames", &json!({"layer": extended_layer.0})).is_err());
        assert!(!s.is_dirty());
        s.redo().unwrap();
        assert_eq!(s.doc, changed);
        s.redo().unwrap();
        assert_eq!(s.doc, redo);
    }
}

#[test]
fn reverse_frames_leaves_what_is_outside_and_says_when_there_is_nothing_to_do() {
    // A keyframe held into the range keeps its frames before it.
    let mut s = session(vec![key(0, 6, vec![el(1, 0.0)]), key(6, 2, vec![el(2, 10.0)]), key(8, 2, vec![el(3, 20.0)])]);
    reverse_mirrors(&mut s, json!({"frame": 3, "count": 7}), 3, 9);
    assert_eq!(spans(&s), [(0, 3), (3, 2), (5, 2), (7, 3)]);
    let before = s.doc.clone();
    for p in [json!({"frame": 0, "count": 2}), json!({"frame": 40, "count": 3})] {
        assert!(s.execute("timeline.reverse_frames", &p).is_err(), "{p}");
        assert_eq!(s.doc, before);
    }
}

#[test]
fn convert_to_frame_by_frame_keeps_what_every_frame_showed() {
    let mut a = tweened(key(0, 5, vec![el(1, 0.0)]), Easing::BounceOut);
    a.label = "go".into();
    let doc = vec![a, key(5, 1, vec![el(1, 100.0)]), moving(6, 6, 1), key(12, 2, vec![el(1, 9.0)])];
    let mut s = session(doc.clone());
    let before: Vec<_> = (0..14).map(|f| shown(&s, f)).collect();
    let v = s.execute("timeline.convert_to_frame_by_frame", &json!({})).unwrap();
    assert_eq!((v["spans"].as_u64(), v["keyframes"].as_u64()), (Some(2), Some(11)));
    let l = &s.doc.timeline(0).layers[0];
    assert!(l.keyframes.iter().all(|k| k.tween.is_none() && k.motion.is_none()));
    assert_eq!(l.keyframes.len(), 13, "a keyframe on each tweened frame; the two holds as they were");
    assert_eq!(l.keyframes.iter().filter(|k| k.label == "go").count(), 1, "the label stays on the first");
    for f in 0..14 {
        assert!(close(&shown(&s, f), &before[f as usize]), "frame {f}");
    }
    // Only the tween the frames touch, whole; on twos each drawing holds two frames.
    let mut s = session(doc);
    s.execute("timeline.convert_to_frame_by_frame", &json!({"frame": 2, "count": 1, "every": 2})).unwrap();
    assert_eq!(spans(&s)[..4], [(0, 2), (2, 2), (4, 1), (5, 1)]);
    assert!(close(&shown(&s, 3), &before[2]) && s.doc.timeline(0).layers[0].keyframes[4].motion.is_some());
    for bad in [json!({"frame": 5, "count": 1}), json!({"every": 0}), json!({"every": 101})] {
        assert!(s.execute("timeline.convert_to_frame_by_frame", &bad).is_err(), "{bad}");
    }
    // Bounded: a tween too long to turn into keyframes at once is refused whole.
    let mut s = session(vec![tweened(key(0, 20_000, vec![el(1, 0.0)]), Easing::Linear), key(20_000, 1, vec![el(1, 5.0)])]);
    let before = s.doc.clone();
    assert!(s.execute("timeline.convert_to_frame_by_frame", &json!({})).is_err());
    assert_eq!(s.doc, before);
    assert!(s.execute("timeline.convert_to_frame_by_frame", &json!({"every": 4})).is_ok());
}

#[test]
fn distribute_to_keyframes_gives_each_object_a_keyframe_and_loses_none() {
    let select = |s: &mut Session, ids: &[u64]| {
        s.selection.clear();
        s.selection.extend_on(s.layer, ids.iter().map(|i| ElementId(*i)));
    };
    // Three objects on a one-frame keyframe, another keyframe right after: two frames are
    // inserted and the later keyframe moves right.
    let mut s = session(vec![key(0, 1, vec![el(1, 0.0), el(2, 10.0), el(3, 20.0)]), key(1, 4, vec![el(9, 90.0)])]);
    select(&mut s, &[1, 2, 3]);
    let v = s.execute("modify.distribute_to_keyframes", &json!({})).unwrap();
    assert_eq!((v["keyframes"].clone(), v["inserted"].as_u64()), (json!([0, 1, 2]), Some(2)));
    assert_eq!(spans(&s), [(0, 1), (1, 1), (2, 1), (3, 4)]);
    let ids = |s: &Session, f: u32| shown(s, f).iter().map(|e| e.0).collect::<Vec<_>>();
    assert_eq!((ids(&s, 0), ids(&s, 1), ids(&s, 2), ids(&s, 6)), (vec![1], vec![2], vec![3], vec![9]));
    // A keyframe with frames to spare uses its own: nothing moves, the last object holds the
    // rest, and what wasn't selected stays on the first.
    let mut s = session(vec![key(0, 5, vec![el(1, 0.0), el(2, 10.0), el(3, 20.0)]), key(5, 2, vec![el(9, 90.0)])]);
    select(&mut s, &[2, 3]);
    let v = s.execute("modify.distribute_to_keyframes", &json!({})).unwrap();
    assert_eq!(v["inserted"].as_u64(), Some(0));
    assert_eq!(spans(&s), [(0, 1), (1, 4), (5, 2)]);
    assert_eq!((ids(&s, 0), ids(&s, 4), ids(&s, 5)), (vec![1, 2], vec![3], vec![9]));
    assert_eq!(s.selection.on(s.layer), [ElementId(2)]);
    // One object, or a tweened keyframe, is refused with the document as it was.
    let before = s.doc.clone();
    assert!(s.execute("modify.distribute_to_keyframes", &json!({})).is_err());
    let mut s = session(vec![tweened(key(0, 4, vec![el(1, 0.0), el(2, 5.0)]), Easing::Linear), key(4, 1, vec![el(1, 9.0), el(2, 9.0)])]);
    select(&mut s, &[1, 2]);
    assert!(s.execute("modify.distribute_to_keyframes", &json!({})).unwrap_err().to_string().contains("tweened"));
    let _ = before;
}

/// What the stage draws at frame `f`: each item's transform, bottom to top.
fn drawn(s: &mut Session, f: u32) -> Vec<[f32; 6]> {
    s.frame = f;
    s.display_list().items.iter().map(|i| i.transform.m).collect()
}

fn same_picture(a: &[[f32; 6]], b: &[[f32; 6]]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.05))
}

/// Three layers: a tween chain, a motion tween and two still drawings.
fn three_layers() -> (Session, [LayerId; 3]) {
    let mut s = session(vec![tweened(key(0, 4, vec![el(1, 0.0)]), Easing::QuadIn), key(4, 4, vec![el(1, 100.0)])]);
    let mut ids = vec![s.layer];
    for keys in [vec![moving(0, 8, 2)], vec![key(0, 3, vec![el(3, 40.0)]), key(3, 5, vec![el(4, 80.0)])]] {
        let id = LayerId(s.doc.alloc_id());
        let mut l = anicraft_doc::Layer::new(id, format!("L{}", id.0));
        l.keyframes = keys.into_iter().map(Arc::new).collect();
        s.doc.timeline_mut(0).layers.push(Arc::new(l));
        ids.push(id);
    }
    (s, [ids[0], ids[1], ids[2]])
}

#[test]
fn layers_become_a_symbol_and_come_back_showing_the_same_frames() {
    let (mut s, [a, b, c]) = three_layers();
    let before: Vec<_> = (0..8).map(|f| drawn(&mut s, f)).collect();
    let v = s.execute("modify.layers_to_symbol", &json!({"layers": [a.0, b.0], "name": "Walk"})).unwrap();
    assert_eq!((v["layers"].as_u64(), v["frames"].as_u64(), v["name"].as_str()), (Some(2), Some(8), Some("Walk")));
    let tl = s.doc.timeline(0);
    assert_eq!(tl.layers.iter().map(|l| l.id.0).collect::<Vec<_>>(), [v["layer"].as_u64().unwrap(), c.0], "one layer in their place");
    assert_eq!(s.doc.library.last().map(|x| x.timeline.layers.iter().map(|l| l.id).collect::<Vec<_>>()), Some(vec![a, b]), "the layers themselves moved");
    for f in 0..8 {
        assert!(same_picture(&drawn(&mut s, f), &before[f as usize]), "as a symbol, frame {f}");
    }
    // The instance is selected: breaking it apart puts the layers back, in a folder.
    s.frame = 0;
    let w = s.execute("modify.break_apart_to_layers", &json!({})).unwrap();
    assert_eq!((w["layers"].as_array().map(Vec::len), w["frames"].as_u64(), w["left_out"].clone()), (Some(2), Some(8), json!([])));
    let tl = s.doc.timeline(0);
    let folder = tl.layers.iter().find(|l| l.id.0 == w["folder"].as_u64().unwrap()).unwrap();
    assert_eq!((folder.kind, folder.name.as_str()), (anicraft_doc::LayerKind::Folder, "Walk"));
    assert!(tl.layers.iter().filter(|l| w["layers"].as_array().unwrap().contains(&json!(l.id.0))).all(|l| l.parent == Some(folder.id)));
    assert_eq!(s.doc.library.len(), 1, "the symbol stays in the Library");
    for f in 0..8 {
        assert!(same_picture(&drawn(&mut s, f), &before[f as usize]), "as layers again, frame {f}");
    }
    // The copy has ids of its own: nothing on the timeline shares an id with the symbol.
    let inside: Vec<u64> = s.doc.library[0].timeline.layers.iter().flat_map(|l| l.keyframes.iter().flat_map(|k| k.elements.iter().map(|e| e.id.0))).collect();
    assert!(s.doc.timeline(0).layers.iter().flat_map(|l| l.keyframes.iter().flat_map(|k| k.elements.iter())).all(|e| !inside.contains(&e.id.0)));
    // Saved and opened again it is the same document; each command is one undo step.
    assert_eq!(format::from_json(&format::to_json(&s.doc).unwrap()).unwrap(), s.doc);
    s.execute("edit.undo", &json!({})).unwrap();
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.doc.timeline(0).layers.iter().map(|l| l.id).collect::<Vec<_>>(), [a, b, c]);
}

#[test]
fn a_placed_instance_breaks_apart_where_and_when_it_was() {
    let (mut s, [a, b, _]) = three_layers();
    let v = s.execute("modify.layers_to_symbol", &json!({"layers": [a.0, b.0]})).unwrap();
    let (holder, inst) = (LayerId(v["layer"].as_u64().unwrap()), ElementId(v["instance"].as_u64().unwrap()));
    // The instance moved, scaled and faded, on a keyframe that starts at frame 3.
    {
        let l = Arc::make_mut(s.doc.timeline_mut(0).layers.iter_mut().find(|l| l.id == holder).unwrap());
        let k = Arc::make_mut(&mut l.keyframes[0]);
        k.start = 3;
        let e = Arc::make_mut(&mut k.elements[0]);
        e.transform = Affine::translate(30.0, -20.0).mul(&Affine::scale(2.0, 2.0));
        e.color = anicraft_doc::ColorEffect::Alpha(0.5);
        l.keyframes.insert(0, Arc::new(Keyframe::new(0, 3)));
    }
    let before: Vec<_> = (0..11).map(|f| drawn(&mut s, f)).collect();
    s.frame = 5;
    s.layer = holder;
    s.select_only([inst]);
    let w = s.execute("modify.break_apart_to_layers", &json!({})).unwrap();
    assert_eq!(w["from"].as_u64(), Some(3));
    for f in 0..11 {
        assert!(same_picture(&drawn(&mut s, f), &before[f as usize]), "frame {f}: {:?} vs {:?}", drawn(&mut s, f), before[f as usize]);
    }
    let faded = s.doc.timeline(0).layers.iter().filter(|l| l.parent.is_some()).flat_map(|l| l.keyframes.iter().flat_map(|k| k.elements.iter())).all(|e| e.color == anicraft_doc::ColorEffect::Alpha(0.5));
    assert!(faded, "the instance's colour effect goes to each piece");
    // Stretched, a turning motion tween is exact on its keys only: the result says so.
    let (mut s, [_, b, _]) = three_layers();
    let v = s.execute("modify.layers_to_symbol", &json!({"layers": [b.0]})).unwrap();
    let holder = LayerId(v["layer"].as_u64().unwrap());
    {
        let l = Arc::make_mut(s.doc.timeline_mut(0).layers.iter_mut().find(|l| l.id == holder).unwrap());
        Arc::make_mut(&mut Arc::make_mut(&mut l.keyframes[0]).elements[0]).transform = Affine::scale(2.0, 0.5);
    }
    let (first, last) = (drawn(&mut s, 0), drawn(&mut s, 7));
    s.frame = 0;
    let w = s.execute("modify.break_apart_to_layers", &json!({})).unwrap();
    assert!(w["left_out"][0].as_str().is_some_and(|x| x.contains("motion tweens")), "{w}");
    assert!(same_picture(&drawn(&mut s, 0), &first) && same_picture(&drawn(&mut s, 7), &last), "exact on the keys");
}

#[test]
fn break_apart_refuses_to_change_explicit_path_timing_and_turn() {
    let (mut s, [_, animated, _]) = three_layers();
    {
        let l = s.doc.timeline_mut(0).layer_mut(animated).unwrap();
        let k = Arc::make_mut(&mut l.keyframes[0]);
        let base = anicraft_doc::Props::of(&k.elements[0]);
        let m = k.motion.as_mut().unwrap();
        let mut path = Path::new();
        path.move_to(Vec2::new(5.0, 10.0));
        path.line_to(Vec2::new(105.0, 10.0));
        path.line_to(Vec2::new(105.0, 110.0));
        assert!(m.set_path(&path, &base, 7));
        assert!(m.set_path_timing(vec![(0.0, Easing::QuadOut)], 80.0));
    }
    let v = s.execute("modify.layers_to_symbol", &json!({"layers": [animated.0]})).unwrap();
    let holder = LayerId(v["layer"].as_u64().unwrap());
    for place in [Affine::scale(2.0, 0.5), Affine::scale(-1.0, 1.0)] {
        let l = s.doc.timeline_mut(0).layer_mut(holder).unwrap();
        Arc::make_mut(&mut Arc::make_mut(&mut l.keyframes[0]).elements[0]).transform = place;
        let before = s.doc.clone();
        let err = s.execute("modify.break_apart_to_layers", &json!({})).unwrap_err();
        assert!(err.to_string().contains("explicit motion path timing"));
        assert_eq!(s.doc, before);
    }
    let l = s.doc.timeline_mut(0).layer_mut(holder).unwrap();
    Arc::make_mut(&mut Arc::make_mut(&mut l.keyframes[0]).elements[0]).transform = Affine::scale(2.0, 2.0);
    assert!(s.execute("modify.break_apart_to_layers", &json!({})).is_ok());
}

#[test]
fn break_apart_refuses_a_symbol_with_parented_layers() {
    let (mut s, [a, b, _]) = three_layers();
    s.execute("layer.set_parent", &json!({"layer": b.0, "parent": a.0})).unwrap();
    s.execute("modify.layers_to_symbol", &json!({"layers": [a.0, b.0]})).unwrap();
    assert_eq!(s.doc.library.last().and_then(|x| x.timeline.layer(b)).and_then(|l| l.rig_parent), Some(a));
    let before = s.doc.clone();
    let err = s.execute("modify.break_apart_to_layers", &json!({})).unwrap_err().to_string();
    assert!(err.contains("layer parenting"));
    assert_eq!(s.doc, before);
}

#[test]
fn a_parented_symbol_duplicates_with_its_links_and_break_apart_still_refuses_it() {
    let (mut s, [a, b, _]) = three_layers();
    s.execute("layer.set_parent", &json!({"layer": b.0, "parent": a.0})).unwrap();
    let v = s.execute("modify.layers_to_symbol", &json!({"layers": [a.0, b.0]})).unwrap();
    let dup = s.execute("library.duplicate", &json!({"symbol": v["symbol"]})).unwrap();
    let copy = s.doc.symbol(anicraft_doc::SymbolId(dup["symbol"].as_u64().unwrap())).unwrap();
    let (ca, cb) = (&copy.timeline.layers[0], &copy.timeline.layers[1]);
    assert_ne!(ca.id, a, "the copy has layers of its own");
    assert_eq!(cb.rig_parent, Some(ca.id), "the copy's follower follows the copy's own layer");
    // An instance of the copy, on a layer of its own and the only thing selected: the refusal is
    // the copy's, not the original's.
    s.frame = 0;
    s.execute("layer.new", &json!({})).unwrap();
    let placed = s.execute("library.place", &json!({"symbol": dup["symbol"]})).unwrap();
    s.select_only([ElementId(placed["element"].as_u64().unwrap())]);
    let before = s.doc.clone();
    let err = s.execute("modify.break_apart_to_layers", &json!({})).unwrap_err().to_string();
    assert!(err.contains("layer parenting"), "{err}");
    assert_eq!(s.doc, before, "a refused break apart changes nothing");
}

#[test]
fn symbol_and_layer_conversions_say_why_they_can_t() {
    let (mut s, [a, _, _]) = three_layers();
    let before = s.doc.clone();
    let err = |s: &mut Session, id: &str, p: Value| s.execute(id, &p).unwrap_err().to_string();
    assert!(err(&mut s, "modify.break_apart_to_layers", json!({})).contains("select one symbol instance"));
    s.select_only([ElementId(1)]);
    assert!(err(&mut s, "modify.break_apart_to_layers", json!({})).contains("not a symbol instance"));
    assert!(err(&mut s, "modify.layers_to_symbol", json!({"layers": [a.0], "kind": "button"})).contains("graphic or movie_clip"));
    assert!(s.execute("modify.layers_to_symbol", &json!({"layers": [999_999]})).is_err());
    assert_eq!(s.doc, before);
    // An instance's filters and blend mode belong to the symbol as one picture: said, not lost
    // in silence.
    let v = s.execute("modify.layers_to_symbol", &json!({"layers": [a.0]})).unwrap();
    let holder = LayerId(v["layer"].as_u64().unwrap());
    {
        let l = Arc::make_mut(s.doc.timeline_mut(0).layers.iter_mut().find(|l| l.id == holder).unwrap());
        let e = Arc::make_mut(&mut Arc::make_mut(&mut l.keyframes[0]).elements[0]);
        if let ElementKind::Symbol { blend, .. } = &mut e.kind {
            *blend = anicraft_doc::BlendMode::Multiply;
        }
    }
    let w = s.execute("modify.break_apart_to_layers", &json!({})).unwrap();
    assert_eq!(w["left_out"], json!(["blend mode"]));
}

#[test]
fn stagger_only_splits_motion_when_a_retained_exposure_needs_a_new_start() {
    let motion = motion_with_timing_boundary([99_990.0; 2], 90.0);
    let make = |s: &mut Session, name: &str, keys: Vec<Keyframe>| {
        let id = LayerId(s.doc.alloc_id());
        let mut l = anicraft_doc::Layer::new(id, name);
        l.keyframes = keys.into_iter().map(Arc::new).collect();
        s.doc.timeline_mut(0).layers.push(Arc::new(l));
        id
    };

    let mut s = session(vec![key(0, 19, vec![el(1, 0.0)])]);
    let a = s.layer;
    let b = make(&mut s, "Ordinary", vec![key(0, 19, vec![el(3, 0.0)])]);
    let c = make(&mut s, "Explicit timing", vec![motion.clone()]);
    let original = s.doc.clone();
    let params = json!({"layers": [a.0, b.0, c.0], "frame": 10, "count": 2, "interval": 1});
    let error = s.execute("timeline.stagger_frames", &params).unwrap_err();
    assert!(error.to_string().contains("Rotation key outside its range"), "{error}");
    assert_eq!(s.doc, original);
    assert_eq!(s.history().undo_len(), 0);

    for overwrite in [false, true] {
        let mut s = Session::new(original.clone());
        let params = json!({"layers": [a.0, c.0], "frame": 0, "count": 19, "interval": 1, "overwrite": overwrite});
        s.execute("timeline.stagger_frames", &params).unwrap();
        let moved = s.timeline().layer(c).unwrap().keyframe_at(1).unwrap();
        assert_eq!((moved.start, moved.duration), (1, 19));
        assert_eq!(moved.motion, motion.motion);
    }

    let mut dst_motion = motion;
    dst_motion.start = 6;
    let mut s = session(vec![key(0, 3, vec![el(1, 0.0)])]);
    let a = s.layer;
    let b = make(&mut s, "Overwrite the middle of a motion exposure", vec![key(0, 3, vec![el(3, 0.0)]), dst_motion]);
    s.execute("timeline.stagger_frames", &json!({"layers": [a.0, b.0], "frame": 0, "count": 3, "interval": 9, "overwrite": true})).unwrap();
    let keys = &s.timeline().layer(b).unwrap().keyframes;
    assert_eq!(keys.iter().map(|k| (k.start, k.duration)).collect::<Vec<_>>(), [(0, 9), (9, 16)]);
    assert!(keys.iter().all(|key| key.motion.is_none()));
}

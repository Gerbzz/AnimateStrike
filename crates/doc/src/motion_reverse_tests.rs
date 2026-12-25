//! A motion tween played backwards (Reverse Frames, ADR 0140): frame `f` of the reversed span
//! must show what frame `last − f` of the span showed.

use super::*;
use crate::{ColorEffect, ElementKind, Shape};

fn el(x: f32, y: f32) -> Element {
    Element { id: ElementId(1), name: String::new(), transform: Affine::translate(x, y), color: ColorEffect::default(), kind: ElementKind::Shape(Shape::filled(Path::rect(0.0, 0.0, 10.0, 10.0), crate::Paint::Solid(crate::Rgba::BLACK))) }
}

/// The widest gap between what `m` shows on `base` and what its reverse shows, frame for
/// mirrored frame: the transform's six numbers and the colour's alpha.
fn worst(m: &MotionTween, base: &Element, last: u32) -> f32 {
    let (start, back) = m.reversed(base, last).unwrap();
    assert!(back.is_sane(), "{back:?}");
    let mut worst = 0.0f32;
    for f in 0..=last {
        let (a, b) = (m.apply(base, (last - f) as f32), back.apply(&start, f as f32));
        for (x, y) in a.transform.m.iter().zip(b.transform.m) {
            worst = worst.max((x - y).abs());
        }
        worst = worst.max((Props::of(&a).get(Property::Alpha) - Props::of(&b).get(Property::Alpha)).abs() / 100.0);
    }
    worst
}

#[test]
fn curves_with_eases_play_backwards_frame_for_frame() {
    let base = el(10.0, 20.0);
    let mut m = MotionTween::new(base.id);
    m.set_key(Property::X, 0, 10.0, 10.0);
    m.set_key(Property::X, 8, 200.0, 10.0);
    m.set_key(Property::X, 20, 60.0, 10.0);
    m.set_key(Property::Y, 5, 90.0, 20.0);
    m.set_key(Property::Rotation, 20, 400.0, 0.0);
    m.set_key(Property::ScaleX, 12, 250.0, 100.0);
    m.set_key(Property::Alpha, 20, 10.0, 100.0);
    for t in &mut m.tracks {
        for (i, k) in t.keys.iter_mut().enumerate() {
            k.ease = [Easing::QuadIn, Easing::Classic(70.0), Easing::BounceOut, Easing::CubicBezier(0.1, 0.9, 0.4, 0.2)][i % 4].clone();
        }
    }
    assert!(worst(&m, &base, 20) < 2e-2, "{}", worst(&m, &base, 20));
    // It is a different tween (not the same one handed back), and twice reversed it is the
    // motion it was.
    let (start, back) = m.reversed(&base, 20).unwrap();
    assert_ne!(back, m);
    assert!((Props::of(&start).get(Property::X) - 60.0).abs() < 1e-3, "the reversed span's own object is the last frame's");
    let (again, twice) = back.reversed(&start, 20).unwrap();
    for f in 0..=20 {
        let (a, b) = (m.apply(&base, f as f32).transform, twice.apply(&again, f as f32).transform);
        assert!(a.m.iter().zip(b.m).all(|(x, y)| (x - y).abs() < 4e-2), "frame {f}: {a:?} {b:?}");
    }
    // Keep area: the follower axis is derived from the first frame's area, which is now the
    // last frame's.
    m.keep_area = true;
    assert!(worst(&m, &base, 20) < 2e-2, "{}", worst(&m, &base, 20));
    // A span shorter than its curves is cut at its end: both ends still match.
    let (start, back) = m.reversed(&base, 14).unwrap();
    let (a, b) = (m.apply(&base, 14.0).transform, back.apply(&start, 0.0).transform);
    let (c, d) = (m.apply(&base, 0.0).transform, back.apply(&start, 14.0).transform);
    assert!(a.m.iter().zip(b.m).chain(c.m.iter().zip(d.m)).all(|(x, y)| (x - y).abs() < 1e-2), "{a:?} {b:?} {c:?} {d:?}");
}

#[test]
fn a_motion_path_with_a_pin_and_orient_plays_backwards() {
    let base = el(0.0, 0.0);
    let mut m = MotionTween::new(base.id);
    m.set_key(Property::X, 0, 0.0, 0.0);
    m.set_key(Property::X, 24, 300.0, 0.0);
    let mut p = Path::new();
    p.move_to(Vec2::new(0.0, 0.0));
    p.cubic_to(Vec2::new(50.0, -120.0), Vec2::new(100.0, -120.0), Vec2::new(150.0, 0.0));
    p.cubic_to(Vec2::new(200.0, 120.0), Vec2::new(250.0, 120.0), Vec2::new(300.0, 0.0));
    assert!(m.set_path(&p, &Props::of(&base), 24));
    m.orient = true;
    assert!(worst(&m, &base, 24) < 0.5, "{}", worst(&m, &base, 24));
    m.pin(1, 6, &Props::of(&base)).unwrap();
    let w = worst(&m, &base, 24);
    assert!(w < 0.5, "{w}");
    let (_, back) = m.reversed(&base, 24).unwrap();
    assert_eq!(back.live_pins(), vec![Pin { frame: 18, anchor: 1 }], "the pin stays on its anchor");
    assert!(back.orient && back.path.is_some());
}

#[test]
fn a_held_property_changes_on_the_frames_it_changed_on() {
    let Some(p) = Property::ALL.into_iter().find(|p| p.is_stepped()) else { return };
    let base = el(0.0, 0.0);
    let mut m = MotionTween::new(base.id);
    let (lo, hi) = (*p.range().start(), *p.range().end());
    m.tracks.push(Track { property: p, keys: vec![PropertyKey { frame: 0, value: lo, ease: Easing::Linear }, PropertyKey { frame: 3, value: hi, ease: Easing::Linear }, PropertyKey { frame: 7, value: lo, ease: Easing::Linear }] });
    let (_, back) = m.reversed(&base, 9).unwrap();
    let (old, new) = (&m.tracks[0], &back.tracks[0]);
    for f in 0..=9u32 {
        assert_eq!(new.value_at(f as f32), old.value_at((9 - f) as f32), "frame {f}");
    }
}

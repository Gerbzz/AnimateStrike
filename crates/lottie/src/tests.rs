//! The importer against small Lottie documents written here from the public lottie-spec.

use super::*;
use anicraft_doc::Paint;
use serde_json::json;

fn doc(layers: Json) -> Vec<u8> {
    json!({"v": "5.7.0", "fr": 24, "ip": 0, "op": 24, "w": 320, "h": 180, "nm": "Test", "layers": layers}).to_string().into_bytes()
}

fn tr(p: [f64; 2]) -> Json {
    json!({"ty": "tr", "a": {"a": 0, "k": [0, 0]}, "p": {"a": 0, "k": p}, "s": {"a": 0, "k": [100, 100]}, "r": {"a": 0, "k": 0}, "o": {"a": 0, "k": 100}})
}

fn red_square() -> Json {
    json!({"ty": "gr", "nm": "Square", "it": [
        {"ty": "rc", "p": {"a": 0, "k": [0, 0]}, "s": {"a": 0, "k": [40, 40]}, "r": {"a": 0, "k": 0}},
        {"ty": "fl", "c": {"a": 0, "k": [1, 0, 0, 1]}, "o": {"a": 0, "k": 100}, "r": 1},
        tr([0.0, 0.0])
    ]})
}

fn layer(ks: Json, shapes: Json) -> Json {
    json!({"ty": 4, "nm": "Box", "ind": 1, "ip": 0, "op": 24, "st": 0, "ks": ks, "shapes": shapes})
}

fn still(p: [f64; 2]) -> Json {
    json!({"a": {"a": 0, "k": [0, 0]}, "p": {"a": 0, "k": p}, "s": {"a": 0, "k": [100, 100]}, "r": {"a": 0, "k": 0}, "o": {"a": 0, "k": 100}})
}

fn bounds_at(d: &Document, frame: u32) -> anicraft_geom::Rect {
    let dl = anicraft_doc::evaluate(d, frame);
    dl.items.iter().fold(anicraft_geom::Rect::EMPTY, |r, i| r.union(&i.path.bounds().transformed(&i.transform)))
}

#[test]
fn a_still_shape_layer_is_drawn_where_it_stands_in_its_colour() {
    let (d, report) = import(&doc(json!([layer(still([100.0, 60.0]), json!([red_square()]))]))).expect("imports");
    assert_eq!((d.stage.width, d.stage.height), (320, 180));
    assert!(d.timeline(0).frame_count() >= 24, "the composition's frames");
    let b = bounds_at(&d, 0);
    assert!((b.center().x - 100.0).abs() < 0.5 && (b.center().y - 60.0).abs() < 0.5, "centred on the layer's position: {b:?}");
    assert!((b.width() - 40.0).abs() < 0.5, "the rectangle's size: {b:?}");
    let dl = anicraft_doc::evaluate(&d, 0);
    assert!(matches!(dl.items.first().and_then(|i| i.fill.clone()), Some(Paint::Solid(c)) if c.r > 0.99 && c.g < 0.01));
    assert!(report.notes.is_empty(), "nothing left out: {:?}", report.notes);
    assert!(d.library.is_empty(), "a still layer needs no symbol");
}

#[test]
fn a_moving_layer_becomes_a_motion_tween_that_keeps_its_ease() {
    // From x 50 to 270 over 23 frames, easing in (slow start).
    let p = json!({"a": 1, "k": [
        {"t": 0, "s": [50, 90], "o": {"x": [0.6], "y": [0]}, "i": {"x": [1], "y": [1]}},
        {"t": 23, "s": [270, 90]}
    ]});
    let ks = json!({"a": {"a": 0, "k": [0, 0]}, "p": p, "s": {"a": 0, "k": [100, 100]}, "r": {"a": 0, "k": 0}, "o": {"a": 0, "k": 100}});
    let (d, report) = import(&doc(json!([layer(ks, json!([red_square()]))]))).expect("imports");
    assert_eq!(report.tweens, 1);
    let key = d.timeline(0).layers.first().and_then(|l| l.keyframe_at(0)).expect("a keyframe");
    let motion = key.motion.as_ref().expect("a motion tween");
    let x = motion.tracks.iter().find(|t| t.property == Property::X).expect("an X track");
    assert_eq!(x.keys.iter().map(|k| k.frame).collect::<Vec<_>>(), vec![0, 23], "one key per Lottie key");
    assert!(matches!(x.keys.first().map(|k| &k.ease), Some(Easing::CubicBezier(..))), "the ease is kept");
    let at = |f: u32| bounds_at(&d, f).center().x;
    assert!((at(0) - 50.0).abs() < 0.5 && (at(23) - 270.0).abs() < 0.5, "the ends: {} {}", at(0), at(23));
    assert!(at(12) < 160.0, "easing in: behind the straight line half way ({})", at(12));
    assert_eq!(d.library.len(), 1, "the artwork is a symbol");
}

#[test]
fn layers_keep_their_order_and_what_cannot_come_across_is_named() {
    let trim = json!({"ty": "tm", "s": {"a": 0, "k": 0}, "e": {"a": 0, "k": 50}, "o": {"a": 0, "k": 0}, "m": 1});
    let top = json!({"ty": 4, "nm": "Top", "ind": 1, "ip": 0, "op": 24, "ks": still([50.0, 50.0]), "shapes": [red_square(), trim]});
    let bottom = json!({"ty": 1, "nm": "Back", "ind": 2, "ip": 0, "op": 24, "ks": still([0.0, 0.0]), "sc": "#3366cc", "sw": 320, "sh": 180});
    let (d, report) = import(&doc(json!([top, bottom]))).expect("imports");
    let names: Vec<&str> = d.timeline(0).layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, vec!["Top", "Back"], "topmost first, as in the file");
    assert!(report.notes.contains_key("trim paths"), "{:?}", report.notes);
    assert!(report.summary().contains("trim paths"));
}

#[test]
fn a_layer_shows_only_between_its_in_and_out_points() {
    let mut l = layer(still([100.0, 60.0]), json!([red_square()]));
    l["ip"] = json!(6);
    l["op"] = json!(12);
    let (d, _) = import(&doc(json!([l]))).expect("imports");
    let drawn = |f: u32| !anicraft_doc::evaluate(&d, f).items.is_empty();
    assert!(!drawn(0) && drawn(6) && drawn(11) && !drawn(12));
}

#[test]
fn a_dotlottie_archive_opens_its_first_animation() {
    let json = doc(json!([layer(still([100.0, 60.0]), json!([red_square()]))]));
    let manifest = json!({"version": "1", "animations": [{"id": "walk"}]}).to_string().into_bytes();
    let zip = craft_lottie::zip::store(&[("manifest.json".to_string(), manifest), ("animations/walk.json".to_string(), json)]);
    assert!(sniff(&zip));
    let (d, _) = import(&zip).expect("imports");
    assert!(!bounds_at(&d, 0).is_empty());
}

#[test]
fn hostile_documents_never_panic() {
    let good = doc(json!([layer(still([100.0, 60.0]), json!([red_square()]))]));
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for cut in (0..good.len()).step_by(7) {
        let _ = import(good.get(..cut).unwrap_or_default());
    }
    for _ in 0..300 {
        let mut bad = good.clone();
        for _ in 0..4 {
            let i = (next() as usize) % bad.len();
            let c = b"0123456789-.e[]{},:\"aktsp9"[(next() as usize) % 26];
            if let Some(b) = bad.get_mut(i) {
                *b = c;
            }
        }
        if let Ok((d, _)) = import(&bad) {
            let _ = anicraft_doc::evaluate(&d, 0);
        }
    }
    // Values of the wrong kind and absurd sizes.
    for odd in [
        json!({"w": 1e30, "h": -5, "fr": 0, "ip": 10, "op": 5, "layers": [{"ty": 4, "shapes": [{"ty": "sr", "pt": {"a": 0, "k": 1e9}}]}]}),
        json!({"w": 10, "h": 10, "layers": [{"ty": 0, "refId": "a"}], "assets": [{"id": "a", "layers": [{"ty": 0, "refId": "a"}]}]}),
    ] {
        if let Ok((d, _)) = import(odd.to_string().as_bytes()) {
            let _ = anicraft_doc::evaluate(&d, 0);
        }
    }
}

fn st(v: Json) -> Json {
    json!({"a": 0, "k": v})
}

#[test]
fn shapes_strokes_and_gradients_paint_the_paths_before_them() {
    // A star and a polygon stroked, in a group at twice the size.
    let outline = json!({"ty": "gr", "nm": "Outline", "it": [
        {"ty": "sr", "sy": 1, "pt": st(json!(5)), "p": st(json!([100, 100])), "r": st(json!(0)), "or": st(json!(40)), "ir": st(json!(20)), "os": st(json!(10)), "is": st(json!(0))},
        {"ty": "sr", "sy": 2, "pt": st(json!(6)), "p": st(json!([200, 100])), "r": st(json!(0)), "or": st(json!(30)), "os": st(json!(0))},
        {"ty": "st", "c": st(json!([0, 0, 1, 1])), "o": st(json!(100)), "w": st(json!(3)), "lc": 1, "lj": 3, "ml": 10, "d": [{"n": "d", "v": st(json!(4))}]},
        {"ty": "tr", "a": st(json!([0, 0])), "p": st(json!([0, 0])), "s": st(json!([200, 200])), "r": st(json!(0)), "o": st(json!(100))}
    ]});
    // An ellipse and a triangle under a linear gradient that fades in, the group half opaque.
    let wash = json!({"ty": "gr", "nm": "Wash", "it": [
        {"ty": "el", "p": st(json!([50, 50])), "s": st(json!([40, 20]))},
        {"ty": "sh", "ks": st(json!({"c": true, "v": [[0, 0], [20, 0], [10, 20]], "i": [[0, 0], [0, 0], [0, 0]], "o": [[0, 0], [0, 0], [0, 0]]}))},
        {"ty": "gf", "o": st(json!(100)), "r": 1, "s": st(json!([0, 0])), "e": st(json!([40, 0])), "t": 1,
         "g": {"p": 3, "k": st(json!([0, 1, 0, 0, 0.5, 0, 1, 0, 1, 0, 0, 1, 0, 0.2, 1, 1]))}},
        {"ty": "tr", "a": st(json!([0, 0])), "p": st(json!([0, 0])), "s": st(json!([100, 100])), "r": st(json!(0)), "o": st(json!(50))}
    ]});
    // A rounded rectangle under a radial gradient, then a fill whose colour is animated.
    let glow = json!({"ty": "gr", "nm": "Glow", "it": [
        {"ty": "rc", "p": st(json!([0, 0])), "s": st(json!([30, 30])), "r": st(json!(5))},
        {"ty": "gf", "o": st(json!(100)), "s": st(json!([0, 0])), "e": st(json!([15, 0])), "t": 2, "g": {"p": 2, "k": st(json!([0, 1, 1, 1, 1, 0, 0, 0]))}},
        {"ty": "fl", "c": {"a": 1, "k": [{"t": 0, "s": [1, 0, 0, 1]}, {"t": 10, "s": [0, 1, 0, 1]}]}, "o": st(json!(100))},
        tr([0.0, 0.0])
    ]});
    let hidden_fill = json!({"ty": "fl", "hd": true, "c": st(json!([0, 0, 0, 1])), "o": st(json!(100))});
    let mut items = vec![outline, wash, glow, hidden_fill];
    items.extend(["gs", "rp", "mm", "rd", "pb", "tw", "zz", "op", "xx"].iter().map(|t| json!({"ty": t})));
    let (d, report) = import(&doc(json!([layer(still([0.0, 0.0]), Json::Array(items))]))).expect("imports");
    let dl = anicraft_doc::evaluate(&d, 0);
    assert_eq!(dl.items.len(), 4, "one object per visible fill and stroke; the hidden fill paints nothing");

    let stroked = dl.items.iter().find(|i| i.stroke.is_some()).expect("the stroke");
    let s = stroked.stroke.as_ref().expect("a stroke");
    assert!(s.width > 3.0, "the width grows with its group: {}", s.width);
    assert_eq!((s.style.cap, s.style.join), (anicraft_doc::Cap::Butt, anicraft_doc::Join::Bevel));
    let b = stroked.path.bounds().transformed(&stroked.transform);
    assert!(b.contains(anicraft_geom::Vec2::new(200.0, 200.0)) && b.contains(anicraft_geom::Vec2::new(400.0, 200.0)), "both shapes, scaled: {b:?}");

    let linear = dl.items.iter().find_map(|i| match &i.fill {
        Some(Paint::Linear { stops, .. }) => Some(stops.clone()),
        _ => None,
    });
    let stops = linear.expect("a linear gradient");
    let (first, last) = (stops.first().expect("stops"), stops.last().expect("stops"));
    assert!(first.color.a < last.color.a, "the gradient's own opacity stops");
    assert!(last.color.a < 0.75, "faded by its group's opacity: {}", last.color.a);
    assert!(dl.items.iter().any(|i| matches!(&i.fill, Some(Paint::Radial { radius, .. }) if (*radius - 15.0).abs() < 0.5)));

    for what in [
        "gradient strokes",
        "repeaters",
        "merge paths",
        "round corners",
        "dashed strokes (drawn solid)",
        "rounded star and polygon points (drawn sharp)",
        "animated shapes and colours (held at their first frame)",
        "shape items AnimateStrike doesn't know",
    ] {
        assert!(report.notes.contains_key(what), "{what}: {:?}", report.notes);
    }
}

#[test]
fn parents_precompositions_holds_and_what_is_left_out() {
    let shape = |ind: i64, ks: Json| json!({"ty": 4, "nm": format!("L{ind}"), "ind": ind, "ip": 0, "op": 24, "ks": ks, "shapes": [red_square()]});
    let keyed = |a: Json, b: Json| json!({"a": 1, "k": [{"t": 0, "s": a, "h": 1}, {"t": 10, "s": b}]});
    // A null 50 to the right; its child holds still, then jumps, and fades out.
    let rig = json!({"ty": 3, "nm": "Rig", "ind": 1, "ks": still([50.0, 0.0])});
    let mut child_ks = still([0.0, 0.0]);
    child_ks["p"] = keyed(json!([0, 0]), json!([100, 0]));
    child_ks["o"] = json!({"a": 1, "k": [{"t": 0, "s": [100], "o": {"x": [0.4], "y": [0]}, "i": {"x": [0.6], "y": [1]}}, {"t": 12, "s": [0]}]});
    child_ks["r"] = json!({"a": 1, "x": "time * 10", "k": [{"t": 0, "s": [0]}, {"t": 5.5, "s": [45]}]});
    let mut child = shape(2, child_ks);
    child["parent"] = json!(1);
    // A precomposition, time-remapped, and one whose asset is missing.
    let pre = json!({"ty": 0, "nm": "Pre", "ind": 3, "refId": "inner", "tm": st(json!(0)), "ks": still([10.0, 10.0])});
    let missing = json!({"ty": 0, "nm": "Gone", "ind": 4, "refId": "nope", "ks": still([0.0, 0.0])});
    // A parent that moves, and a layer that follows it.
    let mut mover_ks = still([0.0, 0.0]);
    mover_ks["p"] = keyed(json!([0, 0]), json!([10, 0]));
    let mover = shape(5, mover_ks);
    let mut follower = shape(6, still([0.0, 0.0]));
    follower["parent"] = json!(5);
    // A scaled parent, and a moving layer inside it with a curved path, a moving anchor and skew.
    let mut big_ks = still([0.0, 0.0]);
    big_ks["s"] = st(json!([200, 200]));
    let big = json!({"ty": 3, "ind": 7, "ks": big_ks});
    let mut inside_ks = still([0.0, 0.0]);
    inside_ks["p"] = json!({"a": 1, "k": [{"t": 0, "s": [0, 0], "to": [10, 10, 0], "ti": [-10, 0, 0]}, {"t": 10, "s": [50, 0]}]});
    inside_ks["a"] = keyed(json!([0, 0]), json!([5, 5]));
    inside_ks["sk"] = st(json!(10));
    let mut inside = shape(8, inside_ks);
    inside["parent"] = json!(7);
    // Kinds that don't come across.
    let image = json!({"ty": 2, "ind": 9, "refId": "img", "ks": still([0.0, 0.0])});
    let text = json!({"ty": 5, "ind": 10, "ks": still([0.0, 0.0]), "t": {}});
    let odd = json!({"ty": 99, "ind": 11, "ks": still([0.0, 0.0])});
    let mut matte = shape(12, still([0.0, 0.0]));
    matte["td"] = json!(1);
    matte["ef"] = json!([{"ty": 5}]);
    matte["masksProperties"] = json!([{"mode": "a"}]);
    matte["ddd"] = json!(1);
    let layers = json!([rig, child, pre, missing, mover, follower, big, inside, image, text, odd, matte]);
    let file = json!({"v": "5.7.0", "fr": 500, "ip": 0, "op": 24, "w": 320, "h": 180, "layers": layers,
        "assets": [{"id": "inner", "layers": [shape(1, still([0.0, 0.0]))]}]});
    let (d, report) = import(file.to_string().as_bytes()).expect("imports");

    let child = d.timeline(0).layers.iter().find(|l| l.name == "L2").expect("the child");
    let motion = child.keyframe_at(0).and_then(|k| k.motion.clone()).expect("a motion tween");
    let x = motion.tracks.iter().find(|t| t.property == Property::X).expect("an X track");
    let values: Vec<(u32, f32)> = x.keys.iter().map(|k| (k.frame, k.value)).collect();
    let (first, held, last) = (values[0], values[1], values[values.len() - 1]);
    assert!((first.1 - 50.0).abs() < 1e-3, "placed by its parent: {values:?}");
    assert!(held.0 == 9 && held.1 == first.1, "held until the frame before the next key: {values:?}");
    assert!(last.1 > held.1, "then it moves: {values:?}");
    assert!(motion.tracks.iter().any(|t| t.property == Property::Alpha), "the fade is a track");
    assert!(d.timeline(0).layers.iter().all(|l| l.name != "Rig"), "a null layer draws nothing");
    let pre = d.timeline(0).layers.iter().find(|l| l.name == "Pre").and_then(|l| l.keyframe_at(0)).expect("the precomposition's layer");
    assert!(pre.elements.iter().any(|e| matches!(e.kind, anicraft_doc::ElementKind::Symbol { .. })), "the precomposition is a symbol instance");

    for what in [
        "a frame rate outside 1 to 120 fps",
        "3D layers (drawn flat)",
        "time remapping on a precomposition (plays at its own speed)",
        "a precomposition that is missing or nested too deep",
        "image layers",
        "text layers",
        "layers of a kind AnimateStrike doesn't know",
        "track mattes (the matte layer is hidden, the layer it shapes shows whole)",
        "layer effects",
        "layer masks",
        "an animated anchor point (held at its first value)",
        "skew on a layer",
        "a moving layer inside a turned or scaled parent (placed without the parent)",
        "a layer that follows a moving parent (placed by the parent's first frame)",
        "a curved motion path (straightened)",
        "expressions (their keys are kept)",
        "keys between frames (moved to the nearest frame)",
    ] {
        assert!(report.notes.contains_key(what), "{what}: {:?}", report.notes);
    }
}

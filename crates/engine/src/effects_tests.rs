//! Effects on a layer and on a keyframe (ADR 0141) through their commands: several layers in
//! one step, layers that take none, the filter commands' `of`, keyframes that keep the look,
//! Layer Properties for several layers, and the Frame Picker's keyframe option on
//! `element.set_loop`.

use crate::Session;
use anicraft_doc::{BlendMode, ColorEffect, ElementKind, LayerId, LoopMode};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn new_layer(s: &mut Session) -> LayerId {
    let id = LayerId(run(s, "layer.new", json!({}))["layer"].as_u64().unwrap());
    run(s, "draw.rect", json!({"x": 10, "y": 10, "w": 20, "h": 20, "fill": "#ff0000", "stroke": null, "object": true}));
    id
}

/// Three layers with a square each (top to bottom: `c`, `b`, `a`), ten frames long.
fn three() -> (Session, [LayerId; 3]) {
    let mut s = Session::default();
    let a = s.layer;
    run(&mut s, "draw.rect", json!({"x": 10, "y": 10, "w": 20, "h": 20, "fill": "#ff0000", "stroke": null, "object": true}));
    let b = new_layer(&mut s);
    let c = new_layer(&mut s);
    run(&mut s, "timeline.insert_frame", json!({"layers": [a.0, b.0, c.0], "frame": 0, "count": 9}));
    (s, [a, b, c])
}

fn layer(s: &Session, id: LayerId) -> &anicraft_doc::Layer {
    s.timeline().layer(id).unwrap()
}

const BLUR: fn(f32) -> Value = |x| json!({"type": "blur", "blur_x": x, "blur_y": x, "quality": 1});

#[test]
fn effects_set_on_every_selected_layer_are_one_undo_step_and_skip_what_takes_none() {
    let (mut s, [a, b, c]) = three();
    run(&mut s, "layer.set_type", json!({"layer": c.0, "type": "guide"}));
    run(&mut s, "layer.select", json!({"layer": a.0}));
    run(&mut s, "layer.select", json!({"layer": c.0, "add": "range"}));
    let steps = s.history().undo_len();
    let r = run(&mut s, "layer.set_effects", json!({"style": "tint", "tint": "#0000ff", "tint_amount": 50, "blend": "multiply", "filters": [BLUR(4.0)]}));
    assert_eq!(r["layers"], json!([b.0, a.0]), "top to bottom, the layers that draw artwork");
    assert_eq!(r["skipped"], json!([c.0]), "the guide layer takes none, and the command says so");
    assert_eq!(s.history().undo_len(), steps + 1);
    for id in [a, b] {
        let fx = &layer(&s, id).effects;
        assert!(matches!(fx.color, ColorEffect::Tint { amount, .. } if (amount - 0.5).abs() < 1e-6));
        assert_eq!((fx.blend, fx.filters.len()), (BlendMode::Multiply, 1));
    }
    assert!(layer(&s, c).effects.is_none());
    // One value alone keeps the rest; clear takes them all away.
    run(&mut s, "layer.set_effects", json!({"layer": a.0, "blend": "screen"}));
    assert_eq!((layer(&s, a).effects.blend, layer(&s, a).effects.filters.len()), (BlendMode::Screen, 1));
    run(&mut s, "layer.set_effects", json!({"layer": a.0, "clear": true}));
    assert!(layer(&s, a).effects.is_none());
    // Only layers that take none: refused, with nothing changed.
    assert!(s.execute("layer.set_effects", &json!({"layer": c.0, "blend": "add"})).is_err());
    assert!(s.execute("layer.set_effects", &json!({"layer": a.0})).is_err(), "nothing to set");
    assert!(s.execute("layer.set_effects", &json!({"layer": a.0, "blend": "nope"})).is_err());
}

#[test]
fn a_keyframes_effects_show_only_on_its_span_and_a_new_keyframe_keeps_the_look() {
    let (mut s, [a, _, _]) = three();
    run(&mut s, "layer.select", json!({"layer": a.0}));
    run(&mut s, "timeline.goto", json!({"frame": 5}));
    run(&mut s, "timeline.insert_keyframe", json!({}));
    let r = run(&mut s, "timeline.set_frame_effects", json!({"style": "alpha", "alpha": 0, "filters": [BLUR(20.0)]}));
    assert_eq!((&r["frame"], &r["layers"]), (&json!(5), &json!([a.0])));
    let shown = |s: &mut Session, f: u32| run(s, "layer.effects", json!({"layer": a.0, "frame": f}))["shown"].clone();
    assert_eq!(shown(&mut s, 4), json!({"opacity": 100.0, "blend": "normal", "filters": 0}));
    assert_eq!(shown(&mut s, 5), json!({"opacity": 0.0, "blend": "normal", "filters": 1}));
    // Across a classic tween the effects travel, and a keyframe made on the way holds what
    // that frame showed, so the frames around it look as they did.
    run(&mut s, "timeline.set_frame_effects", json!({"frame": 0, "filters": [BLUR(0.0)]}));
    run(&mut s, "timeline.create_tween", json!({"frame": 0, "easing": "Linear"}));
    let before: Vec<Value> = (0..6).map(|f| shown(&mut s, f)).collect();
    assert!(before[2]["opacity"].as_f64().unwrap() < 100.0 && before[2]["opacity"].as_f64().unwrap() > 0.0, "{before:?}");
    run(&mut s, "timeline.goto", json!({"frame": 2}));
    run(&mut s, "timeline.insert_keyframe", json!({}));
    let after: Vec<Value> = (0..6).map(|f| shown(&mut s, f)).collect();
    for (f, (x, y)) in before.iter().zip(&after).enumerate() {
        let (ox, oy) = (x["opacity"].as_f64().unwrap(), y["opacity"].as_f64().unwrap());
        assert!((ox - oy).abs() < 0.02, "frame {f}: {ox} became {oy}");
    }
    // An empty frame has no keyframe to hold effects.
    run(&mut s, "timeline.goto", json!({"frame": 40}));
    assert!(s.execute("timeline.set_frame_effects", &json!({"blend": "add"})).is_err());
}

#[test]
fn the_filter_commands_reach_a_layers_and_a_keyframes_list() {
    let (mut s, [a, b, _]) = three();
    run(&mut s, "layer.select", json!({"layer": a.0}));
    run(&mut s, "layer.select", json!({"layer": b.0, "add": "toggle"}));
    run(&mut s, "layer.set_effects", json!({"filters": [BLUR(1.0), BLUR(2.0), BLUR(3.0)]}));
    let widths = |s: &Session, id: LayerId| -> Vec<(f32, bool)> { layer(s, id).effects.filters.iter().map(|f| (f.filter.param(anicraft_doc::FilterParam::BlurX).unwrap(), f.enabled)).collect() };
    run(&mut s, "filter.move", json!({"of": "layer", "from": 2, "to": 0}));
    run(&mut s, "filter.enable", json!({"of": "layer", "index": 1, "enabled": false}));
    for id in [a, b] {
        assert_eq!(widths(&s, id), [(3.0, true), (1.0, false), (2.0, true)], "both selected layers");
    }
    // The elements selected on the stage are left alone: `of` names the layers' own lists.
    assert!(s.timeline().layers.iter().flat_map(|l| l.keyframes.iter()).flat_map(|k| k.elements.iter()).all(|e| e.kind.filters().is_none_or(<[_]>::is_empty)));
    // Copy from the layer, paste onto the keyframe at the playhead.
    assert_eq!(run(&mut s, "filter.copy", json!({"of": "layer", "layer": a.0, "index": 0}))["copied"], 1);
    run(&mut s, "filter.paste", json!({"of": "frame", "layer": a.0}));
    assert_eq!(layer(&s, a).keyframes[0].effects.filters.len(), 1);
    assert!(layer(&s, b).keyframes[0].effects.filters.is_empty(), "only the named layer's keyframe");
    run(&mut s, "filter.remove", json!({"of": "layer", "layer": a.0}));
    assert!(layer(&s, a).effects.filters.is_empty() && !layer(&s, b).effects.filters.is_empty());
    // An index no list has is refused, as for the selection.
    assert!(s.execute("filter.remove", &json!({"of": "layer", "index": 9})).is_err());
    assert!(s.execute("filter.remove", &json!({"of": "stage"})).is_err());
}

#[test]
fn layer_properties_set_several_layers_as_one_step() {
    let (mut s, [a, b, c]) = three();
    run(&mut s, "layer.select", json!({"layer": a.0}));
    run(&mut s, "layer.select", json!({"layer": c.0, "add": "range"}));
    let steps = s.history().undo_len();
    let r = run(&mut s, "layer.set_properties", json!({"opacity": 40, "outline": true, "height": 200}));
    assert_eq!(r["layers"], json!([c.0, b.0, a.0]));
    assert_eq!(s.history().undo_len(), steps + 1);
    for id in [a, b, c] {
        let l = layer(&s, id);
        assert_eq!((l.outline, l.height()), (true, 2));
        assert!((l.opacity - 0.4).abs() < 1e-6);
    }
    // A name is one layer's.
    assert!(s.execute("layer.set_properties", &json!({"name": "All"})).is_err());
    assert_eq!(run(&mut s, "layer.set_properties", json!({"layer": b.0, "name": "Hero"}))["name"], "Hero");
    assert_ne!(layer(&s, a).name, "Hero");
}

/// A graphic of four frames placed on a ten-frame layer; the instance is selected.
fn placed_graphic() -> (Session, LayerId) {
    let mut s = Session::default();
    let lid = s.layer;
    run(&mut s, "draw.rect", json!({"x": 10, "y": 10, "w": 20, "h": 20, "fill": "#ff0000", "stroke": null, "object": true}));
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "modify.convert_to_symbol", json!({"name": "Mouth", "kind": "graphic"}));
    run(&mut s, "timeline.insert_frame", json!({"frame": 0, "count": 9}));
    (s, lid)
}

fn loop_at(s: &Session, lid: LayerId, key: usize) -> (LoopMode, u32) {
    match &layer(s, lid).keyframes[key].elements[0].kind {
        ElementKind::Symbol { loop_mode, first_frame, .. } => (*loop_mode, *first_frame),
        other => panic!("{other:?}"),
    }
}

#[test]
fn choosing_a_frame_with_a_keyframe_leaves_the_frames_before_as_they_were() {
    let (mut s, lid) = placed_graphic();
    run(&mut s, "timeline.goto", json!({"frame": 4}));
    let r = run(&mut s, "element.set_loop", json!({"loop": "single_frame", "first_frame": 2, "keyframe": true}));
    assert_eq!(r["keyframe"], true);
    assert_eq!(layer(&s, lid).keyframes.len(), 2, "one keyframe made, at the playhead");
    assert_eq!(layer(&s, lid).keyframes[1].start, 4);
    assert_eq!(loop_at(&s, lid, 0), (LoopMode::Loop, 0), "the frames before keep their looping");
    assert_eq!(loop_at(&s, lid, 1), (LoopMode::SingleFrame, 2));
    // On the keyframe itself nothing more is made, and without the option the keyframe at
    // the playhead is the one changed.
    assert_eq!(run(&mut s, "element.set_loop", json!({"first_frame": 3, "keyframe": true}))["keyframe"], false);
    run(&mut s, "timeline.goto", json!({"frame": 7}));
    assert_eq!(run(&mut s, "element.set_loop", json!({"first_frame": 1}))["keyframe"], false);
    assert_eq!((layer(&s, lid).keyframes.len(), loop_at(&s, lid, 1)), (2, (LoopMode::SingleFrame, 1)));
    // A command that fails leaves no keyframe behind.
    run(&mut s, "timeline.goto", json!({"frame": 8}));
    assert!(s.execute("element.set_loop", &json!({"loop": "sideways", "keyframe": true})).is_err());
    run(&mut s, "edit.deselect", json!({}));
    assert!(s.execute("element.set_loop", &json!({"first_frame": 1, "keyframe": true})).is_err());
    assert_eq!(layer(&s, lid).keyframes.len(), 2);
}

use super::*;
use crate::{Document, Easing, Element, ElementId, ElementKind, Keyframe, LayerId, Paint, Rgba, Shape, Tween, evaluate};
use anicraft_geom::{Affine, Path};
use std::sync::Arc;

const RED: Rgba = Rgba { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };

fn square(id: u64) -> Arc<Element> {
    Arc::new(Element { id: ElementId(id), name: String::new(), transform: Affine::IDENTITY, color: ColorEffect::default(), kind: ElementKind::Shape(Shape::filled(Path::rect(0.0, 0.0, 10.0, 10.0), Paint::Solid(RED))) })
}

/// Two layers, each one square on a keyframe of `frames` frames: layer 1 above layer 2.
fn two_layers(frames: u32) -> Document {
    let mut d = Document::default();
    let layer = |id: u64, el: u64| {
        let mut l = Layer::new(LayerId(id), "l");
        l.keyframes = vec![Arc::new(Keyframe { elements: vec![square(el)], ..Keyframe::new(0, frames) })];
        Arc::new(l)
    };
    d.timeline_mut(0).layers = vec![layer(1, 11), layer(2, 12)];
    d
}

fn top(d: &mut Document) -> &mut Layer {
    Arc::make_mut(&mut d.timeline_mut(0).layers[0])
}

fn blur(x: f32) -> FilterEntry {
    Filter::Blur { blur_x: x, blur_y: x, quality: 1 }.into()
}

fn tint() -> ColorEffect {
    ColorEffect::Tint { color: Rgba::new(0.0, 0.0, 1.0, 1.0), amount: 1.0 }
}

#[test]
fn a_layers_colour_effect_colours_its_own_items_and_needs_no_group() {
    let mut d = two_layers(1);
    top(&mut d).effects.color = tint();
    let dl = evaluate(&d, 0);
    assert!(dl.groups.is_empty(), "a colour effect alone is applied item by item");
    let colour = |layer: u64| dl.items.iter().find(|i| i.layer == LayerId(layer)).map(|i| i.color.apply(RED)).unwrap();
    assert_eq!(colour(1), Rgba::new(0.0, 0.0, 1.0, 1.0));
    assert_eq!(colour(2), RED, "the layer below keeps its colours");
}

#[test]
fn a_layers_blend_and_filters_are_one_group_around_its_items() {
    let mut d = two_layers(1);
    top(&mut d).effects = Effects { color: ColorEffect::Alpha(0.5), blend: BlendMode::Multiply, filters: vec![blur(4.0)] };
    top(&mut d).opacity = 0.5;
    let dl = evaluate(&d, 0);
    assert_eq!(dl.groups.len(), 1);
    let g = &dl.groups[0];
    assert_eq!((g.blend, g.filters.len()), (BlendMode::Multiply, 1));
    assert!((g.alpha - 0.25).abs() < 1e-6, "the layer's opacity times the effect's alpha: {}", g.alpha);
    for item in &dl.items {
        assert_eq!(item.group.is_some(), item.layer == LayerId(1));
        // The fade is the group's, once: the items inside stay opaque.
        assert_eq!(item.color.opacity(), 1.0);
    }
}

#[test]
fn a_keyframes_effects_hold_for_its_span_inside_the_layers() {
    let mut d = two_layers(4);
    {
        let l = top(&mut d);
        let mut second = Keyframe { elements: vec![square(11)], ..Keyframe::new(2, 2) };
        second.effects = Effects { color: ColorEffect::None, blend: BlendMode::Screen, filters: vec![blur(2.0)] };
        Arc::make_mut(&mut l.keyframes[0]).duration = 2;
        l.keyframes.push(Arc::new(second));
        l.effects = Effects { color: ColorEffect::None, blend: BlendMode::Multiply, filters: vec![blur(8.0)] };
    }
    let before = evaluate(&d, 1);
    assert_eq!((before.groups[0].blend, before.groups[0].filters.len()), (BlendMode::Multiply, 1), "outside the keyframe: the layer's alone");
    let inside = evaluate(&d, 2);
    let g = &inside.groups[0];
    assert_eq!(inside.groups.len(), 1, "the two levels make one group");
    assert_eq!(g.blend, BlendMode::Screen, "the keyframe's blend mode is the one used");
    let widths: Vec<f32> = g.filters.iter().map(|f| f.param(crate::FilterParam::BlurX).unwrap()).collect();
    assert_eq!(widths, [2.0, 8.0], "the keyframe's filters run first, then the layer's");
}

#[test]
fn a_classic_tween_carries_a_keyframes_effects_to_the_next() {
    let mut d = two_layers(10);
    {
        let l = top(&mut d);
        let k0 = Arc::make_mut(&mut l.keyframes[0]);
        k0.tween = Some(Tween { easing: Easing::Linear, ..Default::default() });
        k0.effects.filters = vec![blur(0.0)];
        let mut k1 = Keyframe { elements: vec![square(11)], ..Keyframe::new(10, 1) };
        k1.effects = Effects { color: ColorEffect::Alpha(0.0), blend: BlendMode::Normal, filters: vec![blur(20.0)] };
        l.keyframes.push(Arc::new(k1));
    }
    let look = |f: u32| d.timeline(0).layer_look(0, f);
    assert_eq!(look(0).alpha, 1.0);
    assert!((look(5).alpha - 0.5).abs() < 1e-5, "{}", look(5).alpha);
    assert_eq!(look(10).alpha, 0.0);
    let blur_at = |f: u32| look(f).filters[0].param(crate::FilterParam::BlurX).unwrap();
    assert!(blur_at(2) < blur_at(5) && blur_at(5) < blur_at(10), "the blur grows along the tween");
    // Without the tween the first keyframe's effects hold to its last frame.
    Arc::make_mut(&mut top(&mut d).keyframes[0]).tween = None;
    assert_eq!(d.timeline(0).layer_look(0, 9).alpha, 1.0);
}

#[test]
fn layers_that_draw_no_artwork_take_no_effects() {
    for kind in [LayerKind::Mask, LayerKind::Guide, LayerKind::Folder, LayerKind::Camera] {
        let mut d = two_layers(1);
        let l = top(&mut d);
        l.kind = kind;
        l.effects = Effects { color: tint(), blend: BlendMode::Multiply, filters: vec![blur(4.0)] };
        Arc::make_mut(&mut l.keyframes[0]).effects = l.effects.clone();
        let dl = evaluate(&d, 0);
        assert!(dl.groups.is_empty(), "{kind:?}");
        assert!(dl.items.iter().all(|i| i.color.is_identity()), "{kind:?}");
    }
}

#[test]
fn a_hostile_files_effects_are_bounded_and_in_range() {
    let mut d = two_layers(1);
    top(&mut d).effects = Effects { color: ColorEffect::Alpha(f32::NAN), blend: BlendMode::Normal, filters: vec![blur(f32::INFINITY); 500] };
    let look = d.timeline(0).layer_look(0, 0);
    assert_eq!(look.filters.len(), MAX_EFFECT_FILTERS);
    assert!(look.alpha.is_finite() && look.margin().is_finite());
    assert!(look.filters.iter().all(|f| f.param(crate::FilterParam::BlurX).is_some_and(|x| x <= crate::MAX_BLUR)));
}

#[test]
fn effects_are_left_out_of_a_file_until_set_and_come_back_when_they_are() {
    let mut d = two_layers(1);
    let plain = serde_json::to_string(&d).unwrap();
    assert!(!plain.contains("effects"), "a document without effects is written as before");
    top(&mut d).effects = Effects { color: tint(), blend: BlendMode::Add, filters: vec![blur(3.0)] };
    Arc::make_mut(&mut top(&mut d).keyframes[0]).effects.blend = BlendMode::Erase;
    let back: Document = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
    assert_eq!(back.timeline(0).layers[0].effects, d.timeline(0).layers[0].effects);
    assert_eq!(back.timeline(0).layers[0].keyframes[0].effects.blend, BlendMode::Erase);
    // A file from before effects opens with none.
    let old: Document = serde_json::from_str(&plain).unwrap();
    assert!(old.timeline(0).layers.iter().all(|l| l.effects.is_none() && l.keyframes.iter().all(|k| k.effects.is_none())));
}

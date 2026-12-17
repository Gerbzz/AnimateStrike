//! A symbol's layers on the timeline it is used on, and back (ADR 0140, #517): Break Apart
//! Symbol to Layers and Convert Layers to Symbol.
//!
//! Design notes (principal engineer / senior designer review):
//! * Break Apart (Ctrl+B) leaves one frame of a symbol's artwork on the instance's layer. This
//!   keeps the animation: every layer of the symbol, with its keyframes, tweens, masks and
//!   guides, lands above the instance's layer in a folder named after the symbol, starting on
//!   the frame the instance's keyframe starts on, placed as the instance placed it.
//! * The copy gets ids of its own (the symbol stays in the Library, and other instances of it
//!   are untouched), one per object across its keyframes, so tweens still pair up.
//! * What layers can't carry is said, not dropped in silence: an instance's filters and blend
//!   mode apply to the symbol as one picture.
//! * Convert Layers to Symbol moves the layers (their ids go with them) and leaves one layer
//!   holding an instance at the origin, so nothing on the stage moves. Break Apart Symbol to
//!   Layers undoes it.

use crate::cmds_timeline::layer_targets;
use crate::params::*;
use crate::{CommandSpec, EngineError, MAX_FRAME, Result, Session};
use anicraft_geom::Affine;
use anicraft_doc::{ColorEffect, Element, ElementId, ElementKind, Keyframe, Layer, LayerId, LayerKind, LibraryEntry, LibraryItem, LoopMode, Symbol, SymbolId, SymbolKind, Timeline};
use serde_json::{Value, json};
use std::sync::Arc;

pub fn specs() -> Vec<CommandSpec> {
    let c = |id, label, menu, shortcut, params, mutates, run| CommandSpec { id, label, menu, shortcut, params, mutates, run };
    vec![
        c(
            "modify.break_apart_to_layers",
            "Break Apart Symbol to Layers",
            "Modify",
            None,
            "{} → {folder, layers: [ids], frames, left_out: [..]}: the selected graphic or movie clip instance is replaced by its symbol's layers, with their keyframes and tweens, in a folder above its layer, from the frame its keyframe starts on, placed and coloured as the instance was. The symbol stays in the Library. `left_out` names what layers can't carry (the instance's filters, its blend mode, and the exact in-betweens of a motion tween when the instance is turned, flipped or stretched: its keys stay exact)",
            true,
            break_apart_to_layers as crate::RunFn,
        ),
        c(
            "modify.layers_to_symbol",
            "Convert Layers to Symbol",
            "Modify",
            None,
            "{layers?: [ids] | layer? (default: the layers selected in the layer list; a folder or mask goes with what is in it), name? (default: the next free “Symbol n”), kind?: graphic|movie_clip (default: graphic), folder?: Library folder id} → {symbol, instance, name, layer, layers (moved)}: the layers move into a new symbol, and one layer holding an instance of it takes their place, for as many frames as they had",
            true,
            layers_to_symbol,
        ),
    ]
}

/// Most layers a timeline holds.
const MAX_LAYERS: usize = 1000;

/// Break Apart Symbol to Layers.
fn break_apart_to_layers(s: &mut Session, _: &Value) -> Result<Value> {
    let picked = s.selection.on(s.layer);
    let [id] = picked.as_slice() else {
        return Err(EngineError::State("select one symbol instance to break apart into layers".into()));
    };
    let frame = s.frame;
    let tl = s.timeline();
    let at = tl.layers.iter().position(|l| l.id == s.layer).ok_or_else(|| EngineError::State("no layer is active".into()))?;
    let layer = tl.layers.get(at).ok_or_else(|| EngineError::State("no layer is active".into()))?;
    let k = layer.keyframe_at(frame).ok_or_else(|| EngineError::State(format!("frame {} is empty on this layer", frame + 1)))?;
    let inst = k.elements.iter().find(|e| e.id == *id).cloned().ok_or_else(|| EngineError::State("the selected object is not on this keyframe".into()))?;
    let ElementKind::Symbol { symbol, blend, filters, .. } = &inst.kind else {
        return Err(EngineError::State("the selection is not a symbol instance: Break Apart Symbol to Layers needs a graphic or a movie clip".into()));
    };
    let sym = s.doc.symbol(*symbol).cloned().ok_or_else(|| EngineError::State("the instance's symbol is no longer in the Library".into()))?;
    if sym.kind == SymbolKind::Button {
        return Err(EngineError::State("a button's frames are its states, not an animation: edit it, or use Break Apart".into()));
    }
    if k.motion.is_some() || k.tween.is_some() {
        return Err(EngineError::State("the instance is tweened on this keyframe: remove the tween first, or its layers would not move with it".into()));
    }
    if layer.kind != LayerKind::Normal || layer.parent.is_some_and(|p| tl.layer(p).is_some_and(|p| p.kind != LayerKind::Folder)) {
        return Err(EngineError::State(format!("'{}' is a mask, a guide or a layer under one: put the instance on an ordinary layer first, so its layers have somewhere to go", layer.name)));
    }
    if sym.timeline.layers.iter().any(|l| l.kind == LayerKind::Armature) {
        return Err(EngineError::State(format!("“{}” holds an armature, which can't be placed by an instance's transform yet: edit the symbol instead", sym.name)));
    }
    if sym.timeline.layers.iter().any(|l| l.rig_parent.is_some()) {
        return Err(EngineError::State(format!("“{}” has layers linked by layer parenting, which the copies can't keep: remove the links, or edit the symbol instead", sym.name)));
    }
    if tl.layers.len() + sym.timeline.layers.len() + 1 > MAX_LAYERS {
        return Err(EngineError::State(format!("too many layers (limit {MAX_LAYERS})")));
    }
    let start = k.start;
    if u64::from(sym.timeline.frame_count()) + u64::from(start) > u64::from(MAX_FRAME) + 1 {
        return Err(EngineError::State("the symbol's frames would run past the end of the timeline".into()));
    }
    let mut left_out: Vec<&str> = Vec::new();
    if !filters.is_empty() {
        left_out.push("filters");
    }
    if *blend != anicraft_doc::BlendMode::Normal {
        left_out.push("blend mode");
    }
    let (place, colour, parent) = (inst.transform, inst.color, layer.parent);
    // A motion tween keeps its curves. Scaled evenly and moved, they change by a factor and an
    // offset and every frame is exact; turned, flipped or stretched, they are keyed again
    // where the instance puts them, exact on their keys and close between them.
    let [a, b, c, d, tx, ty] = place.m;
    let even = b == 0.0 && c == 0.0 && a > 0.0 && (a - d).abs() <= 1e-6 * a;
    check_explicit_path_placement(&sym.timeline, even, a, anicraft_geom::Vec2::new(tx, ty))?;
    let mut rekeyed = false;
    // A copy with ids of its own, placed as the instance placed the symbol.
    let mut next = || s.doc.alloc_id();
    let copy = anicraft_doc::library::fresh_ids(&sym.timeline, &mut next);
    let folder = LayerId(s.doc.alloc_id());
    let mut made: Vec<Arc<Layer>> = Vec::with_capacity(copy.layers.len() + 1);
    let mut head = Layer::new(folder, sym.name.clone());
    head.kind = LayerKind::Folder;
    head.parent = parent;
    head.keyframes.clear();
    made.push(Arc::new(head));
    for l in copy.layers {
        let mut l = Arc::unwrap_or_clone(l);
        l.parent = l.parent.or(Some(folder));
        for k in &mut l.keyframes {
            let k = Arc::make_mut(k);
            k.start += start;
            let target = k.motion.as_ref().and_then(|m| m.target_index(&k.elements));
            for (i, e) in k.elements.iter_mut().enumerate() {
                let e = Arc::make_mut(e);
                if Some(i) == target
                    && let Some(m) = &mut k.motion
                    && !(even && m.place_scaled(a, anicraft_geom::Vec2::new(tx, ty)))
                {
                    rekeyed |= m.path.is_some() || m.tracks.iter().any(|t| t.property.is_transform());
                    m.place(e, &place);
                }
                e.transform = place.mul(&e.transform);
                e.color = colour.nested(&e.color);
            }
        }
        if start > 0 && !l.keyframes.is_empty() && l.kind != LayerKind::Folder {
            l.keyframes.insert(0, Arc::new(Keyframe::new(0, start)));
        }
        made.push(Arc::new(l));
    }
    if rekeyed {
        left_out.push("the exact in-between frames of motion tweens (the instance is turned, flipped or stretched; their keys are exact)");
    }
    let ids: Vec<u64> = made.iter().skip(1).map(|l| l.id.0).collect();
    let frames = sym.timeline.frame_count();
    let active = s.layer;
    let tl = crate::editing::edited_mut(&mut s.doc, s.scene, &s.editing)?;
    if let Some(k) = tl.layer_mut(active).and_then(|l| l.keyframe_index_at(frame).and_then(|i| l.keyframe_mut(i))) {
        k.elements.retain(|e| e.id != inst.id);
    }
    tl.layers.splice(at..at, made);
    for l in tl.layers.iter_mut() {
        Arc::make_mut(l).normalize();
    }
    tl.repair_masks();
    s.selection.clear();
    Ok(json!({"folder": folder.0, "layers": ids, "frames": frames, "from": start, "symbol": sym.id.0, "left_out": left_out}))
}

/// Explicit path timing is distance-based. Rekeying a transformed path does not
/// preserve that distance or the handedness of a turn. Refuse before allocating IDs.
fn check_explicit_path_placement(timeline: &anicraft_doc::Timeline, even: bool, scale: f32, delta: anicraft_geom::Vec2) -> Result<()> {
    for k in timeline.layers.iter().flat_map(|l| &l.keyframes) {
        if let Some(motion) = &k.motion
            && motion.has_extended_path_options()
            && motion.target_index(&k.elements).is_some()
            && !(even && motion.clone().place_scaled(scale, delta))
        {
            return Err(EngineError::State("this symbol has explicit motion path timing: Break Apart to Layers needs a move or uniform positive scale that keeps the path in range".into()));
        }
    }
    Ok(())
}

/// Convert Layers to Symbol.
fn layers_to_symbol(s: &mut Session, p: &Value) -> Result<Value> {
    let kind = opt_str(p, "kind")?.map(crate::cmds_library::kind_of).transpose()?.unwrap_or(SymbolKind::Graphic);
    if kind == SymbolKind::Button {
        return Err(EngineError::Param("param 'kind' must be graphic or movie_clip: a button's frames are its states".into()));
    }
    let folder = crate::cmds_library::opt_folder(s, p, "folder")?;
    let targets = layer_targets(s, p)?;
    let tl = s.timeline();
    // Each chosen layer with what is inside it, top to bottom.
    let mut moving: Vec<usize> = Vec::new();
    for id in &targets {
        let Some(i) = tl.layers.iter().position(|l| l.id == *id) else { continue };
        moving.extend(tl.group_range(i));
    }
    moving.sort_unstable();
    moving.dedup();
    let Some(&top) = moving.first() else {
        return Err(EngineError::State("select the layers to convert in the layer list".into()));
    };
    let layer_at = |i: &usize| tl.layers.get(*i);
    if let Some(l) = moving.iter().filter_map(layer_at).find(|l| l.kind == LayerKind::Camera) {
        return Err(EngineError::State(format!("'{}' is the camera, which views the whole scene: it can't go into a symbol", l.name)));
    }
    if !moving.iter().filter_map(layer_at).any(|l| l.kind != LayerKind::Folder) {
        return Err(EngineError::State("the folder is empty: there is nothing to make a symbol of".into()));
    }
    let gone: Vec<LayerId> = moving.iter().filter_map(layer_at).map(|l| l.id).collect();
    // A layer that is masked or guided by one staying behind would lose it inside the symbol.
    if let Some(l) = moving.iter().filter_map(layer_at).find(|l| l.parent.is_some_and(|p| !gone.contains(&p) && tl.layer(p).is_some_and(|p| p.kind != LayerKind::Folder))) {
        return Err(EngineError::State(format!("'{}' is masked or guided by a layer that isn't selected: select that layer too", l.name)));
    }
    let frames = moving.iter().filter_map(layer_at).map(|l| l.end_frame()).max().unwrap_or(1).max(1);
    let outside = tl.layers.get(top).and_then(|l| l.parent).filter(|p| !gone.contains(p));
    let name: String = match opt_str(p, "name")? {
        Some(n) => s.doc.unique_name(folder, n),
        None => s.doc.numbered_name(folder, "Symbol", s.doc.library.len() + 1),
    };
    let (sym_id, new_layer, inst_id) = (SymbolId(s.doc.alloc_id()), LayerId(s.doc.alloc_id()), ElementId(s.doc.alloc_id()));
    let tl = crate::editing::edited_mut(&mut s.doc, s.scene, &s.editing)?;
    let mut inner: Vec<Arc<Layer>> = Vec::with_capacity(moving.len());
    let mut i = 0;
    tl.layers.retain(|l| {
        let take = moving.binary_search(&i).is_ok();
        i += 1;
        if take {
            inner.push(l.clone());
        }
        !take
    });
    // Inside the symbol the layers are at the top level unless their folder or mask came too.
    for l in inner.iter_mut() {
        if l.parent.is_some_and(|p| !gone.contains(&p)) {
            Arc::make_mut(l).parent = None;
        }
    }
    let mut holder = Layer::new(new_layer, name.clone());
    holder.parent = outside;
    let mut k = Keyframe::new(0, frames);
    k.elements = vec![Arc::new(Element {
        id: inst_id,
        name: String::new(),
        transform: Affine::IDENTITY,
        color: ColorEffect::default(),
        kind: ElementKind::Symbol { symbol: sym_id, loop_mode: LoopMode::Loop, first_frame: 0, blend: anicraft_doc::BlendMode::Normal, filters: Vec::new(), events: Vec::new(), pivot: None },
    })];
    holder.keyframes = vec![Arc::new(k)];
    tl.layers.insert(top.min(tl.layers.len()), Arc::new(holder));
    tl.repair_masks();
    let mut timeline = Timeline { layers: inner };
    timeline.repair_masks();
    let moved = timeline.layers.len();
    s.doc.library.push(Arc::new(Symbol { id: sym_id, name: name.clone(), kind, linkage: None, scale_grid_kept: None, scale_grid: None, timeline }));
    if folder.is_some() {
        s.doc.place_entry(LibraryEntry::Item(LibraryItem::Symbol(sym_id)), folder);
    }
    s.layer = new_layer;
    s.layer_sel.clear();
    s.select_only([inst_id]);
    Ok(json!({"symbol": sym_id.0, "instance": inst_id.0, "name": name, "layer": new_layer.0, "layers": moved, "frames": frames}))
}

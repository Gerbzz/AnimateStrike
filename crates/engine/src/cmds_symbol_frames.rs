//! A symbol's frames, a page at a time (`library.symbol_frames`): what the Frame Picker panel
//! lists for a graphic instance (P-026), and what a script needs to choose an instance's first
//! frame by its label. The choice itself is `element.set_loop`.
//!
//! A symbol's timeline may be as long as a movie ([`crate::MAX_FRAME`]), so the list is never
//! whole: a page of at most [`MAX_PAGE`] frames from `from`, with where the next page starts.
//! Whether a frame starts a keyframe, and its label, are looked up per layer by binary search,
//! and the page shrinks on a timeline with very many layers ([`LOOKUPS`]), so one call's work is
//! bounded whatever the document holds.

use crate::params::*;
use crate::{CommandSpec, EngineError, Result, Session};
use anicraft_doc::{ElementKind, LayerKind, LoopMode, SymbolId, Timeline};
use serde_json::{Value, json};

/// Most frames one call lists.
pub const MAX_PAGE: u32 = 1000;
/// Frames listed when `limit` isn't given.
const DEFAULT_PAGE: u32 = 200;
/// Most layer lookups one call makes (a page times the timeline's layers).
const LOOKUPS: usize = 2_000_000;

pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: "library.symbol_frames",
        label: "List Symbol Frames",
        menu: "",
        shortcut: None,
        params: "{symbol? (default: the selected instance's), from?: first frame to list (0-based, default 0), limit? (default 200, at most 1000; fewer on a timeline with very many layers), keyframes?: true (only frames where a keyframe starts)} → {symbol, name, kind, frames: the timeline's length, list: [{frame, key: whether a keyframe starts there, label?}], next: where the next page starts (null at the end), instance: {id, loop: loop|play_once|single_frame, first_frame, shown: the frame it shows at the playhead} for the selected instance of it (null without one)}. Choose a frame with element.set_loop {first_frame}",
        mutates: false,
        run: frames,
    }]
}

/// The layers whose keyframes count: every layer that holds frames.
fn framed(tl: &Timeline) -> impl Iterator<Item = &anicraft_doc::Layer> {
    tl.layers.iter().map(|l| &**l).filter(|l| !matches!(l.kind, LayerKind::Folder | LayerKind::Camera))
}

/// Whether a keyframe starts at `f` on some layer, and the first label one of them has.
fn key_at(tl: &Timeline, f: u32) -> (bool, Option<&str>) {
    let mut key = false;
    for l in framed(tl) {
        let i = l.keyframes.partition_point(|k| k.start < f);
        if let Some(k) = l.keyframes.get(i).filter(|k| k.start == f) {
            key = true;
            if !k.label.is_empty() {
                return (true, Some(k.label.as_str()));
            }
        }
    }
    (key, None)
}

/// The first frame at or after `from` where a keyframe starts on some layer.
fn next_key(tl: &Timeline, from: u32) -> Option<u32> {
    framed(tl).filter_map(|l| l.keyframes.get(l.keyframes.partition_point(|k| k.start < from)).map(|k| k.start)).min()
}

pub(crate) fn loop_key(m: LoopMode) -> &'static str {
    match m {
        LoopMode::Loop => "loop",
        LoopMode::PlayOnce => "play_once",
        LoopMode::SingleFrame => "single_frame",
    }
}

fn frames(s: &mut Session, p: &Value) -> Result<Value> {
    // The selected instance (the first one), and with no `symbol` its symbol.
    let selected = s.selected_elements().into_iter().find_map(|(layer, e)| match &e.kind {
        ElementKind::Symbol { symbol, loop_mode, first_frame, .. } => Some((layer, e.id, *symbol, *loop_mode, *first_frame)),
        _ => None,
    });
    let id = match (opt_u64(p, "symbol")?, &selected) {
        (Some(id), _) => SymbolId(id),
        (None, Some(sel)) => sel.2,
        (None, None) => return Err(EngineError::State("select a symbol instance, or name a 'symbol'".into())),
    };
    let sym = s.doc.symbol(id).ok_or_else(|| EngineError::State(format!("no symbol with id {}", id.0)))?;
    let tl = &sym.timeline;
    let total = tl.frame_count();
    let from = opt_u32(p, "from")?.unwrap_or(0);
    let only_keys = opt_bool(p, "keyframes")?.unwrap_or(false);
    let layers = framed(tl).count().max(1);
    let limit = opt_u32(p, "limit")?.unwrap_or(DEFAULT_PAGE).clamp(1, MAX_PAGE).min(u32::try_from(LOOKUPS / layers).unwrap_or(MAX_PAGE).max(1));
    let mut list = Vec::new();
    let mut at = from;
    let mut next = None;
    while at < total {
        let f = if only_keys {
            match next_key(tl, at).filter(|f| *f < total) {
                Some(f) => f,
                None => break,
            }
        } else {
            at
        };
        if list.len() as u32 >= limit {
            next = Some(f);
            break;
        }
        let (key, label) = key_at(tl, f);
        let mut row = json!({"frame": f, "key": key});
        if let Some(l) = label {
            row["label"] = json!(l);
        }
        list.push(row);
        at = f.saturating_add(1);
    }
    // What the selected instance of this symbol shows at the playhead.
    let instance = selected.filter(|sel| sel.2 == id).map(|(layer, el, _, mode, first)| {
        let start = s.timeline().layer(layer).and_then(|l| l.keyframe_at(s.frame)).map_or(s.frame, |k| k.start);
        let shown = mode.local_frame(s.frame.saturating_sub(start), first, total);
        json!({"id": el.0, "loop": loop_key(mode), "first_frame": first, "shown": shown})
    });
    Ok(json!({"symbol": id.0, "name": sym.name, "kind": crate::cmds_library::kind_key(sym.kind), "frames": total, "list": list, "next": next, "instance": instance}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use anicraft_doc::{Keyframe, Layer, LayerId, Symbol, SymbolKind, sample};
    use std::sync::Arc;

    /// A graphic of `frames` frames: a keyframe every `step` frames on one layer, each labelled
    /// by its frame, and a second layer with one long keyframe.
    fn session(frames: u32, step: u32) -> (Session, u64) {
        let mut s = Session::new(sample::demo());
        let id = s.doc.alloc_id();
        let mut keyed = Layer::new(LayerId(s.doc.alloc_id()), "mouths");
        keyed.keyframes = (0..frames).step_by(step as usize).map(|f| Arc::new(Keyframe { label: format!("m{f}"), ..Keyframe::new(f, step.min(frames - f)) })).collect();
        let mut held = Layer::new(LayerId(s.doc.alloc_id()), "head");
        held.keyframes = vec![Arc::new(Keyframe::new(0, frames))];
        let tl = Timeline { layers: vec![Arc::new(keyed), Arc::new(held)] };
        s.doc.library.push(Arc::new(Symbol { id: SymbolId(id), name: "Mouth".into(), kind: SymbolKind::Graphic, timeline: tl, scale_grid: None, scale_grid_kept: None, linkage: None }));
        (s, id)
    }

    fn list(s: &mut Session, p: Value) -> Value {
        s.execute("library.symbol_frames", &p).unwrap()
    }

    #[test]
    fn a_long_symbol_is_listed_a_page_at_a_time_and_the_pages_join() {
        let (mut s, id) = session(5000, 7);
        let mut seen = Vec::new();
        let mut from = Some(0);
        let mut calls = 0;
        while let Some(f) = from {
            let v = list(&mut s, json!({"symbol": id, "from": f, "limit": 100_000}));
            let page = v["list"].as_array().unwrap();
            assert!(page.len() <= MAX_PAGE as usize, "a page is bounded whatever is asked");
            seen.extend(page.iter().map(|r| r["frame"].as_u64().unwrap()));
            from = v["next"].as_u64().map(|n| n as u32);
            calls += 1;
            assert!(calls < 20);
        }
        assert_eq!(seen, (0..5000).collect::<Vec<u64>>(), "every frame once, in order");
    }

    #[test]
    fn keyframes_only_lists_where_keyframes_start_with_their_labels() {
        let (mut s, id) = session(50, 7);
        let v = list(&mut s, json!({"symbol": id, "keyframes": true, "limit": 5}));
        let frames: Vec<u64> = v["list"].as_array().unwrap().iter().map(|r| r["frame"].as_u64().unwrap()).collect();
        assert_eq!(frames, [0, 7, 14, 21, 28]);
        assert_eq!(v["next"], 35, "the next page starts on the next keyframe");
        assert_eq!(v["list"][2]["label"], "m14");
        // Every frame: the ones between keyframes say so and carry no label.
        let all = list(&mut s, json!({"symbol": id, "from": 6, "limit": 3}));
        assert_eq!(all["list"], json!([{"frame": 6, "key": false}, {"frame": 7, "key": true, "label": "m7"}, {"frame": 8, "key": false}]));
        // Past the end there is nothing, and no next page.
        let past = list(&mut s, json!({"symbol": id, "from": 50}));
        assert_eq!((past["list"].as_array().unwrap().len(), &past["next"]), (0, &Value::Null));
    }
}

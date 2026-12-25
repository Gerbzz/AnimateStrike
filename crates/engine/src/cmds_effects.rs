//! Effects on a layer and on a keyframe (ADR 0141): a colour effect, a blend mode and filters
//! for everything a layer draws, on every frame (`layer.set_effects`) or over the span of the
//! keyframe at a frame (`timeline.set_frame_effects`), and what a layer has (`layer.effects`).
//!
//! Both take the values an instance's commands take (`element.set_color_effect`,
//! `element.set_blend`, `element.set_filters`), and act on every layer selected in the layer
//! list (ADR 0131) as one undo step. The filter list's own commands (`filter.move`,
//! `filter.enable`, `filter.remove`, `filter.copy`, `filter.paste`, `filter.preset_apply`) reach
//! these lists with `of: layer | frame` ([`Scope`]).
//!
//! Behaviour learned from Adobe's public help pages on layer effects; nothing was copied.

use crate::cmds_draw::EffectEdit;
use crate::params::*;
use crate::{CommandSpec, EngineError, Result, Session};
use anicraft_doc::{BlendMode, Effects, FilterEntry, LayerId, takes_effects};
use serde_json::{Value, json};

pub fn specs() -> Vec<CommandSpec> {
    let c = |id, label, params, mutates, run| CommandSpec { id, label, menu: "", shortcut: None, params, mutates, run };
    vec![
        c(
            "layer.set_effects",
            "Layer Effects",
            "{layer? | layers?: [ids] (default: every layer selected in the layer list), the colour effect as element.set_color_effect takes it (style?, alpha?, brightness?, tint?, tint_amount?, red_multiplier? … alpha_offset?), blend?: normal|layer|darken|multiply|lighten|screen|overlay|hardlight|add|subtract|difference|invert|alpha|erase, filters?: [..] (as element.set_filters takes them; [] removes them), clear?: true (no effects, before anything else given is set)} a colour effect, a blend mode and filters for everything the layer draws, on every frame, in the movie and every export (ADR 0141). Values not given are kept. Only layers that draw artwork take effects: folders, the camera, mask and guide layers are skipped → {layers: [changed], skipped: [ids], effects: the first one's}",
            true,
            (|s, p| set(s, p, Scope::Layer)) as crate::RunFn,
        ),
        c(
            "timeline.set_frame_effects",
            "Frame Effects",
            "{layer? | layers?: [ids] (default: every layer selected in the layer list), frame? (default: the playhead), and the values layer.set_effects takes} the same three for the span of the keyframe at the frame, inside the layer's own (ADR 0141): a classic or shape tween carries the colour effect and the filters to the next keyframe's. Layers with no keyframe there are skipped → {layers, skipped, frame: the keyframe's first frame, effects}",
            true,
            |s, p| set(s, p, Scope::Frame),
        ),
        c(
            "layer.effects",
            "Get Layer Effects",
            "{layer?, frame? (default: the playhead)} → {layer, takes: whether a layer of this type takes effects, effects: {color, blend, filters} (the layer's), keyframe: the first frame of the keyframe at the frame (null on an empty frame), frame_effects: that keyframe's (as authored), shown: {opacity (percent, with the layer's opacity), blend, filters: how many draw} at the frame}",
            false,
            get,
        ),
    ]
}

/// Whose effects a command edits: the layer's own, or those of the keyframe at a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    Layer,
    Frame,
}

impl Scope {
    /// The `of` param of the filter commands: `None` for the selection (the default).
    pub(crate) fn of(p: &Value) -> Result<Option<Scope>> {
        match opt_str(p, "of")? {
            None | Some("selection") => Ok(None),
            Some("layer") => Ok(Some(Scope::Layer)),
            Some("frame") => Ok(Some(Scope::Frame)),
            Some(other) => Err(EngineError::Param(format!("'of' is selection, layer or frame, not '{}'", other.chars().take(32).collect::<String>()))),
        }
    }
}

/// Effects as commands report them.
pub(crate) fn effects_json(fx: &Effects) -> Value {
    json!({"color": crate::color_effect_json(&fx.color), "blend": fx.blend.key(), "filters": fx.filters})
}

fn frame_param(s: &Session, p: &Value) -> Result<u32> {
    let frame = opt_u32(p, "frame")?.unwrap_or(s.frame);
    if frame > crate::MAX_FRAME {
        return Err(EngineError::Param(format!("param 'frame' must be at most {}", crate::MAX_FRAME)));
    }
    Ok(frame)
}

/// What an edit of several layers' effects did.
pub(crate) struct Edited {
    /// The layers whose effects changed, top to bottom.
    pub layers: Vec<LayerId>,
    /// The layers left alone: not a type that takes effects, or (for a keyframe's) empty there.
    pub skipped: Vec<LayerId>,
    /// The effects of the first layer looked at, after the edit.
    pub first: Option<Effects>,
    /// The first frame of the first keyframe edited ([`Scope::Frame`]).
    pub key: Option<u32>,
}

/// Runs `edit` on the effects of each target layer (`layer`, `layers`, else those selected in
/// the layer list): the layer's own, or its keyframe's at `frame`. `edit` says whether it
/// changed them. Fails when no target takes effects.
pub(crate) fn edit_each(s: &mut Session, p: &Value, scope: Scope, mut edit: impl FnMut(&mut Effects) -> Result<bool>) -> Result<Edited> {
    let targets = crate::cmds_timeline::layer_targets(s, p)?;
    let frame = frame_param(s, p)?;
    let mut out = Edited { layers: Vec::new(), skipped: Vec::new(), first: None, key: None };
    let mut empty = false;
    for id in targets {
        // Read first, so a layer nothing changes on stays shared with the undo history.
        let now = s.timeline().layer(id).filter(|l| takes_effects(l.kind)).and_then(|l| match scope {
            Scope::Layer => Some((None, l.effects.clone())),
            Scope::Frame => {
                let k = l.keyframe_at(frame);
                empty |= k.is_none();
                k.map(|k| (Some(k.start), k.effects.clone()))
            }
        });
        let Some((key, mut fx)) = now else {
            out.skipped.push(id);
            continue;
        };
        let changed = edit(&mut fx)?;
        if changed {
            let fx = fx.sanitized();
            let layer = s.layer_mut(Some(id))?;
            match key {
                None => layer.effects = fx.clone(),
                Some(start) => {
                    if let Some(k) = layer.keyframe_starting_at(start).and_then(|i| layer.keyframe_mut(i)) {
                        k.effects = fx.clone();
                    }
                }
            }
            out.layers.push(id);
            out.key = out.key.or(key);
            out.first.get_or_insert(fx);
        } else {
            out.first.get_or_insert(fx);
        }
    }
    if out.first.is_none() {
        return Err(EngineError::State(if empty {
            format!("frame {} is empty on the layer: a keyframe's effects need a keyframe there", frame + 1)
        } else {
            "effects apply to layers that draw artwork: a folder, the camera, a mask or a guide layer takes none".into()
        }));
    }
    Ok(out)
}

/// Runs `edit` on each target's filter list ([`edit_each`]); how many lists changed. Fails
/// with `nothing` when none did.
pub(crate) fn edit_filters(s: &mut Session, p: &Value, scope: Scope, nothing: &str, mut edit: impl FnMut(&mut Vec<FilterEntry>) -> bool) -> Result<usize> {
    let done = edit_each(s, p, scope, |fx| Ok(edit(&mut fx.filters)))?;
    if done.layers.is_empty() {
        return Err(EngineError::State(nothing.replace("the selection", if scope == Scope::Layer { "the layer" } else { "the keyframe" })));
    }
    Ok(done.layers.len())
}

/// The filter list of the first target layer, or of its keyframe at the frame.
pub(crate) fn filters_of(s: &mut Session, p: &Value, scope: Scope) -> Result<Vec<FilterEntry>> {
    Ok(edit_each(s, p, scope, |_| Ok(false))?.first.map(|fx| fx.filters).unwrap_or_default())
}

fn blend_param(p: &Value) -> Result<Option<BlendMode>> {
    opt_str(p, "blend")?
        .map(|key| {
            BlendMode::from_key(key).ok_or_else(|| {
                let all: Vec<&str> = BlendMode::ALL.iter().map(|m| m.key()).collect();
                EngineError::Param(format!("unknown blend mode '{}' ({})", key.chars().take(32).collect::<String>(), all.join(", ")))
            })
        })
        .transpose()
}

fn set(s: &mut Session, p: &Value, scope: Scope) -> Result<Value> {
    // Every param is read (and checked) before anything changes.
    let color = EffectEdit::parse(p)?;
    let blend = blend_param(p)?;
    let filters = match p.get("filters") {
        None | Some(Value::Null) => None,
        list => Some(crate::cmds_filter::parse_list(list)?),
    };
    let clear = opt_bool(p, "clear")?.unwrap_or(false);
    if color.is_none() && blend.is_none() && filters.is_none() && !clear {
        return Err(EngineError::Param("give a colour effect style or value, 'blend', 'filters' or 'clear'".into()));
    }
    let done = edit_each(s, p, scope, |fx| {
        let was = fx.clone();
        if clear {
            *fx = Effects::default();
        }
        if let Some(e) = &color {
            fx.color = e.apply(&fx.color);
        }
        if let Some(b) = blend {
            fx.blend = b;
        }
        if let Some(f) = &filters {
            fx.filters.clone_from(f);
        }
        Ok(*fx != was)
    })?;
    let ids = |v: &[LayerId]| v.iter().map(|l| l.0).collect::<Vec<_>>();
    let mut out = json!({"layers": ids(&done.layers), "skipped": ids(&done.skipped), "effects": done.first.as_ref().map(effects_json)});
    if scope == Scope::Frame {
        out["frame"] = json!(done.key);
    }
    Ok(out)
}

fn get(s: &mut Session, p: &Value) -> Result<Value> {
    let id = opt_u64(p, "layer")?.map_or(s.layer, LayerId);
    let frame = frame_param(s, p)?;
    let tl = s.timeline();
    let (index, l) = tl.layers.iter().enumerate().find(|(_, l)| l.id == id).ok_or_else(|| EngineError::State(format!("no layer with id {}", id.0)))?;
    let key = l.keyframe_at(frame);
    let look = tl.layer_look(index, frame);
    Ok(json!({
        "layer": id.0,
        "takes": takes_effects(l.kind),
        "effects": effects_json(&l.effects),
        "keyframe": key.map(|k| k.start),
        "frame_effects": key.map(|k| effects_json(&k.effects)),
        "shown": {"opacity": (f64::from(look.alpha) * 10_000.0).round() / 100.0, "blend": look.blend.key(), "filters": look.filters.len()},
    }))
}

#[cfg(test)]
#[path = "effects_tests.rs"]
mod tests;

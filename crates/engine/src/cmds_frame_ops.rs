//! Timeline commands that rearrange what keyframes hold (ADR 0140): Reverse Frames, Convert to
//! Frame-by-Frame Animation and Distribute to Keyframes.
//!
//! Design notes (principal engineer / senior designer review):
//! * Reverse Frames mirrors the frames chosen in time: after it, the range's first frame shows
//!   what its last frame showed, and so on, frame for frame. It is not the reference app's
//!   result, which carries each keyframe's whole span along and so moves a long last hold to
//!   the front (#527). Frames after the range that only held its last keyframe go on holding
//!   whatever is last now, and a tween out of the range's last keyframe still runs, from the
//!   artwork that is there now.
//! * A tween is a way from one keyframe to the next, so mirrored it is the same way taken back:
//!   the two keyframes change places and the ease is played backwards. A range that cuts a
//!   tween part-way grows to the keyframes at its ends, since half a tween has no keyframes to
//!   swap. A motion tween is mirrored inside its own span (`MotionTween::reversed`).
//! * A keyframe moves whole: its label, sound and frame script go with its artwork, as when
//!   keyframes are dragged.
//! * Convert to Frame-by-Frame reads every frame before it writes any, through the same
//!   evaluation the stage draws, so eased and guided tweens come out as they looked.
//! * Distribute to Keyframes never drops a later keyframe: it uses the frames its keyframe
//!   already spans and inserts only the ones that are missing.

use crate::cmds_timeline::{count_param, shift_after, target, target_layers};
use crate::params::*;
use crate::{CommandSpec, EngineError, MAX_FRAME, Result, Session};
use anicraft_doc::{Element, Keyframe, Layer, LayerId, LayerKind, ShapeHint, Tween};
use serde_json::{Value, json};
use std::sync::Arc;

pub fn specs() -> Vec<CommandSpec> {
    let c = |id, label, menu, shortcut, params, mutates, run| CommandSpec { id, label, menu, shortcut, params, mutates, run };
    vec![
        c(
            "timeline.reverse_frames",
            "Reverse Frames",
            "Modify/Timeline",
            None,
            "{layer? | layers?: [..], frame?, count?} (default: each layer whole) → {reversed (keyframes), from, to}: the frames play backwards, frame for frame; tweens run the other way with their eases played backwards, ordinary motion tweens inside their own spans. A range that cuts a tween part-way grows to that tween's keyframes; frames after the range that held its last keyframe hold what is last now. A range that affects a motion tween with explicit path timing or exact affine path evaluation is refused",
            true,
            reverse_frames as crate::RunFn,
        ),
        c(
            "timeline.convert_to_frame_by_frame",
            "Convert to Frame-by-Frame Animation",
            "Modify/Timeline",
            None,
            "{layer? | layers?: [..], frame?, count?, every?: 1–100 (a keyframe on every frame, every 2nd, every 3rd …; default 1)} → {spans, keyframes}: each classic, shape or motion tween (and each tweened armature pose) on the frames becomes keyframes holding what its frames showed; a tween the range touches is converted whole",
            true,
            convert_to_frame_by_frame,
        ),
        c(
            "modify.distribute_to_keyframes",
            "Distribute to Keyframes",
            "Modify/Timeline",
            None,
            "{} → {keyframes: [first frames], inserted}: each selected object at the playhead gets a keyframe of its own, one frame after another from the keyframe they were on, bottom object first. What isn't selected stays on the first. The keyframe's own frames are used; frames are inserted (later keyframes move right) only when it has fewer than there are objects",
            true,
            distribute_to_keyframes,
        ),
    ]
}

/// Most keyframes one conversion makes.
const MAX_CONVERTED: usize = 10_000;

/// The frames a range command covers on `layer`: `frame` and `count` when either is given,
/// else the whole layer. `None` when the layer has no frames there.
fn range_on(s: &Session, p: &Value, layer: &Layer) -> Result<Option<(u32, u32)>> {
    let end = layer.end_frame();
    let (from, to) = if p.get("frame").is_none() && p.get("count").is_none() {
        (0, end.saturating_sub(1))
    } else {
        let (_, frame) = target(s, p)?;
        (frame, frame.saturating_add(count_param(p)? - 1))
    };
    Ok((from < end).then(|| (from, to.min(end.saturating_sub(1)))))
}

/// Whether keyframe `i` of `layer` tweens to the next one (a classic or shape tween, or an
/// armature's pose tween): it has a tween and the next keyframe starts where it ends.
fn tweens_on(layer: &Layer, i: usize) -> bool {
    let (Some(k), Some(next)) = (layer.keyframes.get(i), layer.keyframes.get(i + 1)) else { return false };
    k.tween.is_some() && k.motion.is_none() && next.start == k.end()
}

/// A tween taken the other way: its eases played backwards.
fn tween_back(t: &Tween) -> Tween {
    Tween { easing: t.easing.reversed(), groups: t.groups.iter().map(|(g, e)| (*g, e.reversed())).collect(), ..t.clone() }
}

fn hints_back(h: &[ShapeHint]) -> Vec<ShapeHint> {
    h.iter().map(|h| ShapeHint { start: h.end, end: h.start }).collect()
}

/// A stretch of the old frames: keyframe `key` showing for `len` frames inside the range.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Run {
    /// Held still.
    Hold { key: usize, len: u32 },
    /// Tweening to the next keyframe, which is in the range too.
    Tween { key: usize, len: u32 },
    /// A motion tween's whole span.
    Motion { key: usize, len: u32 },
}

impl Run {
    fn key(self) -> usize {
        match self {
            Run::Hold { key, .. } | Run::Tween { key, .. } | Run::Motion { key, .. } => key,
        }
    }
}

/// Keyframe `src` as a still keyframe at `start` for `len` frames. Its label, sound and script
/// come along once (`carry`), with the first piece made of it.
fn still(src: &Keyframe, start: u32, len: u32, carry: &mut bool) -> Keyframe {
    let mut k = src.clone();
    (k.start, k.duration) = (start, len.max(1));
    (k.tween, k.motion) = (None, None);
    k.hints.clear();
    if !std::mem::take(carry) {
        k.label.clear();
        (k.sound, k.script) = (None, None);
    }
    k
}

struct ReverseRange {
    from: u32,
    to: u32,
    first: usize,
    last: usize,
}

/// The effective range after growing to whole tweens.
fn reverse_range(layer: &Layer, from: u32, to: u32) -> Option<ReverseRange> {
    let (mut from, mut to) = (from, to.min(layer.end_frame().checked_sub(1)?));
    if from > to {
        return None;
    }
    // A tween cut part-way has no keyframes to swap: the range grows to them.
    let first = layer.keyframe_index_at(from)?;
    let k = layer.keyframes.get(first)?;
    if k.start < from && (k.motion.is_some() || tweens_on(layer, first)) {
        from = k.start;
    }
    let last = layer.keyframe_index_at(to)?;
    let k = layer.keyframes.get(last)?;
    if k.motion.is_some() {
        to = k.end() - 1;
    } else if tweens_on(layer, last) && to > k.start {
        to = k.end();
    }
    let (first, last) = (layer.keyframe_index_at(from)?, layer.keyframe_index_at(to)?);
    Some(ReverseRange { from, to, first, last })
}

/// Reverses the preflighted range. Returns the number of keyframes reversed, or `None`
/// when there is nothing to reverse there.
fn reverse_layer(layer: &mut Layer, ReverseRange { from, to, first, last }: ReverseRange) -> Option<usize> {
    let runs: Vec<Run> = (first..=last)
        .filter_map(|i| {
            let k = layer.keyframes.get(i)?;
            let len = k.end().min(to + 1) - k.start.max(from);
            Some(if k.motion.is_some() {
                Run::Motion { key: i, len }
            } else if i < last && tweens_on(layer, i) {
                Run::Tween { key: i, len }
            } else {
                Run::Hold { key: i, len }
            })
        })
        .collect();
    if runs.len() < 2 && !matches!(runs.first(), Some(Run::Motion { .. })) {
        return None;
    }
    // What leaves the range at its end: frames of the last keyframe's span past it, and a
    // tween from that keyframe to one outside. Both stay where they are.
    let exit = layer.keyframes.get(last)?;
    let tail = exit.end() - (to + 1);
    let exit_tween = if exit.motion.is_none() { exit.tween.clone().map(|t| (t, exit.hints.clone())) } else { None };
    let mut out: Vec<Keyframe> = Vec::with_capacity(runs.len() + 2);
    let mut at = from;
    // The artwork a motion tween at the range's end comes to rest on.
    let mut rest: Option<Vec<Arc<Element>>> = None;
    for (j, run) in runs.iter().enumerate().rev() {
        let src = layer.keyframes.get(run.key())?;
        // A tween leads into this keyframe: mirrored, this keyframe's first frame (its last
        // now) starts that tween back.
        let lead = match j.checked_sub(1).and_then(|p| runs.get(p)) {
            Some(Run::Tween { key, len }) => layer.keyframes.get(*key).map(|k| (k, *len)),
            _ => None,
        };
        let mut carry = src.start >= from;
        let own = match *run {
            Run::Hold { len, .. } | Run::Motion { len, .. } => len,
            Run::Tween { .. } => 1,
        };
        let body = own - u32::from(lead.is_some());
        let state = src.elements.clone();
        if body > 0 {
            match (run, &src.motion) {
                (Run::Motion { len, .. }, Some(m)) => {
                    let mut k = (**src).clone();
                    (k.start, k.duration) = (at, body);
                    if let Some(i) = m.target_index(&k.elements)
                        && let Some(slot) = k.elements.get_mut(i)
                    {
                        let (shown, back) = m.reversed(slot, len - 1)?;
                        *slot = Arc::new(shown);
                        k.motion = Some(back);
                    }
                    carry = false;
                    out.push(k);
                }
                _ => out.push(still(src, at, body, &mut carry)),
            }
            at += body;
        }
        if let Some((before, len)) = lead {
            let mut k = still(src, at, len, &mut carry);
            k.tween = before.tween.as_ref().map(tween_back);
            k.hints = hints_back(&before.hints);
            out.push(k);
            at += len;
        }
        rest = (j == 0 && matches!(run, Run::Motion { .. })).then_some(state);
    }
    // The range's last frame goes on into what followed it.
    match (&rest, &exit_tween) {
        // A motion tween can't hold or tween on: a keyframe of its resting artwork does.
        (Some(state), _) if tail > 0 || exit_tween.is_some() => {
            let mut k = Keyframe::new(to + 1, tail.max(1));
            k.elements = state.clone();
            if let Some((t, h)) = exit_tween {
                // The tween out starts on the range's last frame, which the motion gives up.
                let z = out.last_mut()?;
                if z.duration > 1 {
                    z.duration -= 1;
                } else {
                    out.pop();
                }
                (k.start, k.duration) = (to, tail + 1);
                (k.tween, k.hints) = (Some(t), h);
            }
            out.push(k);
        }
        _ => {
            let z = out.last_mut()?;
            z.duration += tail;
            if let Some((t, h)) = exit_tween {
                (z.tween, z.hints) = (Some(t), h);
            }
        }
    }
    let n = runs.len();
    // A keyframe held into the range from before it keeps its frames before it.
    if let Some(k) = layer.keyframe_mut(first).filter(|k| k.start < from) {
        k.duration = from - k.start;
    }
    layer.keyframes.retain(|k| k.start < from || k.start > to);
    layer.keyframes.extend(out.into_iter().map(Arc::new));
    layer.keyframes.sort_by_key(|k| k.start);
    layer.normalize();
    Some(n)
}

/// Reverse Frames (#527).
fn reverse_frames(s: &mut Session, p: &Value) -> Result<Value> {
    let mut ranges = Vec::new();
    for id in target_layers(s, p)? {
        let Some(layer) = s.timeline().layer(id) else { continue };
        let Some(range) = range_on(s, p, layer)?.and_then(|(from, to)| reverse_range(layer, from, to)) else { continue };
        if layer.keyframes.iter().skip(range.first).take(range.last - range.first + 1)
            .any(|k| k.motion.as_ref().is_some_and(anicraft_doc::MotionTween::has_extended_path_options))
        {
            return Err(EngineError::State("Reverse Frames can't reverse a Motion Tween with explicit path timing or an exact affine path. Select frames that don't touch that tween, or use Convert to Frame-by-Frame Animation first.".into()));
        }
        ranges.push((id, range));
    }
    let (mut reversed, mut lo, mut hi) = (0, u32::MAX, 0);
    for (id, range) in ranges {
        let (from, to) = (range.from, range.to);
        if let Some(n) = reverse_layer(s.layer_mut(Some(id))?, range) {
            reversed += n;
            (lo, hi) = (lo.min(from), hi.max(to));
        }
    }
    if reversed == 0 {
        return Err(EngineError::State("there is nothing to reverse on these frames: choose frames that hold two or more keyframes, or a motion tween".into()));
    }
    Ok(json!({"reversed": reversed, "from": lo, "to": hi}))
}

/// Convert to Frame-by-Frame Animation: every tween on the frames becomes keyframes.
fn convert_to_frame_by_frame(s: &mut Session, p: &Value) -> Result<Value> {
    let every = opt_u32(p, "every")?.unwrap_or(1);
    if !(1..=100).contains(&every) {
        return Err(EngineError::Param("param 'every' must be between 1 and 100 (1: a keyframe on every frame)".into()));
    }
    let (mut spans, mut made) = (0usize, 0usize);
    for id in target_layers(s, p)? {
        let tl = s.timeline();
        let Some(layer) = tl.layer(id) else { continue };
        let Some((from, to)) = range_on(s, p, layer)? else { continue };
        // A classic tween on a guided layer follows its guide.
        let guide = layer.parent.and_then(|g| tl.layer(g)).filter(|g| g.kind == LayerKind::Guide);
        let mut keys: Vec<Arc<Keyframe>> = Vec::with_capacity(layer.keyframes.len());
        let mut changed = false;
        for (i, k) in layer.keyframes.iter().enumerate() {
            let moving = k.motion.as_ref().is_some_and(|m| !m.tracks.is_empty() || m.path.is_some()) || tweens_on(layer, i);
            if !moving || k.end() <= from || k.start > to {
                keys.push(k.clone());
                continue;
            }
            // Every frame is read before the layer changes.
            for f in (k.start..k.end()).step_by(every as usize) {
                made += 1;
                if made > MAX_CONVERTED {
                    return Err(EngineError::State(format!("that would make more than {MAX_CONVERTED} keyframes: convert fewer frames at once, or a keyframe every few frames ('every')")));
                }
                let walk = guide.and_then(|g| anicraft_doc::guide_walk(g, f));
                let mut n = if f == k.start { (**k).clone() } else { Keyframe::new(f, 1) };
                (n.start, n.duration) = (f, every.min(k.end() - f));
                (n.tween, n.motion) = (None, None);
                n.hints.clear();
                n.elements = anicraft_doc::evaluate_guided(layer, f, walk.as_ref()).map(|(_, e)| e.into_owned()).unwrap_or_default();
                n.pose = anicraft_doc::armature::pose_at(layer, f).unwrap_or_default();
                keys.push(Arc::new(n));
            }
            spans += 1;
            changed = true;
        }
        if changed {
            let layer = s.layer_mut(Some(id))?;
            layer.keyframes = keys;
            layer.normalize();
        }
    }
    if spans == 0 {
        return Err(EngineError::State("there is no tween on these frames to convert".into()));
    }
    Ok(json!({"spans": spans, "keyframes": made}))
}

/// Distribute to Keyframes: each selected object at the playhead to a keyframe of its own.
fn distribute_to_keyframes(s: &mut Session, _: &Value) -> Result<Value> {
    let frame = s.frame;
    let mut out: Vec<Value> = Vec::new();
    let mut first: Option<(LayerId, anicraft_doc::ElementId)> = None;
    for id in s.selected_layers() {
        let picked = s.selection.on(id);
        let Some(layer) = s.timeline().layer(id) else { continue };
        if !matches!(layer.kind, LayerKind::Normal | LayerKind::Mask | LayerKind::Guide) {
            return Err(EngineError::State(format!("'{}' is not a drawing layer: Distribute to Keyframes moves artwork on ordinary, mask and guide layers", layer.name)));
        }
        let Some(i) = layer.keyframe_index_at(frame) else { continue };
        let Some(k) = layer.keyframes.get(i) else { continue };
        let before = i.checked_sub(1).is_some_and(|b| tweens_on(layer, b));
        if k.tween.is_some() || k.motion.is_some() || before {
            return Err(EngineError::State(format!("'{}' is tweened at this frame: Distribute to Keyframes moves still artwork only. Remove the tween first", layer.name)));
        }
        let (moving, staying): (Vec<Arc<Element>>, Vec<Arc<Element>>) = k.elements.iter().cloned().partition(|e| picked.contains(&e.id));
        let n = u32::try_from(moving.len()).unwrap_or(u32::MAX);
        if n < 2 {
            continue;
        }
        let (start, duration) = (k.start, k.duration);
        // The keyframe's own frames first; only the missing ones are inserted.
        let extra = n.saturating_sub(duration);
        if u64::from(layer.end_frame()) + u64::from(extra) > u64::from(MAX_FRAME) + 1 {
            return Err(EngineError::State("the keyframes would run past the end of the timeline".into()));
        }
        let layer = s.layer_mut(Some(id))?;
        shift_after(layer, start + duration, i64::from(extra));
        let mut starts = Vec::with_capacity(moving.len());
        for (j, el) in moving.into_iter().enumerate() {
            let at = start + j as u32;
            let len = if j as u32 + 1 == n { duration.max(n) - (n - 1) } else { 1 };
            starts.push(at);
            if j == 0 {
                first = first.or(Some((id, el.id)));
                if let Some(k) = layer.keyframe_mut(i) {
                    k.duration = len;
                    k.elements = staying.iter().cloned().chain([el]).collect();
                }
            } else {
                let mut k = Keyframe::new(at, len);
                k.elements = vec![el];
                layer.keyframes.push(Arc::new(k));
            }
        }
        layer.keyframes.sort_by_key(|k| k.start);
        layer.normalize();
        out.push(json!({"layer": id.0, "keyframes": starts, "inserted": extra}));
    }
    let Some((layer, el)) = first else {
        return Err(EngineError::State("select two or more objects on a keyframe to give each a keyframe of its own".into()));
    };
    // The playhead stays on the first keyframe, with its object selected.
    s.selection.clear();
    s.selection.extend_on(layer, [el]);
    let (keyframes, inserted) = out.first().map(|v| (v["keyframes"].clone(), v["inserted"].clone())).unwrap_or_default();
    Ok(json!({"keyframes": keyframes, "inserted": inserted, "layers": out}))
}

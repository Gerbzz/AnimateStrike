//! Stagger selected Timeline cells using ordinary keys and exposure durations.

use crate::cmds_timeline::{count_param, insert_keyframe_at, shift_after, target, target_layers};
use crate::params::{opt_bool, opt_str};
use crate::{EngineError, MAX_FRAME, Result, Session};
use anicraft_doc::{ElementKind, Keyframe, Layer, SymbolKind, evaluate_layer_elements};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;

pub const MAX_INTERVAL: u32 = 100;

pub(super) const ID: &str = "timeline.stagger_frames";

/// Zero must bypass even the shared dispatch hooks that settle provisional edits.
pub(super) fn zero_result(id: &str, p: &Value) -> Option<Value> {
    (id == ID && p.get("interval").and_then(Value::as_i64) == Some(0)).then(|| json!({"changed": 0}))
}

pub(super) fn run(s: &mut Session, p: &Value) -> Result<Value> {
    if let Some(result) = zero_result(ID, p) {
        return Ok(result);
    }
    let interval =
        p.get("interval").and_then(Value::as_i64).ok_or_else(|| EngineError::Param("param 'interval' must be a whole number of frames".into()))?;
    if interval.unsigned_abs() > u64::from(MAX_INTERVAL) {
        return Err(EngineError::Param(format!("param 'interval' must be within ±{MAX_INTERVAL} frames")));
    }
    if s.editing_symbol().and_then(|id| s.doc.symbol(id)).is_some_and(|sym| sym.kind == SymbolKind::Button) {
        return Err(EngineError::State(
            "Stagger Frames is unavailable on a Button timeline. Open a scene or another symbol to stagger frames.".into(),
        ));
    }

    let (_, start) = target(s, p)?;
    let end = checked_end(start, count_param(p)?)?;
    let hold = opt_bool(p, "hold_first")?.unwrap_or(false);
    let overwrite = opt_bool(p, "overwrite")?.unwrap_or(false);
    let stretch_tweens = opt_bool(p, "stretch_tweens")?.unwrap_or(false);
    let padding = match opt_str(p, "padding")?.unwrap_or("none") {
        "none" => None,
        "empty" => Some(false),
        "held" => Some(true),
        _ => return Err(EngineError::Param("param 'padding' must be none, empty, or held".into())),
    };
    let chosen: HashSet<_> = target_layers(s, p)?.into_iter().collect();
    let mut rows: Vec<_> = s.timeline().layers.iter().filter(|layer| chosen.contains(&layer.id)).collect();
    if interval < 0 {
        rows.reverse();
    }

    let delay = |rank: usize| u32::try_from((rank as u64).saturating_mul(interval.unsigned_abs())).map_err(|_| too_long());
    // Determine the displaced material on every row before extending any tail.
    let mut displaced = Vec::new();
    for (rank, original) in rows.into_iter().enumerate() {
        // A keyless row has no trailing exposure to extend. Its rank still counts.
        if original.keyframes.is_empty() {
            continue;
        }
        let needs_displacement = rank != 0 && original.end_frame() > start;
        if !needs_displacement && padding.is_none() {
            continue;
        }
        let mut layer = (**original).clone();
        if needs_displacement {
            RowEdit { selection: start..end, delay: delay(rank)?, hold, overwrite, stretch_tweens }.apply(s, original, &mut layer)?;
        }
        displaced.push((original, layer));
    }

    let target_end = if padding.is_some() { checked_end(displaced.iter().map(|(_, layer)| layer.end_frame()).max().unwrap_or(0), 0)? } else { 0 };
    // Finish all fallible edits before installing any layers in the document.
    let mut edits = Vec::new();
    for (original, mut layer) in displaced {
        let begin = layer.end_frame();
        if let Some(held) = padding
            && begin < target_end
        {
            pad(&mut layer, begin, target_end, held);
        }
        if layer != **original {
            crate::cmds_camera::keys_fit(layer.kind, layer.keyframes.iter().map(AsRef::as_ref))?;
            edits.push(layer);
        }
    }

    let changed = edits.len();
    for layer in edits {
        let target = s.layer_mut(Some(layer.id))?;
        *target = layer;
    }
    Ok(json!({"changed": changed}))
}

/// A single row's displacement, shared by Commit and the virtualised Timeline.
pub struct RowEdit {
    pub selection: std::ops::Range<u32>,
    pub delay: u32,
    pub hold: bool,
    pub overwrite: bool,
    pub stretch_tweens: bool,
}

/// Classic and shape tweens need an adjacent destination. A motion tween
/// carries its own keys. An authored start is never an interior insertion.
pub fn stretchable_tween(layer: &Layer, frame: u32) -> Option<usize> {
    let i = layer.keyframe_index_at(frame)?;
    let key = layer.keyframes.get(i)?;
    let connected = key.tween.is_some() && layer.keyframes.get(i + 1).is_some_and(|next| next.start == key.end());
    (key.start < frame && (key.motion.is_some() || connected)).then_some(i)
}

impl RowEdit {
    fn apply(&self, s: &Session, original: &Layer, layer: &mut Layer) -> Result<()> {
        let (start, end) = (self.selection.start, self.selection.end);
        let (delay, hold, overwrite) = (self.delay, self.hold, self.overwrite);
        let effective_end = row_bound(original, end, overwrite);
        let destination_end = checked_end(effective_end, delay)?;
        if self.stretch_tweens && !overwrite
            && let Some(i) = stretchable_tween(layer, start)
            && let Some(key) = layer.keyframes.get(i)
        {
            let frames = checked_end(key.duration, delay)?;
            crate::cmds_retime::resize_span_at(layer, i, frames, true)?;
            return Ok(());
        }
        // Sample before splitting. The ordinary split has no Timeline to resolve a guide,
        // and both the held lead-in and the moved key must start at the displayed position.
        if original.keyframe_at(start).is_some_and(|k| k.start < start && k.tween.is_some())
            && let Some(guide) = original.parent.and_then(|id| s.timeline().layer(id)).filter(|g| g.kind == anicraft_doc::LayerKind::Guide)
            && let Some(walk) = anicraft_doc::guide_walk(guide, start)
            && let Some((_, elements)) = anicraft_doc::evaluate_guided(original, start, Some(&walk))
        {
            boundary(layer, start)?;
            if let Some(key) = layer.keyframe_starting_at(start).and_then(|i| layer.keyframe_mut(i)) {
                key.elements = elements.into_owned();
            }
        }
        if overwrite {
            replace(layer, start, end, start + delay, destination_end, hold, |id| {
                s.doc.symbol(id).is_some_and(|symbol| symbol.kind == SymbolKind::Graphic)
            })?;
        } else {
            insert(layer, start, delay, hold)?;
        }
        Ok(())
    }

    /// Project only the keys needed to draw this window. Keep both sides of each cut
    /// for tween sampling, overwrite inheritance and adjacency, and the tail for padding.
    /// The returned keys are for painting, never for installing in a document.
    pub fn preview(
        &self,
        s: &Session,
        original: &Layer,
        visible: std::ops::Range<u32>,
        padding: Option<(u32, bool)>,
    ) -> Result<Vec<Arc<Keyframe>>> {
        let keys = &original.keyframes;
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let mut layer = Layer::new(original.id, "");
        layer.kind = original.kind;
        layer.parent = original.parent;
        layer.armature.clone_from(&original.armature);
        layer.keyframes.clear();
        let mut include = |from: u32, to: u32| {
            let first = keys.partition_point(|k| k.end() <= from).saturating_sub(1);
            let end = (keys.partition_point(|k| k.start <= to) + 1).min(keys.len());
            if let Some(slice) = keys.get(first..end) {
                layer.keyframes.extend_from_slice(slice);
            }
        };
        include(visible.start, visible.end);
        include(visible.start.saturating_sub(self.delay), visible.end.saturating_sub(self.delay));
        for at in [self.selection.start, self.selection.end, self.selection.end.saturating_add(self.delay), original.end_frame()] {
            include(at, at);
        }
        layer.keyframes.sort_unstable_by_key(|k| k.start);
        layer.keyframes.dedup_by_key(|k| k.start);
        if self.delay != 0 && original.end_frame() > self.selection.start {
            self.apply(s, original, &mut layer)?;
        }
        let begin = layer.end_frame();
        if let Some((target, held)) = padding && begin < target {
            pad(&mut layer, begin, target, held);
        }
        Ok(layer.keyframes)
    }
}

/// The last frame boundary that must accommodate this row's delay.
pub fn row_bound(layer: &Layer, selection_end: u32, overwrite: bool) -> u32 {
    if overwrite { selection_end } else { layer.end_frame() }
}

/// Project the row's final exposure for the Timeline, without editing or splitting it.
pub fn displaced_end(layer: &Layer, start: u32, end: u32, delay: u32, overwrite: bool) -> u32 {
    if layer.end_frame() <= start {
        return layer.end_frame();
    }
    if !overwrite || delay == 0 {
        return layer.end_frame().saturating_add(delay);
    }
    let dest_end = end + delay;
    if layer.keyframes.last().is_some_and(|last| last.start >= dest_end) {
        return layer.end_frame();
    }

    // The moved tail can inherit an exposure that previously covered the landing end.
    let last_selected = layer.keyframes.partition_point(|key| key.start < end);
    if let Some(last) = last_selected.checked_sub(1).and_then(|i| layer.keyframes.get(i)).filter(|key| key.end() > start) {
        let moved_end = last.end().min(end) + delay;
        if moved_end == dest_end
            && let Some(cover) = layer.keyframe_at(dest_end)
        {
            return cover.end();
        }
        return moved_end;
    }
    start + delay // Only the lead-in exposure remains.
}

fn pad(layer: &mut Layer, start: u32, stop: u32, held: bool) {
    let sample = if held { start.checked_sub(1) } else { None };
    let extend = sample.and_then(|frame| layer.keyframe_index_at(frame)).filter(|&i| {
        let Some(key) = layer.keyframes.get(i) else { return false };
        let continues_motion = key.motion.as_ref().is_some_and(|motion| {
            motion.has_extended_path_options() || motion.tracks.iter().any(|track| track.keys.last().is_some_and(|point| point.frame >= key.duration))
        });
        !continues_motion
    });
    if let Some(key) = extend.and_then(|i| layer.keyframe_mut(i)) {
        key.duration = stop - key.start;
    } else {
        layer.keyframes.push(exposure(layer, start, stop - start, sample));
        layer.normalize();
    }
}

fn too_long() -> EngineError {
    EngineError::State("Stagger Frames would run past the timeline limit. Reduce the interval or select fewer layers.".into())
}

fn checked_end(at: u32, extra: u32) -> Result<u32> {
    at.checked_add(extra).filter(|end| *end <= MAX_FRAME + 1).ok_or_else(too_long)
}

/// Create a start only inside a covering exposure. The existing key split keeps native
/// Motion data on a new tail, or reports that the tail cannot be represented.
fn boundary(layer: &mut Layer, at: u32) -> Result<()> {
    if layer.keyframe_at(at).is_some_and(|key| key.start < at) {
        insert_keyframe_at(layer, at, true)?;
    }
    Ok(())
}

/// A blank or held exposure has its own duration and carries no authored events.
fn exposure(layer: &Layer, start: u32, duration: u32, sample: Option<u32>) -> Arc<Keyframe> {
    let mut key = Keyframe::new(start, duration);
    if let Some(frame) = sample.filter(|&frame| layer.keyframe_at(frame).is_some()) {
        key.elements = evaluate_layer_elements(layer, frame).map(|(_, els)| els.into_owned()).unwrap_or_default();
        key.pose = anicraft_doc::armature::pose_at(layer, frame).unwrap_or_default();
        key.effects = layer.effects_at(frame).map(std::borrow::Cow::into_owned).unwrap_or_default();
    }
    Arc::new(key)
}

/// An untweened, unmarked interior cut can use the original key for held time.
/// An authored key at the cut itself still needs to move.
fn reusable_interior(layer: &Layer, frame: u32, symbol_allowed: impl Fn(anicraft_doc::SymbolId) -> bool) -> Option<usize> {
    let i = layer.keyframe_index_at(frame)?;
    let key = layer.keyframes.get(i)?;
    (key.start < frame
        && key.tween.is_none()
        && key.motion.is_none()
        && key.hints.is_empty()
        && key.label.is_empty()
        && key.sound.is_none()
        && key.script.is_none()
        && key.pose.is_empty()
        && layer.armature.is_none()
        && !key.elements.is_empty()
        && key.elements.iter().all(|el| match el.kind {
            ElementKind::Shape(_) | ElementKind::Text(_) => true,
            ElementKind::Symbol { symbol, .. } => symbol_allowed(symbol),
            _ => false,
        }))
    .then_some(i)
}

fn insert(layer: &mut Layer, start: u32, delay: u32, hold: bool) -> Result<()> {
    checked_end(layer.end_frame(), delay)?;
    // An interior F5 extends the exposure, so nested symbol playback keeps its original start.
    if hold && let Some(key) = reusable_interior(layer, start, |_| true).and_then(|i| layer.keyframe_mut(i)) {
        key.duration += delay;
        shift_after(layer, start, i64::from(delay));
        return Ok(());
    }
    let inserted = exposure(layer, start, delay, hold.then_some(start));
    boundary(layer, start)?;
    shift_after(layer, start, i64::from(delay));
    layer.keyframes.push(inserted);
    layer.normalize();
    Ok(())
}

fn replace(
    layer: &mut Layer,
    start: u32,
    end: u32,
    dest: u32,
    dest_end: u32,
    hold: bool,
    graphic: impl Fn(anicraft_doc::SymbolId) -> bool,
) -> Result<()> {
    // When one static exposure covers the whole overwrite, the held lead-in
    // and moved selection would both recreate the same part of that exposure.
    if hold && reusable_interior(layer, start, graphic).and_then(|i| layer.keyframes.get(i)).is_some_and(|key| key.end() >= dest_end) {
        return Ok(());
    }
    // If the last erased exposure continued beyond the landing range, the last moved
    // exposure inherits that run. An actual gap or a surviving key limits inheritance.
    let continuation = layer.keyframe_at(dest_end).filter(|key| key.start < dest_end).map(Keyframe::end);
    let vacated = exposure(layer, start, dest - start, hold.then_some(start));

    boundary(layer, start)?;
    let delay = dest - start;
    let mut moved: Vec<_> = layer
        .keyframes
        .iter()
        .filter(|key| (start..end).contains(&key.start))
        .map(|key| {
            let mut key = (**key).clone();
            key.duration = key.duration.min(end - key.start);
            key.start += delay;
            Arc::new(key)
        })
        .collect();
    if let Some(last) = moved.last_mut()
        && last.end() == dest_end
        && let Some(stop) = continuation
    {
        Arc::make_mut(last).duration = stop - last.start;
    }

    layer.keyframes.retain(|key| !(start..dest_end).contains(&key.start));
    layer.keyframes.push(vacated);
    layer.keyframes.extend(moved);
    layer.normalize();
    Ok(())
}

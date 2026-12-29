//! Onion skin and Edit Multiple Frames (ADR 0047).
//!
//! **Onion skin** draws the frames around the playhead under it, faded: frames before it in the
//! *past* colour, frames after it in the *future* colour, each fainter the farther it is (when
//! fading is on). Which frames are shown is set by two markers: they follow the playhead
//! (`before` and `after` frames of it) or stay where they were put (anchored). Options: tint or
//! the artwork's own colours, outlines only, keyframes only.
//!
//! **Edit Multiple Frames** shows the artwork on every keyframe within the markers at full
//! strength, as if on one frame, and `frames.edit_multiple` moves it: the elements chosen (or all
//! of them) on each of those keyframes, as one undo step.
//!
//! Both are *view* settings: the shell keeps an [`OnionSkin`] and passes it with each render job
//! (keyed by [`OnionSkin::key`], so the frame cache keeps working), and the composition here is a
//! pure function of the document, the frame and the settings. Only the moves change the
//! document, through the command.
//!
//! Behaviour learned from Adobe's public help pages on onion skinning and from watching the
//! program; nothing was copied.

use crate::{CommandSpec, MAX_FRAME, Result, Session};
use anicraft_doc::{ColorTransform, DisplayItem, DisplayList, Document, Element, ElementId, LayerId, LayerKind, Rgba, Timeline, TweenKind};
use anicraft_geom::{Affine, Rect, Vec2};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_GHOST_ID: AtomicU64 = AtomicU64::new(1);

/// Faint press-position snapshot of the selected artwork while a move drag is in progress
/// (#586, #592). Kept in shell view state and composited under the live artwork on each layer
/// through the onion-skin path, so both GPU and CPU stage renderers draw it without mutating
/// the document.
#[derive(Clone, Debug)]
pub struct MoveGhost {
    /// Unique id for render-cache keying (equal ids mean the same press snapshot).
    pub id: u64,
    /// Scene the drag began in.
    pub scene: usize,
    /// Playhead frame when the drag began.
    pub frame: u32,
    /// Selected elements as they were at press, with their layers (`Arc`-shared).
    pub elements: Vec<(LayerId, Arc<Element>)>,
    /// Pre-evaluated, pre-faded display list of the selected artwork at press (built once at
    /// press from the cached scene display list so dragging never re-evaluates the ghost).
    pub display_list: Arc<DisplayList>,
}

/// Most frames onion skin or Edit Multiple Frames draws besides the playhead's (the nearest
/// ones are kept): each is one more evaluation of the scene.
pub const MAX_EXTRA_FRAMES: usize = 120;
/// Opacity of the nearest onion frame, and of the farthest when fading by distance.
pub const NEAR_ALPHA: f32 = 0.5;
pub const FAR_ALPHA: f32 = 0.12;
/// How much of the past or future colour tints an onion frame (the rest is its own colour, so
/// fills and lines inside it stay apart).
pub const TINT_AMOUNT: f32 = 0.8;
/// The marker presets (Onion 2, Onion 5): frames on each side of the playhead.
pub const PRESETS: [u32; 2] = [2, 5];

/// Where the onion markers are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Markers {
    /// `before` frames before the playhead to `after` frames after it, following it.
    Relative { before: u32, after: u32 },
    /// Fixed frames (0-based, inclusive), whatever the playhead does. `last` beyond the end
    /// reaches the end however long the timeline gets (Onion All).
    Anchored { first: u32, last: u32 },
}

/// Onion skin and Edit Multiple Frames settings (view state the shell owns).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnionSkin {
    /// Onion skin is on: frames around the playhead show under it.
    pub ghosts: bool,
    /// Edit Multiple Frames is on: keyframes within the markers show at full strength (and
    /// onion frames are not drawn).
    pub edit_multiple: bool,
    pub markers: Markers,
    /// Tint onion frames with `past` and `future`; off, they keep their own colours.
    pub tint: bool,
    pub past: Rgba,
    pub future: Rgba,
    /// Fainter with distance from the playhead; off, every onion frame has [`NEAR_ALPHA`].
    pub fade: bool,
    /// Onion frames as hairline outlines in their colour.
    pub outlines: bool,
    /// Only frames where a keyframe starts (on each layer, its own keyframes).
    pub keyframes_only: bool,
}

impl Default for OnionSkin {
    fn default() -> Self {
        OnionSkin {
            ghosts: true,
            edit_multiple: false,
            markers: Markers::Relative { before: 2, after: 2 },
            tint: true,
            past: Rgba::hex(0x4f8dff),
            future: Rgba::hex(0x4cd07d),
            fade: true,
            outlines: false,
            keyframes_only: false,
        }
    }
}

/// Most frames a marker reaches from the playhead.
pub const MAX_REACH: u32 = MAX_FRAME;

impl OnionSkin {
    /// Whether it changes what the stage shows.
    pub fn shows(&self) -> bool {
        self.ghosts || self.edit_multiple
    }

    /// The frames within the markers (0-based, inclusive) for a timeline of `frames` frames
    /// with the playhead on `playhead`: always inside the timeline, `first <= last`.
    pub fn range(&self, playhead: u32, frames: u32) -> (u32, u32) {
        let end = frames.max(1) - 1;
        match self.markers {
            Markers::Relative { before, after } => {
                let p = playhead.min(end);
                (p.saturating_sub(before.min(MAX_REACH)), p.saturating_add(after.min(MAX_REACH)).min(end))
            }
            Markers::Anchored { first, last } => {
                let (a, b) = (first.min(last), first.max(last));
                (a.min(end), b.min(end))
            }
        }
    }

    /// Anchors the markers where they are now (`on`), or makes them follow the playhead again,
    /// the same distance from it (a marker the playhead has passed is moved onto it).
    pub fn set_anchored(&mut self, on: bool, playhead: u32, frames: u32) {
        let (first, last) = self.range(playhead, frames);
        self.markers = match (on, self.markers) {
            (true, Markers::Relative { .. }) => Markers::Anchored { first, last },
            (false, Markers::Anchored { .. }) => {
                let p = playhead.min(frames.max(1) - 1);
                Markers::Relative { before: p.saturating_sub(first), after: last.saturating_sub(p) }
            }
            (_, m) => m,
        };
    }

    pub fn anchored(&self) -> bool {
        matches!(self.markers, Markers::Anchored { .. })
    }

    /// Onion 2 / Onion 5: `n` frames on each side, following the playhead.
    pub fn preset(&mut self, n: u32) {
        self.markers = Markers::Relative { before: n.min(MAX_REACH), after: n.min(MAX_REACH) };
    }

    /// Onion All: the whole timeline, however long it gets.
    pub fn all(&mut self) {
        self.markers = Markers::Anchored { first: 0, last: MAX_FRAME };
    }

    /// Whether the markers are Onion All's.
    pub fn is_all(&self) -> bool {
        self.markers == Markers::Anchored { first: 0, last: MAX_FRAME }
    }

    /// Moves the start marker (`start`) or the end marker to frame `to`, keeping the range on
    /// the right side of the playhead when relative, and never past the other marker.
    pub fn drag_marker(&mut self, start: bool, to: u32, playhead: u32, frames: u32) {
        let end = frames.max(1) - 1;
        let to = to.min(end);
        let (first, last) = self.range(playhead, frames);
        let p = playhead.min(end);
        self.markers = match self.markers {
            Markers::Relative { after, .. } if start => Markers::Relative { before: p.saturating_sub(to.min(p)), after },
            Markers::Relative { before, .. } => Markers::Relative { before, after: to.max(p) - p },
            Markers::Anchored { .. } if start => Markers::Anchored { first: to.min(last), last },
            Markers::Anchored { .. } => Markers::Anchored { first, last: to.max(first) },
        };
    }

    /// Opacity of an onion frame `distance` frames from the playhead, on a side whose marker
    /// is `reach` frames away.
    pub fn alpha(&self, distance: u32, reach: u32) -> f32 {
        if !self.fade || reach <= 1 {
            return NEAR_ALPHA;
        }
        let t = (distance.saturating_sub(1) as f32 / (reach - 1) as f32).clamp(0.0, 1.0);
        NEAR_ALPHA * (1.0 - t) + FAR_ALPHA * t
    }

    /// The colour effect an onion frame gets, and the outline colour (when outlines are on).
    pub fn look(&self, past: bool, distance: u32, reach: u32) -> (ColorTransform, Option<Rgba>) {
        let alpha = self.alpha(distance, reach);
        let color = if past { self.past } else { self.future };
        let (tint, tint_amount) = if self.tint { (color, TINT_AMOUNT) } else { (Rgba::WHITE, 0.0) };
        let outline = self.outlines.then(|| color.with_alpha(alpha * color.a.clamp(0.0, 1.0)));
        (ColorTransform::alpha(alpha).concat(&ColorTransform::tint(tint, tint_amount)), outline)
    }

    /// A hash of everything that changes the picture, for render-cache keys.
    pub fn key(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.ghosts, self.edit_multiple, self.markers, self.tint, self.fade, self.outlines, self.keyframes_only).hash(&mut h);
        for c in [self.past, self.future] {
            [c.r, c.g, c.b, c.a].map(f32::to_bits).hash(&mut h);
        }
        h.finish()
    }
}

/// One extra frame to draw under the playhead's: frame `frame`, only `layers`' artwork.
#[derive(Clone, Debug, PartialEq)]
pub struct Extra {
    pub frame: u32,
    pub layers: Vec<LayerId>,
    /// An onion frame before the playhead (`Some(true)`), after it (`Some(false)`), or an Edit
    /// Multiple Frames keyframe at full strength (`None`).
    pub past: Option<bool>,
    /// Frames from the playhead.
    pub distance: u32,
}

/// Whether `layer` is shown and unlocked artwork (not a folder), itself and through its folders.
fn open_artwork(tl: &Timeline, i: usize) -> bool {
    tl.layers.get(i).is_some_and(|l| l.visible && !l.locked && l.kind != LayerKind::Folder && !tl.locked_by_folder(l.id) && !tl.hidden_by_folder(i))
}

/// Whether onion skin draws `layer`: shown and unlocked (Animate doesn't onion-skin locked
/// layers), with its own onion toggle on (ADR 0061).
pub fn ghosted(tl: &Timeline, i: usize) -> bool {
    open_artwork(tl, i) && tl.layers.get(i).is_some_and(|l| l.onion)
}

/// Whether Edit Multiple Frames shows and edits `layer`'s other keyframes: it is shown and
/// unlocked, and holds artwork (not a folder, the camera or an armature posed by its bones).
/// A layer's onion toggle doesn't apply: it is about the faded frames, not editing.
pub fn multi_editable(tl: &Timeline, i: usize) -> bool {
    open_artwork(tl, i) && tl.layers.get(i).is_some_and(|l| !matches!(l.kind, LayerKind::Camera | LayerKind::Armature))
}

/// The onion frames to draw for the playhead on `playhead`, farthest first (nearest on top),
/// past and future taking turns at each distance.
pub fn onion_frames(tl: &Timeline, playhead: u32, skin: &OnionSkin) -> Vec<Extra> {
    let (first, last) = skin.range(playhead, tl.frame_count());
    let layers: Vec<usize> = (0..tl.layers.len()).filter(|&i| ghosted(tl, i)).collect();
    if layers.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<Extra> = Vec::new();
    // Nearest first, so the cap keeps the nearest; reversed at the end.
    let reach = playhead.saturating_sub(first).max(last.saturating_sub(playhead));
    for d in 1..=reach {
        if out.len() >= MAX_EXTRA_FRAMES {
            break;
        }
        // Future first: the list is reversed below, so at each distance the past frame is drawn
        // first.
        for (past, f) in [(false, playhead.checked_add(d)), (true, playhead.checked_sub(d))] {
            let Some(f) = f.filter(|f| (first..=last).contains(f)) else { continue };
            let ids: Vec<LayerId> = if skin.keyframes_only {
                // A layer's keyframe starting there; the one the playhead is on only when it
                // tweens (otherwise it looks the same as the playhead's frame).
                layers.iter().filter_map(|&i| tl.layers.get(i)).filter(|l| l.keyframe_starting_at(f).and_then(|k| l.keyframes.get(k)).is_some_and(|k| !k.covers(playhead) || k.tween.is_some() || k.motion.is_some())).map(|l| l.id).collect()
            } else {
                layers.iter().filter_map(|&i| tl.layers.get(i)).map(|l| l.id).collect()
            };
            if !ids.is_empty() && out.len() < MAX_EXTRA_FRAMES {
                out.push(Extra { frame: f, layers: ids, past: Some(past), distance: d });
            }
        }
    }
    out.reverse();
    out
}

/// The keyframe that owns `element` on `layer` as Edit Multiple Frames reaches it from `frame`:
/// the keyframe covering `frame` when it holds the element, else the end keyframe of the shape
/// tween covering `frame`, when that end keyframe holds it. A shape tween draws an outline that
/// only its end keyframe holds, so its owner is that end keyframe, not the one under the playhead.
/// Only that tween's endpoint is searched: a copy of the element on another keyframe (ids are kept
/// when a keyframe is copied) does not own it. `None` when the layer is not one Edit Multiple
/// Frames edits, or neither keyframe holds the element.
pub fn owning_keyframe(tl: &Timeline, layer: LayerId, frame: u32, element: ElementId) -> Option<u32> {
    let i = tl.layers.iter().position(|l| l.id == layer)?;
    if !multi_editable(tl, i) {
        return None;
    }
    let l = tl.layers.get(i)?;
    let holds = |k: &anicraft_doc::Keyframe| k.elements.iter().any(|e| e.id == element);
    let covering = l.keyframe_at(frame)?;
    if holds(covering) {
        return Some(covering.start);
    }
    // As the document evaluates it: a motion tween wins, and the tween runs into the keyframe
    // that starts where this one ends.
    let shape = covering.motion.is_none() && covering.tween.as_ref().is_some_and(|t| t.kind == TweenKind::Shape);
    let end = l.keyframe_starting_at(covering.end()).and_then(|k| l.keyframes.get(k))?;
    (shape && holds(end)).then_some(end.start)
}

/// The keyframes Edit Multiple Frames draws besides the playhead's: on each editable layer,
/// every keyframe whose span reaches into `first..=last` except the one under the playhead,
/// drawn as it looks on its first frame. Grouped by that frame, in frame order.
pub fn multi_frames(tl: &Timeline, playhead: u32, first: u32, last: u32) -> Vec<Extra> {
    let mut at: BTreeMap<u32, Vec<LayerId>> = BTreeMap::new();
    for (i, l) in tl.layers.iter().enumerate() {
        if !multi_editable(tl, i) {
            continue;
        }
        for k in l.keyframes.iter().filter(|k| k.start <= last && k.end() > first && !k.covers(playhead)) {
            at.entry(k.start).or_default().push(l.id);
        }
    }
    let mut out: Vec<Extra> = at.into_iter().map(|(frame, layers)| Extra { frame, layers, past: None, distance: frame.abs_diff(playhead) }).collect();
    if out.len() > MAX_EXTRA_FRAMES {
        // Keep the nearest, still in frame order.
        let mut by: Vec<u32> = out.iter().map(|e| e.distance).collect();
        by.sort_unstable();
        let cut = by.get(MAX_EXTRA_FRAMES - 1).copied().unwrap_or(0);
        let mut kept = 0usize;
        out.retain(|e| {
            let keep = e.distance <= cut && kept < MAX_EXTRA_FRAMES;
            kept += usize::from(keep);
            keep
        });
    }
    out
}

/// Keeps only `layers`' items (and the mask artwork their clips need, which draws nothing).
fn keep_layers(dl: &mut DisplayList, layers: &[LayerId]) {
    let set: HashSet<LayerId> = layers.iter().copied().collect();
    dl.items.retain(|i| set.contains(&i.layer) || (i.masks.is_some() && i.group.is_none()));
    dl.links.clear();
}

/// The parts as one list, layer by layer: each layer's items from every part, in part order,
/// then the next layer up. So a frame before or after the playhead shows under the playhead's
/// artwork *on its own layer* and over the layers below, as in Animate, and an opaque
/// background never hides it. Also says which part each item came from.
///
/// Reordering items is safe: a group's run lies within one layer (it stays unbroken), and the
/// renderers take mask artwork apart from what they draw, whatever its place in the list.
fn interleave(tl: &Timeline, parts: Vec<DisplayList>) -> (DisplayList, Vec<usize>) {
    let n = tl.layers.len();
    let rank: std::collections::HashMap<LayerId, usize> = tl.layers.iter().enumerate().map(|(i, l)| (l.id, i)).collect();
    // Back to front: the bottom layer (the highest index) first; an unknown layer before all.
    let bucket = |l: LayerId| rank.get(&l).map_or(0, |r| n - r);
    let total = parts.iter().map(|p| p.items.len()).sum();
    let mut dl = DisplayList::default();
    let mut iters = Vec::with_capacity(parts.len());
    for part in parts {
        // Clips and groups renumbered as `DisplayList::append` does.
        let (base, gbase) = (dl.clip_parents.len() as u32, dl.groups.len() as u32);
        let shift = move |c: Option<u32>| c.map(|c| c + base);
        let gshift = move |g: Option<u32>| g.map(|g| g + gbase);
        dl.clip_parents.extend(part.clip_parents.into_iter().map(shift));
        for (i, m) in part.clip_modes.into_iter().enumerate() {
            dl.set_clip_mode(base + i as u32, m);
        }
        dl.groups.extend(part.groups.into_iter().map(|g| anicraft_doc::Group { parent: gshift(g.parent), clip: shift(g.clip), ..g }));
        iters.push(
            part.items
                .into_iter()
                .map(move |mut i| {
                    i.clip = shift(i.clip);
                    i.masks = shift(i.masks);
                    i.group = gshift(i.group);
                    i
                })
                .peekable(),
        );
    }
    // Each part is already back to front, layer by layer: one merge, each item moved once.
    let mut items = Vec::with_capacity(total);
    let mut from = Vec::with_capacity(total);
    for b in 0..=n {
        for (k, it) in iters.iter_mut().enumerate() {
            while let Some(x) = it.next_if(|x| bucket(x.layer) <= b) {
                items.push(x);
                from.push(k);
            }
        }
    }
    // (Nothing is left unless a part was out of layer order; keep it rather than drop it.)
    for (k, it) in iters.into_iter().enumerate() {
        for x in it {
            items.push(x);
            from.push(k);
        }
    }
    dl.items = items;
    (dl, from)
}

/// Scene `scene` at its frame `local` with what `skin` adds (nothing for `None`): onion frames,
/// or Edit Multiple Frames' keyframes, each under the playhead's artwork on its own layer.
/// `eval` evaluates one frame of the scene (with or without its camera).
pub fn compose(doc: &Document, scene: usize, local: u32, skin: Option<&OnionSkin>, eval: impl Fn(usize, u32) -> DisplayList + Sync) -> DisplayList {
    compose_with_ghost(doc, scene, local, skin, None, eval)
}

/// [`compose`] with an optional [`MoveGhost`] drawn faintly under the live artwork on each layer.
pub fn compose_with_ghost(doc: &Document, scene: usize, local: u32, skin: Option<&OnionSkin>, ghost: Option<&MoveGhost>, eval: impl Fn(usize, u32) -> DisplayList + Sync) -> DisplayList {
    compose_timeline_with_ghost(doc.timeline(scene), local, skin, ghost, |f| eval(scene, f))
}

/// [`compose`] for any timeline: `tl` at its frame `local`, `eval` evaluating one of its frames
/// (a scene's, or a symbol's open in place, ADR 0051). Pure: the same inputs give the same list.
pub fn compose_timeline(tl: &Timeline, local: u32, skin: Option<&OnionSkin>, eval: impl Fn(u32) -> DisplayList + Sync) -> DisplayList {
    compose_timeline_with_ghost(tl, local, skin, None, eval)
}

/// [`compose_timeline`] with an optional [`MoveGhost`] drawn faintly under the live artwork on
/// each element's own layer, over lower layers so an opaque background never hides it.
pub fn compose_timeline_with_ghost(tl: &Timeline, local: u32, skin: Option<&OnionSkin>, ghost: Option<&MoveGhost>, eval: impl Fn(u32) -> DisplayList + Sync) -> DisplayList {
    let now = eval(local);
    let ghost_dl = ghost.filter(|g| !g.display_list.items.is_empty()).map(|g| (*g.display_list).clone());
    let Some(skin) = skin.filter(|s| s.shows()) else {
        return match ghost_dl {
            Some(g) => interleave(tl, vec![g, now]).0,
            None => now,
        };
    };
    let (first, last) = skin.range(local, tl.frame_count());
    let extras = if skin.edit_multiple { multi_frames(tl, local, first, last) } else { onion_frames(tl, local, skin) };
    if extras.is_empty() {
        return match ghost_dl {
            Some(g) => interleave(tl, vec![g, now]).0,
            None => now,
        };
    }
    // The frames are independent: evaluated in parallel, kept in order.
    use rayon::prelude::*;
    let mut parts: Vec<DisplayList> = extras.par_iter().map(|e| eval(e.frame)).collect();
    for (part, e) in parts.iter_mut().zip(&extras) {
        keep_layers(part, &e.layers);
        if let Some(past) = e.past {
            let reach = if past { local.saturating_sub(first) } else { last.saturating_sub(local) };
            let (fx, outline) = skin.look(past, e.distance, reach);
            for item in &mut part.items {
                item.color = item.color.concat(&fx);
                if outline.is_some() && item.masks.is_none() {
                    item.outline = outline;
                }
            }
        }
    }
    if let Some(g) = ghost_dl {
        // In Edit Multiple Frames, dragged artwork moves across all shown keyframes, so the
        // press-position ghost sits under every live keyframe; otherwise right under the
        // playhead's frame (above other onion frames).
        if skin.edit_multiple {
            parts.insert(0, g);
        } else {
            parts.push(g);
        }
    }
    parts.push(now);
    interleave(tl, parts).0
}

/// Builds a faded `DisplayList` holding only the items matching `keep` (plus any clips, masks
/// and groups they depend on), transformed into stage space by `xf` when editing inside a
/// symbol or group.
fn extract_ghost_display_list(src: &DisplayList, keep: impl Fn(usize, &DisplayItem) -> bool, alpha: f32, xf: Option<Affine>) -> DisplayList {
    let alpha = if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 0.0 };
    if alpha <= 0.0 {
        return DisplayList::default();
    }
    let selected: Vec<bool> = src.items.iter().enumerate().map(|(i, item)| item.masks.is_none() && !item.guide && keep(i, item)).collect();
    if !selected.iter().any(|&s| s) {
        return DisplayList::default();
    }
    let mut used_groups = vec![false; src.groups.len()];
    let mut used_clips = vec![false; src.clip_parents.len()];
    let mark_clip = |mut c: Option<u32>, used_clips: &mut [bool]| {
        for _ in 0..src.clip_parents.len() {
            let Some(id) = c.map(|id| id as usize).filter(|&id| id < used_clips.len()) else { break };
            if used_clips[id] {
                break;
            }
            used_clips[id] = true;
            c = src.clip_parents.get(id).copied().flatten();
        }
    };
    let mark_group = |mut g: Option<u32>, used_groups: &mut [bool], used_clips: &mut [bool]| {
        for _ in 0..src.groups.len() {
            let Some(id) = g.map(|id| id as usize).filter(|&id| id < used_groups.len()) else { break };
            if used_groups[id] {
                break;
            }
            used_groups[id] = true;
            let Some(grp) = src.groups.get(id) else { break };
            mark_clip(grp.clip, used_clips);
            g = grp.parent;
        }
    };
    for (item, &sel) in src.items.iter().zip(&selected) {
        if sel {
            mark_clip(item.clip, &mut used_clips);
            mark_group(item.group, &mut used_groups, &mut used_clips);
        }
    }
    // Mask items for kept clips may themselves reference parent clips or groups.
    let mut changed = true;
    while changed {
        changed = false;
        for item in &src.items {
            let Some(m) = item.masks.map(|m| m as usize).filter(|&m| m < used_clips.len()) else { continue };
            if !used_clips[m] {
                continue;
            }
            let clips_before = used_clips.iter().filter(|&&b| b).count();
            let groups_before = used_groups.iter().filter(|&&b| b).count();
            mark_clip(item.clip, &mut used_clips);
            mark_group(item.group, &mut used_groups, &mut used_clips);
            if used_clips.iter().filter(|&&b| b).count() != clips_before || used_groups.iter().filter(|&&b| b).count() != groups_before {
                changed = true;
            }
        }
    }
    let mut clip_map: Vec<Option<u32>> = vec![None; src.clip_parents.len()];
    let mut out = DisplayList::default();
    for (old, &used) in used_clips.iter().enumerate() {
        if !used {
            continue;
        }
        let new_id = out.clip_parents.len() as u32;
        clip_map[old] = Some(new_id);
        let parent = src.clip_parents.get(old).copied().flatten().and_then(|p| clip_map.get(p as usize).copied().flatten());
        out.clip_parents.push(parent);
        out.set_clip_mode(new_id, src.clip_mode(old as u32));
    }
    let remap_clip = |c: Option<u32>| c.and_then(|c| clip_map.get(c as usize).copied().flatten());

    let mut group_map: Vec<Option<u32>> = vec![None; src.groups.len()];
    for (old, &used) in used_groups.iter().enumerate() {
        if !used {
            continue;
        }
        let Some(grp) = src.groups.get(old) else { continue };
        let new_id = out.groups.len() as u32;
        group_map[old] = Some(new_id);
        let parent = grp.parent.and_then(|p| group_map.get(p as usize).copied().flatten());
        // Top-level groups fade as a whole unit so overlapping parts and filters inside them
        // don't double-fade.
        let grp_alpha = if parent.is_none() { grp.alpha * alpha } else { grp.alpha };
        out.groups.push(anicraft_doc::Group { parent, alpha: grp_alpha, blend: grp.blend, filters: grp.filters.clone(), clip: remap_clip(grp.clip) });
    }
    let remap_group = |g: Option<u32>| g.and_then(|g| group_map.get(g as usize).copied().flatten());

    let fade = ColorTransform::alpha(alpha);
    let mut prev_kept: Option<LayerId> = None;
    for (item, &sel) in src.items.iter().zip(&selected) {
        let is_mask = item.masks.is_some_and(|m| used_clips.get(m as usize).copied().unwrap_or(false));
        if !sel && !is_mask {
            prev_kept = None;
            continue;
        }
        let mut it = item.clone();
        it.clip = remap_clip(it.clip);
        it.masks = remap_clip(it.masks);
        it.group = remap_group(it.group);
        if let Some(m) = xf {
            it.transform = m.mul(&it.transform);
        }
        if !is_mask && it.group.is_none() {
            it.color = it.color.concat(&fade);
            if let Some(c) = it.outline {
                it.outline = Some(c.with_alpha(c.a * alpha));
            }
        }
        if is_mask || prev_kept != Some(it.layer) {
            it.joins = false;
        }
        prev_kept = (!is_mask).then_some(it.layer);
        out.items.push(it);
    }
    out
}

// ----- Edit Multiple Frames: artwork, picking and moves ------------------------------------

/// An element on one keyframe: its layer, the keyframe's first frame and its id (an element
/// keeps its id from keyframe to keyframe, so the frame says which copy).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FrameItem {
    pub layer: LayerId,
    pub frame: u32,
    pub element: ElementId,
}

impl FrameItem {
    pub fn to_json(&self) -> Value {
        json!([self.layer.0, self.frame, self.element.0])
    }
}

impl Session {
    /// What Edit Multiple Frames shows in `first..=last`, layer by layer as the stage draws it
    /// (each keyframe as it looks on its first frame, the playhead's as it looks there), with
    /// the keyframe start of each item's layer (`None`: a layer it doesn't edit).
    fn multi_list(&self, first: u32, last: u32) -> (DisplayList, Vec<Option<u32>>) {
        // The timeline being edited: a symbol open in place has its own frames (ADR 0045).
        let tl = self.timeline();
        let mut parts = Vec::new();
        let mut starts: Vec<Vec<(LayerId, u32)>> = Vec::new();
        for e in multi_frames(tl, self.frame, first, last) {
            let mut dl = if self.editing.is_empty() { anicraft_doc::evaluate_scene(&self.doc, self.scene, e.frame) } else { anicraft_doc::evaluate_timeline(&self.doc, tl, e.frame) };
            keep_layers(&mut dl, &e.layers);
            parts.push(dl);
            starts.push(e.layers.iter().map(|l| (*l, e.frame)).collect());
        }
        // The playhead's frame: every editable layer, at the start of its keyframe there.
        let now: Vec<(LayerId, u32)> = tl.layers.iter().enumerate().filter(|(i, _)| multi_editable(tl, *i)).filter_map(|(_, l)| l.keyframe_at(self.frame).map(|k| (l.id, k.start))).collect();
        let mut dl = (*self.display_list()).clone();
        keep_layers(&mut dl, &now.iter().map(|(l, _)| *l).collect::<Vec<_>>());
        parts.push(dl);
        starts.push(now);
        let (dl, from) = interleave(tl, parts);
        // Each item belongs to the keyframe that holds it (a tween's end-only outline to the end
        // keyframe), so Delete and the selection act on that keyframe.
        let frames = dl
            .items
            .iter()
            .zip(&from)
            .map(|(it, &k)| starts.get(k).and_then(|s| s.iter().find(|(l, _)| *l == it.layer)).map(|(_, f)| owning_keyframe(tl, it.layer, *f, it.element).unwrap_or(*f)))
            .collect();
        (dl, frames)
    }

    /// Every element Edit Multiple Frames shows in `first..=last`, with its stage bounds (the
    /// playhead's elements as they look there), back to front.
    pub fn multi_frame_items(&self, first: u32, last: u32) -> Vec<(FrameItem, Rect)> {
        let (first, last) = (first.min(last), first.max(last));
        let mut out: Vec<(FrameItem, Rect)> = Vec::new();
        let mut index: std::collections::HashMap<FrameItem, usize> = std::collections::HashMap::new();
        let (dl, frames) = self.multi_list(first, last);
        {
            for (item, frame) in dl.items.iter().zip(frames) {
                let Some(frame) = frame else { continue };
                let key = FrameItem { layer: item.layer, frame, element: item.element };
                let pad = item.stroke.as_ref().map_or(0.0, anicraft_doc::Stroke::reach);
                let b = item.path.bounds().inflate(pad).transformed(&item.transform);
                match index.get(&key).and_then(|&i| out.get_mut(i)) {
                    Some((_, r)) => *r = r.union(&b),
                    None => {
                        index.insert(key, out.len());
                        out.push((key, b));
                    }
                }
            }
        }
        out
    }

    /// The topmost element Edit Multiple Frames shows under `p` in `first..=last`.
    pub fn multi_frame_pick(&self, first: u32, last: u32, p: Vec2, slop: f32) -> Option<FrameItem> {
        let (first, last) = (first.min(last), first.max(last));
        let (dl, frames) = self.multi_list(first, last);
        let i = crate::pick_index(&dl, p, slop, |i, _| frames.get(i).copied().flatten().is_some())?;
        let item = dl.items.get(i)?;
        Some(FrameItem { layer: item.layer, frame: frames.get(i).copied().flatten()?, element: item.element })
    }

    /// Faint press-position snapshot of the current selection (#586, #592), built once from the
    /// cached scene display list. `None` when nothing drawn is selected.
    pub fn move_ghost(&self, alpha: f32) -> Option<MoveGhost> {
        let elements = self.selected_elements();
        if elements.is_empty() {
            return None;
        }
        let xf = self.edit_view().map(|v| Affine::translate(v.origin.x, v.origin.y).mul(&Affine::scale(v.scale, v.scale)));
        let dl = self.display_list();
        let ghost_dl = extract_ghost_display_list(&dl, |_, item| self.selection.contains(item.layer, item.element), alpha, xf);
        if ghost_dl.items.is_empty() {
            return None;
        }
        Some(MoveGhost { id: NEXT_GHOST_ID.fetch_add(1, Ordering::Relaxed), scene: self.scene, frame: self.frame, elements, display_list: Arc::new(ghost_dl) })
    }

    /// Faint press-position snapshot of Edit Multiple Frames' selection across `first..=last`
    /// (#586, #592). `None` when nothing drawn is selected.
    pub fn multi_frame_ghost(&self, first: u32, last: u32, sel: &[FrameItem], alpha: f32) -> Option<MoveGhost> {
        if sel.is_empty() {
            return None;
        }
        let (first, last) = (first.min(last), first.max(last));
        let tl = self.timeline();
        let elements: Vec<(LayerId, Arc<Element>)> = sel
            .iter()
            .filter_map(|it| {
                let l = tl.layer(it.layer)?;
                let k = l.keyframe_starting_at(it.frame).and_then(|i| l.keyframes.get(i))?;
                let e = k.elements.iter().find(|e| e.id == it.element)?;
                Some((it.layer, e.clone()))
            })
            .collect();
        if elements.is_empty() {
            return None;
        }
        let xf = self.edit_view().map(|v| Affine::translate(v.origin.x, v.origin.y).mul(&Affine::scale(v.scale, v.scale)));
        let (dl, frames) = self.multi_list(first, last);
        let ghost_dl = extract_ghost_display_list(&dl, |i, item| frames.get(i).copied().flatten().is_some_and(|frame| sel.contains(&FrameItem { layer: item.layer, frame, element: item.element })), alpha, xf);
        if ghost_dl.items.is_empty() {
            return None;
        }
        Some(MoveGhost { id: NEXT_GHOST_ID.fetch_add(1, Ordering::Relaxed), scene: self.scene, frame: self.frame, elements, display_list: Arc::new(ghost_dl) })
    }
}

pub fn specs() -> Vec<CommandSpec> {
    let c = |id, label, menu, shortcut, params, mutates, run| CommandSpec { id, label, menu, shortcut, params, mutates, run };
    vec![
        c("frames.artwork", "Artwork on Multiple Frames", "", None, "{first, last} lists every element Edit Multiple Frames shows in frames first..=last (0-based): [layer, frame (its keyframe's first frame), id] with stage bounds; the playhead's elements as they look there", false, artwork as crate::RunFn),
    ]
}

fn artwork(s: &mut Session, p: &Value) -> Result<Value> {
    let (first, last) = crate::multi::range_param(p)?;
    let items: Vec<Value> = s.multi_frame_items(first, last).into_iter().map(|(it, b)| json!({"layer": it.layer.0, "frame": it.frame, "id": it.element.0, "bounds": [b.min.x, b.min.y, b.max.x, b.max.y]})).collect();
    Ok(json!({"first": first, "last": last, "items": items}))
}

#[cfg(test)]
#[path = "onion_tests.rs"]
mod tests;

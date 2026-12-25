//! Background rendering of stage tiles and frames, with a memory-bounded cache.
//!
//! The stage is drawn from **tiles** (ADR 0007): fixed-size pieces of the stage at a zoom level,
//! each a [`FrameJob`]. The UI asks for the tiles it needs as one **batch**. The worker takes the
//! whole batch, evaluates the scene **once per (state, frame, onion)** (the job's `scene`), and
//! renders the tiles in parallel. Newer batches replace older pending ones (latest wins), so a
//! drag or a fast pan never builds a backlog. Jobs carry a `Document` clone, which is O(layers)
//! thanks to structural sharing. Keys hash the document *state id*, so undoing back to a state
//! already rendered is a cache hit.
//!
//! The CPU oracle draws by default. A [`Rasterizer`] (the GPU stage, ADR 0019) can take over;
//! whatever it hands back (content it doesn't draw yet, or a failed device) the oracle draws, so
//! the picture is always complete. Keys include which rasterizer drew them. A rasterizer may
//! keep its pictures on the GPU ([`Raster::Native`], ADR 0029): the cache then holds them, under
//! a budget of their own, and only the shell knows what they are.
//!
//! **What the cache keeps (ADR 0132).** Every picture belongs to a *picture set*: one document
//! state at one scale ([`set_key`]). The stage says which set it shows
//! ([`RenderService::show`]); the cache keeps that set and the one shown before it, and lets the
//! others go at once. A drag makes a new state on every pointer move and a zoom gesture a new
//! scale on every frame: their pictures can never be asked for again, so memory follows what is
//! on screen and the frames played, not how long the document has been edited. The byte budgets
//! still bound the sets that are kept.
//!
//! **Order of work.** What the screen needs is drawn before any look-ahead, in batches of its
//! own, so a visible tile never waits for a tile nobody sees yet.
//!
//! **Without a render thread** (the browser, ADR 0036) a request draws on the caller's thread.
//! [`RenderService::request_batch_within`] stops after a time budget, so moving around the stage
//! costs a bounded part of each frame and the rest arrives over the next frames.

use crate::editing::Front;
use crate::history::StateId;
use crate::onion::{MoveGhost, OnionSkin};
use anicraft_doc::{ColorTransform, DisplayList, Document, ElementId, evaluate_scene, evaluate_scene_camera};
use anicraft_render::{RenderStats, View, render};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use web_time::Instant;

/// One image to render: a whole frame or one stage tile.
#[derive(Clone)]
pub struct FrameJob {
    pub key: u64,
    /// Which rasterizer the key was made for (0: the CPU oracle); see [`RenderService::job`].
    pub raster: u64,
    /// The picture set the image belongs to ([`set_key`]): the cache keeps the newest sets.
    pub set: u64,
    /// Identity of the evaluated scene (`scene_key`): tiles of one frame share it.
    pub scene: u64,
    pub doc: Document,
    pub frame: u32,
    pub view: View,
    /// Onion skin or Edit Multiple Frames (ADR 0047); `None`: the frame alone.
    pub onion: Option<OnionSkin>,
    /// Seen through the scene's camera (View › Preview Through Camera, ADR 0027): what the
    /// movie shows, rather than the stage as edited.
    pub camera: bool,
    /// A symbol open in place, in front of the picture (ADR 0045): onion skin composes its own
    /// frames (ADR 0051). Set with [`FrameJob::inside`].
    pub front: Option<Arc<Front>>,
    /// Editor-only focus. IDs are sorted so membership is cheap while evaluating the picture.
    pub(crate) focus: Option<Arc<[ElementId]>>,
    /// An already evaluated layer or backdrop, with its own scene identity.
    pub(crate) prepared: Option<Arc<DisplayList>>,
    /// A temporary stage tile whose key must still be wanted when it finishes.
    pub(crate) preview: bool,
    /// The reference videos' pictures for this frame (ADR 0116): the stage's alone, never an
    /// export's. Set with [`FrameJob::with_reference`].
    pub reference: Option<Arc<Vec<crate::video::RefFrame>>>,
    /// Faint press-position ghost while a move drag is in progress (#586, #592): the stage's
    /// alone, never an export's. Set with [`FrameJob::with_ghost`].
    pub ghost: Option<Arc<MoveGhost>>,
}

impl FrameJob {
    /// The same job with the faint move-drag ghost `ghost` composited under the live artwork on
    /// each element's layer, keyed apart from no-ghost pictures so release evicts ghost tiles.
    pub fn with_ghost(mut self, ghost: Option<Arc<MoveGhost>>) -> FrameJob {
        if let Some(g) = ghost.filter(|g| !g.display_list.items.is_empty()) {
            let mix = |k: u64| {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (k, "ghost", g.id).hash(&mut h);
                h.finish()
            };
            self.key = mix(self.key);
            self.scene = mix(self.scene);
            self.set = mix(self.set);
            self.ghost = Some(g);
        }
        self
    }

    pub fn preview_tile(mut self, preview: bool) -> Self {
        if preview && !self.preview {
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            (self.key, "live preview tile").hash(&mut hash);
            self.key = hash.finish();
        }
        self.preview = preview;
        self
    }

    /// Render prepared artwork with the same view and rasterizer. Jobs for the same
    /// document state and part must supply the same list, even across different tile views.
    pub fn with_prepared_list(mut self, part: impl Hash, list: Arc<DisplayList>) -> Self {
        let mix = |key| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (key, "prepared display list", &part).hash(&mut h);
            h.finish()
        };
        self.key = mix(self.key);
        self.scene = mix(self.scene);
        self.prepared = Some(list);
        self
    }

    /// The same job with the reference videos' pictures `frames` under the artwork, keyed
    /// apart by which pictures they are.
    pub fn with_reference(mut self, frames: Option<Arc<Vec<crate::video::RefFrame>>>) -> FrameJob {
        if let Some(f) = frames.filter(|f| !f.is_empty()) {
            let mix = |k: u64| {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (k, "video").hash(&mut h);
                for r in f.iter() {
                    (r.element.0, r.serial).hash(&mut h);
                }
                h.finish()
            };
            self.key = mix(self.key);
            self.scene = mix(self.scene);
            self.reference = Some(f);
        }
        self
    }

    /// The same job seen through the scene's camera (`on`), keyed apart from the plain one.
    pub fn through_camera(mut self, on: bool) -> FrameJob {
        if on && !self.camera {
            let mix = |k: u64| {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (k, "camera").hash(&mut h);
                h.finish()
            };
            self.key = mix(self.key);
            self.scene = mix(self.scene);
            self.camera = true;
        }
        self
    }

    /// The same job for a stage picture whose top layer is the open symbol `front` (from
    /// [`crate::editing::StagePicture::front`]): onion skin and Edit Multiple Frames then compose
    /// the symbol's frames, not the picture's one frame. Keyed apart from the plain job.
    pub fn inside(mut self, front: Option<Arc<Front>>) -> FrameJob {
        if let Some(f) = front {
            if self.onion.is_some() {
                let mix = |k: u64| {
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    (k, "front", f.layer.0).hash(&mut h);
                    h.finish()
                };
                self.key = mix(self.key);
                self.scene = mix(self.scene);
            }
            self.front = Some(f);
        }
        self
    }

    /// Foreground the preview instances (sorted by ID) over dimmed surroundings. Focused tiles
    /// have their own cache keys.
    pub fn dim_around(mut self, focus: Option<Arc<[ElementId]>>) -> FrameJob {
        if let Some(ids) = focus.filter(|ids| !ids.is_empty()) {
            let mix = |k: u64| {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (k, "dim around", ids.as_ref()).hash(&mut h);
                h.finish()
            };
            self.key = mix(self.key);
            self.scene = mix(self.scene);
            self.focus = Some(ids);
        }
        self
    }

    /// What the job draws: its frame with what its onion settings and move ghost add (ADR 0047,
    /// #586, #592), on the open symbol's own timeline when there is one (ADR 0051).
    pub fn display_list(&self) -> DisplayList {
        if let Some(list) = &self.prepared {
            return list.as_ref().clone();
        }
        let onion = self.onion.as_ref().filter(|o| o.shows());
        let ghost = self.ghost.as_deref();
        let mut list = match (&self.front, onion, ghost) {
            (Some(front), Some(_), _) | (Some(front), _, Some(_)) => display_list_inside_with_ghost(&self.doc, self.frame, front, onion, ghost),
            _ => display_list_for_ghost(&self.doc, self.frame, self.onion.as_ref(), ghost, self.camera),
        };
        if let Some(frames) = &self.reference {
            crate::video::fill(&mut list, frames);
        }
        if let Some(focus) = &self.focus {
            foreground_array(&mut list, focus);
            dim_surroundings(&mut list, focus);
        }
        list
    }
}

/// Fade the largest whole groups that exclude the preview and any mask artwork. A group
/// containing both preview and unrelated artwork keeps its opacity, so only its unrelated
/// children are dimmed. Stack order, clipping and the document itself are unchanged.
fn dim_surroundings(list: &mut DisplayList, focus: &[ElementId]) {
    const DIM: f32 = 0.28;
    let preserve = |item: &anicraft_doc::DisplayItem| item.masks.is_some() || focus.binary_search(&item.element).is_ok();
    let mut contains_focus = vec![false; list.groups.len()];
    for item in list.items.iter().filter(|i| preserve(i)) {
        let mut parent = item.group;
        while let Some(id) = parent {
            let Some(keep) = contains_focus.get_mut(id as usize) else { break };
            if std::mem::replace(keep, true) {
                break;
            }
            parent = list.groups.get(id as usize).and_then(|g| g.parent).filter(|p| *p < id);
        }
    }
    let kept = |id: Option<u32>| id.and_then(|id| contains_focus.get(id as usize)).copied().unwrap_or(true);
    for (group, has_focus) in list.groups.iter_mut().zip(&contains_focus) {
        if !has_focus && kept(group.parent) {
            group.alpha *= DIM;
        }
    }
    for item in list.items.iter_mut().filter(|i| !preserve(i) && kept(i.group)) {
        if let Some(outline) = &mut item.outline {
            outline.a *= DIM;
        } else {
            item.color = ColorTransform::alpha(DIM).concat(&item.color);
        }
    }
}

/// Move the preview to the front without changing its internal order, clip references or
/// compositing. If a group contains both kinds of artwork, give each pass its own group run.
fn foreground_array(list: &mut DisplayList, focus: &[ElementId]) {
    let front = |item: &anicraft_doc::DisplayItem| usize::from(focus.binary_search(&item.element).is_ok());
    let mut uses = vec![0; list.groups.len()];
    for item in &list.items {
        if let Some(bits) = item.group.and_then(|g| uses.get_mut(g as usize)) {
            *bits |= 1 << front(item);
        }
    }
    for (id, group) in list.groups.iter().enumerate().rev() {
        let bits = uses.get(id).copied().unwrap_or(0);
        if let Some(parent) = group.parent.and_then(|p| uses.get_mut(p as usize)) {
            *parent |= bits;
        }
    }
    let mut remap = vec![[None; 2]; list.groups.len()];
    let mut groups = Vec::with_capacity(list.groups.len());
    for (old, (group, bits)) in list.groups.iter().zip(uses).enumerate() {
        for pass in 0..2 {
            if bits & (1 << pass) != 0 {
                let parent = group.parent.and_then(|p| remap.get(p as usize)).and_then(|set| set[pass]);
                if let Some(set) = remap.get_mut(old) {
                    set[pass] = Some(groups.len() as u32);
                }
                groups.push(anicraft_doc::Group { parent, ..group.clone() });
            }
        }
    }
    let mut forward = Vec::new();
    let mut moved = Vec::new();
    let mut links = std::mem::take(&mut list.links).into_iter().peekable();
    for (old, mut item) in std::mem::take(&mut list.items).into_iter().enumerate() {
        let pass = front(&item);
        item.group = item.group.and_then(|g| remap.get(g as usize)).and_then(|set| set[pass]);
        let (items, link_out) = if pass == 0 { (&mut list.items, &mut list.links) } else { (&mut forward, &mut moved) };
        while links.peek().is_some_and(|(i, _)| *i == old as u32) {
            if let Some((_, url)) = links.next() {
                link_out.push((items.len() as u32, url));
            }
        }
        items.push(item);
    }
    let base = list.items.len() as u32;
    list.links.extend(moved.into_iter().map(|(i, url)| (i + base, url)));
    list.items.append(&mut forward);
    list.groups = groups;
}

/// A stage picture's frame with the open symbol in front composed by `skin`: the timelines around
/// it as they are, then the symbol's frames, each layer's onion frames under its artwork. With
/// onion skin on (not Edit Multiple Frames), the timeline the symbol was opened from shows its
/// own onion frames too, dimmed with it (ADR 0061).
pub fn display_list_inside(doc: &Document, frame: u32, front: &Front, skin: &OnionSkin) -> DisplayList {
    display_list_inside_with_ghost(doc, frame, front, Some(skin), None)
}

fn display_list_inside_with_ghost(doc: &Document, frame: u32, front: &Front, skin: Option<&OnionSkin>, ghost: Option<&MoveGhost>) -> DisplayList {
    let (scene, local) = doc.locate(frame);
    let tl = &front.timeline;
    let parent = front.parent.as_ref().filter(|_| skin.is_some_and(|s| s.ghosts && !s.edit_multiple));
    let mut dl = DisplayList::default();
    // Back to front: the picture's layers from the bottom up, each its own timeline.
    for l in doc.timeline(scene).layers.iter().rev() {
        if l.id == front.layer {
            dl.append(crate::onion::compose_timeline_with_ghost(tl, front.frame, skin, ghost, |f| anicraft_doc::evaluate_timeline_at(doc, tl, f, front.at)));
        } else if let (Some(p), Some(skin)) = (parent.filter(|p| p.layer == l.id), skin) {
            dl.append(parent_onion(doc, p, front, skin));
        } else {
            dl.append(anicraft_doc::evaluate_timeline(doc, &anicraft_doc::Timeline { layers: vec![l.clone()] }, local));
        }
    }
    dl
}

/// The timeline around an open symbol with its onion frames, all at its dim opacity. Markers that
/// follow the playhead reach as many frames from the parent's frame; anchored ones (which name
/// the symbol's frames) as far as they reach from the symbol's playhead.
fn parent_onion(doc: &Document, p: &crate::editing::Around, front: &Front, skin: &OnionSkin) -> DisplayList {
    let mut own = *skin;
    if skin.anchored() {
        let (first, last) = skin.range(front.frame, front.timeline.frame_count());
        own.markers = crate::onion::Markers::Relative { before: front.frame.saturating_sub(first), after: last.saturating_sub(front.frame) };
    }
    let composed = crate::onion::compose_timeline(&p.timeline, p.frame, Some(&own), |f| anicraft_doc::evaluate_timeline_at(doc, &p.timeline, f, p.at));
    // It fades as one, as the dimmed instance it replaces does: everything in a group at `dim`.
    let alpha = if p.dim.is_finite() { p.dim.clamp(0.0, 1.0) } else { 1.0 };
    let mut dl = DisplayList::default();
    dl.groups.push(anicraft_doc::Group { parent: None, alpha, blend: Default::default(), filters: Arc::from(Vec::new()), clip: None });
    dl.append(composed);
    for g in dl.groups.iter_mut().skip(1) {
        g.parent = Some(g.parent.unwrap_or(0));
    }
    for it in dl.items.iter_mut().filter(|i| i.masks.is_none()) {
        it.group = Some(it.group.unwrap_or(0));
    }
    dl
}

/// A finished image: premultiplied RGBA8, ready for a texture upload, or (`native`) an image
/// already on the GPU.
pub struct FrameImage {
    pub key: u64,
    /// The picture set it belongs to ([`set_key`]).
    pub set: u64,
    pub frame: u32,
    pub width: u32,
    pub height: u32,
    /// Empty when the picture is [`FrameImage::native`].
    pub rgba_premul: Vec<u8>,
    /// The rasterizer's own GPU image (ADR 0029), shown as it is; `None` for bytes.
    pub native: Option<NativeImage>,
    pub ms: f32,
    pub stats: RenderStats,
    pub error: Option<String>,
    /// Drawn by the rasterizer rather than the CPU oracle.
    pub gpu: bool,
    /// Why the oracle drew it although a rasterizer is set (for example "masks").
    pub fallback: Option<String>,
}

/// A picture a rasterizer keeps on the GPU. The engine stays GPU-free: only the shell, which
/// set the rasterizer, knows the concrete type (and how to show it).
pub type NativeImage = Arc<dyn std::any::Any + Send + Sync>;

/// What a [`Rasterizer`] drew.
pub enum Raster {
    /// Premultiplied RGBA8 bytes, `width × height × 4` of them.
    Premul8(Vec<u8>),
    /// A `width × height` picture on the GPU (no bytes on the CPU).
    Native { image: NativeImage, width: u32, height: u32 },
}

/// Draws a display list in place of the CPU oracle, or says why it can't (then the oracle
/// draws it).
pub type Rasterizer = Arc<dyn Fn(&DisplayList, &View) -> Result<(Raster, RenderStats), String> + Send + Sync>;

/// What onion settings add to a key: nothing when they show nothing.
fn onion_key(onion: Option<&OnionSkin>) -> u64 {
    onion.filter(|o| o.shows()).map_or(0, OnionSkin::key)
}

/// Identity of an evaluated scene: the display list depends on these and nothing else.
pub fn scene_key(state: StateId, frame: u32, onion: Option<&OnionSkin>) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (state, frame, onion_key(onion)).hash(&mut h);
    h.finish()
}

/// Identity of a **picture set** (ADR 0132): every picture of document state `state` at `view`'s
/// scale and turn, whatever the frame, the tile or the overlays. Where the view is doesn't
/// count, so every tile of a stage view is in one set, and so are the frames played at it.
pub fn set_key(state: StateId, view: &View) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (state, "set").hash(&mut h);
    for v in view.transform.m.iter().take(4) {
        v.to_bits().hash(&mut h);
    }
    h.finish()
}

/// Cache key for a scene seen through a view (a frame or a tile).
pub fn frame_key(state: StateId, frame: u32, view: &View, onion: Option<&OnionSkin>) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    state.hash(&mut h);
    frame.hash(&mut h);
    for v in view.transform.m {
        v.to_bits().hash(&mut h);
    }
    view.width.hash(&mut h);
    view.height.hash(&mut h);
    if let Some(bg) = view.background {
        [bg.r, bg.g, bg.b, bg.a].map(f32::to_bits).hash(&mut h);
    }
    onion_key(onion).hash(&mut h);
    h.finish()
}

/// A job whose `scene` is derived from the same inputs as its key.
pub fn make_job(state: StateId, doc: &Document, frame: u32, view: View, onion: Option<&OnionSkin>) -> FrameJob {
    let onion = onion.filter(|o| o.shows()).copied();
    FrameJob { key: frame_key(state, frame, &view, onion.as_ref()), raster: 0, set: set_key(state, &view), scene: scene_key(state, frame, onion.as_ref()), doc: doc.clone(), frame, view, onion, camera: false, front: None, focus: None, prepared: None, preview: false, reference: None, ghost: None }
}

/// A job for rasterizer `raster` (from [`RenderService::raster_id`]; 0 is the CPU oracle, and
/// gives [`make_job`]'s key), keyed apart from other rasterizers' pictures.
pub fn make_job_for(raster: u64, state: StateId, doc: &Document, frame: u32, view: View, onion: Option<&OnionSkin>) -> FrameJob {
    let mut j = make_job(state, doc, frame, view, onion);
    if raster != 0 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (j.key, raster).hash(&mut h);
        j.key = h.finish();
        j.raster = raster;
    }
    j
}

/// Movie frame `frame`'s display list, with what `onion` adds underneath (onion frames or Edit
/// Multiple Frames' keyframes, ADR 0047), taken from the same scene only.
pub fn display_list_with_onion(doc: &Document, frame: u32, onion: Option<&OnionSkin>) -> DisplayList {
    display_list_for(doc, frame, onion, false)
}

/// [`display_list_with_onion`], seen through the scene's camera when `camera` (ADR 0027).
pub fn display_list_for(doc: &Document, frame: u32, onion: Option<&OnionSkin>, camera: bool) -> DisplayList {
    display_list_for_ghost(doc, frame, onion, None, camera)
}

fn display_list_for_ghost(doc: &Document, frame: u32, onion: Option<&OnionSkin>, ghost: Option<&MoveGhost>, camera: bool) -> DisplayList {
    let (scene, local) = doc.locate(frame);
    crate::onion::compose_with_ghost(doc, scene, local, onion, ghost, |scene, f| if camera { evaluate_scene_camera(doc, scene, f) } else { evaluate_scene(doc, scene, f) })
}

/// Renders a job against an already evaluated scene, on the CPU oracle.
pub fn render_job_with(job: &FrameJob, dl: &DisplayList) -> FrameImage {
    render_job_by(job, dl, None)
}

/// Renders a job with `raster` when given (falling back to the oracle for what it hands back).
fn render_job_by(job: &FrameJob, dl: &DisplayList, raster: Option<&Rasterizer>) -> FrameImage {
    let t0 = Instant::now();
    let mut fallback = None;
    if let Some(r) = raster {
        // Last-resort guard: a renderer bug must not take the editor down with it.
        let (w, h) = (job.view.width, job.view.height);
        let done = |rgba_premul: Vec<u8>, native: Option<NativeImage>, stats: RenderStats| {
            let ms = t0.elapsed().as_secs_f32() * 1000.0;
            FrameImage { key: job.key, set: job.set, frame: job.frame, width: w, height: h, rgba_premul, native, ms, stats, error: None, gpu: true, fallback: None }
        };
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| r(dl, &job.view))) {
            Ok(Ok((Raster::Premul8(rgba), stats))) if rgba.len() == w as usize * h as usize * 4 => return done(rgba, None, stats),
            Ok(Ok((Raster::Native { image, width, height }, stats))) if (width, height) == (w, h) => return done(Vec::new(), Some(image), stats),
            Ok(Ok(_)) => fallback = Some("the GPU returned a wrong-sized image".to_string()),
            Ok(Err(why)) => fallback = Some(why),
            Err(_) => fallback = Some("the GPU renderer failed".to_string()),
        }
    }
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| render(dl, &job.view)));
    let (rgba, stats, error) = match out {
        Ok(Ok((pm, stats))) => (pm.to_premul_rgba8(), stats, None),
        Ok(Err(e)) => (Vec::new(), RenderStats::default(), Some(e.to_string())),
        Err(_) => (Vec::new(), RenderStats::default(), Some("the renderer failed on this frame".into())),
    };
    let (width, height) = if error.is_none() { (job.view.width, job.view.height) } else { (0, 0) };
    FrameImage { key: job.key, set: job.set, frame: job.frame, width, height, rgba_premul: rgba, native: None, ms: t0.elapsed().as_secs_f32() * 1000.0, stats, error, gpu: false, fallback }
}

/// Renders a job synchronously, evaluating its scene.
pub fn render_job(job: &FrameJob) -> FrameImage {
    render_job_with(job, &job.display_list())
}

/// Renders a batch: one scene evaluation per distinct `scene`, then all images in parallel.
pub fn render_batch(jobs: &[FrameJob]) -> Vec<FrameImage> {
    render_batch_by(jobs, &RasterSlot::default())
}

/// Evaluated scenes by [`FrameJob::scene`].
type Scenes = HashMap<u64, Arc<DisplayList>>;

/// [`render_batch`] with the service's rasterizer for the jobs made for it.
fn render_batch_by(jobs: &[FrameJob], slot: &RasterSlot) -> Vec<FrameImage> {
    render_batch_from(jobs, slot, &Scenes::new()).0
}

/// [`render_batch_by`], taking the scenes it needs from `known` when they are there (the pass
/// before: a view and the look-ahead around it are several passes of one scene). The pictures,
/// and this batch's scenes for the next.
fn render_batch_from(jobs: &[FrameJob], slot: &RasterSlot, known: &Scenes) -> (Vec<FrameImage>, Scenes) {
    let scenes = batch_scenes(jobs, known);
    let imgs = jobs.par_iter().map(|j| render_tile(j, slot, &scenes)).collect();
    (imgs, scenes)
}

/// One evaluated scene per distinct [`FrameJob::scene`]: from `known` when it is there, the
/// job's prepared list (ADR 0092's Array preview) or else evaluated now.
fn batch_scenes(jobs: &[FrameJob], known: &Scenes) -> Scenes {
    let mut scenes = Scenes::new();
    for j in jobs {
        scenes.entry(j.scene).or_insert_with(|| known.get(&j.scene).cloned().or_else(|| j.prepared.clone()).unwrap_or_else(|| Arc::new(j.display_list())));
    }
    scenes
}

fn render_tile(job: &FrameJob, slot: &RasterSlot, scenes: &Scenes) -> FrameImage {
    // A job made for another rasterizer (queued before a switch) is drawn by the oracle.
    let raster = slot.raster.as_ref().filter(|_| job.raster != 0 && job.raster == slot.id);
    match scenes.get(&job.scene) {
        Some(dl) => render_job_by(job, dl, raster),
        None => render_job_by(job, &job.display_list(), raster),
    }
}

/// The rasterizer in use and its id (0 and `None`: the oracle).
#[derive(Clone, Default)]
struct RasterSlot {
    id: u64,
    raster: Option<Rasterizer>,
}

/// LRU cache of finished images, bounded by bytes: those in memory, and (apart) those a
/// rasterizer keeps on the GPU, counted at 4 bytes a pixel.
pub struct FrameCache {
    map: HashMap<u64, (Arc<FrameImage>, u64)>,
    preview_keys: HashSet<u64>,
    preview_images: HashSet<u64>,
    tick: u64,
    bytes: usize,
    native_bytes: usize,
    pub budget_bytes: usize,
    pub native_budget_bytes: usize,
    pub hits: u64,
    pub misses: u64,
    /// How many times the cache was cleared: a picture whose drawing began before a clear
    /// belongs to the document that was put aside, and is not kept.
    cleared: u64,
    /// The picture sets kept, the one on screen first (ADR 0132); empty until
    /// [`FrameCache::show`] is first called, and then every set is kept.
    recent: VecDeque<u64>,
}

/// Picture sets the cache keeps: the one on screen and the one before it, so undo then redo,
/// or a zoom there and back, finds its pictures.
pub const KEEP_SETS: usize = 2;

/// `(bytes in memory, bytes on the GPU)` an image holds.
fn cost(img: &FrameImage) -> (usize, usize) {
    let gpu = if img.native.is_some() { img.width as usize * img.height as usize * 4 } else { 0 };
    (img.rgba_premul.len() + std::mem::size_of::<FrameImage>(), gpu)
}

impl FrameCache {
    pub fn new(budget_bytes: usize) -> Self {
        FrameCache { map: HashMap::new(), preview_keys: HashSet::new(), preview_images: HashSet::new(), tick: 0, bytes: 0, native_bytes: 0, budget_bytes, native_budget_bytes: DEFAULT_NATIVE_CACHE_BYTES, hits: 0, misses: 0, cleared: 0, recent: VecDeque::new() }
    }
    pub fn get(&mut self, key: u64) -> Option<Arc<FrameImage>> {
        self.tick += 1;
        let tick = self.tick;
        match self.map.get_mut(&key) {
            Some((img, t)) => {
                *t = tick;
                self.hits += 1;
                Some(img.clone())
            }
            None => {
                self.misses += 1;
                None
            }
        }
    }
    pub fn contains(&self, key: u64) -> bool {
        self.map.contains_key(&key)
    }
    /// The stage shows picture set `set` from now on: it and the set shown before it are kept,
    /// and the pictures of every other set go. How many went.
    pub fn show(&mut self, set: u64) -> usize {
        if self.recent.front() == Some(&set) {
            return 0;
        }
        // Shown again (undo then redo): it moves to the front and nothing goes.
        if let Some(at) = self.recent.iter().position(|s| *s == set) {
            self.recent.remove(at);
            self.recent.push_front(set);
            return 0;
        }
        self.recent.push_front(set);
        self.recent.truncate(KEEP_SETS);
        let gone: Vec<u64> = self.map.iter().filter(|(_, (i, _))| !self.recent.contains(&i.set)).map(|(&k, _)| k).collect();
        for k in &gone {
            self.remove(*k);
        }
        gone.len()
    }

    /// Whether pictures of `set` are kept (all are until a set is shown).
    pub fn keeps(&self, set: u64) -> bool {
        self.recent.is_empty() || self.recent.contains(&set)
    }

    pub fn insert(&mut self, img: Arc<FrameImage>) {
        // Drawn for a set that is no longer kept (it finished late): nobody will ask for it.
        if !self.keeps(img.set) {
            return;
        }
        self.tick += 1;
        let (cpu, gpu) = cost(&img);
        if let Some((old, _)) = self.map.insert(img.key, (img, self.tick)) {
            self.forget(&old);
        }
        self.bytes += cpu;
        self.native_bytes += gpu;
        loop {
            // Evict the least recently used image of the kind that is over its budget.
            let over_gpu = self.native_bytes > self.native_budget_bytes;
            if !(over_gpu || self.bytes > self.budget_bytes) || self.map.len() <= 1 {
                break;
            }
            let victim = self.map.iter().filter(|(_, (i, _))| !over_gpu || i.native.is_some()).min_by_key(|(_, (_, t))| *t).map(|(&k, _)| k);
            let Some(victim) = victim else { break };
            self.remove(victim);
        }
    }

    fn accepts(&self, job: &FrameJob) -> bool {
        !job.preview || self.preview_keys.contains(&job.key)
    }

    /// Whether the worker should still draw `job`, which it took when the cache had been
    /// cleared `cleared` times: not after another clear, nor a superseded preview tile, nor a
    /// picture of a set that is no longer kept, nor one already there.
    fn needs_render(&self, cleared: u64, job: &FrameJob) -> bool {
        cleared == self.cleared && self.accepts(job) && self.keeps(job.set) && !self.contains(job.key)
    }

    fn insert_job(&mut self, job: &FrameJob, img: Arc<FrameImage>) {
        if !self.accepts(job) {
            return;
        }
        self.insert(img);
        if job.preview && self.contains(job.key) {
            self.preview_images.insert(job.key);
        }
        if !job.preview {
            self.preview_images.remove(&job.key);
        }
    }

    /// Inserts `images` (in the order of `jobs`, possibly fewer) unless the cache was cleared
    /// since `cleared` was read.
    fn insert_batch(&mut self, cleared: u64, jobs: &[FrameJob], images: impl IntoIterator<Item = Arc<FrameImage>>) {
        if cleared == self.cleared {
            for (job, img) in jobs.iter().zip(images) {
                self.insert_job(job, img);
            }
        }
    }

    fn prepare_preview(&mut self, keys: &[u64]) -> bool {
        if keys.len() == self.preview_keys.len() && keys.iter().all(|key| self.preview_keys.contains(key)) {
            return false;
        }
        self.preview_keys.clear();
        self.preview_keys.extend(keys.iter().copied());
        let stale: Vec<_> = self.preview_images.difference(&self.preview_keys).copied().collect();
        for key in stale {
            self.remove(key);
        }
        true
    }

    fn remove(&mut self, key: u64) {
        self.preview_images.remove(&key);
        if let Some((old, _)) = self.map.remove(&key) {
            self.forget(&old);
        }
    }

    fn forget(&mut self, img: &FrameImage) {
        let (cpu, gpu) = cost(img);
        self.bytes = self.bytes.saturating_sub(cpu);
        self.native_bytes = self.native_bytes.saturating_sub(gpu);
    }
    /// Forgets every picture (the document they show is no longer on screen, ADR 0112).
    pub fn clear(&mut self) {
        self.map.clear();
        self.preview_images.clear();
        self.preview_keys.clear();
        self.bytes = 0;
        self.native_bytes = 0;
        self.cleared += 1;
        self.recent.clear();
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    pub fn bytes(&self) -> usize {
        self.bytes
    }
    /// Bytes of the images kept on the GPU.
    pub fn native_bytes(&self) -> usize {
        self.native_bytes
    }
}

#[derive(Default)]
struct Queue {
    /// What the screen needs now (replaced by each new batch).
    urgent: VecDeque<FrameJob>,
    /// Look-ahead: margin tiles and upcoming playback frames (replaced wholesale).
    prefetch: VecDeque<FrameJob>,
    busy: HashSet<u64>,
    shutdown: bool,
}

struct Shared {
    queue: Mutex<Queue>,
    raster: Mutex<RasterSlot>,
    wake: Condvar,
    cache: Mutex<FrameCache>,
    notify: Option<Box<dyn Fn() + Send + Sync>>,
    /// The scene last evaluated on the caller's thread (no render thread): the frames a view
    /// takes to fill in share it.
    scene: Mutex<Option<(u64, Arc<DisplayList>)>>,
}

/// Default image-cache budget.
pub const DEFAULT_CACHE_BYTES: usize = 768 * 1024 * 1024;
/// Default budget for pictures a rasterizer keeps on the GPU (graphics memory is scarcer).
pub const DEFAULT_NATIVE_CACHE_BYTES: usize = 384 * 1024 * 1024;
/// Most jobs the worker renders in one parallel pass.
const BATCH: usize = 32;

/// Most look-ahead jobs in one pass: one per thread, so a pass takes about as long as one
/// picture and what the screen asks for meanwhile starts that soon.
pub fn lookahead_batch() -> usize {
    rayon::current_num_threads().clamp(1, BATCH)
}

/// A render thread plus its cache.
pub struct RenderService {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl RenderService {
    /// Starts the worker. `notify` runs on the worker after each finished batch (the UI passes
    /// "request a repaint"). If no thread can be spawned, requests render synchronously.
    pub fn new(cache_bytes: usize, notify: Option<Box<dyn Fn() + Send + Sync>>) -> RenderService {
        let shared = Self::shared(cache_bytes, notify);
        let s = shared.clone();
        let worker = std::thread::Builder::new().name("anicraft-render".into()).spawn(move || worker_loop(&s)).ok();
        RenderService { shared, worker }
    }

    /// A service with no render thread, as in the browser (ADR 0036): requests draw on the
    /// caller's thread. On builds that have threads, this is how that way of working is
    /// measured and tested.
    pub fn without_thread(cache_bytes: usize) -> RenderService {
        RenderService { shared: Self::shared(cache_bytes, None), worker: None }
    }

    fn shared(cache_bytes: usize, notify: Option<Box<dyn Fn() + Send + Sync>>) -> Arc<Shared> {
        Arc::new(Shared { queue: Mutex::new(Queue::default()), raster: Mutex::new(RasterSlot::default()), wake: Condvar::new(), cache: Mutex::new(FrameCache::new(cache_bytes)), notify, scene: Mutex::new(None) })
    }

    /// Whether pictures are drawn on a render thread (not in the browser).
    pub fn has_thread(&self) -> bool {
        self.worker.is_some()
    }

    /// The stage shows picture set `set` (a job's [`FrameJob::set`]) from now on: the cache
    /// keeps it and the set before it and lets the rest go (ADR 0132). Cheap when nothing
    /// changed, so the stage calls it every frame.
    pub fn show(&self, set: u64) {
        self.cache().show(set);
    }

    fn cache(&self) -> std::sync::MutexGuard<'_, FrameCache> {
        self.shared.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn queue(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.shared.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn slot(&self) -> RasterSlot {
        self.shared.raster.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Draws with `raster` from now on (`None`: the CPU oracle). Pictures are keyed by who drew
    /// them, so the stage keeps showing the previous ones as placeholders until the new ones
    /// arrive, and switching back finds the oracle's pictures still cached.
    pub fn set_rasterizer(&self, raster: Option<Rasterizer>) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let mut s = self.shared.raster.lock().unwrap_or_else(PoisonError::into_inner);
        s.id = if raster.is_some() { NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) } else { 0 };
        s.raster = raster;
    }

    /// Whether a rasterizer is set.
    pub fn has_rasterizer(&self) -> bool {
        self.slot().raster.is_some()
    }

    /// The rasterizer in use (0: the CPU oracle), for [`make_job_for`].
    pub fn raster_id(&self) -> u64 {
        self.slot().id
    }

    /// A job for the rasterizer in use ([`make_job_for`] with [`RenderService::raster_id`]).
    pub fn job(&self, state: StateId, doc: &Document, frame: u32, view: View, onion: Option<&OnionSkin>) -> FrameJob {
        make_job_for(self.raster_id(), state, doc, frame, view, onion)
    }

    /// Keep exact tiles of the current preview. Superseded results that finish on the worker
    /// are discarded, while unchanged tile keys and regular document renders stay reusable.
    pub fn prepare_preview(&self, keys: &[u64]) {
        let changed = self.cache().prepare_preview(keys);
        if changed && self.worker.is_some() {
            self.queue().urgent.retain(|job| !job.preview || keys.contains(&job.key));
        }
    }

    /// Images that are ready, in order; the missing ones become the new urgent batch
    /// (replacing any older pending batch).
    pub fn request_batch(&self, jobs: Vec<FrameJob>) -> Vec<Option<Arc<FrameImage>>> {
        self.request_some(jobs, None)
    }

    /// [`RenderService::request_batch`] for moving around a picture (a pan, a zoom that has
    /// come to rest): with no render thread, drawing stops once `budget` is spent (after at
    /// least one picture), and the rest come back `None` to be asked for again next frame, in
    /// the order given. With a render thread nothing is drawn here and the budget is not used.
    pub fn request_batch_within(&self, jobs: Vec<FrameJob>, budget: std::time::Duration) -> Vec<Option<Arc<FrameImage>>> {
        self.request_some(jobs, Some(budget))
    }

    fn request_some(&self, jobs: Vec<FrameJob>, budget: Option<std::time::Duration>) -> Vec<Option<Arc<FrameImage>>> {
        let mut out = Vec::with_capacity(jobs.len());
        let mut missing = Vec::new();
        let cleared = {
            let mut cache = self.cache();
            for j in jobs {
                match cache.get(j.key) {
                    Some(img) => out.push(Some(img)),
                    None => {
                        out.push(None);
                        missing.push(j);
                    }
                }
            }
            cache.cleared
        };
        if missing.is_empty() {
            return out;
        }
        if self.worker.is_none() {
            // No thread available: render here, so the caller still gets pictures.
            let imgs: Vec<Arc<FrameImage>> = match budget {
                None => render_batch_by(&missing, &self.slot()).into_iter().map(Arc::new).collect(),
                Some(budget) => self.render_within(&missing, budget),
            };
            self.cache().insert_batch(cleared, &missing, imgs.iter().cloned());
            // In order: the ones the budget left out stay `None`.
            let mut it = imgs.into_iter();
            for slot in out.iter_mut().filter(|s| s.is_none()) {
                *slot = it.next();
            }
            return out;
        }
        let mut q = self.queue();
        if cleared != self.cache().cleared {
            return out;
        }
        let busy = q.busy.clone();
        q.urgent = missing.into_iter().filter(|j| !busy.contains(&j.key)).collect();
        if !q.urgent.is_empty() {
            self.shared.wake.notify_one();
        }
        out
    }

    /// The first of `jobs`, one after another on this thread, until `budget` is spent (always
    /// at least one). Their scene is evaluated once and kept for the next call.
    fn render_within(&self, jobs: &[FrameJob], budget: std::time::Duration) -> Vec<Arc<FrameImage>> {
        let started = Instant::now();
        let slot = self.slot();
        let mut out = Vec::new();
        for j in jobs {
            if !out.is_empty() && started.elapsed() >= budget {
                break;
            }
            let dl = {
                let mut memo = self.shared.scene.lock().unwrap_or_else(PoisonError::into_inner);
                match memo.as_ref().filter(|(k, _)| *k == j.scene) {
                    Some((_, dl)) => dl.clone(),
                    None => {
                        let dl = Arc::new(j.display_list());
                        *memo = Some((j.scene, dl.clone()));
                        dl
                    }
                }
            };
            let raster = slot.raster.as_ref().filter(|_| j.raster != 0 && j.raster == slot.id);
            out.push(Arc::new(render_job_by(j, &dl, raster)));
        }
        out
    }

    /// Single-image form of [`RenderService::request_batch`].
    pub fn request(&self, job: FrameJob) -> Option<Arc<FrameImage>> {
        self.request_batch(vec![job]).into_iter().next().flatten()
    }

    /// Read a finished image without scheduling work or replacing the urgent batch.
    pub fn cached(&self, key: u64) -> Option<Arc<FrameImage>> {
        self.cache().get(key)
    }

    /// Renders on the calling thread (one scene evaluation, tiles in parallel) and caches the
    /// results: for edits, where showing the change in this frame matters most.
    pub fn render_now_batch(&self, jobs: Vec<FrameJob>) -> Vec<Arc<FrameImage>> {
        let (mut out, missing, cleared): (Vec<Option<Arc<FrameImage>>>, Vec<FrameJob>, u64) = {
            let mut cache = self.cache();
            let mut missing = Vec::new();
            let out = jobs
                .into_iter()
                .map(|j| {
                    let hit = cache.get(j.key);
                    if hit.is_none() {
                        missing.push(j);
                    }
                    hit
                })
                .collect();
            (out, missing, cache.cleared)
        };
        let fresh: Vec<Arc<FrameImage>> = render_batch_by(&missing, &self.slot()).into_iter().map(Arc::new).collect();
        self.cache().insert_batch(cleared, &missing, fresh.iter().cloned());
        let mut it = fresh.into_iter();
        for slot in out.iter_mut().filter(|s| s.is_none()) {
            *slot = it.next();
        }
        out.into_iter().flatten().collect()
    }

    /// Single-image form of [`RenderService::render_now_batch`].
    pub fn render_now(&self, job: FrameJob) -> Arc<FrameImage> {
        let (key, set) = (job.key, job.set);
        let frame = job.frame;
        self.render_now_batch(vec![job]).into_iter().next().unwrap_or_else(|| {
            Arc::new(FrameImage { key, set, frame, width: 0, height: 0, rgba_premul: Vec::new(), native: None, ms: 0.0, stats: RenderStats::default(), error: Some("render failed".into()), gpu: false, fallback: None })
        })
    }

    /// Replaces the look-ahead queue (images already cached are skipped).
    pub fn prefetch(&self, jobs: Vec<FrameJob>) {
        if self.worker.is_none() {
            return;
        }
        let (jobs, cleared): (VecDeque<FrameJob>, u64) = {
            let cache = self.cache();
            (jobs.into_iter().filter(|j| !cache.contains(j.key)).collect(), cache.cleared)
        };
        let mut q = self.queue();
        if cleared != self.cache().cleared {
            return;
        }
        q.prefetch = jobs;
        if !q.prefetch.is_empty() {
            self.shared.wake.notify_one();
        }
    }

    /// Whether the worker has queued or in-flight work.
    pub fn busy(&self) -> bool {
        let q = self.queue();
        !q.busy.is_empty() || !q.urgent.is_empty() || !q.prefetch.is_empty()
    }

    /// Forgets every finished picture, in memory and on the GPU: an editor showing another
    /// document calls it, so the one put aside keeps no pictures (ADR 0112).
    ///
    /// Work still waiting is dropped, and a batch the worker is drawing right now is thrown
    /// away when it finishes (it began before the clear), so nothing of that document comes
    /// back into the cache afterwards.
    pub fn forget_pictures(&self) {
        {
            // The cache is cleared while the queue is held, so the worker takes a batch either
            // before the clear (and sees the older count, throwing the batch away) or after it
            // (and finds the queue empty). Lock order: queue, then cache.
            let mut q = self.queue();
            q.urgent.clear();
            q.prefetch.clear();
            self.cache().clear();
        }
        *self.shared.scene.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// `(images, bytes, hits, misses)`.
    pub fn cache_stats(&self) -> (usize, usize, u64, u64) {
        let c = self.cache();
        (c.len(), c.bytes(), c.hits, c.misses)
    }

    /// Blocks until `key` is rendered (tests, headless tools). Times out after `ms`.
    pub fn wait_for(&self, key: u64, ms: u64) -> Option<Arc<FrameImage>> {
        let deadline = Instant::now() + std::time::Duration::from_millis(ms);
        while Instant::now() < deadline {
            if let Some(img) = self.cached(key) {
                return Some(img);
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        None
    }
}

impl Drop for RenderService {
    fn drop(&mut self) {
        {
            let mut q = self.queue();
            q.shutdown = true;
            q.urgent.clear();
            q.prefetch.clear();
        }
        self.shared.wake.notify_all();
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

/// Draws one tile of a worker batch and publishes it at once, unless the cache no longer wants
/// it (cleared since the batch was taken, a superseded preview tile, a set that went).
fn render_worker_tile(s: &Shared, cleared: u64, job: &FrameJob, slot: &RasterSlot, scenes: &Scenes) {
    // The preview can be replaced while an older batch evaluates the scene or works through
    // its tiles. Skip tiles that have not reached rasterization.
    if !s.cache.lock().unwrap_or_else(PoisonError::into_inner).needs_render(cleared, job) {
        return;
    }
    let image = Arc::new(render_tile(job, slot, scenes));
    // Publish each tile as it finishes, so a discarded native image is dropped immediately
    // instead of waiting for the rest of the parallel batch.
    let mut cache = s.cache.lock().unwrap_or_else(PoisonError::into_inner);
    if cache.cleared == cleared {
        cache.insert_job(job, image);
    }
}

fn worker_loop(s: &Shared) {
    // The scenes of the pass before, for the passes of one view.
    let mut scenes = Scenes::new();
    loop {
        // Take a whole batch: urgent first, topped up with prefetch work.
        let (jobs, cleared): (Vec<FrameJob>, u64) = {
            let mut q = s.queue.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if q.shutdown {
                    return;
                }
                if !q.urgent.is_empty() || !q.prefetch.is_empty() {
                    // What the screen needs, alone: a visible tile never waits for look-ahead
                    // drawn in the same pass. Look-ahead goes in short passes, so the next
                    // urgent batch starts soon (ADR 0132).
                    let urgent = !q.urgent.is_empty();
                    let most = if urgent { BATCH } else { lookahead_batch() };
                    let mut batch = Vec::new();
                    while batch.len() < most {
                        let Some(j) = (if urgent { q.urgent.pop_front() } else { q.prefetch.pop_front() }) else { break };
                        batch.push(j);
                    }
                    for j in &batch {
                        q.busy.insert(j.key);
                    }
                    // Read while the queue is held, as `forget_pictures` clears the cache: a
                    // batch taken before a clear is always seen as older than it.
                    let cleared = s.cache.lock().unwrap_or_else(PoisonError::into_inner).cleared;
                    break (batch, cleared);
                }
                q = s.wake.wait(q).unwrap_or_else(PoisonError::into_inner);
            }
        };
        let todo: Vec<FrameJob> = {
            let cache = s.cache.lock().unwrap_or_else(PoisonError::into_inner);
            // Use the generation captured at dequeue, even if the preview wants the key again.
            jobs.iter().filter(|j| cache.needs_render(cleared, j)).cloned().collect()
        };
        let slot = s.raster.lock().unwrap_or_else(PoisonError::into_inner).clone();
        // Cleared meanwhile (`forget_pictures`): the tiles show a document put aside and are
        // not kept (`render_worker_tile`).
        scenes = batch_scenes(&todo, &scenes);
        todo.par_iter().for_each(|job| render_worker_tile(s, cleared, job, &slot, &scenes));
        {
            let mut q = s.queue.lock().unwrap_or_else(PoisonError::into_inner);
            for j in &jobs {
                q.busy.remove(&j.key);
            }
            // Nothing more to draw: an idle worker holds no document's scene.
            if q.urgent.is_empty() && q.prefetch.is_empty() {
                scenes.clear();
            }
        }
        if let Some(n) = &s.notify {
            n();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anicraft_doc::sample;
    use anicraft_geom::Affine;

    fn job(doc: &Document, state: u64, frame: u32) -> FrameJob {
        let view = View { transform: Affine::scale(0.25, 0.25), width: 320, height: 180, background: Some(doc.stage.background) };
        make_job(state, doc, frame, view, None)
    }

    #[test]
    fn superseded_preview_tiles_are_removed_and_late_results_are_discarded() {
        let document = Document::default();
        let stable = job(&document, 0, 0);
        let first = job(&document, 1, 0).preview_tile(true);
        let second = job(&document, 2, 0).preview_tile(true);
        let mut cache = FrameCache::new(DEFAULT_CACHE_BYTES);
        let raster = |job: &FrameJob| Arc::new(render_job(job));
        cache.insert_job(&stable, raster(&stable));
        cache.prepare_preview(&[first.key]);
        let fake_native_texture = Arc::new(());
        let released = Arc::downgrade(&fake_native_texture);
        let mut native_frame = render_job(&first);
        native_frame.native = Some(fake_native_texture);
        native_frame.rgba_premul.clear();
        let late = Arc::new(native_frame);
        cache.insert_job(&first, late.clone());
        assert!(cache.contains(first.key));
        assert!(cache.native_bytes > 0);
        cache.prepare_preview(&[second.key]);
        assert_eq!(cache.native_bytes, 0);
        assert!(released.upgrade().is_some(), "a holder can still present the old tile");
        cache.insert_job(&first, late);
        assert!(released.upgrade().is_none(), "late native results release their texture");
        cache.insert_job(&second, raster(&second));
        assert!(!cache.contains(first.key));
        assert!(cache.contains(second.key) && cache.contains(stable.key));
        cache.prepare_preview(&[]);
        assert_eq!(cache.len(), 1);
        assert!(cache.contains(stable.key));
    }

    #[test]
    fn a_superseded_preview_tile_skips_rasterization_even_after_batch_preparation() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let service = RenderService::new(DEFAULT_CACHE_BYTES, None);
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = calls.clone();
        service.set_rasterizer(Some(Arc::new(move |_, view| {
            counted.fetch_add(1, Ordering::Relaxed);
            Ok((Raster::Native { image: Arc::new(()), width: view.width, height: view.height }, RenderStats::default()))
        })));
        let doc = Document::default();
        let view = job(&doc, 0, 0).view;
        let old = service.job(1, &doc, 0, view, None).preview_tile(true);
        let new = service.job(2, &doc, 0, view, None).preview_tile(true);
        service.prepare_preview(&[old.key]);
        let generation = service.cache().cleared;
        let scenes = batch_scenes(&[old.clone(), new.clone()], &Scenes::new());
        service.prepare_preview(&[new.key]);
        let slot = service.slot();
        render_worker_tile(&service.shared, generation, &old, &slot, &scenes);
        render_worker_tile(&service.shared, generation, &new, &slot, &scenes);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert!(service.cached(old.key).is_none());
        assert!(service.cached(new.key).unwrap().native.is_some());
        service.prepare_preview(&[]);
        assert_eq!(service.cache().native_bytes(), 0);
    }

    #[test]
    fn filter_budget_fallback_draws_the_authored_high_quality_stack() {
        use serde_json::json;
        let mut session = crate::Session::default();
        session.execute("draw.rect", &json!({"x": 8, "y": 8, "w": 18, "h": 14, "fill": "#a60c32"})).unwrap();
        session.execute("modify.convert_to_symbol", &json!({"name": "Filtered", "kind": "movie_clip"})).unwrap();
        let filters = |quality| json!({"filters": [
            {"type": "drop_shadow", "color": "#233385", "blur_x": 10, "blur_y": 7, "quality": quality},
            {"type": "glow", "color": "#e58c1f", "blur_x": 12, "blur_y": 9, "quality": quality}
        ]});
        let view = View { transform: Affine::IDENTITY, width: 50, height: 50, background: None };
        session.execute("element.set_filters", &filters(1)).unwrap();
        let low = render_job(&make_job(session.state, &session.doc, 0, view, None));
        session.execute("element.set_filters", &filters(3)).unwrap();
        let svc = RenderService::new(64 << 20, None);
        svc.set_rasterizer(Some(Arc::new(|_, _| Err("filtered scratch budget exceeded".into()))));
        let fallback = svc.render_now(svc.job(session.state, &session.doc, 0, view, None));
        let oracle = render_job(&make_job(session.state, &session.doc, 0, view, None));
        assert!(!fallback.gpu && fallback.error.is_none());
        assert_eq!(fallback.fallback.as_deref(), Some("filtered scratch budget exceeded"));
        assert_eq!(fallback.rgba_premul, oracle.rgba_premul);
        assert_ne!(fallback.rgba_premul, low.rgba_premul, "the oracle still uses three blur passes");
    }

    #[test]
    fn forgetting_a_document_discards_its_in_flight_preview_even_if_the_key_is_wanted_again() {
        use std::sync::mpsc;
        use std::time::Duration;
        let service = RenderService::new(DEFAULT_CACHE_BYTES, None);
        let (entered, wait_for_render) = mpsc::sync_channel(1);
        let (release, wait_for_release) = mpsc::channel();
        let wait_for_release = Mutex::new(wait_for_release);
        service.set_rasterizer(Some(Arc::new(move |_, view| {
            let _ = entered.try_send(());
            let _ = wait_for_release.lock().unwrap().recv_timeout(Duration::from_secs(3));
            Ok((Raster::Premul8(vec![0; (view.width * view.height * 4) as usize]), RenderStats::default()))
        })));
        let document = Document::default();
        let view = job(&document, 0, 0).view;
        let discarded = service.job(0, &document, 0, view, None).preview_tile(true);
        service.prepare_preview(&[discarded.key]);
        assert!(service.request(discarded.clone()).is_none());
        wait_for_render.recv_timeout(Duration::from_secs(3)).unwrap();
        service.forget_pictures();
        // Returning to the same preview makes its key eligible again. Only the generation
        // check can prevent the old raster from publishing after the clear.
        service.prepare_preview(&[discarded.key]);
        release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while service.busy() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!service.busy());
        assert!(service.cached(discarded.key).is_none());

        release.send(()).unwrap();
        assert!(service.request(discarded.clone()).is_none());
        assert!(service.wait_for(discarded.key, 3_000).is_some());
    }

    #[test]
    fn focused_stage_picture_keeps_surrounding_layer_masks_without_onion_skin() {
        use serde_json::json;
        let mut s = crate::Session::default();
        let artwork = s.layer;
        s.execute("draw.rect", &json!({"x": 0, "y": 0, "w": 80, "h": 40})).unwrap();
        let masked = s.selection.ids().next().unwrap();
        s.execute("layer.new", &json!({})).unwrap();
        let mask_layer = s.layer;
        s.execute("draw.rect", &json!({"x": 0, "y": 0, "w": 40, "h": 40})).unwrap();
        s.execute("layer.set_properties", &json!({"layer": mask_layer.0, "type": "mask", "mask": "alpha"})).unwrap();
        s.execute("layer.set_properties", &json!({"layer": artwork.0, "type": "masked"})).unwrap();
        s.execute("layer.new", &json!({})).unwrap();
        s.execute("draw.rect", &json!({"x": 100, "y": 0, "w": 40, "h": 40})).unwrap();
        let focus = s.selection.ids().next().unwrap();
        let open = s.timeline().layers.iter().find(|l| l.id == s.layer).unwrap().clone();
        let front = Front {
            layer: s.layer,
            timeline: anicraft_doc::Timeline { layers: vec![open] },
            frame: 0,
            at: Affine::IDENTITY,
            parent: None,
        };
        let plain = job(&s.doc, s.state, 0).inside(Some(Arc::new(front)));
        let focused = plain.clone().dim_around(Some(Arc::from([focus])));
        let clip = |list: &DisplayList| list.items.iter().find(|i| i.element == masked).unwrap().clip;
        let plain_list = plain.display_list();
        let focused_list = focused.display_list();
        assert_eq!(plain_list.clip_mode(clip(&plain_list).unwrap()), anicraft_doc::MaskMode::Alpha);
        assert_eq!(focused_list.clip_mode(clip(&focused_list).unwrap()), anicraft_doc::MaskMode::Alpha);
    }

    #[test]
    fn array_focus_dims_unrelated_artwork_in_a_shared_layer_group() {
        use serde_json::json;
        let mut session = crate::Session::default();
        session.execute("draw.rect", &json!({"x": 20, "y": 20, "w": 60, "h": 60, "fill": "#0000ff", "stroke": null})).unwrap();
        let unrelated = session.selection.first().unwrap().1;
        session.execute("draw.rect", &json!({"x": 160, "y": 20, "w": 60, "h": 60, "fill": "#ff0000", "stroke": null})).unwrap();
        session.execute("modify.convert_to_symbol", &json!({"name": "Source"})).unwrap();
        session.execute("layer.set_opacity", &json!({"opacity": 60})).unwrap();
        session.preview_array(&json!({"count": 3, "dx": 75})).unwrap();
        let mut ids: Vec<_> = session.selection.ids().collect();
        ids.sort_unstable();
        let preview = session.doc.clone();
        let plain = job(&preview, session.state, 0);
        let dimmed = plain.clone().dim_around(Some(Arc::from(ids.clone())));
        assert_ne!((plain.key, plain.scene), (dimmed.key, dimmed.scene));
        let plain_list = plain.display_list();
        let dimmed_list = dimmed.display_list();
        let opacity = |list: &DisplayList, id| {
            let item = list.items.iter().find(|item| item.element == id).unwrap();
            list.effective_alpha(item)
        };
        assert!(opacity(&dimmed_list, unrelated) < opacity(&plain_list, unrelated) * 0.5);
        for id in ids {
            assert_eq!(opacity(&dimmed_list, id), opacity(&plain_list, id));
        }
        assert!(session.doc == preview && session.array_preview_active());
    }

    #[test]
    fn array_focus_foregrounds_preview_without_changing_baked_or_export_pixels() {
        use serde_json::json;
        let mut s = crate::Session::default();
        s.execute("draw.rect", &json!({"x": 10, "y": 10, "w": 40, "h": 40, "fill": "#ff0000", "stroke": null})).unwrap();
        s.execute("modify.convert_to_symbol", &json!({"name": "Source"})).unwrap();
        let (_, source) = s.selection.first().unwrap();
        s.execute("draw.rect", &json!({"x": 20, "y": 20, "w": 80, "h": 40, "fill": "#0000ff", "stroke": null})).unwrap();
        let (_, cover) = s.selection.first().unwrap();
        s.select_only([source]);
        s.preview_array(&json!({"count": 2, "dx": 45})).unwrap();
        let ids: Vec<_> = s.selection.ids().collect();
        let view = View { transform: Affine::IDENTITY, width: 112, height: 66, background: Some(s.doc.stage.background) };
        let plain = make_job(s.state, &s.doc, 0, view, None);
        let focused = plain.clone().dim_around(Some(Arc::from(ids.clone())));
        let order = |job: &FrameJob| job.display_list().items.iter().map(|item| item.element).collect::<Vec<_>>();
        assert_eq!(order(&plain), [ids[0], ids[1], cover]);
        assert_eq!(order(&focused), [cover, ids[0], ids[1]]);
        let ordinary = render_job(&plain).rgba_premul;
        let foreground = render_job(&focused).rgba_premul;
        for x in [30, 70] {
            let at = (30 * 112 + x) * 4;
            assert_eq!(&ordinary[at..at + 4], &[0, 0, 255, 255]);
            assert_eq!(&foreground[at..at + 4], &[255, 0, 0, 255]);
        }
        s.finish_array_preview(true);
        let exported = render(&anicraft_doc::evaluate(&s.doc, 0), &view).unwrap().0.to_premul_rgba8();
        assert_eq!(exported, ordinary);
    }

    #[test]
    fn worker_matches_synchronous_render() {
        let doc = sample::demo();
        let svc = RenderService::new(64 << 20, None);
        let j = job(&doc, 1, 9);
        let direct = render_job(&j);
        assert!(svc.request(j.clone()).is_none(), "first request is queued");
        let img = svc.wait_for(j.key, 10_000).unwrap();
        assert_eq!(img.rgba_premul, direct.rgba_premul);
        // second request is a cache hit
        assert!(svc.request(j).is_some());
    }

    /// Forgetting the pictures (another document is shown, ADR 0112) also covers the ones
    /// still being drawn: none of them lands in the cache afterwards.
    #[test]
    fn pictures_in_progress_are_not_kept_once_forgotten() {
        let doc = sample::demo();
        for round in 0..20u64 {
            let svc = RenderService::new(64 << 20, None);
            svc.prefetch((0..8).map(|f| job(&doc, 100 + round, f)).collect());
            // At a different moment of the worker's batch each round.
            std::thread::sleep(std::time::Duration::from_micros(round * 150));
            svc.forget_pictures();
            for _ in 0..10_000 {
                if !svc.busy() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            assert!(!svc.busy(), "the worker finished");
            assert_eq!(svc.cache_stats().0, 0, "round {round}: a picture drawn for the forgotten document was kept");
        }
    }

    #[test]
    fn render_now_is_synchronous_and_cached() {
        let doc = sample::demo();
        let svc = RenderService::new(64 << 20, None);
        let j = job(&doc, 3, 4);
        let img = svc.render_now(j.clone());
        assert_eq!(img.rgba_premul, render_job(&j).rgba_premul);
        assert!(svc.request(j).is_some(), "available to later requests without re-rendering");
    }

    /// Tiles rendered separately and stitched match one full render to within 1/255 per
    /// channel (float rounding differs at anti-aliased edges when coordinates are offset), with
    /// differences rare: no visible seams. Each tile itself is deterministic.
    #[test]
    fn stitched_tiles_match_a_full_render() {
        let doc = sample::demo();
        let z = 0.37f32; // deliberately odd zoom
        let (w, h) = ((1280.0 * z).ceil() as u32, (720.0 * z).ceil() as u32);
        let bg = Some(doc.stage.background);
        let full = render_job(&make_job(1, &doc, 13, View { transform: Affine::scale(z, z), width: w, height: h, background: bg }, None));
        let t = 128u32;
        let mut jobs = Vec::new();
        for ty in 0..h.div_ceil(t) {
            for tx in 0..w.div_ceil(t) {
                let view = View {
                    transform: Affine::translate(-((tx * t) as f32), -((ty * t) as f32)).mul(&Affine::scale(z, z)),
                    width: t.min(w - tx * t),
                    height: t.min(h - ty * t),
                    background: bg,
                };
                jobs.push((tx, ty, make_job(1, &doc, 13, view, None)));
            }
        }
        let batch: Vec<FrameJob> = jobs.iter().map(|(_, _, j)| j.clone()).collect();
        let imgs = render_batch(&batch);
        assert!(jobs.windows(2).all(|p| p[0].2.scene == p[1].2.scene), "one scene for all tiles");
        let (mut differing, mut total) = (0usize, 0usize);
        for ((tx, ty, _), img) in jobs.iter().zip(&imgs) {
            for y in 0..img.height {
                for x in 0..img.width {
                    let (gx, gy) = (tx * t + x, ty * t + y);
                    let a = ((y * img.width + x) * 4) as usize;
                    let b = ((gy * w + gx) * 4) as usize;
                    let (p, q) = (&img.rgba_premul[a..a + 4], &full.rgba_premul[b..b + 4]);
                    let d = p.iter().zip(q).map(|(u, v)| u.abs_diff(*v)).max().unwrap_or(0);
                    assert!(d <= 1, "tile ({tx},{ty}) px ({x},{y}): {p:?} vs {q:?}");
                    differing += usize::from(d > 0);
                    total += 1;
                }
            }
        }
        assert!(differing * 200 < total, "{differing} of {total} pixels differ (by 1/255)");
        // determinism: the same tile twice gives the same bytes
        assert_eq!(render_batch(&batch[..1])[0].rgba_premul, imgs[0].rgba_premul);
    }

    #[test]
    fn batches_replace_pending_work_and_complete() {
        let doc = sample::demo();
        let svc = RenderService::new(64 << 20, None);
        let first: Vec<FrameJob> = (0..8).map(|f| job(&doc, 7, f)).collect();
        let second: Vec<FrameJob> = (20..24).map(|f| job(&doc, 7, f)).collect();
        let keys: Vec<u64> = second.iter().map(|j| j.key).collect();
        let _ = svc.request_batch(first);
        let r = svc.request_batch(second);
        assert!(r.iter().all(Option::is_none));
        for k in keys {
            assert!(svc.wait_for(k, 10_000).is_some(), "the latest batch is always rendered");
        }
    }

    #[test]
    fn prefetch_fills_cache() {
        let doc = sample::demo();
        let svc = RenderService::new(64 << 20, None);
        let jobs: Vec<FrameJob> = (0..6).map(|f| job(&doc, 2, f)).collect();
        let keys: Vec<u64> = jobs.iter().map(|j| j.key).collect();
        svc.prefetch(jobs);
        for k in keys {
            assert!(svc.wait_for(k, 10_000).is_some());
        }
    }

    #[test]
    fn a_rasterizer_draws_what_it_can_and_the_oracle_the_rest() {
        let doc = sample::demo();
        let svc = RenderService::new(64 << 20, None);
        let view = View { transform: Affine::scale(0.25, 0.25), width: 320, height: 180, background: Some(doc.stage.background) };
        let cpu = svc.job(1, &doc, 9, view, None);
        assert_eq!(cpu.key, make_job(1, &doc, 9, view, None).key, "no rasterizer: the oracle's keys");
        // A stand-in GPU that paints everything one colour, and refuses onion-skinned frames.
        let plain = display_list_with_onion(&doc, 9, None).items.len();
        let flat: Rasterizer = Arc::new(move |dl: &DisplayList, v: &View| {
            if dl.items.len() > plain {
                return Err("too much".into());
            }
            Ok((Raster::Premul8([10u8, 20, 30, 255].repeat(v.width as usize * v.height as usize)), RenderStats::default()))
        });
        svc.set_rasterizer(Some(flat));
        assert!(svc.has_rasterizer());
        let gpu = svc.job(1, &doc, 9, view, None);
        assert_ne!(gpu.key, cpu.key, "pictures are keyed by who drew them");
        let img = svc.render_now(gpu.clone());
        assert!(img.gpu && img.fallback.is_none() && img.rgba_premul[..4] == [10, 20, 30, 255]);
        // What it refuses, the oracle draws, saying why.
        let onion = svc.job(1, &doc, 9, view, Some(&OnionSkin::default()));
        let img = svc.render_now(onion.clone());
        assert!(!img.gpu && img.fallback.as_deref() == Some("too much"));
        assert_eq!(img.rgba_premul, render_job(&make_job(1, &doc, 9, view, Some(&OnionSkin::default()))).rgba_premul);
        // Through the worker too; and a job made for an older rasterizer is drawn by the oracle.
        let ahead = svc.job(1, &doc, 10, view, None);
        svc.prefetch(vec![ahead.clone()]);
        assert!(svc.wait_for(ahead.key, 10_000).is_some_and(|i| i.gpu));
        svc.set_rasterizer(None);
        let stale = FrameJob { key: 77, ..ahead };
        assert!(!render_batch_by(&[stale], &svc.slot())[0].gpu);
        assert_eq!(svc.job(1, &doc, 9, view, None).key, cpu.key, "back to the oracle's keys");
    }

    #[test]
    fn cache_respects_budget_lru() {
        let mut c = FrameCache::new(3 * 1000);
        for k in 0..10u64 {
            c.insert(Arc::new(FrameImage { key: k, set: 0, frame: 0, width: 0, height: 0, rgba_premul: vec![0; 800], native: None, ms: 0.0, stats: RenderStats::default(), error: None, gpu: false, fallback: None }));
        }
        assert!(c.bytes() <= 3000);
        assert!(c.contains(9) && !c.contains(0));
    }

    #[test]
    fn gpu_pictures_have_a_budget_of_their_own() {
        // 10 × 10 pictures on the GPU (400 bytes each) under a 1,000-byte GPU budget: the
        // oldest GPU pictures go, the ones in memory stay.
        let mut c = FrameCache::new(1 << 20);
        c.native_budget_bytes = 1000;
        let img = |k: u64, native: bool| {
            let n: Option<NativeImage> = native.then(|| Arc::new(k) as NativeImage);
            Arc::new(FrameImage { key: k, set: 0, frame: 0, width: 10, height: 10, rgba_premul: if native { Vec::new() } else { vec![0; 400] }, native: n, ms: 0.0, stats: RenderStats::default(), error: None, gpu: native, fallback: None })
        };
        c.insert(img(100, false));
        for k in 0..5 {
            c.insert(img(k, true));
        }
        assert!(c.native_bytes() <= 1000 && c.contains(4) && c.contains(3) && !c.contains(0));
        assert!(c.contains(100), "pictures in memory are not evicted for GPU memory");
        // Replacing a picture does not count it twice.
        c.insert(img(4, true));
        assert_eq!(c.native_bytes(), 800);
    }

    #[test]
    fn a_rasterizer_may_keep_its_pictures_on_the_gpu() {
        let doc = sample::demo();
        let svc = RenderService::new(64 << 20, None);
        let view = View { transform: Affine::scale(0.25, 0.25), width: 320, height: 180, background: Some(doc.stage.background) };
        // A stand-in that keeps its picture as a number, and gets the size wrong once.
        let wrong = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let w2 = wrong.clone();
        let native: Rasterizer = Arc::new(move |_: &DisplayList, v: &View| {
            let bad = w2.load(std::sync::atomic::Ordering::Relaxed);
            Ok((Raster::Native { image: Arc::new(7u32), width: v.width + u32::from(bad), height: v.height }, RenderStats::default()))
        });
        svc.set_rasterizer(Some(native));
        let img = svc.render_now(svc.job(1, &doc, 3, view, None));
        assert!(img.gpu && img.rgba_premul.is_empty());
        assert_eq!(img.native.as_ref().and_then(|n| n.downcast_ref::<u32>()), Some(&7));
        wrong.store(true, std::sync::atomic::Ordering::Relaxed);
        let img = svc.render_now(svc.job(1, &doc, 4, view, None));
        assert!(!img.gpu && img.native.is_none() && img.fallback.as_deref() == Some("the GPU returned a wrong-sized image"));
        assert_eq!(img.rgba_premul.len(), 320 * 180 * 4, "the oracle drew it instead");
    }

    #[test]
    fn keys_distinguish_state_frame_and_view() {
        let doc = sample::demo();
        let a = job(&doc, 1, 0).key;
        assert_ne!(a, job(&doc, 2, 0).key);
        assert_ne!(a, job(&doc, 1, 1).key);
        assert_eq!(a, job(&doc, 1, 0).key);
    }

    #[test]
    fn onion_adds_neighbour_frames() {
        let doc = sample::demo();
        let plain = display_list_with_onion(&doc, 10, None).items.len();
        let onion = display_list_with_onion(&doc, 10, Some(&OnionSkin::default())).items.len();
        // ±2 frames of every unlocked layer (Animate doesn't onion-skin locked ones).
        let tl = doc.timeline(0);
        let unlocked = display_list_with_onion(&doc, 10, None).items.iter().filter(|i| tl.layer(i.layer).is_some_and(|l| !l.locked)).count();
        assert!(unlocked < plain, "the sample has a locked layer");
        assert_eq!(onion, plain + 4 * unlocked);
    }
}

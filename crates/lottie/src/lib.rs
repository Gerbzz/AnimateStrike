//! AniCraft Lottie import (layer L2): a Lottie or dotLottie animation as an editable document
//! (ADR 0146).
//!
//! The file is read by craft-libs' `craft-lottie` (bounded, written from the public lottie-spec);
//! this crate maps its object model onto AniCraft's, as structure an artist can edit rather
//! than a picture of every frame:
//!
//! * the composition's size, frame rate and frames become the stage and the timeline;
//! * each layer becomes a layer, in the same order, with its name, visibility and the frames it
//!   shows; a shape layer's groups, rectangles, ellipses, stars, polygons and paths become
//!   drawing objects with their solid or gradient fills and strokes;
//! * a layer that doesn't move is placed where it stands; a layer whose transform is animated
//!   becomes a graphic symbol whose instance has a motion tween, one property key per Lottie
//!   key, each segment's ease kept as a cubic Bézier, holds kept as holds;
//! * a precomposition becomes a graphic symbol with its own timeline.
//!
//! What has no AniCraft equivalent yet is named in the [`Report`], never dropped silently.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use anicraft_doc::{
    Document, Easing, Element, ElementId, ElementKind, Keyframe, Layer, LayerId, LoopMode, MotionTween, Property, PropertyKey, Rgba, Symbol,
    SymbolId, SymbolKind, Timeline, Track,
};
use anicraft_geom::{Affine, Decomposed, Vec2};
use craft_lottie::{Animated, Animation, Json, LayerContent, PropValue, Tangents};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

mod shapes;
#[cfg(test)]
mod tests;

/// Precompositions inside precompositions, at most.
const MAX_NESTING: usize = 16;
/// Bytes of a dotLottie archive.
pub const MAX_DOTLOTTIE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum LottieImportError {
    #[error("not a Lottie animation: {0}")]
    Format(String),
}

/// What didn't come across exactly, each with how many times.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub notes: BTreeMap<String, usize>,
    /// Layers made.
    pub layers: usize,
    /// Motion tweens made from animated layer transforms.
    pub tweens: usize,
}

impl Report {
    pub(crate) fn note(&mut self, what: impl Into<String>) {
        *self.notes.entry(what.into()).or_default() += 1;
    }

    /// One line for the status bar and the command's result.
    pub fn summary(&self) -> String {
        let made = format!(
            "{} layer{}, {} motion tween{}",
            self.layers,
            if self.layers == 1 { "" } else { "s" },
            self.tweens,
            if self.tweens == 1 { "" } else { "s" }
        );
        if self.notes.is_empty() {
            return made;
        }
        let left: Vec<String> = self.notes.iter().map(|(k, n)| if *n > 1 { format!("{k} (×{n})") } else { k.clone() }).collect();
        format!("{made}; not carried over exactly: {}", left.join("; "))
    }
}

/// Whether `bytes` look like a Lottie animation (JSON with a size and layers) or a dotLottie
/// archive.
pub fn sniff(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"PK") {
        return true;
    }
    let head = bytes.iter().position(|b| !b.is_ascii_whitespace()).and_then(|i| bytes.get(i));
    if head != Some(&b'{') {
        return false;
    }
    craft_lottie::parse_document(bytes).is_ok_and(|j| craft_lottie::Header::read(&j).is_ok() && j.get("layers").is_some_and(Json::is_array))
}

/// Reads a Lottie JSON document or a dotLottie archive (its first animation) into a new
/// document.
pub fn import(bytes: &[u8]) -> Result<(Document, Report), LottieImportError> {
    if bytes.starts_with(b"PK") {
        return import_json(&dotlottie_animation(bytes)?);
    }
    import_json(bytes)
}

/// The first animation of a dotLottie archive: the one its manifest names first, else the
/// first `animations/*.json`.
fn dotlottie_animation(bytes: &[u8]) -> Result<Vec<u8>, LottieImportError> {
    if bytes.len() as u64 > MAX_DOTLOTTIE_BYTES {
        return Err(LottieImportError::Format("the archive is too large".into()));
    }
    let entries = craft_lottie::zip::read_entries(bytes).map_err(|e| LottieImportError::Format(format!("not a dotLottie archive: {e}")))?;
    let manifest = entries.iter().find(|(n, _)| n == "manifest.json").and_then(|(_, d)| serde_json::from_slice::<Json>(d).ok());
    let first = manifest
        .as_ref()
        .and_then(|m| m.get("animations"))
        .and_then(Json::as_array)
        .and_then(|a| a.first())
        .and_then(|a| a.get("id"))
        .and_then(Json::as_str)
        .map(str::to_string);
    let named = first.and_then(|id| entries.iter().find(|(n, _)| *n == format!("animations/{id}.json")));
    let any = || entries.iter().find(|(n, _)| n.starts_with("animations/") && n.ends_with(".json"));
    named.or_else(any).map(|(_, d)| d.clone()).ok_or_else(|| LottieImportError::Format("the archive has no animation".into()))
}

fn import_json(bytes: &[u8]) -> Result<(Document, Report), LottieImportError> {
    let anim = Animation::read(bytes).map_err(|e| LottieImportError::Format(e.to_string()))?;
    let (Some(w), Some(h)) = (anim.width, anim.height) else { return Err(LottieImportError::Format("no size".into())) };
    let mut doc = Document::default();
    let edge = |v: f64| (v.round().clamp(1.0, f64::from(anicraft_doc::MAX_STAGE_EDGE))) as u32;
    doc.stage.width = edge(w);
    doc.stage.height = edge(h);
    let fps = anim.frame_rate.filter(|f| f.is_finite() && *f > 0.0).unwrap_or(30.0);
    doc.stage.fps = fps.clamp(1.0, 120.0) as f32;
    let ip = anim.in_point.filter(|v| v.is_finite()).unwrap_or(0.0);
    let op = anim.out_point.filter(|v| v.is_finite() && *v > ip).unwrap_or(ip + fps);
    let frames = ((op - ip).ceil().clamp(1.0, f64::from(anicraft_doc::MAX_FRAME))) as u32;
    let odd_rate = (fps - f64::from(doc.stage.fps)).abs() > 1e-3;
    let mut cx = Cx { doc, report: Report::default(), assets: HashMap::new(), anim: &anim, depth: 0 };
    if odd_rate {
        cx.report.note("a frame rate outside 1 to 120 fps");
    }
    let layers = anim.layers.clone().unwrap_or_default();
    let tl = cx.timeline(&layers, ip, frames);
    if anim.three_d == Some(1) {
        cx.report.note("3D layers (drawn flat)");
    }
    let Cx { mut doc, report, .. } = cx;
    *doc.timeline_mut(0) = tl;
    if let Some(name) = anim.name.filter(|n| !n.trim().is_empty()) {
        Arc::make_mut(&mut doc.scenes[0]).name = name;
    }
    Ok((doc, report))
}

/// The conversion's state.
struct Cx<'a> {
    doc: Document,
    report: Report,
    /// Precompositions made into symbols, by asset id.
    assets: HashMap<String, SymbolId>,
    anim: &'a Animation,
    depth: usize,
}

/// A layer's transform, as values at one time or as keys.
struct Xf<'a> {
    anchor: &'a Option<Animated>,
    position: &'a Option<Animated>,
    scale: &'a Option<Animated>,
    rotation: &'a Option<Animated>,
    opacity: &'a Option<Animated>,
    skew: &'a Option<Animated>,
}

impl<'a> Xf<'a> {
    fn of(t: &'a Option<craft_lottie::model::Transform>) -> Option<Xf<'a>> {
        let t = t.as_ref()?;
        Some(Xf {
            anchor: &t.anchor,
            position: &t.position,
            scale: &t.scale,
            rotation: if t.rotation.is_some() { &t.rotation } else { &t.rotation_z },
            opacity: &t.opacity,
            skew: &t.skew,
        })
    }

    fn animated(&self) -> bool {
        [self.position, self.scale, self.rotation, self.opacity].iter().any(|p| p.as_ref().is_some_and(is_keyed))
            || self.position.as_ref().and_then(Animated::split).is_some_and(|d| d.iter().flatten().any(|j| craft_lottie::is_animated(j)))
    }

    /// The values at the first key: position, scale (fractions), rotation (degrees), opacity
    /// (0..=1), anchor.
    fn first(&self) -> (Vec2, Vec2, f32, f32, Vec2) {
        let p = position_first(self.position);
        let s = first_nums(self.scale).map_or(Vec2::new(1.0, 1.0), |v| {
            Vec2::new(v.first().copied().unwrap_or(100.0) as f32 / 100.0, v.get(1).copied().unwrap_or(100.0) as f32 / 100.0)
        });
        let r = first_nums(self.rotation).and_then(|v| v.first().copied()).unwrap_or(0.0) as f32;
        let o = first_nums(self.opacity).and_then(|v| v.first().copied()).unwrap_or(100.0) as f32 / 100.0;
        let a = first_nums(self.anchor)
            .map_or(Vec2::ZERO, |v| Vec2::new(v.first().copied().unwrap_or(0.0) as f32, v.get(1).copied().unwrap_or(0.0) as f32));
        (p, s, r, o.clamp(0.0, 1.0), a)
    }

    /// The matrix at the first key: `translate(p) · rotate(r) · scale(s) · translate(-a)`.
    fn matrix(&self) -> Affine {
        let (p, s, r, _, a) = self.first();
        placed(p, s, r).mul(&Affine::translate(-a.x, -a.y))
    }
}

/// `translate(p) · rotate(r) · scale(s)`, as AniCraft composes an instance's transform.
fn placed(p: Vec2, s: Vec2, r: f32) -> Affine {
    Decomposed { tx: p.x, ty: p.y, sx: s.x, sy: s.y, rotation: r.to_radians(), skew: 0.0 }.compose()
}

fn is_keyed(a: &Animated) -> bool {
    matches!(a.read().value, PropValue::Keys(_))
}

/// A property's value, or its first key's when it is animated.
pub(crate) fn first_nums(a: &Option<Animated>) -> Option<Vec<f64>> {
    let a = a.as_ref()?;
    match a.read().value {
        PropValue::Static(j) => craft_lottie::nums(j),
        PropValue::Keys(keys) => keys.first().and_then(|k| k.s).and_then(craft_lottie::nums),
        PropValue::None => None,
    }
}

fn position_first(p: &Option<Animated>) -> Vec2 {
    if let Some([x, y, _]) = p.as_ref().and_then(Animated::split) {
        let f = |j: Option<&Json>| {
            j.map(|j| Animated(j.clone())).and_then(|a| first_nums(&Some(a))).and_then(|v| v.first().copied()).unwrap_or(0.0) as f32
        };
        return Vec2::new(f(x), f(y));
    }
    first_nums(p).map_or(Vec2::ZERO, |v| Vec2::new(v.first().copied().unwrap_or(0.0) as f32, v.get(1).copied().unwrap_or(0.0) as f32))
}

impl Cx<'_> {
    fn id(&mut self) -> u64 {
        self.doc.alloc_id()
    }

    /// The layers of the composition (or of a precomposition), topmost first as in the file and
    /// in AniCraft, over `frames` frames from the file's frame `ip`.
    fn timeline(&mut self, layers: &[craft_lottie::Layer], ip: f64, frames: u32) -> Timeline {
        let mut tl = Timeline::default();
        let by_index: HashMap<i64, &craft_lottie::Layer> = layers.iter().filter_map(|l| l.index.map(|i| (i, l))).collect();
        for l in layers {
            if let Some(layer) = self.layer(l, &by_index, ip, frames) {
                tl.layers.push(Arc::new(layer));
            }
        }
        tl
    }

    fn layer(&mut self, l: &craft_lottie::Layer, by_index: &HashMap<i64, &craft_lottie::Layer>, ip: f64, frames: u32) -> Option<Layer> {
        let name = l.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Layer".to_string());
        // The artwork, in the layer's own space.
        let artwork: Vec<Element> = match &l.content {
            LayerContent::Shape(items) => shapes::artwork(self, items),
            LayerContent::Solid(s) => shapes::solid(self, s),
            LayerContent::Precomp(p) => match p.ref_id.as_deref().and_then(|id| self.precomp(id)) {
                Some(symbol) => {
                    if p.time_remap.is_some() {
                        self.report.note("time remapping on a precomposition (plays at its own speed)");
                    }
                    vec![Element {
                        id: ElementId(self.id()),
                        name: String::new(),
                        transform: Affine::IDENTITY,
                        color: Default::default(),
                        kind: symbol_kind(symbol),
                    }]
                }
                None => {
                    self.report.note("a precomposition that is missing or nested too deep");
                    Vec::new()
                }
            },
            // A null layer draws nothing; layers that follow it take its transform below.
            LayerContent::Null => return None,
            LayerContent::Image(_) => {
                self.report.note("image layers");
                Vec::new()
            }
            LayerContent::Text(_) => {
                self.report.note("text layers");
                Vec::new()
            }
            LayerContent::Other(_) => {
                self.report.note("layers of a kind AnimateStrike doesn't know");
                Vec::new()
            }
        };
        if l.is_matte == Some(1) {
            self.report.note("track mattes (the matte layer is hidden, the layer it shapes shows whole)");
        }
        if l.three_d == Some(1) {
            self.report.note("3D layers (drawn flat)");
        }
        if l.effects.as_ref().is_some_and(|e| !e.is_empty()) {
            self.report.note("layer effects");
        }
        if l.masks.as_ref().is_some_and(|m| !m.is_empty()) {
            self.report.note("layer masks");
        }
        // The frames the layer shows.
        let start = (l.in_point.unwrap_or(ip) - ip).round().clamp(0.0, f64::from(frames)) as u32;
        let end = (l.out_point.unwrap_or(ip + f64::from(frames)) - ip).round().clamp(0.0, f64::from(frames)) as u32;
        let mut layer = Layer::new(LayerId(self.id()), name.clone());
        layer.visible = l.hidden != Some(true) && l.is_matte != Some(1);
        self.report.layers += 1;
        if end <= start {
            layer.keyframes.push(Arc::new(Keyframe::new(0, frames)));
            return Some(layer);
        }
        if start > 0 {
            layer.keyframes.push(Arc::new(Keyframe::new(0, start)));
        }
        let mut key = Keyframe::new(start, end - start);
        // The parents' transforms, which don't move (a moving parent is noted).
        let parent = self.parents(l, by_index);
        let xf = Xf::of(&l.transform);
        let animated = xf.as_ref().is_some_and(Xf::animated);
        match xf {
            Some(xf) if animated && !artwork.is_empty() => {
                // The artwork in a symbol, around the anchor; the instance moves.
                let (_, _, _, opacity, anchor) = xf.first();
                if xf.anchor.as_ref().is_some_and(is_keyed) {
                    self.report.note("an animated anchor point (held at its first value)");
                }
                if xf.skew.as_ref().is_some_and(|s| first_nums(&Some(s.clone())).is_some_and(|v| v.first().is_some_and(|x| *x != 0.0))) {
                    self.report.note("skew on a layer");
                }
                let shift = Affine::translate(-anchor.x, -anchor.y);
                let inner: Vec<Element> = artwork
                    .into_iter()
                    .map(|mut e| {
                        e.transform = shift.mul(&e.transform);
                        e
                    })
                    .collect();
                let symbol = self.symbol(&name, inner);
                let (p, s, r, _, _) = xf.first();
                let offset = match parent {
                    Some(m) if is_translation(&m) => m.translation(),
                    Some(_) => {
                        self.report.note("a moving layer inside a turned or scaled parent (placed without the parent)");
                        Vec2::ZERO
                    }
                    None => Vec2::ZERO,
                };
                let id = ElementId(self.id());
                let mut el = Element {
                    id,
                    name: String::new(),
                    transform: Affine::translate(offset.x, offset.y).mul(&placed(p, s, r)),
                    color: Default::default(),
                    kind: symbol_kind(symbol),
                };
                if opacity < 1.0 {
                    el.color = anicraft_doc::ColorEffect::Alpha(opacity);
                }
                let mut motion = MotionTween::new(id);
                motion.tracks = self.tracks(&xf, ip + f64::from(start), offset);
                if !motion.tracks.is_empty() {
                    self.report.tweens += 1;
                    key.motion = Some(motion);
                }
                key.elements.push(Arc::new(el));
            }
            xf => {
                let m = parent.unwrap_or(Affine::IDENTITY).mul(&xf.as_ref().map_or(Affine::IDENTITY, Xf::matrix));
                let opacity = xf.as_ref().map_or(1.0, |x| x.first().3);
                for mut e in artwork {
                    e.transform = m.mul(&e.transform);
                    if opacity < 1.0 {
                        shapes::fade(&mut e, opacity);
                    }
                    key.elements.push(Arc::new(e));
                }
            }
        }
        layer.keyframes.push(Arc::new(key));
        if end < frames {
            layer.keyframes.push(Arc::new(Keyframe::new(end, frames - end)));
        }
        Some(layer)
    }

    /// The transforms of the layers `l` follows, composed, at their first keys. `None` without a
    /// parent.
    fn parents(&mut self, l: &craft_lottie::Layer, by_index: &HashMap<i64, &craft_lottie::Layer>) -> Option<Affine> {
        let mut m: Option<Affine> = None;
        let mut at = l.parent;
        let mut seen = 0;
        while let Some(i) = at {
            let Some(p) = by_index.get(&i) else { break };
            seen += 1;
            if seen > MAX_NESTING {
                break;
            }
            if let Some(xf) = Xf::of(&p.transform) {
                if xf.animated() {
                    self.report.note("a layer that follows a moving parent (placed by the parent's first frame)");
                }
                m = Some(xf.matrix().mul(&m.unwrap_or(Affine::IDENTITY)));
            }
            at = p.parent;
        }
        m
    }

    /// The motion tween's tracks: one per animated property, its keys counted from `from` (the
    /// file's frame where the span starts), each segment's ease kept.
    fn tracks(&mut self, xf: &Xf, from: f64, offset: Vec2) -> Vec<Track> {
        let mut tracks = Vec::new();
        let mut add = |cx: &mut Cx, property: Property, j: Option<&Json>, dim: usize, scale: f64, add: f64| {
            let Some(j) = j else { return };
            if let Some(t) = cx.track(property, j, dim, from, scale, add) {
                tracks.push(t);
            }
        };
        match xf.position.as_ref().and_then(Animated::split) {
            Some([x, y, _]) => {
                add(self, Property::X, x, 0, 1.0, f64::from(offset.x));
                add(self, Property::Y, y, 0, 1.0, f64::from(offset.y));
            }
            None => {
                let j = xf.position.as_ref().map(|a| &a.0);
                if j.is_some_and(spatial) {
                    self.report.note("a curved motion path (straightened)");
                }
                add(self, Property::X, j, 0, 1.0, f64::from(offset.x));
                add(self, Property::Y, j, 1, 1.0, f64::from(offset.y));
            }
        }
        let s = xf.scale.as_ref().map(|a| &a.0);
        add(self, Property::ScaleX, s, 0, 1.0, 0.0);
        add(self, Property::ScaleY, s, 1, 1.0, 0.0);
        add(self, Property::Rotation, xf.rotation.as_ref().map(|a| &a.0), 0, 1.0, 0.0);
        add(self, Property::Alpha, xf.opacity.as_ref().map(|a| &a.0), 0, 1.0, 0.0);
        // In `Property::ALL` order.
        tracks.sort_by_key(|t| Property::ALL.iter().position(|p| *p == t.property).unwrap_or(usize::MAX));
        tracks
    }

    /// The keys of dimension `dim` of an animated property, `None` when it isn't animated.
    fn track(&mut self, property: Property, j: &Json, dim: usize, from: f64, scale: f64, add: f64) -> Option<Track> {
        let PropValue::Keys(keys) = craft_lottie::read_prop(j).value else { return None };
        if craft_lottie::read_prop(j).expression.is_some() {
            self.report.note("expressions (their keys are kept)");
        }
        let mut out: Vec<PropertyKey> = Vec::new();
        for (i, k) in keys.iter().enumerate() {
            let Some(v) = k.s.and_then(craft_lottie::nums).and_then(|v| v.get(dim).copied()) else { continue };
            let t = k.t - from;
            if (t - t.round()).abs() > 1e-3 {
                self.report.note("keys between frames (moved to the nearest frame)");
            }
            let frame = t.round().max(0.0) as u32;
            let ease = match (k.o, k.i) {
                _ if k.hold => Easing::Linear,
                (Some(o), Some(i)) => {
                    let tg = Tangents::read(o, i, dim);
                    if tg.is_linear() { Easing::Linear } else { Easing::CubicBezier(tg.ox as f32, tg.oy as f32, tg.ix as f32, tg.iy as f32) }
                }
                _ => Easing::Linear,
            };
            let value = (v * scale + add) as f32;
            push_key(&mut out, PropertyKey { frame, value, ease });
            // A hold: the value stays until the frame before the next key.
            if k.hold
                && let Some(next) = keys.get(i + 1)
            {
                let last = ((next.t - from).round().max(0.0) as u32).saturating_sub(1);
                if last > frame {
                    push_key(&mut out, PropertyKey { frame: last, value, ease: Easing::Linear });
                }
            }
        }
        (!out.is_empty()).then_some(Track { property, keys: out })
    }

    /// A graphic symbol of `elements` on one frame, in the Library.
    fn symbol(&mut self, name: &str, elements: Vec<Element>) -> SymbolId {
        let mut layer = Layer::new(LayerId(self.id()), "Layer 1");
        let mut key = Keyframe::new(0, 1);
        key.elements = elements.into_iter().map(Arc::new).collect();
        layer.keyframes.push(Arc::new(key));
        self.add_symbol(name, Timeline { layers: vec![Arc::new(layer)] })
    }

    fn add_symbol(&mut self, name: &str, timeline: Timeline) -> SymbolId {
        let id = SymbolId(self.id());
        let taken = |n: &str, d: &Document| d.library.iter().any(|s| s.name == n);
        let mut unique = name.to_string();
        let mut n = 2;
        while taken(&unique, &self.doc) {
            unique = format!("{name} {n}");
            n += 1;
        }
        self.doc.library.push(Arc::new(Symbol {
            id,
            name: unique,
            kind: SymbolKind::Graphic,
            linkage: None,
            scale_grid: None,
            scale_grid_kept: None,
            timeline,
        }));
        id
    }

    /// The symbol of precomposition `id`, made the first time.
    fn precomp(&mut self, id: &str) -> Option<SymbolId> {
        if let Some(s) = self.assets.get(id) {
            return Some(*s);
        }
        if self.depth >= MAX_NESTING {
            return None;
        }
        let anim = self.anim;
        let asset = anim.asset(id)?;
        let layers = asset.layers.as_ref()?;
        self.depth += 1;
        let ip = anim.in_point.unwrap_or(0.0);
        let frames = ((anim.out_point.unwrap_or(ip + 1.0) - ip).ceil().clamp(1.0, f64::from(anicraft_doc::MAX_FRAME))) as u32;
        let tl = self.timeline(layers, ip, frames);
        self.depth -= 1;
        let name = asset.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| id.to_string());
        let s = self.add_symbol(&name, tl);
        self.assets.insert(id.to_string(), s);
        Some(s)
    }
}

/// Adds `k`, replacing a key already on its frame.
fn push_key(keys: &mut Vec<PropertyKey>, k: PropertyKey) {
    match keys.last_mut() {
        Some(last) if last.frame == k.frame => *last = k,
        Some(last) if last.frame > k.frame => {}
        _ => keys.push(k),
    }
}

/// Whether a position has spatial tangents (a curved path between its keys).
fn spatial(j: &Json) -> bool {
    let PropValue::Keys(keys) = craft_lottie::read_prop(j).value else { return false };
    keys.iter().any(|k| k.to.iter().chain(k.ti.iter()).any(|v| v.abs() > 1e-6))
}

fn is_translation(m: &Affine) -> bool {
    (m.m[0] - 1.0).abs() < 1e-6 && m.m[1].abs() < 1e-6 && m.m[2].abs() < 1e-6 && (m.m[3] - 1.0).abs() < 1e-6
}

fn symbol_kind(symbol: SymbolId) -> ElementKind {
    ElementKind::Symbol {
        symbol,
        loop_mode: LoopMode::Loop,
        first_frame: 0,
        blend: Default::default(),
        filters: Vec::new(),
        events: Vec::new(),
        pivot: None,
    }
}

/// An opaque colour from Lottie's `[r, g, b(, a)]` and an opacity of 0..=100.
pub(crate) fn rgba(c: [f64; 4], opacity: f64) -> Rgba {
    Rgba::new(c[0] as f32, c[1] as f32, c[2] as f32, (c[3] * opacity / 100.0).clamp(0.0, 1.0) as f32)
}

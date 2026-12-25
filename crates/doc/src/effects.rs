//! Effects on a layer and on a keyframe (ADR 0141): a colour effect, a blend mode and filters
//! that apply to everything the layer draws, over the whole timeline ([`Layer::effects`]) or
//! over one keyframe's span ([`Keyframe::effects`]).
//!
//! Both are the instance's own three properties (ADR 0025, 0056, 0091), one level up: the
//! layer's artwork at a frame composites as one group ([`crate::Group`]), which takes the
//! opacity, the blend mode and the filters, while the rest of the colour effect goes to each
//! item, exactly as an instance's does. So every renderer and export that draws an instance's
//! effects draws these, with no code of their own.
//!
//! [`Timeline::layer_look`] is the one place the two levels and the layer's opacity (ADR 0111)
//! are put together; evaluation and the HTML export's baked frames both read it.
//!
//! Behaviour learned from Adobe's public help pages on layer effects; nothing was copied.

use crate::eval::Progress;
use crate::{BlendMode, ColorEffect, ColorTransform, Filter, FilterEntry, Layer, LayerKind, Timeline};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// Most filters one layer's or keyframe's effects hold, as an instance's list
/// (`element.set_filters`). A file may say more; only this many draw.
pub const MAX_EFFECT_FILTERS: usize = 16;

/// A colour effect, a blend mode and filters for a whole layer or one keyframe's span.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Effects {
    #[serde(default, skip_serializing_if = "color_is_none")]
    pub color: ColorEffect,
    #[serde(default, skip_serializing_if = "BlendMode::is_normal")]
    pub blend: BlendMode,
    /// Applied in order; each may be switched off, keeping its settings (ADR 0091).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<FilterEntry>,
}

fn color_is_none(c: &ColorEffect) -> bool {
    *c == ColorEffect::None
}

impl Effects {
    /// Whether there is nothing here: what a layer or keyframe has until one is set, and what
    /// is left out of a file.
    pub fn is_none(&self) -> bool {
        color_is_none(&self.color) && self.blend.is_normal() && self.filters.is_empty()
    }

    /// The same effects with every value in range and at most [`MAX_EFFECT_FILTERS`] filters.
    pub fn sanitized(&self) -> Effects {
        Effects { color: self.color.sanitized(), blend: self.blend, filters: self.filters.iter().take(MAX_EFFECT_FILTERS).map(FilterEntry::sanitized).collect() }
    }

    /// The classic or shape tween from these effects to `next`'s (ADR 0141): the colour effect
    /// and the filters travel as an instance's do (ADR 0081, 0099), each by its own ease; the
    /// blend mode is this keyframe's all the way.
    pub(crate) fn lerp(&self, next: &Effects, pr: Progress) -> Effects {
        Effects { color: self.color.lerp(&next.color, pr.color), blend: self.blend, filters: crate::filter::lerp_filters(&self.filters, &next.filters, pr.filters).unwrap_or_else(|| self.filters.clone()) }
    }
}

/// Whether a layer of this kind takes effects: one that draws artwork into the movie. A folder
/// holds layers, the camera layer holds the camera (its tint is the camera's own, ADR 0082), a
/// mask's artwork only reveals and a guide's is never in the movie.
pub fn takes_effects(kind: LayerKind) -> bool {
    matches!(kind, LayerKind::Normal | LayerKind::Armature)
}

/// How a layer's artwork is drawn at a frame, as one group: its opacity (ADR 0111) and its
/// effects, the layer's and the keyframe's together (ADR 0141).
#[derive(Clone, Debug, PartialEq)]
pub struct LayerLook {
    /// How strongly the group shows, `0..=1`: the layer's opacity (and its folders'), times
    /// the colour effects' alpha where alpha is only multiplied.
    pub alpha: f32,
    /// What each item's colour goes through (alpha left out when [`LayerLook::alpha`] has it).
    pub color: ColorTransform,
    pub blend: BlendMode,
    /// The filters that draw, in order: the keyframe's, then the layer's.
    pub filters: Vec<Filter>,
}

impl LayerLook {
    /// Drawn as it is: no group, no colour change.
    pub const PLAIN: LayerLook = LayerLook { alpha: 1.0, color: ColorTransform::IDENTITY, blend: BlendMode::Normal, filters: Vec::new() };

    /// Whether the artwork composites on its own before it is shown (a fade, a blend mode or
    /// filters): otherwise only [`LayerLook::color`] applies, item by item.
    pub fn grouped(&self) -> bool {
        self.alpha < 1.0 - 1e-4 || !self.blend.is_normal() || !self.filters.is_empty()
    }

    /// How far the filters reach together, in stage pixels.
    pub fn margin(&self) -> f32 {
        self.filters.iter().map(Filter::margin).sum()
    }
}

impl Layer {
    /// The keyframe's effects showing at `frame` (ADR 0141): the covering keyframe's, on their
    /// way to the next keyframe's across a classic or shape tween. `None` on an empty frame.
    pub fn effects_at(&self, frame: u32) -> Option<Cow<'_, Effects>> {
        let i = self.keyframe_index_at(frame)?;
        let k = self.keyframes.get(i)?;
        let held = Some(Cow::Borrowed(&k.effects));
        // A motion tween animates its one target, not the frame (ADR 0016).
        let (Some(tween), None) = (&k.tween, &k.motion) else { return held };
        let Some(next) = self.keyframes.get(i + 1).filter(|n| n.start == k.end()) else { return held };
        if frame == k.start || k.effects == next.effects {
            return held;
        }
        let t = (frame - k.start) as f32 / k.duration.max(1) as f32;
        Some(Cow::Owned(k.effects.lerp(&next.effects, Progress::of(tween, t))))
    }
}

impl Timeline {
    /// How the layer at `index` is drawn at `frame` (ADR 0141): its opacity and its folders'
    /// (ADR 0111), with the layer's effects around the keyframe's.
    ///
    /// The colour effects nest (the layer's outside); the keyframe's filters run first, then
    /// the layer's; the keyframe's blend mode is used unless it is Normal. They make one
    /// group, so the fade applies once, after the filters.
    pub fn layer_look(&self, index: usize, frame: u32) -> LayerLook {
        let opacity = self.layer_opacity(index);
        let Some(layer) = self.layers.get(index).filter(|l| takes_effects(l.kind)) else { return LayerLook { alpha: opacity, ..LayerLook::PLAIN } };
        let frame_fx = layer.effects_at(frame);
        let own = &layer.effects;
        if own.is_none() && frame_fx.as_ref().is_none_or(|f| f.is_none()) {
            return LayerLook { alpha: opacity, ..LayerLook::PLAIN };
        }
        let none = Effects::default();
        let inner = frame_fx.as_deref().unwrap_or(&none);
        let color = own.color.transform().concat(&inner.color.transform());
        // Alpha alone fades the layer as one; an alpha offset stays on each item.
        let (alpha, color) = match color.alpha_factor() {
            Some(a) => (opacity * a, color.without_alpha()),
            None => (opacity, color),
        };
        let on = |list: &[FilterEntry]| list.iter().take(MAX_EFFECT_FILTERS).filter(|e| e.enabled).map(|e| e.filter.sanitized()).collect::<Vec<_>>();
        let mut filters = on(&inner.filters);
        filters.extend(on(&own.filters));
        LayerLook { alpha: if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 1.0 }, color, blend: if inner.blend.is_normal() { own.blend } else { inner.blend }, filters }
    }
}

#[cfg(test)]
#[path = "effects_tests.rs"]
mod tests;

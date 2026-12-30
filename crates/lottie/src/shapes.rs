//! A shape layer's items into drawing objects.
//!
//! In Lottie a fill or stroke paints every path listed before it in its group, including the
//! paths of groups listed before it, and items listed first are drawn on top. So each fill and
//! stroke becomes one drawing object holding those paths, and the objects are put bottom
//! first. A group's transform (`tr`) places everything in it.

use crate::{Cx, first_nums, rgba};
use anicraft_doc::{Cap, ColorEffect, Element, ElementId, ElementKind, GradientStop, Join, Paint, Shape, Spread, Stroke, StrokeStyle};
use anicraft_geom::{Affine, FillRule, Path, Vec2};
use craft_lottie::model::ShapeKind;
use craft_lottie::{Animated, Gradient, Json, PropValue};
use std::sync::Arc;

/// Paths inside one shape layer, at most (a bound on the work, not on what files hold).
const MAX_PATHS: usize = 20_000;
/// Groups inside groups, at most.
const MAX_DEPTH: usize = 64;
/// Kappa for a quarter ellipse as one cubic.
const K: f32 = 0.552_284_8;

#[derive(Clone)]
enum Seg {
    Line(Vec2),
    Cubic(Vec2, Vec2, Vec2),
}

/// One subpath, already in the layer's space.
#[derive(Clone)]
struct Sub {
    start: Vec2,
    segs: Vec<Seg>,
    closed: bool,
}

impl Sub {
    fn transformed(&self, m: &Affine) -> Sub {
        let t = |p: Vec2| m.apply(p);
        Sub {
            start: t(self.start),
            segs: self
                .segs
                .iter()
                .map(|s| match *s {
                    Seg::Line(p) => Seg::Line(t(p)),
                    Seg::Cubic(a, b, p) => Seg::Cubic(t(a), t(b), t(p)),
                })
                .collect(),
            closed: self.closed,
        }
    }
}

fn path_of(subs: &[Sub]) -> Path {
    let mut p = Path::new();
    for s in subs {
        p.move_to(s.start);
        for seg in &s.segs {
            match *seg {
                Seg::Line(q) => p.line_to(q),
                Seg::Cubic(a, b, q) => p.cubic_to(a, b, q),
            };
        }
        if s.closed {
            p.close();
        }
    }
    p
}

/// The artwork of a shape layer, bottom first, in the layer's space.
pub(crate) fn artwork(cx: &mut Cx, items: &[craft_lottie::Shape]) -> Vec<Element> {
    let mut top_first = Vec::new();
    let mut count = 0;
    group(cx, items, &Affine::IDENTITY, &mut top_first, &mut count, 0);
    top_first.reverse();
    top_first
}

/// A solid layer: a rectangle of its size and colour.
pub(crate) fn solid(cx: &mut Cx, s: &craft_lottie::model::SolidLayer) -> Vec<Element> {
    let (w, h) = (s.width.unwrap_or(0.0) as f32, s.height.unwrap_or(0.0) as f32);
    let Some(c) = s.color.as_deref().and_then(hex) else { return Vec::new() };
    if !(w > 0.0 && h > 0.0) {
        return Vec::new();
    }
    let path = Path::rect(0.0, 0.0, w, h);
    vec![element(cx, String::new(), path, Some(Paint::Solid(c)), None, FillRule::NonZero)]
}

fn hex(s: &str) -> Option<anicraft_doc::Rgba> {
    let s = s.trim().trim_start_matches('#');
    let v = u32::from_str_radix(s, 16).ok()?;
    (s.len() == 6).then(|| anicraft_doc::Rgba::new(((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, 1.0))
}

fn element(cx: &mut Cx, name: String, path: Path, fill: Option<Paint>, stroke: Option<Stroke>, fill_rule: FillRule) -> Element {
    let kind = ElementKind::Shape(Shape { path: Arc::new(path), fill, stroke, fill_rule, merge: false, warp: None, primitive: None });
    Element { id: ElementId(cx.id()), name, transform: Affine::IDENTITY, color: ColorEffect::default(), kind }
}

/// Reads one group's items into drawing objects (pushed top first) and returns the paths it
/// holds, for the fills and strokes after it in its parent.
fn group(cx: &mut Cx, items: &[craft_lottie::Shape], parent: &Affine, out: &mut Vec<Element>, count: &mut usize, depth: usize) -> Vec<Sub> {
    if depth > MAX_DEPTH {
        cx.report.note("groups nested too deep");
        return Vec::new();
    }
    // The group's own transform, wherever it is in the list (exporters put it last).
    let own = items.iter().find_map(|i| match &i.kind {
        ShapeKind::Transform(t) => Some(t),
        _ => None,
    });
    let m = match own {
        Some(t) => {
            let xf =
                crate::Xf { anchor: &t.anchor, position: &t.position, scale: &t.scale, rotation: &t.rotation, opacity: &t.opacity, skew: &t.skew };
            if xf.animated() {
                cx.report.note("animated groups inside a shape layer (held at their first frame)");
            }
            parent.mul(&xf.matrix())
        }
        None => *parent,
    };
    let opacity = own.map_or(1.0, |t| first_nums(&t.opacity).and_then(|v| v.first().copied()).unwrap_or(100.0) as f32 / 100.0);
    let mut paths: Vec<Sub> = Vec::new();
    let start = out.len();
    for item in items {
        if item.hidden == Some(true) {
            continue;
        }
        let name = item.name.clone().unwrap_or_default();
        match &item.kind {
            ShapeKind::Group(g) => {
                let inner = group(cx, g.items.as_deref().unwrap_or_default(), &m, out, count, depth + 1);
                paths.extend(inner);
            }
            ShapeKind::Rect(r) => {
                let (p, s) = (vec2(cx, &r.position), vec2(cx, &r.size));
                let radius = scalar(cx, &r.roundness).unwrap_or(0.0) as f32;
                paths.push(rect(p, s, radius).transformed(&m));
            }
            ShapeKind::Ellipse(e) => {
                let (p, s) = (vec2(cx, &e.position), vec2(cx, &e.size));
                paths.push(ellipse(p, s).transformed(&m));
            }
            ShapeKind::PolyStar(s) => {
                if let Some(sub) = star(cx, s) {
                    paths.push(sub.transformed(&m));
                }
            }
            ShapeKind::Path(p) => {
                if let Some(sub) = bezier(cx, &p.path, p.closed.unwrap_or(false)) {
                    paths.push(sub.transformed(&m));
                }
            }
            ShapeKind::Fill(f) => {
                let c = color(cx, &f.color);
                let o = scalar(cx, &f.opacity).unwrap_or(100.0);
                let rule = if f.rule == Some(2) { FillRule::EvenOdd } else { FillRule::NonZero };
                if !paths.is_empty() {
                    let e = element(cx, name, path_of(&paths), Some(Paint::Solid(rgba(c, o))), None, rule);
                    out.push(e);
                }
            }
            ShapeKind::Stroke(s) => {
                let c = color(cx, &s.color);
                let o = scalar(cx, &s.opacity).unwrap_or(100.0);
                let w = scalar(cx, &s.width).unwrap_or(1.0) as f32 * scale_of(&m);
                if s.dashes.as_ref().is_some_and(|d| !d.is_empty()) {
                    cx.report.note("dashed strokes (drawn solid)");
                }
                let stroke = stroke_of(rgba(c, o), w, s.cap, s.join, s.miter_limit);
                if !paths.is_empty() && w > 0.0 {
                    let e = element(cx, name, path_of(&paths), None, Some(stroke), FillRule::NonZero);
                    out.push(e);
                }
            }
            ShapeKind::GradientFill(g) => {
                let o = scalar(cx, &g.opacity).unwrap_or(100.0);
                let paint = gradient(cx, g.colors.as_ref(), &g.start, &g.end, g.gradient_type, o, &m);
                let rule = if g.rule == Some(2) { FillRule::EvenOdd } else { FillRule::NonZero };
                if let (Some(paint), false) = (paint, paths.is_empty()) {
                    let e = element(cx, name, path_of(&paths), Some(paint), None, rule);
                    out.push(e);
                }
            }
            ShapeKind::GradientStroke(_) => cx.report.note("gradient strokes"),
            ShapeKind::Transform(_) => {}
            ShapeKind::Trim(_) => cx.report.note("trim paths"),
            ShapeKind::Repeater(_) => cx.report.note("repeaters"),
            ShapeKind::Merge(_) => cx.report.note("merge paths"),
            ShapeKind::RoundCorners(_) => cx.report.note("round corners"),
            ShapeKind::PuckerBloat(_) | ShapeKind::Twist(_) | ShapeKind::ZigZag(_) | ShapeKind::OffsetPath(_) => {
                cx.report.note("path modifiers (pucker, twist, zig-zag, offset)")
            }
            _ => cx.report.note("shape items AnimateStrike doesn't know"),
        }
        *count += 1;
        if *count > MAX_PATHS {
            cx.report.note("more shapes than one layer may hold (the rest left out)");
            break;
        }
    }
    if opacity < 1.0 {
        for e in out.iter_mut().skip(start) {
            fade(e, opacity);
        }
    }
    paths
}

/// Multiplies a drawing object's paint by `opacity` (an instance gets an alpha effect).
pub(crate) fn fade(e: &mut Element, opacity: f32) {
    match &mut e.kind {
        ElementKind::Shape(sh) => {
            match &mut sh.fill {
                Some(Paint::Solid(c)) => c.a *= opacity,
                Some(Paint::Linear { stops, .. } | Paint::Radial { stops, .. }) => stops.iter_mut().for_each(|s| s.color.a *= opacity),
                _ => {}
            }
            if let Some(s) = &mut sh.stroke {
                s.color.a *= opacity;
            }
        }
        ElementKind::Symbol { .. } => {
            let a = match e.color {
                ColorEffect::Alpha(a) => a,
                _ => 1.0,
            };
            e.color = ColorEffect::Alpha(a * opacity);
        }
        _ => {}
    }
}

/// The scale a transform gives lengths (the square root of its area factor).
fn scale_of(m: &Affine) -> f32 {
    (m.m[0] * m.m[3] - m.m[1] * m.m[2]).abs().sqrt()
}

fn stroke_of(color: anicraft_doc::Rgba, width: f32, cap: Option<i64>, join: Option<i64>, miter: Option<f64>) -> Stroke {
    let mut s = Stroke::new(color, width);
    s.style = StrokeStyle {
        cap: match cap {
            Some(1) => Cap::Butt,
            Some(3) => Cap::Square,
            _ => Cap::Round,
        },
        join: match join {
            Some(1) => Join::Miter,
            Some(3) => Join::Bevel,
            _ => Join::Round,
        },
        miter_limit: miter.filter(|m| m.is_finite() && *m >= 1.0).unwrap_or(4.0) as f32,
        ..StrokeStyle::default()
    };
    s
}

/// The value of a property, or its first key's (noted: shapes don't animate yet).
fn value(cx: &mut Cx, a: &Option<Animated>) -> Option<Vec<f64>> {
    if a.as_ref().is_some_and(|a| matches!(a.read().value, PropValue::Keys(_))) {
        cx.report.note("animated shapes and colours (held at their first frame)");
    }
    first_nums(a)
}

fn scalar(cx: &mut Cx, a: &Option<Animated>) -> Option<f64> {
    value(cx, a).and_then(|v| v.first().copied()).filter(|v| v.is_finite())
}

fn vec2(cx: &mut Cx, a: &Option<Animated>) -> Vec2 {
    let v = value(cx, a).unwrap_or_default();
    let g = |i: usize| v.get(i).copied().filter(|x| x.is_finite()).unwrap_or(0.0) as f32;
    Vec2::new(g(0), g(1))
}

fn color(cx: &mut Cx, a: &Option<Animated>) -> [f64; 4] {
    if a.as_ref().is_some_and(|a| matches!(a.read().value, PropValue::Keys(_))) {
        cx.report.note("animated shapes and colours (held at their first frame)");
    }
    let j = a.as_ref().and_then(|a| match a.read().value {
        PropValue::Static(j) => Some(j.clone()),
        PropValue::Keys(k) => k.first().and_then(|k| k.s).cloned(),
        PropValue::None => None,
    });
    j.as_ref().and_then(craft_lottie::color).unwrap_or([0.0, 0.0, 0.0, 1.0])
}

/// A rectangle centred on `p`, `s` wide and high, its corners rounded by `r`.
fn rect(p: Vec2, s: Vec2, r: f32) -> Sub {
    let (hw, hh) = (s.x.abs() / 2.0, s.y.abs() / 2.0);
    let r = r.max(0.0).min(hw).min(hh);
    let (l, t, rt, b) = (p.x - hw, p.y - hh, p.x + hw, p.y + hh);
    if r <= 0.0 {
        return Sub {
            start: Vec2::new(rt, t),
            segs: vec![Seg::Line(Vec2::new(rt, b)), Seg::Line(Vec2::new(l, b)), Seg::Line(Vec2::new(l, t))],
            closed: true,
        };
    }
    let k = r * (1.0 - K);
    let segs = vec![
        Seg::Line(Vec2::new(rt, b - r)),
        Seg::Cubic(Vec2::new(rt, b - k), Vec2::new(rt - k, b), Vec2::new(rt - r, b)),
        Seg::Line(Vec2::new(l + r, b)),
        Seg::Cubic(Vec2::new(l + k, b), Vec2::new(l, b - k), Vec2::new(l, b - r)),
        Seg::Line(Vec2::new(l, t + r)),
        Seg::Cubic(Vec2::new(l, t + k), Vec2::new(l + k, t), Vec2::new(l + r, t)),
        Seg::Line(Vec2::new(rt - r, t)),
        Seg::Cubic(Vec2::new(rt - k, t), Vec2::new(rt, t + k), Vec2::new(rt, t + r)),
    ];
    Sub { start: Vec2::new(rt, t + r), segs, closed: true }
}

/// An ellipse centred on `p`, `s` wide and high, as four cubics.
fn ellipse(p: Vec2, s: Vec2) -> Sub {
    let (rx, ry) = (s.x.abs() / 2.0, s.y.abs() / 2.0);
    let (kx, ky) = (rx * K, ry * K);
    let (cx, cy) = (p.x, p.y);
    let segs = vec![
        Seg::Cubic(Vec2::new(cx + kx, cy - ry), Vec2::new(cx + rx, cy - ky), Vec2::new(cx + rx, cy)),
        Seg::Cubic(Vec2::new(cx + rx, cy + ky), Vec2::new(cx + kx, cy + ry), Vec2::new(cx, cy + ry)),
        Seg::Cubic(Vec2::new(cx - kx, cy + ry), Vec2::new(cx - rx, cy + ky), Vec2::new(cx - rx, cy)),
        Seg::Cubic(Vec2::new(cx - rx, cy - ky), Vec2::new(cx - kx, cy - ry), Vec2::new(cx, cy - ry)),
    ];
    Sub { start: Vec2::new(cx, cy - ry), segs, closed: true }
}

/// A star (`sy` 1) or polygon (`sy` 2), its first point straight up from the centre, turned
/// by `r` degrees. Rounded points are drawn sharp (noted).
fn star(cx: &mut Cx, s: &craft_lottie::model::PolyStar) -> Option<Sub> {
    let p = vec2(cx, &s.position);
    let n = scalar(cx, &s.points)?.round();
    if !(3.0..=1000.0).contains(&n) {
        return None;
    }
    let n = n as usize;
    let outer = scalar(cx, &s.outer_radius).unwrap_or(0.0) as f32;
    let inner = scalar(cx, &s.inner_radius).unwrap_or(0.0) as f32;
    let turn = scalar(cx, &s.rotation).unwrap_or(0.0) as f32;
    if scalar(cx, &s.outer_roundness).is_some_and(|v| v != 0.0) || scalar(cx, &s.inner_roundness).is_some_and(|v| v != 0.0) {
        cx.report.note("rounded star and polygon points (drawn sharp)");
    }
    let is_star = s.star_type != Some(2);
    let count = if is_star { n * 2 } else { n };
    let step = std::f32::consts::TAU / count as f32;
    let at = |i: usize| {
        let a = (turn - 90.0).to_radians() + step * i as f32;
        let r = if is_star && i % 2 == 1 { inner } else { outer };
        Vec2::new(p.x + r * a.cos(), p.y + r * a.sin())
    };
    Some(Sub { start: at(0), segs: (1..count).map(|i| Seg::Line(at(i))).collect(), closed: true })
}

/// A Bézier path item: vertices with in and out tangents relative to them.
fn bezier(cx: &mut Cx, a: &Option<Animated>, closed: bool) -> Option<Sub> {
    let a = a.as_ref()?;
    let j: Json = match a.read().value {
        PropValue::Static(j) => j.clone(),
        PropValue::Keys(k) => {
            cx.report.note("animated shapes and colours (held at their first frame)");
            k.first().and_then(|k| k.s).cloned()?
        }
        PropValue::None => return None,
    };
    let b = craft_lottie::Bezier::from_json(&j, closed)?;
    let v = |i: usize| b.vertices.get(i).map(|p| Vec2::new(p[0] as f32, p[1] as f32));
    let o = |i: usize| b.out_tangents.get(i).map_or(Vec2::ZERO, |p| Vec2::new(p[0] as f32, p[1] as f32));
    let inn = |i: usize| b.in_tangents.get(i).map_or(Vec2::ZERO, |p| Vec2::new(p[0] as f32, p[1] as f32));
    let n = b.vertices.len();
    let start = v(0)?;
    let mut segs = Vec::with_capacity(n);
    let last = if b.closed { n } else { n.saturating_sub(1) };
    for i in 0..last {
        let j = (i + 1) % n;
        let (p0, p1) = (v(i)?, v(j)?);
        segs.push(Seg::Cubic(p0 + o(i), p1 + inn(j), p1));
    }
    let ok = std::iter::once(start)
        .chain(segs.iter().map(|s| match s {
            Seg::Line(p) | Seg::Cubic(_, _, p) => *p,
        }))
        .all(|p| p.x.is_finite() && p.y.is_finite());
    ok.then_some(Sub { start, segs, closed: b.closed })
}

/// A linear (`t` 1) or radial (`t` 2) gradient fill, its points placed by `m`.
fn gradient(
    cx: &mut Cx,
    colors: Option<&craft_lottie::model::GradientColors>,
    start: &Option<Animated>,
    end: &Option<Animated>,
    kind: Option<i64>,
    opacity: f64,
    m: &Affine,
) -> Option<Paint> {
    let colors = colors?;
    let n = colors.count.unwrap_or(0).max(0) as usize;
    let flat = match colors.stops.as_ref()?.read().value {
        PropValue::Static(j) => j.clone(),
        PropValue::Keys(k) => {
            cx.report.note("animated shapes and colours (held at their first frame)");
            k.first().and_then(|k| k.s).cloned()?
        }
        PropValue::None => return None,
    };
    let g = Gradient::from_flat(&flat, n)?;
    let alpha_at = |t: f64| -> f64 {
        let o = &g.opacities;
        match o.iter().position(|(p, _)| *p >= t) {
            None => o.last().map_or(1.0, |x| x.1),
            Some(0) => o.first().map_or(1.0, |x| x.1),
            Some(i) => {
                let (a, b) = (o[i - 1], o[i]);
                let span = (b.0 - a.0).max(1e-9);
                a.1 + (b.1 - a.1) * ((t - a.0) / span)
            }
        }
    };
    let stops: Vec<GradientStop> = g
        .colors
        .iter()
        .map(|(t, c)| GradientStop { offset: (*t as f32).clamp(0.0, 1.0), color: rgba([c[0], c[1], c[2], alpha_at(*t)], opacity) })
        .collect();
    if stops.is_empty() {
        return None;
    }
    let (s, e) = (m.apply(vec2(cx, start)), m.apply(vec2(cx, end)));
    Some(if kind == Some(2) {
        let radius = ((e.x - s.x).powi(2) + (e.y - s.y).powi(2)).sqrt();
        Paint::Radial {
            center: s,
            radius: radius.max(1e-3),
            stops,
            spread: Spread::default(),
            linear_rgb: false,
            focal: 0.0,
            matrix: Affine::IDENTITY,
        }
    } else {
        Paint::Linear { start: s, end: e, stops, spread: Spread::default(), linear_rgb: false }
    })
}

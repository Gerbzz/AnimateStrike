//! The Magic Wand (ADR 0142, P-018): a click on a bitmap that has been broken apart selects the
//! area of joined pixels whose colour is near the clicked pixel's, as the reference app's wand
//! does. It is the Lasso with a loop the bitmap draws: the area's edge is traced from the
//! pixels, mapped onto the stage through the fill's matrix, and handed to the same cut
//! (`cmds_raw::select_cut`), so what it selects moves, deletes, recolours and heals on
//! deselecting exactly as a lasso selection does.
//!
//! Everything is bounded: the bitmap's size, the pixel edges traced, and the points of the loop
//! (thinned further, and said so, when the area's edge is very ragged).

use crate::cmds_draw::MAX_EXTENT;
use crate::cmds_raw::{Found, select_cut};
use crate::merge::mergeable;
use crate::params::*;
use crate::{CommandSpec, EngineError, Result, Session};
use anicraft_doc::{Element, ElementId, ElementKind, LayerId, Paint, Pixels};
use anicraft_geom::{Affine, Path, Rect, Vec2, trace};
use serde_json::{Value, json};
use std::sync::Arc;

/// The largest bitmap the wand reads (pixels): Trace Bitmap's limit.
pub const MAX_WAND_PIXELS: usize = 4096 * 4096;
/// The most pixel edges an area's outline may have before it is refused.
pub const MAX_WAND_EDGES: usize = 2_000_000;
/// The most points the selection's loops have together (the Lasso's limit for one loop).
pub const MAX_WAND_POINTS: usize = 10_000;
/// The widest threshold (the reference app's range, 0 to 200).
pub const MAX_THRESHOLD: u32 = 200;
/// The threshold when none is given (the reference app's default).
pub const DEFAULT_THRESHOLD: u32 = 10;

/// How closely the selection's edge follows the pixels' edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Smoothing {
    Pixels,
    Rough,
    #[default]
    Normal,
    Smooth,
}

impl Smoothing {
    pub const ALL: [Smoothing; 4] = [Smoothing::Pixels, Smoothing::Rough, Smoothing::Normal, Smoothing::Smooth];

    pub fn key(self) -> &'static str {
        match self {
            Smoothing::Pixels => "pixels",
            Smoothing::Rough => "rough",
            Smoothing::Normal => "normal",
            Smoothing::Smooth => "smooth",
        }
    }

    pub fn from_key(k: &str) -> Option<Smoothing> {
        Smoothing::ALL.into_iter().find(|s| s.key() == k)
    }

    /// How far the edge may leave the pixels' edges, in bitmap pixels.
    pub fn tolerance(self) -> f32 {
        match self {
            Smoothing::Pixels => 0.0,
            Smoothing::Rough => 0.5,
            Smoothing::Normal => 1.0,
            Smoothing::Smooth => 2.0,
        }
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: "raw.select_wand",
        label: "Magic Wand Selection",
        menu: "",
        shortcut: None,
        params: "{x, y (stage coordinates), threshold? (0..=200, default 10: how far each of a pixel's red, green, blue and alpha, 0 to 255, may be from the clicked pixel's), smoothing?: pixels|rough|normal|smooth (default normal: the selection's edge may leave the pixels' edges by 0, 0.5, 1 or 2 bitmap pixels), add?: bool} the Lasso's Magic Wand: on the topmost filled shape under the point, which must be a bitmap that has been broken apart (Modify › Break Apart), selects the area of pixels joined to the clicked one, side to side, whose colour is within the threshold of it. The bitmap is cut along the area's edge, as the Lasso cuts (deselecting heals it). In a tiled bitmap fill the area stays within the copy clicked. Bitmaps of up to 4096 × 4096 pixels → {selected, cut, whole, pixels: the area's size in bitmap pixels, points: the points of its edge, edge_tolerance: how far (in bitmap pixels) the edge may leave the pixels' edges (more than the smoothing asked for when the edge had to be thinned to 10,000 points)}",
        mutates: true,
        run: select_wand,
    }]
}

/// A flooded area: the mask over the whole bitmap, its bounding cells and its size.
struct Area {
    mask: Vec<u8>,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    pixels: usize,
}

/// Whether two pixels are within `threshold` on every channel (two wholly transparent pixels
/// are alike whatever colour they hide).
fn alike(a: &[u8], b: &[u8], threshold: u8) -> bool {
    let alpha = |c: &[u8]| c.get(3).copied().unwrap_or(0);
    (alpha(a) == 0 && alpha(b) == 0) || (a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.abs_diff(*y) <= threshold))
}

/// The pixels joined to `(sx, sy)` through left, right, up and down neighbours that are
/// [`alike`] the clicked one: a scanline fill, each pixel visited once. `None` when the bitmap's
/// data doesn't match its size.
fn flood(px: &Pixels, sx: usize, sy: usize, threshold: u8) -> Option<Area> {
    let (w, h) = (px.width as usize, px.height as usize);
    if w == 0 || h == 0 || sx >= w || sy >= h || px.rgba.len() != w.checked_mul(h)?.checked_mul(4)? {
        return None;
    }
    let at = |i: usize| px.rgba.get(i * 4..i * 4 + 4).unwrap_or(&[]);
    let seed: Vec<u8> = at(sy * w + sx).to_vec();
    let mut mask = vec![0u8; w * h];
    let mut area = Area { mask: Vec::new(), x0: sx, y0: sy, x1: sx, y1: sy, pixels: 0 };
    let mut todo = vec![(sx, sy)];
    while let Some((x, y)) = todo.pop() {
        let row = y * w;
        let open = |mask: &[u8], x: usize| mask.get(row + x).is_some_and(|m| *m == 0) && alike(at(row + x), &seed, threshold);
        if !open(&mask, x) {
            continue;
        }
        let (mut l, mut r) = (x, x);
        while l > 0 && open(&mask, l - 1) {
            l -= 1;
        }
        while r + 1 < w && open(&mask, r + 1) {
            r += 1;
        }
        if let Some(run) = mask.get_mut(row + l..=row + r) {
            run.fill(1);
        }
        area.pixels += r - l + 1;
        (area.x0, area.x1, area.y0, area.y1) = (area.x0.min(l), area.x1.max(r), area.y0.min(y), area.y1.max(y));
        // The start of each run of open pixels in the rows above and below.
        for ny in [y.checked_sub(1), (y + 1 < h).then_some(y + 1)].into_iter().flatten() {
            let nrow = ny * w;
            let free = |x: usize| mask.get(nrow + x).is_some_and(|m| *m == 0) && alike(at(nrow + x), &seed, threshold);
            let mut inside = false;
            for nx in l..=r {
                let f = free(nx);
                if f && !inside {
                    todo.push((nx, ny));
                }
                inside = f;
            }
        }
    }
    area.mask = mask;
    Some(area)
}

/// The area's own cells (its bounding box cut out of the mask) and how many cell edges lie
/// between a cell in it and one outside.
fn crop(a: &Area, w: usize) -> (Vec<u8>, usize, usize, usize) {
    let (bw, bh) = (a.x1 - a.x0 + 1, a.y1 - a.y0 + 1);
    let mut cells = Vec::with_capacity(bw * bh);
    for y in a.y0..=a.y1 {
        cells.extend_from_slice(a.mask.get(y * w + a.x0..=y * w + a.x1).unwrap_or(&[]));
    }
    let on = |x: usize, y: usize| cells.get(y * bw + x).is_some_and(|m| *m != 0);
    let mut edges = 0usize;
    for y in 0..bh {
        for x in 0..bw {
            let here = on(x, y);
            edges += usize::from(here && (x == 0 || x + 1 == bw)) + usize::from(here && (y == 0 || y + 1 == bh));
            edges += usize::from(x + 1 < bw && here != on(x + 1, y)) + usize::from(y + 1 < bh && here != on(x, y + 1));
        }
    }
    (cells, bw, bh, edges)
}

/// The area's edge as loops in bitmap pixels, thinned to the smoothing asked for, and further
/// (twice as loosely each time) until they have [`MAX_WAND_POINTS`] points together. Returns the
/// loops and the tolerance used; `None` when even the loosest is too many.
fn edge_loops(raw: Vec<Vec<Vec2>>, smoothing: Smoothing) -> Option<(Vec<Vec<Vec2>>, f32)> {
    let mut tol = smoothing.tolerance();
    for _ in 0..8 {
        let loops: Vec<Vec<Vec2>> = raw.iter().map(|l| trace::simplify_loop(l, tol)).collect();
        if loops.iter().map(Vec::len).sum::<usize>() <= MAX_WAND_POINTS {
            return Some((loops, tol));
        }
        tol = (tol * 2.0).max(0.5);
    }
    None
}

/// The topmost filled shape under `at` on the layers a selection gathers from.
fn shape_under(s: &Session, at: Vec2) -> Option<(LayerId, Arc<Element>)> {
    let layers: Vec<LayerId> = s.timeline().layers.iter().map(|l| l.id).filter(|l| s.gathers(*l)).collect();
    layers.into_iter().find_map(|l| {
        let hit = s.elements_on(l).into_iter().rev().find(|e| matches!(&e.kind, ElementKind::Shape(sh) if sh.fill.is_some() && sh.path.contains(at, &e.transform, sh.fill_rule)));
        hit.map(|e| (l, e))
    })
}

fn near(a: &Affine, b: &Affine) -> bool {
    a.m.iter().zip(&b.m).all(|(x, y)| (x - y).abs() <= 1e-3 * (1.0 + x.abs().max(y.abs())))
}

fn select_wand(s: &mut Session, p: &Value) -> Result<Value> {
    let at = Vec2::new(f32_req(p, "x")?, f32_req(p, "y")?);
    if !(at.x.abs() <= MAX_EXTENT && at.y.abs() <= MAX_EXTENT) {
        return Err(EngineError::Param("the point is too far from the stage".into()));
    }
    let threshold = match opt_u32(p, "threshold")? {
        None => DEFAULT_THRESHOLD,
        Some(t) if t <= MAX_THRESHOLD => t,
        Some(_) => return Err(EngineError::Param(format!("param 'threshold' must be between 0 and {MAX_THRESHOLD}"))),
    };
    let smoothing = match opt_str(p, "smoothing")? {
        None => Smoothing::default(),
        Some(k) => Smoothing::from_key(k).ok_or_else(|| EngineError::Param(format!("param 'smoothing' must be pixels, rough, normal or smooth, not '{k}'")))?,
    };
    let add = opt_bool(p, "add")?.unwrap_or(false);
    let nothing = |s: &mut Session| {
        if !add {
            s.selection.clear();
        }
        Ok(json!({"selected": s.selection.id_list(), "cut": 0, "whole": 0, "pixels": 0, "points": 0, "edge_tolerance": smoothing.tolerance()}))
    };
    // A click on nothing deselects, as the Lasso's does.
    let Some((layer, el)) = shape_under(s, at) else { return nothing(s) };
    let ElementKind::Shape(sh) = &el.kind else { return nothing(s) };
    let Some(Paint::Bitmap { bitmap, repeat, matrix }) = &sh.fill else {
        return Err(EngineError::State("the Magic Wand selects areas of colour in a bitmap that has been broken apart; this is a shape with a colour or gradient fill (select it with the Selection tool)".into()));
    };
    if !sh.merge {
        return Err(EngineError::State("the Magic Wand selects areas of colour in a bitmap that has been broken apart: break this one apart first (Modify › Break Apart)".into()));
    }
    let to_stage = el.transform.mul(matrix);
    let to_px = to_stage.inverse().filter(Affine::is_finite).ok_or_else(|| EngineError::State("the bitmap fill has no size here".into()))?;
    let px = s.doc.bitmap(*bitmap).and_then(|b| b.pixels()).ok_or_else(|| EngineError::State("the bitmap's image can't be read".into()))?;
    let (w, h) = (px.width as usize, px.height as usize);
    if w == 0 || h == 0 {
        return Err(EngineError::State("the bitmap's image is empty".into()));
    }
    if w.saturating_mul(h) > MAX_WAND_PIXELS {
        return Err(EngineError::State(format!("the Magic Wand reads bitmaps of up to {} million pixels, and this one has {:.1} million: trace it (Modify › Bitmap › Trace Bitmap) or use the Lasso", MAX_WAND_PIXELS / 1_000_000, (w * h) as f64 / 1e6)));
    }
    let q = to_px.apply(at);
    if !q.is_finite() {
        return Err(EngineError::State("the bitmap fill has no size here".into()));
    }
    // A tiled fill: the copy of the image the click is in.
    let (wf, hf) = (w as f32, h as f32);
    let tile = if *repeat { Vec2::new((q.x / wf).floor() * wf, (q.y / hf).floor() * hf) } else { Vec2::ZERO };
    let cell = |v: f32, n: usize| (v.floor().max(0.0) as usize).min(n - 1);
    let area = flood(&px, cell(q.x - tile.x, w), cell(q.y - tile.y, h), threshold as u8).ok_or_else(|| EngineError::State("the bitmap's image can't be read".into()))?;
    let (cells, bw, bh, edges) = crop(&area, w);
    if edges > MAX_WAND_EDGES {
        return Err(EngineError::State(format!("that area's edge is too ragged to select at once ({edges} pixel edges; the limit is {MAX_WAND_EDGES}): try another threshold, or use the Lasso")));
    }
    let (loops, tolerance) = edge_loops(trace::mask_outlines(&cells, bw, bh), smoothing)
        .ok_or_else(|| EngineError::State(format!("that area's edge is too ragged to select at once (more than {MAX_WAND_POINTS} points even when thinned): try another threshold, or use the Lasso")))?;
    let place = to_stage.mul(&Affine::translate(tile.x + area.x0 as f32, tile.y + area.y0 as f32));
    let mut cutter = Path::new();
    let (mut bounds, mut points) = (Rect::EMPTY, 0);
    for lp in loops.iter().filter(|l| l.len() >= 3) {
        for (i, q) in lp.iter().enumerate() {
            let q = place.apply(*q);
            bounds.include(q);
            if i == 0 {
                cutter.move_to(q);
            } else {
                cutter.line_to(q);
            }
        }
        cutter.close();
        points += lp.len();
    }
    if points == 0 {
        return nothing(s);
    }
    // Every piece of this bitmap on the layer (an earlier cut may have left several) that the
    // area reaches.
    let pieces: Vec<ElementId> = s
        .elements_on(layer)
        .iter()
        .filter(|e| mergeable(e).is_some_and(|o| matches!(&o.fill, Some(Paint::Bitmap { bitmap: b, repeat: r, matrix: m }) if b == bitmap && r == repeat && near(&e.transform.mul(m), &to_stage))))
        .filter(|e| !s.element_bounds_on(layer, e.id).intersect(&bounds).is_empty())
        .map(|e| e.id)
        .collect();
    if !add {
        s.selection.clear();
    }
    let found: Found = vec![(layer, Vec::new(), pieces)];
    let (cut, whole) = select_cut(s, found, &cutter)?;
    Ok(json!({"selected": s.selection.id_list(), "cut": cut, "whole": whole, "pixels": area.pixels, "points": points, "edge_tolerance": tolerance}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(w: u32, h: u32, colour: impl Fn(u32, u32) -> [u8; 4]) -> Pixels {
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                rgba.extend(colour(x, y));
            }
        }
        Pixels { width: w, height: h, rgba }
    }

    /// The fill takes joined pixels within the threshold and stops at a wall.
    #[test]
    fn flood_takes_joined_pixels_within_the_threshold() {
        // Two rooms with a wall between; the right room is a shade darker and has two more
        // wall pixels in it.
        let px = pixels(9, 5, |x, y| match (x, y) {
            (4, _) => [0, 0, 0, 255],
            (5, 0) => [0, 0, 0, 255],
            (6, 1) => [0, 0, 0, 255],
            (x, _) if x > 4 => [180, 180, 180, 255],
            _ => [200, 200, 200, 255],
        });
        let left = flood(&px, 1, 2, 10).expect("reads");
        assert_eq!((left.pixels, left.x0, left.x1, left.y0, left.y1), (20, 0, 3, 0, 4));
        let right = flood(&px, 7, 3, 10).expect("reads");
        assert_eq!(right.pixels, 18, "the right room without its two wall pixels");
        // A threshold wide enough for the shade still stops at the wall.
        assert_eq!(flood(&px, 1, 2, 30).expect("reads").pixels, 20);
        // Wide enough for everything: the whole bitmap.
        assert_eq!(flood(&px, 1, 2, 255).expect("reads").pixels, 45);
        // Data that doesn't match its size, or a start outside it, reads nothing.
        assert!(flood(&Pixels { width: 9, height: 5, rgba: vec![0; 7] }, 0, 0, 0).is_none());
        assert!(flood(&px, 9, 0, 0).is_none());
    }

    /// Wholly transparent pixels are alike whatever colour they hide.
    #[test]
    fn transparent_pixels_are_one_area() {
        let px = pixels(4, 1, |x, _| [x as u8 * 60, 0, 0, 0]);
        assert_eq!(flood(&px, 0, 0, 0).expect("reads").pixels, 4);
    }

    /// A ragged edge is thinned until it fits, and the tolerance says by how much.
    #[test]
    fn edges_are_thinned_to_the_limit() {
        let saw: Vec<Vec2> = (0..40_000).map(|i| Vec2::new(i as f32 * 0.5, if i % 2 == 0 { 0.0 } else { 1.0 })).chain([Vec2::new(20_000.0, 500.0), Vec2::new(0.0, 500.0)]).collect();
        let (loops, tol) = edge_loops(vec![saw.clone()], Smoothing::Pixels).expect("fits when thinned");
        assert!(loops[0].len() <= MAX_WAND_POINTS && tol >= 0.5, "{} points at {tol}", loops[0].len());
        let (exact, tol) = edge_loops(vec![saw[..100].to_vec()], Smoothing::Pixels).expect("fits");
        assert_eq!((exact[0].len(), tol), (100, 0.0), "an edge that fits is kept as traced");
    }
}

//! Mask → outlines: closed iso-contours of a grid of values (Paint Bucket regions).
//!
//! Marching squares at level 0.5 over cell centres, with linear interpolation along cell edges
//! and saddles resolved by the cell average, gives closed, non-intersecting loops: outer
//! boundaries and holes, which fill correctly with the even-odd rule whatever their direction.
//!
//! Ported from PhotoCraft's mask tracer (`vector::trace::contours`, same project family, MIT OR
//! Apache-2.0) and reviewed: values are read through a bounds-checked accessor (no indexing that
//! a bad size could push out of range), the grid size is validated, and points come back in
//! cell units for the caller to map. Curve fitting is `crate::fit_curve`.

use crate::Vec2;
use std::collections::HashMap;

/// Largest grid traced (cells).
pub const MAX_CELLS: usize = 16_000_000;

/// Closed contours at level 0.5 of `values` (row-major, `w × h`); cell `(x, y)` has its centre
/// at `(x + 0.5, y + 0.5)`. Values outside the grid count as 0. Empty when the sizes disagree.
pub fn contours(values: &[f32], w: usize, h: usize) -> Vec<Vec<Vec2>> {
    contours_of(values.len(), w, h, |i| values.get(i).copied().unwrap_or(0.0))
}

/// The outlines of a mask of cells that are in (not zero) or out, exactly along the cells'
/// edges: every point is a cell corner, and only the corners where the outline turns are kept
/// (the Magic Wand's area, ADR 0142). Cell `(x, y)` is the square from `(x, y)` to
/// `(x + 1, y + 1)`. Where two cells touch only at a corner the outline passes through that
/// point twice; filled by the even-odd rule it covers exactly the cells.
pub fn mask_outlines(mask: &[u8], w: usize, h: usize) -> Vec<Vec<Vec2>> {
    // The contour at one half runs along the cells' edges and cuts each corner from the middle
    // of one edge to the middle of the next: put the corners back.
    let on_grid = |v: f32| (v - v.round()).abs() < 1e-3;
    contours_of(mask.len(), w, h, |i| if mask.get(i).is_some_and(|m| *m != 0) { 1.0 } else { 0.0 })
        .into_iter()
        .filter_map(|lp| {
            let n = lp.len();
            let mut out: Vec<Vec2> = Vec::with_capacity(n);
            for (i, a) in lp.iter().enumerate() {
                let b = lp.get((i + 1) % n).copied().unwrap_or(*a);
                // From the middle of an upright edge to the middle of a level one (or the other
                // way): the corner between them is where one's x meets the other's y.
                if on_grid(a.x) && on_grid(b.y) && !on_grid(a.y) && !on_grid(b.x) {
                    out.push(Vec2::new(a.x.round(), b.y.round()));
                } else if on_grid(a.y) && on_grid(b.x) && !on_grid(a.x) && !on_grid(b.y) {
                    out.push(Vec2::new(b.x.round(), a.y.round()));
                }
            }
            (out.len() >= 4).then_some(out)
        })
        .collect()
}

fn contours_of(len: usize, w: usize, h: usize, value: impl Fn(usize) -> f32) -> Vec<Vec<Vec2>> {
    if w == 0 || h == 0 || w.saturating_mul(h) != len || len > MAX_CELLS {
        return Vec::new();
    }
    let (wi, hi) = (w as i64, h as i64);
    let get = |x: i64, y: i64| -> f32 {
        if x < 0 || y < 0 || x >= wi || y >= hi {
            return 0.0;
        }
        value((y * wi + x) as usize)
    };
    let lvl = 0.5f32;
    let point = |a: (i64, i64), b: (i64, i64)| -> Vec2 {
        let (va, vb) = (get(a.0, a.1), get(b.0, b.1));
        let t = if (vb - va).abs() > 1e-9 { ((lvl - va) / (vb - va)).clamp(0.0, 1.0) } else { 0.5 };
        let (ax, ay) = (a.0 as f32 + 0.5, a.1 as f32 + 0.5);
        let (bx, by) = (b.0 as f32 + 0.5, b.1 as f32 + 0.5);
        Vec2::new(ax + (bx - ax) * t, ay + (by - ay) * t)
    };
    // Edge ids: horizontal edge between (x,y)-(x+1,y) = (x, y, 0); vertical (x,y)-(x,y+1) = (x, y, 1).
    // Segments go edge → edge with the inside on the left (y down).
    let mut next: HashMap<(i64, i64, u8), (i64, i64, u8)> = HashMap::new();
    for cy in -1..hi {
        for cx in -1..wi {
            let tl = get(cx, cy) >= lvl;
            let tr = get(cx + 1, cy) >= lvl;
            let br = get(cx + 1, cy + 1) >= lvl;
            let bl = get(cx, cy + 1) >= lvl;
            let idx = u8::from(tl) | (u8::from(tr) << 1) | (u8::from(br) << 2) | (u8::from(bl) << 3);
            if idx == 0 || idx == 15 {
                continue;
            }
            let top = (cx, cy, 0u8);
            let bottom = (cx, cy + 1, 0u8);
            let left = (cx, cy, 1u8);
            let right = (cx + 1, cy, 1u8);
            let centre = || (get(cx, cy) + get(cx + 1, cy) + get(cx + 1, cy + 1) + get(cx, cy + 1)) / 4.0 >= lvl;
            let mut seg = |a, b| {
                next.insert(a, b);
            };
            match idx {
                1 => seg(left, top),
                2 => seg(top, right),
                3 => seg(left, right),
                4 => seg(right, bottom),
                5 => {
                    if centre() {
                        seg(left, bottom);
                        seg(right, top);
                    } else {
                        seg(left, top);
                        seg(right, bottom);
                    }
                }
                6 => seg(top, bottom),
                7 => seg(left, bottom),
                8 => seg(bottom, left),
                9 => seg(bottom, top),
                10 => {
                    if centre() {
                        seg(top, left);
                        seg(bottom, right);
                    } else {
                        seg(top, right);
                        seg(bottom, left);
                    }
                }
                11 => seg(bottom, right),
                12 => seg(right, left),
                13 => seg(right, top),
                14 => seg(top, left),
                _ => {}
            }
        }
    }
    let edge_point = |e: (i64, i64, u8)| if e.2 == 0 { point((e.0, e.1), (e.0 + 1, e.1)) } else { point((e.0, e.1), (e.0, e.1 + 1)) };
    let mut keys: Vec<(i64, i64, u8)> = next.keys().copied().collect();
    keys.sort_unstable_by_key(|k| (k.1, k.0, k.2));
    let mut out = Vec::new();
    for start in keys {
        if !next.contains_key(&start) {
            continue;
        }
        let mut lp = Vec::new();
        let mut cur = start;
        while let Some(n) = next.remove(&cur) {
            lp.push(edge_point(cur));
            cur = n;
            if cur == start {
                break;
            }
        }
        // Drop consecutive duplicates (interpolation can land on a corner).
        lp.dedup_by(|a, b| a.distance(*b) < 1e-6);
        if lp.len() >= 3 {
            out.push(lp);
        }
    }
    out
}

/// A closed loop with the points left out that lie within `tol` of the line between the ones
/// kept (Douglas and Peucker's rule, from the two points farthest apart). Never fewer than three
/// points; a loop that short, or a tolerance that isn't above zero, comes back as it is. The
/// work list is a stack on the heap, so a long loop can't overflow the call stack.
pub fn simplify_loop(points: &[Vec2], tol: f32) -> Vec<Vec2> {
    let n = points.len();
    if n <= 3 || !(tol.is_finite() && tol > 0.0) {
        return points.to_vec();
    }
    let at = |i: usize| points.get(i % n).copied().unwrap_or(Vec2::ZERO);
    // Split the loop at its first point and the one farthest from it.
    let far = (1..n).max_by(|&a, &b| at(a).distance(at(0)).total_cmp(&at(b).distance(at(0)))).unwrap_or(n / 2);
    let mut keep = vec![false; n];
    if let Some(k) = keep.get_mut(0) {
        *k = true;
    }
    if let Some(k) = keep.get_mut(far) {
        *k = true;
    }
    // Spans `lo..=hi` of indices (past `n` wraps to the start).
    let mut todo = vec![(0usize, far), (far, n)];
    while let Some((lo, hi)) = todo.pop() {
        let (a, b) = (at(lo), at(hi));
        let mut worst = (0.0f32, lo);
        for i in lo + 1..hi {
            let d = crate::segment_distance(at(i), a, b);
            if d > worst.0 {
                worst = (d, i);
            }
        }
        if worst.0 > tol {
            if let Some(k) = keep.get_mut(worst.1 % n) {
                *k = true;
            }
            todo.push((lo, worst.1));
            todo.push((worst.1, hi));
        }
    }
    let out: Vec<Vec2> = points.iter().zip(&keep).filter(|(_, k)| **k).map(|(p, _)| *p).collect();
    if out.len() >= 3 { out } else { points.to_vec() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(w: usize, h: usize, inside: impl Fn(usize, usize) -> bool) -> Vec<f32> {
        (0..w * h).map(|i| if inside(i % w, i / w) { 1.0 } else { 0.0 }).collect()
    }

    /// A staircase along a diagonal becomes the diagonal; corners farther out than the
    /// tolerance stay, and a triangle is never thinned.
    #[test]
    fn simplify_loop_keeps_what_the_tolerance_asks() {
        let mut stairs = vec![Vec2::new(0.0, 0.0)];
        for i in 0..50 {
            stairs.push(Vec2::new(i as f32 + 1.0, i as f32));
            stairs.push(Vec2::new(i as f32 + 1.0, i as f32 + 1.0));
        }
        stairs.push(Vec2::new(0.0, 50.0));
        let out = simplify_loop(&stairs, 1.0);
        assert!(out.len() < 8, "{} points left", out.len());
        for corner in [Vec2::new(0.0, 0.0), Vec2::new(50.0, 50.0), Vec2::new(0.0, 50.0)] {
            assert!(out.contains(&corner), "{corner:?} stays");
        }
        for p in &stairs {
            let d = (0..out.len()).map(|i| crate::segment_distance(*p, out[i], out[(i + 1) % out.len()])).fold(f32::MAX, f32::min);
            assert!(d <= 1.0 + 1e-4, "{p:?} is {d} away");
        }
        assert_eq!(simplify_loop(&stairs, 0.0), stairs);
        let tri = [Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)];
        assert_eq!(simplify_loop(&tri, 100.0), tri);
        // A long loop is no deeper for the machine than a short one.
        let ring: Vec<Vec2> = (0..200_000).map(|i| { let a = i as f32 * 3.1e-5; Vec2::new(a.cos() * 1e4, a.sin() * 1e4) }).collect();
        assert!(simplify_loop(&ring, 0.5).len() < ring.len());
    }

    #[test]
    fn a_square_and_a_ring() {
        let sq = grid(10, 10, |x, y| (2..8).contains(&x) && (2..8).contains(&y));
        let loops = contours(&sq, 10, 10);
        assert_eq!(loops.len(), 1);
        let xs: Vec<f32> = loops[0].iter().map(|p| p.x).collect();
        let (lo, hi) = (xs.iter().copied().fold(f32::INFINITY, f32::min), xs.iter().copied().fold(0.0, f32::max));
        assert!((lo - 2.0).abs() < 0.01 && (hi - 8.0).abs() < 0.01, "{lo}..{hi}: edges halfway between cells");
        // A ring has an outer boundary and a hole.
        let ring = grid(20, 20, |x, y| (2..18).contains(&x) && (2..18).contains(&y) && !((7..13).contains(&x) && (7..13).contains(&y)));
        assert_eq!(contours(&ring, 20, 20).len(), 2);
        // A mask of the same cells: the same two loops, on the cells' corners exactly.
        let mask: Vec<u8> = ring.iter().map(|v| u8::from(*v > 0.5)).collect();
        let exact = mask_outlines(&mask, 20, 20);
        assert_eq!(exact.iter().map(Vec::len).collect::<Vec<_>>(), [4, 4]);
        for corner in [Vec2::new(2.0, 2.0), Vec2::new(18.0, 18.0), Vec2::new(7.0, 7.0), Vec2::new(13.0, 13.0)] {
            assert!(exact.iter().any(|l| l.contains(&corner)), "{corner:?} in {exact:?}");
        }
        assert!(mask_outlines(&mask, 20, 19).is_empty(), "a size that disagrees traces nothing");
        // An L of three cells has six corners and the area of three cells.
        let l = mask_outlines(&[1, 0, 1, 1], 2, 2);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].len(), 6);
        assert!((crate::polygons::area(&l).abs() - 3.0).abs() < 1e-6);
        // Two cells touching at a corner: their squares, meeting at the point between them
        // (one outline that passes through it twice).
        let two = mask_outlines(&[1, 0, 0, 1], 2, 2);
        assert_eq!(two.iter().map(Vec::len).sum::<usize>(), 8);
        assert_eq!(two.iter().flatten().filter(|p| **p == Vec2::new(1.0, 1.0)).count(), 2);
        assert!(two.iter().flatten().all(|p| p.x.fract() == 0.0 && p.y.fract() == 0.0));
    }

    #[test]
    fn mismatched_sizes_are_empty_not_a_panic() {
        assert!(contours(&[1.0; 10], 3, 3).is_empty());
        assert!(contours(&[], 0, 0).is_empty());
        assert_eq!(contours(&[1.0], 1, 1).len(), 1, "a single cell touching the border");
    }
}

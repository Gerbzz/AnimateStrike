//! XFL shape edges → AniCraft paths.
//!
//! A `DOMShape` stores its outline as `<Edge>` elements. Each carries an `edges` string of
//! drawing commands in twips (1/20 px): `!x y` moves, `|x y` or `/x y` draws a line, `[cx cy x y`
//! or `]cx cy x y` draws a quadratic curve; `Sn` marks selection state and is skipped. Numbers
//! are decimal, or `#` hex fixed point (signed 24.8). An edge names the fill style on its
//! left (`fillStyle0`) and right (`fillStyle1`) and an optional stroke style.
//!
//! An `edges` string holds one run of segments per `!`. A command the reader doesn't know ends
//! its own run only: the runs after it are read as usual and the damaged one is counted, so the
//! import can say that part of an outline is missing (ADR 0133).
//!
//! Fill regions are grouped by fill style in one pass over the edges: each style's right-side
//! edges as drawn, its left-side edges reversed, then chained end to start into closed loops.
//! Strokes are the stroked edges in drawing order. Written from the public description of the
//! format; no Animate code involved.

use anicraft_geom::{Path, Vec2};
use std::collections::HashMap;

#[cfg(test)]
use std::cell::Cell;

/// One segment in pixels: a line (`ctrl` = None) or a quadratic curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seg {
    pub from: Vec2,
    pub ctrl: Option<Vec2>,
    pub to: Vec2,
}

impl Seg {
    fn reversed(self) -> Seg {
        Seg { from: self.to, ctrl: self.ctrl, to: self.from }
    }
}

/// An `<Edge>`: its fill styles (left, right), stroke style and segments.
#[derive(Clone, Debug, Default)]
pub struct Edge {
    pub fill_left: u32,
    pub fill_right: u32,
    pub stroke: u32,
    pub segs: Vec<Seg>,
}

/// What an `edges` attribute decodes to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parsed {
    pub segs: Vec<Seg>,
    /// Runs that stop before their end, at a command the reader doesn't know.
    pub unread: usize,
}

/// Decodes an `edges` attribute through craft-libs, run by run, and maps its neutral geometry to
/// AniCraft. The shared reader stops at the first command it doesn't know; a run starts at a
/// move and depends on nothing before it, so each is handed over on its own and only a damaged
/// run loses its end.
pub fn parse_runs(s: &str) -> Parsed {
    let mut out = Parsed::default();
    let point = |p: craft_xfl::edges::Point| Vec2::new(p.x, p.y);
    let mut rest = s;
    while !rest.is_empty() {
        // Up to the next move (`!` is ASCII, so the cut is on a character boundary).
        let end = rest.bytes().skip(1).position(|b| b == b'!').map_or(rest.len(), |i| i + 1);
        let (run, tail) = rest.split_at(end);
        rest = tail;
        let drawn = run.bytes().filter(|b| matches!(b, b'|' | b'/' | b'[' | b']')).count();
        let room = craft_xfl::edges::MAX_EDGE_SEGMENTS.saturating_sub(out.segs.len());
        if room == 0 {
            // Full: what the runs still to come would draw is left out, and counted undecoded.
            out.unread += usize::from(drawn > 0);
            continue;
        }
        let read = craft_xfl::edges::parse_edge_segments(run);
        if read.len() < drawn || read.len() > room {
            out.unread += 1;
        }
        out.segs.extend(read.into_iter().take(room).map(|segment| Seg { from: point(segment.from), ctrl: segment.control.map(point), to: point(segment.to) }));
    }
    out
}

/// The segments of an `edges` attribute (see [`parse_runs`]).
pub fn parse(s: &str) -> Vec<Seg> {
    parse_runs(s).segs
}

/// Hash key for an end point (to 1/100 px, which absorbs the format's rounding).
fn key(p: Vec2) -> (i64, i64) {
    ((p.x * 100.0).round() as i64, (p.y * 100.0).round() as i64)
}

fn push_seg(path: &mut Path, s: &Seg) {
    match s.ctrl {
        Some(q) => path.quad_to(q, s.to),
        None => path.line_to(s.to),
    };
}

/// The region of fill style `style`, as closed loops.
pub fn fill_path(edges: &[Edge], style: u32) -> Path {
    fill_region(edges, style).0
}

#[cfg(test)]
thread_local! {
    static FILL_EDGE_VISITS: Cell<usize> = const { Cell::new(0) };
    static SUCCESSOR_LOOKS: Cell<usize> = const { Cell::new(0) };
}

/// Segments of fill style `style`, in the order [`fill_region`] gathers them: each edge's
/// right-side segments as drawn, then its left-side segments reversed.
fn segs_for_fill(edges: &[Edge], style: u32) -> Vec<Seg> {
    let mut segs = Vec::new();
    for e in edges {
        #[cfg(test)]
        FILL_EDGE_VISITS.with(|c| c.set(c.get().saturating_add(1)));
        append_edge_fill(&mut segs, e, style);
    }
    segs
}

fn append_edge_fill(segs: &mut Vec<Seg>, e: &Edge, style: u32) {
    if e.fill_right == style {
        segs.extend(e.segs.iter().copied());
    }
    if e.fill_left == style {
        segs.extend(e.segs.iter().rev().map(|s| s.reversed()));
    }
}

/// Edges walked while grouping fill segments on this thread since the last take.
/// [`collect_fill_segs`] counts each edge once; [`fill_region`] counts each edge per call.
#[cfg(test)]
pub(crate) fn take_fill_edge_visits() -> usize {
    FILL_EDGE_VISITS.with(|c| c.replace(0))
}

/// Bucket entries examined while chaining a fill region on this thread since the last take.
#[cfg(test)]
pub(crate) fn take_successor_looks() -> usize {
    SUCCESSOR_LOOKS.with(|c| c.replace(0))
}

/// One pass over `edges`: each fill index's segments in the same order [`fill_region`] would
/// gather them. Style 0 (no fill) is omitted. The second value is how many edges were examined.
pub(crate) fn collect_fill_segs(edges: &[Edge]) -> (HashMap<u32, Vec<Seg>>, usize) {
    let mut buckets: HashMap<u32, Vec<Seg>> = HashMap::new();
    let mut visits = 0usize;
    for e in edges {
        visits = visits.saturating_add(1);
        if e.fill_right > 0 {
            buckets.entry(e.fill_right).or_default().extend(e.segs.iter().copied());
        }
        if e.fill_left > 0 {
            buckets.entry(e.fill_left).or_default().extend(e.segs.iter().rev().map(|s| s.reversed()));
        }
    }
    #[cfg(test)]
    FILL_EDGE_VISITS.with(|c| c.set(c.get().saturating_add(visits)));
    (buckets, visits)
}

/// Closed loops from already-gathered fill segments, and how many loops don't come back to
/// their start: part of the outline is missing there, and the loop is closed straight across
/// the gap.
///
/// Each step takes the first unused segment that starts where the last ended. A per-vertex
/// cursor walks that vertex's list: a segment's used flag only ever goes from false to true,
/// so the cursor advances past used entries and never moves back.
pub(crate) fn region_from_segs(segs: &[Seg]) -> (Path, usize) {
    let mut by_start: HashMap<(i64, i64), (Vec<usize>, usize)> = HashMap::new();
    for (i, s) in segs.iter().enumerate() {
        // Zero-length segments carry no area and would confuse the chaining.
        if key(s.from) != key(s.to) {
            by_start.entry(key(s.from)).or_default().0.push(i);
        }
    }
    let mut used = vec![false; segs.len()];
    let mut path = Path::new();
    let mut gaps = 0;
    for first in 0..segs.len() {
        if used.get(first).copied().unwrap_or(true) || segs.get(first).is_some_and(|s| key(s.from) == key(s.to)) {
            continue;
        }
        let Some(&start) = segs.get(first) else { continue };
        path.move_to(start.from);
        let mut at = first;
        let mut closed = false;
        while let Some(s) = segs.get(at).copied() {
            if let Some(u) = used.get_mut(at) {
                *u = true;
            }
            push_seg(&mut path, &s);
            if key(s.to) == key(start.from) {
                closed = true;
                break;
            }
            let next = by_start.get_mut(&key(s.to)).and_then(|(list, head)| {
                while list.get(*head).is_some_and(|&j| {
                    #[cfg(test)]
                    SUCCESSOR_LOOKS.with(|c| c.set(c.get().saturating_add(1)));
                    used.get(j).copied().unwrap_or(true)
                }) {
                    *head += 1;
                }
                list.get(*head).copied()
            });
            match next {
                Some(j) => at = j,
                None => break,
            }
        }
        if !closed {
            gaps += 1;
        }
        path.close();
    }
    (path, gaps)
}

/// [`fill_path`], and how many of its loops don't come back to their start: part of the outline
/// is missing there, and the loop is closed straight across the gap.
pub fn fill_region(edges: &[Edge], style: u32) -> (Path, usize) {
    region_from_segs(&segs_for_fill(edges, style))
}

/// The stroked edges of stroke style `style`, in drawing order.
pub fn stroke_path(edges: &[Edge], style: u32) -> Path {
    stroke_path_of(edges.iter().filter(|e| e.stroke == style))
}

/// The path of the given edges, in the order given: a run continues while each segment starts
/// where the last ended, and a gap starts a new move.
pub(crate) fn stroke_path_of<'a>(edges: impl IntoIterator<Item = &'a Edge>) -> Path {
    let mut path = Path::new();
    let mut last: Option<Vec2> = None;
    for e in edges {
        for s in &e.segs {
            if last.is_none_or(|l| key(l) != key(s.from)) {
                path.move_to(s.from);
            }
            push_seg(&mut path, s);
            last = Some(s.to);
        }
    }
    path
}

/// The stroked edges grouped by stroke style (style 0, no stroke, is left out), each group in
/// drawing order. One pass over `edges`; each style's path is then built from its own group.
pub(crate) fn group_strokes(edges: &[Edge]) -> HashMap<u32, Vec<&Edge>> {
    let mut groups: HashMap<u32, Vec<&Edge>> = HashMap::new();
    for e in edges.iter().filter(|e| e.stroke > 0) {
        groups.entry(e.stroke).or_default().push(e);
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_commands_and_numbers() {
        let s = parse("!0 0|200 0[400 0 400 200S2/0 200!#A.8 -20");
        assert_eq!(s.len(), 3);
        assert_eq!(s[0].to, Vec2::new(10.0, 0.0), "twips to pixels");
        assert_eq!(s[1].ctrl, Some(Vec2::new(20.0, 0.0)));
        assert_eq!(s[2], Seg { from: Vec2::new(20.0, 10.0), ctrl: None, to: Vec2::new(0.0, 10.0) });
        // Hex fixed point: #A.8 = 10.5 twips; a negative two's-complement value.
        let hex = parse("!#A.8 -20|#FFFFFF.80 0");
        assert_eq!(hex[0].from, Vec2::new(0.525, -1.0));
        assert_eq!(hex[0].to, Vec2::new(-0.025, 0.0));
        assert!(parse("!1 2|x").is_empty(), "stops at garbage, never panics");
    }

    /// A command the reader doesn't know costs its own run its end, and no other run anything.
    #[test]
    fn a_damaged_run_loses_only_its_own_end() {
        let whole = parse_runs("!0 0|200 0!400 0|600 0[800 0 800 200");
        assert_eq!((whole.segs.len(), whole.unread), (3, 0));
        let cut = parse_runs("!0 0|200 0?7|300 0!400 0|600 0[800 0 800 200");
        assert_eq!(cut.unread, 1);
        assert_eq!(cut.segs, whole.segs, "the first run up to the cut, and the run after it whole");
        // Before the first move too, and a run that is nothing but the unknown command.
        let lead = parse_runs("|200 0?!400 0|600 0!?");
        assert_eq!((lead.segs.len(), lead.unread), (2, 0), "no drawing command was lost");
        assert_eq!(parse_runs("!0 0|x!0 0|200 0").unread, 1);
    }

    #[test]
    fn a_square_split_into_edges_with_fills_on_either_side() {
        // Top and right drawn clockwise with the fill on the right; bottom and left drawn the
        // other way with the fill on the left. Both describe the same square.
        let e = |l, r, d: &str| Edge { fill_left: l, fill_right: r, stroke: 1, segs: parse(d) };
        let edges = vec![e(0, 1, "!0 0|200 0|200 200"), e(1, 0, "!0 0|0 200|200 200")];
        let p = fill_path(&edges, 1);
        let lines = p.flatten(&anicraft_geom::Affine::IDENTITY, 0.1);
        assert_eq!(lines.len(), 1, "one closed loop");
        assert!(lines[0].closed);
        assert!(p.contains(Vec2::new(5.0, 5.0), &anicraft_geom::Affine::IDENTITY, anicraft_geom::FillRule::EvenOdd));
        assert!(!p.contains(Vec2::new(15.0, 5.0), &anicraft_geom::Affine::IDENTITY, anicraft_geom::FillRule::EvenOdd));
        let st = stroke_path(&edges, 1);
        assert_eq!(st.anchors().len(), 6, "two runs of two segments each, plus their starts");
        assert!(fill_path(&edges, 7).is_empty());
    }

    /// The per-style scan issue #920 replaced: every edge is walked once per fill index.
    /// Kept here so the one-pass grouping has to match it, including edge order within a
    /// region, reversed left-side segments, style 0, unused styles, and styles an edge names
    /// that no fill list would define.
    fn fill_region_scan(edges: &[Edge], style: u32) -> (Path, usize) {
        let mut segs: Vec<Seg> = Vec::new();
        for e in edges {
            if e.fill_right == style {
                segs.extend(e.segs.iter().copied());
            }
            if e.fill_left == style {
                segs.extend(e.segs.iter().rev().map(|s| s.reversed()));
            }
        }
        region_from_segs_scan(&segs)
    }

    /// Successor lookup that rescans each vertex's list from index 0. The cursor in
    /// [`region_from_segs`] has to match this order.
    fn region_from_segs_scan(segs: &[Seg]) -> (Path, usize) {
        let mut by_start: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, s) in segs.iter().enumerate() {
            if key(s.from) != key(s.to) {
                by_start.entry(key(s.from)).or_default().push(i);
            }
        }
        let mut used = vec![false; segs.len()];
        let mut path = Path::new();
        let mut gaps = 0;
        for first in 0..segs.len() {
            if used.get(first).copied().unwrap_or(true) || segs.get(first).is_some_and(|s| key(s.from) == key(s.to)) {
                continue;
            }
            let Some(&start) = segs.get(first) else { continue };
            path.move_to(start.from);
            let mut at = first;
            let mut closed = false;
            while let Some(s) = segs.get(at).copied() {
                if let Some(u) = used.get_mut(at) {
                    *u = true;
                }
                push_seg(&mut path, &s);
                if key(s.to) == key(start.from) {
                    closed = true;
                    break;
                }
                let next = by_start.get(&key(s.to)).and_then(|v| v.iter().copied().find(|&j| !used.get(j).copied().unwrap_or(true)));
                match next {
                    Some(j) => at = j,
                    None => break,
                }
            }
            if !closed {
                gaps += 1;
            }
            path.close();
        }
        (path, gaps)
    }

    /// Edges that crowd a small lattice: fills on either side (sometimes both, sometimes a
    /// style nobody lists), curves, zero-length pieces, and a mix of connected and gapped
    /// loops.
    fn crowded_edges(seed: u64, n: usize) -> Vec<Edge> {
        let mut state = seed;
        let mut next = move |m: u64| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) % m
        };
        let point = |i: u64| Vec2::new((i % 4) as f32 * 10.0, (i / 4) as f32 * 10.0);
        let mut list = Vec::new();
        let mut pen = 0u64;
        for _ in 0..n {
            let to = if next(10) == 0 { pen } else { next(16) };
            let ctrl = (next(4) == 0).then(|| Vec2::new(next(40) as f32, next(40) as f32));
            let (fill_left, fill_right) = (next(5) as u32, next(5) as u32);
            list.push(Edge { fill_left, fill_right, stroke: 0, segs: vec![Seg { from: point(pen), ctrl, to: point(to) }] });
            pen = if next(3) == 0 { next(16) } else { to };
        }
        list
    }

    #[test]
    fn one_pass_fill_regions_match_the_per_style_scan() {
        for seed in 0..40 {
            let edges = crowded_edges(seed, 10 + seed as usize * 7);
            take_fill_edge_visits();
            let (buckets, visits) = collect_fill_segs(&edges);
            assert_eq!(visits, edges.len(), "seed {seed}: grouping walks each edge once");
            assert_eq!(take_fill_edge_visits(), edges.len());
            for style in 0..=5u32 {
                let old = fill_region_scan(&edges, style);
                assert_eq!(fill_region(&edges, style), old, "seed {seed}, fill {style}: public fill_region");
                let from_bucket = match buckets.get(&style) {
                    Some(segs) => region_from_segs(segs),
                    None => region_from_segs(&[]),
                };
                if style == 0 {
                    // Style 0 is "no fill": the one-pass map omits it, matching import, while
                    // fill_region(0) still gathers edges that name 0, as it did.
                    assert!(!buckets.contains_key(&0), "seed {seed}: style 0 is omitted from the one-pass map");
                    continue;
                }
                assert_eq!(from_bucket, old, "seed {seed}, fill {style}: bucket");
            }
        }
    }

    #[test]
    fn grouping_walks_each_edge_once_even_with_many_styles() {
        let n_styles = 80u32;
        let n_edges = 80usize;
        let e = |l, r, d: &str| Edge { fill_left: l, fill_right: r, stroke: 0, segs: parse(d) };
        let mut edges = Vec::new();
        for i in 0..n_edges {
            let style = (i as u32 % n_styles) + 1;
            // Right-side square for this style; a later edge names the same style on the left
            // so the reverse-segment order has to match the scan.
            let x = (i as i32) * 400;
            edges.push(e(0, style, &format!("!{x} 0|{} 0|{} 200|{x} 200|{x} 0", x + 200, x + 200)));
            if i % 3 == 0 {
                edges.push(e(style, 0, &format!("!{x} 400|{} 400", x + 200)));
            }
        }
        let scan_visits = n_styles as usize * edges.len();
        take_fill_edge_visits();
        let (buckets, visits) = collect_fill_segs(&edges);
        assert_eq!(visits, edges.len());
        assert_eq!(take_fill_edge_visits(), edges.len());
        assert!(visits < scan_visits, "one pass is fewer looks than a scan per fill style ({visits} < {scan_visits})");
        for style in 1..=n_styles {
            let old = fill_region_scan(&edges, style);
            let new = match buckets.get(&style) {
                Some(segs) => region_from_segs(segs),
                None => region_from_segs(&[]),
            };
            assert_eq!(new, old, "fill {style}");
        }
        // A style edges never name, and one they name that no style list would define.
        assert_eq!(fill_region(&edges, n_styles + 1), fill_region_scan(&edges, n_styles + 1));
        assert!(!buckets.contains_key(&(n_styles + 1)));
        let stray = n_styles + 9;
        edges.push(e(0, stray, "!0 800|200 800|200 1000|0 1000|0 800"));
        let (buckets, visits) = collect_fill_segs(&edges);
        assert_eq!(visits, edges.len());
        assert_eq!(buckets.get(&stray).map(|s| region_from_segs(s)), Some(fill_region_scan(&edges, stray)));
    }

    /// Stroke groups from one pass must build the same paths as the per-style filter, including
    /// segment order and the continuity between edges of one style.
    #[test]
    fn one_pass_stroke_groups_match_the_per_style_filter() {
        for seed in 0..40 {
            let mut edges = crowded_edges(seed, 10 + seed as usize * 7);
            for (i, e) in edges.iter_mut().enumerate() {
                e.stroke = (i as u32 * 7 + seed as u32) % 6;
            }
            let groups = group_strokes(&edges);
            assert!(!groups.contains_key(&0), "seed {seed}: style 0 is left out");
            for style in 1..=6u32 {
                let old = stroke_path(&edges, style);
                let new = stroke_path_of(groups.get(&style).into_iter().flatten().copied());
                assert_eq!(new, old, "seed {seed}, stroke {style}");
            }
        }
    }

    /// Many segments end at one hub and as many start there. Each arrival used to rescan that
    /// vertex's list from the front; a cursor has to keep the same chain and walk the list once.
    #[test]
    fn a_hub_of_segments_chains_without_rescanning_used_entries() {
        let n = 80usize;
        let hub = Vec2::ZERO;
        let mut segs = Vec::new();
        for i in 0..n {
            segs.push(Seg { from: Vec2::new((i as f32 + 1.0) * 10.0, 0.0), ctrl: None, to: hub });
        }
        for i in 0..n {
            segs.push(Seg { from: hub, ctrl: None, to: Vec2::new((i as f32 + 1.0) * 10.0, 0.0) });
        }
        take_successor_looks();
        let (path, gaps) = region_from_segs(&segs);
        let looks = take_successor_looks();
        assert_eq!((path.clone(), gaps), region_from_segs_scan(&segs), "cursor keeps the first-unused chain order");
        assert_eq!(gaps, 0);
        let line_tos = path.cmds.iter().filter(|c| matches!(c, anicraft_geom::PathCmd::LineTo(_))).count();
        assert_eq!(line_tos, 2 * n, "every inbound and outbound segment is in the path");
        let loops = path.flatten(&anicraft_geom::Affine::IDENTITY, 0.1);
        assert_eq!(loops.len(), n);
        assert!(loops.iter().all(|p| p.closed));
        assert!(looks <= 2 * n, "successor lookup is linear in the hub size ({looks} looks for {n} pairs), not quadratic");
    }
}

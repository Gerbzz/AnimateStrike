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
//! The grammar, the grouping of edges by style and the chaining of segments into loops and runs
//! are neutral geometry in craft-xfl (`craft_xfl::edges`). This module keeps what is AniCraft's:
//! the per-run reading above, and the mapping of those chains to paths. A fill loop that doesn't
//! come back to its start is closed straight across the gap, as the importer always did. Written
//! from the public description of the format; no Animate code involved.

use anicraft_geom::{Path, Vec2};
use craft_xfl::edges::{Point, Segment};

/// Segments of one `edges` attribute, and how many of its runs were not read whole.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parsed {
    pub segs: Vec<Segment>,
    /// Runs that stop before their end, at a command the reader doesn't know.
    pub unread: usize,
}

/// Decodes an `edges` attribute through craft-xfl, run by run. The shared reader stops at the
/// first command it doesn't know; a run starts at a move and depends on nothing before it, so each
/// is handed over on its own and only a damaged run loses its end.
pub fn parse_runs(s: &str) -> Parsed {
    let mut out = Parsed::default();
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
        out.segs.extend(read.into_iter().take(room));
    }
    out
}

fn point(p: Point) -> Vec2 {
    Vec2::new(p.x, p.y)
}

fn push_segment(path: &mut Path, s: &Segment) {
    match s.control {
        Some(c) => path.quad_to(point(c), point(s.to)),
        None => path.line_to(point(s.to)),
    };
}

/// The closed loops of a fill region, as [`craft_xfl::edges::fill_region_loops`] chains them. A
/// loop that does not return to its start is closed straight across its gap, which the caller
/// counts.
pub fn fill_path(loops: &[Vec<Segment>]) -> Path {
    let mut path = Path::new();
    for chain in loops {
        let Some(first) = chain.first() else { continue };
        path.move_to(point(first.from));
        for s in chain {
            push_segment(&mut path, s);
        }
        path.close();
    }
    path
}

/// The path of stroke runs, as [`craft_xfl::edges::stroke_runs`] splits them: each run starts with
/// a move to its first point.
pub fn stroke_path(runs: &[Vec<Segment>]) -> Path {
    let mut path = Path::new();
    for run in runs {
        let Some(first) = run.first() else { continue };
        path.move_to(point(first.from));
        for s in run {
            push_segment(&mut path, s);
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_xfl::edges::{Edge, collect_fill_segments, fill_region_loops, group_strokes, stroke_runs};

    fn parse(s: &str) -> Vec<Segment> {
        parse_runs(s).segs
    }

    /// The fill region of `style` as the importer builds it: grouped in one pass, chained, closed.
    fn fill_region(edges: &[Edge], style: u32) -> (Path, usize) {
        let segs = collect_fill_segments(edges).remove(&style).unwrap_or_default();
        let (loops, gaps) = fill_region_loops(&segs);
        (fill_path(&loops), gaps)
    }

    /// The segments of `style` gathered by scanning every edge for that one style: the per-style
    /// walk the one-pass grouping has to match, in the same order.
    fn scan_segments(edges: &[Edge], style: u32) -> Vec<Segment> {
        let mut segs = Vec::new();
        for e in edges {
            if e.fill_right == style {
                segs.extend(e.segments.iter().copied());
            }
            if e.fill_left == style {
                segs.extend(e.segments.iter().rev().map(|s| Segment { from: s.to, control: s.control, to: s.from }));
            }
        }
        segs
    }

    /// The stroke path of `style` built the importer's way: grouped once, then split into runs.
    fn stroke_region(edges: &[Edge], style: u32) -> Path {
        let groups = group_strokes(edges);
        stroke_path(&stroke_runs(groups.get(&style).into_iter().flatten().copied()))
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
        let e = |l, r, d: &str| Edge { fill_left: l, fill_right: r, stroke: 1, segments: parse(d) };
        let edges = vec![e(0, 1, "!0 0|200 0|200 200"), e(1, 0, "!0 0|0 200|200 200")];
        let (p, gaps) = fill_region(&edges, 1);
        assert_eq!(gaps, 0);
        let lines = p.flatten(&anicraft_geom::Affine::IDENTITY, 0.1);
        assert_eq!(lines.len(), 1, "one closed loop");
        assert!(lines[0].closed);
        assert!(p.contains(Vec2::new(5.0, 5.0), &anicraft_geom::Affine::IDENTITY, anicraft_geom::FillRule::EvenOdd));
        assert!(!p.contains(Vec2::new(15.0, 5.0), &anicraft_geom::Affine::IDENTITY, anicraft_geom::FillRule::EvenOdd));
        let st = stroke_region(&edges, 1);
        assert_eq!(st.anchors().len(), 6, "two runs of two segments each, plus their starts");
        assert!(fill_region(&edges, 7).0.is_empty());
    }

    /// Edges that crowd a small lattice: fills on either side (sometimes both, sometimes a
    /// style nobody lists), curves, zero-length pieces, and a mix of connected and gapped loops.
    fn crowded_edges(seed: u64, n: usize) -> Vec<Edge> {
        let mut state = seed;
        let mut next = move |m: u64| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) % m
        };
        let point = |i: u64| Point { x: (i % 4) as f32 * 10.0, y: (i / 4) as f32 * 10.0 };
        let mut list = Vec::new();
        let mut pen = 0u64;
        for _ in 0..n {
            let to = if next(10) == 0 { pen } else { next(16) };
            let control = (next(4) == 0).then(|| Point { x: next(40) as f32, y: next(40) as f32 });
            let (fill_left, fill_right) = (next(5) as u32, next(5) as u32);
            list.push(Edge { fill_left, fill_right, stroke: 0, segments: vec![Segment { from: point(pen), control, to: point(to) }] });
            pen = if next(3) == 0 { next(16) } else { to };
        }
        list
    }

    /// The one-pass grouping has to give each style the segments the per-style scan gathers, in
    /// the same order, so the chained regions match. Style 0 is "no fill" and is never grouped.
    #[test]
    fn one_pass_fill_regions_match_the_per_style_scan() {
        for seed in 0..40 {
            let edges = crowded_edges(seed, 10 + seed as usize * 7);
            let grouped = collect_fill_segments(&edges);
            for style in 0..=5u32 {
                if style == 0 {
                    assert!(!grouped.contains_key(&0), "seed {seed}: style 0 is omitted from the one-pass map");
                    continue;
                }
                let scan = fill_region_loops(&scan_segments(&edges, style));
                let one_pass = fill_region_loops(grouped.get(&style).map(Vec::as_slice).unwrap_or(&[]));
                assert_eq!(one_pass, scan, "seed {seed}, fill {style}");
            }
        }
    }

    /// Many styles over many edges, with a left-side fill reversed, a style no edge names, and a
    /// style an edge names that no fill list would define.
    #[test]
    fn many_styles_group_to_the_same_regions_as_the_scan() {
        let n_styles = 80u32;
        let n_edges = 80usize;
        let e = |l, r, d: &str| Edge { fill_left: l, fill_right: r, stroke: 0, segments: parse(d) };
        let mut edges = Vec::new();
        for i in 0..n_edges {
            let style = (i as u32 % n_styles) + 1;
            let x = (i as i32) * 400;
            edges.push(e(0, style, &format!("!{x} 0|{} 0|{} 200|{x} 200|{x} 0", x + 200, x + 200)));
            if i % 3 == 0 {
                edges.push(e(style, 0, &format!("!{x} 400|{} 400", x + 200)));
            }
        }
        let grouped = collect_fill_segments(&edges);
        for style in 1..=n_styles {
            let scan = fill_region_loops(&scan_segments(&edges, style));
            let one_pass = fill_region_loops(grouped.get(&style).map(Vec::as_slice).unwrap_or(&[]));
            assert_eq!(one_pass, scan, "fill {style}");
        }
        assert!(!grouped.contains_key(&(n_styles + 1)), "a style no edge names has no group");
        let stray = n_styles + 9;
        edges.push(e(0, stray, "!0 800|200 800|200 1000|0 1000|0 800"));
        let grouped = collect_fill_segments(&edges);
        let scan = fill_region_loops(&scan_segments(&edges, stray));
        assert_eq!(fill_region_loops(grouped.get(&stray).map(Vec::as_slice).unwrap_or(&[])), scan);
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
                let filtered: Vec<&Edge> = edges.iter().filter(|e| e.stroke == style).collect();
                let old = stroke_path(&stroke_runs(filtered.iter().copied()));
                let new = stroke_path(&stroke_runs(groups.get(&style).into_iter().flatten().copied()));
                assert_eq!(new, old, "seed {seed}, stroke {style}");
            }
        }
    }

    /// Many segments end at one hub and as many start there. Every one has to be in its loop, and
    /// each loop has to come back to its start.
    #[test]
    fn a_hub_of_segments_chains_into_closed_loops() {
        let n = 80usize;
        let hub = Point { x: 0.0, y: 0.0 };
        let mut segs = Vec::new();
        for i in 0..n {
            segs.push(Segment { from: Point { x: (i as f32 + 1.0) * 10.0, y: 0.0 }, control: None, to: hub });
        }
        for i in 0..n {
            segs.push(Segment { from: hub, control: None, to: Point { x: (i as f32 + 1.0) * 10.0, y: 0.0 } });
        }
        let (loops, gaps) = fill_region_loops(&segs);
        let path = fill_path(&loops);
        assert_eq!(gaps, 0);
        let line_tos = path.cmds.iter().filter(|c| matches!(c, anicraft_geom::PathCmd::LineTo(_))).count();
        assert_eq!(line_tos, 2 * n, "every inbound and outbound segment is in the path");
        let closed = path.flatten(&anicraft_geom::Affine::IDENTITY, 0.1);
        assert_eq!(closed.len(), n);
        assert!(closed.iter().all(|p| p.closed));
    }
}

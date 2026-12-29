//! Merge drawing (ADR 0031) through the commands.

use crate::Session;
use anicraft_doc::{ElementKind, Paint, Rgba, Shape};
use serde_json::json;

fn run(s: &mut Session, id: &str, p: serde_json::Value) -> serde_json::Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// A blank document (no sample artwork), drawing raw shapes.
fn blank() -> Session {
    let mut s = Session::new(anicraft_doc::Document::default());
    run(&mut s, "draw.object_drawing", json!({"on": false}));
    s
}

fn shapes(s: &Session) -> Vec<Shape> {
    s.visible_elements()
        .iter()
        .filter_map(|e| match &e.kind {
            ElementKind::Shape(sh) => Some(sh.clone()),
            _ => None,
        })
        .collect()
}

fn count(s: &Session) -> (usize, usize) {
    let sh = shapes(s);
    (sh.iter().filter(|x| x.fill.is_some()).count(), sh.iter().filter(|x| x.stroke.is_some()).count())
}

#[test]
fn a_raw_rectangle_is_a_fill_and_its_sides_selected_together() {
    let mut s = blank();
    let r = run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 80, "fill": "#ff0000", "stroke": "#000000"}));
    assert_eq!(r["merged"], true);
    assert_eq!(count(&s), (1, 4));
    assert!(shapes(&s).iter().all(|x| x.merge));
    assert_eq!(s.selection.len(), 5, "what was drawn is selected");
    // Fills sit under the strokes.
    let fills_first = shapes(&s).iter().position(|x| x.stroke.is_some()).unwrap_or(0);
    assert!(shapes(&s)[..fills_first].iter().all(|x| x.fill.is_some()));
}

#[test]
fn a_shape_on_top_cuts_the_one_below_and_undo_takes_it_back() {
    let mut s = blank();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 100, "fill": "#ff0000", "stroke": null}));
    run(&mut s, "draw.rect", json!({"x": 50, "y": 50, "w": 100, "h": 100, "fill": "#0000ff", "stroke": null}));
    assert_eq!(count(&s), (2, 0));
    let red = shapes(&s).into_iter().find(|x| x.fill == Some(Paint::Solid(Rgba::hex(0xff0000)))).map(|x| x.path.bounds());
    assert!(red.is_some_and(|b| (b.width() - 100.0).abs() < 0.01), "the red keeps its outline, less the corner");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(count(&s), (1, 0));
    // The same colour joins it.
    run(&mut s, "draw.rect", json!({"x": 50, "y": 50, "w": 100, "h": 100, "fill": "#ff0000", "stroke": null}));
    assert_eq!(count(&s), (1, 0));
    assert_eq!(s.selection.len(), 1);
}

#[test]
fn a_line_across_a_raw_fill_splits_it() {
    let mut s = blank();
    run(&mut s, "draw.ellipse", json!({"x": 0, "y": 0, "w": 100, "h": 100, "fill": "#00ff00", "stroke": null}));
    run(&mut s, "draw.line", json!({"x0": -10, "y0": 50, "x1": 110, "y1": 50, "stroke": "#000000"}));
    assert_eq!(count(&s), (2, 1));
    assert_eq!(s.selection.len(), 1, "the line");
}

#[test]
fn objects_keep_to_themselves() {
    let mut s = blank();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 100, "fill": "#ff0000", "stroke": null}));
    let r = run(&mut s, "draw.rect", json!({"x": 50, "y": 50, "w": 100, "h": 100, "fill": "#0000ff", "stroke": null, "object": true}));
    assert!(r["merged"].is_null());
    assert_eq!(count(&s), (2, 0));
    // Raw shapes drawn over an object do not cut it either.
    run(&mut s, "draw.line", json!({"x0": -10, "y0": 60, "x1": 200, "y1": 60, "stroke": "#000000"}));
    let object = shapes(&s).into_iter().find(|x| !x.merge).map(|x| x.path.bounds());
    assert!(object.is_some_and(|b| (b.width() - 100.0).abs() < 0.01));
    // A new session (scripts) draws objects unless asked.
    let mut fresh = Session::new(anicraft_doc::Document::default());
    run(&mut fresh, "draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10, "stroke": "#000000"}));
    assert_eq!(fresh.visible_elements().len(), 1);
    assert_eq!(run(&mut fresh, "draw.object_drawing", json!({}))["object_drawing"], false);
}

#[test]
fn raw_shapes_survive_save_and_load() {
    let mut s = blank();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 40, "h": 40, "fill": "#ff0000", "stroke": "#000000"}));
    let back = crate::format::from_json(&crate::format::to_json(&s.doc).unwrap_or_default()).unwrap_or_default();
    let s2 = Session::new(back);
    assert_eq!(count(&s2), (1, 4));
    assert!(shapes(&s2).iter().all(|x| x.merge));
}

#[test]
fn dropping_a_moved_fill_cuts_what_it_lands_on() {
    let mut s = blank();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 100, "fill": "#ff0000", "stroke": null}));
    run(&mut s, "draw.rect", json!({"x": 200, "y": 0, "w": 50, "h": 50, "fill": "#0000ff", "stroke": null}));
    assert_eq!(count(&s), (2, 0));
    // Move the blue square into the red one and let go.
    run(&mut s, "element.translate", json!({"dx": -175, "dy": 25}));
    let r = run(&mut s, "draw.drop", json!({}));
    assert_eq!(r["dropped"], 1);
    let red = shapes(&s).into_iter().find(|x| x.fill == Some(Paint::Solid(Rgba::hex(0xff0000)))).map(|x| x.path.cmds.iter().filter(|c| matches!(c, anicraft_geom::PathCmd::MoveTo(_))).count());
    assert_eq!(red, Some(2), "the red square has a hole where the blue one landed");
    assert_eq!(s.selection.len(), 1, "the dropped square stays selected");
}

#[test]
fn double_click_selects_connected_strokes_or_a_fill_with_its_outline() {
    let mut s = blank();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 100, "fill": "#ff0000", "stroke": "#000000"}));
    run(&mut s, "draw.line", json!({"x0": 300, "y0": 0, "x1": 400, "y1": 0, "stroke": "#000000"}));
    // One side of the outline: the other three come with it, not the fill or the far line.
    let r = run(&mut s, "element.select_connected", json!({"x": 50, "y": 0}));
    assert_eq!(r["selected"].as_array().map(Vec::len), Some(4));
    // The fill: it and its four sides.
    let r = run(&mut s, "element.select_connected", json!({"x": 50, "y": 50}));
    assert_eq!(r["selected"].as_array().map(Vec::len), Some(5));
    let r = run(&mut s, "element.select_connected", json!({"x": 350, "y": 0}));
    assert_eq!(r["selected"].as_array().map(Vec::len), Some(1));
}

#[test]
fn dashed_raw_strokes_keep_their_style_when_cut() {
    let mut s = blank();
    // A dashed, butt-capped, mitred square outline, then a solid line across it.
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 100, "fill": null, "stroke": "#000000", "stroke_width": 2, "cap": "none", "join": "miter", "dash": [6, 3]}));
    run(&mut s, "draw.line", json!({"x0": -20, "y0": 50, "x1": 120, "y1": 50, "stroke": "#000000", "stroke_width": 2}));
    let strokes: Vec<anicraft_doc::Stroke> = shapes(&s).into_iter().filter_map(|x| x.stroke).collect();
    let dashed = strokes.iter().filter(|st| st.style.dash == anicraft_doc::Dash::dashed(6.0, 3.0)).count();
    assert!(dashed >= 5, "the cut sides are pieces, all still dashed: {dashed} of {}", strokes.len());
    assert!(strokes.iter().filter(|st| st.style.dash.is_some()).all(|st| st.style.cap == anicraft_doc::Cap::Butt && st.style.join == anicraft_doc::Join::Miter));
    assert!(strokes.iter().any(|st| st.style.is_default()), "the solid line stays solid, a style of its own");
    // Saved and loaded, the pieces keep it.
    let back = crate::format::from_json(&crate::format::to_json(&s.doc).unwrap_or_default()).unwrap_or_default();
    assert_eq!(back, s.doc);
}

/// #389: changing the stroke of a whole raw drawing changes its stroke pieces. Its fills take no
/// stroke of their own, which would draw the outline twice; a fill selected alone still takes one.
#[test]
fn stroke_changes_on_a_raw_drawing_leave_its_fills_bare() {
    let mut s = blank();
    run(&mut s, "draw.rect", json!({"x": 100, "y": 100, "w": 200, "h": 100, "fill": "#3366ff", "stroke": "#000000", "stroke_width": 4}));
    run(&mut s, "draw.line", json!({"x0": 80, "y0": 150, "x1": 320, "y1": 150, "stroke": "#000000", "stroke_width": 4}));
    let (fills, strokes) = count(&s);
    assert_eq!(fills, 2, "the line cuts the fill in two");
    let bare_fills = |s: &Session| shapes(s).iter().filter(|x| x.fill.is_some() && x.stroke.is_none()).count();
    run(&mut s, "edit.select_all", json!({}));
    for p in [json!({"width": 32}), json!({"color": "#ff0000"}), json!({"style": "dashed"})] {
        run(&mut s, "element.set_stroke", p.clone());
        assert_eq!(count(&s), (fills, strokes), "{p}: no new strokes");
        assert_eq!(bare_fills(&s), 2, "{p}: the fills stay bare");
    }
    assert!(shapes(&s).iter().filter_map(|x| x.stroke.as_ref()).all(|st| st.width == 32.0 && st.color == Rgba::hex(0xff0000)));
    // Selected alone, a raw fill takes the stroke it is given.
    run(&mut s, "edit.deselect", json!({}));
    let fill = s.visible_elements().iter().find(|e| matches!(&e.kind, ElementKind::Shape(sh) if sh.fill.is_some())).map(|e| e.id.0).unwrap();
    run(&mut s, "element.select", json!({"ids": [fill]}));
    run(&mut s, "element.set_stroke", json!({"width": 6}));
    assert_eq!(bare_fills(&s), 1);
}

/// A raw regular `n`-gon of radius 80 at the origin with `fill` and `stroke` (`null` for none).
fn polygon(s: &mut Session, n: u32, fill: &serde_json::Value, stroke: &serde_json::Value) {
    let outer = 80.0f32;
    let inner = outer * (std::f32::consts::PI / n as f32).cos();
    run(s, "draw.star", json!({"cx": 0, "cy": 0, "outer": outer, "inner": inner, "points": n, "fill": fill, "stroke": stroke}));
}

/// A shape tween from polygon `a` on frame 0 to polygon `b` on frame 10 (sides, fill, stroke).
fn polygon_tween(a: (u32, serde_json::Value, serde_json::Value), b: (u32, serde_json::Value, serde_json::Value)) -> Session {
    let mut s = blank();
    polygon(&mut s, a.0, &a.1, &a.2);
    run(&mut s, "timeline.goto", json!({"frame": 10}));
    run(&mut s, "timeline.insert_blank_keyframe", json!({}));
    polygon(&mut s, b.0, &b.1, &b.2);
    run(&mut s, "timeline.goto", json!({"frame": 0}));
    run(&mut s, "timeline.create_shape_tween", json!({}));
    s
}

/// The width of everything stroked at `frame`, and how many strokes there are.
fn stroked_width(s: &Session, frame: u32) -> (f32, usize) {
    let list = anicraft_doc::evaluate(&s.doc, frame);
    let strokes: Vec<_> = list.items.iter().filter(|i| i.stroke.is_some()).collect();
    let r = strokes.iter().fold(anicraft_geom::Rect::EMPTY, |r, i| r.union(&i.path.transformed(&i.transform).bounds()));
    (if strokes.is_empty() { 0.0 } else { r.max.x - r.min.x }, strokes.len())
}

/// A stroke on only one keyframe of a shape tween shrinks away or grows in over the tween, in
/// place of standing still and vanishing at the end (#119).
#[test]
fn a_stroke_on_one_keyframe_only_shrinks_away_or_grows_in() {
    let red = json!("#ff0000");
    // Stroked on the start only: it shrinks to nothing.
    let s = polygon_tween((5, red.clone(), json!("#000000")), (3, red.clone(), json!(null)));
    let (w0, _) = stroked_width(&s, 0);
    let (w5, n5) = stroked_width(&s, 5);
    let (w9, _) = stroked_width(&s, 9);
    assert!(w0 > 100.0, "{w0}");
    assert!(n5 > 0 && (w5 - w0 * 0.5).abs() < w0 * 0.1, "halfway: {w5} of {w0}");
    assert!(w9 < w0 * 0.2, "near the end: {w9} of {w0}");
    assert_eq!(stroked_width(&s, 10).1, 0);
    // Stroked on the end only: it grows from nothing.
    let s = polygon_tween((3, red.clone(), json!(null)), (5, red, json!("#000000")));
    let (w10, _) = stroked_width(&s, 10);
    let (w5, n5) = stroked_width(&s, 5);
    assert!(w10 > 100.0, "{w10}");
    assert_eq!(stroked_width(&s, 0).1, 0);
    assert!(n5 > 0 && (w5 - w10 * 0.5).abs() < w10 * 0.1, "halfway: {w5} of {w10}");
}

/// A filled, stroked raw shape tween that follows a curved motion guide: the joined stroke
/// travels the guide with its fill, oriented to the path or not (#119).
#[test]
fn a_guided_shape_tween_carries_the_stroke_along_the_guide_with_the_fill() {
    let mut s = polygon_tween((3, json!("#ff0000"), json!("#000000")), (5, json!("#ff0000"), json!("#000000")));
    let art = s.layer;
    run(&mut s, "timeline.goto", json!({"frame": 10}));
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "element.translate", json!({"dx": 200, "dy": 0}));
    run(&mut s, "layer.add_motion_guide", json!({"layer": art.0}));
    run(&mut s, "draw.path", json!({"d": "M0 0 C0 -300 200 -300 200 0"}));
    let bounds = |items: &[&anicraft_doc::DisplayItem]| items.iter().fold(anicraft_geom::Rect::EMPTY, |r, i| r.union(&i.path.transformed(&i.transform).bounds()));
    for (frame, orient) in [3u32, 5, 7].into_iter().flat_map(|f| [(f, false), (f, true)]) {
        run(&mut s, "layer.select", json!({"layer": art.0}));
        run(&mut s, "timeline.goto", json!({"frame": 0}));
        assert_eq!(run(&mut s, "timeline.set_orient", json!({"orient": orient}))["orient"], orient);
        let list = anicraft_doc::evaluate(&s.doc, frame);
        let on = |want_fill: bool| -> Vec<&anicraft_doc::DisplayItem> {
            list.items.iter().filter(|i| i.layer == art && if want_fill { i.fill.is_some() } else { i.stroke.is_some() }).collect()
        };
        let (fill, stroke) = (bounds(&on(true)), bounds(&on(false)));
        assert!(!fill.is_empty() && !stroke.is_empty(), "frame {frame}");
        assert!(fill.center().y < -60.0, "frame {frame}: the fill rides up the arch: {fill:?}");
        for (a, b) in [(fill.min, stroke.min), (fill.max, stroke.max)] {
            assert!(a.distance(b) < 1.0, "frame {frame} (orient {orient}): the stroke left its fill: {fill:?} vs {stroke:?}");
        }
    }
}

/// A shape hint placed on a raw outline's stroke steers the stroke's morph when the keyframes'
/// outlines have different numbers of runs (#119).
#[test]
fn a_hint_on_a_raw_stroke_steers_its_morph() {
    let mut s = polygon_tween((3, json!(null), json!("#000000")), (5, json!(null), json!("#000000")));
    // The triangle's top corner goes to the pentagon's lower right corner.
    let a = anicraft_geom::Vec2::new(0.0, -80.0);
    let angle = (-90.0f32 + 144.0).to_radians();
    let b = anicraft_geom::Vec2::new(80.0 * angle.cos(), 80.0 * angle.sin());
    let half = a.lerp(b, 0.5);
    let anchor_at = |s: &Session, q: anicraft_geom::Vec2| {
        anicraft_doc::evaluate(&s.doc, 5).items.iter().filter(|i| i.stroke.is_some()).any(|i| {
            i.path.cmds.iter().any(|c| match *c {
                anicraft_geom::PathCmd::MoveTo(p) | anicraft_geom::PathCmd::LineTo(p) | anicraft_geom::PathCmd::CubicTo(_, _, p) => {
                    i.transform.apply(p).distance(q) < 0.5
                }
                _ => false,
            })
        })
    };
    assert!(!anchor_at(&s, half), "without a hint the corner goes elsewhere");
    run(&mut s, "tween.add_hint", json!({}));
    run(&mut s, "tween.move_hint", json!({"hint": "a", "x": a.x, "y": a.y}));
    run(&mut s, "tween.move_hint", json!({"hint": "a", "frame": 10, "x": b.x, "y": b.y}));
    assert!(anchor_at(&s, half), "the corner travels to the hinted point");
}

/// A shape tween between raw polygons with different side counts morphs the outline's stroke
/// with its fill: the stroke covers the whole morphed edge, with no runs left behind (#119).
#[test]
fn a_shape_tween_morphs_the_stroke_with_the_fill() {
    // The same stroke at both ends, and a stroke that changes colour.
    for (from, to, end_stroke) in [(3u32, 5u32, "#000000"), (5, 3, "#000000"), (3, 5, "#0000ff"), (5, 3, "#0000ff")] {
        let s = polygon_tween((from, json!("#ff0000"), json!("#000000")), (to, json!("#ff0000"), json!(end_stroke)));
        for frame in [5u32, 9] {
            let list = anicraft_doc::evaluate(&s.doc, frame);
            let fills: Vec<_> = list.items.iter().filter(|i| i.fill.is_some()).collect();
            let strokes: Vec<_> = list.items.iter().filter(|i| i.stroke.is_some()).collect();
            assert_eq!(fills.len(), 1, "{from}->{to} frame {frame}");
            assert!(!strokes.is_empty(), "{from}->{to} frame {frame}");
            let fill = fills[0];
            // Every point of the fill's edge lies on some stroke, and every stroke on the fill's edge.
            for pl in fill.path.flatten(&fill.transform, 0.25) {
                for &p in &pl.points {
                    let d = strokes.iter().map(|st| st.path.distance_to_edge(p, &st.transform)).fold(f32::INFINITY, f32::min);
                    assert!(d < 1.5, "{from}->{to} frame {frame}: fill edge point {p:?} is {d} from any stroke");
                }
            }
            for st in &strokes {
                for pl in st.path.flatten(&st.transform, 0.25) {
                    for &p in &pl.points {
                        let d = fill.path.distance_to_edge(p, &fill.transform);
                        assert!(d < 1.5, "{from}->{to} frame {frame}: stroke point {p:?} is {d} off the fill's edge");
                    }
                }
            }
        }
    }
}

#[test]
fn chaining_a_long_chain_drawn_right_to_left_does_linear_work() {
    use anicraft_geom::{Path, Vec2, morph::chain_counted};
    let n = 4_000;
    let mut p = Path::default();
    for i in (0..n).rev() {
        let x = i as f32;
        p.move_to(Vec2::new(x, 0.0)).line_to(Vec2::new(x + 1.0, 0.0));
    }
    let (c, work) = chain_counted(&p, 0.01);
    assert!(work <= 100 * n, "{work} work for {n} segments");
    let moves = c.cmds.iter().filter(|m| matches!(m, anicraft_geom::PathCmd::MoveTo(_))).count();
    assert_eq!(moves, 1);
}

/// #487 (ADR 0122): a selection moved onto another fill does not cut it while it stays selected,
/// as in Animate. The editor floats it (`draw.float`) when the drag ends; it can be moved on or
/// back, and it cuts what it lies on only when the selection lets go of it.
#[test]
fn a_moved_selection_floats_until_it_is_deselected() {
    let holes = |s: &Session| {
        shapes(s).into_iter().find(|x| x.fill == Some(Paint::Solid(Rgba::hex(0xff0000)))).map(|x| x.path.cmds.iter().filter(|c| matches!(c, anicraft_geom::PathCmd::MoveTo(_))).count())
    };
    // One drag of the selection, as the Selection tool does it: one undo step.
    let drag = |s: &mut Session, dx: i32, dy: i32| {
        s.begin_gesture("Move");
        run(s, "element.translate", json!({"dx": dx, "dy": dy}));
        let r = run(s, "draw.float", json!({}));
        s.end_gesture();
        r
    };
    let mut s = blank();
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 100, "fill": "#ff0000", "stroke": null}));
    run(&mut s, "draw.rect", json!({"x": 200, "y": 0, "w": 50, "h": 50, "fill": "#0000ff", "stroke": null}));
    let blue = s.selection.id_list();
    assert_eq!(blue.len(), 1, "the square just drawn is selected");

    // Onto the red square and let go of the mouse: still two whole shapes, the blue one selected
    // and on top.
    let r = drag(&mut s, -175, 25);
    assert_eq!(r["floating"], 1);
    assert_eq!((count(&s), holes(&s)), ((2, 0), Some(1)), "the red square is untouched under the selection");
    assert_eq!(s.selection.id_list(), blue);
    assert!(s.floating.is_some());
    let top = s.active_layer().and_then(|l| l.keyframe_at(0)).and_then(|k| k.elements.last()).map(|e| e.id.0);
    assert_eq!(top, blue.first().copied(), "the floating shape is drawn over what it lies on");

    // Moved back off it and deselected: nothing was cut.
    drag(&mut s, 175, -25);
    run(&mut s, "edit.deselect", json!({}));
    assert!(s.floating.is_none());
    assert_eq!((count(&s), holes(&s)), ((2, 0), Some(1)));
    // (Settling gives the shape a new id; the drawing is the two whole squares, apart.)
    let apart = s.doc.clone();

    // Moved on again and deselected: now it cuts the red square.
    run(&mut s, "element.pick", json!({"x": 225, "y": 25}));
    drag(&mut s, -175, 25);
    assert_eq!(holes(&s), Some(1));
    run(&mut s, "edit.deselect", json!({}));
    assert_eq!(holes(&s), Some(2), "deselected: the red square has a hole where the blue one lies");
    let cut = s.doc.clone();
    // One undo takes back the move and the cut it led to; redo brings both back.
    run(&mut s, "edit.undo", json!({}));
    assert!(s.doc == apart, "undo: before the move");
    run(&mut s, "edit.redo", json!({}));
    assert!(s.doc == cut, "redo: moved and cut");

    // Selecting something else lets go of it too, and a command that needs the drawing merged
    // (scripts) still has `draw.drop`.
    run(&mut s, "edit.undo", json!({}));
    drag(&mut s, -175, 25);
    run(&mut s, "element.pick", json!({"x": 90, "y": 90}));
    assert!(s.floating.is_none());
    assert_eq!(holes(&s), Some(2), "picking the red square let go of the blue one");
    // Objects (not raw) never float: there is nothing to merge.
    let mut o = blank();
    run(&mut o, "draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10, "object": true}));
    assert_eq!(run(&mut o, "draw.float", json!({}))["floating"], 0);
    assert!(o.floating.is_none());
}

// #961: the last brush stroke touches the left fill and a line crossing both
// fills. The untouched right fill sits between those two in the keyframe.
fn partial_merge_drawing() -> Session {
    let mut s = blank();
    s.doc.stage.width = 80;
    s.doc.stage.height = 40;
    for (x, fill) in [(0, "#0000ff"), (40, "#00ff00")] {
        run(&mut s, "draw.rect", json!({"x": x, "y": 0, "w": 40, "h": 40, "fill": fill, "stroke": null}));
    }
    for (points, color) in [([[8, 8], [24, 8]], "#000000"), ([[8, 20], [72, 20]], "#ff00ff")] {
        run(&mut s, "draw.brush", json!({"points": points, "color": color, "size": 4, "as_stroke": true}));
    }
    s
}

fn cross_left(s: &mut Session) {
    run(s, "draw.brush", json!({"points": [[16, 14], [16, 26]], "color": "#000000", "size": 4, "as_stroke": true}));
}

fn magenta_length(s: &Session) -> f32 {
    s.visible_elements()
        .iter()
        .filter_map(|e| {
            let ElementKind::Shape(sh) = &e.kind else { return None };
            if !sh.merge || sh.stroke.as_ref()?.color != Rgba::hex(0xff00ff) {
                return None;
            }
            anicraft_geom::walk::CurveWalk::new(&sh.path.transformed(&e.transform)).map(|walk| walk.length())
        })
        .sum()
}

#[test]
fn partial_merge_keeps_a_stroke_visible_over_an_untouched_fill() {
    let mut s = partial_merge_drawing();
    let pixel = |s: &Session| anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap().pixel(60, 20).unwrap();
    let before = pixel(&s);
    assert!(before[0] > before[1] && before[2] > before[1]);
    cross_left(&mut s);
    assert_eq!(pixel(&s), before);
}

#[test]
fn partial_merge_keeps_the_whole_stroke_through_a_later_merge() {
    let mut s = partial_merge_drawing();
    let before = magenta_length(&s);
    assert!(before > 0.0);
    cross_left(&mut s);
    assert!((magenta_length(&s) - before).abs() < 0.01);
    run(&mut s, "edit.select_all", json!({}));
    run(&mut s, "raw.merge", json!({}));
    let after = magenta_length(&s);
    assert!((after - before).abs() < 0.01, "centreline went from {before} to {after}");
}

#[test]
fn paint_fills_preserves_the_circle_outline_across_a_drawing_object() {
    let mut s = blank();
    s.doc.stage.width = 144;
    s.doc.stage.height = 80;
    run(&mut s, "draw.ellipse", json!({"x": 20, "y": 16, "w": 48, "h": 48, "fill": "#ff80c0", "stroke": "#000000", "stroke_width": 8}));
    run(&mut s, "draw.rect", json!({"x": 88, "y": 16, "w": 32, "h": 48, "fill": "#0000ff", "stroke": null, "object": true}));
    let before = anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap();
    run(&mut s, "draw.brush", json!({"points": [[6, 40], [138, 40]], "color": "#00ff00", "size": 16, "mode": "fills", "object": false}));
    let after = anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap();
    for x in [20, 68] {
        assert_eq!(before.pixel(x, 40), Some([0.0, 0.0, 0.0, 1.0]));
        assert_eq!(after.pixel(x, 40), before.pixel(x, 40), "outline at x={x}");
    }
    for x in [10, 44, 78, 130] {
        assert_eq!(after.pixel(x, 40), Some([0.0, 1.0, 0.0, 1.0]));
    }
    assert_eq!(after.pixel(104, 40), before.pixel(104, 40));
}

#[test]
fn partial_merge_respects_the_paint_mode_at_the_crossing() {
    for mode in ["normal", "fills", "behind"] {
        let mut s = partial_merge_drawing();
        let length = magenta_length(&s);
        let before = anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap();
        run(&mut s, "draw.brush", json!({"points": [[16, 14], [16, 26]], "color": "#ffff00", "size": 8, "mode": mode}));
        let after = anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap();
        assert_eq!(before.pixel(60, 20), after.pixel(60, 20), "{mode} changed the far end");
        assert_eq!(before.pixel(16, 20) == after.pixel(16, 20), mode != "normal", "{mode} at the line");
        assert_eq!(before.pixel(16, 15) == after.pixel(16, 15), mode == "behind", "{mode} on the fill");
        assert_eq!(magenta_length(&s) < length - 0.01, mode == "normal", "{mode} cutting the line");
    }
}

// Equal paint may coalesce within one run, but an intervening object must
// remain above the lower portion and below the upper one.
fn join_across_object(lines: bool, object: bool, end: i32) {
    let mut s = blank();
    s.doc.stage.width = 80;
    s.doc.stage.height = 40;
    let draw = |s: &mut Session, x, right| {
        if lines {
            run(s, "draw.line", json!({"x0": x, "y0": 10, "x1": right, "y1": 10, "stroke": "#ff00ff", "stroke_width": 4}));
        } else {
            run(s, "draw.rect", json!({"x": x, "y": 6, "w": right-x, "h": 8, "fill": "#ff00ff", "stroke": null}));
        }
    };
    draw(&mut s, 8, 32);
    if object {
        run(&mut s, "draw.rect", json!({"x": 8, "y": 0, "w": 16, "h": 20, "fill": "#00ff00", "stroke": null, "object": true}));
    }
    draw(&mut s, 40, 72);
    if object {
        // Recreate the interleaved order found in older documents.
        s.editable_keyframe().unwrap().elements.swap(1, 2);
    }
    let before = anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap();
    let y = if lines { 10 } else { 6 };
    let with = if lines { vec![] } else { vec![[40, 14]] };
    run(&mut s, "raw.move_point", json!({"x": 40, "y": y, "to_x": end, "to_y": y, "with": with}));
    let after = anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap();
    assert_eq!(after.pixel(16, 10), before.pixel(16, 10), "the lower portion stays covered");
    assert_eq!(after.pixel(36, 10), before.pixel(60, 10), "the moved portion is painted");
    assert_eq!(shapes(&s).iter().filter(|sh| sh.merge).count(), if object { 2 } else { 1 });
    if end < 32 {
        // The new fill cuts the old one even across the stacking boundary.
        let covering = s.visible_elements().into_iter().filter(|e| {
            matches!(&e.kind, ElementKind::Shape(sh) if sh.merge && sh.path.contains(anicraft_geom::Vec2::new(30.0, 10.0), &e.transform, sh.fill_rule))
        }).count();
        assert_eq!(covering, 1);
    }
}

fn interleave_cover(s: &mut Session, cover: &str) {
    let green = run(s, "draw.rect", json!({"x": 8, "y": 0, "w": 16, "h": 20, "fill": "#00ff00", "stroke": null, "object": true}));
    run(s, "element.select", json!({"ids": [green["element"]]}));
    match cover {
        "group" => { run(s, "modify.group", json!({})); }
        "symbol" => { run(s, "modify.convert_to_symbol", json!({"name": "Cover"})); }
        _ => {}
    }
    run(s, "edit.deselect", json!({}));
    // Older documents can store raw paint on both sides of the cover.
    s.editable_keyframe().unwrap().elements.swap(1, 2);
}

// The saved acceptance drawing interleaves two raw fills with a drawing
// object. Moving the lower fill leaves only the upper one as a merge target.
#[test]
fn floating_and_settling_a_whole_fill_stays_under_objects() {
    for cover in ["object", "group", "symbol"] {
        for (x, dx) in [(28, 8), (56, -8), (28, 9), (28, 4)] {
            let mut s = blank();
            s.doc.stage.width = 80;
            s.doc.stage.height = 40;
            for (left, width) in [(8, 24), (40, 32)] {
                run(&mut s, "draw.rect", json!({"x": left, "y": 6, "w": width, "h": 8, "fill": "#ff00ff", "stroke": null}));
            }
            interleave_cover(&mut s, cover);
            let pixel = |s: &Session, x| anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap().pixel(x, 10);
            let covered = pixel(&s, 20);
            let magenta = pixel(&s, 56);
            assert_ne!(covered, magenta);
            run(&mut s, "element.pick", json!({"x": x, "y": 10}));
            s.begin_gesture("Move");
            run(&mut s, "element.translate", json!({"dx": dx, "dy": 0}));
            run(&mut s, "draw.float", json!({}));
            s.end_gesture();
            assert_eq!(pixel(&s, 20), covered, "floating over {cover}");
            run(&mut s, "edit.deselect", json!({}));
            assert_eq!(pixel(&s, 20), covered, "settled over {cover}");
            assert_eq!(pixel(&s, 34), magenta, "the fill moved");
            let stack: Vec<_> = s.visible_elements().iter().map(|e| crate::merge::mergeable(e).is_some()).collect();
            if x == 28 {
                // The lower fill moved. Its stationary neighbour still occupies
                // the slot above the cover, even where the two fills now touch.
                assert_eq!(stack, [true, false, true]);
            } else {
                // The upper fill moved below the cover and joined the lower one.
                assert_eq!(stack, [true, false]);
            }
        }
    }
}

#[test]
fn dragging_a_raw_endpoint_stays_under_objects() {
    for cover in ["object", "group", "symbol"] {
        for interactive in [true, false] {
            let mut s = blank();
            s.doc.stage.width = 80;
            s.doc.stage.height = 40;
            for (left, right) in [(8, 32), (40, 72)] {
                run(&mut s, "draw.line", json!({"x0": left, "y0": 10, "x1": right, "y1": 10, "stroke": "#ff00ff", "stroke_width": 4}));
            }
            interleave_cover(&mut s, cover);
            let before = s.doc.clone();
            let image = anicraft_render::render_frame(&before, 0, 1.0).unwrap();
            let check = |s: &Session, phase: &str| {
                let pm = anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap();
                assert_eq!(pm.pixel(20, 15), image.pixel(20, 15), "{phase} over {cover}");
                assert_eq!(pm.pixel(30, 14), image.pixel(56, 10), "{phase}: the endpoint moved");
                assert!(s.visible_elements().last().is_some_and(|e| crate::merge::mergeable(e).is_none()));
            };
            if interactive {
                s.begin_gesture("Move Points");
                let first = run(&mut s, "raw.move_point", json!({"x": 40, "y": 10, "to_x": 14, "to_y": 16, "merge": false}));
                check(&s, "first preview");
                let moved = run(&mut s, "raw.move_point", json!({"x": 14, "y": 16, "to_x": 12, "to_y": 16, "points": first["points"], "merge": false}));
                check(&s, "cached preview");
                run(&mut s, "raw.merge", json!({"ids": [moved["points"][0][0]]}));
                s.end_gesture();
            } else {
                run(&mut s, "raw.move_point", json!({"x": 40, "y": 10, "to_x": 12, "to_y": 16}));
            }
            check(&s, "release");
            run(&mut s, "edit.deselect", json!({}));
            check(&s, "deselect");
            s.undo().unwrap();
            assert!(s.doc == before, "undo restores the original drawing order");

            if interactive {
                // Closing the gap must not join through a former object
                // boundary just because preview put the lines side by side.
                s.begin_gesture("Move Points");
                let moved = run(&mut s, "raw.move_point", json!({"x": 40, "y": 10, "to_x": 32, "to_y": 10, "merge": false}));
                run(&mut s, "raw.merge", json!({"ids": [moved["points"][0][0]]}));
                s.end_gesture();
                assert_eq!(count(&s).1, 2, "preserve separate stroke runs across {cover}");
            }
        }
    }
}

#[test]
fn legacy_stacking_covered_point_move_keeps_the_surviving_fill_above_the_object() {
    let mut s = blank();
    s.doc.stage.width = 80;
    s.doc.stage.height = 40;
    // Construct a legacy stack with overlapping raw fills, as loaded from a document.
    for (x, w, fill) in [(4, 68, "#00ff00"), (20, 12, "#ff0000"), (12, 48, "#0000ff")] {
        run(&mut s, "draw.rect", json!({"x": x, "y": x / 2, "w": w, "h": w / 2, "fill": fill, "stroke": null, "object": true}));
    }
    for e in &mut s.editable_keyframe().unwrap().elements[1..] {
        if let ElementKind::Shape(sh) = &mut std::sync::Arc::make_mut(e).kind {
            sh.merge = true;
        }
    }
    let upper = s.visible_elements().last().unwrap().id;
    run(&mut s, "element.select", json!({"ids": [upper.0]}));
    let before = s.doc.clone();
    let image = anicraft_render::render_frame(&before, 0, 1.0).unwrap();
    run(&mut s, "raw.move_point", json!({"x": 20, "y": 10, "to_x": 22, "to_y": 12}));
    assert_eq!(shapes(&s).iter().filter(|sh| sh.merge).count(), 1);
    let after = anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap();
    assert_eq!(after.pixel(48, 18), image.pixel(48, 18), "the stationary upper fill stays visible");
    let survivor = s.visible_elements().last().unwrap().id;
    assert_ne!(survivor, upper);
    assert_eq!(s.selection.id_list(), vec![survivor.0]);
    s.undo().unwrap();
    assert!(s.doc == before);
}

#[test]
fn legacy_stacking_brush_at_exposed_end_keeps_stationary_stroke_above_the_object() {
    let mut s = blank();
    s.doc.stage.width = 80;
    s.doc.stage.height = 40;
    run(&mut s, "draw.line", json!({"x0": 8, "y0": 10, "x1": 56, "y1": 10, "stroke": "#ff00ff", "stroke_width": 4}));
    run(&mut s, "draw.rect", json!({"x": 4, "y": 2, "w": 32, "h": 32, "fill": "#00ff00", "stroke": null, "object": true}));
    s.editable_keyframe().unwrap().elements.swap(0, 1);
    let before = s.doc.clone();
    let image = anicraft_render::render_frame(&before, 0, 1.0).unwrap();
    run(&mut s, "draw.brush", json!({"points": [[24, 26], [56, 10]], "color": "#0000ff", "size": 4, "as_stroke": true}));
    let after = anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap();
    assert_eq!(after.pixel(20, 10), image.pixel(20, 10), "the stationary stroke stays visible");
    assert_eq!(after.pixel(28, 24), image.pixel(28, 24), "incoming paint stays below the object");
    assert_ne!(after.pixel(44, 16), image.pixel(44, 16), "incoming paint is visible outside the object");
    s.undo().unwrap();
    assert!(s.doc == before);
}

#[test]
fn planar_order_point_move_matches_drag_release() {
    let mut results = Vec::new();
    for drag in [true, false] {
        let mut s = blank();
        s.doc.stage.width = 80;
        s.doc.stage.height = 40;
        for (x, w, color, object) in [(8, 28, "#ff0000", false), (48, 20, "#0000ff", false), (0, 74, "#00ff00", true)] {
            run(&mut s, "draw.rect", json!({"x":x,"y":4,"w":w,"h":30,"fill":color,"stroke":null,"object":object}));
        }
        s.editable_keyframe().unwrap().elements.rotate_right(1);
        let before = s.doc.clone();
        let sample = |s: &Session| anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap().pixel(24, 10);
        let red = sample(&s);
        if drag {
            s.begin_gesture("Move Points");
        }
        let moved = run(&mut s, "raw.move_point", json!({"x":48,"y":4,"to_x":12,"to_y":4,"merge":!drag}));
        if drag {
            run(&mut s, "raw.merge", json!({"ids":[moved["points"][0][0]]}));
            s.end_gesture();
        }
        assert_eq!(sample(&s), red, "stationary red fill over the object, drag={drag}");
        results.push(s.visible_elements().iter().map(|e| (e.kind.clone(), e.transform)).collect::<Vec<_>>());
        check_planar_history(&mut s, &before);
    }
    assert!(results[0] == results[1], "committed geometry and stacking agree");
}

fn check_planar_history(s: &mut Session, before: &anicraft_doc::Document) {
    let committed = s.doc.clone();
    s.undo().unwrap();
    assert!(&s.doc == before);
    s.redo().unwrap();
    assert!(s.doc == committed);
}

fn paint_across_legacy_line(float: bool) {
    let mut s = blank();
    s.doc.stage.width = 96;
    s.doc.stage.height = 48;
    run(&mut s, "draw.line", json!({"x0":8,"y0":20,"x1":64,"y1":20,"stroke":"#ff00ff","stroke_width":4}));
    run(&mut s, "draw.rect", json!({"x":10,"y":4,"w":40,"h":34,"fill":"#00ff00","stroke":null,"object":true}));
    s.editable_keyframe().unwrap().elements.swap(0, 1);
    if float {
        run(&mut s, "draw.rect", json!({"x":76,"y":8,"w":8,"h":24,"fill":"#0000ff","stroke":null}));
    }
    let before = s.doc.clone();
    if float {
        s.begin_gesture("Move");
        run(&mut s, "element.translate", json!({"dx":-52,"dy":0}));
        run(&mut s, "draw.float", json!({}));
        s.end_gesture();
        run(&mut s, "edit.deselect", json!({}));
    } else {
        run(&mut s, "draw.brush", json!({"points":[[28,8],[28,32]],"size":8,"color":"#0000ff","mode":"normal"}));
    }
    let image = anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap();
    assert_eq!(image.pixel(28, 20), Some([1.0, 0.0, 1.0, 1.0]), "stationary line at the crossing");
    check_planar_history(&mut s, &before);
}

#[test]
fn planar_order_brush_over_object() {
    paint_across_legacy_line(false);
}

#[test]
fn planar_order_settlement_over_object() {
    paint_across_legacy_line(true);
}

#[test]
fn planar_order_refused_settlement_retains_line_below_object() {
    use anicraft_geom::{Path, Vec2, planar::MAX_SEGMENTS};
    let mut s = blank();
    run(&mut s, "draw.rect", json!({"x":0,"y":0,"w":8,"h":8,"object":true}));
    run(&mut s, "draw.line", json!({"x0":0,"y0":4,"x1":8,"y1":4}));
    let mut path = Path::new();
    path.move_to(Vec2::ZERO);
    for i in 0..=MAX_SEGMENTS {
        path.line_to(Vec2::new(i as f32 + 1.0, (i % 2) as f32));
    }
    let kf = s.editable_keyframe().unwrap();
    let line = std::sync::Arc::make_mut(&mut kf.elements[0]);
    let id = line.id;
    if let ElementKind::Shape(sh) = &mut line.kind {
        sh.path = std::sync::Arc::new(path.clone());
    }
    let before = s.doc.clone();
    s.begin_gesture("Move");
    run(&mut s, "element.translate", json!({"dx":1,"dy":0}));
    run(&mut s, "draw.float", json!({}));
    s.end_gesture();
    run(&mut s, "edit.deselect", json!({}));
    let els = s.visible_elements();
    assert!(els.iter().any(|e| e.id == id && matches!(&e.kind, ElementKind::Shape(sh) if !sh.merge && *sh.path == path)));
    assert_eq!(els[0].id, id, "retained fallback line stays below the object");
    check_planar_history(&mut s, &before);
}

#[test]
fn planar_order_inline_stroke_over_legacy_fill() {
    let mut s = blank();
    s.doc.stage.width = 80;
    s.doc.stage.height = 48;
    // Bounds (16,0)..(56,40) are width 40 in draw.rect.
    run(&mut s, "draw.rect", json!({"x":16,"y":0,"w":40,"h":40,"fill":"#ff0000","stroke":null}));
    run(&mut s, "draw.rect", json!({"x":0,"y":0,"w":8,"h":8,"object":true}));
    s.editable_keyframe().unwrap().elements.swap(0, 1);
    let before = s.doc.clone();
    run(&mut s, "draw.line", json!({"x0":24,"y0":20,"x1":64,"y1":20,"stroke":"#0000ff","stroke_width":4}));
    let check = |s: &Session| {
        let image = anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap();
        assert_eq!(image.pixel(60, 20), Some([0.0, 0.0, 1.0, 1.0]));
        assert_eq!(image.pixel(40, 20), Some([1.0, 0.0, 0.0, 1.0]));
        let els = s.visible_elements();
        let ElementKind::Shape(line) = &els[0].kind else { panic!("expected the surviving stroke below the object") };
        assert!(line.merge && line.stroke.is_some());
        let left = line.path.transformed(&els[0].transform).bounds().min.x;
        assert!((left - 56.0).abs() < 0.01, "surviving centreline starts at {left}, expected the fill edge");
    };
    check(&s);
    assert_eq!(s.selection.id_list(), vec![s.visible_elements()[0].id.0]);
    check_planar_history(&mut s, &before);
    run(&mut s, "raw.merge", json!({}));
    check(&s);
}

#[test]
fn partial_merge_preserves_joined_line_runs() {
    join_across_object(true, true, 32);
    join_across_object(true, false, 32);
}

#[test]
fn partial_merge_preserves_equal_fill_runs() {
    join_across_object(false, true, 32);
    join_across_object(false, true, 28);
    join_across_object(false, false, 32);
}

#[test]
fn partial_merge_keeps_strokes_on_both_sides_of_an_object() {
    let mut s = blank();
    s.doc.stage.width = 80;
    s.doc.stage.height = 40;
    // Two separate raw lines, with a drawing object between them in the stack.
    let line = |s: &mut Session, y| {
        run(s, "draw.line", json!({"x0": 8, "y0": y, "x1": 72, "y1": y, "stroke": "#ff00ff", "stroke_width": 4}));
    };
    line(&mut s, 10);
    run(&mut s, "draw.rect", json!({"x": 50, "y": 0, "w": 30, "h": 40, "fill": "#00ff00", "stroke": null, "object": true}));
    line(&mut s, 30);
    s.editable_keyframe().unwrap().elements.swap(1, 2);
    let before = anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap();
    assert_ne!(before.pixel(60, 10), before.pixel(60, 30));
    run(&mut s, "draw.erase", json!({"points": [[16, 4], [16, 36]], "size": 4, "mode": "lines"}));
    let after = anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap();
    for y in [10, 30] {
        assert_ne!(before.pixel(16, y), after.pixel(16, y));
        assert_eq!(before.pixel(60, y), after.pixel(60, y));
    }
}

#[test]
fn merged_fills_leave_no_line_of_the_stage_between_them() {
    // Issue #182: an oval drawn over a rectangle cuts it along a curve; the white stage must
    // not show along the cut (ADR 0138). Red and blue have no green; the stage is all green.
    let mut s = blank();
    run(&mut s, "draw.rect", json!({"x": 100, "y": 100, "w": 300, "h": 200, "fill": "#ff0000", "stroke": null}));
    run(&mut s, "draw.ellipse", json!({"x": 180, "y": 130, "w": 140, "h": 110, "fill": "#0000ff", "stroke": null}));
    assert_eq!(count(&s), (2, 0));
    let dl = anicraft_doc::evaluate(&s.doc, 0);
    assert!(dl.items.last().is_some_and(|i| i.joins), "the fills of one drawing join");
    // At a zoom that puts the curve across pixels every way.
    let scale = 1.37;
    let pm = anicraft_render::render_frame(&s.doc, 0, scale).unwrap();
    let px = |v: f32| (v * scale) as u32;
    let mut worst = 0.0f32;
    for y in px(105.0)..px(295.0) {
        for x in px(105.0)..px(395.0) {
            worst = worst.max(pm.pixel(x, y).unwrap()[1]);
        }
    }
    assert!(worst < 0.01, "the stage shows through: {worst}");
}

// #960: two black rectangles form an L. The last rectangle fills its corner.
fn adjoining_fills(x: f32, y: f32, width: f32) -> Session {
    let mut s = blank();
    for (x, y, w, color) in [(x, y + 1.0, width, "#000000"), (x + width - 1.0, y, 1.0, "#000000"), (x, y, width - 1.0, "#0000ff")] {
        run(&mut s, "draw.rect", json!({"x": x, "y": y, "w": w, "h": 1, "fill": color, "stroke": null}));
    }
    s
}

fn assert_raw_fill(s: &Session, x: f32, y: f32, color: Rgba) {
    let at = anicraft_geom::Vec2::new(x, y);
    let paints: Vec<_> = s
        .visible_elements()
        .into_iter()
        .filter_map(|e| match &e.kind {
            ElementKind::Shape(sh) if sh.merge && sh.path.contains(at, &e.transform, sh.fill_rule) => sh.fill.clone(),
            _ => None,
        })
        .collect();
    assert_eq!(paints, [Paint::Solid(color)], "raw coverage at {at:?}");
}

fn scale_and_settle(y: f32, updates: &[f32]) {
    let mut s = adjoining_fills(100.0, y, 3.0);
    run(&mut s, "edit.select_all", json!({}));
    s.begin_gesture("Scale");
    for k in updates {
        run(&mut s, "element.set_transform", json!({"sx": k, "sy": k}));
        run(&mut s, "draw.float", json!({}));
    }
    s.end_gesture();
    // Sample the interior of each cell after scaling about (101.5, y + 1).
    let check = |s: &Session| {
        for dx in [-10.0, 0.0, 10.0] {
            assert_raw_fill(s, 101.5 + dx, y + 6.0, Rgba::BLACK);
            assert_raw_fill(s, 101.5 + dx, y - 4.0, if dx > 0.0 { Rgba::BLACK } else { Rgba::hex(0x0000ff) });
        }
    };
    check(&s);
    run(&mut s, "element.pick", json!({"x": 50, "y": 50}));
    assert!(s.floating.is_none());
    check(&s);
}

#[test]
fn adjoining_fills_survive_scale_commit() {
    scale_and_settle(408.96, &[10.0]);
}

#[test]
fn adjoining_fills_survive_incremental_scale_commit() {
    // The live Properties field updates as each digit of 1000% is typed.
    scale_and_settle(2.97, &[0.01, 0.1, 1.0, 10.0]);
}

// Put a tiny gap along the shared edge, as separate transforms can do.
fn offset_inset() -> Session {
    let mut s = adjoining_fills(0.0, 0.0, 23.0);
    run(&mut s, "element.translate", json!({"dx": 0, "dy": -1.0 / 16_384.0}));
    run(&mut s, "edit.deselect", json!({}));
    assert_raw_fill(&s, 22.5, 0.5, Rgba::BLACK);
    s
}

#[test]
fn adjoining_fills_survive_a_distant_paint_brush_stroke() {
    let mut s = offset_inset();
    run(&mut s, "draw.brush", json!({"points": [[1, 0.5], [3, 0.5]], "as_stroke": true, "size": 0.2, "color": "#00ff00"}));
    assert_raw_fill(&s, 22.5, 0.5, Rgba::BLACK);
    assert!(shapes(&s).iter().any(|sh| sh.merge && sh.stroke.is_some()));
}

#[test]
fn adjoining_fills_survive_a_distant_anchor_edit() {
    let mut s = offset_inset();
    let y = -1.0 / 16_384.0;
    let moved = run(&mut s, "raw.move_point", json!({"x": 0, "y": y, "to_x": 0.5, "to_y": y, "merge": false}));
    let ids: Vec<_> = moved["points"].as_array().unwrap().iter().map(|p| &p[0]).collect();
    assert_raw_fill(&s, 22.5, 0.5, Rgba::BLACK);
    run(&mut s, "raw.merge", json!({"ids": ids}));
    assert_raw_fill(&s, 22.5, 0.5, Rgba::BLACK);
}

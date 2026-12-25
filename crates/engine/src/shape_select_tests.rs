//! Distort, Advanced Smooth and the Magic Wand as commands (ADR 0142; P-020 and P-018).

use crate::Session;
use crate::cmds_erase::measure_els;
use anicraft_doc::{Bitmap, BitmapId, Document, Element, ElementKind, Paint};
use anicraft_geom::{PathCmd, Vec2};
use serde_json::{Value, json};
use std::sync::Arc;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn err(s: &mut Session, id: &str, p: Value) -> String {
    s.execute(id, &p).expect_err("refused").to_string()
}

fn shape(e: &Element) -> &anicraft_doc::Shape {
    match &e.kind {
        ElementKind::Shape(sh) => sh,
        other => panic!("not a shape: {other:?}"),
    }
}

/// The area of an element's outline on the stage.
fn area(e: &Element) -> f64 {
    let loops: Vec<Vec<Vec2>> = shape(e).path.flatten(&e.transform, 0.005).into_iter().map(|p| p.points).collect();
    anicraft_geom::polygons::area(&loops).abs()
}

// ----- Distort ----------------------------------------------------------------------------------

/// A 100 × 50 drawing object at (10, 20), selected, with a distortion open on it.
fn distorted(fill: Value) -> (Session, Value) {
    let mut s = Session::new(Document::default());
    run(&mut s, "draw.rect", json!({"x": 10, "y": 20, "w": 100, "h": 50, "stroke": null, "fill": "#ff8800", "object": true}));
    if !fill.is_null() {
        run(&mut s, "paint.set_fill", fill);
    }
    let v = run(&mut s, "modify.distort", json!({}));
    (s, v)
}

/// At rest the frame is the shapes' box; a taper keeps the frame's sides straight and the
/// shape is the trapezoid; each move is one undo step back to the frame before it.
#[test]
fn distort_reshapes_to_the_frame() {
    let (mut s, v) = distorted(Value::Null);
    assert_eq!(v["corners"], json!([[10.0, 20.0], [110.0, 20.0], [110.0, 70.0], [10.0, 70.0]]));
    assert_eq!(v["bounds"], json!([10.0, 20.0, 100.0, 50.0]));
    let steps = s.history_len();
    // The top side half as wide, about its middle.
    run(&mut s, "modify.distort_move", json!({"index": 0, "x": 35, "y": 20}));
    let r = run(&mut s, "modify.distort_move", json!({"index": 1, "x": 85, "y": 20}));
    assert_eq!(s.history_len(), steps + 2, "one step per move");
    assert_eq!((r["exact"].as_bool(), r["fills_kept"].as_u64()), (Some(false), Some(0)), "{r}");
    let el = s.visible_elements().remove(0);
    assert!((area(&el) - 3750.0).abs() < 1.0, "the trapezoid's area, not {}", area(&el));
    assert!(shape(&el).path.cmds.iter().all(|c| !matches!(c, PathCmd::CubicTo(..))), "the frame's sides stay straight");
    // Moves start from the shapes as they were: back at rest, the rectangle is itself again.
    run(&mut s, "modify.distort_move", json!({"corners": v["corners"]}));
    assert!((area(&s.visible_elements()[0]) - 5000.0).abs() < 0.01);
    // Undo goes back to the frame that made what is on the stage.
    run(&mut s, "edit.undo", json!({}));
    let (_, _, corners) = s.distortion().expect("still open");
    assert_eq!((corners[0], corners[1]), (Vec2::new(35.0, 20.0), Vec2::new(85.0, 20.0)));
    // It is not an envelope, and closing ends it.
    assert!(s.envelope().is_none());
    assert!(err(&mut s, "modify.envelope_move", json!({"index": 0, "x": 0, "y": 0})).contains("no envelope"));
    assert_eq!(run(&mut s, "modify.envelope_close", json!({}))["closed"], true);
    assert!(err(&mut s, "modify.distort_move", json!({"index": 0, "x": 0, "y": 0})).contains("no distortion"));
}

/// Where a gradient's line starts on the stage.
fn gradient_start(s: &Session) -> Vec2 {
    let el = s.visible_elements().remove(0);
    match &shape(&el).fill {
        Some(Paint::Linear { start, .. }) => el.transform.apply(*start),
        other => panic!("not a linear gradient: {other:?}"),
    }
}

/// A frame that is a parallelogram is one matrix, and a gradient follows it exactly; any other
/// frame bends, the gradient stays where it was, and the result says so.
#[test]
fn distort_maps_a_gradient_exactly_or_says_it_stayed() {
    let stops = json!([{"offset": 0, "color": "#ff0000"}, {"offset": 1, "color": "#0000ff"}]);
    let (mut s, _) = distorted(json!({"type": "linear", "stops": stops}));
    let before = gradient_start(&s);
    // Sheared and moved: the rest box (10, 20, 100 × 50) onto a parallelogram.
    let skew = [[30.0, 0.0], [180.0, 10.0], [160.0, 90.0], [10.0, 80.0]];
    let r = run(&mut s, "modify.distort_move", json!({"corners": skew}));
    assert_eq!((r["exact"].as_bool(), r["fills_kept"].as_u64()), (Some(true), Some(0)), "{r}");
    let rest = anicraft_geom::Rect::new(10.0, 20.0, 110.0, 70.0);
    let quad = skew.map(|[x, y]| Vec2::new(x, y));
    let xf = anicraft_geom::envelope::quad_affine(&rest, &quad, 0.01).expect("a parallelogram");
    assert!(gradient_start(&s).distance(xf.apply(before)) < 1e-2, "{:?} vs {:?}", gradient_start(&s), xf.apply(before));
    assert!(before.distance(xf.apply(before)) > 5.0, "the test's matrix moves the gradient");
    // A taper is no matrix: the gradient is where it was before any of this.
    let r = run(&mut s, "modify.distort_move", json!({"corners": [[35, 20], [85, 20], [110, 70], [10, 70]]}));
    assert_eq!((r["exact"].as_bool(), r["fills_kept"].as_u64()), (Some(false), Some(1)), "{r}");
    assert!(gradient_start(&s).distance(before) < 1e-3);
}

/// What can't be distorted is refused with what to do about it; hostile frames are refused.
#[test]
fn distort_refuses_what_it_cannot_reshape() {
    let mut s = Session::new(Document::default());
    assert!(err(&mut s, "modify.distort", json!({})).contains("select"));
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 50, "h": 50, "fill": "#ff0000", "object": true}));
    run(&mut s, "modify.convert_to_symbol", json!({}));
    assert!(err(&mut s, "modify.distort", json!({})).contains("Break Apart"));
    let (mut s, _) = distorted(Value::Null);
    for bad in [json!({"corners": [[0, 0], [1, 1]]}), json!({"corners": [[0, 0], [1e30, 0], [1, 1], [0, 1]]}), json!({"index": 4, "x": 0, "y": 0}), json!({"index": 0, "x": f64::NAN, "y": 0}), json!({})] {
        assert!(s.execute("modify.distort_move", &bad).is_err(), "{bad}");
    }
    // A frame folded over itself still draws something finite.
    run(&mut s, "modify.distort_move", json!({"corners": [[110, 70], [10, 20], [110, 20], [10, 70]]}));
    let b = s.selection_bounds();
    assert!(b.min.is_finite() && b.max.is_finite());
}

// ----- Advanced Smooth --------------------------------------------------------------------------

/// `below` and `above` choose the corners Smooth changes, on the stage as in the geometry.
#[test]
fn smooth_takes_only_the_angles_asked_for() {
    let mut s = Session::new(Document::default());
    run(&mut s, "draw.path", json!({"d": "M0 0 L40 10 L80 0 L90 40 L100 0 L140 10", "fill": null, "stroke": "#000000", "object": true}));
    let anchors = |s: &Session| -> Vec<Vec2> {
        let el = s.visible_elements().remove(0);
        shape(&el).path.editable_anchors().into_iter().map(|(_, p)| el.transform.apply(p)).collect()
    };
    let has = |s: &Session, x: f32, y: f32| anchors(s).iter().any(|p| p.distance(Vec2::new(x, y)) < 1e-2);
    run(&mut s, "modify.smooth", json!({"strength": 100, "below": 60}));
    assert!(!has(&s, 90.0, 40.0) && has(&s, 40.0, 10.0), "only the sharp corner moved: {:?}", anchors(&s));
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "modify.smooth", json!({"strength": 100, "above": 120}));
    assert!(has(&s, 90.0, 40.0) && !has(&s, 40.0, 10.0), "only the gentle corners moved: {:?}", anchors(&s));
    assert!(err(&mut s, "modify.smooth", json!({"below": 200})).contains("angle"));
}

// ----- the Magic Wand ---------------------------------------------------------------------------

const RED: [u8; 4] = [220, 30, 30, 255];
const BLUE: [u8; 4] = [30, 30, 220, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

/// A 40 × 20 bitmap, red on the left half and blue on the right, with a white 6 × 6 square at
/// (5, 5) in the red: placed at (100, 50) at twice its size. Returns the placed element.
fn bitmap_session() -> (Session, u64) {
    let mut s = Session::new(Document::default());
    let mut rgba = Vec::new();
    for y in 0..20u32 {
        for x in 0..40u32 {
            rgba.extend(if (5..11).contains(&x) && (5..11).contains(&y) { WHITE } else if x < 20 { RED } else { BLUE });
        }
    }
    let id = BitmapId(s.doc.alloc_id());
    s.doc.bitmaps.push(Arc::new(Bitmap::from_rgba(id, "flag.png", 40, 20, rgba).expect("a bitmap")));
    let el = run(&mut s, "library.place", json!({"bitmap": id.0}))["element"].as_u64().expect("placed");
    run(&mut s, "element.set_transform", json!({"x": 100, "y": 50, "sx": 2, "sy": 2}));
    (s, el)
}

/// The selected elements.
fn selected(s: &Session) -> Vec<Arc<Element>> {
    s.visible_elements().into_iter().filter(|e| s.selection.has_id(e.id)).collect()
}

fn selected_area(s: &Session) -> f64 {
    measure_els(&selected(s)).0
}

fn selected_holds(s: &Session, x: f32, y: f32) -> bool {
    selected(s).iter().any(|e| shape(e).path.contains(Vec2::new(x, y), &e.transform, shape(e).fill_rule))
}

/// A click selects the joined area of the clicked colour, cut out of the bitmap: not the same
/// colour elsewhere, not the hole in it, and not the whole shape.
#[test]
fn the_wand_selects_a_joined_area_of_a_broken_apart_bitmap() {
    let (mut s, _) = bitmap_session();
    // A placed bitmap is broken apart first.
    assert!(err(&mut s, "raw.select_wand", json!({"x": 106, "y": 56})).contains("Break Apart"));
    run(&mut s, "modify.break_apart", json!({}));
    run(&mut s, "edit.deselect", json!({}));
    let pieces = s.visible_elements().len();
    let history = s.history_len();
    // In the red, at bitmap pixel (3, 3).
    let r = run(&mut s, "raw.select_wand", json!({"x": 106, "y": 56}));
    assert_eq!(r["pixels"], 20 * 20 - 36, "the red half without the white square: {r}");
    assert!(r["cut"].as_u64().unwrap_or(0) >= 1 && r["whole"] == 0, "{r}");
    // 364 pixels at twice their size: straight edges and square corners are kept exactly,
    // whatever the smoothing.
    let want = 364.0 * 4.0;
    assert!((selected_area(&s) - want).abs() < 0.01, "{} vs {want}", selected_area(&s));
    assert!(selected_holds(&s, 106.0, 56.0) && selected_holds(&s, 138.0, 88.0), "the red is selected");
    assert!(!selected_holds(&s, 116.0, 66.0), "the white square is a hole in it");
    assert!(!selected_holds(&s, 150.0, 60.0), "the blue half is not");
    // Selecting is no undo step, and deselecting heals the cut.
    assert_eq!(s.history_len(), history);
    run(&mut s, "edit.deselect", json!({}));
    assert_eq!(s.visible_elements().len(), pieces, "the bitmap is whole again");
    // Shift adds the blue half; the white square stays out.
    run(&mut s, "raw.select_wand", json!({"x": 106, "y": 56}));
    run(&mut s, "raw.select_wand", json!({"x": 150, "y": 60, "add": true}));
    let both = (364.0 + 400.0) * 4.0;
    assert!((selected_area(&s) - both).abs() < both * 0.02, "{} vs {both}", selected_area(&s));
    // Deleting the selection is one undo step.
    run(&mut s, "edit.delete", json!({}));
    assert_eq!(s.history_len(), history + 1);
    run(&mut s, "edit.undo", json!({}));
    // The widest threshold takes the blue with the red (190 apart on red and blue); white is
    // 225 from red on green and blue, and stays out.
    let all = run(&mut s, "raw.select_wand", json!({"x": 106, "y": 56, "threshold": 200, "smoothing": "pixels"}));
    assert_eq!(all["pixels"], 40 * 20 - 36, "{all}");
    // A click on nothing deselects.
    let none = run(&mut s, "raw.select_wand", json!({"x": 900, "y": 900}));
    assert!(s.selection.is_empty() && none["pixels"] == 0);
}

/// The wand maps its area through the fill's own matrix: a bitmap turned and scaled on the
/// stage is cut where its pixels are drawn.
#[test]
fn the_wand_follows_a_turned_bitmap() {
    let (mut s, _) = bitmap_session();
    run(&mut s, "modify.rotate_cw", json!({}));
    run(&mut s, "modify.break_apart", json!({}));
    let whole: f64 = measure_els(&s.visible_elements()).0;
    assert!((whole - 3200.0).abs() < 1.0, "{whole}");
    // The bitmap's box is now 40 wide and 80 tall; its blue half is the lower one.
    let b = s.selection_bounds();
    run(&mut s, "edit.deselect", json!({}));
    let at = Vec2::new(b.center().x, b.max.y - 6.0);
    let r = run(&mut s, "raw.select_wand", json!({"x": at.x, "y": at.y}));
    assert_eq!(r["pixels"], 400, "{r}");
    assert!((selected_area(&s) - 1600.0).abs() < 32.0, "{}", selected_area(&s));
    let sel = selected(&s);
    let bounds = sel.iter().fold(anicraft_geom::Rect::EMPTY, |r, e| r.union(&s.element_bounds(e.id)));
    assert!(bounds.min.y >= b.center().y - 0.5 && bounds.max.y <= b.max.y + 0.5, "{bounds:?} in the lower half of {b:?}");
}

/// What the wand can't read is refused with what to do instead.
#[test]
fn the_wand_refuses_what_is_not_a_bitmap() {
    let mut s = Session::new(Document::default());
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 50, "h": 50, "fill": "#ff0000", "object": false}));
    assert!(err(&mut s, "raw.select_wand", json!({"x": 25, "y": 25})).contains("bitmap"));
    for bad in [json!({"x": 1, "y": 1, "threshold": 201}), json!({"x": 1, "y": 1, "smoothing": "silky"}), json!({"x": 1e30, "y": 1}), json!({"y": 1})] {
        assert!(s.execute("raw.select_wand", &bad).is_err(), "{bad}");
    }
}

/// A large, noisy bitmap stays within the wand's limits: the edge is thinned and says so, or
/// the click is refused; either way in bounded time.
#[test]
fn the_wand_is_bounded_on_a_noisy_bitmap() {
    let mut s = Session::new(Document::default());
    // A 600 × 600 checkerboard of single pixels joined by a lattice: one area with a very long edge.
    let (w, h) = (600u32, 600u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            rgba.extend(if x % 2 == 0 || y % 2 == 0 { RED } else { WHITE });
        }
    }
    let id = BitmapId(s.doc.alloc_id());
    s.doc.bitmaps.push(Arc::new(Bitmap::from_rgba(id, "noise.png", w, h, rgba).expect("a bitmap")));
    run(&mut s, "library.place", json!({"bitmap": id.0}));
    run(&mut s, "modify.break_apart", json!({}));
    let corner = s.selection_bounds().min;
    let t = std::time::Instant::now();
    match s.execute("raw.select_wand", &json!({"x": corner.x + 0.5, "y": corner.y + 0.5, "smoothing": "pixels"})) {
        Ok(r) => assert!(r["points"].as_u64().is_some_and(|n| n <= 10_000) && r["edge_tolerance"].as_f64().is_some_and(|t| t > 0.0), "{r}"),
        Err(e) => assert!(e.to_string().contains("ragged"), "{e}"),
    }
    println!("noisy 600 x 600 wand: {:?}", t.elapsed());
}

/// The Lasso reports no shape selected whole when it could cut what it crossed.
#[test]
fn the_lasso_says_how_many_shapes_it_took_whole() {
    let mut s = Session::new(Document::default());
    run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 100, "h": 80, "fill": "#ff0000", "stroke": null, "object": false}));
    run(&mut s, "edit.deselect", json!({}));
    let r = run(&mut s, "raw.select_area", json!({"points": [[-10, -10], [50, -10], [50, 90], [-10, 90]]}));
    assert_eq!((r["cut"].as_u64(), r["whole"].as_u64()), (Some(1), Some(0)), "{r}");
}

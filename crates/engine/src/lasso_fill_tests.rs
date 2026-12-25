//! Lasso Fill (`paint.lasso_fill`): the area a loop encloses takes the fill, the paint mode
//! clips it to the selected fill, and it is one undo step.

use crate::Session;
use anicraft_doc::{ElementId, ElementKind, Paint};
use anicraft_geom::{Rect, Vec2};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// A four-corner loop round the stage area (x0, y0)..(x1, y1).
fn square(x0: f64, y0: f64, x1: f64, y1: f64) -> Value {
    json!([[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
}

/// Whether a filled shape on the active layer covers `p`.
fn covers(s: &Session, p: Vec2) -> bool {
    s.visible_elements()
        .iter()
        .any(|e| matches!(&e.kind, ElementKind::Shape(sh) if sh.fill.is_some() && sh.path.contains(p, &e.transform, sh.fill_rule)))
}

/// Whether the new red paint, not the selected blue source, covers this point.
fn red_covers(s: &Session, p: Vec2) -> bool {
    s.visible_elements().iter().any(|e| {
        matches!(&e.kind, ElementKind::Shape(sh) if matches!(&sh.fill, Some(Paint::Solid(c)) if c.r > c.b) && sh.path.contains(p, &e.transform, sh.fill_rule))
    })
}

/// The bounds of every filled shape on the active layer.
fn fill_bounds(s: &Session) -> Rect {
    s.visible_elements().iter().fold(Rect::EMPTY, |r, e| match &e.kind {
        ElementKind::Shape(sh) if sh.fill.is_some() => r.union(&sh.path.bounds().transformed(&e.transform)),
        _ => r,
    })
}

/// The fill covers the area inside the loop, and nothing outside it.
#[test]
fn the_fill_covers_the_area_the_loop_encloses() {
    let mut s = Session::default();
    let v = run(&mut s, "paint.lasso_fill", json!({"points": square(100.0, 100.0, 300.0, 200.0), "color": "#ff0000", "object": false}));
    assert_eq!(v["merged"], json!(true));
    assert!(covers(&s, Vec2::new(200.0, 150.0)), "the middle of the loop is filled");
    assert!(!covers(&s, Vec2::new(50.0, 50.0)), "the stage outside the loop is not");
    let b = fill_bounds(&s);
    assert!(b.min.x >= 99.9 && b.max.x <= 300.1 && b.min.y >= 99.9 && b.max.y <= 200.1, "the fill stays inside the loop: {b:?}");
}

/// Paint Selection paints only inside the selected fill: nothing spills past its edge.
#[test]
fn paint_selection_clips_the_fill_to_the_selected_fill() {
    let mut s = Session::default();
    let rect =
        run(&mut s, "draw.rect", json!({"x": 100, "y": 100, "w": 200, "h": 100, "fill": "#3366cc", "stroke": null, "object": true}))["element"]
            .as_u64()
            .expect("a rectangle");
    s.select_only([ElementId(rect)]);
    let v = run(
        &mut s,
        "paint.lasso_fill",
        json!({"points": square(150.0, 120.0, 400.0, 180.0), "color": "#ff0000", "mode": "selection", "object": true}),
    );
    assert_eq!(v["merged"], json!(false));
    assert!(red_covers(&s, Vec2::new(250.0, 150.0)), "new red paint covers the overlap");
    assert!(!red_covers(&s, Vec2::new(350.0, 150.0)), "new paint does not spill past the selected fill");
    assert!(covers(&s, Vec2::new(125.0, 150.0)), "the original fill remains outside the loop");
    assert!(!red_covers(&s, Vec2::new(125.0, 150.0)), "new paint stays inside the loop");
    assert!(fill_bounds(&s).max.x <= 300.1, "nothing lies past the selected fill's edge");
}

/// Paint Selection with no fill selected paints nothing and says so, rather than filling the loop.
#[test]
fn paint_selection_with_nothing_selected_paints_nothing() {
    let mut s = Session::default();
    let layer = s.timeline().layer(s.layer).expect("active layer");
    s.frame = layer.end_frame();
    assert!(s.timeline().layer(s.layer).expect("active layer").keyframe_at(s.frame).is_none(), "the fixture starts outside a keyframe");
    let (doc, revision, history) = (s.doc.clone(), s.revision, s.history_len());
    let v = run(&mut s, "paint.lasso_fill", json!({"points": square(100.0, 100.0, 300.0, 200.0), "mode": "selection"}));
    assert_eq!(v["painted"], json!(false));
    assert!(s.doc == doc, "nothing painted must not create a keyframe");
    assert_eq!(s.revision, revision);
    assert_eq!(s.history_len(), history);
}

/// The whole fill is one undo step.
#[test]
fn a_lasso_fill_is_one_undo_step() {
    let mut s = Session::default();
    let before = s.visible_elements().len();
    run(&mut s, "paint.lasso_fill", json!({"points": square(100.0, 100.0, 300.0, 200.0), "color": "#ff0000"}));
    assert_ne!(s.visible_elements().len(), before, "the loop filled something");
    s.undo().expect("one step to undo");
    assert_eq!(s.visible_elements().len(), before);
}

/// A loop with no area to enclose is refused, not filled.
#[test]
fn a_loop_with_no_area_is_refused() {
    let mut s = Session::default();
    assert!(s.execute("paint.lasso_fill", &json!({"points": [[0, 0], [50, 0], [100, 0]]})).is_err());
}

/// With the fill swatch None, a lasso fill with no colour is refused and paints nothing; an
/// explicit colour still paints, since the artist asked for it.
#[test]
fn a_lasso_fill_with_the_swatch_none_is_refused_not_painted() {
    let mut s = Session::default();
    s.style.use_fill = false;
    let before = s.visible_elements().len();
    let loop_pts = square(100.0, 100.0, 300.0, 200.0);
    assert!(s.execute("paint.lasso_fill", &json!({"points": loop_pts.clone()})).is_err(), "no colour and the swatch is None");
    assert_eq!(s.visible_elements().len(), before, "a refused fill paints nothing");
    assert!(!covers(&s, Vec2::new(200.0, 150.0)));
    run(&mut s, "paint.lasso_fill", json!({"points": loop_pts, "color": "#ff0000", "object": false}));
    assert!(covers(&s, Vec2::new(200.0, 150.0)), "an explicit colour paints whatever the swatch says");
}

/// The stage-space x of a shape's gradient start and end.
fn ramp_x(s: &Session, id: u64) -> (f32, f32) {
    let els = s.visible_elements();
    let e = els.iter().find(|e| e.id == ElementId(id)).expect("the filled element");
    let ElementKind::Shape(sh) = &e.kind else { panic!("a shape") };
    match &sh.fill {
        Some(Paint::Linear { start, end, .. }) => (e.transform.apply(*start).x, e.transform.apply(*end).x),
        _ => panic!("a linear gradient fill"),
    }
}

/// With Lock Fill on, a Lasso Fill's gradient from the swatch runs on across the stage; off, it is
/// fitted to its own loop. The locked ramp is wider than the loop, and starts left of it.
#[test]
fn a_lasso_fill_follows_the_swatch_lock_fill() {
    let mut s = Session::default();
    run(&mut s, "paint.set_fill", json!({"type": "linear", "selection": false}));
    let fitted = run(&mut s, "paint.lasso_fill", json!({"points": square(100.0, 100.0, 300.0, 200.0), "object": true}))["element"].as_u64().unwrap();
    run(&mut s, "paint.lock_fill", json!({"on": true}));
    let locked = run(&mut s, "paint.lasso_fill", json!({"points": square(400.0, 300.0, 600.0, 400.0), "object": true}))["element"].as_u64().unwrap();
    let width = |(a, b): (f32, f32)| (b - a).abs();
    let (f0, f1) = ramp_x(&s, fitted);
    let (l0, l1) = ramp_x(&s, locked);
    assert!(width((l0, l1)) > width((f0, f1)), "the locked ramp runs across the stage, wider than the fitted one");
    assert!(l0.min(l1) < 400.0, "the locked ramp starts left of its loop");
    // Stage-anchored: another locked loop elsewhere gets the same ramp endpoints, not its own.
    let locked2 = run(&mut s, "paint.lasso_fill", json!({"points": square(700.0, 100.0, 800.0, 200.0), "object": true}))["element"].as_u64().unwrap();
    let (m0, m1) = ramp_x(&s, locked2);
    assert!((m0 - l0).abs() < 0.01 && (m1 - l1).abs() < 0.01, "locked ramps share stage endpoints: ({l0}, {l1}) vs ({m0}, {m1})");
}

/// Whether a blue filled shape on the active layer covers `p`.
fn blue_covers(s: &Session, p: Vec2) -> bool {
    s.visible_elements().iter().any(|e| {
        matches!(&e.kind, ElementKind::Shape(sh) if matches!(&sh.fill, Some(Paint::Solid(c)) if c.b > c.r) && sh.path.contains(p, &e.transform, sh.fill_rule))
    })
}

/// A translucent fill is its own shape, so it composites over the opaque blue beneath it rather
/// than merging (which would cut the blue away where the wash lies).
#[test]
fn a_translucent_fill_stays_its_own_shape_over_the_drawing() {
    let mut s = Session::default();
    run(&mut s, "paint.lasso_fill", json!({"points": square(100.0, 100.0, 300.0, 200.0), "color": "#0000ff", "object": false}));
    let v = run(&mut s, "paint.lasso_fill", json!({"points": square(200.0, 120.0, 400.0, 180.0), "color": "#ff000080", "object": false}));
    assert_eq!(v["merged"], json!(false), "a wash is not merged drawing");
    assert!(blue_covers(&s, Vec2::new(250.0, 150.0)), "the blue beneath the wash is still there");
}

#[test]
fn a_translucent_paint_fills_wash_stays_under_the_existing_line() {
    for (mode, wash_is_first) in [("fills", true), ("normal", false)] {
        let mut s = Session::default();
        run(&mut s, "draw.line", json!({"x0": 80, "y0": 150, "x1": 320, "y1": 150, "stroke": "#000000", "stroke_width": 4, "object": false}));
        let line = s.visible_elements()[0].id;
        let v = run(
            &mut s,
            "paint.lasso_fill",
            json!({"points": square(100.0, 100.0, 300.0, 200.0), "color": "#ff000080", "mode": mode, "object": false}),
        );
        assert_eq!(v["merged"], json!(false), "the wash stays a separate shape");
        let wash = ElementId(v["element"].as_u64().expect("the wash element"));
        let expected = if wash_is_first { vec![wash, line] } else { vec![line, wash] };
        assert_eq!(s.visible_elements().iter().map(|element| element.id).collect::<Vec<_>>(), expected, "{mode} paint order");
    }
}

/// Paint Selection with the selected fill lying away from the loop paints nothing, and leaves the
/// keyframe and undo history as they were.
#[test]
fn paint_selection_outside_the_selected_fill_paints_nothing() {
    let mut s = Session::default();
    let rect =
        run(&mut s, "draw.rect", json!({"x": 100, "y": 100, "w": 200, "h": 100, "fill": "#3366cc", "stroke": null, "object": true}))["element"]
            .as_u64()
            .expect("a rectangle");
    s.select_only([ElementId(rect)]);
    let (doc, revision, history) = (s.doc.clone(), s.revision, s.history_len());
    let v = run(
        &mut s,
        "paint.lasso_fill",
        json!({"points": square(400.0, 400.0, 500.0, 480.0), "color": "#ff0000", "mode": "selection", "object": true}),
    );
    assert_eq!(v["painted"], json!(false));
    assert!(s.doc == doc, "nothing painted must not change the document");
    assert_eq!(s.revision, revision);
    assert_eq!(s.history_len(), history);
}

/// Paint Behind with a loop wholly inside an opaque fill paints nothing: the document and undo
/// history are kept, and the response says so.
#[test]
fn paint_behind_inside_an_opaque_fill_paints_nothing() {
    let mut s = Session::default();
    run(&mut s, "paint.lasso_fill", json!({"points": square(100.0, 100.0, 300.0, 200.0), "color": "#ff0000", "object": false}));
    let (doc, revision, history) = (s.doc.clone(), s.revision, s.history_len());
    let v =
        run(&mut s, "paint.lasso_fill", json!({"points": square(150.0, 120.0, 250.0, 180.0), "color": "#0000ff", "mode": "behind", "object": false}));
    assert_eq!(v["painted"], json!(false), "the response says nothing was painted");
    assert!(s.doc == doc, "the existing fill keeps its identity");
    assert_eq!(s.revision, revision);
    assert_eq!(s.history_len(), history);
}

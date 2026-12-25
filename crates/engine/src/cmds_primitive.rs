//! Rectangle Primitive and Oval Primitive (ADR 0142, P-020; issues #555 and #638): shapes that
//! keep what they were drawn with, so each corner's radius, and an oval's start angle, end angle
//! and inner radius, can be changed afterwards.
//!
//! A primitive is a drawing object (it never merges). `draw.rect_primitive` and
//! `draw.oval_primitive` draw one; `modify.primitive` reads and changes its parameters, drawing
//! the outline again from them. The parameters are live only while the outline is theirs
//! (`Shape::live_primitive`): reshape it by hand, bend it or break it apart and it is an
//! ordinary shape, as in the reference app.

use crate::cmds_draw::{MAX_EXTENT, add_shape, rect_params, style};
use crate::cmds_width::id_param;
use crate::params::*;
use crate::{CommandSpec, EngineError, Result, Session};
use anicraft_doc::primitive::{MAX_INNER, Primitive};
use anicraft_doc::{ElementId, ElementKind};
use anicraft_geom::Vec2;
use serde_json::{Value, json};
use std::sync::Arc;

pub fn specs() -> Vec<CommandSpec> {
    let c = |id, label, menu, shortcut, params, mutates, run| CommandSpec { id, label, menu, shortcut, params, mutates, run };
    vec![
        c(
            "draw.rect_primitive",
            "Rectangle Primitive",
            "",
            None,
            "{x, y, w, h, radius? (every corner) | radii?: [top-left, top-right, bottom-right, bottom-left] (stage units; negative turns a corner inwards; each is held to half the shorter side), fill?, stroke?, stroke_width?, profile?, cap?, join?, style?, dash?} draws a rectangle that keeps its corner radii editable (modify.primitive). Always a drawing object → {element, kind, primitive}",
            true,
            draw_rect as crate::RunFn,
        ),
        c(
            "draw.oval_primitive",
            "Oval Primitive",
            "",
            None,
            "{x, y, w, h, start?, end? (degrees 0..=360, clockwise from three o'clock; equal: the whole oval; default 0), inner? (the hole's radius as a percentage of the oval's, 0..=99, default 0), close?: bool (default true; false leaves a part of the oval as an open arc, which has a line and no fill), fill?, stroke?, stroke_width?, profile?, cap?, join?, style?, dash?} draws an oval that keeps its angles and inner radius editable (modify.primitive). Always a drawing object → {element, kind, primitive}",
            true,
            draw_oval,
        ),
        c(
            "modify.primitive",
            "Primitive Options",
            "",
            None,
            "{id? (default: the one selected shape), w?, h? (about its centre), and for a rectangle radius? | radii?: [tl, tr, br, bl], for an oval start?, end?, inner?, close?} changes a Rectangle or Oval Primitive's options and draws its outline again from them; with none of them, only reads. A shape whose outline was edited by hand is no longer a primitive, and says so → {id, primitive: {kind: rect, w, h, radii} | {kind: oval, w, h, start, end, inner, close}}",
            true,
            set,
        ),
    ]
}

/// A primitive as commands report it (an oval's inner radius as a percentage).
pub fn primitive_json(p: &Primitive) -> Value {
    match *p {
        Primitive::Rect { w, h, radii } => json!({"kind": "rect", "w": w, "h": h, "radii": radii}),
        Primitive::Oval { w, h, start, end, inner, closed } => json!({"kind": "oval", "w": w, "h": h, "start": start, "end": end, "inner": inner * 100.0, "close": closed}),
    }
}

/// Params `radius` (every corner) or `radii` (each), when either is given.
fn radii_param(p: &Value) -> Result<Option<[f32; 4]>> {
    let ok = |r: f32| if r.abs() <= MAX_EXTENT { Ok(r) } else { Err(EngineError::Param("a corner radius is too large".into())) };
    if let Some(list) = p.get("radii") {
        let bad = || EngineError::Param("param 'radii' must be 4 numbers: top-left, top-right, bottom-right, bottom-left".into());
        let list = list.as_array().filter(|l| l.len() == 4).ok_or_else(bad)?;
        let mut r = [0.0f32; 4];
        for (slot, v) in r.iter_mut().zip(list) {
            *slot = ok(v.as_f64().map(|f| f as f32).filter(|f| f.is_finite()).ok_or_else(bad)?)?;
        }
        return Ok(Some(r));
    }
    Ok(match opt_f32(p, "radius")? {
        Some(r) => Some([ok(r)?; 4]),
        None => None,
    })
}

fn angle_param(p: &Value, key: &str) -> Result<Option<f32>> {
    match opt_f32(p, key)? {
        Some(a) if !(0.0..=360.0).contains(&a) => Err(EngineError::Param(format!("param '{key}' must be an angle between 0 and 360 degrees"))),
        a => Ok(a),
    }
}

/// Param `inner`, a percentage, as a share of the radius.
fn inner_param(p: &Value) -> Result<Option<f32>> {
    match opt_f32(p, "inner")? {
        Some(i) if !(0.0..=MAX_INNER * 100.0).contains(&i) => Err(EngineError::Param("param 'inner' must be between 0 and 99 (per cent of the radius)".into())),
        i => Ok(i.map(|i| i / 100.0)),
    }
}

/// Draws `prim` in the box at `(x, y)` as a drawing object and marks it.
fn add(s: &mut Session, name: &str, prim: Primitive, corner: Vec2, p: &Value) -> Result<Value> {
    let prim = prim.sanitized();
    let (w, h) = prim.size();
    let (fill, stroke) = style(s, p, !prim.open())?;
    if prim.open() && stroke.is_none() {
        return Err(EngineError::Param("an open arc has no fill: give it a stroke".into()));
    }
    let mut out = add_shape(s, name, prim.path(), Vec2::new(corner.x + w / 2.0, corner.y + h / 2.0), fill, stroke, true)?;
    let id = out.get("element").and_then(Value::as_u64).map(ElementId).ok_or_else(|| EngineError::State("the shape was not added".into()))?;
    let kf = s.editable_keyframe()?;
    if let Some(e) = kf.elements.iter_mut().find(|e| e.id == id)
        && let ElementKind::Shape(sh) = &mut Arc::make_mut(e).kind
    {
        sh.primitive = Some(prim);
    }
    out["primitive"] = primitive_json(&prim);
    Ok(out)
}

fn draw_rect(s: &mut Session, p: &Value) -> Result<Value> {
    let (x, y, w, h) = rect_params(p)?;
    add(s, "rect_primitive", Primitive::Rect { w, h, radii: radii_param(p)?.unwrap_or([0.0; 4]) }, Vec2::new(x, y), p)
}

fn draw_oval(s: &mut Session, p: &Value) -> Result<Value> {
    let (x, y, w, h) = rect_params(p)?;
    let prim = Primitive::Oval { w, h, start: angle_param(p, "start")?.unwrap_or(0.0), end: angle_param(p, "end")?.unwrap_or(0.0), inner: inner_param(p)?.unwrap_or(0.0), closed: opt_bool(p, "close")?.unwrap_or(true) };
    add(s, "oval_primitive", prim, Vec2::new(x, y), p)
}

/// Param `w` or `h`: a side.
fn side_param(p: &Value, key: &str) -> Result<Option<f32>> {
    match opt_f32(p, key)? {
        Some(v) if !(0.5..=MAX_EXTENT).contains(&v) => Err(EngineError::Param(format!("param '{key}' must be between 0.5 and 1,000,000"))),
        v => Ok(v),
    }
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    let id = match id_param(p)? {
        Some(id) => id,
        None => match s.selection.on(s.layer).as_slice() {
            [one] => *one,
            _ => return Err(EngineError::State("select one Rectangle or Oval Primitive".into())),
        },
    };
    let not_one = || EngineError::State("that shape is not a Rectangle or Oval Primitive: one whose outline has been reshaped, bent or broken apart is an ordinary shape".into());
    let el = s.visible_elements().into_iter().find(|e| e.id == id).ok_or_else(|| EngineError::State(format!("element {} is not on the active layer at this frame", id.0)))?;
    let ElementKind::Shape(sh) = &el.kind else { return Err(not_one()) };
    let was = sh.live_primitive().ok_or_else(not_one)?;
    let (w, h) = (side_param(p, "w")?, side_param(p, "h")?);
    let wrong = |keys: &[&str], kind: &str| match keys.iter().find(|k| p.get(**k).is_some()) {
        Some(k) => Err(EngineError::Param(format!("param '{k}' is not an option of {kind}"))),
        None => Ok(()),
    };
    let now = match was {
        Primitive::Rect { w: w0, h: h0, radii } => {
            wrong(&["start", "end", "inner", "close"], "a Rectangle Primitive")?;
            Primitive::Rect { w: w.unwrap_or(w0), h: h.unwrap_or(h0), radii: radii_param(p)?.unwrap_or(radii) }
        }
        Primitive::Oval { w: w0, h: h0, start, end, inner, closed } => {
            wrong(&["radius", "radii"], "an Oval Primitive")?;
            Primitive::Oval { w: w.unwrap_or(w0), h: h.unwrap_or(h0), start: angle_param(p, "start")?.unwrap_or(start), end: angle_param(p, "end")?.unwrap_or(end), inner: inner_param(p)?.unwrap_or(inner), closed: opt_bool(p, "close")?.unwrap_or(closed) }
        }
    }
    .sanitized();
    if now != was {
        if now.open() && sh.stroke.is_none() {
            return Err(EngineError::State("an open arc has no fill, and this oval has no line to show instead: give it a stroke first".into()));
        }
        let kf = s.editable_keyframe()?;
        let slot = kf.elements.iter_mut().find(|e| e.id == id).ok_or_else(|| EngineError::State(format!("element {} is not on this keyframe", id.0)))?;
        if let ElementKind::Shape(sh) = &mut Arc::make_mut(slot).kind {
            sh.path = Arc::new(now.path());
            sh.primitive = Some(now);
            // An open outline has no fill, as in the reference app.
            if now.open() {
                sh.fill = None;
            }
        }
    }
    Ok(json!({"id": id.0, "primitive": primitive_json(&now)}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use anicraft_doc::{Document, Shape};

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    fn shape(s: &Session, id: u64) -> Shape {
        match s.visible_elements().into_iter().find(|e| e.id.0 == id).map(|e| e.kind.clone()) {
            Some(ElementKind::Shape(sh)) => sh,
            other => panic!("no shape {id}: {other:?}"),
        }
    }

    /// A rectangle primitive is a drawing object even with Object Drawing off, its radii change
    /// after it is drawn (one undo step each), and it keeps its place and box.
    #[test]
    fn a_rectangle_keeps_its_corners_editable() {
        let mut s = Session::new(Document::default());
        run(&mut s, "draw.object_drawing", json!({"on": false}));
        let made = run(&mut s, "draw.rect_primitive", json!({"x": 100, "y": 50, "w": 200, "h": 100, "radius": 20, "fill": "#3366cc"}));
        let id = made["element"].as_u64().expect("an element");
        assert!(!shape(&s, id).merge, "a primitive never merges");
        assert_eq!(made["primitive"]["radii"], json!([20.0, 20.0, 20.0, 20.0]));
        let box_before = s.selection_bounds();
        let corner_cut = |s: &Session| !shape(s, id).path.contains(Vec2::new(-98.0, -48.0), &anicraft_geom::Affine::IDENTITY, Default::default());
        assert!(corner_cut(&s));
        // Square the top-left corner only.
        let r = run(&mut s, "modify.primitive", json!({"radii": [0, 20, -20, 500]}));
        assert_eq!(r["primitive"]["radii"], json!([0.0, 20.0, -20.0, 50.0]), "held to half the shorter side");
        assert!(!corner_cut(&s), "the top-left corner is square now");
        assert_eq!(s.selection_bounds(), box_before, "the box stays where it was");
        assert_eq!(shape(&s, id).fill, Some(anicraft_doc::Paint::Solid(anicraft_doc::Rgba::hex(0x3366cc))));
        // Reading changes nothing and is no undo step.
        let before = s.undo_label().map(str::to_owned);
        assert_eq!(run(&mut s, "modify.primitive", json!({}))["primitive"], r["primitive"]);
        assert_eq!(s.undo_label().map(str::to_owned), before);
        run(&mut s, "edit.undo", json!({}));
        assert!(corner_cut(&s), "undo brings the radius back");
        assert_eq!(run(&mut s, "modify.primitive", json!({"id": id}))["primitive"]["radii"], json!([20.0, 20.0, 20.0, 20.0]));
        // A new size, about the centre.
        run(&mut s, "modify.primitive", json!({"w": 100}));
        let b = s.selection_bounds();
        assert!((box_before.width() - b.width() - 100.0).abs() < 1e-3 && (b.center().x - 200.0).abs() < 1e-3, "{b:?}");
        // An oval's options are not a rectangle's.
        assert!(s.execute("modify.primitive", &json!({"start": 10})).is_err());
    }

    /// An oval primitive's angles and hole change after it is drawn; opening it takes its fill
    /// (and needs a line); the whole default oval is the Oval tool's outline.
    #[test]
    fn an_oval_keeps_its_angles_and_inner_radius_editable() {
        let mut s = Session::new(Document::default());
        let made = run(&mut s, "draw.oval_primitive", json!({"x": 0, "y": 0, "w": 100, "h": 100, "fill": "#ff0000", "stroke": "#000000", "stroke_width": 2}));
        let id = made["element"].as_u64().expect("an element");
        assert_eq!(*shape(&s, id).path, anicraft_geom::Path::ellipse8(0.0, 0.0, 50.0, 50.0));
        let inside = |s: &Session, x: f32, y: f32| shape(s, id).path.contains(Vec2::new(x, y), &anicraft_geom::Affine::IDENTITY, Default::default());
        let r = run(&mut s, "modify.primitive", json!({"start": 0, "end": 270, "inner": 50}));
        assert_eq!(r["primitive"], json!({"kind": "oval", "w": 100.0, "h": 100.0, "start": 0.0, "end": 270.0, "inner": 50.0, "close": true}));
        assert!(inside(&s, 26.0, 26.0) && !inside(&s, 26.0, -26.0), "the quarter after 270° is gone");
        assert!(!inside(&s, 5.0, 5.0), "the hole is open");
        run(&mut s, "modify.primitive", json!({"close": false}));
        assert_eq!(shape(&s, id).fill, None, "an open arc has no fill");
        assert!(shape(&s, id).live_primitive().is_some());
        for bad in [json!({"inner": 100}), json!({"start": 400}), json!({"radius": 3}), json!({"w": 0})] {
            assert!(s.execute("modify.primitive", &bad).is_err(), "{bad}");
        }
        // Without a line there would be nothing left to see.
        let bare = run(&mut s, "draw.oval_primitive", json!({"x": 200, "y": 0, "w": 50, "h": 50, "start": 0, "end": 90, "fill": "#00ff00", "stroke": null}));
        assert!(s.execute("modify.primitive", &json!({"id": bare["element"], "close": false})).is_err());
        assert!(s.execute("draw.oval_primitive", &json!({"x": 0, "y": 0, "w": 50, "h": 50, "end": 90, "close": false, "stroke": null})).is_err());
    }

    /// Reshaped by hand, bent or broken apart, a primitive is an ordinary shape and the options
    /// say so; moved, scaled or recoloured it is still one.
    #[test]
    fn an_edited_outline_is_no_longer_a_primitive() {
        let mut s = Session::new(Document::default());
        let draw = |s: &mut Session| run(s, "draw.rect_primitive", json!({"x": 0, "y": 0, "w": 80, "h": 40, "radius": 5, "fill": "#3366cc"}))["element"].as_u64().expect("an element");
        let id = draw(&mut s);
        run(&mut s, "modify.transform", json!({"a": 2, "b": 0, "c": 0, "d": 0.5, "e": 30, "f": 10}));
        run(&mut s, "modify.primitive", json!({"radius": 9}));
        assert!(shape(&s, id).live_primitive().is_some(), "scaling and moving keep it");
        run(&mut s, "modify.smooth", json!({"strength": 100}));
        assert_eq!(shape(&s, id).live_primitive(), None);
        let err = s.execute("modify.primitive", &json!({"radius": 2})).expect_err("no longer a primitive");
        assert!(err.to_string().contains("ordinary shape"), "{err}");
        let id = draw(&mut s);
        run(&mut s, "modify.break_apart", json!({}));
        assert!(s.execute("modify.primitive", &json!({"id": id})).is_err(), "broken apart");
        // The file keeps a primitive.
        let id = draw(&mut s);
        let saved = serde_json::to_string(&s.doc).expect("writes");
        let s2 = Session::new(serde_json::from_str(&saved).expect("reads"));
        assert!(shape(&s2, id).live_primitive().is_some());
    }
}

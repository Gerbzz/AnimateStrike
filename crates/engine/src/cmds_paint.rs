//! Paint Bucket, Ink Bottle and Eyedropper; the fill swatch's gradients and bitmaps, Lock Fill
//! and the Gradient Transform tool (ADR 0074).
//!
//! AniCraft shapes are independent objects (like object drawing), so a fill for an area
//! enclosed by several shapes has to be found, not looked up:
//!
//! 1. Click on a filled shape: it is recoloured.
//! 2. Otherwise the active layer at the playhead is rasterized into a "wall" mask with the
//!    renderer's own coverage rasterizer (fills and stroke outlines), walls are thickened by the
//!    gap size so small openings close, and the area is flood-filled from the click.
//! 3. An area that reaches the edge of the artwork is not enclosed: nothing is added and the
//!    message suggests a larger gap.
//! 4. The region is grown back under the walls (so no hairline shows between fill and line),
//!    traced into closed contours (`geom::trace`), fitted with curves (`geom::fit_curve`) and
//!    added as a fill-only shape at the bottom of the layer, below the lines that bound it.
//!
//! The grid is at most `MAX_GRID` cells on its long side (cell size grows for big artwork), so
//! the cost is bounded whatever the document.

use crate::cmds_brush::{PaintMode, Region, TOO_MUCH, paint_region, paint_stacks};
use crate::cmds_raw::{area_points_param, clean_loop, loop_is_degenerate};
use crate::merge::{self, Part, mergeable, reach};
use crate::params::*;
use crate::{CommandSpec, EngineError, Result, Session};
use anicraft_doc::stroke_style::MAX_DASH_LENGTH;
use anicraft_doc::{BitmapId, ColorEffect, DisplayItem, Dash, Element, ElementId, ElementKind, GradientStop, MAX_FOCAL, MAX_GRADIENT_STOPS, Paint, Rgba, Shape, Spread, Stroke};
use anicraft_geom::raw::{self as rawgeom, Cubic, Seg};
use anicraft_geom::trace::contours;
use anicraft_geom::walk::cubic_point;
use anicraft_geom::{Affine, FillRule, Path, PathCmd, Rect, Vec2, fit_curve, planar};
use anicraft_render::raster::{Coverage, IRect};
use anicraft_render::stroke::stroke_polygons;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::Arc;

pub fn specs() -> Vec<CommandSpec> {
    let c = |id, label, menu, shortcut, params, mutates, run| CommandSpec { id, label, menu, shortcut, params, mutates, run };
    vec![
        c(
            "paint.bucket",
            "Paint Bucket",
            "",
            None,
            "{x, y, color?, gap? (stage units: how wide an opening still counts as closed), object?: bool} fills the closed area under the point, or recolours the fill there; unless `object` (default: the Object Drawing setting), the fill is raw and merges with the drawing (an area closed by raw lines and fills is filled exactly up to them)",
            true,
            bucket as crate::RunFn,
        ),
        c(
            "paint.lasso_fill",
            "Lasso Fill",
            "",
            None,
            "{points: [[x, y], ..] (a loop in stage coordinates, closed automatically with straight sides; 3..=10000 points), color?: \"#rrggbb\" or \"#rrggbbaa\" (default: the fill swatch's paint; an error while the swatch is None), mode?: normal|fills|behind|selection|inside (the Brush's paint modes: Paint Selection and Paint Inside clip the fill to the selected fills or to the fill the loop starts on; default normal), object?: bool (default: the Object Drawing setting)} fills the area the loop encloses on the active layer and keyframe, in one undo step; off Object Drawing the fill is raw and merges with the drawing → {element, elements, mode, merged}, or {painted: false, reason} when the paint mode leaves nothing to fill",
            true,
            lasso_fill as crate::RunFn,
        ),
        c("paint.ink", "Ink Bottle", "", None, "{x, y, color?, width?, profile?, cap?, join?, miter?, style?, dash?, dash_offset?, dot_spacing?} (the tool's line style unless given; see stroke.set_style)", true, ink),
        c("paint.pick", "Eyedropper", "", None, "{x, y, other?: bool (into the other swatch only: a fill's colour into the stroke, a line's into the fill), slop?} picks the style under the point on any visible layer into the tool settings: a fill's paint (solid, gradient or bitmap, kept where it is on the stage) into the fill swatch, a line's colour, width and profile into the stroke settings", false, pick_style),
        c("paint.apply_style", "Apply Style", "", None, "{fill?: bool, stroke?: bool} (default both) gives the selected shapes the fill swatch's paint (shapes with a fill) and the stroke settings (shapes with a line, and drawing objects without one)", true, |s, p| s.each_layer(false, |s| apply_style(s, p))),
        c(
            "paint.set_fill",
            "Fill",
            "",
            None,
            "{type?: solid|linear|radial|bitmap (default: solid when `color` is given, else every fill keeps its own kind: the swatch its, each selected shape its, so `stops` alone changes gradients and leaves solid fills as they are), color? (solid, \"#rrggbb\" or \"#rrggbbaa\"), stops?: [{offset: 0..1, color: \"#rrggbb\" | \"#rrggbbaa\"}, ..] (2 to 15; each stop has its own alpha), spread?: extend|reflect|repeat, linear_rgb?: bool, focal?: -0.98..0.98 (radial), bitmap?: id, selection?: bool (default true)} sets the fill swatch (what new shapes, the Paint Bucket and the Brush pour) and, unless `selection` is false, the fills of the selected shapes. A shape keeping its kind of fill keeps where its gradient or bitmap lies; one changing kind gets it fitted to its bounds. A new gradient starts white to black → {fill: {type, ..}, changed}",
            true,
            set_fill,
        ),
        c(
            "paint.transform_fill",
            "Gradient Transform",
            "",
            None,
            "{element?: id (default: the selected shapes with a gradient or bitmap fill), frame?: [a, b, c, d, e, f] (the fill's frame in the space being edited: the box -1..1 onto a linear gradient's span, a radial gradient's ring or one copy of a bitmap), or changes made in this order: scale_x?, scale_y?, scale? (along the frame's own axes), skew_x?, skew_y? (degrees, along its axes), rotate? (degrees, about its centre), move?: [dx, dy], center?: [x, y]; focal?: -0.98..0.98 (radial)} moves, turns, scales or skews where a gradient or bitmap fill lies, as the Gradient Transform tool (F) does → {changed, frames: [[a, b, c, d, e, f], ..]}",
            true,
            |s, p| s.each_layer(false, |s| transform_fill(s, p)),
        ),
        c("paint.lock_fill", "Lock Fill", "", None, "{on?: bool (default: toggle)} Lock Fill: a gradient or bitmap from the fill swatch is poured where it lies on the stage, running on across shapes; off, each shape gets it fitted to its bounds → {on}", false, lock_fill),
    ]
}

/// Longest side of the flood-fill grid, in cells.
const MAX_GRID: f32 = 1400.0;

/// Items of the active layer at the playhead, back to front.
fn layer_items(s: &Session) -> Vec<DisplayItem> {
    s.display_list().items.iter().filter(|i| i.layer == s.layer && i.outline.is_none()).cloned().collect()
}

/// Topmost item of the active layer under `p`: `(element, inside its fill)`.
fn pick(items: &[DisplayItem], p: Vec2, slop: f32) -> Option<(ElementId, bool)> {
    items.iter().rev().find_map(|it| {
        let hw = it.stroke.as_ref().map_or(0.0, |s| s.reach() * it.transform.mean_scale());
        if !it.path.bounds().transformed(&it.transform).inflate(hw + slop).contains(p) {
            return None;
        }
        let inside = it.fill.is_some() && it.path.contains(p, &it.transform, it.fill_rule);
        (inside || it.path.distance_to_edge(p, &it.transform) <= hw + slop).then_some((it.element, inside))
    })
}

fn element_shape_mut(s: &mut Session, id: ElementId) -> Result<&mut Shape> {
    let kf = s.editable_keyframe()?;
    let el = kf.elements_mut_where(|e| e == id).into_iter().next().ok_or_else(|| EngineError::State("that shape is not on the active layer at this frame".into()))?;
    match &mut el.kind {
        ElementKind::Shape(sh) => Ok(sh),
        ElementKind::Symbol { .. } => Err(EngineError::State("symbol instances keep their own colours; break it apart (Ctrl+B) or edit the symbol to paint it".into())),
        ElementKind::Text(_) => Err(EngineError::State("text has its own colour (Properties); break it apart (Ctrl+B) to paint it as a shape".into())),
        ElementKind::Camera => Err(EngineError::State("the camera has no paint (its tint is in Properties)".into())),
        ElementKind::Group { .. } => Err(EngineError::State("a group keeps its members' colours; double-click it to paint inside, or ungroup it (Ctrl+Shift+G)".into())),
    }
}

fn bucket(s: &mut Session, p: &Value) -> Result<Value> {
    let at = Vec2::new(f32_req(p, "x")?, f32_req(p, "y")?);
    // The fill swatch: a gradient or bitmap stays where it is on the stage with Lock Fill, else
    // it is fitted to the shape it fills (ADR 0074).
    let given = opt_color(p, "color")?.map(Paint::Solid);
    let gap = opt_f32(p, "gap")?.unwrap_or(0.0);
    if !(0.0..=1000.0).contains(&gap) {
        return Err(EngineError::Param("param 'gap' must be between 0 and 1000".into()));
    }
    let object = crate::cmds_draw::object_param(s, p)?;
    let items = layer_items(s);
    // 1. On a fill: recolour it. A raw fill then joins the fills of its new colour it touches.
    if let Some((id, true)) = pick(&items, at, 0.0) {
        let to_local = items.iter().find(|i| i.element == id).and_then(|i| i.transform.inverse()).unwrap_or(Affine::IDENTITY);
        let style = s.style.clone();
        let sh = element_shape_mut(s, id)?;
        sh.fill = Some(match &given {
            Some(c) => c.clone(),
            None => style.fill_paint_for(&to_local, &sh.path.bounds()),
        });
        if sh.merge {
            crate::cmds_raw::remerge_in_place(s, &[id])?;
            return Ok(json!({"recolored": id.0, "merged": true}));
        }
        return Ok(json!({"recolored": id.0}));
    }
    // 2. Find the enclosed area: exactly, when raw lines and fills close it off (ADR 0042),
    //    else from the rasterized layer.
    let exact = if object { None } else { crate::merge::enclosed_area(&s.visible_elements(), at) };
    let was_exact = exact.is_some();
    let path = match exact {
        Some(p) => p,
        None => enclosed_region(&items, at, gap)?.ok_or_else(|| EngineError::State("this area isn't closed. Close the outline, or choose a larger gap size".into()))?,
    };
    let c = path.bounds().center();
    let local = path.transformed(&Affine::translate(-c.x, -c.y));
    let id = ElementId(s.doc.alloc_id());
    let el = Element {
        id,
        name: String::new(),
        transform: Affine::translate(c.x, c.y),
        color: ColorEffect::default(),
        kind: ElementKind::Shape(Shape { fill: Some(given.unwrap_or_else(|| s.style.fill_paint_for(&Affine::translate(-c.x, -c.y), &local.bounds()))), path: Arc::new(local), stroke: None, fill_rule: FillRule::EvenOdd, merge: !object, warp: None, primitive: None }),
    };
    if !object {
        // Raw: behind the drawing, so it takes only what is empty and joins the fills of its
        // colour it meets; the lines that bound it stay on top.
        let ids = crate::merge::merge_in_order(s, vec![el], crate::merge::Order::Behind)?;
        s.selection.clear();
        return Ok(json!({"element": ids.first().map(|e| e.0), "elements": ids.iter().map(|e| e.0).collect::<Vec<_>>(), "merged": true, "exact": was_exact}));
    }
    let kf = s.editable_keyframe()?;
    if kf.elements.len() >= 100_000 {
        return Err(EngineError::State("too many elements on this keyframe".into()));
    }
    // Under everything on the layer, so the lines that bound it stay on top.
    kf.elements.insert(0, Arc::new(el));
    Ok(json!({"element": id.0}))
}

/// Lasso Fill: the area a loop encloses, filled with the fill swatch's paint or `color`. The
/// paint mode places it as it places a brush stroke (Paint Selection and Paint Inside clip it),
/// and off Object Drawing an opaque fill is one raw fill that merges with the drawing, while a
/// translucent one stays its own shape and composites (as the Brush's washes do, ADR 0102).
///
/// With no `color`, a swatch set to None (`use_fill` off) refuses rather than pouring a colour
/// the swatch shows as none; an explicit `color` always paints.
fn lasso_fill(s: &mut Session, p: &Value) -> Result<Value> {
    let pts = clean_loop(&area_points_param(p, "points")?);
    if loop_is_degenerate(&pts) {
        return Err(EngineError::State("the loop encloses no area to fill; draw a closed loop round the area".into()));
    }
    let mode_key = opt_str(p, "mode")?.unwrap_or("normal");
    let mode = PaintMode::from_key(mode_key).ok_or_else(|| EngineError::Param(format!("unknown paint mode '{mode_key}' (normal, fills, behind, selection or inside)")))?;
    let color = opt_color(p, "color")?.map(Paint::Solid);
    if color.is_none() && !s.style.use_fill {
        return Err(EngineError::State("the fill swatch is None, so there is no fill colour to paint with; give a colour, or turn the fill on in the fill swatch".into()));
    }
    let object = crate::cmds_draw::object_param(s, p)?;
    let mut path = Path::new();
    for (i, &q) in pts.iter().enumerate() {
        if i == 0 {
            path.move_to(q);
        } else {
            path.line_to(q);
        }
    }
    path.close();
    // The clipped paint modes keep what lies in their region (ADR 0080); Paint Inside started on
    // empty stage paints the empty area there, behind the drawing, as Paint Behind does.
    let (area, order) = match mode {
        PaintMode::Selection | PaintMode::Inside => {
            // Region lookup can prepare a keyframe and register motion and rig edits before we
            // know whether anything is painted. Preserve the timeline on a no-op.
            let before = s.doc.clone();
            let had_motion_edit = s.motion_edit.is_some();
            let rig_edits = s.rig_edits.len();
            let (area, order, reason) = match paint_region(s, mode, pts[0], object)? {
                Region::Clip(r) => {
                    let clipped = planar::intersect(&path, FillRule::EvenOdd, &r).ok_or_else(|| EngineError::State(TOO_MUCH.into()))?;
                    if has_area(&clipped) {
                        (clipped, mode.order(), None)
                    } else {
                        (clipped, mode.order(), Some("nothing to fill there"))
                    }
                }
                Region::Empty => (path, crate::merge::Order::Behind, None),
                Region::Nowhere(why) => (path, mode.order(), Some(why)),
            };
            if let Some(why) = reason {
                s.doc = before;
                if !had_motion_edit {
                    s.motion_edit = None;
                }
                s.rig_edits.truncate(rig_edits);
                return Ok(json!({"painted": false, "mode": mode.key(), "elements": [], "reason": why}));
            }
            (area, order)
        }
        _ => (path, mode.order()),
    };
    let c = area.bounds().center();
    let local = area.transformed(&Affine::translate(-c.x, -c.y));
    let fill = match color {
        Some(paint) => paint,
        None => s.style.fill_paint_for(&Affine::translate(-c.x, -c.y), &local.bounds()),
    };
    // Opaque ink joins the drawing; a wash stays its own shape and composites (ADR 0102).
    let own = object || paint_stacks(&fill);
    // A fully covered raw fill can be a no-op, including the provisional ID and keyframe edits.
    let before_merge = (!own).then(|| (s.doc.clone(), s.motion_edit.is_some(), s.rig_edits.len()));
    let id = ElementId(s.doc.alloc_id());
    let el = Element {
        id,
        name: String::new(),
        transform: Affine::translate(c.x, c.y),
        color: ColorEffect::default(),
        kind: ElementKind::Shape(Shape { fill: Some(fill), path: Arc::new(local), stroke: None, fill_rule: FillRule::EvenOdd, merge: !own, warp: None, primitive: None }),
    };
    if own {
        let kf = s.editable_keyframe()?;
        if kf.elements.len() >= 100_000 {
            return Err(EngineError::State("too many elements on this keyframe".into()));
        }
        match order {
            crate::merge::Order::Behind => kf.elements.insert(0, Arc::new(el)),
            crate::merge::Order::UnderLines if !object => {
                // A translucent raw-style wash stays separate, but never covers existing raw lines.
                let bounds = area.bounds();
                let before = kf.elements.iter().position(|old| {
                    crate::merge::mergeable(old).is_some_and(|shape| {
                        shape.fill.is_none() && shape.stroke.is_some() && !crate::merge::reach(shape, &old.transform).intersect(&bounds).is_empty()
                    })
                });
                kf.elements.insert(before.unwrap_or(kf.elements.len()), Arc::new(el));
            }
            crate::merge::Order::Top | crate::merge::Order::UnderLines => kf.elements.push(Arc::new(el)),
        }
        s.selection.clear();
        return Ok(json!({"element": id.0, "elements": [id.0], "mode": mode.key(), "merged": false}));
    }
    let (ids, merged) = crate::merge::merge_in_order_with_status(s, vec![el], order)?;
    // No piece of the fill shows (the loop lies wholly inside a fill that stays on top): the merge
    // only put the existing fill back under new ids. Leave the picture and undo history as they were.
    if ids.is_empty() {
        if let Some((doc, had_motion_edit, rig_edits)) = before_merge {
            s.doc = doc;
            if !had_motion_edit {
                s.motion_edit = None;
            }
            s.rig_edits.truncate(rig_edits);
        }
        return Ok(json!({"painted": false, "mode": mode.key(), "elements": [], "reason": "nothing to fill there"}));
    }
    let ids: Vec<u64> = ids.into_iter().map(|e| e.0).collect();
    s.selection.clear();
    Ok(json!({"element": ids.first(), "elements": ids, "mode": mode.key(), "merged": merged}))
}

/// Whether a path has an area's edges (anything but moves).
fn has_area(p: &Path) -> bool {
    p.cmds.iter().any(|c| matches!(c, PathCmd::CubicTo(..) | PathCmd::LineTo(..)))
}

/// Fills the empty area around `at` that the raw lines and fills of the active layer close off
/// with `paint`, as the Paint Bucket does (behind the lines, joining fills of its colour).
/// `false`: nothing closes it off.
pub(crate) fn fill_enclosed(s: &mut Session, at: Vec2, paint: Paint) -> Result<bool> {
    let Some(path) = crate::merge::enclosed_area(&s.visible_elements(), at) else { return Ok(false) };
    let c = path.bounds().center();
    let el = Element {
        id: ElementId(s.doc.alloc_id()),
        name: String::new(),
        transform: Affine::translate(c.x, c.y),
        color: ColorEffect::default(),
        kind: ElementKind::Shape(Shape { fill: Some(paint), path: Arc::new(path.transformed(&Affine::translate(-c.x, -c.y))), stroke: None, fill_rule: FillRule::EvenOdd, merge: true, warp: None, primitive: None }),
    };
    crate::merge::merge_in_order(s, vec![el], crate::merge::Order::Behind)?;
    Ok(true)
}

/// Grid over stage space: origin and cell size.
struct Grid {
    origin: Vec2,
    cell: f32,
}

impl Grid {
    fn to_px(&self) -> Affine {
        Affine::scale(1.0 / self.cell, 1.0 / self.cell).mul(&Affine::translate(-self.origin.x, -self.origin.y))
    }
}

/// The area around `at` enclosed by the layer's artwork, as a stage-space path; `None` when it
/// is not enclosed (or there is no artwork around it).
fn enclosed_region(items: &[DisplayItem], at: Vec2, gap: f32) -> Result<Option<Path>> {
    let mut bounds = Rect::EMPTY;
    for it in items {
        let pad = it.stroke.as_ref().map_or(0.0, |s| s.reach() * it.transform.mean_scale());
        bounds = bounds.union(&it.path.bounds().inflate(pad).transformed(&it.transform));
    }
    if bounds.is_empty() || !bounds.contains(at) || !(bounds.min.is_finite() && bounds.max.is_finite()) {
        return Ok(None);
    }
    let extent = bounds.width().max(bounds.height());
    let cell = (extent / MAX_GRID).max(0.5);
    // One free cell of margin all round: anything that reaches it is outside.
    let origin = bounds.min - Vec2::new(cell, cell);
    let w = (bounds.width() / cell).ceil() as usize + 3;
    let h = (bounds.height() / cell).ceil() as usize + 3;
    let g = Grid { origin, cell };
    let m = g.to_px();
    let mut wall = vec![0.0f32; w * h];
    let mut row = Vec::new();
    for it in items {
        let to_px = m.mul(&it.transform);
        let mut polys: Vec<(Vec<Vec<Vec2>>, FillRule)> = Vec::new();
        let lines = it.path.flatten(&to_px, 0.2);
        if it.fill.is_some() {
            polys.push((lines.iter().map(|l| l.points.clone()).collect(), it.fill_rule));
        }
        if let Some(st) = &it.stroke {
            let hw = (st.width * 0.5 * it.transform.mean_scale() / cell).max(0.5);
            let walls = match &st.profile {
                // A variable-width line walls off what it covers.
                Some(pr) => anicraft_render::stroke::variable_polygons(&lines, hw, pr, to_px.inverse().as_ref(), to_px.determinant() < 0.0),
                None => stroke_polygons(&lines, hw),
            };
            polys.push((walls, FillRule::NonZero));
        }
        for (pp, rule) in polys {
            let mut bb = Rect::EMPTY;
            for q in pp.iter().flatten() {
                bb.include(*q);
            }
            if bb.is_empty() {
                continue;
            }
            let ir = IRect { x0: (bb.min.x.floor() as i32).max(0), y0: (bb.min.y.floor() as i32).max(0), x1: (bb.max.x.ceil() as i32 + 1).min(w as i32), y1: (bb.max.y.ceil() as i32 + 1).min(h as i32) };
            if ir.is_empty() {
                continue;
            }
            let mut cov = Coverage::new(ir);
            for poly in &pp {
                cov.add_polygon(poly);
            }
            row.resize(ir.width(), 0.0);
            for y in 0..ir.height() {
                cov.resolve_row(y, rule, &mut row);
                let base = (ir.y0 as usize + y) * w + ir.x0 as usize;
                for (x, v) in row.iter().enumerate() {
                    if let Some(cellv) = wall.get_mut(base + x) {
                        *cellv = cellv.max(*v);
                    }
                }
            }
        }
    }
    // Any coverage is a wall, so hairlines cannot leak; then close gaps.
    let mut blocked: Vec<bool> = wall.iter().map(|v| *v > 0.02).collect();
    let gap_cells = gap / cell * 0.5;
    if gap_cells > 0.0 {
        let d = distance(&blocked, w, h);
        for (b, dv) in blocked.iter_mut().zip(&d) {
            *b = *dv <= gap_cells;
        }
    }
    // Flood fill from the click.
    let cx = ((at.x - origin.x) / cell) as usize;
    let cy = ((at.y - origin.y) / cell) as usize;
    let start = cy * w + cx;
    if blocked.get(start).copied().unwrap_or(true) {
        return Ok(None);
    }
    let mut region = vec![false; w * h];
    let mut q = VecDeque::from([start]);
    if let Some(r) = region.get_mut(start) {
        *r = true;
    }
    while let Some(i) = q.pop_front() {
        let (x, y) = (i % w, i / w);
        if x == 0 || y == 0 || x + 1 >= w || y + 1 >= h {
            // Reached the margin: open to the outside.
            return Ok(None);
        }
        for n in [i - 1, i + 1, i - w, i + w] {
            if !blocked.get(n).copied().unwrap_or(true) && !region.get(n).copied().unwrap_or(true) {
                if let Some(r) = region.get_mut(n) {
                    *r = true;
                }
                q.push_back(n);
            }
        }
    }
    // Grow back: free cells up to the closed gap (the wall thickening took them), and cells
    // under a line a little further, so the fill tucks under its outline. Never into open space
    // beyond a line.
    let d = distance(&region, w, h);
    let mask: Vec<f32> = d
        .iter()
        .zip(&wall)
        .map(|(dv, wv)| {
            let under_line = *wv > 0.02;
            let keep = *dv == 0.0 || (!under_line && *dv <= gap_cells) || (under_line && *dv <= gap_cells + 1.5);
            if keep { 1.0 } else { 0.0 }
        })
        .collect();
    let loops = contours(&mask, w, h);
    if loops.is_empty() {
        return Ok(None);
    }
    let mut path = Path::new();
    for lp in loops {
        let pts: Vec<Vec2> = lp.iter().map(|q| origin + *q * cell).collect();
        let part = fit_curve(&pts, (cell * 0.6).max(0.25), cell * 3.0, true);
        path.cmds.extend(part.cmds);
    }
    Ok((!path.is_empty()).then_some(path))
}

/// Distance in cells from each cell to the nearest `true` cell (two-pass 3-4 chamfer, ≈ 2 %
/// from Euclidean).
fn distance(src: &[bool], w: usize, h: usize) -> Vec<f32> {
    const FAR: f32 = 1e9;
    let mut d: Vec<f32> = src.iter().map(|b| if *b { 0.0 } else { FAR }).collect();
    let (a, b) = (1.0f32, 4.0f32 / 3.0);
    let at = |d: &Vec<f32>, x: isize, y: isize| -> f32 {
        if x < 0 || y < 0 || x as usize >= w || y as usize >= h { FAR } else { d.get(y as usize * w + x as usize).copied().unwrap_or(FAR) }
    };
    for y in 0..h as isize {
        for x in 0..w as isize {
            let i = y as usize * w + x as usize;
            let v = d.get(i).copied().unwrap_or(FAR).min(at(&d, x - 1, y) + a).min(at(&d, x, y - 1) + a).min(at(&d, x - 1, y - 1) + b).min(at(&d, x + 1, y - 1) + b);
            if let Some(c) = d.get_mut(i) {
                *c = v;
            }
        }
    }
    for y in (0..h as isize).rev() {
        for x in (0..w as isize).rev() {
            let i = y as usize * w + x as usize;
            let v = d.get(i).copied().unwrap_or(FAR).min(at(&d, x + 1, y) + a).min(at(&d, x, y + 1) + a).min(at(&d, x + 1, y + 1) + b).min(at(&d, x - 1, y + 1) + b);
            if let Some(c) = d.get_mut(i) {
                *c = v;
            }
        }
    }
    d
}

fn ink(s: &mut Session, p: &Value) -> Result<Value> {
    let at = Vec2::new(f32_req(p, "x")?, f32_req(p, "y")?);
    let color = opt_color(p, "color")?.unwrap_or(s.style.stroke);
    let width = opt_f32(p, "width")?.unwrap_or(s.style.stroke_width.max(1.0));
    if !(0.1..=1000.0).contains(&width) {
        return Err(EngineError::Param("param 'width' must be between 0.1 and 1000".into()));
    }
    let slop = opt_f32(p, "slop")?.unwrap_or(3.0).clamp(0.0, 100.0);
    let items = layer_items(s);
    let (id, _) = pick(&items, at, slop).ok_or_else(|| EngineError::State("click a shape to give it this stroke".into()))?;
    let profile = match opt_profile(p, "profile")? {
        Some(pr) => pr,
        None => s.style.profile(),
    };
    // The Ink Bottle carries the whole line: caps, joins and dashes too.
    let line = opt_stroke_style(p, &s.style.line, width)?.unwrap_or_else(|| s.style.line.clone());
    let stroke = Stroke::new(color, width).with_profile(profile).with_style(line);
    let is_raw_fill = {
        let m = s.editable_keyframe()?.elements.iter().find(|e| e.id == id).map(|e| e.transform);
        let sh = element_shape_mut(s, id)?;
        if sh.merge && sh.fill.is_some() {
            true
        } else {
            sh.stroke = Some(match m {
                Some(m) => {
                    ensure_dash_fits(&m, &stroke)?;
                    local_stroke(&stroke, &m)
                }
                None => stroke.clone(),
            });
            false
        }
    };
    if !is_raw_fill {
        return Ok(json!({"element": id.0}));
    }
    ink_raw_fill(s, id, stroke)
}

fn ink_result(ids: &[ElementId], fallback: ElementId) -> Value {
    match ids {
        [] => json!({"element": fallback.0}),
        [only] => json!({"element": only.0}),
        many => json!({"element": many.first().map(|e| e.0), "elements": many.iter().map(|e| e.0).collect::<Vec<_>>()}),
    }
}

fn cubic_bounds(c: &Cubic) -> Rect {
    let mut r = Rect::EMPTY;
    for &p in c {
        r.include(p);
    }
    r
}

fn span_len(c: &Cubic, t0: f32, t1: f32) -> f32 {
    let a = cubic_point(c, t0);
    let m = cubic_point(c, 0.5 * (t0 + t1));
    let b = cubic_point(c, t1);
    a.distance(m) + m.distance(b)
}

/// The stretch `(u_lo, u_hi)` of `edge` along which `line` runs within `tol` (`None` when they
/// stay apart or meet only at a point). Matches `planar::meet`'s coincidence check.
fn shared_stretch(line: &Cubic, edge: &Cubic, tol: f32) -> Option<(f32, f32)> {
    let mut ends: Vec<(f32, f32)> = Vec::with_capacity(4);
    for (t, p) in [(0.0f32, line[0]), (1.0, line[3])] {
        let (u, d) = rawgeom::nearest(edge, p);
        if d <= tol {
            ends.push((t, u));
        }
    }
    for (u, p) in [(0.0f32, edge[0]), (1.0, edge[3])] {
        let (t, d) = rawgeom::nearest(line, p);
        if d <= tol {
            ends.push((t, u));
        }
    }
    if ends.len() < 2 {
        return None;
    }
    let t_lo = ends.iter().map(|e| e.0).fold(f32::INFINITY, f32::min);
    let t_hi = ends.iter().map(|e| e.0).fold(f32::NEG_INFINITY, f32::max);
    let u_lo = ends.iter().map(|e| e.1).fold(f32::INFINITY, f32::min);
    let u_hi = ends.iter().map(|e| e.1).fold(f32::NEG_INFINITY, f32::max);
    if span_len(line, t_lo, t_hi) <= planar::SNAP || span_len(edge, u_lo, u_hi) <= planar::SNAP {
        return None;
    }
    let on_edge = (1..=5).all(|k| {
        let f = k as f32 / 6.0;
        rawgeom::nearest(edge, cubic_point(line, t_lo + (t_hi - t_lo) * f)).1 <= tol
    });
    let on_line = on_edge
        && (1..=5).all(|k| {
            let f = k as f32 / 6.0;
            rawgeom::nearest(line, cubic_point(edge, u_lo + (u_hi - u_lo) * f)).1 <= tol
        });
    on_line.then_some((u_lo, u_hi))
}

fn push_seg(path: &mut Path, seg: &Seg) {
    let cont = match path.cmds.last() {
        Some(PathCmd::LineTo(p) | PathCmd::QuadTo(_, p) | PathCmd::CubicTo(_, _, p)) => p.distance(seg.c[0]) <= planar::SNAP,
        _ => false,
    };
    if !cont {
        path.move_to(seg.c[0]);
    }
    if seg.line {
        path.line_to(seg.c[3]);
    } else {
        path.cubic_to(seg.c[1], seg.c[2], seg.c[3]);
    }
}

/// Segment-pair tests the Ink Bottle may make while finding a raw fill's uncovered outline. Past
/// this it refuses before changing anything (#1042).
const INK_PAIR_BUDGET: usize = 1 << 20;

/// Units of lookup over the drawing the Ink Bottle may spend finding a raw fill and its outline
/// lines, before it changes anything. Past this it refuses (#1042).
const INK_SCAN_BUDGET: usize = 1 << 22;

/// How close (stage units) a line must lie to a fill's outline to count as lying on it.
const INK_TOL: f32 = 2.0 * planar::SNAP;

/// `stroke` as a line under transform `m` must store it to draw at the requested width and
/// dashes: a stroke is scaled by its element's transform, so the requested one is divided by it.
fn local_stroke(stroke: &Stroke, m: &Affine) -> Stroke {
    let k = m.mean_scale();
    if k.is_finite() && k > 0.0 { stroke.scaled(1.0 / k) } else { stroke.clone() }
}

/// Restyles `e` as the Ink Bottle leaves it: the fill `fill` bare, and the outline `lines` in `stroke`.
fn restyle_outline(e: &mut Element, fill: ElementId, lines: &std::collections::HashSet<ElementId>, stroke: &Stroke) {
    let (is_fill, is_line) = (e.id == fill, lines.contains(&e.id));
    let m = e.transform;
    if let ElementKind::Shape(sh) = &mut e.kind {
        if is_fill {
            sh.stroke = None;
        } else if is_line {
            sh.stroke = Some(local_stroke(stroke, &m));
        }
    }
}

/// Applies [`restyle_outline`] to the drawing.
fn commit_outline(s: &mut Session, id: ElementId, lines: &std::collections::HashSet<ElementId>, stroke: &Stroke) -> Result<()> {
    for e in s.editable_keyframe()?.elements_mut_where(|eid| eid == id || lines.contains(&eid)) {
        restyle_outline(e, id, lines, stroke);
    }
    Ok(())
}

/// A run of a fill's outline that no line covers: its path, and where it starts and ends.
struct Stretch {
    path: Path,
    from: Vec2,
    to: Vec2,
}

/// Adds `seg` to the run it continues, or starts a new run.
fn push_stretch(runs: &mut Vec<Stretch>, seg: &Seg) {
    let joins = runs.last().is_some_and(|r| r.to.distance(seg.c[0]) <= planar::SNAP);
    if !joins {
        runs.push(Stretch { path: Path::new(), from: seg.c[0], to: seg.c[0] });
    }
    if let Some(r) = runs.last_mut() {
        push_seg(&mut r.path, seg);
        r.to = seg.c[3];
    }
}

/// Deterministic work the Ink Bottle's preflight may spend before it changes anything: one unit
/// per reach comparison and per path command or flattened line scanned. Past the limit it refuses (#1042).
struct Work {
    left: usize,
}

impl Work {
    fn new(limit: usize) -> Work {
        Work { left: limit }
    }

    fn spend(&mut self, units: usize) -> Result<()> {
        match self.left.checked_sub(units) {
            Some(left) => {
                self.left = left;
                Ok(())
            }
            None => {
                self.left = 0;
                Err(EngineError::State("that drawing is too busy around this outline to ink at once; ink a part of it".into()))
            }
        }
    }
}

/// Whether one end of `st` lies on one of the `selected` lines, so that it joins them. Each
/// selected path scanned is charged to `work` by the lines it flattens to.
fn joins_selected(st: &Stretch, selected: &[&Element], work: &mut Work) -> Result<bool> {
    for p in [st.from, st.to] {
        for e in selected {
            let Some(sh) = mergeable(e) else { continue };
            work.spend(sh.path.edge_cost(&e.transform).max(1))?;
            if sh.path.distance_to_edge(p, &e.transform) <= INK_TOL {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// A new raw line of `path` (stage space), stroked with `stroke`, its origin at its centre.
fn outline_element(path: &Path, stroke: &Stroke) -> Element {
    let c = path.bounds().center();
    Element {
        id: ElementId(0),
        name: String::new(),
        transform: Affine::translate(c.x, c.y),
        color: ColorEffect::default(),
        kind: ElementKind::Shape(Shape {
            path: Arc::new(path.transformed(&Affine::translate(-c.x, -c.y))),
            fill: None,
            stroke: Some(stroke.clone()),
            fill_rule: FillRule::default(),
            merge: true,
            warp: None,
            primitive: None,
        }),
    }
}

/// The indices of the raw shapes in `els` whose reach meets `area`, bottom to top, closed over
/// the raw shapes between them: a raw shape in that range whose reach meets one already in the
/// set joins it, until no more do. Merging raw shapes with each other keeps their order; what
/// [`reorders`] must refuse is a drawing object or unknown element between them.
fn touching_in(els: &[Arc<Element>], area: Rect, work: &mut Work) -> Result<Vec<usize>> {
    // Each reach scans its path's commands, so it is found (and charged for) once, up front.
    let mut reach_of: Vec<Option<Rect>> = Vec::with_capacity(els.len());
    let mut set: Vec<usize> = Vec::new();
    for (i, e) in els.iter().enumerate() {
        let sh = mergeable(e);
        work.spend(sh.map_or(1, |sh| sh.path.cmds.len().max(1)))?;
        let r = sh.map(|sh| reach(sh, &e.transform));
        if r.is_some_and(|r| !r.intersect(&area).is_empty()) {
            set.push(i);
        }
        reach_of.push(r);
    }
    while let (Some(&lo), Some(&hi)) = (set.first(), set.last()) {
        work.spend(set.len())?;
        let reaches: Vec<Rect> = set.iter().filter_map(|&i| reach_of.get(i).copied().flatten()).collect();
        let mut grow: Vec<usize> = Vec::new();
        for k in lo + 1..hi {
            work.spend(1 + set.len())?;
            if set.contains(&k) {
                continue;
            }
            let Some(rk) = reach_of.get(k).copied().flatten() else { continue };
            for r in &reaches {
                work.spend(1)?;
                if !r.intersect(&rk).is_empty() {
                    grow.push(k);
                    break;
                }
            }
        }
        if grow.is_empty() {
            break;
        }
        set.extend(grow);
        set.sort_unstable();
    }
    Ok(set)
}

/// Whether merging the `touching` shapes (indices into `els`, closed by [`touching_in`]) would
/// move one of them below an element between them that is not merged into it: a drawing object
/// or an unknown element. Raw shapes between them are already in `touching`, so they never count.
fn reorders(els: &[Arc<Element>], touching: &[usize], work: &mut Work) -> Result<bool> {
    let (Some(&lo), Some(&hi)) = (touching.first(), touching.last()) else { return Ok(false) };
    for k in lo + 1..hi {
        work.spend(1 + touching.len())?;
        if !touching.contains(&k) && els.get(k).is_none_or(|e| mergeable(e).is_none()) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether `e` would draw `stroke` with a dash longer than the document stores. A restyled line
/// is stored at `stroke` divided by its scale, and stored dashes stop at [`MAX_DASH_LENGTH`].
fn dash_clamps(stroke: &Stroke, m: &Affine) -> bool {
    let k = m.mean_scale();
    if !(k.is_finite() && k > 0.0) {
        return false;
    }
    let longest = MAX_DASH_LENGTH * k;
    match stroke.style.dash.as_ref() {
        Some(Dash::Dashed { lengths, .. }) => lengths.iter().any(|&x| x > longest),
        Some(Dash::Dotted { spacing }) => *spacing > longest,
        None => false,
    }
}

/// Refuses to give `stroke` to a shape under transform `m` when [`dash_clamps`] would shorten its dashes.
fn ensure_dash_fits(m: &Affine, stroke: &Stroke) -> Result<()> {
    if dash_clamps(stroke, m) {
        return Err(EngineError::State("that dash is too long for a shape this small here; use a shorter dash or a larger shape".into()));
    }
    Ok(())
}

/// Strokes the fill `fill` itself, for a fill that gets no outline lines of its own.
fn stroke_fill(s: &mut Session, fill: &Element, stroke: &Stroke) -> Result<Value> {
    ensure_dash_fits(&fill.transform, stroke)?;
    element_shape_mut(s, fill.id)?.stroke = Some(local_stroke(stroke, &fill.transform));
    Ok(json!({"element": fill.id.0}))
}

/// Restyles the raw lines running along raw fill `id`'s outline (outer and holes), and adds any
/// uncovered stretch of the outline as raw line work merged into the drawing (#1041).
///
/// Scope (#1042): a raw line counts as running along the outline when any of its stretch lies on
/// the outline (see [`shared_stretch`]). Each such line is one element, so it is restyled whole,
/// including any tail that runs past the contour. Such a tail is restyled too; a line that only
/// touches the outline at a point is not restyled. A line shared by two shapes restyles for both.
/// Refusals (the budgets, the dash check and the stacking check) happen before anything changes.
fn ink_raw_fill(s: &mut Session, id: ElementId, stroke: Stroke) -> Result<Value> {
    ink_raw_fill_within(s, id, stroke, INK_PAIR_BUDGET, INK_PAIR_BUDGET, INK_SCAN_BUDGET)
}

/// [`ink_raw_fill`] with at most `budget` segment-pair tests finding the outline's gaps, at most
/// `scan` units of lookup over the drawing finding the fill, its outline lines and the elements
/// to restyle, and at most `preflight` units of work checking the merge before anything changes.
/// Past any of them it refuses, before anything changes.
pub(crate) fn ink_raw_fill_within(s: &mut Session, id: ElementId, stroke: Stroke, budget: usize, preflight: usize, scan: usize) -> Result<Value> {
    let existing = s.editable_keyframe()?.elements.clone();
    // Every lookup over the drawing is charged here, before anything changes: the search for the
    // fill (and the restyle that follows), each candidate line's path, and the fill's segments.
    let mut look = Work::new(scan);
    look.spend(existing.len())?;
    let Some(fill_el) = existing.iter().find(|e| e.id == id) else {
        return Err(EngineError::State("that shape is not on the active layer at this frame".into()));
    };
    let Some(fill_sh) = mergeable(fill_el) else {
        return stroke_fill(s, fill_el, &stroke);
    };
    look.spend(fill_sh.path.cmds.len().max(1))?;
    let fill_path = fill_sh.path.transformed(&fill_el.transform);
    let fill_segs: Vec<Seg> = rawgeom::subpaths(&fill_path).into_iter().flat_map(|sub| sub.segs).collect();
    if fill_segs.is_empty() {
        return stroke_fill(s, fill_el, &stroke);
    }
    look.spend(fill_segs.len())?;
    let fill_bounds = fill_path.bounds().inflate(INK_TOL);
    let fill_boxes: Vec<Rect> = fill_segs.iter().map(|seg| cubic_bounds(&seg.c).inflate(INK_TOL)).collect();
    let mut covered: Vec<Vec<(f32, f32)>> = vec![Vec::new(); fill_segs.len()];
    // The outline lines in drawing order, each with its transform, so nothing searches for them again.
    let mut outline_lines: Vec<(ElementId, Affine)> = Vec::new();
    // Segment pairs tested so far: the work finding the outline's gaps may take.
    let mut tests = 0usize;
    for e in &existing {
        let Some(osh) = mergeable(e).filter(|x| x.fill.is_none() && x.stroke.is_some()) else { continue };
        look.spend(osh.path.cmds.len().max(1))?;
        if osh.path.bounds().transformed(&e.transform).inflate(INK_TOL).intersect(&fill_bounds).is_empty() {
            continue;
        }
        let line_path = osh.path.transformed(&e.transform);
        let mut hit = false;
        for lsub in rawgeom::subpaths(&line_path) {
            for lseg in &lsub.segs {
                let lbox = cubic_bounds(&lseg.c).inflate(INK_TOL);
                for ((fseg, fbox), spans) in fill_segs.iter().zip(&fill_boxes).zip(&mut covered) {
                    tests += 1;
                    if tests > budget {
                        return Err(EngineError::State("that outline is too big to ink at once; ink a part of it".into()));
                    }
                    if lbox.intersect(fbox).is_empty() {
                        continue;
                    }
                    if let Some(span) = shared_stretch(&lseg.c, &fseg.c, INK_TOL) {
                        spans.push(span);
                        hit = true;
                    }
                }
            }
        }
        if hit {
            outline_lines.push((e.id, e.transform));
        }
    }
    for (_, m) in &outline_lines {
        ensure_dash_fits(m, &stroke)?;
    }
    let outline_ids: Vec<ElementId> = outline_lines.iter().map(|(eid, _)| *eid).collect();
    let line_set: std::collections::HashSet<ElementId> = outline_ids.iter().copied().collect();
    let mut runs: Vec<Stretch> = Vec::new();
    for (fseg, mut spans) in fill_segs.iter().zip(covered) {
        look.spend(1 + spans.len())?;
        if spans.is_empty() {
            if span_len(&fseg.c, 0.0, 1.0) > 1e-4 {
                push_stretch(&mut runs, fseg);
            }
            continue;
        }
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut cursor = 0.0f32;
        for (u0, u1) in spans {
            if u0 > cursor && span_len(&fseg.c, cursor, u0) > INK_TOL {
                push_stretch(&mut runs, &Seg { c: rawgeom::sub(&fseg.c, cursor, u0), line: fseg.line });
            }
            cursor = cursor.max(u1);
        }
        if cursor < 1.0 && span_len(&fseg.c, cursor, 1.0) > INK_TOL {
            push_stretch(&mut runs, &Seg { c: rawgeom::sub(&fseg.c, cursor, 1.0), line: fseg.line });
        }
    }
    if runs.is_empty() {
        commit_outline(s, id, &line_set, &stroke)?;
        return Ok(ink_result(&outline_ids, id));
    }
    // The drawing as it will be once restyled. Nothing changes until the checks below pass.
    let mut after = existing.clone();
    for e in after.iter_mut() {
        if e.id == id || line_set.contains(&e.id) {
            restyle_outline(Arc::make_mut(e), id, &line_set, &stroke);
        }
    }
    let here = s.layer;
    // The preflight's work: the selection, the reach closure and the stacking check, metered by
    // `preflight` so a busy drawing refuses here rather than in the merge.
    let mut work = Work::new(preflight);
    work.spend(after.len())?;
    let selected: Vec<&Element> =
        after.iter().filter(|e| s.selection.contains(here, e.id) && mergeable(e).is_some_and(|sh| sh.fill.is_none())).map(|e| e.as_ref()).collect();
    let mut stretches: Vec<(Stretch, bool)> = Vec::with_capacity(runs.len());
    for st in runs {
        let joined = joins_selected(&st, &selected, &mut work)?;
        stretches.push((st, joined));
    }
    // A merged run takes the highest of its parts' selection, so the joining stretches go last.
    stretches.sort_by_key(|(_, joined)| *joined);
    let mut outline: Vec<(Element, bool)> = stretches.iter().map(|(st, joined)| (outline_element(&st.path, &stroke), *joined)).collect();
    let area = outline.iter().fold(Rect::EMPTY, |r, (e, _)| match &e.kind {
        ElementKind::Shape(sh) => r.union(&reach(sh, &e.transform)),
        _ => r,
    });
    let touching = touching_in(&after, area, &mut work)?;
    if reorders(&after, &touching, &mut work)? {
        return Err(EngineError::State(
            "that outline runs under a drawing object here; ink it after moving the object, so the drawing keeps its stacking".into(),
        ));
    }
    // The lookups after the change (the gone and changed sets, the parts, the new ids) are charged
    // here, before it: one unit per touched shape and per outline line. The merge's pieces are
    // bounded by the merge's own limit, which declines before anything changes.
    work.spend(touching.len() + outline_ids.len() + outline.len())?;
    commit_outline(s, id, &line_set, &stroke)?;
    for (el, _) in outline.iter_mut() {
        el.id = ElementId(s.doc.alloc_id());
    }
    let new_part = touching.len();
    let mut parts: Vec<Part> =
        touching.iter().filter_map(|&i| after.get(i)).map(|e| Part::Shape(e.as_ref(), s.selection.contains(here, e.id))).collect();
    parts.extend(outline.iter().map(|(e, joined)| Part::Shape(e, *joined)));
    // Run-aware, as the other partial merges: pieces keep the stacking run
    // they came from, so unrelated artwork between touched shapes stays put.
    let Some(rm) = merge::remerge_for_replace(s, &after, &touching, &parts, None, None) else {
        // Merge declined (too many segments): only stroke the fill itself when it has no lines.
        if outline_ids.is_empty() {
            return stroke_fill(s, fill_el, &stroke);
        }
        return Ok(ink_result(&outline_ids, id));
    };
    let gone: std::collections::HashSet<ElementId> = touching.iter().filter_map(|&i| after.get(i)).map(|e| e.id).collect();
    let mut changed: Vec<ElementId> = outline_ids.iter().copied().filter(|eid| !gone.contains(eid)).collect();
    let mut changed_set: std::collections::HashSet<ElementId> = changed.iter().copied().collect();
    for &(piece, part) in &rm.from {
        let from_outline = part >= new_part || touching.get(part).and_then(|&i| after.get(i)).is_some_and(|e| line_set.contains(&e.id));
        if from_outline && changed_set.insert(piece) {
            changed.push(piece);
        }
    }
    merge::replace(s, &touching, rm.piece_runs, rm.out, None)?;
    s.selection.retain(|l, eid| l != here || !gone.contains(&eid));
    s.selection.extend_on(here, rm.picked);
    Ok(ink_result(&changed, id))
}

/// The kind of a paint, as commands report it.
fn paint_kind(p: &Paint) -> &'static str {
    match p {
        Paint::Solid(_) => "solid",
        Paint::Linear { .. } => "linear",
        Paint::Radial { .. } => "radial",
        Paint::Bitmap { .. } => "bitmap",
    }
}

/// What the Eyedropper found: a fill's paint (stage space), or a line's stroke and the scale it
/// is drawn at.
enum Picked {
    Fill(Paint),
    Line(Stroke, f32),
}

/// `paint.pick`: the Eyedropper. The topmost thing drawn under the point on any visible layer
/// (locked ones too: picking reads, it doesn't change them): on a line, its stroke; in a fill,
/// its paint.
fn pick_style(s: &mut Session, p: &Value) -> Result<Value> {
    let at = Vec2::new(f32_req(p, "x")?, f32_req(p, "y")?);
    let other = opt_bool(p, "other")?.unwrap_or(false);
    let slop = opt_f32(p, "slop")?.unwrap_or(2.0).clamp(0.0, 100.0);
    let dl = s.display_list();
    let hit = dl.items.iter().rev().find_map(|it| {
        // Mask artwork isn't drawn, and masked-away parts can't be picked.
        if it.masks.is_some() || it.clip.is_some_and(|c| !dl.clip_contains(c, at)) {
            return None;
        }
        let hw = it.stroke.as_ref().map_or(0.0, |st| st.reach() * it.transform.mean_scale());
        if !it.path.bounds().transformed(&it.transform).inflate(hw + slop).contains(at) {
            return None;
        }
        if let Some(st) = &it.stroke
            && it.path.distance_to_edge(at, &it.transform) <= hw + slop
        {
            return Some(Picked::Line(st.clone(), it.transform.mean_scale()));
        }
        match &it.fill {
            Some(f) if it.path.contains(at, &it.transform, it.fill_rule) => Some(Picked::Fill(f.transformed(&it.transform))),
            _ => None,
        }
    });
    let st = &mut s.style;
    match hit {
        Some(Picked::Fill(paint)) => {
            let color = paint.primary_color();
            if other {
                st.stroke = color;
                st.use_stroke = true;
                return Ok(json!({"picked": "fill", "into": "stroke", "paint": paint_kind(&paint), "color": hex_alpha(color)}));
            }
            st.fill = color;
            st.fill_paint = (!matches!(paint, Paint::Solid(_))).then(|| paint.clone());
            // As in Animate, a picked gradient or bitmap is locked where it was on the stage.
            if st.fill_paint.is_some() {
                st.lock_fill = true;
            }
            st.use_fill = true;
            Ok(json!({"picked": "fill", "into": "fill", "paint": paint_kind(&paint), "color": hex_alpha(color)}))
        }
        Some(Picked::Line(stroke, scale)) => {
            if other {
                st.set_fill_color(stroke.color);
                st.use_fill = true;
                return Ok(json!({"picked": "line", "into": "fill", "paint": "solid", "color": hex_alpha(stroke.color)}));
            }
            st.stroke = stroke.color;
            st.stroke_width = (stroke.width * scale).clamp(0.1, 1000.0);
            st.use_stroke = true;
            // Caps, joins and dashes as drawn (dashes scale with the shape, like the width).
            st.line = stroke.style.scaled(scale).sanitized();
            let preset = anicraft_doc::ProfilePreset::ALL.into_iter().find(|pr| pr.profile() == stroke.profile);
            let profile = match preset {
                Some(pr) => {
                    st.set_profile(pr);
                    pr.key()
                }
                None => {
                    st.custom_profile = stroke.profile.clone();
                    "custom"
                }
            };
            Ok(json!({"picked": "line", "into": "stroke", "color": hex_alpha(stroke.color), "width": st.stroke_width, "profile": profile, "cap": st.line.cap.key(), "join": st.line.join.key(), "style": st.line.dash_kind().key()}))
        }
        None => Err(EngineError::State("click a fill or a line to pick its colour".into())),
    }
}

/// `paint.apply_style`: what the Eyedropper does with a selection (Animate applies the picked
/// style to it).
fn apply_style(s: &mut Session, p: &Value) -> Result<Value> {
    let fill = opt_bool(p, "fill")?.unwrap_or(true);
    let stroke = opt_bool(p, "stroke")?.unwrap_or(true);
    if !fill && !stroke {
        return Err(EngineError::Param("apply the fill, the stroke or both".into()));
    }
    let style = s.style.clone();
    let line = style.new_stroke(style.stroke, style.stroke_width);
    let mut changed = 0;
    for e in s.selected_elements_mut()? {
        let to_local = e.transform.inverse();
        let ElementKind::Shape(sh) = &mut e.kind else { continue };
        let mut hit = false;
        if fill
            && sh.fill.is_some()
            && let Some(m) = to_local
        {
            sh.fill = Some(style.fill_paint_for(&m, &sh.path.bounds()));
            hit = true;
        }
        // Raw fills stay fill-only: the lines round them are shapes of their own (ADR 0031).
        if stroke && (sh.stroke.is_some() || !sh.merge) {
            sh.stroke = Some(line.clone());
            hit = true;
        }
        changed += usize::from(hit);
    }
    if changed == 0 {
        return Err(EngineError::State("none of the selected items is a shape that takes this style".into()));
    }
    Ok(json!({"changed": changed}))
}

// ----- the fill swatch, Lock Fill and the Gradient Transform tool (ADR 0074) ---------------

/// Animate's default gradient: white to black.
fn default_stops() -> Vec<GradientStop> {
    vec![GradientStop { offset: 0.0, color: Rgba::WHITE }, GradientStop { offset: 1.0, color: Rgba::BLACK }]
}

/// The `stops` param: 2 to 15 stops, each `{offset, color}`, put in order of offset.
pub(crate) fn opt_stops(p: &Value) -> Result<Option<Vec<GradientStop>>> {
    let bad = || EngineError::Param(format!("param 'stops' must be a list of 2 to {MAX_GRADIENT_STOPS} stops like {{\"offset\": 0.5, \"color\": \"#ff8800\"}}"));
    let list = match p.get("stops") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Array(a)) if (2..=MAX_GRADIENT_STOPS).contains(&a.len()) => a,
        Some(_) => return Err(bad()),
    };
    let mut stops = Vec::with_capacity(list.len());
    for v in list {
        let offset = opt_f32(v, "offset").map_err(|_| bad())?.ok_or_else(bad)?;
        if !(0.0..=1.0).contains(&offset) {
            return Err(EngineError::Param("a stop's 'offset' must be between 0 and 1".into()));
        }
        let color = opt_color(v, "color").map_err(|_| bad())?.ok_or_else(bad)?;
        stops.push(GradientStop { offset, color });
    }
    stops.sort_by(|a, b| a.offset.total_cmp(&b.offset));
    Ok(Some(stops))
}

/// The kinds of fill `paint.set_fill` makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FillKind {
    Solid,
    Linear,
    Radial,
    Bitmap,
}

fn fill_kind(p: &Paint) -> FillKind {
    match p {
        Paint::Solid(_) => FillKind::Solid,
        Paint::Linear { .. } => FillKind::Linear,
        Paint::Radial { .. } => FillKind::Radial,
        Paint::Bitmap { .. } => FillKind::Bitmap,
    }
}

/// What `paint.set_fill` asks for: a kind of fill (`None`: the kind each fill has) and the
/// parts given.
struct FillSpec {
    kind: Option<FillKind>,
    color: Option<Rgba>,
    stops: Option<Vec<GradientStop>>,
    spread: Option<Spread>,
    linear_rgb: Option<bool>,
    focal: Option<f32>,
    bitmap: Option<BitmapId>,
}

impl FillSpec {
    /// `base` with these changes. A fill of the same kind keeps its geometry; another kind
    /// comes out on the unit box (to be placed); a gradient keeps the colours and options of
    /// the gradient it replaces, else starts white to black. `None`: a bitmap fill with no
    /// bitmap given or held.
    fn apply(&self, base: &Paint) -> Option<Paint> {
        let kind = self.kind.unwrap_or_else(|| fill_kind(base));
        let mut p = match kind {
            FillKind::Solid => return Some(Paint::Solid(self.color.unwrap_or_else(|| base.primary_color()))),
            k if k == fill_kind(base) => base.clone(),
            FillKind::Linear | FillKind::Radial => {
                let stops = base.stops().map_or_else(default_stops, <[GradientStop]>::to_vec);
                let mut q = if kind == FillKind::Linear { Paint::linear(Vec2::new(-1.0, 0.0), Vec2::new(1.0, 0.0), stops) } else { Paint::radial(Vec2::ZERO, 1.0, stops) };
                if let (Paint::Linear { spread: a, linear_rgb: b, .. } | Paint::Radial { spread: a, linear_rgb: b, .. }, Paint::Linear { spread, linear_rgb, .. } | Paint::Radial { spread, linear_rgb, .. }) = (&mut q, base) {
                    *a = *spread;
                    *b = *linear_rgb;
                }
                q
            }
            FillKind::Bitmap => Paint::Bitmap { bitmap: self.bitmap?, repeat: true, matrix: Affine::IDENTITY },
        };
        match &mut p {
            Paint::Linear { stops, spread, linear_rgb, .. } => self.set_common(stops, spread, linear_rgb),
            Paint::Radial { stops, spread, linear_rgb, focal, .. } => {
                self.set_common(stops, spread, linear_rgb);
                if let Some(f) = self.focal {
                    *focal = f;
                }
            }
            Paint::Bitmap { bitmap, .. } => {
                if let Some(b) = self.bitmap {
                    *bitmap = b;
                }
            }
            Paint::Solid(_) => {}
        }
        Some(p)
    }

    fn set_common(&self, stops: &mut Vec<GradientStop>, spread: &mut Spread, linear_rgb: &mut bool) {
        if let Some(st) = &self.stops {
            stops.clone_from(st);
        }
        if let Some(sp) = self.spread {
            *spread = sp;
        }
        if let Some(l) = self.linear_rgb {
            *linear_rgb = l;
        }
    }
}

/// `#rrggbb`, or `#rrggbbaa` when not opaque.
fn hex_alpha(c: Rgba) -> String {
    c.to_hex_alpha()
}

/// A fill as `paint.set_fill` reports it (in its own params' terms).
pub fn fill_json(p: &Paint) -> Value {
    let stops = |st: &[GradientStop]| -> Vec<Value> { st.iter().map(|s| json!({"offset": s.offset, "color": hex_alpha(s.color)})).collect() };
    match p {
        Paint::Solid(c) => json!({"type": "solid", "color": hex_alpha(*c)}),
        Paint::Linear { stops: st, spread, linear_rgb, .. } => json!({"type": "linear", "stops": stops(st), "spread": spread.key(), "linear_rgb": linear_rgb}),
        Paint::Radial { stops: st, spread, linear_rgb, focal, .. } => json!({"type": "radial", "stops": stops(st), "spread": spread.key(), "linear_rgb": linear_rgb, "focal": focal}),
        Paint::Bitmap { bitmap, repeat, .. } => json!({"type": "bitmap", "bitmap": bitmap.0, "repeat": repeat}),
    }
}

pub(crate) fn opt_focal(p: &Value) -> Result<Option<f32>> {
    let f = opt_f32(p, "focal")?;
    if f.is_some_and(|f| !(-MAX_FOCAL..=MAX_FOCAL).contains(&f)) {
        return Err(EngineError::Param(format!("param 'focal' must be between -{MAX_FOCAL} and {MAX_FOCAL}")));
    }
    Ok(f)
}

/// `paint.set_fill`: the Colour panel's fill (type, stops, overflow, linear RGB, bitmap).
pub(crate) fn set_fill(s: &mut Session, p: &Value) -> Result<Value> {
    let swatch = s.style.fill_paint();
    // With no type, a colour asks for a solid fill; anything else changes each fill as the
    // kind it is (#626: the swatch's kind used to be forced on the selection, so a stop added to
    // a selected gradient turned it into the swatch's solid colour).
    let kind = match opt_str(p, "type")? {
        None => p.get("color").is_some_and(|c| !c.is_null()).then_some(FillKind::Solid),
        Some("solid") => Some(FillKind::Solid),
        Some("linear") => Some(FillKind::Linear),
        Some("radial") => Some(FillKind::Radial),
        Some("bitmap") => Some(FillKind::Bitmap),
        Some(other) => return Err(EngineError::Param(format!("unknown fill type '{other}' (solid, linear, radial or bitmap)"))),
    };
    let spread = match opt_str(p, "spread")? {
        None => None,
        Some(k) => Some(Spread::from_key(k).ok_or_else(|| EngineError::Param(format!("unknown spread '{k}' (extend, reflect or repeat)")))?),
    };
    let bitmap = match opt_u64(p, "bitmap")? {
        None => None,
        Some(id) => Some(s.doc.bitmap(BitmapId(id)).ok_or_else(|| EngineError::Param(format!("there is no bitmap {id} in the Library")))?.id),
    };
    let spec = FillSpec { kind, color: opt_color(p, "color")?, stops: opt_stops(p)?, spread, linear_rgb: opt_bool(p, "linear_rgb")?, focal: opt_focal(p)?, bitmap };
    let new = spec.apply(&swatch).ok_or_else(|| EngineError::Param("a bitmap fill needs 'bitmap' (a Library bitmap's id)".into()))?;
    // The swatch keeps where its fill lies; a new kind lies across the stage.
    let stage = Rect::new(0.0, 0.0, s.doc.stage.width as f32, s.doc.stage.height as f32);
    let placed = if fill_kind(&swatch) == fill_kind(&new) { new } else { new.fitted(&stage) };
    match &placed {
        Paint::Solid(c) => s.style.set_fill_color(*c),
        other => {
            s.style.fill = other.primary_color();
            s.style.fill_paint = Some(other.clone());
        }
    }
    s.style.use_fill = true;
    let changed = if opt_bool(p, "selection")?.unwrap_or(true) && !s.selection.is_empty() {
        // Counts from several layers are added up.
        s.each_layer(false, |s| set_selected_fills(s, &spec))?.get("changed").and_then(Value::as_u64).unwrap_or(0)
    } else {
        0
    };
    Ok(json!({"fill": fill_json(&placed), "changed": changed}))
}

/// The selected shapes with a fill on the active layer get `spec`: the same kind of fill keeps
/// where it lies, another kind is fitted to the shape.
fn set_selected_fills(s: &mut Session, spec: &FillSpec) -> Result<Value> {
    let sel: std::collections::HashSet<ElementId> = s.selection.on(s.layer).into_iter().collect();
    if sel.is_empty() {
        return Ok(json!({"changed": 0}));
    }
    let mut changed = 0u64;
    let mut merged = Vec::new();
    for e in s.editable_keyframe()?.elements_mut_where(|id| sel.contains(&id)) {
        let id = e.id;
        let ElementKind::Shape(sh) = &mut e.kind else { continue };
        let Some(old) = &sh.fill else { continue };
        let Some(mut new) = spec.apply(old) else { continue };
        if fill_kind(old) != fill_kind(&new) {
            new = new.fitted(&sh.path.bounds());
        }
        if sh.fill.as_ref() != Some(&new) {
            sh.fill = Some(new);
            changed += 1;
            if sh.merge {
                merged.push(id);
            }
        }
    }
    // A raw fill joins the fills of its new paint it touches (as the Paint Bucket's recolour).
    if !merged.is_empty() {
        crate::cmds_raw::remerge_in_place(s, &merged)?;
    }
    Ok(json!({"changed": changed}))
}

/// The size of the image a bitmap fill shows (`None`: not a bitmap, or missing).
pub fn image_size(doc: &anicraft_doc::Document, p: &Paint) -> Option<(f32, f32)> {
    match p {
        Paint::Bitmap { bitmap, .. } => doc.bitmap(*bitmap).map(|b| (b.width as f32, b.height as f32)),
        _ => None,
    }
}

/// Where element `e`'s gradient or bitmap fill lies: its frame (see [`Paint::frame`]) in the
/// space being edited. `None` for anything else.
pub fn fill_frame(doc: &anicraft_doc::Document, e: &Element) -> Option<Affine> {
    let ElementKind::Shape(sh) = &e.kind else { return None };
    let f = sh.fill.as_ref()?;
    Some(e.transform.mul(&f.frame(image_size(doc, f))?))
}

fn opt_vec2(p: &Value, key: &str) -> Result<Option<Vec2>> {
    let bad = || EngineError::Param(format!("param '{key}' must be [x, y] (finite numbers)"));
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(a)) if a.len() == 2 => {
            let v = |i: usize| a.get(i).and_then(Value::as_f64).filter(|x| x.is_finite() && x.abs() <= f64::from(crate::cmds_draw::MAX_EXTENT)).map(|x| x as f32);
            match (v(0), v(1)) {
                (Some(x), Some(y)) => Ok(Some(Vec2::new(x, y))),
                _ => Err(bad()),
            }
        }
        Some(_) => Err(bad()),
    }
}

/// The frame `paint.transform_fill`'s params ask for, from the current one `cur`.
fn new_frame(cur: &Affine, p: &Value) -> Result<Affine> {
    if let Some(v) = p.get("frame").filter(|v| !v.is_null()) {
        let a = v.as_array().filter(|a| a.len() == 6).ok_or_else(|| EngineError::Param("param 'frame' must be [a, b, c, d, e, f]".into()))?;
        let mut m = [0.0f32; 6];
        for (slot, x) in m.iter_mut().zip(a) {
            *slot = x.as_f64().filter(|x| x.is_finite() && x.abs() <= 1e7).ok_or_else(|| EngineError::Param("param 'frame' must hold six finite numbers".into()))? as f32;
        }
        return Ok(Affine { m });
    }
    let scale = |k: &str| -> Result<f32> {
        match opt_f32(p, k)? {
            None => Ok(1.0),
            Some(v) if (1e-4..=1e4).contains(&v.abs()) => Ok(v),
            Some(_) => Err(EngineError::Param(format!("param '{k}' must be a scale between 0.0001 and 10000 (negative flips)"))),
        }
    };
    let both = scale("scale")?;
    let (sx, sy) = (scale("scale_x")? * both, scale("scale_y")? * both);
    let skew = |k: &str| -> Result<f32> {
        match opt_f32(p, k)? {
            None => Ok(0.0),
            Some(d) if d.abs() <= 85.0 => Ok(d.to_radians().tan()),
            Some(_) => Err(EngineError::Param(format!("param '{k}' must be between -85 and 85 degrees"))),
        }
    };
    let own = Affine::scale(sx, sy).mul(&Affine { m: [1.0, skew("skew_y")?, skew("skew_x")?, 1.0, 0.0, 0.0] });
    let mut f = cur.mul(&own);
    if let Some(deg) = opt_f32(p, "rotate")? {
        let c = f.apply(Vec2::ZERO);
        f = Affine::translate(c.x, c.y).mul(&Affine::rotate(deg.to_radians())).mul(&Affine::translate(-c.x, -c.y)).mul(&f);
    }
    if let Some(d) = opt_vec2(p, "move")? {
        f = Affine::translate(d.x, d.y).mul(&f);
    }
    if let Some(at) = opt_vec2(p, "center")? {
        let c = f.apply(Vec2::ZERO);
        f = Affine::translate(at.x - c.x, at.y - c.y).mul(&f);
    }
    Ok(f)
}

/// `paint.transform_fill`: the Gradient Transform tool's edit.
fn transform_fill(s: &mut Session, p: &Value) -> Result<Value> {
    let focal = opt_focal(p)?;
    let only = opt_u64(p, "element")?.map(ElementId);
    let targets: std::collections::HashSet<ElementId> = match only {
        Some(id) => [id].into(),
        None => s.selection.on(s.layer).into_iter().collect(),
    };
    if targets.is_empty() {
        return Err(EngineError::State("select a shape with a gradient or bitmap fill".into()));
    }
    let doc = s.doc.clone();
    let mut frames = Vec::new();
    for e in s.editable_keyframe()?.elements_mut_where(|id| targets.contains(&id)) {
        let (Some(cur), Some(to_local)) = (fill_frame(&doc, e), e.transform.inverse()) else { continue };
        let f = new_frame(&cur, p)?;
        if !f.is_finite() || f.determinant().abs() < 1e-6 {
            return Err(EngineError::Param("that would flatten the fill to nothing".into()));
        }
        let ElementKind::Shape(sh) = &mut e.kind else { continue };
        let Some(fill) = &sh.fill else { continue };
        let mut new = fill.with_frame(&to_local.mul(&f), image_size(&doc, fill));
        if let (Paint::Radial { focal: slot, .. }, Some(v)) = (&mut new, focal) {
            *slot = v;
        }
        frames.push(json!(f.m));
        // Only where the fill lies changes, so a raw fill stays the shape it is (no re-merge:
        // its id holds through a drag, and a moved gradient matches no neighbour's anyway).
        sh.fill = Some(new);
    }
    if frames.is_empty() {
        return Err(EngineError::State(match only {
            Some(_) => "that shape has no gradient or bitmap fill on the active layer at this frame".into(),
            None => "none of the selected shapes has a gradient or bitmap fill".into(),
        }));
    }
    Ok(json!({"changed": frames.len(), "frames": frames}))
}

/// `paint.lock_fill`.
fn lock_fill(s: &mut Session, p: &Value) -> Result<Value> {
    let on = opt_bool(p, "on")?.unwrap_or(!s.style.lock_fill);
    s.style.lock_fill = on;
    Ok(json!({"on": on}))
}

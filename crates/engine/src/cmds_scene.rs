//! Scene commands: a movie is a list of scenes that play in order, each with its own main
//! timeline. The session edits one scene at a time (`Session::scene`).

use crate::params::*;
use crate::{CommandSpec, EngineError, Result, Session};
use anicraft_doc::{Layer, LayerId, MAX_SCENES, Scene};
use serde_json::{Value, json};
use std::sync::Arc;

pub fn specs() -> Vec<CommandSpec> {
    let c = |id, label, menu, shortcut, params, mutates, run| CommandSpec { id, label, menu, shortcut, params, mutates, run };
    vec![
        c("scene.new", "New Scene", "Insert", None, "{name?}", true, new_scene as crate::RunFn),
        c("scene.duplicate", "Duplicate Scene", "Modify/Scene", None, "{scene?}", true, duplicate_scene),
        c("scene.rename", "Rename Scene", "Modify/Scene", None, "{name, scene?}", true, rename_scene),
        c("scene.delete", "Delete Scene", "Modify/Scene", None, "{scene?}", true, delete_scene),
        c("scene.move_up", "Move Scene Earlier", "Modify/Scene", None, "{scene?}", true, |s, p| move_scene(s, p, -1)),
        c("scene.move_down", "Move Scene Later", "Modify/Scene", None, "{scene?}", true, |s, p| move_scene(s, p, 1)),
        c("scene.select", "Go to Scene", "", None, "{scene: index}", false, select_scene),
        c("scene.prev", "Previous Scene", "Control", Some("Shift+PageUp"), "{}", false, |s, _| step_scene(s, -1)),
        c("scene.next", "Next Scene", "Control", Some("Shift+PageDown"), "{}", false, |s, _| step_scene(s, 1)),
    ]
}

/// The scene a command targets: `scene` (an index), else the one being edited.
pub(crate) fn target_scene(s: &Session, p: &Value) -> Result<usize> {
    match opt_u64(p, "scene")? {
        None => Ok(s.scene),
        Some(i) => usize::try_from(i)
            .ok()
            .filter(|i| *i < s.doc.scenes.len())
            .ok_or_else(|| EngineError::Param(format!("there is no scene {} (the movie has {})", u128::from(i) + 1, s.doc.scenes.len()))),
    }
}

/// Opens scene `i` at its first frame, on its top layer.
pub(crate) fn open_scene(s: &mut Session, i: usize) {
    // A scene is edited from its own timeline: open symbols close first (ADR 0045).
    s.exit_all();
    s.scene = i.min(s.doc.scenes.len().saturating_sub(1));
    s.frame = 0;
    s.layer = s.timeline().layers.first().map_or(LayerId(0), |l| l.id);
    s.selection.clear();
}

fn scene_json(s: &Session) -> Value {
    let name = s.doc.scenes.get(s.scene).map_or("", |sc| sc.name.as_str());
    json!({"scene": s.scene, "name": name, "scenes": s.doc.scenes.len(), "frames": s.frame_count()})
}

fn unused_name(s: &Session, base: &str) -> String {
    let taken = |n: &str| s.doc.scenes.iter().any(|sc| sc.name == n);
    if !taken(base) {
        return base.to_string();
    }
    (2..).map(|k| format!("{base} {k}")).find(|n| !taken(n)).unwrap_or_else(|| base.to_string())
}

fn check_room(s: &Session) -> Result<()> {
    if s.doc.scenes.len() >= MAX_SCENES {
        return Err(EngineError::State(format!("a movie can have at most {MAX_SCENES} scenes")));
    }
    Ok(())
}

/// Insert › Scene: an empty scene after the current one, opened.
fn new_scene(s: &mut Session, p: &Value) -> Result<Value> {
    check_room(s)?;
    let name = match opt_str(p, "name")? {
        Some(n) if !n.trim().is_empty() => n.chars().take(256).collect(),
        _ => (1..).map(|k| format!("Scene {k}")).find(|n| !s.doc.scenes.iter().any(|sc| &sc.name == n)).unwrap_or_else(|| "Scene".into()),
    };
    let mut scene = Scene::new(name);
    let id = LayerId(s.doc.alloc_id());
    scene.timeline.layers.push(Arc::new(Layer::new(id, "Layer 1")));
    let at = (s.scene + 1).min(s.doc.scenes.len());
    s.doc.scenes.insert(at, Arc::new(scene));
    open_scene(s, at);
    Ok(scene_json(s))
}

fn duplicate_scene(s: &mut Session, p: &Value) -> Result<Value> {
    check_room(s)?;
    let i = target_scene(s, p)?;
    let Some(src) = s.doc.scenes.get(i).cloned() else { return Err(EngineError::State("no such scene".into())) };
    // New layer and element ids; bone ends, layer parenting and motion targets follow them.
    let timeline = anicraft_doc::library::fresh_ids(&src.timeline, &mut || s.doc.alloc_id());
    let name = unused_name(s, &format!("{} copy", src.name));
    s.doc.scenes.insert(i + 1, Arc::new(Scene { name, timeline, guides: src.guides.clone() }));
    open_scene(s, i + 1);
    Ok(scene_json(s))
}

fn rename_scene(s: &mut Session, p: &Value) -> Result<Value> {
    let name: String = str_req(p, "name")?.chars().take(256).collect();
    if name.trim().is_empty() {
        return Err(EngineError::Param("a scene name must not be empty".into()));
    }
    let i = target_scene(s, p)?;
    if let Some(sc) = s.doc.scenes.get_mut(i) {
        Arc::make_mut(sc).name = name.clone();
    }
    Ok(json!({"scene": i, "name": name}))
}

fn delete_scene(s: &mut Session, p: &Value) -> Result<Value> {
    if s.doc.scenes.len() <= 1 {
        return Err(EngineError::State("a movie needs at least one scene".into()));
    }
    let i = target_scene(s, p)?;
    s.doc.scenes.remove(i);
    if i < s.scene {
        // The same scene is still open at its new index.
        s.scene -= 1;
    } else if i == s.scene {
        open_scene(s, i.min(s.doc.scenes.len() - 1));
    }
    Ok(scene_json(s))
}

fn move_scene(s: &mut Session, p: &Value, d: i64) -> Result<Value> {
    let i = target_scene(s, p)?;
    let j = i as i64 + d;
    if j < 0 || j as usize >= s.doc.scenes.len() {
        return Ok(json!({"scene": i}));
    }
    let j = j as usize;
    s.doc.scenes.swap(i, j);
    // The scene being edited stays the one being edited.
    if s.scene == i {
        s.scene = j;
    } else if s.scene == j {
        s.scene = i;
    }
    Ok(json!({"scene": j}))
}

fn select_scene(s: &mut Session, p: &Value) -> Result<Value> {
    if p.get("scene").is_none() {
        return Err(EngineError::Param("pass {\"scene\": index}".into()));
    }
    let i = target_scene(s, p)?;
    if i != s.scene {
        open_scene(s, i);
    }
    Ok(scene_json(s))
}

fn step_scene(s: &mut Session, d: i64) -> Result<Value> {
    let n = s.doc.scenes.len() as i64;
    let i = (s.scene as i64 + d).clamp(0, n - 1) as usize;
    if i != s.scene {
        open_scene(s, i);
    }
    Ok(scene_json(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deleting_an_earlier_scene_preserves_the_active_edit() {
        let mut s = Session::default();
        s.execute("scene.new", &json!({"name": "Current"})).unwrap();
        s.execute("draw.rect", &json!({"x": 10, "y": 10, "w": 20, "h": 20, "fill": "#0000ff", "stroke": null, "object": true})).unwrap();
        s.execute("modify.convert_to_symbol", &json!({"name": "Box"})).unwrap();
        s.execute("symbol.edit", &json!({})).unwrap();
        let symbol = s.editing_symbol().unwrap();
        let layer = s.layer;
        s.execute("timeline.insert_frame", &json!({"count": 2, "advance": true})).unwrap();
        s.execute("layer.new", &json!({})).unwrap();
        s.execute("layer.select", &json!({"layer": layer.0, "select": true})).unwrap();
        let selection = s.selection.clone();
        assert!(!selection.is_empty());

        let assert_edit = |s: &Session, index, count| {
            assert_eq!((s.scene, s.doc.scenes.len()), (index, count));
            assert_eq!(s.doc.scenes[index].name, "Current");
            assert_eq!(s.editing_symbol(), Some(symbol));
            assert_eq!((s.frame, s.layer), (2, layer));
            assert_eq!(s.selection, selection);
        };
        assert_edit(&s, 1, 2);
        let steps = s.history_len();
        s.execute("scene.delete", &json!({"scene": 0})).unwrap();
        assert_eq!(s.history_len(), steps + 1);
        assert_edit(&s, 0, 1);

        s.undo().unwrap();
        assert_edit(&s, 1, 2);
        s.redo().unwrap();
        assert_edit(&s, 0, 1);
    }

    #[test]
    fn oversized_scene_indices_are_errors_without_edits() {
        let mut s = Session::default();
        s.execute("scene.new", &json!({})).unwrap();
        s.execute("draw.rect", &json!({"x": 0, "y": 0, "w": 10, "h": 10})).unwrap();
        let before = s.doc.clone();
        let info = s.info();
        let params = json!({"scene": u64::MAX});
        assert!(s.confirmation("scene.delete", &params).is_none());
        for id in ["scene.select", "scene.duplicate", "scene.rename", "scene.delete", "scene.move_up", "scene.move_down"] {
            let mut p = params.clone();
            if id == "scene.rename" {
                p["name"] = json!("Renamed");
            }
            let error = s.execute(id, &p).unwrap_err();
            assert_eq!(error.to_string(), "there is no scene 18446744073709551616 (the movie has 2)", "{id}");
            assert_eq!(s.doc, before, "{id} changed the document");
            assert_eq!(s.info(), info, "{id} changed the view, revision or history");
        }
        assert_eq!(target_scene(&s, &json!({"scene": 0})).unwrap(), 0);
        assert_eq!(target_scene(&s, &json!({})).unwrap(), s.scene);
    }
}

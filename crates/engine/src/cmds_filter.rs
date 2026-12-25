//! The filter list of movie clip and button instances and of text (ADR 0025, 0091, 0099):
//! replacing it (`element.set_filters`), reordering, switching filters on and off, removing
//! them, copying and pasting them between objects, and filter presets: the user's own and the
//! built-in ones.
//!
//! Every edit acts on each selected movie clip, button and text (graphics take no filters, as
//! in Animate) and is one undo step. A filter at an index acts where an object has one; the
//! command fails only when it acts nowhere. Copied filters and presets live in the session,
//! outside the document and its undo history.
//!
//! With `of: layer | frame` the same commands act on the filters of the layers selected in the
//! layer list, or of their keyframes at the playhead (ADR 0141), in place of the selection's.

use crate::cmds_effects::Scope;
use crate::filter_library::{FilterLibrary, MAX_FILE_BYTES, MAX_FILTERS, MAX_PRESETS, builtins};
use crate::params::*;
use crate::{CommandSpec, EngineError, Result, Session};
use anicraft_doc::{ElementKind, FilterEntry, SymbolId, SymbolKind};
use serde_json::{Value, json};

pub fn specs() -> Vec<CommandSpec> {
    let c = |id, label, params, mutates, run| CommandSpec { id, label, menu: "", shortcut: None, params, mutates, run };
    vec![
        c("filter.move", "Move Filter", "{from, to, of?: selection|layer|frame (default selection; layer: the filters of the layers selected in the layer list, frame: of their keyframes at the playhead, ADR 0141; with them layer? | layers? and frame? as layer.set_effects takes them)} moves the filter at index `from` (0 is the first, applied first) to index `to` in the lists of the selected movie clips, buttons and text; the order changes how they draw", true, (|s, p| scoped(s, p, move_filter)) as crate::RunFn),
        c("filter.enable", "Enable Filter", "{enabled: bool, index? (default: every filter), of? (as filter.move)} switches a filter on or off; a filter switched off keeps its settings and draws nothing", true, |s, p| scoped(s, p, enable)),
        c("filter.remove", "Remove Filter", "{index? (default: every filter), of? (as filter.move)} removes a filter from the selected movie clips, buttons and text", true, |s, p| scoped(s, p, remove)),
        c("filter.copy", "Copy Filters", "{index? (default: every filter), of? (as filter.move: the first such layer's, or its keyframe's)} copies the filters of the selected movie clip, button or text (one, or all), for Paste Filters", false, copy),
        c("filter.paste", "Paste Filters", "{replace? (default false: added after their own), of? (as filter.move)} pastes the copied filters onto the selected movie clips, buttons and text", true, |s, p| scoped(s, p, paste)),
        c("filter.preset_list", "Filter Presets", "{} → {presets: your filter presets, each a name and its filters; builtin: the built-in ones (ADR 0099), each with its name, filters and whether you have hidden it}", false, preset_list),
        c("filter.preset_save", "Save Filter Preset", "{name, filters? (a list as element.set_filters takes; default: the selected object's, or with of: layer | frame the layer's or its keyframe's)} saves a filter preset of your own (kept in your preferences; a name you have already is replaced, after asking; a built-in preset's name is refused)", false, preset_save),
        c("filter.preset_apply", "Apply Filter Preset", "{name: one of yours, or a built-in one (Soft Shadow, Hard Shadow, Neon Glow, Outline, Emboss, Engrave, Soft Focus, Greyscale), of? (as filter.move)} gives the selected movie clips, buttons and text the preset's filters, replacing theirs (as Animate does)", true, |s, p| scoped(s, p, preset_apply)),
        c("filter.preset_rename", "Rename Filter Preset", "{name, to} (your own presets; the built-in ones keep their names)", false, preset_rename),
        c("filter.preset_delete", "Delete Filter Preset", "{name} deletes a filter preset of yours (asks first: it can't be undone; artwork that used it keeps its filters). Built-in presets can't be deleted, only hidden (filter.preset_hide)", false, preset_delete),
        c("filter.preset_hide", "Hide Built-in Filter Preset", "{name, hidden? (default true; false shows it again)} hides a built-in filter preset from the presets menu, or shows it again (kept in your preferences; a hidden preset still applies by name)", false, preset_hide),
        c("filter.preset_export", "Export Filter Presets", "{path, names? (default: all of yours; built-in ones may be named)} writes filter presets to a small JSON file", false, preset_export),
        c("filter.preset_import", "Import Filter Presets", "{path} adds the presets in a filter preset file to yours (a name you have already gets a number)", false, preset_import),
    ]
}

/// A filter list from command params (`element.set_filters`, `filter.preset_save`): colours may
/// be "#rrggbb" or "#rrggbbaa", values are brought into range, at most [`MAX_FILTERS`].
pub(crate) fn parse_list(list: Option<&Value>) -> Result<Vec<FilterEntry>> {
    let list = list.ok_or_else(|| EngineError::Param("param 'filters' is required (a list; [] removes them)".into()))?;
    Ok(parse_entries(list, MAX_FILTERS)?.iter().map(FilterEntry::sanitized).collect())
}

/// Decode before sanitizing. Array validates ramp order first and may edit an existing stack
/// that exceeds the limit for creating one.
pub(crate) fn parse_entries(list: &Value, max: usize) -> Result<Vec<FilterEntry>> {
    let mut list = list.clone();
    fn hex_colors(v: &mut Value, keys: &[&str]) -> Result<()> {
        for k in keys {
            if v.get(*k).is_some_and(Value::is_string) {
                let c = opt_color(v, k)?.unwrap_or(anicraft_doc::Rgba::BLACK);
                v[*k] = json!({"r": c.r, "g": c.g, "b": c.b, "a": c.a});
            }
        }
        Ok(())
    }
    if list.as_array().is_some_and(|a| a.len() > max) {
        return Err(EngineError::Param(format!("at most {max} filters per instance")));
    }
    for f in list.as_array_mut().into_iter().flatten() {
        hex_colors(f, &["color", "shadow_color", "highlight_color"])?;
        if let Some(stops) = f.get_mut("stops").and_then(Value::as_array_mut) {
            if stops.len() > anicraft_doc::MAX_RAMP_STOPS {
                return Err(EngineError::Param(format!("a ramp has at most {} stops", anicraft_doc::MAX_RAMP_STOPS)));
            }
            for st in stops.iter_mut() {
                hex_colors(st, &["color"])?;
            }
        }
    }
    serde_json::from_value(list).map_err(|e| EngineError::Param(format!("'filters' must be a list of {{type: blur|drop_shadow|glow|bevel|gradient_glow|gradient_bevel|adjust_color, …values, enabled?: bool}}: {e}")))
}

/// What to select for a filter command.
const SELECT: &str = "select a movie clip or button instance, or text";

/// Runs a filter command on the selection, layer by layer (ADR 0044), or once on the layers'
/// or keyframes' own lists when `of` says so (ADR 0141).
fn scoped(s: &mut Session, p: &Value, run: fn(&mut Session, &Value) -> Result<Value>) -> Result<Value> {
    if Scope::of(p)?.is_some() { run(s, p) } else { s.each_layer(false, |s| run(s, p)) }
}

/// Runs `edit` on the filter list of each selected movie clip, button and text (ADR 0099);
/// `edit` says whether it changed that list. Fails when nothing selected takes filters, or
/// none changed (`nothing` says why).
fn edit_lists(s: &mut Session, p: &Value, nothing: &str, mut edit: impl FnMut(&mut Vec<FilterEntry>) -> bool) -> Result<usize> {
    if let Some(scope) = Scope::of(p)? {
        return crate::cmds_effects::edit_filters(s, p, scope, nothing, edit);
    }
    let kinds: std::collections::HashMap<SymbolId, SymbolKind> = s.doc.library.iter().map(|x| (x.id, x.kind)).collect();
    let (mut set, mut clips, mut graphics) = (0, 0, 0);
    for e in s.selected_props_mut()? {
        if matches!(&e.kind, ElementKind::Symbol { symbol, .. } if kinds.get(symbol) == Some(&SymbolKind::Graphic)) {
            graphics += 1;
            continue;
        }
        // Only what takes filters is touched (a text block shared with another keyframe is
        // copied when its list is asked for).
        if e.kind.filters().is_none() {
            continue;
        }
        let mut list = e.kind.filters().map(<[FilterEntry]>::to_vec).unwrap_or_default();
        clips += 1;
        if edit(&mut list) {
            set += 1;
            if let Some(slot) = e.kind.filters_mut() {
                *slot = list;
            }
        }
    }
    if clips == 0 {
        return Err(EngineError::State(if graphics > 0 {
            "filters apply to movie clip and button instances and to text; set the symbol's Type to Movie Clip first".into()
        } else {
            SELECT.into()
        }));
    }
    if set == 0 {
        return Err(EngineError::State(nothing.into()));
    }
    Ok(set)
}

/// Filters for the selected movie clip and button instances and text (as Animate offers them).
pub(crate) fn set_filters(s: &mut Session, p: &Value) -> Result<Value> {
    let filters = parse_list(p.get("filters"))?;
    let set = edit_lists(s, &json!({}), "", |f| {
        f.clone_from(&filters);
        true
    })?;
    Ok(json!({"filters": filters.len(), "set": set}))
}

fn index(p: &Value, key: &str) -> Result<Option<usize>> {
    Ok(opt_u32(p, key)?.map(|i| i as usize))
}

fn index_req(p: &Value, key: &str) -> Result<usize> {
    index(p, key)?.ok_or_else(|| EngineError::Param(format!("param '{key}' is required (a filter's index, 0 is the first)")))
}

fn no_filter(i: usize) -> String {
    format!("the selection has no filter {} (0 is the first)", i)
}

fn move_filter(s: &mut Session, p: &Value) -> Result<Value> {
    let (from, to) = (index_req(p, "from")?, index_req(p, "to")?);
    let set = edit_lists(s, p, &no_filter(from), |f| {
        if from >= f.len() {
            return false;
        }
        let to = to.min(f.len() - 1);
        if from == to {
            return true;
        }
        let x = f.remove(from);
        f.insert(to, x);
        true
    })?;
    Ok(json!({"moved": set}))
}

fn enable(s: &mut Session, p: &Value) -> Result<Value> {
    let on = opt_bool(p, "enabled")?.ok_or_else(|| EngineError::Param("param 'enabled' is required (true or false)".into()))?;
    let at = index(p, "index")?;
    let nothing = at.map_or_else(|| "the selection has no filters".to_string(), no_filter);
    let set = edit_lists(s, p, &nothing, |f| match at {
        Some(i) => f.get_mut(i).map(|e| e.enabled = on).is_some(),
        None => {
            f.iter_mut().for_each(|e| e.enabled = on);
            !f.is_empty()
        }
    })?;
    Ok(json!({"enabled": on, "set": set}))
}

fn remove(s: &mut Session, p: &Value) -> Result<Value> {
    let at = index(p, "index")?;
    let nothing = at.map_or_else(|| "the selection has no filters".to_string(), no_filter);
    let set = edit_lists(s, p, &nothing, |f| match at {
        Some(i) if i < f.len() => {
            f.remove(i);
            true
        }
        Some(_) => false,
        None => {
            let any = !f.is_empty();
            f.clear();
            any
        }
    })?;
    Ok(json!({"removed": set}))
}

/// The filters of the first selected movie clip, button or text, as it shows now.
fn selected_list(s: &Session) -> Result<Vec<FilterEntry>> {
    let kinds: std::collections::HashMap<SymbolId, SymbolKind> = s.doc.library.iter().map(|x| (x.id, x.kind)).collect();
    s.selected_elements()
        .into_iter()
        .find_map(|(_, e)| match &e.kind {
            ElementKind::Symbol { symbol, .. } if kinds.get(symbol).is_none_or(|k| *k == SymbolKind::Graphic) => None,
            kind => kind.filters().map(<[FilterEntry]>::to_vec),
        })
        .ok_or_else(|| EngineError::State(SELECT.into()))
}

/// The list a command reads: the selection's, or with `of` the first layer's or keyframe's.
fn read_list(s: &mut Session, p: &Value) -> Result<Vec<FilterEntry>> {
    match Scope::of(p)? {
        Some(scope) => crate::cmds_effects::filters_of(s, p, scope),
        None => selected_list(s),
    }
}

fn copy(s: &mut Session, p: &Value) -> Result<Value> {
    let list = read_list(s, p)?;
    let chosen = match index(p, "index")? {
        Some(i) => vec![list.get(i).cloned().ok_or_else(|| EngineError::Param(no_filter(i)))?],
        None if list.is_empty() => return Err(EngineError::State("the selection has no filters to copy".into())),
        None => list,
    };
    let n = chosen.len();
    s.filter_clipboard = Some(chosen);
    Ok(json!({"copied": n}))
}

/// `add` after each list (or in place of it with `replace`), refused past [`MAX_FILTERS`].
fn put(s: &mut Session, p: &Value, add: &[FilterEntry], replace: bool) -> Result<usize> {
    let mut full = false;
    let set = edit_lists(s, p, "", |f| {
        if replace {
            *f = add.to_vec();
            return true;
        }
        if f.len() + add.len() > MAX_FILTERS {
            full = true;
            return false;
        }
        f.extend(add.iter().cloned());
        true
    });
    match set {
        Err(_) if full => Err(EngineError::State(format!("an object has at most {MAX_FILTERS} filters; remove some first"))),
        other => other,
    }
}

fn paste(s: &mut Session, p: &Value) -> Result<Value> {
    let add = s.filter_clipboard.clone().ok_or_else(|| EngineError::State("no filters are copied yet (Copy Filters first)".into()))?;
    let replace = opt_bool(p, "replace")?.unwrap_or(false);
    let set = put(s, p, &add, replace)?;
    Ok(json!({"pasted": add.len(), "set": set}))
}

fn preset_json(p: &crate::filter_library::FilterPreset) -> Value {
    json!({"name": p.name, "filters": p.filters})
}

fn preset_list(s: &mut Session, _: &Value) -> Result<Value> {
    let builtin: Vec<Value> = builtins()
        .iter()
        .map(|p| {
            let mut v = preset_json(p);
            v["hidden"] = json!(s.filter_presets.is_hidden(&p.name));
            v
        })
        .collect();
    Ok(json!({"presets": s.filter_presets.presets().iter().map(preset_json).collect::<Vec<_>>(), "builtin": builtin}))
}

/// Hides a built-in preset from the presets menu, or shows it again (ADR 0099).
fn preset_hide(s: &mut Session, p: &Value) -> Result<Value> {
    let hidden = opt_bool(p, "hidden")?.unwrap_or(true);
    let name = s.filter_presets.set_hidden(str_req(p, "name")?, hidden)?;
    Ok(json!({"name": name, "hidden": hidden, "hidden_presets": s.filter_presets.hidden()}))
}

fn preset_save(s: &mut Session, p: &Value) -> Result<Value> {
    let name = str_req(p, "name")?;
    let filters = match p.get("filters") {
        None | Some(Value::Null) => read_list(s, p)?,
        list => parse_list(list)?,
    };
    let (name, replaced) = s.filter_presets.save(name, &filters)?;
    Ok(json!({"name": name, "replaced": replaced, "filters": filters.len(), "presets": s.filter_presets.presets().len()}))
}

fn preset_apply(s: &mut Session, p: &Value) -> Result<Value> {
    let name = str_req(p, "name")?;
    let preset = s.filter_presets.resolve(name).ok_or_else(|| EngineError::Param(format!("there is no filter preset named '{}'", name.chars().take(64).collect::<String>())))?;
    let set = put(s, p, &preset.filters, true)?;
    Ok(json!({"name": preset.name, "filters": preset.filters.len(), "set": set}))
}

fn preset_rename(s: &mut Session, p: &Value) -> Result<Value> {
    let to = s.filter_presets.rename(str_req(p, "name")?, str_req(p, "to")?)?;
    Ok(json!({"name": to}))
}

fn preset_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let gone = s.filter_presets.delete(str_req(p, "name")?)?;
    Ok(json!({"deleted": gone.name, "presets": s.filter_presets.presets().len()}))
}

fn preset_export(s: &mut Session, p: &Value) -> Result<Value> {
    let path = std::path::PathBuf::from(str_req(p, "path")?);
    let bad = || EngineError::Param("param 'names' must be a list of filter preset names".into());
    let chosen: Vec<_> = match p.get("names") {
        None | Some(Value::Null) => s.filter_presets.presets().to_vec(),
        Some(Value::Array(names)) => names
            .iter()
            .take(MAX_PRESETS * 2)
            .map(|n| {
                let n = n.as_str().ok_or_else(bad)?;
                s.filter_presets.resolve(n).ok_or_else(|| EngineError::Param(format!("there is no filter preset named '{}'", n.chars().take(64).collect::<String>())))
            })
            .collect::<Result<_>>()?,
        Some(_) => return Err(bad()),
    };
    if chosen.is_empty() {
        return Err(EngineError::State("there are no filter presets to export yet (save one first)".into()));
    }
    let text = FilterLibrary::file_json(&chosen);
    crate::vfs::write(&path, text.as_bytes())?;
    Ok(json!({"written": path.display().to_string(), "presets": chosen.len(), "bytes": text.len()}))
}

fn preset_import(s: &mut Session, p: &Value) -> Result<Value> {
    let path = std::path::PathBuf::from(str_req(p, "path")?);
    if crate::vfs::len(&path)? > MAX_FILE_BYTES {
        return Err(EngineError::Param(format!("{} is too large to be a filter preset file", path.display())));
    }
    let found = FilterLibrary::parse_file(&crate::vfs::read_to_string(&path)?)?;
    if found.is_empty() {
        return Err(EngineError::Param("the file has no filter presets in it".into()));
    }
    let mut names = Vec::with_capacity(found.len());
    for f in found {
        match s.filter_presets.add_unique(f) {
            Ok(n) => names.push(n),
            Err(e) if names.is_empty() => return Err(e),
            // The library filled up part way: say what came in.
            Err(_) => break,
        }
    }
    Ok(json!({"imported": names, "presets": s.filter_presets.presets().len()}))
}

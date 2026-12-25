//! The Layer Properties dialog (ADR 0061), as in Animate: name, show and lock, type, outline
//! colour, View layer as outlines, onion skin and layer height; a mask layer's mask type (ADR
//! 0070: by shape, as in Animate, or soft, by alpha or luminance). Opened by double-clicking a
//! layer's icon, from the layer's right-click menu or Modify › Timeline. OK sends one
//! `layer.set_properties` (one undo step) with what changed; Cancel changes nothing.
//!
//! With several layers selected in the layer list (ADR 0131) it is their dialog (P-027): it
//! shows the first one's values, says "mixed" where they differ, and OK sets what was changed
//! in the dialog on every one of them. A name is one layer's, so the Name field is off.

use crate::a11y::Named;
use crate::app::App;
use crate::theme::{FORM_LABEL_DIALOG, T, Type, form_row, text, to_color32};
use anicraft_engine::doc::{LayerId, LayerKind, MAX_LAYER_HEIGHT, Rgba};
use egui::Key;
use serde_json::{Value, json};

/// The dialog while it is open: the layer and the values being edited.
pub struct LayerPropsDialog {
    /// The layer whose values show (the first of [`LayerPropsDialog::layers`]).
    pub layer: LayerId,
    /// Every layer OK sets, top to bottom: one, or those selected in the layer list.
    pub layers: Vec<LayerId>,
    /// With several layers: the properties they differ in (keys of `layer.properties`).
    pub mixed: Vec<String>,
    /// With several layers: the properties changed in the dialog, which OK sets on them all.
    pub touched: Vec<String>,
    /// The dialog's values when it was last drawn (or opened): what differs now was changed.
    seen: Value,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    /// `normal`, `mask`, `masked`, `guide`, `guided`, or a kind that can't change (`folder`,
    /// `camera`, `armature`).
    pub ty: String,
    pub color: [u8; 3],
    /// A mask layer's mask type: `coverage`, `alpha` or `luminance`.
    pub mask: String,
    pub outline: bool,
    pub onion: bool,
    /// Rows: 1, 2 or 3 (100, 200, 300 %).
    pub height: u8,
    /// Opacity in percent, 0 to 100 (ADR 0111).
    pub opacity: f64,
    /// What the layer had when the dialog opened: OK sends only what changed.
    was: Value,
    focus: bool,
}

/// The layer's properties as the engine reports them.
fn current(app: &mut App, layer: LayerId) -> Option<Value> {
    app.s.execute("layer.properties", &json!({"layer": layer.0})).ok()
}

/// The properties the dialog edits, as `layer.properties` names them.
const KEYS: [&str; 10] = ["name", "visible", "locked", "type", "mask", "color", "outline", "onion", "height", "opacity"];

/// Opens the dialog for `layer` (default: the active layer). When that layer is one of several
/// selected in the layer list, the dialog is for all of them.
pub fn open(app: &mut App, layer: Option<LayerId>) {
    let asked = layer.unwrap_or(app.s.layer);
    let picked = app.s.picked_layers();
    let layers = if picked.len() > 1 && picked.contains(&asked) { picked } else { vec![asked] };
    let Some(&id) = layers.first() else { return };
    let Some(p) = current(app, id) else { return };
    // Where the others differ from the first.
    let mut mixed = Vec::new();
    for other in layers.iter().skip(1).filter_map(|l| current(app, *l)) {
        for k in KEYS {
            if other.get(k) != p.get(k) && !mixed.iter().any(|m| m == k) {
                mixed.push(k.to_string());
            }
        }
    }
    let Some(l) = app.s.timeline().layer(id) else { return };
    let c = to_color32(l.color);
    app.playing = false;
    let mut d = LayerPropsDialog {
        layer: id,
        layers,
        mixed,
        touched: Vec::new(),
        seen: Value::Null,
        name: l.name.clone(),
        visible: l.visible,
        locked: l.locked,
        ty: p.get("type").and_then(Value::as_str).unwrap_or("normal").to_string(),
        color: [c.r(), c.g(), c.b()],
        mask: l.mask_mode.key().to_string(),
        outline: l.outline,
        onion: l.onion,
        height: l.height(),
        opacity: p.get("opacity").and_then(Value::as_f64).unwrap_or(100.0),
        was: p,
        focus: true,
    };
    d.seen = values(&d);
    app.layer_props = Some(d);
}

/// The types a layer can be given here, with their names.
fn types() -> [(&'static str, &'static str); 5] {
    [("normal", tr!("Normal")), ("guide", tr!("Guide")), ("guided", tr!("Guided")), ("mask", tr!("Mask")), ("masked", tr!("Masked"))]
}

/// The mask types, with their names and what each does.
fn mask_types() -> [(&'static str, &'static str, &'static str); 3] {
    [
        ("coverage", tr!("Shape"), tr!("The mask's fills reveal fully, whatever their colour or opacity")),
        ("alpha", tr!("Alpha"), tr!("The mask's opacity reveals: gradients to transparent and faded shapes give soft edges")),
        ("luminance", tr!("Luminance"), tr!("The mask's brightness reveals: white shows, black hides, greys show partly")),
    ]
}

fn type_label(ty: &str) -> &'static str {
    match ty {
        "folder" => tr!("Folder"),
        "camera" => tr!("Camera"),
        "armature" => tr!("Armature"),
        other => types().into_iter().find(|(k, _)| *k == other).map_or(tr!("Normal"), |(_, n)| n),
    }
}

/// "mixed" after a row whose value differs across the dialog's layers, until it is changed here.
fn mixed_note(ui: &mut egui::Ui, d: &LayerPropsDialog, keys: &[&str]) {
    if keys.iter().any(|k| d.mixed.iter().any(|m| m == k) && !d.touched.iter().any(|t| t == k)) {
        ui.label(text(Type::Caption, tr!("mixed")).color(T.text_faint)).on_hover_text(tr!("The selected layers differ here; it shows the first one's. A change applies to all of them"));
    }
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    if app.layer_props.as_ref().is_some_and(|d| d.layers.iter().any(|l| app.s.timeline().layer(*l).is_none())) {
        // A layer went away (undo, another edit): nothing to set.
        app.layer_props = None;
    }
    let Some(d) = &mut app.layer_props else { return };
    let several = d.layers.len() > 1;
    // What each type needs: a mask or guide right above for masked and guided.
    let (can_mask, can_guide, kind) = {
        let tl = app.s.timeline();
        let i = tl.layers.iter().position(|l| l.id == d.layer);
        let kind = i.and_then(|i| tl.layers.get(i)).map_or(LayerKind::Normal, |l| l.kind);
        (i.and_then(|i| tl.mask_above(i)).is_some(), i.and_then(|i| tl.guide_above(i)).is_some(), kind)
    };
    let fixed = matches!(kind, LayerKind::Folder | LayerKind::Camera | LayerKind::Armature);
    // A reference video (ADR 0116): its file, and whether it is still there (one layer's).
    let video = app.s.timeline().layer(d.layer).filter(|_| !several).and_then(|l| l.video.as_deref()).map(|v| (v.path.clone(), !crate::platform::WEB && !std::path::Path::new(&v.path).is_file()));
    let (mut relink, mut remove_video) = (false, false);
    let (mut submit, mut cancel) = (false, false);
    crate::windows::new(ctx, tr!("Layer Properties")).id(egui::Id::unique("layer_props")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, -80.0]).show(ctx, |ui| {
        ui.set_min_width(420.0);
        if several {
            // Several layers: what OK does, and no name (a name is one layer's).
            let n = d.layers.len();
            ui.label(text(Type::Caption, trn!("{n} layer selected: what you change here is set on it.", "{n} layers selected: what you change here is set on all of them.", n)));
            form_row(ui, FORM_LABEL_DIALOG, tr!("Name"), |ui| {
                let mut names = trn!("{n} layer", "{n} layers", n);
                ui.add_enabled(false, egui::TextEdit::singleline(&mut names).desired_width(f32::INFINITY)).named(tr!("Layer name")).on_disabled_hover_text(tr!("A name is one layer's: open Layer Properties with one layer selected to rename it"));
            });
        } else {
            form_row(ui, FORM_LABEL_DIALOG, tr!("Name"), |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(f32::INFINITY)).named(tr!("Layer name"));
                if d.focus {
                    crate::theme::focus_selected(ui, &r, &d.name);
                    d.focus = false;
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    submit = true;
                }
            });
        }
        form_row(ui, FORM_LABEL_DIALOG, tr!("Layer"), |ui| {
            let r = crate::theme::checkbox(ui, &mut d.visible, tr!("Show"));
            if several && d.focus {
                // With no name to type, the keyboard starts on the first thing to set.
                r.request_focus();
                d.focus = false;
            }
            crate::theme::checkbox(ui, &mut d.locked, tr!("Lock"));
            mixed_note(ui, d, &["visible", "locked"]);
        });
        form_row(ui, FORM_LABEL_DIALOG, tr!("Type"), |ui| {
            if fixed {
                ui.label(text(Type::Body, type_label(&d.ty)));
                return;
            }
            ui.vertical(|ui| {
                for (k, name) in types() {
                    let allowed = match k {
                        "masked" => can_mask || d.ty == k,
                        "guided" => can_guide || d.ty == k,
                        _ => true,
                    };
                    let r = ui.add_enabled(allowed, egui::RadioButton::new(d.ty == k, name));
                    let r = if allowed {
                        r
                    } else if k == "masked" {
                        r.on_disabled_hover_text(tr!("Only a layer right under a mask layer can be masked"))
                    } else {
                        r.on_disabled_hover_text(tr!("Only a layer right under a motion guide can be guided"))
                    };
                    if r.clicked() {
                        d.ty = k.to_string();
                    }
                }
                mixed_note(ui, d, &["type"]);
            });
        });
        if d.ty == "mask" {
            form_row(ui, FORM_LABEL_DIALOG, tr!("Mask type"), |ui| {
                ui.horizontal(|ui| {
                    for (k, name, what) in mask_types() {
                        if ui.radio(d.mask == k, name).on_hover_text(what).clicked() {
                            d.mask = k.to_string();
                        }
                    }
                    mixed_note(ui, d, &["mask"]);
                });
            });
        }
        form_row(ui, FORM_LABEL_DIALOG, tr!("Outline colour"), |ui| {
            crate::colour::button(ui, &mut d.color).named(tr!("Outline colour")).on_hover_text(tr!("The colour of the layer's outlines and of its bar on the timeline"));
            mixed_note(ui, d, &["color"]);
        });
        if kind != LayerKind::Camera && kind != LayerKind::Folder {
            form_row(ui, FORM_LABEL_DIALOG, tr!("Outlines"), |ui| {
                crate::theme::checkbox(ui, &mut d.outline, tr!("View layer as outlines")).on_hover_text(tr!("Draw the layer's artwork as outlines in its colour, on the stage only (never in the movie or an export)"));
                mixed_note(ui, d, &["outline"]);
            });
            form_row(ui, FORM_LABEL_DIALOG, tr!("Onion skin"), |ui| {
                crate::theme::checkbox(ui, &mut d.onion, tr!("Onion skin this layer")).on_hover_text(tr!("Show this layer's frames around the playhead while onion skin is on"));
                mixed_note(ui, d, &["onion"]);
            });
        }
        // Opacity (ADR 0111, #279): in the movie and every export. The camera layer holds no
        // artwork; mask and guide artwork ignore it.
        if kind != LayerKind::Camera {
            form_row(ui, FORM_LABEL_DIALOG, tr!("Opacity"), |ui| {
                let tip = tr!("How strongly the layer shows, in the movie and every export. Its artwork fades together, so overlapping parts don't show through each other; a folder fades the layers in it");
                // A slider to drag and a field to type in, each with its own name.
                ui.add(egui::Slider::new(&mut d.opacity, 0.0..=100.0).show_value(false)).on_hover_text(tip).set_name(tr!("Layer opacity"));
                ui.add(egui::DragValue::new(&mut d.opacity).range(0.0..=100.0).suffix(" %").speed(1.0).max_decimals(0)).on_hover_text(tip).set_name(tr!("Layer opacity (percent)"));
                mixed_note(ui, d, &["opacity"]);
            });
        }
        if let Some((path, missing)) = &video {
            form_row(ui, FORM_LABEL_DIALOG, tr!("Reference video"), |ui| {
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(text(Type::Data, path.as_str())).truncate()).on_hover_text(path.as_str());
                    if *missing {
                        ui.label(text(Type::Caption, tr!("This file is missing. Relink it to show the video again.")).color(T.error));
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr!("Relink…")).on_hover_text(tr!("Choose the video file again: where it moved to, or another video")).clicked() {
                            relink = true;
                        }
                        if ui.button(tr!("Remove Video")).on_hover_text(tr!("The layer stays; it no longer shows a video")).clicked() {
                            remove_video = true;
                        }
                    });
                });
            });
        }
        form_row(ui, FORM_LABEL_DIALOG, tr!("Layer height"), |ui| {
            egui::ComboBox::from_id_salt("layer_props_height")
                .width(96.0)
                .selected_text(text(Type::Data, format!("{} %", u32::from(d.height) * 100)))
                .show_ui(ui, |ui| {
                    for h in 1..=MAX_LAYER_HEIGHT {
                        if ui.selectable_label(d.height == h, text(Type::Data, format!("{} %", u32::from(h) * 100))).clicked() {
                            d.height = h;
                        }
                    }
                })
                .response
                .set_name(tr!("Layer height"));
            mixed_note(ui, d, &["height"]);
        });
        // Effects are set where they show while they change (ADR 0141).
        ui.label(text(Type::Caption, tr!("A layer's colour effect, blend mode and filters are in Properties, under Layer effects.")));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button(tr!("OK")).clicked() {
                submit = true;
            }
            if ui.button(tr!("Cancel")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                cancel = true;
            }
        });
    });
    // With several layers, what was changed here is what OK sets on them all.
    if let Some(d) = &mut app.layer_props
        && several
    {
        let now = values(d);
        for k in KEYS {
            if d.seen.get(k) != now.get(k) && !d.touched.iter().any(|t| t == k) {
                d.touched.push(k.to_string());
            }
        }
        d.seen = now;
    }
    if relink || remove_video {
        // The dialog's other changes are dropped, as Cancel drops them: the video command is
        // its own undo step.
        let layer = app.layer_props.take().map(|d| d.layer.0);
        if remove_video {
            app.perform("layer.set_video", json!({"layer": layer, "remove": true}));
        } else {
            // The file dialog's answer goes to the active layer.
            app.run("layer.select", json!({"layer": layer}));
            app.invoke("layer.set_video");
        }
    } else if submit {
        accept(app);
    } else if cancel {
        app.layer_props = None;
    }
}

/// The dialog's values as `layer.set_properties` takes them.
fn values(d: &LayerPropsDialog) -> Value {
    let [r, g, b] = d.color;
    let color = Rgba::new(f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, 1.0).to_hex();
    let mut now = json!({
        "name": d.name.trim(),
        "visible": d.visible,
        "locked": d.locked,
        "type": d.ty,
        "color": color,
        "outline": d.outline,
        "onion": d.onion,
        "height": u32::from(d.height) * 100,
        "opacity": (d.opacity.clamp(0.0, 100.0) * 100.0).round() / 100.0,
    });
    // The mask type is a mask layer's (and only sent when it changes).
    if d.ty == "mask" {
        now["mask"] = json!(d.mask);
    }
    now
}

/// The params OK sends. One layer: the layer, and every property that differs from when the
/// dialog opened. Several: the layers, and every property changed in the dialog (also back to
/// the first layer's own value, which the others may not have).
pub fn changes(d: &LayerPropsDialog) -> Value {
    let now = values(d);
    let several = d.layers.len() > 1;
    let mut out = if several { json!({"layers": d.layers.iter().map(|l| l.0).collect::<Vec<_>>()}) } else { json!({"layer": d.layer.0}) };
    if let (Some(now), Some(o)) = (now.as_object(), out.as_object_mut()) {
        for (k, v) in now {
            let send = if several { k != "name" && d.touched.iter().any(|t| t == k) } else { d.was.get(k) != Some(v) };
            if send {
                o.insert(k.clone(), v.clone());
            }
        }
    }
    out
}

/// OK: one `layer.set_properties` with what changed (nothing changed: nothing sent).
fn accept(app: &mut App) {
    let Some(d) = app.layer_props.take() else { return };
    let p = changes(&d);
    if p.as_object().is_some_and(|o| o.len() > 1) {
        app.request("layer.set_properties", p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anicraft_engine::Session;
    use anicraft_engine::doc::sample;

    #[test]
    fn ok_sets_what_changed_as_one_step_and_cancel_nothing() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, Session::new(sample::demo()), Some(std::path::PathBuf::from("unused.png")));
        let id = app.s.layer;
        open(&mut app, None);
        let d = app.layer_props.as_mut().expect("the dialog opens on the active layer");
        assert_eq!(d.layer, id);
        assert_eq!(changes(d), json!({"layer": id.0}), "nothing changed yet");
        d.name = "  Hero ".into();
        d.height = 2;
        d.outline = true;
        assert_eq!(changes(d), json!({"layer": id.0, "name": "Hero", "height": 200, "outline": true}));
        let steps = app.s.history().undo_len();
        accept(&mut app);
        assert!(app.layer_props.is_none());
        let l = app.s.timeline().layer(id).unwrap();
        assert_eq!((l.name.as_str(), l.height(), l.outline), ("Hero", 2, true));
        assert_eq!(app.s.history().undo_len(), steps + 1, "one undo step");
        // OK with nothing changed sends nothing.
        open(&mut app, Some(id));
        accept(&mut app);
        assert_eq!(app.s.history().undo_len(), steps + 1);
        // A mask layer's mask type, by itself.
        app.s.execute("layer.set_properties", &json!({"layer": id.0, "type": "mask"})).unwrap();
        open(&mut app, Some(id));
        let d = app.layer_props.as_mut().unwrap();
        assert_eq!(changes(d), json!({"layer": id.0}));
        d.mask = "alpha".into();
        assert_eq!(changes(d), json!({"layer": id.0, "mask": "alpha"}));
        accept(&mut app);
        assert_eq!(app.s.timeline().layer(id).unwrap().mask_mode, anicraft_engine::doc::MaskMode::Alpha);
        // The menu command opens it too.
        app.invoke("layer.set_properties");
        assert!(app.layer_props.is_some());
    }

    #[test]
    fn several_selected_layers_get_what_was_changed_and_keep_what_was_not() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, Session::new(sample::demo()), Some(std::path::PathBuf::from("unused.png")));
        let ids: Vec<LayerId> = app.s.timeline().layers.iter().filter(|l| l.kind == LayerKind::Normal).take(2).map(|l| l.id).collect();
        let (a, b) = (ids[0], ids[1]);
        // They differ in View as Outlines; both are fully opaque.
        app.s.execute("layer.set_properties", &json!({"layer": b.0, "outline": true})).unwrap();
        app.s.execute("layer.select", &json!({"layer": a.0})).unwrap();
        app.s.execute("layer.select", &json!({"layer": b.0, "add": "toggle"})).unwrap();
        open(&mut app, Some(a));
        let frame = |app: &mut App| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 940.0))), ..Default::default() };
            ctx.run_ui(input, |_| window(app, &ctx)).textures_delta.clear();
        };
        frame(&mut app);
        let d = app.layer_props.as_mut().expect("the dialog is the selected layers'");
        assert_eq!(d.layers.len(), 2);
        assert!(d.mixed.iter().any(|k| k == "outline") && !d.mixed.iter().any(|k| k == "opacity"), "{:?}", d.mixed);
        // The opacity is changed in the dialog; the outlines, which differ, are left alone.
        d.opacity = 30.0;
        frame(&mut app);
        let d = app.layer_props.as_ref().unwrap();
        assert_eq!(changes(d), json!({"layers": d.layers.iter().map(|l| l.0).collect::<Vec<_>>(), "opacity": 30.0}));
        let steps = app.s.history().undo_len();
        accept(&mut app);
        assert_eq!(app.s.history().undo_len(), steps + 1, "one undo step for both layers");
        let tl = app.s.timeline();
        let look = |id: LayerId| tl.layer(id).map(|l| ((l.opacity * 100.0).round() as u32, l.outline)).unwrap();
        assert_eq!((look(a), look(b)), ((30, false), (30, true)), "both faded; each keeps its own outlines");
        // A layer outside the selection opens alone.
        open(&mut app, Some(a));
        assert_eq!(app.layer_props.as_ref().unwrap().layers.len(), 2);
        let other = tl_other(&app, &ids);
        open(&mut app, Some(other));
        assert_eq!(app.layer_props.as_ref().unwrap().layers, vec![other]);
    }

    /// A layer of the demo that is not one of `ids`.
    fn tl_other(app: &App, ids: &[LayerId]) -> LayerId {
        app.s.timeline().layers.iter().map(|l| l.id).find(|id| !ids.contains(id)).expect("the demo has more than two layers")
    }

    #[test]
    fn opening_layer_properties_selects_entire_name() {
        let ctx = egui::Context::default();

        // Start with a real new AniCraft document.
        let document = anicraft_engine::doc::Document::default();
        let session = Session::new(document);
        let mut app = App::with_context(&ctx, session, Some(std::path::PathBuf::from("unused.png")));

        // Get the name of the active layer.
        let original = app.s.timeline().layer(app.s.layer).expect("A new document should have an active layer").name.clone();

        assert!(!original.is_empty());

        // Invoke the real Layer Properties command.
        app.invoke("layer.set_properties");

        // Confirm AniCraft populated the dialog correctly.
        let dialog = app.layer_props.as_ref().expect("Layer Properties should open");

        assert_eq!(dialog.name, original);
        assert!(dialog.focus);

        // Simulate three frames of the Layer Properties window.
        for _ in 0..3 {
            let input =
                egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 940.0))), ..Default::default() };

            ctx.run_ui(input, |_| window(&mut app, &ctx)).textures_delta.clear();
        }

        // Find the focused text field.
        let id = ctx.memory(|m| m.focused()).expect("The layer name field should have focus");

        let state = egui::TextEdit::load_state(&ctx, id).expect("The name field should have editing state");

        let selection = state.cursor.char_range().expect("The layer name should have a selection");

        let a = selection.primary.index;
        let b = selection.secondary.index;

        // The entire existing name must be selected.
        assert_eq!(a.min(b), egui::text::CharIndex(0));
        assert_eq!(a.max(b), egui::text::CharIndex(original.chars().count()));
    }
}

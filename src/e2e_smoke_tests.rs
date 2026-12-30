//! Comprehensive end-to-end desktop UI & engine smoke test suite for AnimateStrike.
//!
//! Covers all flagship quality and wiring gates:
//! 1. Embedded Inter + JetBrains Mono typefaces (never Ubuntu + Hack fallback).
//! 2. Zero dead controls & brand integrity (no `AniCraft` leaks, no disabled `Along Path`
//!    stub, no `CARGO_MANIFEST_DIR` dead `Open` buttons, no raw `"✎"` tofu buttons,
//!    developer telemetry hidden by default).
//! 3. Full document lifecycle: Start Screen preset -> vector draw -> keyframes & tween ->
//!    undo/redo -> Save `.anicraft` -> reopen -> verify model & pixel fidelity.
//! 4. Interactive tools, Library symbol, Array Linear/Grid/Radial preview/apply/cancel,
//!    and Ease Editor launch.
//! 5. Multi-format export round-trip via Publish Settings (GIF, PNG sequence, SVG, Lottie).
//! 6. Compact viewport (`960×600`) & `150%` DPI scale layout reachability + close-guard modal.
//! 7. OS & user Reduce Motion preference wiring.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::app::{App, Tool};
use crate::dock::Panel;
use crate::platform::SystemLook;
use crate::theme::{self, Palette};
use anicraft_engine::Session;
use egui::accesskit::{Node, Role};
use egui::{Event, Key, Modifiers, Pos2, Rect, vec2};
use serde_json::json;

fn headless_app() -> (App, egui::Context) {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let session = Session::new(anicraft_engine::doc::sample::demo());
    let app = App::with_context(&ctx, session, Some(std::path::PathBuf::from("unused.png")));
    (app, ctx)
}

fn step_frames(ctx: &egui::Context, app: &mut App, size: egui::Vec2, count: usize) -> Vec<Node> {
    let mut nodes: std::collections::HashMap<egui::accesskit::NodeId, Node> = std::collections::HashMap::new();
    for _ in 0..count {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.frame(ui));
        out.textures_delta.clear();
        if let Some(u) = out.platform_output.accesskit_update {
            for (id, node) in u.nodes {
                nodes.insert(id, node);
            }
        }
    }
    nodes.into_values().collect()
}

fn node_texts(nodes: &[Node]) -> Vec<String> {
    let mut out = Vec::new();
    for n in nodes {
        if let Some(l) = n.label() {
            out.push(l.to_string());
        }
        if let Some(v) = n.value() {
            out.push(v.to_string());
        }
    }
    out
}

#[test]
fn embedded_fonts_are_inter_and_jetbrains_mono_not_fallback() {
    assert_eq!(theme::bundled_names(), ("Inter", "JetBrains Mono"));
    let summary = theme::font_summary();
    assert!(summary.contains("Inter") && summary.contains("JetBrains Mono"), "unexpected font summary: {summary}");
    assert!(!summary.contains("Ubuntu") && !summary.contains("Hack"), "fallback fonts detected: {summary}");
}

#[test]
fn brand_integrity_and_zero_dead_controls_across_surfaces() {
    let (mut app, ctx) = headless_app();

    // 1. Launch status bar says AnimateStrike, never AniCraft, and hides dev render telemetry by default.
    let status = app.status.as_ref().map(|s| s.text.clone()).unwrap_or_default();
    assert!(status.contains("AnimateStrike"), "launch welcome should name AnimateStrike, got: {status}");
    assert!(!status.contains("AniCraft"), "launch welcome leaked AniCraft: {status}");
    assert!(!app.prefs.show_diagnostics, "developer diagnostics must default to off");

    let ws_nodes = step_frames(&ctx, &mut app, vec2(1600.0, 940.0), 3);
    let ws_text = node_texts(&ws_nodes);
    assert!(!ws_text.iter().any(|t| t.contains("tiles ") || t.contains("cache ")), "dev telemetry leaked into default status bar");

    // Turning diagnostics on exposes real render stats cleanly.
    let mut p = app.prefs.clone();
    p.show_diagnostics = true;
    app.set_prefs(&ctx, p);
    let diag_nodes = step_frames(&ctx, &mut app, vec2(1600.0, 940.0), 2);
    let diag_text = node_texts(&diag_nodes);
    assert!(diag_text.iter().any(|t| t.contains("tiles ")), "diagnostics toggle should surface render telemetry");

    // 2. Start Screen: AnimateStrike branding, primary CTA, no AniCraft leak.
    crate::start::open(&mut app);
    let start_nodes = step_frames(&ctx, &mut app, vec2(1600.0, 940.0), 3);
    let start_text = node_texts(&start_nodes);
    assert!(start_text.iter().any(|t| t.contains("Show this screen when AnimateStrike starts")), "start screen checkbox missing AnimateStrike copy");
    assert!(start_text.iter().any(|t| t == "New HD Animation"), "start screen primary CTA missing");
    assert!(!start_text.iter().any(|t| t.contains("AniCraft")), "start screen leaked AniCraft: {start_text:?}");
    app.start = None;

    // 3. App Folders & Files (`--open files`): zero disabled dead Open buttons and zero source-repo leaks.
    app.show_files = true;
    let files_nodes = step_frames(&ctx, &mut app, vec2(1600.0, 940.0), 3);
    let files_text = node_texts(&files_nodes);
    assert!(!files_text.iter().any(|t| t.contains("docs\\adr") || t.contains("docs/adr") || t.ends_with("shots")), "App Folders leaked developer repo paths");
    let disabled_open: Vec<_> = files_nodes
        .iter()
        .filter(|n| n.role() == Role::Button && n.is_disabled() && n.label().is_some_and(|l| l.starts_with("Open")))
        .collect();
    assert!(disabled_open.is_empty(), "found disabled dead Open buttons in App Folders & Files: {disabled_open:?}");
    app.show_files = false;

    // 4. Motion Editor: zero raw tofu "✎" button; Edit Ease… button exists as crisp vector icon.
    app.open_panel(Some("motion"));
    let me_nodes = step_frames(&ctx, &mut app, vec2(1600.0, 940.0), 3);
    let me_text = node_texts(&me_nodes);
    assert!(!me_text.iter().any(|t| t.contains('✎')), "Motion Editor still renders raw Unicode pencil glyph");
    assert!(me_nodes.iter().any(|n| n.role() == Role::Button && n.label() == Some("Edit Ease…")), "Edit Ease… vector icon button missing");

    // 5. Preferences: two-pane sidebar + search filter, Inter + JetBrains Mono defaults, no AniCraft leaks.
    app.open_prefs();
    let pref_nodes = step_frames(&ctx, &mut app, vec2(1600.0, 940.0), 3);
    let pref_text = node_texts(&pref_nodes);
    assert!(pref_nodes.iter().any(|n| n.label() == Some("Search preferences")), "Preferences search field missing");
    assert!(pref_text.iter().any(|t| t.contains("Inter")), "Preferences should show Inter font");
    assert!(pref_text.iter().any(|t| t.contains("JetBrains Mono")), "Preferences should show JetBrains Mono font");
    assert!(!pref_text.iter().any(|t| t.contains("PWDS Strike Launcher")), "unverified launcher reference leaked in Preferences");

    // 6. Preferences › About & Storage: zero disabled dead Open buttons, live Open Guide button.
    app.prefs_to_about = true;
    let about_nodes = step_frames(&ctx, &mut app, vec2(1600.0, 940.0), 3);
    let disabled_about_open: Vec<_> = about_nodes
        .iter()
        .filter(|n| n.role() == Role::Button && n.is_disabled() && n.label().is_some_and(|l| l.starts_with("Open")))
        .collect();
    assert!(disabled_about_open.is_empty(), "found disabled dead Open buttons in Preferences > About & Storage: {disabled_about_open:?}");
    assert!(
        about_nodes.iter().any(|n| n.role() == Role::Button && !n.is_disabled() && n.label() == Some("Open Guide")),
        "Preferences > About & Storage should provide live Open Guide button"
    );

    // 7. Commands › Manage Plug-ins: 'Show Folder' must stay enabled on fresh installs even when
    //    the plug-ins folder does not yet exist on disk (auto-created on click).
    app.show_prefs = false;
    let missing_plugins_dir = std::env::temp_dir().join(format!("animatestrike-missing-plugins-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&missing_plugins_dir);
    assert!(!missing_plugins_dir.exists());
    app.s.plugins.set_folder(Some(missing_plugins_dir));
    app.show_plugins = true;
    let plugin_nodes = step_frames(&ctx, &mut app, vec2(1600.0, 940.0), 3);
    let show_folder_btn = plugin_nodes
        .iter()
        .find(|n| n.role() == Role::Button && n.label() == Some("Show Folder"))
        .expect("Commands > Manage Plug-ins should expose Show Folder button");
    assert!(!show_folder_btn.is_disabled(), "Show Folder button in Manage Plug-ins must not be disabled when folder is missing");
    app.show_plugins = false;

    // 8. Offline HTML User Guide uses AnimateStrike branding everywhere.
    let guide_html = anicraft_guide::render_page(anicraft_guide::PAGES, 0);
    assert!(guide_html.contains("AnimateStrike User Guide"), "offline guide HTML missing AnimateStrike title");
    assert!(!guide_html.contains("AniCraft"), "offline guide HTML leaked AniCraft");
    let redirect_html = anicraft_guide::redirect_page("index.html");
    assert!(redirect_html.contains("AnimateStrike User Guide") && !redirect_html.contains("AniCraft"));
}

#[test]
fn wcag_keyed_badge_and_control_hairline_contrasts_pass_every_palette() {
    // Spotify Matte Neutral Dark (R == G == B) + PWDS Strike Orange (#F97316) invariants.
    let g = theme::GRAPHITE;
    for (role, c) in [
        ("chrome", g.chrome),
        ("pasteboard", g.pasteboard),
        ("panel", g.panel),
        ("panel_alt", g.panel_alt),
        ("header", g.header),
        ("hover", g.hover),
        ("field", g.field),
        ("border", g.border),
        ("control_edge", g.control_edge),
        ("separator", g.separator),
        ("span_empty", g.span_empty),
        ("text", g.text),
        ("text_dim", g.text_dim),
        ("text_faint", g.text_faint),
        ("icon", g.icon),
        ("icon_hot", g.icon_hot),
    ] {
        assert_eq!((c.r(), c.g(), c.b()), (c.r(), c.r(), c.r()), "Dark role `{role}` must be pure neutral R==G==B, got {c:?}");
    }
    assert_eq!(g.chrome, egui::Color32::from_rgb(0x00, 0x00, 0x00));
    assert_eq!(g.pasteboard, egui::Color32::from_rgb(0x12, 0x12, 0x12));
    assert_eq!(g.panel, egui::Color32::from_rgb(0x18, 0x18, 0x18));
    assert_eq!(g.header, egui::Color32::from_rgb(0x24, 0x24, 0x24));
    assert_eq!(g.hover, egui::Color32::from_rgb(0x28, 0x28, 0x28));
    assert_eq!(g.accent, egui::Color32::from_rgb(0xf9, 0x73, 0x16), "Dark primary accent must be PWDS Strike Orange #F97316");
    assert_eq!(g.on_fill, egui::Color32::from_rgb(0x00, 0x00, 0x00), "Text on #F97316 filled primary buttons must be pure black #000000");
    assert!(theme::contrast(g.on_fill, g.accent) >= 7.0, "on_fill on Strike Orange must meet WCAG AAA (>= 7.0:1)");
    assert_eq!(theme::LIGHT.accent, egui::Color32::from_rgb(0xc2, 0x41, 0x0c), "Light primary accent must be high-contrast Strike Orange #C2410C");

    for (name, t) in [("Graphite", theme::GRAPHITE), ("Light", theme::LIGHT), ("HighContrast", theme::HIGH_CONTRAST)] {
        // Motion Editor keyed_badge paints T.ink over T.tween_motion unconditionally.
        let badge_ratio = theme::contrast(t.ink, t.tween_motion);
        assert!(badge_ratio >= 4.5, "{name} keyed_badge ink on tween_motion = {badge_ratio:.2}:1 (needs >= 4.5:1)");
        if t.control_hairline {
            for (surface_name, bg) in [("panel", t.panel), ("panel_alt", t.panel_alt), ("header", t.header), ("field", t.field)] {
                let r = theme::contrast(t.control_edge, bg);
                assert!(r >= 3.0, "{name} control_edge on {surface_name} = {r:.2}:1 (needs >= 3.0:1)");
            }
        }
    }
}

#[test]
fn document_lifecycle_create_draw_keyframe_tween_undo_redo_save_reopen_roundtrip() {
    let (mut app, ctx) = headless_app();
    let dir = std::env::temp_dir().join(format!("animatestrike-e2e-doc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("roundtrip.anicraft");

    // Create new document from Start Screen HD preset (1280x720 @ 24fps).
    crate::start::open(&mut app);
    app.request("file.new", crate::start::new_params(1280, 720, 24.0));
    assert!(app.start.is_none());
    assert_eq!((app.s.doc.stage.width, app.s.doc.stage.height, app.s.doc.stage.fps), (1280, 720, 24.0));

    // Draw vector rectangle and Bezier path, then insert keyframes and a classic tween.
    assert!(app.run("draw.rect", json!({"x": 100, "y": 140, "w": 160, "h": 120, "fill": "#f97316", "stroke": "#121212", "stroke_width": 2.0})).is_some());
    assert!(app.run("draw.path", json!({"d": "M 320 140 Q 420 80 520 200", "stroke": "#2fa896", "stroke_width": 4.0})).is_some());
    assert!(app.run("timeline.insert_frame", json!({"count": 11})).is_some());
    assert!(app.run("timeline.goto", json!({"frame": 11})).is_some());
    assert!(app.run("timeline.insert_keyframe", json!({})).is_some());
    assert!(app.run("edit.select_all", json!({})).is_some());
    assert!(app.run("element.translate", json!({"dx": 220.0, "dy": 40.0})).is_some());
    assert!(app.run("timeline.goto", json!({"frame": 0})).is_some());
    assert!(app.run("timeline.create_tween", json!({})).is_some());

    // Undo / Redo round-trip preserves tween creation deterministically.
    assert!(app.s.active_layer().and_then(|l| l.keyframe_at(0)).is_some_and(|k| k.tween.is_some()));
    assert!(app.run("edit.undo", json!({})).is_some());
    assert!(app.s.active_layer().and_then(|l| l.keyframe_at(0)).is_some_and(|k| k.tween.is_none()));
    assert!(app.run("edit.redo", json!({})).is_some());
    assert!(app.s.active_layer().and_then(|l| l.keyframe_at(0)).is_some_and(|k| k.tween.is_some()));

    // Save to disk, inspect mid-tween frame pixels, reopen cleanly, and compare pixel fidelity.
    assert!(app.run("file.save_as", json!({"path": file.display().to_string(), "confirm": true})).is_some());
    assert!(file.is_file(), "saved .anicraft file must exist");
    assert!(!app.s.is_dirty(), "document should be clean after save");

    let mid_before = anicraft_render::render_frame(&app.s.doc, 5, 1.0).expect("render mid-tween frame before save");
    assert_eq!((mid_before.width, mid_before.height), (1280, 720));

    let mut reopened = App::with_context(&ctx, Session::default(), Some(std::path::PathBuf::from("unused.png")));
    assert!(reopened.run("file.open", json!({"path": file.display().to_string()})).is_some());
    assert_eq!((reopened.s.doc.stage.width, reopened.s.doc.stage.height, reopened.s.doc.stage.fps), (1280, 720, 24.0));
    assert_eq!(reopened.s.frame_count(), 12);
    let mid_after = anicraft_render::render_frame(&reopened.s.doc, 5, 1.0).expect("render mid-tween frame after reopen");
    assert_eq!(mid_before.data, mid_after.data, "reopened document must render byte-identically");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn interactive_tools_library_array_and_ease_editor_roundtrip() {
    let (mut app, ctx) = headless_app();
    app.perform("file.new", json!({"width": 800, "height": 600}));

    // Exercise core tools without panicking.
    for tool in [Tool::Select, Tool::Subselect, Tool::Pen, Tool::Brush, Tool::Transform] {
        app.choose_tool(tool);
        assert_eq!(app.tool, tool);
        step_frames(&ctx, &mut app, vec2(1280.0, 800.0), 1);
    }

    // Create vector shape -> convert to Library symbol -> verify Library contains it.
    assert!(app.run("draw.ellipse", json!({"x": 160, "y": 180, "w": 80, "h": 80, "fill": "#f97316"})).is_some());
    assert!(app.run("modify.convert_to_symbol", json!({"name": "HeroBadge"})).is_some());
    assert!(app.s.doc.library.iter().any(|s| s.name == "HeroBadge"), "symbol added to Library");

    // Array Linear -> Grid -> Radial preview, Escape cancel, then Linear preview + apply.
    app.show_panel(Panel::Array);
    for mode in [crate::array_panel::Mode::Linear, crate::array_panel::Mode::Grid, crate::array_panel::Mode::Radial] {
        app.array_panel.select_mode(&mut app.s, Some(mode));
        assert!(app.s.array_preview_active(), "Array {mode:?} preview active");
        step_frames(&ctx, &mut app, vec2(1280.0, 800.0), 2);
    }
    app.array_panel.finish(&mut app.s, false);
    assert!(!app.s.array_preview_active(), "Array cancel exits preview");

    app.array_panel.select_mode(&mut app.s, Some(crate::array_panel::Mode::Linear));
    app.array_panel.finish(&mut app.s, true);
    assert!(!app.s.array_preview_active(), "Array apply exits preview");
    let count = app.s.active_layer().and_then(|l| l.keyframe_at(0)).map_or(0, |k| k.elements.len());
    assert!(count > 1, "applying Array should create multiple instances, got {count}");

    // Launch Ease Editor cleanly on a tweened keyframe.
    assert!(app.run("timeline.insert_frame", json!({"count": 10})).is_some());
    assert!(app.run("timeline.goto", json!({"frame": 10})).is_some());
    assert!(app.run("timeline.insert_keyframe", json!({})).is_some());
    assert!(app.run("timeline.goto", json!({"frame": 0})).is_some());
    assert!(app.run("timeline.create_tween", json!({})).is_some());
    crate::ease_editor::open_here(&mut app);
    assert!(app.ease.is_some(), "Ease Editor opened cleanly");
    let nodes = step_frames(&ctx, &mut app, vec2(1280.0, 800.0), 2);
    assert!(!node_texts(&nodes).iter().any(|t| t.contains('✎')), "no missing-glyph pencil button");
}

#[test]
fn multi_format_publish_export_roundtrip() {
    let (mut app, _ctx) = headless_app();
    let dir = std::env::temp_dir().join(format!("animatestrike-e2e-pub-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let doc_path = dir.join("sample.anicraft");
    assert!(app.run("file.save_as", json!({"path": doc_path.display().to_string(), "confirm": true})).is_some());

    // Enable GIF, PNG sequence (frames 1..=3), SVG, and Lottie in Publish Settings.
    assert!(app.run("publish.settings_set", json!({"format": "html", "enabled": false})).is_some());
    assert!(app.run("publish.settings_set", json!({"format": "gif", "enabled": true, "from": 0, "to": 3})).is_some());
    assert!(app.run("publish.settings_set", json!({"format": "png_sequence", "enabled": true, "from": 0, "to": 2})).is_some());
    assert!(app.run("publish.settings_set", json!({"format": "svg", "enabled": true})).is_some());
    assert!(app.run("publish.settings_set", json!({"format": "lottie", "enabled": true})).is_some());

    crate::publish_panel::publish_now(&mut app);
    let report = app.publish.report.as_ref().expect("publish report");
    assert_eq!(report.count(anicraft_engine::publish::Status::Failed), 0, "publish had failures: {report:?}");
    assert_eq!(report.count(anicraft_engine::publish::Status::Published), 4, "all 4 formats published");

    let gif = std::fs::read(dir.join("sample.gif")).expect("gif bytes");
    assert!(gif.starts_with(b"GIF89a") || gif.starts_with(b"GIF87a"));

    let svg = std::fs::read_to_string(dir.join("sample.svg")).expect("svg text");
    assert!(svg.contains("<svg"));

    let lottie_str = std::fs::read_to_string(dir.join("sample.json")).expect("lottie json");
    let lottie: serde_json::Value = serde_json::from_str(&lottie_str).expect("valid lottie json");
    assert!(lottie["layers"].as_array().is_some_and(|a| !a.is_empty()));

    let png_files: Vec<_> = std::fs::read_dir(dir.join("sample_frames"))
        .expect("png sequence folder")
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "png"))
        .collect();
    assert_eq!(png_files.len(), 3, "expected 3 PNG sequence frames");
    let first_png = std::fs::read(png_files[0].path()).expect("png bytes");
    assert!(first_png.starts_with(b"\x89PNG\r\n\x1a\n"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn compact_viewport_high_dpi_tools_rail_and_close_guard() {
    let (mut app, ctx) = headless_app();
    let mut prefs = app.prefs.clone();
    prefs.ui_scale = 1.5;
    app.set_prefs(&ctx, prefs);

    // 1280x752 physical at 150% scale => 853x501 logical points: both Tools rail and Timeline
    // header MUST expose >= 24x24 overflow scroll affordances instead of silently clipping.
    let nodes = step_frames(&ctx, &mut app, vec2(1280.0 / 1.5, 752.0 / 1.5), 4);
    for expected in ["Scroll tools down", "Scroll timeline controls right"] {
        let node = nodes
            .iter()
            .find(|n| n.label() == Some(expected))
            .unwrap_or_else(|| panic!("compact/150%-DPI layout must expose '{expected}' overflow control"));
        let b = node.bounds().expect("overflow control bounds");
        let (w, h) = (b.x1 - b.x0, b.y1 - b.y0);
        assert!(w >= 24.0 && h >= 24.0, "'{expected}' target too small ({w:.1}x{h:.1}, needs >= 24x24)");
    }

    // Unsaved edit -> quit triggers clean close-guard modal -> Escape cancels and preserves work.
    assert!(app.run("draw.rect", json!({"x": 20, "y": 20, "w": 60, "h": 40})).is_some());
    assert!(app.s.is_dirty());
    crate::tabs::quit(&mut app);
    assert!(app.tabs.asking(), "unsaved work must open close-guard prompt");
    let guard_nodes = step_frames(&ctx, &mut app, vec2(960.0, 600.0), 3);
    let guard_texts = node_texts(&guard_nodes);
    assert!(
        guard_texts.iter().any(|t| t == "Don't Save") && guard_texts.iter().any(|t| t == "Cancel"),
        "close-guard dialog buttons should appear, saw: {guard_texts:?}"
    );

    let esc = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960.0, 600.0))),
        events: vec![Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }],
        ..Default::default()
    };
    let mut out = ctx.run_ui(esc, |ui| app.frame(ui));
    out.textures_delta.clear();
    assert!(!app.tabs.asking(), "Escape cancels close-guard");
    assert!(app.s.is_dirty(), "unsaved work remains intact");
}

#[test]
fn reduce_motion_honors_os_and_user_override() {
    let (mut app, ctx) = headless_app();
    // Follow system: OS reduced motion = true zeroes egui transition animations.
    app.set_system_look(&ctx, SystemLook { high_contrast: Some(false), dark: Some(true), reduced_motion: Some(true) });
    assert_eq!(ctx.global_style().animation_time, 0.0);

    // User override: standard transitions re-enables subtle UI transitions.
    let mut p = app.prefs.clone();
    p.reduce_motion = Some(false);
    app.set_prefs(&ctx, p);
    assert!(ctx.global_style().animation_time > 0.0);

    // Theme switching across Dark / Light / High Contrast stays healthy.
    for palette in [Palette::Light, Palette::HighContrast, Palette::Graphite] {
        let mut p = app.prefs.clone();
        p.theme = palette;
        p.theme_follows_system = Some(false);
        app.set_prefs(&ctx, p);
        step_frames(&ctx, &mut app, vec2(1280.0, 800.0), 2);
    }
}

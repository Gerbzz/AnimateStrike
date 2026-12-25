//! Controlled loss in a native test process. Production builds never install this launcher.
use super::*;
use crate::{app::App, gpu_watch};
use anicraft_engine::{
    Session,
    recovery::{self, Autosaver, SessionLock},
};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub(super) const ROOT: &str = "ANICRAFT_TEST_GRAPHICS_ROOT";
const ROLE: &str = "ANICRAFT_TEST_GRAPHICS_ROLE";
const ARGS: &str = "ANICRAFT_TEST_GRAPHICS_ARGS";

fn process(root: &Path, role: &str) -> Command {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["--exact", "startup::handoff_tests::participant", "--nocapture"])
        .env(ROOT, root)
        .env(ROLE, role)
        .env_remove("ANICRAFT_RECOVERY_DIR")
        .env_remove(REOPEN_PIPE)
        .env_remove(crate::launch_profile::ROOT_ENV);
    cmd
}

// libtest consumes argv. Carry the launcher's actual arguments through to the child parser.
pub(super) fn spawn(command: &Command) -> std::io::Result<std::process::Child> {
    let root = PathBuf::from(std::env::var_os(ROOT).expect("isolated test profile"));
    let mut child = process(&root, "replacement");
    for (key, value) in command.get_envs() {
        if let Some(value) = value {
            child.env(key, value);
        } else {
            child.env_remove(key);
        }
    }
    let args: Vec<_> = command.get_args().map(|arg| arg.to_str().unwrap()).collect();
    child.env(ARGS, serde_json::to_string(&args).unwrap()).stdin(Stdio::piped()).spawn()
}

fn isolated(name: &str, run: impl FnOnce(&Path)) {
    let root = std::env::temp_dir().join(format!("anicraft-loss-{name}-{}-{}", std::process::id(), recovery::now_secs()));
    fs::create_dir(&root).unwrap();
    let root = root.canonicalize().unwrap();
    run(&root);
    fs::remove_dir_all(root).unwrap();
}

fn wait(mut child: std::process::Child) -> i32 {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status.code().unwrap();
        }
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            panic!("handoff participant stalled");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn early_pipe_eof_cannot_authorize_discovery_while_the_source_is_locked() {
    isolated("order", |root| {
        let dir = root.join("Recovery");
        let source = Autosaver::start(SessionLock::acquire(&dir).unwrap()).unwrap();
        let id = source.id().to_owned();
        source.checkpoint(&Session::default().doc, None).unwrap().flush().unwrap();
        let mut child = process(root, "locked").env(REOPEN_PIPE, "dx12").env(REOPEN_SESSIONS, &id).stdin(Stdio::piped()).spawn().unwrap();
        // Reproduce the adverse close order explicitly, independent of the OS scheduling it.
        drop(child.stdin.take());
        let status = wait(child);
        assert!(recovery::is_live(&dir, &id));
        drop(source);
        assert!(recovery::load(&dir, &id).is_ok(), "an interrupted handoff keeps the copy");
        assert_eq!(status, 0);
    });
}

#[test]
fn interrupted_screenshot_fails_without_reopening_or_replacing_the_output() {
    for role in ["shot", "shot-panic", "shot-stall", "shot-timeout", "shot-closed"] {
        isolated(role, |root| {
            let png = root.join("library.png");
            if matches!(role, "shot" | "shot-timeout" | "shot-closed") {
                fs::write(&png, b"previous output").unwrap();
            }
            let child = process(root, role).stderr(fs::File::create(root.join("stderr")).unwrap()).spawn().unwrap();
            assert_eq!(wait(child), 1);
            let error = fs::read_to_string(root.join("stderr")).unwrap();
            assert!(error.contains("screenshot") && error.contains("retry"), "{error}");
            assert!(!root.join("reopened").exists());
            if matches!(role, "shot" | "shot-timeout" | "shot-closed") {
                assert_eq!(fs::read(png).unwrap(), b"previous output");
            } else {
                assert!(!png.exists());
            }
        });
    }
}

#[test]
fn participant() {
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else { return };
    let role = std::env::var(ROLE).unwrap();
    if role == "locked" || role.starts_with("shot") {
        crate::platform::set_config_dir_for_tests(Some(root.clone()));
    }
    match role.as_str() {
        "locked" => {
            assert_eq!(wait_for_failed_window().unwrap(), Some(WindowBackend::Dx12));
            let dir = root.join("Recovery");
            assert!(recovery::scan(&dir, None).is_empty(), "the adverse close order was reproduced");
            let error = wait_for_recovery_copies(Duration::from_millis(250)).unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::TimedOut, "the replacement must stop before discovery");
        }
        "normal" | "painter" => original(&root, role == "painter"),
        "replacement" => {
            fs::write(root.join("reopened"), b"yes").unwrap();
            if let Err(reason) = std::panic::catch_unwind(|| replacement(&root)) {
                fs::write(root.join("failed"), b"yes").unwrap();
                std::panic::resume_unwind(reason);
            }
        }
        "shot" | "shot-panic" | "shot-stall" | "shot-timeout" | "shot-closed" | "shot-success" | "shot-write-error" => {
            begin(Some(root.join("logs")));
            let options = crate::WindowOptions { shot: Some(root.join("library.png")), open: Some("library".into()), ..Default::default() };
            let ctx = egui::Context::default();
            let mut app = App::with_context(&ctx, Session::default(), options.shot.clone());
            app.open_panel(options.open.as_deref());
            gpu_watch::begin_window(&app, options, || {});
            let shot = app.shot.as_mut().unwrap();
            shot.require_output(Some(2));
            if role == "shot-timeout" {
                shot.requested = true;
                shot.frames = crate::app::SHOT_FRAMES + 600;
                let mut output = ctx.run_ui(Default::default(), |ui| app.frame(ui));
                output.textures_delta.clear();
            } else if !matches!(role.as_str(), "shot" | "shot-closed") {
                // Pixels delivered to the app before the last paint fails or succeeds.
                let (tx, rx) = std::sync::mpsc::channel();
                shot.requested = true;
                shot.image = Some(rx);
                tx.send(std::sync::Arc::new(egui::ColorImage::new([4, 2], vec![egui::Color32::GREEN; 8]))).unwrap();
                let mut output = ctx.run_ui(Default::default(), |ui| app.frame(ui));
                output.textures_delta.clear();
                gpu_watch::prepare_paint(&app);
            }
            if role == "shot-stall" {
                app.reopen_after_surface_stall = Some(Vec::new());
            }
            if matches!(role.as_str(), "shot-success" | "shot-stall" | "shot-write-error" | "shot-timeout" | "shot-closed") {
                eframe::App::on_exit(&mut app, None);
            } else {
                simulate_loss(role.ends_with("panic"));
            }
        }
        _ => panic!("unexpected phase"),
    }
}

#[test]
fn a_completed_screenshot_publishes_the_requested_png() {
    isolated("png", |root| {
        let png = root.join("library.png");
        fs::write(&png, b"previous output").unwrap();
        assert_eq!(wait(process(root, "shot-success").spawn().unwrap()), 0);
        let image = anicraft_engine::doc::decode_png(&fs::read(png).unwrap()).unwrap();
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.rgba, [0, 255, 0, 255].repeat(2));
    });
}

#[test]
fn a_failed_publish_leaves_the_old_screenshot_intact() {
    isolated("rename", |root| {
        let destination = root.join("library.png");
        fs::create_dir(&destination).unwrap();
        let child = process(root, "shot-write-error").spawn().unwrap();
        assert_eq!(wait(child), 1);
        assert!(destination.is_dir());
    });
    isolated("write", |root| {
        let png = root.join("library.png");
        fs::write(&png, b"old PNG").unwrap();
        // A staging name already in use must leave both existing files intact.
        let image = egui::ColorImage::new([1, 1], vec![egui::Color32::BLUE]);
        let mut tmp = png.as_os_str().to_owned();
        tmp.push(format!(".{}.tmp", std::process::id()));
        fs::write(&tmp, b"unrelated").unwrap();
        assert!(crate::app::write_screenshot(&png, &image).is_err());
        assert_eq!(fs::read(&png).unwrap(), b"old PNG");
        assert_eq!(fs::read(&tmp).unwrap(), b"unrelated");
    });
}

fn launch(root: &Path, args: Vec<std::ffi::OsString>) -> craft_nightly::Launch {
    let launch = crate::launch_profile::prepare_launch(craft_nightly::BuildFlavor::NightlyV1, args).unwrap();
    assert_eq!(crate::launch_profile::current().root(), Some(root));
    assert_eq!(crate::platform::recovery_dir(), Some(root.join("Recovery")));
    launch
}

fn original(root: &Path, painter: bool) {
    use crate::{ink, tabs};
    use anicraft_engine::{cmds_brush::PaintMode, format, geom::Vec2};
    use serde_json::json;

    launch(root, craft_nightly::launch_arguments(root, &[]));
    let session = crate::nightly_session::Session::begin(Some(root), "original", None).unwrap().unwrap();
    let health = std::sync::Arc::new(Mutex::new(Some(session)));
    begin(Some(root.join("Logs")));
    trying(&Attempt { backend: WindowBackend::Dx12, low_power: false }, 1, 1);
    for _ in 0..STARTED_AFTER {
        frame();
    }
    let ctx = egui::Context::default();
    let mut app = App::with_context(&ctx, Session::default(), None);
    let save = |app: &mut App, name: &str| {
        let path = root.join(format!("{name}.anicraft"));
        app.run("file.save", json!({"path": path})).unwrap();
        fs::copy(path, root.join(format!("{name}.original"))).unwrap();
    };
    save(&mut app, "clean");
    app.request("file.new", json!({}));
    save(&mut app, "parked");
    app.run("layer.new", json!({})).unwrap();
    format::save(&app.s.doc, &root.join("parked.expected")).unwrap();

    app.request("file.new", json!({}));
    app.run("layer.new", json!({})).unwrap();
    let discarded = app.recovery.doc.id().unwrap();
    app.recovery.doc.graphics_checkpoint(&app.s).unwrap().flush().unwrap();
    gpu_watch::begin_window(&app, Default::default(), move || crate::nightly_session::finish_once(&health, true));
    tabs::close_active(&mut app);
    tabs::tick(&mut app, &ctx);
    tabs::answer(&mut app, tabs::Answer::Discard);
    tabs::tick(&mut app, &ctx);
    assert!(!recovery::document_path(&root.join("Recovery"), &discarded).exists());

    app.request("file.new", json!({}));
    save(&mut app, "active");
    app.run("draw.rect", json!({"x": 1, "y": 2, "w": 10, "h": 10, "object": true})).unwrap();
    let expected = root.join("active.expected");
    let mut pending = Vec::new();
    if painter {
        app.run("modify.convert_to_symbol", json!({"name": "Source"})).unwrap();
        format::save(&app.s.doc, &expected).unwrap();
        app.s.preview_array(&json!({"count": 3})).unwrap();
        assert_eq!(app.s.visible_elements().len(), 3);
    } else {
        // Use ordinary synchronous commands as the oracle for the unpolled queue.
        let mut reference = Session::new(app.s.doc.clone());
        for y in [40.0, 80.0] {
            let samples: Vec<_> = (0..ink::DEFER_SAMPLES).map(|x| (Vec2::new(x as f32, y), None)).collect();
            let params = json!({"points": crate::brushtool::points(&samples), "object": true, "color": "#ff00ff"});
            reference.execute("draw.brush", &params).unwrap();
            reference.execute("edit.deselect", &json!({})).unwrap();
            assert!(ink::defer(&mut app, &ctx, &samples, &params, PaintMode::Normal));
            pending.push(ink::control_trace_for_tests(app.ink.last_mut().unwrap()));
        }
        assert_eq!(app.ink.len(), 2);
        assert_eq!(reference.visible_elements().len(), 3);
        format::save(&reference.doc, &expected).unwrap();
    }
    gpu_watch::prepare_paint(&app);
    simulate_loss(painter);
}

fn replacement(root: &Path) {
    use crate::prefs::StageRenderer;
    use anicraft_engine::format;
    let failed = wait_for_failed_window().unwrap().unwrap();
    assert_eq!(failed, WindowBackend::Dx12);
    let args: Vec<String> = serde_json::from_str(&std::env::var(ARGS).unwrap()).unwrap();
    let launch = launch(root, args.into_iter().map(Into::into).collect());
    wait_for_recovery_copies(HANDOFF_TIMEOUT).unwrap();
    let options = crate::parse_args(launch.passthrough_args.into_iter().map(|s| s.into_string().unwrap())).unwrap();
    assert_eq!(options.files, [root.join("clean.anicraft")]);
    let health = crate::nightly_session::Session::begin(Some(root), "replacement", None).unwrap().unwrap();
    assert!(!health.previous_unclean());
    let last = begin(Some(root.join("Logs")));
    let os = crate::platform::OS;
    let plan = recovery_plan(failed, &crate::platform::window_attempts(os), crate::platform::window_backends(os), &last);
    assert_eq!(plan[0].backend, WindowBackend::OpenGl);
    assert!(matches!(plan[0].options(Default::default()).renderer, eframe::Renderer::Glow));
    assert_eq!(crate::gpu_stage::wanted(StageRenderer::Gpu), StageRenderer::Cpu);
    assert!(replace_lost_window(&[], &[], &Default::default()).is_err());

    let (session, opened) = crate::open_session(options.files.first().map(PathBuf::as_path));
    assert_eq!(opened, crate::Opened::Quiet);
    let mut app = App::with_context(&egui::Context::default(), session, None);
    app.tabs.keep_first();
    let dir = root.join("Recovery");
    assert_eq!(app.recovery.found.len(), 2, "only parked and active work should be offered");
    let ids = std::env::var(REOPEN_SESSIONS).unwrap();
    assert_eq!(ids.split(',').count(), 2);
    for name in ["parked", "active"] {
        let path = root.join(format!("{name}.anicraft"));
        let entry = app.recovery.found.iter().find(|entry| entry.meta.original.as_ref() == Some(&path)).unwrap();
        let id = entry.session.clone();
        assert!(ids.split(',').any(|expected| expected == id));
        assert!(!recovery::is_live(&dir, &id));
        app.request("file.recover", serde_json::json!({"dir": dir, "session": id}));
        assert!(app.s.is_dirty());
        assert_eq!(app.s.path, Some(path));
        assert_eq!(app.s.doc, format::load(&root.join(format!("{name}.expected"))).unwrap());
    }
    assert_eq!(app.tabs.len(), 3);
    assert!(app.recovery.found.is_empty());
    let count = app.s.visible_elements().len();
    drop(app);
    health.finish(false).unwrap();
    fs::write(
        root.join("report.tmp"),
        format!("replacement={} failed={failed:?} first={:?} stage=Cpu active={count} recovered=2", std::process::id(), plan[0].backend),
    )
    .unwrap();
    fs::rename(root.join("report.tmp"), root.join("report")).unwrap();
}

#[test]
fn confirmed_loss_uses_the_production_handoff() {
    for role in ["normal", "painter"] {
        isolated(role, |root| {
            // A separate owner stays live across both sides of the restart.
            let dir = root.join("Recovery");
            let other = Autosaver::start(SessionLock::acquire(&dir).unwrap()).unwrap();
            other.checkpoint(&Session::default().doc, None).unwrap().flush().unwrap();
            let child = process(root, role).spawn().unwrap();
            let pid = child.id();
            assert_eq!(wait(child), 0);
            let deadline = Instant::now() + Duration::from_secs(30);
            while !root.join("report").exists() {
                assert!(!root.join("failed").exists(), "replacement failed");
                assert!(Instant::now() < deadline, "replacement stalled");
                std::thread::sleep(Duration::from_millis(10));
            }
            let result = fs::read_to_string(root.join("report")).unwrap();
            println!("simulated {role} source={pid} {result}");
            assert!(!result.starts_with(&format!("replacement={pid} ")));
            assert!(recovery::is_live(&dir, other.id()));
            for name in ["active", "parked", "clean"] {
                assert_eq!(fs::read(root.join(format!("{name}.anicraft"))).unwrap(), fs::read(root.join(format!("{name}.original"))).unwrap());
            }
        });
    }
}

fn simulate_loss(painter: bool) -> ! {
    gpu_watch::record_lost("simulated confirmed device loss");
    if painter {
        panic!("Failed to create staging buffer for test painter");
    }
    gpu_watch::check_device();
    panic!("confirmed loss returned");
}

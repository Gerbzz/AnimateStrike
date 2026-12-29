//! Remote control (ADR 0104, `docs/control-protocol.md`): `anicraft --control <port>` opens a
//! control port on this computer, and an assistant (through `anicraft-cli mcp --bridge`) edits
//! the open document live. The port, its threads and the tools are `anicraft_cli::control`'s;
//! this module runs each call on the window's session at the start of a frame, writes the
//! run's token to `control.json` in the settings folder, and removes it on exit.
//!
//! A call that edits waits while the person is dragging (or a plug-in dialog has its preview
//! open), so the two never share an undo step. Typing in a field doesn't hold it back: the
//! person's typed change is committed as its own step first, as clicking elsewhere would.

use crate::app::{App, Drag};
use crate::platform;
use anicraft_cli::{control, mcp};
use anicraft_engine::Session;
use serde_json::Value;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

/// The window's remote control: the `--control` port, or agents while the person lets them
/// (`crate::agents`).
pub struct Remote {
    port: Option<Port>,
    agents: Option<crate::agents::Agents>,
    /// Calls in arrival order; the first one that edits holds the rest back during a drag.
    waiting: VecDeque<control::Request>,
}

/// An open control port.
struct Port {
    server: control::Server,
    token: String,
    /// `control.json`, when it could be written.
    file: Option<PathBuf>,
}

/// Agents may edit this window while the person lets them (Let AI agents use this window, or the launcher's
/// switch with the `AI-MCP` flag); the link keeps its token and connection file in the settings
/// folder.
pub fn start_agents(app: &mut App, ctx: &egui::Context) {
    let agents = crate::agents::Agents::start(platform::config_dir(), ctx);
    app.remote = Some(Remote { port: None, agents: Some(agents), waiting: VecDeque::new() });
}

/// Opens the control port; failures go to the status bar (the window still opens).
pub fn start(app: &mut App, ctx: &egui::Context, port: u16) {
    // In the settings folder, which a portable install keeps beside the program (ADR 0094):
    // nothing is written outside it.
    start_at(app, ctx, port, platform::config_dir().map(|d| d.join(control::CONTROL_FILE)));
}

/// [`start`], with where `control.json` goes.
pub(crate) fn start_at(app: &mut App, ctx: &egui::Context, port: u16, file: Option<PathBuf>) {
    let token = match control::token_from_env().map_or_else(control::new_token, Ok) {
        Ok(t) => t,
        Err(e) => {
            app.status_err(tr!("Remote control is off: {reason}", reason = e));
            return;
        }
    };
    let wake_ctx = ctx.clone();
    let server = match control::listen(port, token.clone(), Arc::new(move || wake_ctx.request_repaint())) {
        Ok(s) => s,
        Err(e) => {
            app.status_err(tr!("Remote control is off: port {port} is in use or not allowed ({reason}). Is another AniCraft already open with remote control?", port = port, reason = e));
            return;
        }
    };
    let written = file.as_ref().map(|path| {
        let contents = control::ControlFile { port: server.port, token: token.clone(), pid: std::process::id(), version: env!("CARGO_PKG_VERSION").to_string() };
        platform::write_private_file(path, contents.to_json().to_string().as_bytes())
    });
    if let Some(Err(e)) = &written {
        // The port works with ANICRAFT_CONTROL_TOKEN; without the file a bridge can't find it.
        app.status_err(tr!("Remote control is on, but its token could not be saved ({reason}); set ANICRAFT_CONTROL_TOKEN for the assistant.", reason = e));
    }
    let file = if matches!(written, Some(Ok(()))) { file } else { None };
    app.remote = Some(Remote { port: Some(Port { server, token, file }), agents: None, waiting: VecDeque::new() });
}

/// The port, while remote control is on (the status bar shows it).
pub fn port(app: &App) -> Option<u16> {
    app.remote.as_ref().and_then(|r| r.port.as_ref()).map(|p| p.server.port)
}

/// Where the agents link stands, while the window serves agents (not with `--control`).
pub fn agents_status(app: &App) -> Option<&craft_automation::agents::AgentLinkStatus> {
    agents(app).map(crate::agents::Agents::status)
}

/// The agents link, while the window serves agents (not with `--control`).
pub fn agents(app: &App) -> Option<&crate::agents::Agents> {
    app.remote.as_ref().and_then(|r| r.agents.as_ref())
}

/// [`agents`], to change Let AI agents use this window.
pub fn agents_mut(app: &mut App) -> Option<&mut crate::agents::Agents> {
    app.remote.as_mut().and_then(|r| r.agents.as_mut())
}

/// Whether the person is in the middle of an edit a remote one must not join.
fn person_is_dragging(app: &App, ctx: &egui::Context) -> bool {
    app.drag != Drag::None || app.plugin_dialog.is_some() || app.audio_keys.is_some() || (app.s.in_gesture() && ctx.egui_is_using_pointer())
}

/// Runs the waiting calls: at the start of a frame, so their edits draw in this one.
/// Returns whether any call ran: a call can move the document's saved path or saved state
/// (`file.save_as`) without changing its revision, so the caller cannot tell from
/// the revision alone that the recovery snapshot needs refreshing.
pub fn poll(app: &mut App, ctx: &egui::Context) -> bool {
    let mut ran = false;
    let Some(r) = app.remote.as_mut() else { return ran };
    if let Some(port) = &r.port {
        while let Some(req) = port.server.try_recv() {
            r.waiting.push_back(req);
        }
    }
    if let Some(agents) = r.agents.as_mut() {
        agents.sync(ctx);
        if !agents.accepting() && r.waiting.iter().any(control::Request::is_agent) {
            // Agents were let out while their calls waited (a drag held an edit back): refuse
            // them unrun. The control port's calls stay queued.
            let (agent, port): (VecDeque<_>, VecDeque<_>) = r.waiting.drain(..).partition(control::Request::is_agent);
            r.waiting = port;
            for req in agent {
                // i18n-exempt: the protocol's English, read by the agent
                req.refuse("AI agents were turned off before this call ran, so it was not run.");
            }
        }
        while let Some(req) = agents.next_call() {
            r.waiting.push_back(req);
        }
    }
    loop {
        let dragging = person_is_dragging(app, ctx);
        let Some(r) = app.remote.as_mut() else { return ran };
        let Some(next) = r.waiting.front() else { return ran };
        if next.changes_document() && dragging && !next.expired() {
            // Look again shortly: the drag ends without a remote wake-up.
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            return ran;
        }
        let Some(req) = r.waiting.pop_front() else { return ran };
        // (An expired call is refused without running: it leaves the person's gesture alone.)
        if req.changes_document() && !req.expired() {
            if !dragging && app.s.in_gesture() {
                // A typed property change still open: it becomes its own undo step first.
                app.s.end_gesture();
            }
            // A stroke still being traced was drawn before this call, so it lands
            // first, on the frame and layer it was drawn on: `ink::frame` with no
            // input only polls finished traces, and a call that moves the playhead
            // or the active layer would otherwise leave the stroke to paint there
            // when its trace finishes (ADR 0129).
            crate::ink::flush(app);
        }
        ran |= !req.expired();
        req.run(&mut Live(app));
    }
}

/// On exit: calls still waiting are told so, and `control.json` goes (if it is still ours).
pub fn finish(app: &mut App) {
    let Some(mut r) = app.remote.take() else { return };
    for req in r.waiting.drain(..) {
        // i18n-exempt: the protocol's English, read by the assistant (as MCP)
        req.refuse("AniCraft is closing");
    }
    // Dropping the agents link stops its server and removes its connection file.
    r.agents = None;
    let Some(port) = r.port else { return };
    if let Some(path) = &port.file {
        let ours = std::fs::read_to_string(path).ok().and_then(|t| control::ControlFile::parse(&t).ok()).is_some_and(|c| c.token == port.token);
        if ours {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// The window as the tools' host: commands run with the follow-up the person's own get (the
/// status line, the view a new document resets, Open Recent).
struct Live<'a>(&'a mut App);

impl mcp::Host for Live<'_> {
    fn session(&self) -> &Session {
        &self.0.s
    }
    fn execute(&mut self, id: &str, params: &Value) -> Result<Value, String> {
        if self.0.stagger.is_some() {
            // i18n-exempt: command error for the live control protocol
            return Err("Stagger Frames is open. Commit or cancel the preview before running commands.".into());
        }
        let selected = self.0.s.selection.len();
        let revision = self.0.s.revision;
        let v = self.0.execute_with_frame_selection(id, params).map_err(|e| e.to_string())?;
        // An edit to the document behind the start screen: show the document, so the person
        // sees it land (ADR 0059's start screen otherwise covers the workspace).
        if self.0.s.revision != revision {
            self.0.start = None;
        }
        // The window's own follow-up (its settings, Open Recent) is not the assistant's file
        // access: the automation roots apply to the command above only (ADR 0124).
        anicraft_engine::access::unconfined(|| self.0.announce(id, &v, selected));
        Ok(v)
    }
}

#[cfg(test)]
pub(crate) fn live_command(app: &mut App, id: &str, params: &Value) -> Result<Value, String> {
    mcp::Host::execute(&mut Live(app), id, params)
}

#[cfg(test)]
mod tests {
    use crate::platform;
    use std::path::PathBuf;

    /// The whole path an assistant's edit takes: the port opens and writes its token file, a
    /// bridge finds the token there and runs a command, the frame loop makes the edit on the
    /// window's document, and closing removes the file and frees the port.
    #[test]
    fn an_edit_through_the_port_lands_in_the_window_and_closing_cleans_up() {
        let dir = std::env::temp_dir().join(format!("anicraft-remote-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("control.json");
        // A file left by a run that crashed is replaced, not written through.
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, "stale").unwrap();
        let ctx = egui::Context::default();
        let mut app = crate::app::App::with_context(&ctx, anicraft_engine::Session::default(), Some(PathBuf::from("unused.png")));
        assert_eq!(super::port(&app), None);
        super::start_at(&mut app, &ctx, 0, Some(file.clone()));
        let port = super::port(&app).expect("the port is open");
        let written = anicraft_cli::control::ControlFile::parse(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!((written.port, written.token.len(), written.pid), (port, 64, std::process::id()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600, "only the owner reads the token");
        }
        // A second window asking for the same port says so and stays without one.
        let mut other = crate::app::App::with_context(&ctx, anicraft_engine::Session::default(), Some(PathBuf::from("unused.png")));
        super::start_at(&mut other, &ctx, port, None);
        assert!(super::port(&other).is_none() && other.status.as_ref().is_some_and(|s| s.error));

        let before = app.s.revision;
        let token_file = file.clone();
        let client = std::thread::spawn(move || {
            let addr = anicraft_cli::control::parse_bridge_target(&port.to_string()).unwrap();
            let mut bridge = anicraft_cli::control::Bridge::with_token_file(addr, Some(token_file));
            let read = bridge.call_tool("anicraft_document", &serde_json::json!({}));
            let edit = bridge.call_tool("anicraft_run", &serde_json::json!({"command": "draw.rect", "params": {"x": 10, "y": 10, "w": 40, "h": 30}}));
            (read.is_ok(), edit)
        });
        while !client.is_finished() {
            super::poll(&mut app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let (read, edit) = client.join().unwrap();
        assert!(read, "a call that only reads answers");
        assert!(edit.is_ok(), "{edit:?}");
        assert!(app.s.revision > before, "the rectangle is in the window's document");
        assert!(app.s.history().undo_len() >= 1, "and it undoes like the person's own edit");

        super::finish(&mut app);
        assert!(!file.exists(), "the token file goes when the window closes");
        assert_eq!(super::port(&app), None);
        // The port is free again: the same run can open another window on it (ADR 0092).
        let freed = (0..6000).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            std::net::TcpListener::bind(("127.0.0.1", port)).is_ok()
        });
        assert!(freed, "port {port} is still taken");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The CLI finds `control.json` with its own copy of the settings-folder rule (it can't use
    /// the shell); they must agree, or the bridge looks in the wrong place.
    #[test]
    fn the_bridge_looks_for_the_token_in_the_settings_folder() {
        assert_eq!(anicraft_cli::control::settings_dir(), platform::config_dir());
        assert_eq!(anicraft_cli::control::control_file(), platform::config_dir().map(|d| d.join("control.json")));
    }

    // ----- agents in the open window (the ArtCraft Launcher's switch) -----

    use craft_automation::agents::{AgentSwitch, LinkProblem};
    use craft_control::agents::{AgentSettings, CONNECTION_FILE, Consent, TOKEN_FILE};
    use serde_json::{Value, json};
    use std::path::Path;

    /// A fresh, empty folder for one test.
    fn folder(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("anicraft-agents-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A window following `switch`, with its settings folder and agent folder in `dir`.
    fn window(ctx: &egui::Context, dir: &Path, switch: AgentSwitch) -> crate::app::App {
        let mut app = crate::app::App::with_context(ctx, anicraft_engine::Session::default(), Some(PathBuf::from("unused.png")));
        let agents = crate::agents::Agents::new(Some(dir.to_path_buf()), switch, AgentSettings::default()).with_default_folder(Some(dir.join("Agents")));
        app.remote = Some(super::Remote { port: None, agents: Some(agents), waiting: std::collections::VecDeque::new() });
        app
    }

    /// A window with the switch on, listening. On Windows the link makes its token file with
    /// PowerShell, given 10 s; a busy test machine can miss that, and the link then stays off
    /// until its settings change, so a fresh window tries again, up to three times.
    fn listening(ctx: &egui::Context, dir: &Path) -> crate::app::App {
        let mut tries = 0;
        loop {
            let mut app = window(ctx, dir, AgentSwitch::fixed(true, true));
            super::poll(&mut app, ctx);
            tries += 1;
            let token_failed = super::agents_status(&app).is_some_and(|s| s.port.is_none() && matches!(s.problem, Some(LinkProblem::TokenFile(_))));
            if !token_failed || tries == 3 {
                return app;
            }
            super::finish(&mut app);
        }
    }

    /// The CLI's live client for the window with its settings in `dir`; `allowed` is the
    /// launcher's switch as the CLI reads it.
    fn live(dir: &Path, allowed: bool, roots: Option<&Path>) -> anicraft_cli::agents::LiveBackend {
        let consent = move |_: &Path| Consent::new(allowed, AgentSettings::default());
        let read = roots.map(|r| vec![r.to_path_buf()]).unwrap_or_default();
        let when_closed = Some(craft_control::agents::WhenAppClosed::Error);
        let mut cfg = anicraft_cli::agents::config(dir.to_path_buf(), consent, when_closed, read, roots.map(Path::to_path_buf));
        cfg.default_folder = Some(dir.join("Agents"));
        anicraft_cli::agents::LiveBackend::new(cfg)
    }

    /// Runs `client` on its own thread while the window draws frames, and returns its result.
    fn while_drawing<T: Send + 'static>(app: &mut crate::app::App, ctx: &egui::Context, client: impl FnOnce() -> T + Send + 'static) -> T {
        let client = std::thread::spawn(client);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !client.is_finished() && std::time::Instant::now() < deadline {
            super::poll(app, ctx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        client.join().unwrap()
    }

    fn said(result: &Value) -> String {
        result["content"][0]["text"].as_str().unwrap_or_default().to_string()
    }

    /// The switch decides: off, the window doesn't listen and publishes nothing, so the CLI works
    /// headless and its edits never reach the window; on, it listens and publishes the connection
    /// file; closing it removes the file.
    #[test]
    fn the_window_serves_agents_only_while_the_launcher_switch_names_it() {
        use anicraft_cli::mcp::Backend;
        let ctx = egui::Context::default();
        let dir = folder("switch");
        let mut off = window(&ctx, &dir, AgentSwitch::fixed(true, false));
        super::poll(&mut off, &ctx);
        assert!(super::agents_status(&off).is_some_and(|s| s.port.is_none()), "listening with the switch off");
        assert!(!dir.join(CONNECTION_FILE).exists(), "published with the switch off");
        let before = off.s.revision;
        let roots = dir.join("roots");
        std::fs::create_dir_all(&roots).unwrap();
        let (cli_dir, cli_roots) = (dir.clone(), roots.clone());
        let edit = while_drawing(&mut off, &ctx, move || {
            let args = json!({"command": "draw.rect", "params": {"x": 1, "y": 1, "w": 9, "h": 9}});
            live(&cli_dir, false, Some(&cli_roots)).call("anicraft_run", &args)
        });
        assert_eq!(edit.as_ref().map(|r| r["isError"].clone()), Ok(json!(false)), "{edit:?}");
        assert_eq!(off.s.revision, before, "an agent's edit reached the window with the switch off");
        super::finish(&mut off);

        let mut on = listening(&ctx, &dir);
        assert!(super::agents_status(&on).is_some_and(|s| s.port.is_some()), "{:?}", super::agents_status(&on));
        assert!(dir.join(CONNECTION_FILE).exists(), "the CLI finds the window through the connection file");
        super::finish(&mut on);
        assert!(!dir.join(CONNECTION_FILE).exists(), "a closed window leaves no connection file");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Switch on: the CLI's calls land in the window and undo like the person's own, only inside
    /// the agent folder, and `agent_folders` names it. A client without the window's token is
    /// refused before anything runs.
    #[test]
    fn an_agent_edits_the_window_with_its_token_only_and_inside_its_folders() {
        use anicraft_cli::mcp::Backend;
        let ctx = egui::Context::default();
        let dir = folder("token");
        let (inside, outside) = (dir.join("Agents"), dir.join("elsewhere"));
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let mut app = listening(&ctx, &dir);
        let connection = craft_control::agents::read_connection(&dir).unwrap().expect("the window publishes where agents connect");
        assert!(std::fs::read_to_string(dir.join(TOKEN_FILE)).is_ok_and(|t| !t.trim().is_empty()));
        let before = app.s.revision;

        let (cli_dir, save_in, save_out) = (dir.clone(), inside.join("a.anicraft"), outside.join("a.anicraft"));
        let (calls, stranger) = while_drawing(&mut app, &ctx, move || {
            let addr: std::net::SocketAddr = format!("127.0.0.1:{}", connection.port).parse().unwrap();
            let stranger = craft_automation::client::ControlClient::connect_challenged(addr, &"0".repeat(64)).is_err();
            let mut cli = live(&cli_dir, true, None);
            let mut run = |name: &str, args: Value| cli.call(name, &args).unwrap_or_else(|e| json!({"protocol error": e}));
            let save = |path: &PathBuf| json!({"command": "file.save_as", "params": {"path": path, "confirm": true}});
            let calls = [
                run("anicraft_run", json!({"command": "draw.rect", "params": {"x": 10, "y": 10, "w": 40, "h": 30}})),
                run("anicraft_run", save(&save_out)),
                run("anicraft_run", save(&save_in)),
                run("agent_folders", json!({})),
            ];
            (calls, stranger)
        });
        let [edit, outside_save, inside_save, folders] = calls;
        assert!(stranger, "a client without the window's token signed in");
        assert_eq!(edit["isError"], false, "{edit}");
        assert!(app.s.revision > before && app.s.history().undo_len() >= 1, "the edit is in the window's document and undoes");
        assert_eq!(outside_save["isError"], true, "saved outside the agent folder: {outside_save}");
        assert!(said(&outside_save).contains("automation write root"), "{outside_save}");
        assert!(!outside.join("a.anicraft").exists(), "a file landed outside the agent folder");
        assert_eq!(inside_save["isError"], false, "{inside_save}");
        assert!(inside.join("a.anicraft").exists());
        let answer: Value = serde_json::from_str(&said(&folders)).unwrap_or_default();
        assert!(answer["write_folder"].as_str().is_some_and(|f| Path::new(f).ends_with("Agents")), "{folders}");
        // The person's own work in the window is not limited.
        assert!(app.s.execute("file.save_as", &json!({"path": outside.join("mine.anicraft"), "confirm": true})).is_ok());
        super::finish(&mut app);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// With the window covered no frame is painted, but eframe still runs the app's logic
    /// when a repaint was asked for: an assistant's edit lands through that alone, instead
    /// of waiting out its 60 seconds unapplied (#1096).
    #[test]
    fn an_edit_lands_through_the_background_tick_without_a_frame() {
        let dir = folder("covered");
        let file = dir.join("control.json");
        let ctx = egui::Context::default();
        let mut app = crate::app::App::with_context(&ctx, anicraft_engine::Session::default(), Some(PathBuf::from("unused.png")));
        super::start_at(&mut app, &ctx, 0, Some(file.clone()));
        let port = super::port(&app).expect("the port is open");
        let before = app.s.revision;
        let client = std::thread::spawn(move || {
            let addr = anicraft_cli::control::parse_bridge_target(&port.to_string()).unwrap();
            let mut bridge = anicraft_cli::control::Bridge::with_token_file(addr, Some(file));
            bridge.call_tool("anicraft_run", &serde_json::json!({"command": "draw.rect", "params": {"x": 10, "y": 10, "w": 40, "h": 30}}))
        });
        // Only the logic tick runs, as while the window is covered: no frame is drawn.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !client.is_finished() && std::time::Instant::now() < deadline {
            app.background_tick(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let edit = client.join().unwrap();
        assert!(edit.is_ok(), "{edit:?}");
        assert!(app.s.revision > before, "the rectangle is in the document");
        super::finish(&mut app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An agent's edit still queued (a drag held it back) when the switch turns agents off is
    /// refused unrun; a control port's call queued with it still runs.
    #[test]
    fn queued_agent_calls_do_not_run_once_the_switch_turns_off() {
        use anicraft_cli::control::{Reply, Request};
        let ctx = egui::Context::default();
        let dir = folder("queued");
        let mut app = window(&ctx, &dir, AgentSwitch::fixed(true, false));
        let call = |agent: bool| {
            let (tx, rx) = std::sync::mpsc::channel();
            let reply: Reply = Box::new(move |result| {
                let _ = tx.send(result);
            });
            let args = json!({"command": "draw.rect", "params": {"x": 1, "y": 1, "w": 9, "h": 9}});
            let roots = std::sync::Arc::new(anicraft_engine::access::Roots::none());
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
            let req = Request::new("anicraft_run".into(), args, roots, deadline, reply);
            (if agent { req.from_agent() } else { req }, rx)
        };
        let ((agent, agent_answer), (port, port_answer)) = (call(true), call(false));
        let r = app.remote.as_mut().unwrap();
        r.waiting.push_back(agent);
        r.waiting.push_back(port);
        super::poll(&mut app, &ctx);
        let refused = agent_answer.try_recv();
        assert!(refused.as_ref().is_ok_and(|r| r.as_ref().is_err_and(|e| e.contains("turned off"))), "{refused:?}");
        assert!(port_answer.try_recv().is_ok_and(|r| r.is_ok()), "the control port's call was dropped");
        assert_eq!(app.s.history().undo_len(), 1, "only the control port's edit ran");
        super::finish(&mut app);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A long stroke still being traced was drawn before an assistant's call, so it
    /// lands first, on the frame it was drawn on: a call that moves the playhead
    /// must not leave it to paint on the new frame when its trace finishes.
    #[test]
    fn a_waiting_stroke_lands_before_a_remote_call_moves_the_playhead() {
        use anicraft_cli::control::{Reply, Request};
        use anicraft_engine::cmds_brush::{PaintMode, stroke_request};
        use anicraft_engine::geom::Vec2;
        let ctx = egui::Context::default();
        let dir = folder("stroke-order");
        let mut app = window(&ctx, &dir, AgentSwitch::fixed(true, false));
        app.s.style.object_drawing = true;
        // A blank keyframe to move to: the stroke belongs on the first frame.
        app.run("timeline.insert_blank_keyframe", json!({"frame": 2})).unwrap();
        let samples: Vec<_> = (0..crate::ink::DEFER_SAMPLES).map(|x| (Vec2::new(x as f32, 30.0), None)).collect();
        let params = json!({"points": crate::brushtool::points(&samples), "object": true});
        assert!(crate::ink::defer(&mut app, &ctx, &samples, &params, PaintMode::Normal), "the stroke waits for its trace");
        // Hold the trace back, then let it finish while the call is being run: only
        // waiting for it (rather than polling) lands the stroke before the call.
        let sender = crate::ink::control_trace_for_tests(app.ink.last_mut().unwrap());
        let request = stroke_request(&app.s, &params).unwrap();
        let trace = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            let _ = sender.send(request.prepare());
        });
        let (tx, answer) = std::sync::mpsc::channel();
        let reply: Reply = Box::new(move |result| {
            let _ = tx.send(result);
        });
        let args = json!({"command": "timeline.goto", "params": {"frame": 2}});
        let roots = std::sync::Arc::new(anicraft_engine::access::Roots::none());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        app.remote.as_mut().unwrap().waiting.push_back(Request::new("anicraft_run".into(), args, roots, deadline, reply));
        assert!(super::poll(&mut app, &ctx), "the call ran");
        trace.join().unwrap();
        assert!(answer.try_recv().is_ok_and(|r| r.is_ok()), "the playhead moved");
        assert!(app.ink.is_empty(), "the stroke landed before the call, not after it");
        assert_eq!(app.s.frame, 2);
        assert!(app.s.visible_elements().is_empty(), "nothing painted on the blank keyframe");
        app.s.execute("timeline.goto", &json!({"frame": 0})).unwrap();
        assert_eq!(app.s.visible_elements().len(), 1, "the stroke is on the frame it was drawn on");
        super::finish(&mut app);
        let _ = std::fs::remove_dir_all(dir);
    }
}

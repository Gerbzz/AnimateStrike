//! Agents in the open window (docs/mcp.md): plain `anicraft-cli mcp` while agents may use
//! AniCraft.
//!
//! Without the suite's `AI-MCP` flag, AniCraft's own consent decides (Preferences › Agents › Let AI
//! agents use this window, saved as [`CONNECT_AGENTS`] in [`SETTINGS_FILE`]); with the flag, the ArtCraft
//! Launcher's switch (craft-libs' `agents_allowed`). While agents may, the window serves them on
//! loopback and publishes where in the settings folder (craft-libs' `AgentLink`, `src/agents.rs`
//! in the shell). Before every tool call the shared live client ([`Live`]) reads that file and
//! sends the call to the window, signed in with the challenge handshake; while AniCraft is closed
//! it follows the closed-app choice (start AniCraft, work headless, or say so). Otherwise the
//! calls run headless inside the automation roots given on the command line.
//!
//! AniCraft supplies only its own parts: the settings file ([`SETTINGS_FILE`]), its window client
//! ([`WindowLink`], AniCraft's `tools.call` over the shared control client) and its headless
//! session ([`mcp::Headless`]).

use crate::mcp::{self, Backend};
use anicraft_engine::Session;
use anicraft_engine::access::Roots;
use craft_automation::client::ControlClient;
use craft_control::agents::{
    AgentSettings, Consent, HeadlessFolders, Live, LiveConfig, Route, WhenAppClosed, Window, agents_allowed, launcher, launcher_allows, mcp_flag,
};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// AniCraft's id in the ArtCraft Launcher's catalog: the launcher's switch names it.
pub const APP_ID: &str = "anicraft";
/// AniCraft's name in messages and its default agent folder (`Documents/ArtCraft/Agents/AniCraft`).
pub const APP_NAME: &str = "AnimateStrike";
/// The agent settings in the settings folder: the control port, the folders agents may open
/// from and save to, and the closed-app choice (`craft_control::agents::AgentSettings`, camelCase).
pub const SETTINGS_FILE: &str = "agents.json";
/// The largest settings file read; the settings are a few lines.
const MAX_SETTINGS: u64 = 64 * 1024;

/// AniCraft's own consent in [`SETTINGS_FILE`], beside the shared settings: without the suite's
/// `AI-MCP` flag, agents may use the open window while it is on (off by default).
pub const CONNECT_AGENTS: &str = "connectAgents";

/// What [`SETTINGS_FILE`] holds for AniCraft.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedAgents {
    /// The shared agent settings.
    pub settings: AgentSettings,
    /// AniCraft's own consent ([`CONNECT_AGENTS`]), which counts without the `AI-MCP` flag.
    pub connect_agents: bool,
    /// Why the file couldn't be used; agents stay out then.
    pub problem: Option<String>,
}

impl SavedAgents {
    /// Let AI agents use this window as the Preferences show it without the flag: AniCraft's own consent,
    /// with the shared `allowAgentControl` not turned off.
    pub fn allows(&self) -> bool {
        self.connect_agents && self.settings.allow_agent_control
    }
}

/// The text of the settings file in `dir`; `None` when there is none.
fn read_settings_text(dir: &Path) -> Result<Option<String>, String> {
    let mut text = String::new();
    match std::fs::File::open(dir.join(SETTINGS_FILE)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
        Ok(file) => {
            let n = file.take(MAX_SETTINGS + 1).read_to_string(&mut text).map_err(|e| e.to_string())?;
            if n as u64 > MAX_SETTINGS { Err(format!("longer than {} KiB", MAX_SETTINGS / 1024)) } else { Ok(Some(text)) }
        }
    }
}

/// The agent settings saved in `dir`. No file is the defaults. A file that can't be read or isn't
/// the settings keeps agents out (`allowAgentControl` and [`CONNECT_AGENTS`] off), so a damaged
/// file never lets them in where the person had turned it off; the problem says why.
pub fn read_saved(dir: &Path) -> SavedAgents {
    let parsed = read_settings_text(dir).and_then(|text| {
        let Some(text) = text else { return Ok(SavedAgents::default()) };
        let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        let settings = serde_json::from_value::<AgentSettings>(value.clone()).map_err(|e| e.to_string())?;
        let connect_agents = match value.get(CONNECT_AGENTS) {
            None => false,
            Some(v) => v.as_bool().ok_or_else(|| format!("{CONNECT_AGENTS} is not true or false"))?,
        };
        Ok(SavedAgents { settings, connect_agents, problem: None })
    });
    parsed.unwrap_or_else(|e| {
        let mut closed = AgentSettings::default();
        closed.allow_agent_control = false;
        let problem = format!("{}: {e}; agents can't connect until it is fixed", dir.join(SETTINGS_FILE).display());
        SavedAgents { settings: closed, connect_agents: false, problem: Some(problem) }
    })
}

/// [`read_saved`]'s shared settings and problem.
pub fn read_settings(dir: &Path) -> (AgentSettings, Option<String>) {
    let saved = read_saved(dir);
    (saved.settings, saved.problem)
}

/// Saves Let AI agents use this window in `dir`: on turns on AniCraft's own consent and the shared
/// `allowAgentControl`; off turns off only the consent. The file's other settings stay; a damaged
/// file is left alone and the error says why.
pub fn save_connect_agents(dir: &Path, on: bool) -> Result<(), String> {
    let path = dir.join(SETTINGS_FILE);
    let mut value = match read_settings_text(dir).map_err(|e| format!("{}: {e}", path.display()))? {
        None => json!({}),
        Some(text) => serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).map_err(|e| format!("{}: {e}", path.display()))?,
    };
    let Some(map) = value.as_object_mut() else { return Err(format!("{}: not the agent settings", path.display())) };
    map.insert(CONNECT_AGENTS.into(), Value::Bool(on));
    if on {
        map.insert("allowAgentControl".into(), Value::Bool(true));
    }
    // What is written must read back as the settings, or Preferences would show the old state
    // with no error: a value of the wrong kind or a file grown past the limit is refused here
    // and the file stays as it was.
    serde_json::from_value::<AgentSettings>(value.clone()).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
    if text.len() as u64 > MAX_SETTINGS {
        return Err(format!("{}: would be longer than {} KiB", path.display(), MAX_SETTINGS / 1024));
    }
    let temp = dir.join(format!("{SETTINGS_FILE}.tmp"));
    std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&temp, text)).and_then(|()| std::fs::rename(&temp, &path)).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        format!("{}: {e}", path.display())
    })
}

/// What the person allows now, read from AniCraft's settings folder before every call: with the
/// `AI-MCP` flag, the launcher's switch; without it, Let AI agents use this window (AniCraft's own consent).
pub fn consent_now(dir: &Path) -> Consent {
    consent_in(dir, mcp_flag(), launcher_allows(APP_ID))
}

/// [`consent_now`] with the `AI-MCP` flag and the launcher's switch given.
pub fn consent_in(dir: &Path, mcp_flag: bool, launcher: bool) -> Consent {
    let saved = read_saved(dir);
    Consent::new(agents_allowed(mcp_flag, launcher, saved.allows()), saved.settings)
}

/// Whether plain `mcp` serves the open window, read once when it starts: the `AI-MCP` flag is on
/// (the launcher's switch then decides each call), or Let AI agents use this window is saved on in `dir`.
pub fn agents_may_be_on(dir: Option<&Path>) -> bool {
    mcp_flag() || dir.is_some_and(|d| read_saved(d).allows())
}

/// AniCraft's client for its open window: its `tools.call` over the shared control client, signed
/// in with the challenge handshake, so nothing derived from the token reaches a program that took
/// the port of a window that closed.
#[derive(Clone)]
pub struct WindowLink(Rc<WindowConn>);

pub struct WindowConn {
    addr: std::net::SocketAddr,
    token: String,
    client: RefCell<Option<ControlClient>>,
}

impl WindowLink {
    /// A client for `window`; it signs in on its first call.
    pub fn new(window: &Window) -> Result<WindowLink, String> {
        let addr = window.addr().parse().map_err(|e| format!("{}: {e}", window.addr()))?;
        Ok(WindowLink(Rc::new(WindowConn { addr, token: window.token.clone(), client: RefCell::new(None) })))
    }

    /// Runs one tool in the window. A call whose answer was lost is never sent again (it may have
    /// run); the next call signs in again.
    pub fn call(&self, name: &str, args: &Value) -> Result<Value, String> {
        let conn = &self.0;
        let mut client = conn.client.borrow_mut();
        if !client.as_ref().is_some_and(ControlClient::is_usable) {
            *client = None;
            let fresh = ControlClient::connect_challenged(conn.addr, &conn.token).map_err(|e| e.to_string());
            match fresh {
                Ok(c) => *client = Some(c),
                Err(e) => return Ok(mcp::text_result(&Value::String(format!("Couldn't reach the AnimateStrike window: {e}. Try again.")), true)),
            }
        }
        let Some(c) = client.as_mut() else {
            return Ok(mcp::text_result(&Value::String("Couldn't reach the AnimateStrike window. Try again.".into()), true));
        };
        match c.call("tools.call", json!({"name": name, "arguments": args})) {
            Ok(result) => Ok(result),
            Err(e) if c.is_broken() => {
                let what =
                    if mcp::tool_changes_document(name) { " It may have been made: check with anicraft_document before trying again." } else { "" };
                Ok(mcp::text_result(&Value::String(format!("The connection to AnimateStrike broke ({e}).{what}")), true))
            }
            Err(e) => Err(e),
        }
    }
}

/// A headless session inside the given folders, shared by the calls that route to it.
pub type HeadlessLink = Rc<RefCell<mcp::Headless>>;

/// A headless session for `folders`: no folder for a direction allows nothing that way.
pub fn headless(folders: &HeadlessFolders) -> Result<HeadlessLink, String> {
    let roots = Roots::new(&folders.read, folders.write.as_deref())?;
    Ok(Rc::new(RefCell::new(mcp::Headless { session: Session::default(), roots: Arc::new(roots) })))
}

/// The live client's settings for AniCraft with its settings in `dir`: `consent` says whether
/// agents may use it ([`consent_now`] outside tests); `read_roots` and `write_root` (the CLI's
/// automation roots) replace the agent folders for a headless session.
pub fn config(
    dir: PathBuf,
    consent: impl Fn(&Path) -> Consent + Send + Sync + 'static,
    when_closed: Option<WhenAppClosed>,
    read_roots: Vec<PathBuf>,
    write_root: Option<PathBuf>,
) -> LiveConfig<WindowLink, HeadlessLink> {
    let mut cfg = LiveConfig::new(APP_NAME, dir, consent, WindowLink::new, headless);
    cfg.when_closed = when_closed;
    cfg.read_roots = read_roots;
    cfg.write_root = write_root;
    cfg.launch = std::env::current_exe().ok().and_then(|exe| launcher(&exe, "anicraft"));
    cfg
}

/// What plain `mcp` serves: each call goes where [`Live`] sends it.
pub struct LiveBackend {
    live: Live<WindowLink, HeadlessLink>,
}

impl LiveBackend {
    pub fn new(cfg: LiveConfig<WindowLink, HeadlessLink>) -> LiveBackend {
        LiveBackend { live: Live::new(cfg) }
    }
}

/// The live server's instructions: the open window while agents may use it, otherwise a session
/// of its own.
pub const LIVE_INSTRUCTIONS: &str = "AnimateStrike is a 2D animation studio. While the person lets AI agents use AnimateStrike, \
these tools act on the AnimateStrike window the person has open: every edit appears there immediately \
and can be undone with Ctrl+Z (or edit.undo). Otherwise they act on a document of their own, without a window. Every edit \
is a command: call anicraft_commands to find one (filter by words such as 'tween' or 'export'), then anicraft_run with its \
id and params, or anicraft_run_script for several in order. Frames in params are 0-based. Commands act on the current \
scene, layer, frame and selection, which anicraft_document reports (the person may change them between your calls). Use \
anicraft_render to see a frame. Commands that would lose work or replace a file refuse until params include \"confirm\": \
true; ask the person before confirming. Files can be opened and saved only inside the agent folders: agent_folders says \
which they are, and an error names them.";

impl Backend for LiveBackend {
    fn instructions(&self) -> &'static str {
        LIVE_INSTRUCTIONS
    }
    fn call(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        match self.live.resolve() {
            Err(e) => Ok(mcp::text_result(&Value::String(e), true)),
            Ok(Route::Window(window)) => window.call(name, args),
            Ok(Route::Headless(session)) => session.borrow_mut().call(name, args),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No settings file is the defaults; one that can't be used keeps agents out and says why,
    /// so a damaged file never lets them in where the person had turned them off.
    #[test]
    fn a_damaged_settings_file_keeps_agents_out() {
        let dir = std::env::temp_dir().join(format!("anicraft-agent-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (none, problem) = read_settings(&dir);
        assert!(none.allow_agent_control && problem.is_none());
        std::fs::write(dir.join(SETTINGS_FILE), r#"{"allowAgentControl": false, "controlPort": 4"#).unwrap();
        let (damaged, problem) = read_settings(&dir);
        assert!(!damaged.allow_agent_control && problem.is_some_and(|p| p.contains(SETTINGS_FILE)));
        std::fs::write(dir.join(SETTINGS_FILE), r#"{"writeRoot": "/somewhere"}"#).unwrap();
        let (saved, problem) = read_settings(&dir);
        assert!(saved.allow_agent_control && saved.write_root == "/somewhere" && problem.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// AniCraft's own consent is off until the person turns it on: a file without
    /// `connectAgents` (one the launcher or an older AniCraft wrote) keeps agents out of the
    /// window, whatever else it holds; saving it on lets them in.
    #[test]
    fn a_missing_consent_is_off() {
        let dir = std::env::temp_dir().join(format!("anicraft-agent-consent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!read_saved(&dir).allows());
        std::fs::write(dir.join(SETTINGS_FILE), r#"{"controlPort": 9878, "allowAgentControl": true}"#).unwrap();
        assert!(!read_saved(&dir).allows() && !consent_in(&dir, false, false).allowed);
        save_connect_agents(&dir, true).unwrap();
        assert!(read_saved(&dir).allows() && consent_in(&dir, false, false).allowed);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Saving the consent refuses a file it would leave unreadable, and leaves it as it was.
    #[test]
    fn saving_the_consent_keeps_a_file_it_cannot_fix() {
        let dir = std::env::temp_dir().join(format!("anicraft-agent-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let wrong_kind = r#"{"controlPort": "bad"}"#;
        std::fs::write(dir.join(SETTINGS_FILE), wrong_kind).unwrap();
        assert!(save_connect_agents(&dir, true).is_err());
        assert_eq!(std::fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap(), wrong_kind);
        // Compact on disk, but past the limit once written out again.
        let grows = format!(r#"{{"other": [{}]}}"#, ["0"; 20_000].join(","));
        assert!(grows.len() as u64 <= MAX_SETTINGS);
        std::fs::write(dir.join(SETTINGS_FILE), &grows).unwrap();
        assert!(save_connect_agents(&dir, true).is_err());
        assert_eq!(std::fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap(), grows);
        let _ = std::fs::remove_dir_all(dir);
    }
}

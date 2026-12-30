//! `serve` and `mcp` speak a protocol on stdio: nothing else is written to stdout, and `mcp`
//! refuses to start without its roots (AGENTS.md rule 18).

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::{invoke, workdir};

fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_anicraft-cli"))
}

/// Feeds `input` to the binary and returns its exit code, stdout and stderr.
fn talk(args: &[&str], input: &str) -> (i32, String, String) {
    let mut child = binary().args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let got = child.wait_with_output().unwrap();
    (got.status.code().unwrap(), String::from_utf8(got.stdout).unwrap(), String::from_utf8(got.stderr).unwrap())
}

#[test]
fn serve_writes_only_json_lines_to_stdout() {
    let (code, out, err) = talk(&["serve", "--sample"], "{\"id\":1,\"cmd\":\"edit.select_all\"}\n{\"cmd\":\"quit\"}\n");
    assert_eq!((code, err.as_str()), (0, ""));
    let lines: Vec<Value> = out.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines[0]["ready"], true);
    assert_eq!(lines[1]["ok"], true);
    assert_eq!(lines.last().unwrap()["bye"], true);
}

#[test]
fn serve_ends_quietly_when_stdin_closes() {
    let (code, out, err) = talk(&["serve"], "");
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(out.lines().count(), 1, "only the ready line: {out}");
}

#[test]
fn mcp_answers_on_stdout_inside_its_roots() {
    let dir = workdir("mcp");
    let root = dir.to_str().unwrap();
    let init = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{},\"clientInfo\":{\"name\":\"t\",\"version\":\"1\"}}}\n";
    let (code, out, err) = talk(&["mcp", "--sample", "--automation-read-root", root, &format!("--automation-write-root={root}")], init);
    assert_eq!((code, err.as_str()), (0, ""));
    let reply: Value = serde_json::from_str(out.lines().next().unwrap()).unwrap();
    assert_eq!(reply["id"], 1, "{out}");
    assert!(out.lines().all(|l| serde_json::from_str::<Value>(l).is_ok()), "stdout holds JSON-RPC only: {out}");
}

/// The binary with the suite's AI-MCP flag `on` or off and the launcher's app list, the settings
/// folder and the home folder in `dir`, so nothing on this computer decides.
fn isolated(dir: &std::path::Path, on: bool) -> Command {
    let mut c = binary();
    c.env("CRAFT_FLAGS", if on { "AI-MCP" } else { "-AI-MCP" }).env("CRAFT_MCP_DIR", dir.join("mcp"));
    c.env("APPDATA", dir).env("XDG_CONFIG_HOME", dir).env("HOME", dir);
    c
}

/// AGENTS.md rule 18: `mcp` refuses to start without both roots, bridge or not, with the usage
/// exit code, before it opens anything; a root that is not a folder stops the start too. Only
/// plain `mcp` with AI agents on goes without them (below).
#[test]
fn mcp_refuses_to_start_without_both_automation_roots() {
    let dir = workdir("mcp-roots");
    let (work, file) = (dir.to_str().unwrap().to_owned(), dir.join("f.json"));
    std::fs::write(&file, "{}").unwrap();
    let file = file.to_str().unwrap();
    // Without the AI-MCP flag, plain `mcp` needs them as ever.
    let got = isolated(&dir, false).arg("mcp").stdin(Stdio::null()).output().unwrap();
    assert_eq!((got.status.code(), got.stdout.len()), (Some(2), 0), "{}", String::from_utf8_lossy(&got.stderr));
    assert!(String::from_utf8_lossy(&got.stderr).contains("--automation-"));
    for argv in [
        vec!["mcp", "--headless"],
        vec!["mcp", "--sample"],
        vec!["mcp", "no-such-file.anicraft"],
        vec!["mcp", "--bridge", "9878"],
        vec!["mcp", "--automation-read-root", &work],
        vec!["mcp", "--automation-write-root", &work],
        vec!["mcp", "--bridge", "9878", "--automation-write-root", &work],
        vec!["mcp", "--automation-read-root", &work, "--automation-write-root", &work, "--automation-write-root", &work],
        vec!["mcp", "--automation-read-root", "", "--automation-write-root", &work],
        vec!["mcp", "--automation-read-root", &work, "--automation-write-root"],
        vec!["mcp", "--automation-read-root=", &format!("--automation-write-root={work}")],
        vec!["serve", "--automation-read-root", &work],
        vec!["serve", "--automation-write-root", &work],
    ] {
        let got = invoke(argv.iter().copied());
        assert_eq!((got.code, got.out.as_str()), (2, ""), "{argv:?}: {}", got.err);
        assert!(got.err.contains("--automation-"), "{argv:?}: {}", got.err);
    }
    let missing = dir.join("nowhere");
    let got = invoke(["mcp", "--automation-read-root", missing.to_str().unwrap(), "--automation-write-root", &work]);
    assert!(got.code == 2 && got.err.starts_with("error: ") && got.err.contains("nowhere"), "{}", got.err);
    let got = invoke(["serve", "--automation-read-root", &work, "--automation-write-root", file]);
    assert_eq!(got.code, 2, "{}", got.err);
    // The help says so.
    let help = invoke(["mcp", "--help"]).out;
    assert!(help.contains("--automation-read-root") && help.contains("--automation-write-root") && help.contains("required"), "{help}");
}

/// `--bridge` takes a port; a bad one is a usage error before anything connects.
#[test]
fn a_bad_bridge_port_is_a_usage_error() {
    let dir = workdir("bridge");
    let root = dir.to_str().unwrap();
    for target in ["nope", "0", "70000", ""] {
        let got = invoke(["mcp", "--bridge", target, "--automation-read-root", root, "--automation-write-root", root]);
        assert_eq!((got.code, got.out.as_str()), (2, ""), "{target:?}: {}", got.err);
    }
    // A bridge acts on a window: no file, no plug-ins.
    let got = invoke(["mcp", "--bridge", "9878", "--sample", "--automation-read-root", root, "--automation-write-root", root]);
    assert_eq!(got.code, 2, "{}", got.err);
    let got = invoke(["mcp", "--bridge", "9878", "--plugins", root, "--automation-read-root", root, "--automation-write-root", root]);
    assert_eq!(got.code, 2, "{}", got.err);
}

/// The Nightly window's launch arguments belong to the desktop app.
#[test]
fn the_nightly_launch_protocol_is_refused() {
    for argv in [vec!["--launch-profile", "nightly-v1", "info", "--sample"], vec!["info", "--sample", "--profile-root=/x"]] {
        let got = invoke(argv.iter().copied());
        assert_eq!((got.code, got.out.as_str()), (2, ""), "{argv:?}");
        assert!(got.err.contains("belong to the AnimateStrike Nightly window"), "{}", got.err);
    }
}

/// `serve` with roots keeps the commands inside them, and says so in the reply.
#[test]
fn serve_with_roots_refuses_a_write_outside_them() {
    let dir = workdir("serve-roots");
    let (work, out) = (dir.join("work"), dir.join("out"));
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&out).unwrap();
    let request = |path: &std::path::Path| {
        format!("{{\"id\":1,\"cmd\":\"file.save_as\",\"params\":{{\"path\":{}}}}}\n", serde_json::json!(path.to_str().unwrap()))
    };
    let input = format!("{}{}{{\"cmd\":\"quit\"}}\n", request(&work.join("no.anicraft")), request(&out.join("yes.anicraft")));
    let (code, stdout, err) =
        talk(&["serve", "--sample", "--automation-read-root", work.to_str().unwrap(), "--automation-write-root", out.to_str().unwrap()], &input);
    assert_eq!((code, err.as_str()), (0, ""));
    let lines: Vec<Value> = stdout.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines[1]["ok"], false, "{stdout}");
    assert!(lines[1]["error"].as_str().unwrap().contains("automation write root"), "{stdout}");
    assert_eq!(lines[2]["ok"], true, "{stdout}");
    assert!(out.join("yes.anicraft").exists() && !work.join("no.anicraft").exists());
}

/// `mcp --bridge` starts without the app and answers on stdout; a call says how to start it.
/// stderr says once that `--bridge` is deprecated, and nothing else.
#[test]
fn the_bridge_answers_without_the_app() {
    let dir = workdir("bridge-down");
    let root = dir.to_str().unwrap();
    // A port nothing listens on: bound, then released.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port().to_string();
    let init = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{},\"clientInfo\":{\"name\":\"t\",\"version\":\"1\"}}}\n";
    let (code, out, err) = talk(&["mcp", "--bridge", &port, "--automation-read-root", root, "--automation-write-root", root], init);
    assert_eq!(code, 0, "{out}");
    assert!(err.lines().count() == 1 && err.contains("deprecated"), "{err}");
    let reply: Value = serde_json::from_str(out.lines().next().unwrap()).unwrap();
    assert_eq!(reply["id"], 1, "{out}");
}

/// What the launcher's gateway runs: plain `mcp`, no roots. With AI agents on but the switch not
/// naming AniCraft it starts and works on a document of its own, which may open and save no file;
/// `--headless` still needs both roots.
#[test]
fn plain_mcp_with_ai_agents_on_starts_without_roots_and_touches_no_file() {
    let dir = workdir("mcp-gateway");
    let target = dir.join("out.anicraft");
    let requests = [
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
        serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "anicraft_run", "arguments": {"command": "draw.rect", "params": {"x": 1, "y": 1, "w": 9, "h": 9}}}}),
        serde_json::json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "anicraft_run", "arguments": {"command": "file.save_as", "params": {"path": target, "confirm": true}}}}),
    ];
    let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
    let mut child = isolated(&dir, true).arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let got = child.wait_with_output().unwrap();
    let out = String::from_utf8(got.stdout).unwrap();
    assert_eq!(got.status.code(), Some(0), "{}", String::from_utf8_lossy(&got.stderr));
    let replies: Vec<Value> = out.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(replies.len(), 3, "{out}");
    assert_eq!(replies[1]["result"]["isError"], false, "{out}");
    assert_eq!(replies[2]["result"]["isError"], true, "saved without a root: {out}");
    assert!(!target.exists());
    let got = isolated(&dir, true).args(["mcp", "--headless"]).stdin(Stdio::null()).output().unwrap();
    assert_eq!(got.status.code(), Some(2), "{}", String::from_utf8_lossy(&got.stderr));
}

/// AnimateStrike's settings folder for a binary run with [`isolated`] in `dir`.
fn settings_dir(dir: &std::path::Path) -> std::path::PathBuf {
    if cfg!(windows) {
        dir.join("AnimateStrike")
    } else if cfg!(target_os = "macos") {
        dir.join("Library").join("Application Support").join("AnimateStrike")
    } else {
        dir.join("animatestrike")
    }
}

/// Without the AI-MCP flag, Let AI agents use this window saved on in AniCraft lets plain `mcp` start
/// without roots and serve the open window: with AniCraft closed (and the closed-app choice
/// "say so") a call says AniCraft isn't running, rather than the start being refused.
#[test]
fn plain_mcp_without_the_flag_serves_the_window_once_agents_are_on_in_anicraft() {
    let dir = workdir("mcp-own-consent");
    let settings = settings_dir(&dir);
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(settings.join("agents.json"), r#"{"connectAgents": true, "whenAppClosed": "error"}"#).unwrap();
    let requests = [
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
        serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "anicraft_document", "arguments": {}}}),
    ];
    let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
    let mut child = isolated(&dir, false).arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let got = child.wait_with_output().unwrap();
    let out = String::from_utf8(got.stdout).unwrap();
    assert_eq!(got.status.code(), Some(0), "{}", String::from_utf8_lossy(&got.stderr));
    let replies: Vec<Value> = out.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let call = replies.iter().find(|r| r["id"] == 2).cloned().unwrap_or_default();
    assert_eq!(call["result"]["isError"], true, "{out}");
    assert!(call["result"]["content"][0]["text"].as_str().is_some_and(|t| t.contains("isn't running")), "{out}");
    // Turned off again, plain `mcp` needs both roots as before.
    std::fs::write(settings.join("agents.json"), r#"{"connectAgents": false}"#).unwrap();
    let got = isolated(&dir, false).arg("mcp").stdin(Stdio::null()).output().unwrap();
    assert_eq!(got.status.code(), Some(2), "{}", String::from_utf8_lossy(&got.stderr));
}

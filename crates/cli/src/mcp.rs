//! `anicraft-cli mcp`: a Model Context Protocol server on stdin/stdout.
//!
//! The transport is MCP's stdio transport: JSON-RPC 2.0 messages, one per line. AI assistants
//! (any MCP client) get a handful of tools over the engine's command registry rather than one
//! tool per command: list the commands, run one or a batch, read the document, and look at a
//! frame as a picture. Everything still goes through `Session::execute`, so undo, validation
//! and the confirmation tiers (ADR 0004: `"confirm": true` before irreversible loss) apply to
//! an assistant exactly as to the app.
//!
//! The same tools drive the desktop app live (ADR 0104): the app runs [`call_tool`] on its own
//! session for requests from its control port, and `anicraft-cli mcp --bridge <port>` is this
//! server with a [`Backend`] that forwards each tool call there (`crate::control`).
//!
//! An assistant's commands touch files inside the automation roots only (ADR 0124): the
//! server refuses to start without `--automation-read-root` and `--automation-write-root`
//! ([`Headless`]), and the bridge sends its roots with every call for the app to apply.

use anicraft_engine::access::Roots;
use anicraft_engine::{Session, commands};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::sync::Arc;

/// Protocol revisions this server speaks, newest first.
const PROTOCOLS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// Longest edge of a frame picture, in pixels (keeps replies small).
const MAX_PICTURE_EDGE: f32 = 2048.0;

/// Most steps in one `anicraft_run_script` call.
const MAX_STEPS: usize = 10_000;

/// The headless server's instructions (an in-process document no one sees).
pub const INSTRUCTIONS: &str = "AnimateStrike is a 2D animation studio. Every edit is a command: call \
anicraft_commands to find one (filter by words such as 'tween' or 'export'), then anicraft_run \
with its id and params, or anicraft_run_script for several in order. Frames in params are \
0-based. Commands act on the current scene, layer, frame and selection, which anicraft_document \
reports. Use anicraft_render to see a frame. Edits can be undone with edit.undo. Commands that \
would lose work or replace a file refuse until params include \"confirm\": true; ask the person \
before confirming. Files can be read only inside the automation read root and written only inside the \
automation write root the person gave this server; an error names them.";

/// The tools, as `tools/list` returns them. The desktop app's control port lists the same.
pub fn tools() -> Value {
    let tools = own_tools();
    #[cfg(not(target_arch = "wasm32"))]
    let tools = with_folders_tool(tools);
    tools
}

/// `tools` with `agent_folders` (craft-control's entry) last.
#[cfg(not(target_arch = "wasm32"))]
fn with_folders_tool(mut tools: Value) -> Value {
    if let Value::Array(list) = &mut tools {
        let mut folders = craft_control::agents::folders_tool();
        folders["title"] = json!("Where AnimateStrike opens and saves files");
        folders["annotations"] = json!({"readOnlyHint": true, "openWorldHint": false});
        list.push(folders);
    }
    tools
}

/// [`tools`] without `agent_folders`, which needs the desktop's folder rules.
fn own_tools() -> Value {
    json!([
        {
            "name": "anicraft_commands",
            "title": "List AnimateStrike commands",
            "description": "Lists the commands anicraft_run accepts: id, label, menu, shortcut, a summary of their params, and whether they change the document. Optionally only those whose id or label contains `filter`.",
            "inputSchema": {"type": "object", "properties": {"filter": {"type": "string", "description": "Words to look for in the id or label, e.g. \"tween\" or \"export\"."}}},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "anicraft_run",
            "title": "Run an AnimateStrike command",
            "description": "Runs one command (see anicraft_commands) with its params and returns its result, plus the document revision and current frame. Commands that would lose work or replace a file need \"confirm\": true in params.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "command": {"type": "string", "description": "Command id, e.g. \"draw.rect\"."},
                    "params": {"type": "object", "description": "The command's params, e.g. {\"x\": 10, \"y\": 10, \"w\": 50, \"h\": 50}."}
                },
                "required": ["command"]
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": false}
        },
        {
            "name": "anicraft_run_script",
            "title": "Run several AnimateStrike commands",
            "description": "Runs commands in order and returns each result. Stops at the first error and says which step failed; the steps before it stay done (undo them with edit.undo).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "steps": {
                        "type": "array",
                        "items": {"type": "object", "properties": {"command": {"type": "string"}, "params": {"type": "object"}}, "required": ["command"]}
                    }
                },
                "required": ["steps"]
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": false}
        },
        {
            "name": "anicraft_document",
            "title": "Describe the document",
            "description": "The open document: stage size and frame rate, scenes, the current scene's layers and keyframes, library symbols, and the current scene, frame, layer and selection.",
            "inputSchema": {"type": "object", "properties": {}},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "anicraft_render",
            "title": "Look at a frame",
            "description": "A frame of the current scene as a PNG picture, exactly as exported. `frame` is 0-based (default: the current frame); `scale` defaults to 0.5 of the stage size.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "frame": {"type": "integer", "minimum": 0},
                    "scale": {"type": "number", "exclusiveMinimum": 0, "maximum": 4}
                }
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        }
    ])
}

/// A JSON-RPC error object.
fn error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message.into()}})
}

/// A tool result holding `v` as text (pretty JSON unless it is a string).
pub fn text_result(v: &Value, is_error: bool) -> Value {
    let text = if let Value::String(s) = v { s.clone() } else { serde_json::to_string_pretty(v).unwrap_or_default() };
    json!({"content": [{"type": "text", "text": text}], "isError": is_error})
}

/// Where tools run: a session, and how a command runs on it. The headless server uses the
/// [`Session`] itself; the desktop app runs commands through its own follow-up (the status
/// line, the view a new document resets), as for the person's own edits.
pub trait Host {
    fn session(&self) -> &Session;
    /// Runs one command; the error is the engine's message.
    fn execute(&mut self, id: &str, params: &Value) -> Result<Value, String>;
}

impl Host for Session {
    fn session(&self) -> &Session {
        self
    }
    fn execute(&mut self, id: &str, params: &Value) -> Result<Value, String> {
        Session::execute(self, id, params).map_err(|e| e.to_string())
    }
}

/// Whether a tool can change the document (the app holds these back while the person is in
/// the middle of a drag or typing, so the two edits never share an undo step).
pub fn tool_changes_document(name: &str) -> bool {
    !matches!(name, "anicraft_commands" | "anicraft_document" | "anicraft_render" | FOLDERS_TOOL)
}

/// The tool that tells an agent which folders its commands may use (craft-control's name).
#[cfg(not(target_arch = "wasm32"))]
pub use craft_control::agents::FOLDERS_TOOL;
#[cfg(target_arch = "wasm32")]
pub const FOLDERS_TOOL: &str = "agent_folders";

/// `agent_folders`' answer for the folders a call runs under: `read_folder` and `write_folder`
/// (craft-control's shape), each a path or `null`, and `read_folders` when there is more than one
/// read root. Without roots, none.
fn folders_answer(roots: Option<&Arc<Roots>>) -> Value {
    let read: Vec<String> = roots.map(|r| r.read().iter().map(|p| anicraft_engine::access::display(p)).collect()).unwrap_or_default();
    let write = roots.and_then(|r| r.write()).map(anicraft_engine::access::display);
    let mut answer = json!({"read_folder": read.first(), "write_folder": write});
    if read.len() > 1 {
        answer["read_folders"] = json!(read);
    }
    answer
}

/// Runs one tool with no automation roots: for callers that are not an agent's entry point
/// (tests, an embedding program that has already decided what may be touched).
pub fn call_tool<H: Host + ?Sized>(h: &mut H, name: &str, args: &Value) -> Result<Value, String> {
    call_tool_in(h, name, args, None)
}

/// Runs one tool. Tool failures are results with `isError` (so the assistant can read and
/// correct them); only malformed calls are protocol errors. With `roots`, each command reads
/// and writes files inside them only (ADR 0124).
pub fn call_tool_in<H: Host + ?Sized>(h: &mut H, name: &str, args: &Value, roots: Option<&Arc<Roots>>) -> Result<Value, String> {
    let run = |h: &mut H, step: &Value| -> Result<Value, String> {
        let id = step.get("command").and_then(Value::as_str).ok_or("missing \"command\"")?;
        let params = step.get("params").cloned().unwrap_or_else(|| json!({}));
        if !params.is_object() {
            return Err(format!("{id}: \"params\" must be an object"));
        }
        crate::refuse_remote_ffmpeg(id, &params).map_err(|e| format!("{id}: {e}"))?;
        crate::execute_in(roots, || h.execute(id, &params)).map_err(|e| format!("{id}: {e}"))
    };
    Ok(match name {
        "anicraft_commands" => {
            let filter = args.get("filter").and_then(Value::as_str).unwrap_or("").to_lowercase();
            let words: Vec<&str> = filter.split_whitespace().collect();
            let list: Vec<Value> = commands()
                .iter()
                .filter(|c| {
                    let hay = format!("{} {}", c.id, c.label).to_lowercase();
                    words.iter().all(|w| hay.contains(w))
                })
                .map(|c| c.to_json())
                .collect();
            text_result(&Value::Array(list), false)
        }
        "anicraft_run" => match run(h, args) {
            Ok(v) => {
                let s = h.session();
                text_result(&json!({"result": v, "revision": s.revision, "frame": s.frame, "scene": s.scene}), false)
            }
            Err(e) => text_result(&Value::String(e), true),
        },
        "anicraft_run_script" => {
            let steps = args.get("steps").and_then(Value::as_array).ok_or("\"steps\" must be an array")?;
            if steps.len() > MAX_STEPS {
                return Err(format!("at most {MAX_STEPS} steps per call"));
            }
            let mut results = Vec::with_capacity(steps.len());
            for (i, step) in steps.iter().enumerate() {
                match run(h, step) {
                    Ok(v) => results.push(v),
                    Err(e) => return Ok(text_result(&json!({"failed_step": i + 1, "error": e, "done": results}), true)),
                }
            }
            let s = h.session();
            text_result(&json!({"results": results, "revision": s.revision, "frame": s.frame}), false)
        }
        "anicraft_document" => text_result(&h.session().info(), false),
        FOLDERS_TOOL => text_result(&folders_answer(roots), false),
        "anicraft_render" => {
            let s = h.session();
            let frame = match args.get("frame") {
                None | Some(Value::Null) => s.frame,
                Some(v) => v.as_u64().and_then(|f| u32::try_from(f).ok()).ok_or("\"frame\" must be a whole number from 0")?,
            };
            if frame >= s.frame_count() {
                return Ok(text_result(&Value::String(format!("frame {frame} is past the end: the scene has {} frames (0 to {})", s.frame_count(), s.frame_count().saturating_sub(1))), true));
            }
            let stage = s.doc.stage;
            let largest = stage.width.max(stage.height).max(1) as f32;
            let scale = match args.get("scale") {
                None | Some(Value::Null) => 0.5,
                Some(v) => v.as_f64().filter(|x| x.is_finite() && *x > 0.0 && *x <= 4.0).ok_or("\"scale\" must be a number above 0, up to 4")? as f32,
            };
            let scale = scale.min(MAX_PICTURE_EDGE / largest);
            let movie_frame = s.doc.scene_start(s.scene).saturating_add(frame);
            // A frame cut short by its allowance of work is said to be (ADR 0128).
            let cut = anicraft_engine::left_out::LeftOut::default();
            let dl = cut.evaluate(&s.doc, movie_frame);
            let png = anicraft_render::render(&dl, &anicraft_render::View::stage(&s.doc, scale)).and_then(|(p, _)| p.encode_png()).map_err(|e| e.to_string())?;
            let mut caption = format!("Frame {frame} of scene {} at {:.0}% ({}×{} stage).", s.scene, scale * 100.0, stage.width, stage.height);
            if cut.any() {
                caption.push_str(" Not the whole frame: ");
                caption.push_str(anicraft_engine::left_out::WARNING);
                caption.push('.');
            }
            json!({
                "content": [
                    {"type": "image", "data": anicraft_doc::base64_encode(&png), "mimeType": "image/png"},
                    {"type": "text", "text": caption}
                ],
                "isError": false
            })
        }
        other => return Err(format!("unknown tool '{other}'")),
    })
}

/// What answers `tools/call`: the in-process session (headless), or the desktop app through
/// its control port (`--bridge`, `crate::control::Bridge`).
pub trait Backend {
    /// The `instructions` the server gives the assistant at `initialize`.
    fn instructions(&self) -> &'static str;
    /// A `tools/call` result, or the message of a protocol error (a malformed call).
    fn call(&mut self, name: &str, args: &Value) -> Result<Value, String>;
}

impl Backend for Session {
    fn instructions(&self) -> &'static str {
        INSTRUCTIONS
    }
    fn call(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        call_tool(self, name, args)
    }
}

/// What `anicraft-cli mcp` serves: a session whose commands stay inside the automation roots.
pub struct Headless {
    pub session: Session,
    pub roots: Arc<Roots>,
}

impl Backend for Headless {
    fn instructions(&self) -> &'static str {
        INSTRUCTIONS
    }
    fn call(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        call_tool_in(&mut self.session, name, args, Some(&self.roots))
    }
}

/// Answers one JSON-RPC message; `None` for notifications (and responses), which get no reply.
pub fn handle<B: Backend + ?Sized>(s: &mut B, line: &str) -> Option<Value> {
    let msg: Value = match serde_json::from_str(line.trim_start_matches('\u{feff}')) {
        Ok(v) => v,
        Err(e) => return Some(error(Value::Null, -32700, format!("parse error: {e}"))),
    };
    if !msg.is_object() {
        return Some(error(Value::Null, -32600, "expected a JSON-RPC request object"));
    }
    let method = msg.get("method").and_then(Value::as_str);
    let Some(id) = msg.get("id").cloned().filter(|v| !v.is_null()) else {
        // Notifications (`notifications/initialized`, `notifications/cancelled`) and replies to
        // requests we never send: nothing to answer.
        return None;
    };
    let Some(method) = method else { return Some(error(id, -32600, "missing \"method\"")) };
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
    let result = match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let version = PROTOCOLS.iter().find(|v| **v == asked).copied().unwrap_or(PROTOCOLS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "anicraft", "title": "AnimateStrike", "version": env!("CARGO_PKG_VERSION")},
                "instructions": s.instructions()
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else { return Some(error(id, -32602, "tools/call needs a tool \"name\"")) };
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            match s.call(name, &args) {
                Ok(v) => v,
                Err(e) => return Some(error(id, -32602, e)),
            }
        }
        other => return Some(error(id, -32601, format!("method not found: {other}"))),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// The stdio loop: one message per line in, one reply per line out, until stdin closes.
/// Nothing but protocol messages is written to `out` (logs would corrupt the stream).
pub fn serve<B: Backend + ?Sized, R: BufRead, W: Write>(s: &mut B, input: R, out: &mut W) -> std::io::Result<()> {
    let mut input = input;
    loop {
        let line = match crate::read_line(&mut input, crate::MAX_LINE)? {
            crate::Line::Eof => break,
            crate::Line::TooLong => {
                writeln!(out, "{}", json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32600, "message": "request line too long"}}))?;
                out.flush()?;
                continue;
            }
            crate::Line::Text(l) => l,
        };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = handle(s, &line) {
            writeln!(out, "{reply}")?;
            out.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(s: &mut Session, id: u64, method: &str, params: Value) -> Value {
        handle(s, &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()).unwrap()
    }

    fn tool(s: &mut Session, name: &str, args: Value) -> Value {
        call(s, 9, "tools/call", json!({"name": name, "arguments": args}))["result"].clone()
    }

    fn text(result: &Value) -> Value {
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap_or_else(|_| result["content"][0]["text"].clone())
    }

    #[test]
    fn handshake_lists_tools_and_ignores_notifications() {
        let mut s = Session::default();
        let init = call(&mut s, 1, "initialize", json!({"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}));
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26", "a version we speak is echoed");
        assert_eq!(init["result"]["serverInfo"]["name"], "anicraft");
        let newer = call(&mut s, 2, "initialize", json!({"protocolVersion": "2099-01-01"}));
        assert_eq!(newer["result"]["protocolVersion"], PROTOCOLS[0], "otherwise our newest");
        assert!(handle(&mut s, r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        assert_eq!(call(&mut s, 3, "ping", json!({}))["result"], json!({}));
        let names: Vec<String> = call(&mut s, 4, "tools/list", json!({}))["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(names, ["anicraft_commands", "anicraft_run", "anicraft_run_script", "anicraft_document", "anicraft_render", "agent_folders"]);
        // Protocol errors carry JSON-RPC codes.
        assert_eq!(call(&mut s, 5, "nope", json!({}))["error"]["code"], -32601);
        assert_eq!(handle(&mut s, "{oops").unwrap()["error"]["code"], -32700);
        assert_eq!(call(&mut s, 6, "tools/call", json!({"name": "nope"}))["error"]["code"], -32602);
    }


    /// The headless server keeps an assistant's commands inside its roots (ADR 0124), and the
    /// refusal it reads names the root.
    #[test]
    fn the_headless_server_reads_and_writes_inside_its_roots_only() {
        let r = crate::tests::Roots3::new("mcp");
        let mut h = Headless { session: Session::default(), roots: r.roots.clone() };
        let mut run = |command: &str, params: Value| {
            let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "anicraft_run", "arguments": {"command": command, "params": params}}});
            handle(&mut h, &line.to_string()).unwrap()["result"].clone()
        };
        let said = |v: &Value| v["content"][0]["text"].as_str().unwrap_or_default().to_string();
        assert_eq!(run("draw.rect", json!({"x": 1, "y": 1, "w": 9, "h": 9}))["isError"], false, "commands without files run as ever");
        let ok = run("file.save_as", json!({"path": r.path(&["out", "a.anicraft"])}));
        assert_eq!(ok["isError"], false, "{ok}");
        for (command, params, root) in [
            ("file.save_as", json!({"path": r.path(&["secret", "a.anicraft"])}), "write"),
            ("file.save_as", json!({"path": r.path(&["out", "..", "secret", "a.anicraft"])}), "write"),
            ("file.export_png", json!({"path": r.path(&["work", "f.png"])}), "write"),
            ("file.export_png", json!({"path": "f.png"}), "write"),
            ("file.open", json!({"path": r.path(&["secret", "s.json"]), "confirm": true}), "read"),
            ("macro.run", json!({"path": r.path(&["work", "..", "secret", "s.json"])}), "read"),
            ("file.open", json!({"path": r.path(&["out", "a.anicraft"]), "confirm": true}), "read"),
        ] {
            let v = run(command, params.clone());
            assert_eq!(v["isError"], true, "{command} {params}");
            let root_dir = if root == "write" { r.roots.write().unwrap().to_path_buf() } else { r.roots.read()[0].clone() };
            assert!(said(&v).contains(&format!("automation {root} root")) && said(&v).contains(&anicraft_engine::access::display(&root_dir)), "{}", said(&v));
        }
        assert!(!std::path::Path::new(&r.path(&["secret", "a.anicraft"])).exists() && !std::path::Path::new("f.png").exists());
        // The ffmpeg refusal (#497) is still the first thing checked.
        let v = run("file.export_video", json!({"path": r.path(&["out", "a.mp4"]), "ffmpeg": "/bin/sh"}));
        assert!(said(&v).contains("ANICRAFT_FFMPEG"), "{v}");
        // A script stops at the refused step.
        let line = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "anicraft_run_script", "arguments": {"steps": [
            {"command": "draw.rect", "params": {"x": 30, "y": 1, "w": 9, "h": 9}},
            {"command": "file.export_svg", "params": {"path": r.path(&["secret", "f.svg"])}}
        ]}}});
        let v = handle(&mut h, &line.to_string()).unwrap()["result"].clone();
        assert_eq!((v["isError"].clone(), text(&v)["failed_step"].clone()), (json!(true), json!(2)), "{v}");
        assert!(init_mentions_roots(&mut h));
    }

    fn init_mentions_roots(h: &mut Headless) -> bool {
        let init = handle(h, r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#).unwrap();
        init["result"]["instructions"].as_str().is_some_and(|t| t.contains("automation read root"))
    }

    #[test]
    fn mcp_refuses_a_caller_supplied_ffmpeg() {
        let mut s = Session::default();
        for r in [
            tool(&mut s, "anicraft_run", json!({"command": "file.export_video", "params": {"path": "a.mp4", "ffmpeg": "/bin/sh"}})),
            tool(&mut s, "anicraft_run_script", json!({"steps": [{"command": "file.export_video", "params": {"path": "a.mp4", "ffmpeg": "/bin/sh"}}]})),
        ] {
            assert_eq!(r["isError"], true);
            assert!(r["content"][0]["text"].as_str().unwrap().contains("ANICRAFT_FFMPEG"), "{r}");
        }
    }

    #[test]
    fn tools_drive_the_engine() {
        let mut s = Session::default();
        let found = text(&tool(&mut s, "anicraft_commands", json!({"filter": "shape tween"})));
        assert!(found.as_array().unwrap().iter().any(|c| c["id"] == "timeline.create_shape_tween"), "{found}");
        let r = tool(&mut s, "anicraft_run", json!({"command": "draw.rect", "params": {"x": 10, "y": 10, "w": 50, "h": 40, "fill": "#ff0000"}}));
        assert_eq!(r["isError"], false);
        assert_eq!(s.visible_elements().len(), 1);
        // A failing command is a tool result the assistant can read, not a protocol error.
        let bad = tool(&mut s, "anicraft_run", json!({"command": "draw.rect", "params": {"x": "left"}}));
        assert_eq!(bad["isError"], true);
        assert!(bad["content"][0]["text"].as_str().unwrap().starts_with("draw.rect:"));
        // Scripts run in order and stop at the first failure.
        let script = tool(&mut s, "anicraft_run_script", json!({"steps": [
            {"command": "draw.ellipse", "params": {"x": 100, "y": 10, "w": 30, "h": 30}},
            {"command": "no.such"},
            {"command": "draw.ellipse", "params": {"x": 200, "y": 10, "w": 30, "h": 30}}
        ]}));
        assert_eq!(script["isError"], true);
        assert_eq!(text(&script)["failed_step"], 2);
        assert_eq!(s.visible_elements().len(), 2, "the step before the failure stays done");
        // Confirmation tiers apply: discarding unsaved work needs "confirm".
        assert_eq!(tool(&mut s, "anicraft_run", json!({"command": "file.new"}))["isError"], true);
        let doc = text(&tool(&mut s, "anicraft_document", json!({})));
        assert_eq!(doc["stage"]["width"], s.doc.stage.width);
    }

    #[test]
    fn render_returns_a_png_picture() {
        let mut s = Session::new(anicraft_doc::sample::demo());
        let r = tool(&mut s, "anicraft_render", json!({"frame": 3, "scale": 0.25}));
        assert_eq!(r["isError"], false);
        assert_eq!(r["content"].as_array().unwrap().len(), 2);
        assert_eq!(r["content"][1]["type"], "text");
        assert_eq!(r["content"][1]["text"], "Frame 3 of scene 0 at 25% (1280×720 stage).");
        assert_eq!(r["content"][0]["type"], "image");
        assert_eq!(r["content"][0]["mimeType"], "image/png");
        assert!(r["content"][0]["data"].as_str().unwrap().starts_with("iVBORw0KGgo"), "base64 of the PNG signature");
        let png = anicraft_doc::base64_decode(r["content"][0]["data"].as_str().unwrap()).unwrap();
        let pixels = anicraft_doc::decode_png(&png).unwrap();
        assert_eq!((pixels.width, pixels.height), (320, 180));
        assert_eq!(tool(&mut s, "anicraft_render", json!({"frame": 1_000_000}))["isError"], true);
        assert_eq!(call(&mut s, 7, "tools/call", json!({"name": "anicraft_render", "arguments": {"scale": -1}}))["error"]["code"], -32602);
    }

    #[test]
    fn stdio_loop_answers_requests_only() {
        let mut s = Session::default();
        let input = b"\xef\xbb\xbf{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n\n{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n{\"jsonrpc\":\"2.0\",\"id\":\"b\",\"method\":\"tools/list\"}\n";
        let mut out = Vec::new();
        serve(&mut s, &input[..], &mut out).unwrap();
        let lines: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["id"], 1);
        assert_eq!(lines[1]["id"], "b");
    }
}

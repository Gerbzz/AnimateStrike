# AniCraft for AI assistants (MCP)

`anicraft-cli mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server. Any
MCP client (an AI assistant, an editor, a script) can then open a document, draw, animate,
look at frames and export through the same commands the app uses.

## Setting it up

You don't run `anicraft-cli mcp` in a terminal: your MCP client starts it as a stdio server, with
the command and arguments in its server entry. Give that entry the absolute path to the program
and absolute paths to folders that already exist.

Get the program from an AniCraft checkout. In the checkout's root folder,

```sh
cargo install --path crates/cli --locked
```

installs `anicraft-cli` into Cargo's bin folder (`~/.cargo/bin`, `anicraft-cli.exe` on Windows).
Or build it there with `cargo build --release -p anicraft-cli` and use
`target/release/anicraft-cli` by its absolute path.

### A document of its own (headless)

The server edits a document of its own, with no window: good for pipelines and batch work. It
needs both automation roots ([below](#the-two-folders-an-assistant-may-use)), and the assistant
saves (`file.save`) inside the write root to keep the result. Most clients take a server entry
like this one:

```json
{
  "mcpServers": {
    "anicraft": {
      "command": "/path/to/anicraft-cli",
      "args": ["mcp", "--headless",
               "--automation-read-root", "/path/to/project",
               "--automation-write-root", "/path/to/project/renders"]
    }
  }
}
```

Put a document's path in place of `--headless` to open it at the start, or `--sample` for the
sample animation; `--plugins <folder>` loads plug-ins.

### The window you have open

1. In AniCraft, open Preferences (Settings on macOS) › Agents and turn on **Let AI agents use this window**.
   With the suite's `AI-MCP` flag on, that page points to the ArtCraft Launcher instead: turn on
   **Settings › AI agents › Let AI agents use Craft apps** there ([below](#ai-agents-in-the-open-window)).
2. Register plain `anicraft-cli mcp`, by its absolute path, with no arguments after `mcp`:

```json
{
  "mcpServers": {
    "anicraft": {
      "command": "/path/to/anicraft-cli",
      "args": ["mcp"]
    }
  }
}
```

The server finds the open window by itself before every call, with no port, token or folder in the
entry; every edit appears in the window at once and undoes with Ctrl+Z, like your own (next
section). Turn agents on before the client starts the server: without them, plain `mcp` needs both
roots and refuses to start (restart the server in the client after turning them on).

Start AniCraft without `--control` and without `ANICRAFT_CONTROL_PORT` set: a window started with
a control port serves only that port, so plain `mcp` can't find it. That older way still works for now, but is deprecated: start
AniCraft with `--control 9878` and let the client start `anicraft-cli mcp --bridge 9878` with both
roots ([below](#headless-or-the-older---bridge)).

## AI agents in the open window

Agents may use the open AniCraft window while you let them: **Let AI agents use this window** in Preferences ›
Agents. With the suite's `AI-MCP` flag on, the ArtCraft Launcher's switch decides instead
(**Settings › AI agents › Let AI agents use Craft apps**), and Preferences › Agents says so.

* **While agents are on**, the open AniCraft window lets them in: every edit appears there at once
  and undoes with Ctrl+Z, like your own. The status bar says "AI agents on". The window listens on
  `127.0.0.1` only, with a token kept in the settings folder (`agent-control.token`, readable only
  by you) and a challenge handshake, and writes `agent-connection.json` there so
  `anicraft-cli mcp` finds it before every call: no port or token in any client's settings. Turn
  agents off and the window stops listening at once, with no restart.
* **Agents open and save files only in the agent folders**: `Documents/ArtCraft/Agents/AniCraft`
  unless the settings name others. The `agent_folders` tool tells an agent which they are. Your
  own work in the window is not limited.
* **While AniCraft is closed**, `mcp` starts it and waits for its window (the default), works on a
  document of its own inside the agent folders, or says AniCraft isn't running: the settings'
  `whenAppClosed` (`launch`, `headless` or `error`), or `--when-closed` for one client.
* **With agents off**, `mcp` works on a document of its own inside the automation roots given on
  its command line.

The settings are `agents.json` in AniCraft's settings folder (the same folder as `control.json`,
below), in the shared Craft format, with AniCraft's `connectAgents` beside them:

```json
{"connectAgents": false, "controlPort": 0, "readRoot": "", "writeRoot": "", "whenAppClosed": "launch", "allowAgentControl": true}
```

**Let AI agents use this window** saves `connectAgents` (turning it on also clears an `allowAgentControl`
veto) and applies at once.
`controlPort` 0 picks a free port; `readRoot` and `writeRoot` empty use the default agent folder;
`allowAgentControl` (a separate setting, not on that page) false keeps agents out either way. The other settings apply when AniCraft
starts. A file that can't be read keeps agents out, and the status bar says why.

`--headless` always works on a document of its own, as do a document, `--sample` and
`--plugins` on the command line: both roots are then required, as below.

## The two folders an assistant may use

`mcp` does not start without both of these (it prints why and exits with code 2), except plain
`mcp` while agents may be on (above): it then keeps to the agent folders while they are on, and
without roots touches no file otherwise. Roots given to it are used for a session of its own:

| Flag | The assistant's commands may |
|---|---|
| `--automation-read-root <folder>` | read files inside this folder: open, import, saved commands, presets, swatches, data tables, plug-ins. Give it again for more folders. |
| `--automation-write-root <folder>` | create, replace and delete files inside this folder: save, export, publish, templates. Given once. |

They may be the same folder. Each must exist when the server starts. Use absolute paths in a
client's configuration: a relative one starts at the folder the client launches the server in.

* Reading and writing are separate. The write root can't be read from and the read roots can't
  be written to, unless you give a folder as both. (A command may still ask whether a file in
  the write root exists, so replacing one asks for `"confirm": true` as always.)
* A path is checked as the file it really names: made absolute, `..` removed, symbolic links
  and Windows junctions followed, and on Windows letter case ignored. A link inside a root to a
  file outside it is outside. A root itself counts as inside.
* The check covers every file a command touches, not only the path it is given: a plain
  `file.save` of a document opened from elsewhere, Publish's outputs, the steps of a saved
  command, a video a document links to.
* A refused command comes back as a tool error that names the root, before any file is touched:
  `file.export_png: param 'path': C:\Users\me\a.png is outside the folder automation may write
  to: the automation write root is C:\work\project\renders`.
* The document and `--plugins` folder on the command line are your own choice and open as
  before; the roots apply to what the assistant asks for after that.
* Temporary files AniCraft makes for itself (the soundtrack it hands to ffmpeg) are not affected.

`serve` takes the same two flags, optionally: with them it is limited in the same way. The app
and the other subcommands (`exec`, `run`, `render`, …), which you run yourself, are not limited.
The design is ADR 0124.

## Headless, or the older `--bridge`

`--headless` (or a document, `--sample` or `--plugins`) edits a document of its own, with no
window: good for pipelines and batch work. Save it (`file.save`) to keep the result.

`--bridge <port>` is the older way to reach a window: it still works for now, but is deprecated
and prints a notice on stderr; plain `mcp` with agents on replaces it. With it the same tools act on the
AniCraft window you have open, started with
`anicraft --control <port>`: every edit appears there at once, and Ctrl+Z undoes it
(`docs/control-protocol.md`, ADR 0104). The server starts even when AniCraft isn't open (an
assistant starts its servers when it starts) and connects on the first tool call; until AniCraft is
open with remote control, the tools answer with how to start it. Close and reopen AniCraft whenever
you like: the next call reconnects, with no need to restart the assistant. It finds the run's token
in `control.json` in AniCraft's settings folder, so there is nothing to copy.

The two roots apply live too: the bridge sends them with each call and the window keeps that
call's commands inside them, while your own work in the window is not limited. The window must
be an AniCraft that applies roots (control protocol 2); the bridge refuses to send commands to an
older one, which would ignore them.

The server talks MCP's stdio transport: JSON-RPC 2.0, one message per line on stdin and stdout.
It speaks protocol revisions 2025-06-18, 2025-03-26 and 2024-11-05.

## Tools

| Tool | What it does |
|---|---|
| `anicraft_commands` | Lists the commands (id, label, menu, shortcut, params), optionally filtered by words such as `tween` or `export`. |
| `anicraft_run` | Runs one command with its params. |
| `anicraft_run_script` | Runs several commands in order; stops at the first error and says which step failed. |
| `anicraft_document` | Describes the document: stage, scenes, layers and keyframes, library, and the current scene, frame, layer and selection. |
| `anicraft_render` | Returns a frame of the current scene as a PNG picture, exactly as exported. |
| `agent_folders` | The folders the agent's commands may open from (`read_folder`) and save to (`write_folder`); `null` for none. |

The assistant sees one tool per job, not one per command: the command list is long and grows
with every release, and `anicraft_commands` lets it find what it needs. Frames in params are
0-based, as everywhere in the engine (the CLI's own `--frame` flags are 1-based, as in the
timeline).

Saved commands (ADR 0097) run through `anicraft_run` too: `macro.run` with `{"path": …}` (a
saved command's file) or `{"steps": [{"cmd", "params"}]}` runs the steps as one undo step, and
unlike `anicraft_run_script` a failing step leaves the document as it was. `macro.history` and
`macro.save` turn the session's undo steps into a saved command.

## A frame with artwork left out

A document can hold more than AniCraft draws in one frame (symbols nested many times over, as
in a damaged file): the frame is then drawn in part
([ADR 0128](adr/0128-one-work-allowance-and-frames-that-say-what-they-left-out.md)). The commands
that write frames still write it, and their result has `"left_out": true` and a `"warning"`;
`anicraft_render` says so in the picture's caption, and the document's state has the two keys
for the frame shown. A result without them is a whole frame.

## Safety

* Everything runs through the engine's commands, so params are checked and every edit can be
  undone with `edit.undo`.
* Commands that would lose unsaved work or replace a file refuse until their params include
  `"confirm": true` (ADR 0004). The server's instructions ask the assistant to check with you
  before confirming.
* Commands read files only inside the automation read roots and write only inside the automation
  write root (above). Inside them the assistant has your permissions: it can read any file below
  a read root and create or replace files anywhere below the write root, so give it a project
  folder, not your home folder. The roots limit AniCraft's commands, not the assistant's other
  tools. A program running as you that swaps a folder for a link at the right moment could still
  redirect one operation, and hard links can't be told from files (ADR 0124).
* An assistant can't choose the program that makes or reads video: over `mcp` and `serve`, every
  command refuses an `ffmpeg` param (Export Video, Import Video and the rest). Set `ANICRAFT_FFMPEG` yourself, or have ffmpeg on the PATH. (`exec`
  and `run`, which you type, keep the param.)
* A failing command comes back as a tool result marked as an error, so the assistant can read
  the message and try again; it never stops the server.
* Live (`--bridge`): an edit whose answer was lost (AniCraft closed mid-call) is never sent again,
  since it may have been made; the assistant is told to check with `anicraft_document`. While you
  are dragging, the assistant's edits wait until you let go, so the two stay separate undo steps.

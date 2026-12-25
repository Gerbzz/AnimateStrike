# AnimateStrike

**AnimateStrike** is the PWDS Strike suite's native 2D vector animation studio for Windows, macOS, and Linux, powered by the open-source Rust AniCraft engine (`v0.4.0`).

## Architecture

AnimateStrike is a layered Rust workspace (`resolver = "3"`, edition `2024`, MSRV `1.95`) producing two release binaries:

- **`anicraft.exe`** (package `anicraft`, `src/`) — L5 desktop GUI shell built on `eframe`/`egui` (`0.37`) with `wgpu` GPU stage rendering, `glow` OpenGL fallback, CPU oracle rendering, and `cpal` audio output.
- **`anicraft-cli.exe`** (package `anicraft-cli`, `crates/cli`) — L4 headless CLI, MCP server, and local live control bridge.

Supporting workspace crates (`crates/`):

| Layer | Crates |
|-------|--------|
| L0 | `geom`, `xml`, `plugins`, `audio`, `actions`, `guide`, `flamedia` |
| L1 | `doc`, `text` |
| L2 | `render`, `xfl`, `svg`, `fla`, `lottie` |
| L3 | `engine`, `gpu` |
| L4 | `cli` |
| L5 | `anicraft` (desktop shell) |

## Upstream Baseline

- **Upstream repository:** `storytold/anicraft` (`main`, `v0.4.0`)
- **Pinned baseline commit:** `a34e95a858b1365780ff57fd7f031753dc59c7b3`
- **License:** Dual-licensed `MIT OR Apache-2.0` (`LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`, `ATTRIBUTION.md`)
- **Legacy checkpoint:** Pre-upgrade starter preserved on git tag `archive/pre-20261225`.

See [`SOURCE_SCOPE.md`](SOURCE_SCOPE.md) for the full provenance and sanitization record.

## Strike Branding & Customizations

- **First-party identity:** `src/brand.rs` defines display name `AnimateStrike`, app ID `com.pwds.animatestrike`, and data directory names `AnimateStrike` / `animatestrike`.
- **Approved artwork:** `assets/branding/AnimateStrike.png` (512×512 canonical), `assets/branding/AnimateStrike-128.rgba` (runtime window icon), `assets/branding/AnimateStrike.ico` (7-size Windows executable resource embedded by `build.rs`), and `docs/branding/AnimateStrike.webp`. Verified by `scripts/check_branding.py`.
- **Data isolation:** Preferences, autosave recovery, logs, plug-ins, templates, and CLI control metadata are isolated to:
  - Windows: `%APPDATA%\AnimateStrike` and `%LOCALAPPDATA%\AnimateStrike`
  - macOS: `~/Library/Application Support/AnimateStrike`
  - Linux/BSD: `$XDG_CONFIG_HOME/animatestrike` (default `~/.config/animatestrike`)
  Both the GUI shell (`src/platform.rs`) and CLI control bridge (`crates/cli/src/control.rs`) share this exact directory contract.
- **Disabled upstream auto-updater:** `brand::disable_updates()` returns `true`, disabling all network update checks and self-update helpers across `src/updates.rs`, `src/main.rs`, `src/app.rs`, and `src/menus.rs`. Release identity in `src/updates.rs` and `Cargo.toml` points to `Gerbzz/AnimateStrike`.
- **Removed upstream CI & marks:** Upstream `.github/` workflows, `AGENTS.md`, `CLAUDE.md`, `assets/app-icon/`, and `docs/brand/` have been removed.
- **Launcher metadata:** Root [`strike-app.json`](strike-app.json) defines canonical PWDS Strike Launcher integration fields.

## Build & Validation

Requires Rust `1.95` or newer and the Windows MSVC toolchain (with Windows SDK `rc.exe` for icon embedding).

```powershell
# Inspect workspace metadata
cargo metadata --no-deps

# Release build (Windows x64, static CRT, embedded AnimateStrike icon)
$env:ANICRAFT_BUILD_CHANNEL = 'stable'
$env:ANICRAFT_REQUIRE_WINRES = '1'
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --release --locked -p anicraft -p anicraft-cli --target x86_64-pc-windows-msvc

# Optional: branding asset verification (requires Python + Pillow)
python scripts/check_branding.py
```

## Windows Release Workflow

[`.github/workflows/release-windows.yml`](.github/workflows/release-windows.yml) runs on `windows-latest` for manual `workflow_dispatch` triggers and `v*` git tags:

1. Builds `anicraft.exe` and `anicraft-cli.exe` for `x86_64-pc-windows-msvc` with `+crt-static` and `ANICRAFT_REQUIRE_WINRES=1`.
2. Verifies COFF/PE machine (`0x8664`) and subsystem (`2` GUI for `anicraft.exe`, `3` console for `anicraft-cli.exe`), and runs `anicraft-cli.exe --version`.
3. Packages `AnimateStrike-windows-x64.zip` with both binaries, licenses/notices, `README.md`, `PROJECT.md`, `strike-app.json`, and `build-manifest.json`.
4. Computes SHA-256 checksums in `build-manifest.json` and `SHA256SUMS.txt`.
5. Uploads workflow artifacts on every run and publishes a GitHub Release on `v*` tags.

<p align="center">
  <a href="https://gerbzz.github.io/AnimateStrike/"><strong>AnimateStrike website</strong></a>
  &nbsp; · &nbsp; <a href="https://github.com/Gerbzz/AnimateStrike/releases/latest">Windows download</a>
  &nbsp; · &nbsp; <a href="https://gerbzz.github.io/AnimateStrike/#ch-timeline">Gallery</a>
</p>

<p align="center">
  <img src="docs/branding/AnimateStrike.webp" alt="Approved AnimateStrike logo" width="144" height="144">
</p>

<h1 align="center">AnimateStrike</h1>

<p align="center">
  <a href="https://prowebdevsolutions.com"><picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/branding/PWDS-logo-orange.svg">
    <img src="assets/branding/PWDS-logo.png" alt="PWDS company logo" width="116">
  </picture></a>
</p>

<p align="center">
  <strong>2D vector animation studio in pure Rust — draw Bézier art, keyframe multi-layer timelines, rig IK bones, and export anywhere.</strong>
</p>

<p align="center">
  Native Rust &nbsp; · &nbsp; Windows x64 / macOS / Linux &nbsp; · &nbsp; <a href="LICENSE-MIT">MIT</a> / <a href="LICENSE-APACHE">Apache-2.0</a> &nbsp; · &nbsp; <a href="https://github.com/Gerbzz/AnimateStrike/actions/workflows/release-windows.yml">Windows builds</a> &nbsp; · &nbsp; <a href="SOURCE_SCOPE.md">Source scope</a> &nbsp; · &nbsp; <a href="ATTRIBUTION.md">Attribution</a>
</p>

<p align="center">
  <a href="https://gerbzz.github.io/AnimateStrike/"><img src="docs/assets/animatestrike-stage.png" width="100%" alt="AnimateStrike studio workspace showing the stage, vector tools, multi-layer timeline with classic tweens, and Properties easing curve" /></a>
</p>

## Quick start

<p align="center">
  <img src="docs/assets/animatestrike-overview.svg" alt="Three core workflows in AnimateStrike: Vector Draw, Tween & Rig, and Multi-Export." width="100%" />
</p>

1. Download the [latest Windows x64 portable ZIP](https://github.com/Gerbzz/AnimateStrike/releases/latest) (`AnimateStrike-windows-x64.zip`), extract it, and open `anicraft.exe`.
2. Press <kbd>Enter</kbd> on the built-in sample scene to play the timeline immediately, or drag the playhead to scrub keyframes and classic tweens.
3. Press <kbd>Ctrl+K</kbd> for the **Command Palette** or <kbd>F1</kbd> to view and customize **Keyboard Shortcuts**.
4. Use `anicraft-cli.exe` from the same folder for headless GIF/PNG/video rendering, batch exports, and local MCP automation.

> Settings, autosave recovery, templates, and plug-ins are stored cleanly in `%APPDATA%\AnimateStrike` on Windows (`~/Library/Application Support/AnimateStrike` on macOS, `~/.config/animatestrike` on Linux), with upstream network auto-update checks disabled.

## See AnimateStrike in action

### Sample animation playback

Exported straight from the built-in sample document using `anicraft-cli`: bouncing ball squash-and-stretch, spinning star symbol, and multi-layer parallax timing.

[![Sample 2D vector animation rendered by AnimateStrike](docs/assets/animatestrike-sample.gif)](https://gerbzz.github.io/AnimateStrike/#ch-timeline)

### Studio workspace gallery

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="docs/assets/animatestrike-subselection.png"><img src="docs/assets/animatestrike-subselection.png" width="100%" alt="Subselection tool editing cubic Bézier handles alongside Shape Properties" /></a>
      <br/><strong>Vector drawing &amp; Bézier editing</strong><br/>
      Pen, Subselection, Pencil, Brush, Paint Brush, Eraser, Width tool, Primitives, PolyStar, Gradient Transform, Paint Bucket, Eyedropper, Lasso / Magic Wand, and Asset Warp.
    </td>
    <td width="50%" valign="top">
      <a href="docs/assets/animatestrike-timeline.png"><img src="docs/assets/animatestrike-timeline.png" width="100%" alt="Multi-layer timeline frame selection with classic tweens and Ease in quad curve" /></a>
      <br/><strong>Timeline, tweens &amp; rigging</strong><br/>
      Multi-layer keyframes, classic tweens, shape tweens with shape hints, motion tweens &amp; motion editor, layer parenting, IK bone rigs, onion skinning, camera layer, and frame picker.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="docs/assets/animatestrike-transform.png"><img src="docs/assets/animatestrike-transform.png" width="100%" alt="Free Transform bounding handles on a Graphic symbol instance and Library dock" /></a>
      <br/><strong>Symbols, Library &amp; formats</strong><br/>
      Graphic, MovieClip, and Button symbols with nested timelines and 9-slice scaling. Open <code>.anicraft</code>, Adobe <code>.fla</code> / <code>.xfl</code>, Lottie <code>.json</code> / <code>.lottie</code>, SVG, PSD/PSB, bitmaps, and audio; export GIF, PNG sequences, SVG, Lottie, HTML5, and video.
    </td>
    <td width="50%" valign="top">
      <a href="docs/assets/animatestrike-palette.png"><img src="docs/assets/animatestrike-palette.png" width="100%" alt="Command Palette filtering timeline keyframe commands with Ctrl+K" /></a>
      <br/><strong>Keyboard-first controls &amp; GPU stage</strong><br/>
      Command Palette (<kbd>Ctrl+K</kbd>), customizable shortcuts (<kbd>F1</kbd>), <code>wgpu</code> GPU stage rendering with <code>glow</code> OpenGL and deterministic CPU oracle fallbacks, and sandboxed WebAssembly plug-ins.
    </td>
  </tr>
</table>

## Development

<details>
<summary><strong>Workspace guide</strong> · Layered Rust crates and two native binaries</summary>

| Layer | Packages | Role |
| --- | --- | --- |
| L0 | `anicraft-geom`, `anicraft-xml`, `anicraft-plugins`, `anicraft-audio`, `anicraft-actions`, `anicraft-guide`, `anicraft-flamedia` | Bézier geometry & planar merge, bounded XML, `wasmi` plug-ins, sound decoding & lip-sync analysis, ActionScript 3.0 timeline IR, bundled HTML guide, and legacy media payloads. |
| L1 | `anicraft-doc`, `anicraft-text` | Document model (scenes, layers, keyframes, tweens, symbols, IK bones, Asset Warp) and OpenType / UAX #9 bidirectional text layout. |
| L2 | `anicraft-render`, `anicraft-xfl`, `anicraft-svg`, `anicraft-fla`, `anicraft-lottie` | Deterministic CPU oracle rasterizer & multi-format exporter plus clean-room XFL, SVG, legacy Flash 8–CS4 `.fla`, and Lottie/dotLottie importers. |
| L3 | `anicraft-engine`, `anicraft-gpu` | Session & undo history, `.anicraft` persistence, command registry, and `wgpu` tile-binned analytic coverage GPU stage renderer. |
| L4 | `anicraft-cli` (`crates/cli`) | Headless `anicraft-cli.exe` renderer, exporter, MCP server, and local live control bridge. |
| L5 | `anicraft` (`src/`) | Native `eframe`/`egui` desktop shell (`anicraft.exe`) with AnimateStrike branding, embedded 7-size Windows icon, isolated AppData storage, and disabled network auto-updaters. |

</details>

<details>
<summary><strong>Build and verify on Windows</strong></summary>

Requires Rust `1.95` or newer and the Windows MSVC toolchain (with Windows SDK `rc.exe` for executable icon embedding).

```powershell
# Quick check & local build
cargo check --locked
cargo build --locked --release

# Windows x64 portable release build (static CRT + embedded AnimateStrike icon)
$env:ANICRAFT_BUILD_CHANNEL = 'stable'
$env:ANICRAFT_REQUIRE_WINRES = '1'
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --release --locked -p anicraft -p anicraft-cli --target x86_64-pc-windows-msvc

# Verify downloaded Windows release ZIP against SHA256SUMS.txt
Get-FileHash .\AnimateStrike-windows-x64.zip -Algorithm SHA256

# Optional: verify approved branding assets (requires Python + Pillow)
py -3 scripts/check_branding.py
```

</details>

## Provenance & licensing

- Upstream animation studio engine: [`storytold/anicraft`](https://github.com/storytold/anicraft) commit `a34e95a858b1365780ff57fd7f031753dc59c7b3` (`v0.4.0`), dual-licensed `MIT OR Apache-2.0` (see [`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE), [`NOTICE`](NOTICE), and [`ATTRIBUTION.md`](ATTRIBUTION.md)).
- All upstream ArtCraft brand marks, CI workflows, agent rules, and network auto-updaters have been removed or disabled; first-party AnimateStrike/PWDS branding and manifest details are recorded in [`SOURCE_SCOPE.md`](SOURCE_SCOPE.md).
- Official Windows x64 builds are produced by [`.github/workflows/release-windows.yml`](.github/workflows/release-windows.yml) with SHA-256 checksums published in `SHA256SUMS.txt` and `build-manifest.json`.
- The previous October 2026 standalone starter checkpoint is preserved on git tag `archive/pre-20261225`.

## PWDS brand artwork

The company mark in this masthead is the [official PWDS logo](https://github.com/Gerbzz/PWDS-Website/blob/main/public/prowebdevsolutions-logo.png), with the [official orange display asset](https://prowebdevsolutions.com/images/prowebdevsolutions-logo-orange.svg) for dark backgrounds. The AnimateStrike app icon (`docs/branding/AnimateStrike.webp`, `assets/branding/AnimateStrike.png`, `assets/branding/AnimateStrike.ico`, `assets/branding/AnimateStrike-128.rgba`) is original Strike suite artwork. Explore the other [PWDS Strike repositories](https://github.com/Gerbzz?tab=repositories&q=Strike).

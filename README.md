<p align="center">
  <img src="docs/branding/AnimateStrike.webp" alt="Approved AnimateStrike logo" width="160" height="160">
</p>

<h1 align="center">AnimateStrike</h1>

<p align="center">
  <a href="https://prowebdevsolutions.com"><picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/branding/PWDS-logo-orange.svg">
    <img src="assets/branding/PWDS-logo.png" alt="PWDS company logo" width="120">
  </picture></a>
</p>

<p align="center"><strong>2D vector animation studio in pure Rust, powered by the open-source AniCraft engine.</strong></p>

AnimateStrike is PWDS's native 2D vector animation studio for Windows, macOS, and Linux — built on the [storytold/anicraft](https://github.com/storytold/anicraft) (`v0.4.0`) Rust animation engine with timeline, layers, keyframes, classic/shape/motion tweens, nested symbols, bones & layer parenting, onion skinning, audio playback, GPU + analytic CPU stage rendering, and FLA/XFL/Lottie/SVG/PSD import.

<p align="center">
  <img src="docs/images/shot-1-stage.png" alt="AnimateStrike powered by AniCraft v0.4.0: stage, tools, timeline with classic tweens, and Properties panel" width="100%">
  <br><sub><b>Studio workspace (upstream AniCraft v0.4.0 preview)</b>: stage, drawing tools, timeline with classic tweens, and Properties easing curve</sub>
</p>

<p align="center">
  <a href="#features">Features</a> ·
  <a href="#build-from-source">Build from source</a> ·
  <a href="SOURCE_SCOPE.md">Source scope</a> ·
  <a href="ATTRIBUTION.md">Attribution</a> ·
  <a href="assets/branding">Brand artwork</a>
</p>

## Features

- **Vector drawing & painting:** Pen, Subselection, Pencil, Brush, Paint Brush, Eraser, Width tool, Primitives, PolyStar, Gradient Transform, Paint Bucket, Eyedropper, Lasso / Magic Wand, and Asset Warp.
- **Timeline & rigging:** Multi-layer timeline, keyframes, classic tweens, shape tweens with shape hints, motion tweens & motion editor, layer parenting, IK bone rigs, onion skinning, camera layer, and frame picker.
- **Symbols & Library:** Graphic, MovieClip, and Button symbols with nested timelines, Library folders, and 9-slice scaling.
- **Import & export:** Open `.anicraft`, Adobe Animate `.fla` / `.xfl`, Lottie `.json` / `.lottie`, SVG, PSD/PSB, bitmaps, and audio; export animated GIF, PNG sequences, SVG, Lottie, HTML5, and video.
- **Native desktop integration:** Dedicated `%APPDATA%\AnimateStrike` settings/autosave isolation on Windows (`~/Library/Application Support/AnimateStrike` on macOS, `~/.config/animatestrike` on Linux), embedded 7-size approved AnimateStrike Windows icon, and disabled upstream auto-update checks.

## Build from source

Requires Rust 1.95 or newer:

```powershell
cargo check --locked
cargo build --locked --release
```

Headless CLI (`anicraft-cli`) is also included in the workspace (`crates/cli`).

## Provenance & licensing

- Upstream animation studio engine: [`storytold/anicraft`](https://github.com/storytold/anicraft) commit `a34e95a858b1365780ff57fd7f031753dc59c7b3` (`v0.4.0`), dual-licensed `MIT OR Apache-2.0` (see [`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE), [`NOTICE`](NOTICE), and [`ATTRIBUTION.md`](ATTRIBUTION.md)).
- All upstream ArtCraft brand marks, CI workflows, agent rules, and network auto-updaters have been removed or disabled; first-party AnimateStrike/PWDS branding and manifest details are recorded in [`SOURCE_SCOPE.md`](SOURCE_SCOPE.md).
- The previous October 2026 standalone starter checkpoint is preserved on git tag `archive/pre-20261225`.

## PWDS brand artwork

The company mark in this masthead is the [official PWDS logo](https://github.com/Gerbzz/PWDS-Website/blob/main/public/prowebdevsolutions-logo.png), with the [official orange display asset](https://prowebdevsolutions.com/images/prowebdevsolutions-logo-orange.svg) for dark backgrounds. The AnimateStrike app icon (`docs/branding/AnimateStrike.webp`, `assets/branding/AnimateStrike.png`, `assets/branding/AnimateStrike.ico`, `assets/branding/AnimateStrike-128.rgba`) is original Strike suite artwork. Explore the other [PWDS Strike repositories](https://github.com/Gerbzz?tab=repositories&q=Strike).

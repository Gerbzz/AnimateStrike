# Source scope and provenance

- **Upstream foundation:** Adopted [`storytold/anicraft`](https://github.com/storytold/anicraft) `main` at commit `a34e95a858b1365780ff57fd7f031753dc59c7b3` (`v0.4.0`, Rust MSRV 1.95, dual-licensed `MIT OR Apache-2.0`).
- **Archived legacy starter:** The original October 2026 `AnimateStrike` starter (`2de5fcc262abf0e7f5fd3954bc4f7e59b7a6a85f`, a 128×128 three-part cel/rig prototype over 13 vendored `effectcraft@4b58cd2e` crates created one day before `storytold/anicraft` launched) is preserved unmodified on git tag `archive/pre-20261225`.
- **Upstream sanitization (commit 1 on `upgrade/craft-20261225`):**
  - Restored `.gitattributes` (`* -text`) so Windows checkouts preserve exact binary/line-ending bytes.
  - Deleted all upstream `.github/` workflows/config (`15` workflows, `actionlint.yaml`, `dependabot.yml`, nightly signing keys/policy), `AGENTS.md`, `CLAUDE.md`, and all upstream ArtCraft brand marks (`docs/brand/`) and AniCraft app icons (`assets/app-icon/`).
- **First-party AnimateStrike replay:**
  - Restored approved PWDS / AnimateStrike branding (`assets/branding/AnimateStrike.png` SHA-256 `423c61242f423dc88d905eed52cbb5c05536eaa03e0fafa972423a614c003a9e`, `assets/branding/AnimateStrike-128.rgba`, PR #6's 7-size `assets/branding/AnimateStrike.ico`, `assets/branding/PWDS-logo.png`, `assets/branding/PWDS-logo-orange.svg`, `assets/branding/provenance.json`, `docs/branding/AnimateStrike.webp`, and updated `scripts/check_branding.py` / `scripts/generate_brand_icons.py`).
  - Added `src/brand.rs` and wired `build.rs`, `src/build_channel.rs`, `src/platform.rs`, `src/app.rs`, `src/tabs.rs`, `src/menus.rs`, `src/main.rs`, and `crates/engine/src/cmds_desktop.rs` to use AnimateStrike's name, app ID (`com.pwds.animatestrike`), runtime RGBA icon, and Windows `.ico` resource.
  - Isolated app settings/data/cache directories to `%APPDATA%\AnimateStrike` and `%LOCALAPPDATA%\AnimateStrike` on Windows (`~/Library/Application Support/AnimateStrike` on macOS, `~/.config/animatestrike` on Linux).
  - Disabled upstream network auto-update checks and self-update helpers via `brand::disable_updates()` across `src/updates.rs`, `src/main.rs`, `src/app.rs`, and `src/menus.rs`.
  - Stripped `license.workspace = true` from modified first-party manifests (`Cargo.toml` root `[package]` and `crates/engine/Cargo.toml`); unmodified donor crates retain their upstream `MIT OR Apache-2.0` license metadata, and `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`, and `ATTRIBUTION.md` are preserved and updated.

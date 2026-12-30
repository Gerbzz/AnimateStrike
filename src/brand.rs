//! First-party AnimateStrike branding, identity, and update policy.
//!
//! Upstream AniCraft auto-update checks and ArtCraft brand marks are disabled in
//! AnimateStrike builds; runtime and Windows executable icons come exclusively
//! from the approved PWDS / AnimateStrike branding assets.

/// Product display name shown in window titles, menus, About, and Start Screen.
pub const APP_NAME: &str = "AnimateStrike"; // i18n-exempt: brand name

/// Product display name for nightly builds, if ever built.
#[allow(dead_code)]
pub const APP_NAME_NIGHTLY: &str = "AnimateStrike Nightly"; // i18n-exempt: brand name

/// Application identifier (Wayland app_id, X11 class, Windows AUMID, bundle ID).
pub const APP_ID: &str = "com.pwds.animatestrike";

/// Nightly window identity.
pub const APP_ID_NIGHTLY: &str = "com.pwds.animatestrike.nightly-v1";

/// Nightly package identity.
#[allow(dead_code)]
pub const APP_ID_NIGHTLY_PACKAGE: &str = "com.pwds.animatestrike.nightly";

/// Directory name under `%APPDATA%` (Windows) and `~/Library/Application Support` (macOS).
pub const DATA_DIR_NAME: &str = "AnimateStrike"; // i18n-exempt: brand folder name

/// Directory name under `$XDG_CONFIG_HOME` / `$XDG_CACHE_HOME` on Linux/BSD.
pub const LINUX_DATA_DIR_NAME: &str = "animatestrike";

/// Windows executable icon path embedded by `build.rs`.
#[allow(dead_code)]
pub const WINDOWS_ICON_PATH: &str = "assets/branding/AnimateStrike.ico";

/// Approved 128x128 RGBA runtime icon derivative (`assets/branding/AnimateStrike-128.rgba`).
pub const APP_ICON_RGBA_128: &[u8] = include_bytes!("../assets/branding/AnimateStrike-128.rgba");

/// Approved runtime window/taskbar icon resized from the canonical 512px source.
#[cfg(not(target_arch = "wasm32"))]
pub fn app_icon() -> egui::IconData {
    egui::IconData { rgba: APP_ICON_RGBA_128.to_vec(), width: 128, height: 128 }
}

/// Disable upstream ArtCraft / AniCraft network update checks and self-update helpers.
pub const fn disable_updates() -> bool {
    true
}

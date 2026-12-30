//! Platform layer (ADR 0006). Every OS-specific decision in the shell lives here, so the rest
//! of the UI is written once: shortcut labels (⌘ on macOS), window chrome, the settings folder,
//! native file dialogs and the renderer choice.
//!
//! The web build (ADR 0036) is one more platform: the browser's file picker and downloads take
//! the dialogs' place, its storage the settings folder's, and the glue lives in `web.rs`.

use crate::prefs::WindowBackend;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Mac,
    Windows,
    Linux,
    /// A web browser (the wasm32 build).
    Web,
    Other,
}

pub const OS: Os = if cfg!(target_os = "macos") {
    Os::Mac
} else if cfg!(target_os = "windows") {
    Os::Windows
} else if cfg!(target_arch = "wasm32") {
    Os::Web
} else if cfg!(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly")) {
    Os::Linux
} else {
    Os::Other
};

impl Os {
    /// The platform's name in the interface language (Preferences shows it).
    pub fn name(self) -> &'static str {
        match self {
            Os::Mac => tr!("macOS"),
            Os::Windows => tr!("Windows"),
            Os::Linux => tr!("Linux / BSD"),
            Os::Web => tr!("web browser"),
            Os::Other => tr!("other"),
        }
    }
}

/// The web build runs in a browser (ADR 0036).
pub const WEB: bool = cfg!(target_arch = "wasm32");

/// The language the system's interface is in, as a BCP 47 tag (`de-DE`, `pt-BR`): Windows'
/// user locale, macOS' preferred languages, `LC_ALL` / `LC_MESSAGES` / `LANG` on Linux and the
/// BSDs, the browser's languages on the web (ADR 0040). `None` when it can't be told.
pub fn system_locale() -> Option<String> {
    sys_locale::get_locale().filter(|l| !l.is_empty() && l.len() <= 64)
}

/// Whether the system asks for more contrast (ADR 0064): Windows' contrast themes (high
/// contrast), macOS' Increase Contrast, the desktop portal's contrast setting on Linux (GNOME's
/// High Contrast where there is no portal), the browser's `prefers-contrast: more`. `None`:
/// this system doesn't say. Can block for a moment (it may ask another process): call it off
/// the UI thread.
pub fn system_high_contrast() -> Option<bool> {
    #[cfg(windows)]
    {
        // HIGHCONTRAST's flags as the system keeps them; bit 0 is HCF_HIGHCONTRASTON.
        let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(r"Control Panel\Accessibility\HighContrast").ok()?; // i18n-exempt: a registry path
        let flags: String = key.get_value("Flags").ok()?; // i18n-exempt: a registry value name
        flags.trim().parse::<u32>().ok().map(|f| f & 1 == 1)
    }
    #[cfg(target_os = "macos")]
    {
        // Missing until the user first changes it: off.
        let out = std::process::Command::new("defaults").args(["read", "com.apple.universalaccess", "increaseContrast"]).output().ok()?; // i18n-exempt: a command line
        Some(String::from_utf8_lossy(&out.stdout).trim() == "1")
    }
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()?.match_media("(prefers-contrast: more)").ok()??.matches().into() // i18n-exempt: a media query
    }
    #[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
    {
        portal_contrast().or_else(gnome_high_contrast)
    }
}

/// What the system says about how interfaces should look (ADR 0064, ADR 0077), for Preferences ›
/// Appearance › Follow system and OS Reduce Motion. Each part is `None` where this system doesn't say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SystemLook {
    /// More contrast asked for ([`system_high_contrast`]).
    pub high_contrast: Option<bool>,
    /// Dark mode on ([`system_dark_mode`]); `Some(false)`: light.
    pub dark: Option<bool>,
    /// Reduce motion asked for ([`system_reduced_motion`]).
    pub reduced_motion: Option<bool>,
}

/// Asks the system for its look and motion settings. Can block for a moment: call it off the UI thread.
pub fn system_look() -> SystemLook {
    SystemLook { high_contrast: system_high_contrast(), dark: system_dark_mode(), reduced_motion: system_reduced_motion() }
}

/// Whether the system asks for reduced UI motion: Windows' `MinAnimate` / Visual Effects,
/// macOS' Reduce Motion, Linux's `enable-animations`, or the browser's `prefers-reduced-motion: reduce`.
pub fn system_reduced_motion() -> Option<bool> {
    #[cfg(windows)]
    {
        if let Ok(key) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(r"Control Panel\Desktop\WindowMetrics") // i18n-exempt: a registry path
            && let Ok(val) = key.get_value::<String, _>("MinAnimate") // i18n-exempt: a registry value name
        {
            return Some(val.trim() == "0");
        }
        None
    }
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("defaults").args(["read", "com.apple.universalaccess", "reduceMotion"]).output().ok()?; // i18n-exempt: a command line
        Some(String::from_utf8_lossy(&out.stdout).trim() == "1")
    }
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()?.match_media("(prefers-reduced-motion: reduce)").ok()??.matches().into() // i18n-exempt: a media query
    }
    #[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
    {
        let out = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "enable-animations"]).output().ok().filter(|o| o.status.success())?; // i18n-exempt: a command line
        match String::from_utf8_lossy(&out.stdout).trim() {
            "false" => Some(true),
            "true" => Some(false),
            _ => None,
        }
    }
}

/// Whether the system's apps are set to dark (ADR 0077): Windows' "default app mode"
/// (`AppsUseLightTheme`), macOS' Appearance (`AppleInterfaceStyle`, also while it switches
/// automatically), the desktop portal's `color-scheme` on Linux (GNOME's own setting where there is
/// no portal), the browser's `prefers-color-scheme`. `None`: this system doesn't say. Can block for
/// a moment: call it off the UI thread.
pub fn system_dark_mode() -> Option<bool> {
    #[cfg(windows)]
    {
        let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").ok()?; // i18n-exempt: a registry path
        let light: u32 = key.get_value("AppsUseLightTheme").ok()?; // i18n-exempt: a registry value name
        Some(light == 0)
    }
    #[cfg(target_os = "macos")]
    {
        // The key exists only while the appearance is dark; `defaults` fails when it is missing.
        let out = std::process::Command::new("defaults").args(["read", "-g", "AppleInterfaceStyle"]).output().ok()?; // i18n-exempt: a command line
        Some(out.status.success() && String::from_utf8_lossy(&out.stdout).trim().eq_ignore_ascii_case("dark"))
    }
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()?.match_media("(prefers-color-scheme: dark)").ok()??.matches().into() // i18n-exempt: a media query
    }
    #[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
    {
        portal_color_scheme().or_else(gnome_color_scheme)
    }
}

/// The XDG desktop portal's `org.freedesktop.appearance color-scheme`: 1 prefers dark, 2 light,
/// 0 says nothing.
#[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
fn portal_color_scheme() -> Option<bool> {
    portal_appearance("color-scheme").and_then(scheme_from_portal)
}

#[cfg_attr(any(windows, target_os = "macos", target_arch = "wasm32"), allow(dead_code))]
fn scheme_from_portal(v: u32) -> Option<bool> {
    match v {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

/// GNOME's `color-scheme` (`'prefer-dark'`, `'prefer-light'`, `'default'`), for desktops without
/// the portal setting.
#[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
fn gnome_color_scheme() -> Option<bool> {
    let out = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "color-scheme"]).output().ok().filter(|o| o.status.success())?; // i18n-exempt: a command line
    match String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'') {
        "prefer-dark" => Some(true),
        "prefer-light" => Some(false),
        _ => None,
    }
}

/// The XDG desktop portal's `org.freedesktop.appearance contrast` (1: high), through `gdbus`.
#[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
fn portal_contrast() -> Option<bool> {
    portal_appearance("contrast").map(|v| v == 1)
}

/// One `org.freedesktop.appearance` number from the desktop portal, through `gdbus`.
#[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
fn portal_appearance(key: &str) -> Option<u32> {
    let out = std::process::Command::new("gdbus") // i18n-exempt: a command line
        .args(["call", "--session", "--timeout", "1", "--dest", "org.freedesktop.portal.Desktop", "--object-path", "/org/freedesktop/portal/desktop", "--method", "org.freedesktop.portal.Settings.ReadOne", "org.freedesktop.appearance", key]) // i18n-exempt: a command line
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    parse_portal_uint(&String::from_utf8_lossy(&out.stdout))
}

/// GNOME's own switch, for desktops without the portal setting.
#[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
fn gnome_high_contrast() -> Option<bool> {
    let out = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.a11y.interface", "high-contrast"]).output().ok().filter(|o| o.status.success())?; // i18n-exempt: a command line
    match String::from_utf8_lossy(&out.stdout).trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// The number in a `gdbus` reply such as `(<<uint32 1>>,)` or `(<uint32 0>,)`.
#[cfg_attr(any(windows, target_os = "macos", target_arch = "wasm32"), allow(dead_code))]
fn parse_portal_uint(reply: &str) -> Option<u32> {
    let rest = reply.split("uint32").nth(1)?;
    rest.trim_start().split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// Whether the active fonts can draw ⌘ ⇧ ⌥ ⌃ (set once fonts are installed).
static MAC_GLYPHS: AtomicBool = AtomicBool::new(false);

/// In a browser: whether it runs on a Mac (its command key is ⌘, as egui reads it there).
static WEB_ON_MAC: AtomicBool = AtomicBool::new(false);

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn set_web_on_mac(mac: bool) {
    WEB_ON_MAC.store(mac, Ordering::Relaxed);
}

/// Whose conventions shortcut labels follow: the OS's, or in a browser the computer's under it.
fn keys_os() -> Os {
    if OS == Os::Web && WEB_ON_MAC.load(Ordering::Relaxed) { Os::Mac } else { OS }
}

/// Whether Alt and F10 reach the menu bar (ADR 0064): on Windows, Linux and the web, as their
/// applications do, but not on a Mac (in a browser or not), whose menu conventions differ.
pub fn menu_bar_keys() -> bool {
    keys_os() != Os::Mac
}

/// In a browser: whether the editor takes this key press from the browser, which would
/// otherwise act on it (F5 reloads the page, Ctrl+R too, Ctrl+D bookmarks it, Alt+F opens the
/// browser's menu). `bound` is every chord the editor acts on; `alt_menus` says Alt reaches the
/// menu bar (ADR 0064).
///
/// A key is taken only when the editor uses it, so the browser keeps the rest (F12, Ctrl+T,
/// Alt+D: the ways out of the page by keyboard). Plain typing keys are never taken (that would
/// stop text reaching a text field), nor are cut, copy and paste, which arrive as the
/// browser's clipboard events.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn claims_key(bound: &[(egui::Modifiers, egui::Key)], alt_menus: bool, pressed: egui::Modifiers, key: Option<egui::Key>) -> bool {
    use egui::Key;
    let Some(key) = key else {
        // Alt by itself focuses the browser's own menu; here it focuses the editor's.
        return alt_menus && pressed.alt && !pressed.ctrl && !pressed.command && !pressed.shift;
    };
    let chorded = pressed.ctrl || pressed.command || pressed.alt;
    if chorded && !pressed.alt && matches!(key, Key::C | Key::X | Key::V) {
        return false;
    }
    let function = matches!(key, Key::F1 | Key::F2 | Key::F3 | Key::F4 | Key::F5 | Key::F6 | Key::F7 | Key::F8 | Key::F9 | Key::F10 | Key::F11 | Key::F12);
    if !chorded && !function {
        return false;
    }
    // As egui matches a shortcut: extra Shift or Alt held still presses it. But a plain letter's
    // binding (a tool key) is not a chord to take with Alt held: on a Mac that types a character.
    bound.iter().any(|(m, k)| *k == key && (function || m.ctrl || m.command || m.alt) && pressed.matches_logically(*m))
}

pub fn set_mac_glyphs(available: bool) {
    MAC_GLYPHS.store(available, Ordering::Relaxed);
}

/// A registry shortcut ("Ctrl+Shift+S") as this platform writes it: unchanged on Windows and
/// Linux; "⇧⌘S" on macOS (or "Shift+Cmd+S" when the font lacks the symbols).
pub fn shortcut_label(s: &str) -> String {
    shortcut_label_for(keys_os(), s, MAC_GLYPHS.load(Ordering::Relaxed))
}

pub fn shortcut_label_for(os: Os, s: &str, glyphs: bool) -> String {
    if os != Os::Mac || s.is_empty() {
        return s.to_string();
    }
    // A trailing "+" key ("Ctrl++") must survive the split.
    let (mods, key) = match s.rsplit_once('+') {
        Some((m, "")) => (m.trim_end_matches('+'), "+"),
        Some((m, k)) => (m, k),
        None => ("", s),
    };
    let has = |m: &str| mods.split('+').any(|x| x == m);
    let key = match (key, glyphs) {
        ("Delete", true) => "⌫",
        ("Enter", true) => "↩",
        ("Up", true) => "↑",
        ("Down", true) => "↓",
        ("Left", true) => "←",
        ("Right", true) => "→",
        (k, _) => k,
    };
    // Apple order: Control, Option, Shift, Command. Our "Ctrl" is the command modifier.
    // Held keys that aren't modifiers ("Space+Drag") stay as words, first.
    let mut out = String::new();
    for held in mods.split('+').filter(|m| !m.is_empty() && !matches!(*m, "Alt" | "Shift" | "Ctrl")) {
        out.push_str(held);
        out.push('+');
    }
    for (name, glyph, text) in [("Alt", "⌥", "Option+"), ("Shift", "⇧", "Shift+"), ("Ctrl", "⌘", "Cmd+")] {
        if has(name) {
            out.push_str(if glyphs { glyph } else { text });
        }
    }
    out.push_str(key);
    out
}

// ----- portable mode (ADR 0094) -----------------------------------------------------------------

/// The file that makes a copy of AniCraft portable (ADR 0094): next to the program, above `bin/`
/// in the Linux tar.gz, next to `AniCraft.app` on macOS, or next to the `.AppImage`. The Windows
/// zip and the Linux tar.gz ship with it. Its contents don't matter.
pub const PORTABLE_MARKER: &str = "anicraft-portable";
/// The folder beside the marker where a portable copy keeps everything it would otherwise keep
/// in the user's settings folder.
pub const PORTABLE_DATA: &str = "data";

/// The folder holding the portable marker for a program at `exe`, if this copy is portable: the
/// program's folder; the folder above it when that is the tar.gz's `bin/`; on macOS the folder
/// holding the `.app` (writing inside the bundle would break its signature); for an AppImage the
/// folder holding the `.AppImage` file (`appimage`, from `$APPIMAGE`), since the running image is
/// a read-only mount that goes away. Pure, so each layout is tested with made-up paths.
pub fn portable_root_for(os: Os, exe: &Path, appimage: Option<&Path>, is_file: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    if os == Os::Web {
        return None;
    }
    let mut candidates: Vec<&Path> = Vec::new();
    match appimage.filter(|a| unix_absolute(a) && matches!(os, Os::Linux | Os::Other)) {
        Some(a) => candidates.extend(a.parent()),
        None => {
            let dir = exe.parent()?;
            let bundle = (os == Os::Mac && dir.ends_with("Contents/MacOS")).then(|| dir.parent().and_then(Path::parent)).flatten();
            match bundle.filter(|b| b.extension().is_some_and(|e| e.eq_ignore_ascii_case("app"))) {
                Some(app) => candidates.extend(app.parent()),
                None => {
                    candidates.push(dir);
                    if dir.file_name().is_some_and(|n| n == "bin") {
                        candidates.extend(dir.parent());
                    }
                }
            }
        }
    }
    candidates.into_iter().find(|d| is_file(&d.join(PORTABLE_MARKER))).map(Path::to_path_buf)
}

/// Where this copy keeps its data, decided once at start.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Placement {
    /// The portable data folder, when this copy is portable and the folder can be written; the
    /// Nightly profile root when this process was launched for one.
    pub portable: Option<PathBuf>,
    /// A portable copy whose data folder can't be written (a read-only disc or share): the
    /// folder and why. The user's settings folder is used instead, and Preferences says so.
    pub unwritable: Option<(PathBuf, String)>,
    /// The Nightly profile the Launcher selected: every folder below is inside it (portable, so
    /// [`config_dir_for`] returns it too) and nothing of stable's is read or written.
    pub profile: Option<PathBuf>,
}

/// Whether `dir` can be made and written to (a small probe file, removed again).
#[cfg(not(target_arch = "wasm32"))]
fn writable(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let probe = dir.join(".anicraft-write-test");
    std::fs::write(&probe, b"").map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

/// The placement for a marker folder (`root`, from [`portable_root_for`]), given whether its
/// data folder can be written.
pub fn placement_for(root: Option<&Path>, can_write: &dyn Fn(&Path) -> Result<(), String>) -> Placement {
    let Some(data) = root.map(|r| r.join(PORTABLE_DATA)) else { return Placement::default() };
    match can_write(&data) {
        Ok(()) => Placement { portable: Some(data), unwritable: None, profile: None },
        Err(e) => Placement { portable: None, unwritable: Some((data, e)), profile: None },
    }
}

/// This copy's placement (portable or installed), decided once: the one switch every folder
/// below goes through.
pub fn placement() -> &'static Placement {
    static PLACEMENT: std::sync::OnceLock<Placement> = std::sync::OnceLock::new();
    PLACEMENT.get_or_init(|| {
        #[cfg(target_arch = "wasm32")]
        return Placement::default();
        #[cfg(not(target_arch = "wasm32"))]
        {
            // A Nightly profile replaces the portable and installed layouts wholesale: its root
            // was validated before the first folder below was opened (`profile_root`, which also
            // probed that it is writable), so nothing of stable's is consulted.
            if let Some(root) = crate::launch_profile::current().root() {
                return Placement { portable: Some(root.to_path_buf()), unwritable: None, profile: Some(root.to_path_buf()) };
            }
            let Ok(exe) = std::env::current_exe() else { return Placement::default() };
            let root = portable_root_for(OS, &exe, appimage().as_deref(), &|p| p.is_file());
            placement_for(root.as_deref(), &writable)
        }
    })
}

/// The AppImage this copy runs from (`$APPIMAGE`, set by the AppImage runtime): Linux only, an
/// absolute path to a file that is there.
pub fn appimage() -> Option<PathBuf> {
    if !matches!(OS, Os::Linux | Os::Other) {
        return None;
    }
    std::env::var_os("APPIMAGE").filter(|v| !v.is_empty()).map(PathBuf::from).filter(|p| p.is_absolute() && p.is_file())
}

/// The user's data folder for desktop files (`$XDG_DATA_HOME`, default `~/.local/share`), where
/// AppImage desktop integration writes (ADR 0094). A relative `$XDG_DATA_HOME` is ignored, as the
/// XDG Base Directory spec says.
pub fn data_home_for(env: &dyn Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    env("XDG_DATA_HOME").filter(|p| unix_absolute(p)).or_else(|| env("HOME").filter(|h| unix_absolute(h)).map(|h| h.join(".local").join("share")))
}

/// Absolute on this system, or `/…` (a Linux path, so the Linux rules are tested on any OS).
fn unix_absolute(p: &Path) -> bool {
    p.is_absolute() || p.has_root()
}

/// [`data_home_for`] with this process's environment.
pub fn data_home() -> Option<PathBuf> {
    data_home_for(&|k| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from))
}

/// The user's settings folder on `os`, from the environment `env`: %APPDATA%\AnimateStrike,
/// ~/Library/Application Support/AnimateStrike, or $XDG_CONFIG_HOME/animatestrike (default
/// ~/.config/animatestrike). A portable copy's data folder (`portable`) wins over all of them.
pub fn config_dir_for(os: Os, portable: Option<&Path>, env: &dyn Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    if let Some(p) = portable {
        return Some(p.to_path_buf());
    }
    match os {
        Os::Windows => env("APPDATA").map(|p| p.join(crate::brand::DATA_DIR_NAME)),
        Os::Mac => env("HOME").map(|p| p.join("Library").join("Application Support").join(crate::brand::DATA_DIR_NAME)), // i18n-exempt: folder names
        // A web page has no folders: settings go to browser storage (`load_settings`).
        Os::Web => None,
        Os::Linux | Os::Other => env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config"))).map(|p| p.join(crate::brand::LINUX_DATA_DIR_NAME)),
    }
}

/// Where preferences, autosave, logs, plug-ins, templates and thumbnails live: the portable data
/// folder, or the user's settings folder ([`config_dir_for`]).
pub fn config_dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(d) = TEST_CONFIG_DIR.with(|d| d.borrow().clone()) {
        return Some(d);
    }
    config_dir_for(OS, placement().portable.as_deref(), &|k| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from))
}

/// Every folder AniCraft keeps things in, for Preferences › About: `(name, folder)`, the name
/// English (translated where shown).
pub fn places() -> Vec<(&'static str, Option<PathBuf>)> {
    if WEB {
        return Vec::new();
    }
    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    let mut v = vec![(tr_noop!("Preferences"), config_dir()), (tr_noop!("Autosave"), recovery_dir()), (tr_noop!("Logs"), log_dir()), (tr_noop!("Plug-ins"), plugins_dir()), (tr_noop!("Templates"), templates_dir()), (tr_noop!("Saved commands"), commands_dir())];
    #[cfg(not(target_arch = "wasm32"))]
    v.push((tr_noop!("User guide"), Some(guide_dir())));
    v
}

/// Where crash-recovery copies live (ADR 0015): `Recovery` in the settings folder.
/// `ANICRAFT_RECOVERY_DIR` points it elsewhere (tests, portable installs).
pub fn recovery_dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(d) = TEST_RECOVERY_DIR.with(|d| d.borrow().clone()) {
        return Some(d);
    }
    match std::env::var_os("ANICRAFT_RECOVERY_DIR").filter(|v| !v.is_empty()) {
        Some(d) => Some(PathBuf::from(d)),
        None => config_dir().map(|d| d.join("Recovery")), // i18n-exempt: a folder name
    }
}

/// Writes a file only this user may read (the control port's token, ADR 0104), making its folder
/// first. On Windows the settings folder (%APPDATA%) is already private to the user; elsewhere
/// the file is made owner-only (0600). The file is always a new one: an older file (or a link
/// someone left under its name) is removed first, never written through, and the new file is
/// made exclusively, so it has this mode from the start.
#[cfg(not(target_arch = "wasm32"))]
pub fn write_private_file(path: &std::path::Path, contents: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(path)?;
    f.write_all(contents)?;
    f.sync_all()
}

/// What showing a file where it is kept is called on this system (a document tab's menu, ADR
/// 0112).
pub fn reveal_label() -> &'static str {
    match OS {
        Os::Mac => tr!("Reveal in Finder"),
        Os::Windows => tr!("Show in File Explorer"),
        _ => tr!("Show in Folder"),
    }
}

/// Opens the system's file manager on `path`'s folder, with the file picked where the system
/// can do that (Explorer and the Finder; elsewhere the folder opens).
pub fn reveal_in_folder(path: &Path) -> Result<(), String> {
    // Tests click every control: they never start another program. A browser has no folders.
    if cfg!(test) || WEB {
        return Ok(());
    }
    let mut cmd = match OS {
        Os::Windows => {
            let mut c = std::process::Command::new("explorer");
            c.arg(format!("/select,{}", path.display()));
            c
        }
        Os::Mac => {
            let mut c = std::process::Command::new("open");
            c.arg("-R").arg(path);
            c
        }
        _ => {
            let mut c = std::process::Command::new("xdg-open");
            c.arg(path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new(".")));
            c
        }
    };
    cmd.spawn().map(|_| ()).map_err(|e| tr!("could not show {path}: {e}", path = path.display(), e = e))
}

/// Whether the recovery folder was chosen explicitly (screenshot runs only touch it then).
pub fn recovery_dir_overridden() -> bool {
    #[cfg(test)]
    if TEST_RECOVERY_DIR.with(|d| d.borrow().is_some()) {
        return true;
    }
    std::env::var_os("ANICRAFT_RECOVERY_DIR").is_some_and(|v| !v.is_empty())
}

#[cfg(test)]
thread_local! {
    /// A test's own settings folder (each test runs on its own thread, so no other sees it).
    static TEST_CONFIG_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
    /// A test's own recovery folder (each test runs on its own thread, so no other sees it).
    static TEST_RECOVERY_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Points this test's apps at a settings folder of its own (`None`: back to none).
#[cfg(test)]
pub fn set_config_dir_for_tests(dir: Option<PathBuf>) {
    TEST_CONFIG_DIR.with(|d| *d.borrow_mut() = dir);
}

/// Points this test's apps at a recovery folder of its own (`None`: back to none).
#[cfg(test)]
pub fn set_recovery_dir_for_tests(dir: Option<PathBuf>) {
    TEST_RECOVERY_DIR.with(|d| *d.borrow_mut() = dir);
}

/// Where Help › User Guide writes the bundled book (ADR 0069): the system's cache folder
/// (%LOCALAPPDATA%, ~/Library/Caches, $XDG_CACHE_HOME or ~/.cache), else the temporary folder;
/// `Cache` in the data folder of a portable copy.
#[cfg(not(target_arch = "wasm32"))]
pub fn guide_dir() -> PathBuf {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let cache = match placement().portable.as_ref() {
        Some(data) => Some(data.join("Cache")), // i18n-exempt: a folder name
        None => match OS {
            Os::Windows => env("LOCALAPPDATA").map(|p| p.join(crate::brand::DATA_DIR_NAME)),
            Os::Mac => env("HOME").map(|p| p.join("Library").join("Caches").join(crate::brand::DATA_DIR_NAME)), // i18n-exempt: folder names
            Os::Web => None,
            Os::Linux | Os::Other => env("XDG_CACHE_HOME").or_else(|| env("HOME").map(|h| h.join(".cache"))).map(|p| p.join(crate::brand::LINUX_DATA_DIR_NAME)),
        },
    };
    cache.unwrap_or_else(|| std::env::temp_dir().join(crate::brand::DATA_DIR_NAME)).join(format!("guide-{}", env!("CARGO_PKG_VERSION"))) // i18n-exempt: a folder name
}

/// Help › User Guide (ADR 0069): the book bundled in the app, written to [`guide_dir`] and
/// opened in the default browser, so it works offline. The web build serves the same pages
/// beside the editor (`scripts/build-web.sh`) and opens them in a new tab.
pub fn open_user_guide() -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let dir = guide_dir();
        anicraft_guide::write_site(&dir).map_err(|e| tr!("could not write the user guide to {path}: {e}", path = dir.display(), e = e))?;
        crate::app::open_in_system(&dir.join("index.html"))
    }
    #[cfg(target_arch = "wasm32")]
    {
        crate::web::open_page("guide/index.html")
    }
}

/// Context help and search (ADR 0096): the bundled book at `page` (a page of the book with its
/// anchor, `timeline.html#onion-skin`). A `file://` page opened by the system loses its anchor
/// on some systems, so the desktop writes a page beside the book that sends the browser on.
pub fn open_user_guide_at(page: &str) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Tests press F1 and click every control: they never write to the cache or open a browser.
        if cfg!(test) {
            return Ok(());
        }
        let dir = guide_dir();
        anicraft_guide::write_site(&dir).map_err(|e| tr!("could not write the user guide to {path}: {e}", path = dir.display(), e = e))?;
        let help = dir.join(anicraft_guide::HELP_PAGE);
        std::fs::write(&help, anicraft_guide::redirect_page(page)).map_err(|e| tr!("could not write the user guide to {path}: {e}", path = dir.display(), e = e))?;
        crate::app::open_in_system(&help)
    }
    #[cfg(target_arch = "wasm32")]
    {
        crate::web::open_page(&format!("guide/{page}"))
    }
}

/// Where settings are kept, for Preferences (in the interface language).
pub fn settings_place() -> String {
    if WEB {
        return tr!("this browser's storage for this site").into();
    }
    config_dir().map_or_else(|| tr!("memory only").to_string(), |d| d.display().to_string())
}

/// The saved preferences (JSON): `prefs.json` in the settings folder, or browser storage.
pub fn load_settings() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    return crate::web::storage_get(crate::web::PREFS_KEY);
    #[cfg(not(target_arch = "wasm32"))]
    config_dir().and_then(|d| std::fs::read_to_string(d.join("prefs.json")).ok())
}

/// Saves the preferences; on disk atomically (temp file + rename).
pub fn save_settings(json: &str) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    return crate::web::storage_set(crate::web::PREFS_KEY, json);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let dir = config_dir().ok_or(tr!("no settings folder on this system"))?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let (path, tmp) = (dir.join("prefs.json"), dir.join("prefs.json.tmp"));
        std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }
}

/// A recent file's start-screen picture (ADR 0059): `Thumbnails/<key>.png` in the settings
/// folder, or browser storage on the web. `None` when there is none yet.
pub fn load_thumbnail(key: &str) -> Option<Vec<u8>> {
    #[cfg(target_arch = "wasm32")]
    return crate::web::storage_get(&format!("anicraft.thumb.{key}")).and_then(|t| anicraft_engine::doc::base64_decode(&t));
    #[cfg(not(target_arch = "wasm32"))]
    config_dir().and_then(|d| read_thumbnail_file(&d.join("Thumbnails").join(format!("{key}.png")))) // i18n-exempt: a folder name
}

/// The most a picture file beside a recent file or a template may weigh: they are at most
/// 240x135 PNGs, so anything bigger is not one of ours.
pub(crate) const MAX_THUMBNAIL_BYTES: u64 = 1 << 20;

/// A start-screen picture file's bytes, or `None` when it can't be read or is over
/// [`MAX_THUMBNAIL_BYTES`]. It reads at most one byte past the cap: that extra byte is what tells
/// a file of exactly the cap (kept) from a bigger one (refused), and nothing beyond it is read,
/// so a huge or sparse file in a shared template folder can't exhaust memory before the PNG
/// decoder's own limits apply.
pub fn read_thumbnail_file(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(MAX_THUMBNAIL_BYTES + 1).read_to_end(&mut bytes).ok()?;
    u64::try_from(bytes.len()).is_ok_and(|n| n <= MAX_THUMBNAIL_BYTES).then_some(bytes)
}

/// Whether a recent file has a picture kept at all, whether or not it can be shown: a stored
/// value under its key on the web, or a `Thumbnails/<key>.png` file beside the settings on the
/// desktop. Reads no picture bytes, so an oversized or undecodable one still counts as present.
pub fn thumbnail_present(key: &str) -> bool {
    #[cfg(target_arch = "wasm32")]
    return crate::web::storage_get(&format!("anicraft.thumb.{key}")).is_some();
    #[cfg(not(target_arch = "wasm32"))]
    config_dir().is_some_and(|d| thumbnail_file_present(&d.join("Thumbnails").join(format!("{key}.png")))) // i18n-exempt: a folder name
}

/// Whether `path` exists as a file, judged from its metadata alone: a picture [`read_thumbnail_file`]
/// refuses (too big, or unreadable) still counts as present.
#[cfg(not(target_arch = "wasm32"))]
pub fn thumbnail_file_present(path: &Path) -> bool {
    path.metadata().is_ok_and(|m| m.is_file())
}

/// Keeps a recent file's picture (a small PNG) for the start screen.
pub fn save_thumbnail(key: &str, png: &[u8]) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    return crate::web::storage_set(&format!("anicraft.thumb.{key}"), &anicraft_engine::doc::base64_encode(png));
    #[cfg(not(target_arch = "wasm32"))]
    {
        let dir = config_dir().ok_or(tr!("no settings folder on this system"))?.join("Thumbnails"); // i18n-exempt: a folder name
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let (path, tmp) = (dir.join(format!("{key}.png")), dir.join(format!("{key}.png.tmp")));
        std::fs::write(&tmp, png).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }
}

/// Why this build can't run `cmd`, if it can't: a web page can't start ffmpeg or keep files in
/// a folder of the computer (ADR 0036). The desktop app runs everything.
pub fn unavailable(cmd: &str) -> Option<&'static str> {
    if !WEB {
        return None;
    }
    match cmd {
        "file.export_video" => Some(tr_noop!("Video export runs ffmpeg, which a web browser can't start: use the desktop app, or export an animated GIF or a PNG sequence")),
        "file.import_video" | "file.video_info" | "layer.set_video" => Some(tr_noop!("Importing video runs ffmpeg, which a web browser can't start: use the desktop app, or import the frames as PNG images")),
        "plugin.install" | "plugin.remove" | "plugin.reload" => Some(tr_noop!("Plug-ins are installed into a folder on your computer: use the desktop app")),
        "desktop.integrate" | "desktop.remove" | "desktop.status" => Some(tr_noop!("The applications menu belongs to an AppImage on Linux: use the desktop app")),
        "file.save_as_template" => Some(tr_noop!("Your templates are kept in a folder on your computer: use the desktop app (the built-in templates work here)")),
        _ => None,
    }
}

/// Where the user's templates live (ADR 0065): `Templates` in the settings folder, one folder
/// per category. `ANICRAFT_TEMPLATES_DIR` points it elsewhere (tests, screenshots, portable
/// installs). None in a browser, which has no folders to keep them in.
pub fn templates_dir() -> Option<PathBuf> {
    if WEB {
        return None;
    }
    match std::env::var_os("ANICRAFT_TEMPLATES_DIR").filter(|v| !v.is_empty()) {
        Some(d) => Some(PathBuf::from(d)),
        None => config_dir().map(|d| d.join("Templates")), // i18n-exempt: a folder name
    }
}

/// Where saved commands live (ADR 0097): `Commands` in the settings folder, one small JSON file
/// each. `ANICRAFT_COMMANDS_DIR` points it elsewhere (tests, screenshots). None in a browser,
/// which has no folders to keep them in.
pub fn commands_dir() -> Option<PathBuf> {
    if WEB {
        return None;
    }
    match std::env::var_os("ANICRAFT_COMMANDS_DIR").filter(|v| !v.is_empty()) {
        Some(d) => Some(PathBuf::from(d)),
        None => config_dir().map(|d| d.join("Commands")), // i18n-exempt: a folder name
    }
}

/// Where the user's themes live (ADR 0117): `themes` in the settings folder (the portable
/// `data` folder in a portable copy, ADR 0094), one small JSON file each. `ANICRAFT_THEMES_DIR`
/// points it elsewhere (screenshots, theme development). None in a browser, which has no
/// folders to keep them in.
pub fn themes_dir() -> Option<PathBuf> {
    if WEB {
        return None;
    }
    match std::env::var_os("ANICRAFT_THEMES_DIR").filter(|v| !v.is_empty()) {
        Some(d) => Some(PathBuf::from(d)),
        None => config_dir().map(|d| d.join("themes")),
    }
}

/// Opens the system's file manager showing what is in the folder `dir`.
pub fn open_folder(dir: &Path) -> Result<(), String> {
    // Tests click every control: they never start another program. A browser has no folders.
    if cfg!(test) || WEB {
        return Ok(());
    }
    let program = match OS {
        Os::Windows => "explorer",
        Os::Mac => "open",
        _ => "xdg-open",
    };
    std::process::Command::new(program).arg(dir).spawn().map(|_| ()).map_err(|e| tr!("could not show {path}: {e}", path = dir.display(), e = e))
}

/// Where installed plug-ins live: a `plugins` folder in the settings folder (ADR 0017).
pub fn plugins_dir() -> Option<PathBuf> {
    config_dir().map(|d| d.join("plugins"))
}

/// The app id, one value everywhere: the window's Wayland app_id and X11 class, the
/// Linux desktop entry, AppStream and MIME package names, the Flatpak id and the macOS bundle id.
pub const APP_ID: &str = crate::brand::APP_ID;

/// The Nightly window identity: the Wayland app_id / X11 class and the Windows AUMID
/// (`src/process_identity.rs`), so docks, taskbars and window rules keep Nightly apart from
/// Stable. The package and bundle use `APP_ID_NIGHTLY` instead; they are two different strings.
pub const APP_ID_NIGHTLY: &str = crate::brand::APP_ID_NIGHTLY;

/// The package, macOS bundle and Launcher identity of the Nightly flavor.
#[allow(dead_code)]
pub const APP_ID_NIGHTLY_PACKAGE: &str = crate::brand::APP_ID_NIGHTLY_PACKAGE;

/// Which channel this process is: `Stable`, or the Nightly column selected before the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchIdentity {
    Stable,
    NightlyV1,
}

static IDENTITY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Set once, before the first icon, window or folder is touched.
pub fn select_identity(identity: LaunchIdentity) -> Result<(), String> {
    let value = match identity {
        LaunchIdentity::Stable => 1,
        LaunchIdentity::NightlyV1 => 2,
    };
    IDENTITY
        .compare_exchange(0, value, std::sync::atomic::Ordering::AcqRel, std::sync::atomic::Ordering::Acquire)
        .map(|_| ())
        .map_err(|_| tr!("the window launch identity was already selected").into())
}

pub fn identity() -> LaunchIdentity {
    if IDENTITY.load(std::sync::atomic::Ordering::Acquire) == 2 { LaunchIdentity::NightlyV1 } else { LaunchIdentity::Stable }
}

/// The window's app id for a channel: stable keeps its implicit one where Windows needs it.
pub const fn app_id_for(identity: LaunchIdentity) -> &'static str {
    match identity {
        LaunchIdentity::Stable => APP_ID,
        LaunchIdentity::NightlyV1 => APP_ID_NIGHTLY,
    }
}

pub fn app_id() -> &'static str {
    app_id_for(identity())
}

/// The name the window, the About box and the taskbar show. A product name, so it is not
/// translated (the channel is said in text, never only in the art).
pub const fn name_for(identity: LaunchIdentity) -> &'static str {
    match identity {
        LaunchIdentity::Stable => tr_noop!("AnimateStrike"),
        LaunchIdentity::NightlyV1 => tr_noop!("AnimateStrike Nightly"),
    }
}

pub fn name() -> &'static str {
    name_for(identity())
}

/// Whether the services that belong to one installed copy may run: the updater, the control
/// port, the agent link and the applications-menu entry. Nightly has none of them.
pub fn stable_services_allowed() -> bool {
    identity() == LaunchIdentity::Stable
}

/// Main-window chrome. Keep the native title bar on macOS so it cannot cover the egui menu row.
/// Windows and Linux use their native frames too.
#[cfg(not(target_arch = "wasm32"))]
pub fn viewport(b: egui::ViewportBuilder) -> egui::ViewportBuilder {
    // The Wayland app_id / X11 class: docks match it to the installed desktop entry
    // (packaging/linux/ai.storyteller.anicraft.desktop) for the icon and the launcher. Nightly
    // has its own id, so window rules and docks never group the two.
    chrome(OS, b.with_app_id(app_id()).with_icon(app_icon()))
}

/// The window chrome for `os`. The egui menu row is ordinary window content, below the native
/// title bar on macOS. Full-size content view put that row behind the title bar on real Macs
/// (#187), so use the standard frame until we can position the native traffic lights explicitly.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn chrome(_os: Os, b: egui::ViewportBuilder) -> egui::ViewportBuilder {
    b
}

/// Another window of the app (Test Movie, ADR 0062): the same app id, so docks and taskbars group
/// it with the editor, and the same icon. Native frames everywhere.
pub fn secondary_window(b: egui::ViewportBuilder) -> egui::ViewportBuilder {
    #[cfg(not(target_arch = "wasm32"))]
    return b.with_app_id(app_id()).with_icon(app_icon());
    #[cfg(target_arch = "wasm32")]
    b
}

/// The window, Dock, taskbar and app-switcher icon (`assets/branding/AnimateStrike-128.rgba`).
#[cfg(not(target_arch = "wasm32"))]
fn app_icon() -> egui::IconData {
    crate::brand::app_icon()
}

/// No extra inset is needed: the menu row sits below the native title bar.
pub fn menu_inset() -> f32 {
    0.0
}

// ----- more than one window (ADR 0062) ---------------------------------------------------------

/// Where Test Movie plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovieHost {
    /// A window of its own on the desktop (an egui immediate viewport).
    Window,
    /// A floating window inside the editor, and why.
    Inside(Inside),
}

/// Why Test Movie plays inside the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inside {
    /// Preferences › Test Movie says so.
    Chosen,
    /// A web page has one window (ADR 0036).
    WebPage,
    /// The windowing layer can't open another window here.
    NoWindows,
}

impl Inside {
    /// What the floating window says about it (English: translated where it is shown); nothing
    /// when the user chose it.
    pub fn note(self) -> Option<&'static str> {
        match self {
            Inside::Chosen => None,
            Inside::WebPage => Some(tr_noop!("Inside the editor: a web page can't open a window of its own")),
            Inside::NoWindows => Some(tr_noop!("Inside the editor: this system can't open another window for it")),
        }
    }
}

/// Where Test Movie plays, given whether egui embeds viewports (eframe sets that on the web and
/// wherever it has no multi-window support) and the user's choice.
pub fn movie_host(embed_viewports: bool, own_window: bool) -> MovieHost {
    movie_host_for(OS, embed_viewports, own_window)
}

pub fn movie_host_for(os: Os, embed_viewports: bool, own_window: bool) -> MovieHost {
    if os == Os::Web {
        MovieHost::Inside(Inside::WebPage)
    } else if embed_viewports {
        MovieHost::Inside(Inside::NoWindows)
    } else if !own_window {
        MovieHost::Inside(Inside::Chosen)
    } else {
        MovieHost::Window
    }
}

/// Whether AniCraft can put a window back where it was. Wayland never tells an app where its
/// windows are, nor lets it place them: the desktop does.
pub fn window_positions() -> bool {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    window_positions_for(OS, env("WAYLAND_DISPLAY").is_some(), env("WINIT_UNIX_BACKEND").as_deref())
}

/// winit picks Wayland when `WAYLAND_DISPLAY` is set, unless `WINIT_UNIX_BACKEND=x11`.
pub fn window_positions_for(os: Os, wayland_display: bool, winit_backend: Option<&str>) -> bool {
    match os {
        Os::Linux | Os::Other => !wayland_display || winit_backend.is_some_and(|b| b.eq_ignore_ascii_case("x11")),
        Os::Web => false,
        Os::Mac | Os::Windows => true,
    }
}

/// A remembered window corner, if it can still be used: finite, and on or beside the screen the
/// editor is on (a monitor to its left or right is fine; a window lost far off-screen isn't).
pub fn usable_position(at: [f32; 2], monitor: Option<egui::Vec2>) -> Option<egui::Pos2> {
    let [x, y] = at;
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let m = monitor.filter(|m| m.x > 0.0 && m.y > 0.0).unwrap_or(egui::vec2(16384.0, 16384.0));
    let ok = x >= -m.x && x <= 2.0 * m.x - 64.0 && y >= -m.y && y <= 2.0 * m.y - 64.0;
    ok.then(|| egui::pos2(x, y))
}

// ----- documents the system asks AniCraft to open (ADR 0062) ------------------------------------

/// Something the system asked of the running app, outside its windows.
// Only macOS hands documents to a running app; elsewhere the tests make requests.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SystemRequest {
    /// Open these files (macOS: a double-click in Finder, a drop on the Dock icon, Open With).
    Open(Vec<PathBuf>),
    /// Quit (macOS: the Dock's Quit, logging out): through the unsaved-changes guard.
    Quit,
}

thread_local! {
    /// Requests not yet handled. Filled on the main thread (AppKit calls back there), read by
    /// the frame on the same thread.
    static REQUESTS: std::cell::RefCell<Vec<SystemRequest>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Most requests kept between two frames (a flood of Apple Events can't grow memory).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const MAX_REQUESTS: usize = 64;

/// Queues a request for the next frame.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn push_request(r: SystemRequest) {
    REQUESTS.with(|q| {
        let mut q = q.borrow_mut();
        if q.len() < MAX_REQUESTS {
            q.push(r);
        }
    });
}

/// The requests that arrived since the last frame, in order.
pub fn take_requests() -> Vec<SystemRequest> {
    #[cfg(target_os = "macos")]
    MAC_INBOX.with(|i| {
        if let Some(inbox) = i.borrow().as_ref() {
            for e in inbox.drain() {
                push_request(match e {
                    fmv_macos_events::Event::Open(paths) => SystemRequest::Open(paths),
                    fmv_macos_events::Event::Quit => SystemRequest::Quit,
                });
            }
        }
    });
    REQUESTS.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

#[cfg(target_os = "macos")]
thread_local! {
    static MAC_INBOX: std::cell::RefCell<Option<fmv_macos_events::Inbox>> = const { std::cell::RefCell::new(None) };
}

/// Listens for documents the system hands over while AniCraft runs. Keep the result until the
/// event loop returns. On macOS it must start before the event loop does, so the document that
/// launched the app (sent as an Apple Event, not on the command line) isn't missed. Windows and
/// Linux pass that document on the command line (`main`), and a second document starts a second
/// AniCraft, so there is nothing to listen for there.
pub struct DocumentListener {
    #[cfg(target_os = "macos")]
    _registration: fmv_macos_events::Registration,
}

#[cfg(not(target_arch = "wasm32"))]
pub fn listen_for_documents() -> DocumentListener {
    #[cfg(target_os = "macos")]
    {
        let (registration, inbox) = fmv_macos_events::Registration::install();
        MAC_INBOX.with(|i| *i.borrow_mut() = Some(inbox));
        DocumentListener { _registration: registration }
    }
    #[cfg(not(target_os = "macos"))]
    DocumentListener {}
}

/// A request that arrives while the app is idle wakes it.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
pub fn wake_on_requests(ctx: &egui::Context) {
    #[cfg(target_os = "macos")]
    MAC_INBOX.with(|i| {
        if let Some(inbox) = i.borrow().as_ref() {
            let ctx = ctx.clone();
            inbox.set_wake(move || ctx.request_repaint());
        }
    });
}

/// Arguments the system adds that aren't files: macOS before 10.9 passed `-psn_0_12345` (the
/// process serial number) to apps started from Finder.
pub fn is_system_argument(arg: &str) -> bool {
    arg.starts_with("-psn_")
}

/// Memory the stage keeps drawn frames in on `os` (the frames around the playhead, so scrubbing
/// and playing don't draw them again). A browser tab's memory is one block that only grows and
/// is small next to a computer's (#314: a 24-frame document took 900 MB in the web version,
/// most of it this cache filling to the desktop's budget), so the web keeps a third of it:
/// 30 frames of a 1920 x 1080 stage.
pub fn stage_cache_bytes(os: Os) -> usize {
    match os {
        Os::Web => 256 * 1024 * 1024,
        _ => anicraft_engine::render_service::DEFAULT_CACHE_BYTES,
    }
}

/// The window's graphics asked for by `--renderer` / `ANICRAFT_RENDERER`, if any: `gl`,
/// `wgpu` (automatic), `vulkan`, `dx12` or `metal`. Before #207 the last three all meant `wgpu`.
#[cfg(not(target_arch = "wasm32"))]
pub fn forced_backend(arg: Option<&str>) -> Option<WindowBackend> {
    let v = arg.map(str::to_owned).or_else(|| std::env::var("ANICRAFT_RENDERER").ok())?;
    match v.trim().to_ascii_lowercase().as_str() {
        "gl" | "glow" | "opengl" => Some(WindowBackend::OpenGl),
        "wgpu" | "auto" => Some(WindowBackend::Auto),
        "vulkan" => Some(WindowBackend::Vulkan),
        "dx12" | "d3d12" | "directx" => Some(WindowBackend::Dx12),
        "metal" => Some(WindowBackend::Metal),
        _ => None,
    }
}

/// The ways to open the window on `os`, in the order Automatic tries them (`startup`, #207):
/// each a graphics interface and whether to ask for the low-power GPU. On a laptop with two
/// GPUs (a Surface Book, most gaming laptops) the integrated one drives the display, so the
/// second try is the system's own interface on it; OpenGL is the last resort everywhere.
pub fn window_attempts(os: Os) -> Vec<(WindowBackend, bool)> {
    match os {
        Os::Windows => vec![(WindowBackend::Auto, false), (WindowBackend::Dx12, true), (WindowBackend::OpenGl, false)],
        Os::Mac => vec![(WindowBackend::Auto, false), (WindowBackend::Metal, true), (WindowBackend::OpenGl, false)],
        _ => vec![(WindowBackend::Auto, false), (WindowBackend::Vulkan, true), (WindowBackend::OpenGl, false)],
    }
}

/// The window graphics Preferences offers on `os`.
pub fn window_backends(os: Os) -> &'static [WindowBackend] {
    match os {
        Os::Windows => &[WindowBackend::Auto, WindowBackend::Dx12, WindowBackend::Vulkan, WindowBackend::OpenGl],
        Os::Mac => &[WindowBackend::Auto, WindowBackend::Metal, WindowBackend::OpenGl],
        Os::Web => &[],
        _ => &[WindowBackend::Auto, WindowBackend::Vulkan, WindowBackend::OpenGl],
    }
}

/// Where the start-up log goes (#207): `Logs` in the settings folder. `ANICRAFT_LOG_DIR`
/// points it elsewhere (tests, portable installs).
pub fn log_dir() -> Option<PathBuf> {
    match std::env::var_os("ANICRAFT_LOG_DIR").filter(|v| !v.is_empty()) {
        Some(d) => Some(PathBuf::from(d)),
        None => config_dir().map(|d| d.join("Logs")), // i18n-exempt: a folder name
    }
}

// ----- native file dialogs ----------------------------------------------------------------------

/// File type filters per command: the filter's name (English, translated where it is shown)
/// and its extensions.
pub fn filters(cmd: &str) -> (&'static str, &'static [&'static str]) {
    match cmd {
        "file.export_png" => (tr_noop!("PNG image"), &["png"]),
        "file.export_gif" => (tr_noop!("Animated GIF"), &["gif"]),
        "file.export_apng" => (tr_noop!("Animated PNG"), &["png", "apng"]),
        "file.export_webp" => (tr_noop!("Animated WebP"), &["webp"]),
        "file.export_svg" => (tr_noop!("SVG image"), &["svg"]),
        "file.export_lottie" => (tr_noop!("Lottie animation"), &["json"]),
        "file.export_html" => (tr_noop!("Web page"), &["html", "htm"]),
        "file.import" => (tr_noop!("Drawing, image or sound"), &["svg", "png", "jpg", "jpeg", "bmp", "webp", "gif", "psd", "wav", "wave", "ogg", "oga", "mp3"]),
        "file.import_to_library" => (tr_noop!("Sound, image or drawing"), &["wav", "wave", "ogg", "oga", "mp3", "png", "jpg", "jpeg", "bmp", "webp", "gif", "svg"]),
        "file.export_audio" => (tr_noop!("WAV sound"), &["wav"]),
        "file.export_sprite_sheet" => (tr_noop!("PNG sprite sheet"), &["png"]),
        "file.export_video" => (tr_noop!("Video (WebM or MP4)"), &["webm", "mp4"]),
        // Whatever the ffmpeg on this computer reads (ADR 0116); these are the common ones.
        "file.import_video" | "layer.set_video" => (tr_noop!("Video"), &["mp4", "mov", "m4v", "webm", "mkv", "avi", "mpg", "mpeg", "wmv", "flv", "ogv", "gif"]),
        // Opening also imports .fla archives, .xfl packages and Lottie animations.
        "file.open" => (tr_noop!("Documents"), &["anicraft", "fla", "xfl", "lottie", "json"]),
        "plugin.install" => (tr_noop!("WebAssembly plug-in"), &["wasm"]),
        "macro.run" | "macro.import" => (tr_noop!("Saved command"), &["json"]),
        "brush.preset_export" | "brush.preset_import" => (tr_noop!("Brush set"), &["json"]),
        "filter.preset_export" | "filter.preset_import" => (tr_noop!("Filter preset file"), &["json"]),
        "swatch.export" => (tr_noop!("Swatch file"), &["json"]),
        "swatch.import" => (tr_noop!("Swatch file or GIMP palette"), &["json", "gpl"]),
        "data.import_table" => (tr_noop!("Data table (CSV, TSV or JSON)"), &["csv", "tsv", "tab", "txt", "json"]),
        _ => (tr_noop!("AnimateStrike document"), &["anicraft"]),
    }
}

/// Commands that read a file the user picks (the others write one, or a folder of them).
pub fn reads_file(cmd: &str) -> bool {
    matches!(cmd, "file.open" | "plugin.install" | "file.import" | "file.import_video" | "layer.set_video" | "file.import_to_library" | "brush.preset_import" | "filter.preset_import" | "swatch.import" | "data.import_table" | "macro.run" | "macro.import")
}

/// A save dialog's suggestion split into the folder it opens in and the name in its field: a
/// full path ("/art/walk.anicraft", the file the document has or, for an import, beside the
/// Animate file) opens in its folder when that exists; a bare name opens wherever the platform
/// last did.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn split_suggestion(default_name: &str) -> (Option<PathBuf>, String) {
    let path = std::path::Path::new(default_name);
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty() && d.is_dir()).map(std::path::Path::to_path_buf);
    let name = path.file_name().map_or_else(|| default_name.to_string(), |n| n.to_string_lossy().into_owned());
    (dir, name)
}

/// Shows the platform's own dialog (Windows common dialog, macOS panel, Linux XDG portal), with
/// `title` already in the interface language. `None` when cancelled.
#[cfg(all(not(target_arch = "wasm32"), not(target_os = "macos")))]
pub fn file_dialog(cmd: &str, title: &str, default_name: &str) -> Option<PathBuf> {
    let (label, exts) = filters(cmd);
    let (label, d) = (crate::i18n::t(label), rfd::FileDialog::new().set_title(title));
    match cmd {
        c if reads_file(c) => d.add_filter(label, exts).pick_file(),
        "file.export_png_sequence" | "file.export_svg_sequence" => d.pick_folder(),
        _ => {
            let (dir, name) = split_suggestion(default_name);
            let d = d.add_filter(label, exts).set_file_name(name);
            match dir {
                Some(dir) => d.set_directory(dir),
                None => d,
            }
            .save_file()
        }
    }
}

/// The answer of a file dialog to come: the path picked, `None` when cancelled.
#[cfg(not(target_arch = "wasm32"))]
pub type FileAnswer = std::sync::mpsc::Receiver<Option<PathBuf>>;

/// Shows the file dialog for `cmd` on `window`; the answer arrives on the receiver and wakes `ui`. `None`
/// when the dialog could not be shown. Elsewhere the dialog blocks and has answered on return.
/// macOS shows it as a sheet instead: run in line, the panel's modal loop sits inside winit's
/// event handler, and the end of a resize of the panel re-enters it and aborts the app.
#[cfg(not(target_arch = "wasm32"))]
pub fn start_file_dialog(cmd: &str, title: &str, default_name: &str, window: &eframe::Frame, ui: eframe::egui::Context) -> Option<FileAnswer> {
    let (tx, rx) = std::sync::mpsc::channel();
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        let _ = tx.send(file_dialog(cmd, title, default_name));
        ui.request_repaint();
    }
    #[cfg(target_os = "macos")]
    {
        type Answer = std::pin::Pin<Box<dyn std::future::Future<Output = Option<rfd::FileHandle>> + Send>>;
        let (sheet_tx, sheet_rx) = std::sync::mpsc::channel::<Answer>();
        // The thread first, so a sheet once shown always has somewhere to answer.
        std::thread::Builder::new()
            .name("file-dialog".into())
            .spawn(move || {
                if let Ok(answer) = sheet_rx.recv() {
                    let _ = tx.send(pollster::block_on(answer).map(|f| f.path().to_path_buf()));
                    ui.request_repaint();
                }
            })
            .ok()?;
        let (label, exts) = filters(cmd);
        let (label, d) = (crate::i18n::t(label), rfd::AsyncFileDialog::new().set_title(title).set_parent(window));
        // rfd begins the sheet here, on the main thread, as AppKit needs.
        let answer: Answer = match cmd {
            c if reads_file(c) => Box::pin(d.add_filter(label, exts).pick_file()),
            "file.export_png_sequence" | "file.export_svg_sequence" => Box::pin(d.pick_folder()),
            _ => {
                let (dir, name) = split_suggestion(default_name);
                let d = d.add_filter(label, exts).set_file_name(name);
                Box::pin(match dir {
                    Some(dir) => d.set_directory(dir),
                    None => d,
                }
                .save_file())
            }
        };
        let _ = sheet_tx.send(answer);
    }
    Some(rx)
}

/// The platform's save dialog for a file type that isn't a command's (an exporter plug-in's,
/// ADR 0088): `label` names it in the filter, `ext` without the dot. `None` when cancelled.
#[cfg(all(not(target_arch = "wasm32"), not(target_os = "macos")))]
pub fn save_dialog(title: &str, label: &str, ext: &str, dir: Option<&std::path::Path>, default_name: &str) -> Option<PathBuf> {
    let mut d = rfd::FileDialog::new().set_title(title).add_filter(label, &[ext]).set_file_name(default_name);
    if let Some(dir) = dir.filter(|d| d.is_dir()) {
        d = d.set_directory(dir);
    }
    d.save_file()
}

/// `save_dialog` shown as [`start_file_dialog`] shows a command's: a sheet on `window` on macOS.
#[cfg(not(target_arch = "wasm32"))]
pub fn start_save_dialog(
    title: &str,
    label: &str,
    ext: &str,
    dir: Option<&std::path::Path>,
    default_name: &str,
    window: &eframe::Frame,
    ui: eframe::egui::Context,
) -> Option<FileAnswer> {
    let (tx, rx) = std::sync::mpsc::channel();
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        let _ = tx.send(save_dialog(title, label, ext, dir, default_name));
        ui.request_repaint();
    }
    #[cfg(target_os = "macos")]
    {
        type Answer = std::pin::Pin<Box<dyn std::future::Future<Output = Option<rfd::FileHandle>> + Send>>;
        let (sheet_tx, sheet_rx) = std::sync::mpsc::channel::<Answer>();
        std::thread::Builder::new()
            .name("file-dialog".into())
            .spawn(move || {
                if let Ok(answer) = sheet_rx.recv() {
                    let _ = tx.send(pollster::block_on(answer).map(|f| f.path().to_path_buf()));
                    ui.request_repaint();
                }
            })
            .ok()?;
        let mut d = rfd::AsyncFileDialog::new().set_title(title).add_filter(label, &[ext]).set_file_name(default_name).set_parent(window);
        if let Some(dir) = dir.filter(|d| d.is_dir()) {
            d = d.set_directory(dir);
        }
        let _ = sheet_tx.send(Box::pin(d.save_file()));
    }
    Some(rx)
}

/// In a browser: asks for a file with the browser's file picker. It arrives later through
/// [`picked_file`]; nothing arrives if the user cancels. The desktop has [`file_dialog`].
#[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables, dead_code))]
pub fn pick_file(cmd: &'static str) {
    #[cfg(target_arch = "wasm32")]
    crate::web::pick_file(cmd, filters(cmd).1);
}

/// A file the user picked in the browser: the command that asked for it, its name, and its
/// bytes (or why the browser couldn't read them).
pub struct Picked {
    pub cmd: &'static str,
    pub name: String,
    pub data: Result<Vec<u8>, String>,
}

/// The next file the browser handed over, if one arrived.
pub fn picked_file() -> Option<Picked> {
    #[cfg(target_arch = "wasm32")]
    return crate::web::take_picked();
    #[cfg(not(target_arch = "wasm32"))]
    None
}

/// Files a command wrote: each one's path and bytes.
pub type Written = Vec<(PathBuf, Vec<u8>)>;

/// In a browser: offers each file a command saved or exported as a download.
#[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables))]
pub fn deliver(files: Written) {
    #[cfg(target_arch = "wasm32")]
    for (path, data) in files {
        crate::web::download(&path, &data);
    }
}

/// In a browser: what one command wrote, as one download. A single file goes as it is; several
/// (a PNG or SVG sequence, a sprite sheet with its data, a publish) go in one ZIP, because a
/// browser lets a page start only a few downloads in a row and silently drops the rest (Chrome
/// kept 10 to 18 of a 48-frame sequence). The archive is named `name`, or after the folder the
/// files share, or after the first file. When they don't fit a ZIP the files come back as they
/// were, to send one by one after all, with why.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn as_one_download(files: Written, name: Option<&str>) -> (Written, Option<String>) {
    use std::path::Component;
    if files.len() < 2 {
        return (files, None);
    }
    let folder = |p: &Path| match (p.components().next(), p.components().nth(1)) {
        (Some(Component::Normal(f)), Some(_)) => Some(f.to_string_lossy().into_owned()),
        _ => None,
    };
    let shared = files.first().and_then(|(p, _)| folder(p)).filter(|f| files.iter().all(|(p, _)| folder(p).as_ref() == Some(f)));
    let first = files.first().and_then(|(p, _)| p.file_stem()).map(|s| s.to_string_lossy().into_owned());
    let name = name.map(str::to_string).or(shared).or(first).filter(|n| !n.is_empty()).unwrap_or_else(|| "export".to_string()); // i18n-exempt: a file name
    match anicraft_engine::publish::zip(&files) {
        Ok(z) => (vec![(PathBuf::from(format!("{name}.zip")), z)], None),
        Err(e) => (files, Some(e)),
    }
}

/// In a browser: whether leaving the page asks first (there are unsaved changes).
#[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables))]
pub fn set_unsaved(unsaved: bool) {
    #[cfg(target_arch = "wasm32")]
    crate::web::set_unsaved(unsaved);
}

/// A picture on the system clipboard, as other apps copy one: 8-bit RGBA rows, top first.
pub struct ClipboardImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The longest side of a pasted picture, in pixels (a guard against a broken clipboard).
const CLIPBOARD_IMAGE_SIDE: u32 = 16_384;

/// The picture the system clipboard holds, if it holds one (a screenshot, or pixels copied in a
/// paint program). `None` in a browser, where the page cannot read the clipboard unasked.
pub fn clipboard_image() -> Option<ClipboardImage> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let image = arboard::Clipboard::new().ok()?.get_image().ok()?;
        let (width, height) = (u32::try_from(image.width).ok()?, u32::try_from(image.height).ok()?);
        let bytes = usize::try_from(u64::from(width) * u64::from(height) * 4).ok()?;
        (width > 0 && height > 0 && width <= CLIPBOARD_IMAGE_SIDE && height <= CLIPBOARD_IMAGE_SIDE && image.bytes.len() == bytes).then(|| ClipboardImage { width, height, rgba: image.bytes.into_owned() })
    }
    #[cfg(target_arch = "wasm32")]
    None
}

/// The text the system clipboard holds, if it holds text.
pub fn clipboard_text() -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        arboard::Clipboard::new().ok()?.get_text().ok()
    }
    #[cfg(target_arch = "wasm32")]
    None
}

/// Ctrl/⌘+V that the desktop layer swallowed. egui-winit turns that key into a paste event
/// only when the clipboard holds text; with a picture on it nothing arrives at all, except the
/// key's release. So: a release of V that had no press and no paste event before it, with
/// Ctrl/⌘ held then or a moment ago, was a paste the app never heard of (#263).
#[derive(Default)]
pub struct SwallowedPaste {
    /// A press of V or a paste event came since V was last released.
    heard: bool,
    /// When Ctrl/⌘ was last seen held.
    command_at: Option<f64>,
}

impl SwallowedPaste {
    /// Feeds one frame's input; `true` when it held such a paste.
    pub fn frame(&mut self, input: &egui::InputState) -> bool {
        if input.modifiers.command {
            self.command_at = Some(input.time);
        }
        let mut swallowed = false;
        for event in &input.events {
            match event {
                egui::Event::Paste(_) | egui::Event::Key { key: egui::Key::V, pressed: true, .. } => self.heard = true,
                egui::Event::Key { key: egui::Key::V, pressed: false, modifiers, .. } => {
                    let command = modifiers.command || self.command_at.is_some_and(|t| input.time - t < 0.5);
                    swallowed |= !self.heard && command;
                    self.heard = false;
                }
                _ => {}
            }
        }
        swallowed
    }
}

/// The longest pause between the two clicks of a double-click, in seconds: the half second
/// Windows and macOS use unless the user changed it. egui's default (0.3 s) is shorter than what
/// the desktop itself accepts, so a relaxed double-click on the stage or the timeline counted as
/// two clicks (#192).
pub const DOUBLE_CLICK_SECONDS: f64 = 0.5;

/// How the pointer feels in this app, the same as in the desktop around it.
pub fn pointer_feel(ctx: &egui::Context) {
    ctx.options_mut(|o| o.input_options.max_double_click_delay = DOUBLE_CLICK_SECONDS);
}

#[cfg(test)]
mod profile_tests {
    use super::*;

    /// The package and the window identities are deliberately two different strings: the Launcher
    /// matches bundles and assets by the first, and docks, taskbars and window rules by the second.
    #[test]
    fn the_nightly_package_and_window_identities_are_distinct_and_leave_stable_alone() {
        assert_eq!(APP_ID, "com.pwds.animatestrike");
        assert_eq!(APP_ID_NIGHTLY_PACKAGE, "com.pwds.animatestrike.nightly");
        assert_eq!(app_id_for(LaunchIdentity::Stable), APP_ID);
        assert_eq!(app_id_for(LaunchIdentity::NightlyV1), APP_ID_NIGHTLY);
        assert_ne!(APP_ID_NIGHTLY, APP_ID);
        assert_ne!(APP_ID_NIGHTLY_PACKAGE, APP_ID_NIGHTLY);
        assert!(APP_ID_NIGHTLY_PACKAGE.starts_with(APP_ID));
        // The names differ too, so a window title or About pane always says the channel.
        assert_eq!(name_for(LaunchIdentity::Stable), "AnimateStrike");
        assert_eq!(name_for(LaunchIdentity::NightlyV1), "AnimateStrike Nightly");
        let icon = app_icon();
        assert_eq!((icon.width, icon.height), (128, 128));
        assert_eq!(icon.rgba.len(), 128 * 128 * 4);
    }

    /// A test binary runs its tests in one process, so the process-wide identity is only read
    /// here (a test that selected Nightly would change what the other tests see).
    #[test]
    fn nothing_selects_a_profile_unless_main_does() {
        assert_eq!(identity(), LaunchIdentity::Stable);
        assert!(stable_services_allowed());
        assert_eq!(app_id(), APP_ID);
        assert_eq!(name(), "AnimateStrike");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mac_menu_row_is_never_under_an_opaque_title_bar() {
        // #187: real Macs drew the native title bar over the egui menu row. Keep the standard
        // frame so that content starts below it instead of depending on title-bar transparency.
        let mac = chrome(Os::Mac, egui::ViewportBuilder::default());
        assert_eq!(mac.fullsize_content_view, None);
        assert_eq!(mac.titlebar_shown, None);
        assert_eq!(mac.title_shown, None);
        assert_eq!(chrome(Os::Windows, egui::ViewportBuilder::default()).fullsize_content_view, None, "native frame");
        assert_eq!(menu_inset(), 0.0);
    }

    /// A save dialog opens in the suggested file's folder with only its name in the field
    /// (ADR 0009: an import's `.anicraft` goes beside the Animate file).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_save_suggestion_opens_in_its_folder_with_its_name() {
        let dir = std::env::temp_dir();
        let full = dir.join("walk.anicraft");
        assert_eq!(split_suggestion(&full.display().to_string()), (Some(dir.clone()), "walk.anicraft".to_string()));
        assert_eq!(split_suggestion("animation.anicraft"), (None, "animation.anicraft".to_string()), "a bare name: the platform picks the folder");
        let gone = dir.join("anicraft-no-such-folder-here").join("walk.anicraft");
        assert_eq!(split_suggestion(&gone.display().to_string()).0, None, "a folder that isn't there is not offered");
    }

    /// The web editor takes from the browser exactly the keys it acts on: F5 must insert a
    /// frame, not reload the page, while typing, the clipboard and the browser's own keys stay.
    #[test]
    fn the_browser_keeps_every_key_the_editor_does_not_use() {
        use egui::{Key, Modifiers};
        let bound = [(Modifiers::NONE, Key::F5), (Modifiers::COMMAND, Key::R), (Modifiers::NONE, Key::V), (Modifiers::COMMAND | Modifiers::SHIFT, Key::V), (Modifiers::ALT, Key::F)];
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let claims = |m: Modifiers, k: Key| claims_key(&bound, true, m, Some(k));
        assert!(claims(Modifiers::NONE, Key::F5) && claims(ctrl, Key::R) && claims(Modifiers::ALT, Key::F));
        assert!(claims(Modifiers::SHIFT, Key::F5), "as egui matches it: Shift held still presses F5");
        assert!(!claims(Modifiers::NONE, Key::F12) && !claims(ctrl, Key::T) && !claims(Modifiers::ALT, Key::D), "unused keys are the browser's");
        assert!(!claims(Modifiers::NONE, Key::V), "a tool letter is typing in a text field");
        assert!(!claims(Modifiers::ALT, Key::V), "and with Alt it types a character on a Mac");
        assert!(!claims(ctrl, Key::V) && !claims(ctrl | Modifiers::SHIFT, Key::V), "paste arrives as the browser's event");
        assert!(claims_key(&bound, true, Modifiers::ALT, None), "Alt alone is the editor's menu bar");
        assert!(!claims_key(&bound, false, Modifiers::ALT, None), "but not on a Mac, where Alt opens no menu");
    }

    /// One command's files leave the browser as one download: a browser drops most of a run
    /// of downloads, so a sequence must be one archive holding every frame.
    #[test]
    fn several_exported_files_are_one_archive() {
        let file = |p: &str| (PathBuf::from(p), p.as_bytes().to_vec());
        let one = as_one_download(vec![file("movie.gif")], None).0;
        assert_eq!(one, vec![file("movie.gif")], "a single file is not wrapped");
        let frames: Vec<_> = (0..48).map(|i| file(&format!("frames/frame_{i:05}.png"))).collect();
        let (zipped, failed) = as_one_download(frames.clone(), None);
        assert_eq!(failed, None);
        assert_eq!(zipped.len(), 1);
        assert_eq!(zipped[0].0, PathBuf::from("frames.zip"), "named after the folder the frames share");
        let listed = |name: &str| zipped[0].1.windows(name.len()).any(|w| w == name.as_bytes());
        assert!(frames.iter().all(|(p, _)| listed(&p.display().to_string().replace('\\', "/"))), "every frame is in it");
        let sheet = as_one_download(vec![file("sprites.png"), file("sprites.json")], None).0;
        assert_eq!(sheet[0].0, PathBuf::from("sprites.zip"), "no shared folder: after the first file");
        assert_eq!(as_one_download(frames, Some("walk")).0[0].0, PathBuf::from("walk.zip"));
    }

    #[test]
    fn the_desktop_runs_every_command() {
        assert!(anicraft_engine::commands().iter().all(|c| unavailable(c.id).is_none()));
        assert!(reads_file("file.open") && reads_file("file.import") && !reads_file("file.save"));
    }

    /// The pickers show a sound exactly when the importer reads it: a name it reads but the
    /// picker hides (`.wave` and `.oga` were) can't be chosen, and one it shows but can't read
    /// fails after the choice.
    #[test]
    fn import_filters_include_supported_sound_aliases() {
        for cmd in ["file.import", "file.import_to_library"] {
            let (_, extensions) = filters(cmd);
            for ext in ["wav", "wave", "ogg", "oga", "vorbis", "mp3", "aif", "flac", "m4a"] {
                let read = anicraft_engine::cmds_sound::is_sound(Path::new(&format!("take.{ext}")));
                assert_eq!(extensions.contains(&ext), read, "{cmd} and .{ext}");
            }
            for ext in ["png", "jpg", "jpeg", "bmp", "webp", "gif", "tif"] {
                let read = anicraft_engine::cmds_drop::kind_of(Path::new(&format!("pic.{ext}"))) == anicraft_engine::cmds_drop::DropKind::Image;
                assert_eq!(extensions.contains(&ext), read, "{cmd} and .{ext}");
            }
            // A PSD imports onto the stage through its own layered path, not into the library.
            assert_eq!(extensions.contains(&"psd"), cmd == "file.import", "{cmd} and .psd");
        }
    }

    #[test]
    fn mac_labels_use_apple_order_and_glyphs() {
        assert_eq!(shortcut_label_for(Os::Mac, "Ctrl+Shift+S", true), "⇧⌘S");
        assert_eq!(shortcut_label_for(Os::Mac, "Ctrl+Alt+1", true), "⌥⌘1");
        assert_eq!(shortcut_label_for(Os::Mac, "Ctrl+Shift+S", false), "Shift+Cmd+S");
        assert_eq!(shortcut_label_for(Os::Mac, "Delete", true), "⌫");
        assert_eq!(shortcut_label_for(Os::Mac, "F6", true), "F6");
        assert_eq!(shortcut_label_for(Os::Mac, "Ctrl++", true), "⌘+");
        assert_eq!(shortcut_label_for(Os::Mac, "Space+Drag", true), "Space+Drag");
        assert_eq!(shortcut_label_for(Os::Mac, "Shift+Click", true), "⇧Click");
    }

    #[test]
    fn other_platforms_keep_registry_labels() {
        for os in [Os::Windows, Os::Linux] {
            assert_eq!(shortcut_label_for(os, "Ctrl+Shift+Z", true), "Ctrl+Shift+Z");
        }
    }

    /// Test Movie gets a window of its own wherever the windowing layer can make one and the user
    /// wants it; elsewhere it floats inside the editor and says why (ADR 0062).
    #[test]
    fn test_movie_falls_back_inside_the_editor_and_says_why() {
        for os in [Os::Windows, Os::Mac, Os::Linux] {
            assert_eq!(movie_host_for(os, false, true), MovieHost::Window, "{os:?}");
            assert_eq!(movie_host_for(os, false, false), MovieHost::Inside(Inside::Chosen));
            assert_eq!(movie_host_for(os, true, true), MovieHost::Inside(Inside::NoWindows));
        }
        // A web page never has a second window, whatever egui or the preference say.
        assert_eq!(movie_host_for(Os::Web, false, true), MovieHost::Inside(Inside::WebPage));
        assert!(Inside::Chosen.note().is_none(), "the user's own choice needs no explaining");
        assert!(Inside::WebPage.note().is_some_and(|n| n.contains("web page")) && Inside::NoWindows.note().is_some());
        // eframe embeds viewports where it can't open windows (the web, a headless context).
        assert!(egui::Context::default().embed_viewports());
    }

    #[test]
    fn wayland_hides_window_positions() {
        assert!(window_positions_for(Os::Windows, false, None) && window_positions_for(Os::Mac, true, None));
        assert!(window_positions_for(Os::Linux, false, None), "X11");
        assert!(!window_positions_for(Os::Linux, true, None), "Wayland");
        assert!(window_positions_for(Os::Linux, true, Some("X11")), "XWayland, chosen");
        assert!(!window_positions_for(Os::Web, false, None));
    }

    #[test]
    fn a_remembered_place_is_used_only_where_the_window_can_be_seen() {
        let monitor = Some(egui::vec2(1920.0, 1080.0));
        assert_eq!(usable_position([100.0, 80.0], monitor), Some(egui::pos2(100.0, 80.0)));
        assert!(usable_position([-1500.0, 100.0], monitor).is_some(), "a monitor to the left");
        assert!(usable_position([2500.0, 100.0], monitor).is_some(), "a monitor to the right");
        assert_eq!(usable_position([90_000.0, 0.0], monitor), None, "lost far off-screen");
        assert_eq!(usable_position([f32::NAN, 0.0], monitor), None);
        assert!(usable_position([3000.0, 10.0], None).is_some(), "without the screen's size, a broad check");
    }

    #[test]
    fn system_requests_arrive_in_order_and_are_bounded() {
        assert!(take_requests().is_empty());
        push_request(SystemRequest::Open(vec![PathBuf::from("a.anicraft")]));
        push_request(SystemRequest::Quit);
        assert_eq!(take_requests(), vec![SystemRequest::Open(vec![PathBuf::from("a.anicraft")]), SystemRequest::Quit]);
        assert!(take_requests().is_empty(), "each is handled once");
        for _ in 0..1000 {
            push_request(SystemRequest::Quit);
        }
        assert_eq!(take_requests().len(), MAX_REQUESTS);
        assert!(is_system_argument("-psn_0_8194") && !is_system_argument("walk.anicraft"));
    }

    #[test]
    fn portal_replies_parse() {
        assert_eq!(parse_portal_uint("(<<uint32 1>>,)"), Some(1));
        assert_eq!(parse_portal_uint("(<uint32 0>,)
"), Some(0));
        assert_eq!(parse_portal_uint("Error: no such key"), None);
        // color-scheme: 1 dark, 2 light, 0 (no preference) and anything else say nothing.
        assert_eq!([0, 1, 2, 7].map(scheme_from_portal), [None, Some(true), Some(false), None]);
    }

    #[test]
    fn the_system_contrast_setting_can_be_read_without_panicking() {
        // Whatever this machine says (or doesn't), asking never fails loudly.
        let _ = system_high_contrast();
        let look = system_look();
        assert_eq!(look.dark, system_dark_mode());
    }

    #[test]
    fn renderer_override() {
        assert_eq!(forced_backend(Some("gl")), Some(WindowBackend::OpenGl));
        assert_eq!(forced_backend(Some("WGPU")), Some(WindowBackend::Auto));
        // #207: each interface is its own choice now, not just "wgpu".
        assert_eq!(forced_backend(Some("dx12")), Some(WindowBackend::Dx12));
        assert_eq!(forced_backend(Some("vulkan")), Some(WindowBackend::Vulkan));
        assert_eq!(forced_backend(Some("metal")), Some(WindowBackend::Metal));
    }

    /// #314: the web version keeps far fewer drawn frames than the desktop (a tab's memory only
    /// grows), though still a second of a full-HD stage; the desktop's budget is unchanged.
    #[test]
    fn the_web_keeps_a_smaller_frame_cache() {
        let desktop = anicraft_engine::render_service::DEFAULT_CACHE_BYTES;
        let web = stage_cache_bytes(Os::Web);
        assert!(web * 3 <= desktop, "{web} of {desktop}");
        assert!(web >= 24 * 1920 * 1080 * 4, "a second of full HD at 24 fps still fits");
        for os in [Os::Windows, Os::Mac, Os::Linux, Os::Other] {
            assert_eq!(stage_cache_bytes(os), desktop, "{os:?}");
        }
    }

    #[test]
    fn every_platform_falls_back_to_opengl_and_offers_what_it_tries() {
        for os in [Os::Windows, Os::Mac, Os::Linux, Os::Other] {
            let tries = window_attempts(os);
            assert_eq!(tries.first(), Some(&(WindowBackend::Auto, false)), "{os:?}");
            assert_eq!(tries.last(), Some(&(WindowBackend::OpenGl, false)), "{os:?}: OpenGL is the last resort");
            assert!(tries.iter().all(|(b, _)| window_backends(os).contains(b)), "{os:?}: Preferences offers each");
        }
        assert!(window_attempts(Os::Windows).contains(&(WindowBackend::Dx12, true)), "DirectX 12 on the integrated GPU");
    }

    /// A made-up file system: the files that exist.
    fn files(list: &[&str]) -> impl Fn(&Path) -> bool {
        let set: Vec<PathBuf> = list.iter().map(PathBuf::from).collect();
        move |p: &Path| set.iter().any(|f| f == p)
    }

    #[test]
    fn a_marker_beside_the_program_makes_each_layout_portable() {
        let none = files(&[]);
        // Windows zip: the marker next to anicraft.exe.
        let zip = files(&["D:/Tools/AniCraft/anicraft-portable"]);
        assert_eq!(portable_root_for(Os::Windows, Path::new("D:/Tools/AniCraft/anicraft.exe"), None, &zip), Some(PathBuf::from("D:/Tools/AniCraft")));
        assert_eq!(portable_root_for(Os::Windows, Path::new("D:/Tools/AniCraft/anicraft.exe"), None, &none), None, "an installed copy has no marker");
        // Linux tar.gz: the marker at the top, above bin/.
        let tar = files(&["/home/a b/anicraft-0.1.0-linux-x86_64/anicraft-portable"]);
        assert_eq!(portable_root_for(Os::Linux, Path::new("/home/a b/anicraft-0.1.0-linux-x86_64/bin/anicraft"), None, &tar), Some(PathBuf::from("/home/a b/anicraft-0.1.0-linux-x86_64")));
        // A package's /usr/bin/anicraft is never portable (no marker in /usr or /usr/bin).
        assert_eq!(portable_root_for(Os::Linux, Path::new("/usr/bin/anicraft"), None, &tar), None);
        // macOS: next to AniCraft.app, not inside it.
        let mac = files(&["/Volumes/Stick/anicraft-portable"]);
        assert_eq!(portable_root_for(Os::Mac, Path::new("/Volumes/Stick/AniCraft.app/Contents/MacOS/anicraft"), None, &mac), Some(PathBuf::from("/Volumes/Stick")));
        let inside = files(&["/Volumes/Stick/AniCraft.app/Contents/MacOS/anicraft-portable"]);
        assert_eq!(portable_root_for(Os::Mac, Path::new("/Volumes/Stick/AniCraft.app/Contents/MacOS/anicraft"), None, &inside), None, "never inside the signed bundle");
        // AppImage: next to the .AppImage file; the mounted image doesn't count.
        let img = files(&["/home/ana/Apps/anicraft-portable", "/tmp/.mount_AniCrXYZ/usr/bin/anicraft-portable"]);
        let exe = Path::new("/tmp/.mount_AniCrXYZ/usr/bin/anicraft");
        assert_eq!(portable_root_for(Os::Linux, exe, Some(Path::new("/home/ana/Apps/AniCraft.AppImage")), &img), Some(PathBuf::from("/home/ana/Apps")));
        assert_eq!(portable_root_for(Os::Linux, exe, Some(Path::new("/elsewhere/AniCraft.AppImage")), &img), None);
        assert_eq!(portable_root_for(Os::Web, Path::new("/x/anicraft"), None, &files(&["/x/anicraft-portable"])), None);
    }

    #[test]
    fn portable_data_wins_over_every_settings_folder_and_unwritable_falls_back() {
        let env = |k: &str| match k {
            "APPDATA" => Some(PathBuf::from("C:/Users/ana/AppData/Roaming")),
            "HOME" => Some(PathBuf::from("/home/ana")),
            _ => None,
        };
        assert_eq!(config_dir_for(Os::Windows, None, &env), Some(PathBuf::from("C:/Users/ana/AppData/Roaming/AnimateStrike")));
        assert_eq!(config_dir_for(Os::Mac, None, &env), Some(PathBuf::from("/home/ana/Library/Application Support/AnimateStrike")));
        assert_eq!(config_dir_for(Os::Linux, None, &env), Some(PathBuf::from("/home/ana/.config/animatestrike")));
        assert_eq!(config_dir_for(Os::Web, None, &env), None);
        let data = Path::new("D:/Tools/AniCraft/data");
        for os in [Os::Windows, Os::Mac, Os::Linux] {
            assert_eq!(config_dir_for(os, Some(data), &env).as_deref(), Some(data), "{os:?}");
        }
        // The data folder is `data` beside the marker, used when it can be written.
        let ok = placement_for(Some(Path::new("/media/stick")), &|_| Ok(()));
        assert_eq!(ok.portable, Some(PathBuf::from("/media/stick").join(PORTABLE_DATA)));
        let ro = placement_for(Some(Path::new("/media/cd")), &|_| Err("read-only file system".into()));
        assert_eq!((ro.portable, ro.unwritable.map(|(d, _)| d)), (None, Some(PathBuf::from("/media/cd").join(PORTABLE_DATA))));
        assert_eq!(placement_for(None, &|_| Ok(())), Placement::default());
    }

    #[test]
    fn the_desktop_data_folder_follows_xdg() {
        let with = |xdg: Option<&'static str>| move |k: &str| match k {
            "XDG_DATA_HOME" => xdg.map(PathBuf::from),
            "HOME" => Some(PathBuf::from("/home/a b")),
            _ => None,
        };
        assert_eq!(data_home_for(&with(Some("/data/me"))), Some(PathBuf::from("/data/me")));
        assert_eq!(data_home_for(&with(None)), Some(PathBuf::from("/home/a b/.local/share")));
        assert_eq!(data_home_for(&with(Some("relative"))), Some(PathBuf::from("/home/a b/.local/share")), "a relative XDG_DATA_HOME is ignored");
        // This test process is not portable: no marker beside the test binary.
        assert_eq!(placement().portable, None);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_thumbnail_file_over_the_cap_is_skipped_not_loaded() {
        let dir = std::env::temp_dir().join(format!("anicraft-thumb-cap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (small, big) = (dir.join("small.png"), dir.join("big.png"));
        std::fs::write(&small, b"tiny").unwrap();
        std::fs::write(&big, vec![0u8; MAX_THUMBNAIL_BYTES as usize + 1]).unwrap();
        assert_eq!(read_thumbnail_file(&small), Some(b"tiny".to_vec()));
        assert_eq!(read_thumbnail_file(&big), None, "over the cap");
        assert_eq!(read_thumbnail_file(&dir.join("missing.png")), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_thumbnail_file_that_cannot_be_shown_is_still_present() {
        let dir = std::env::temp_dir().join(format!("anicraft-thumb-present-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (small, big, missing) = (dir.join("small.png"), dir.join("big.png"), dir.join("missing.png"));
        std::fs::write(&small, b"tiny").unwrap();
        std::fs::write(&big, vec![0u8; MAX_THUMBNAIL_BYTES as usize + 1]).unwrap();
        // Over the cap: not shown, but its file is there, so it must not be treated as absent.
        assert_eq!(read_thumbnail_file(&big), None);
        assert!(thumbnail_file_present(&big), "an oversized picture is present");
        assert!(read_thumbnail_file(&small).is_some());
        assert!(thumbnail_file_present(&small));
        assert_eq!(read_thumbnail_file(&missing), None);
        assert!(!thumbnail_file_present(&missing), "a missing picture is absent");
        assert!(!thumbnail_file_present(&dir), "a folder is not a picture");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

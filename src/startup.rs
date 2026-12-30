//! Starting the window whatever the graphics driver does (#207, ADR 0006), and the start-up log
//! users can attach to a bug report.
//!
//! The window is opened by a list of attempts ([`plan`]): the interface asked for (`--renderer`,
//! `ANICRAFT_RENDERER`, or Preferences › Stage › Window graphics), then the platform's order
//! ([`crate::platform::window_attempts`]), ending with OpenGL. An attempt that returns an error
//! or panics before the window has drawn falls through to the next one; when none works, a
//! system message box says so and where the log is, so AniCraft never just disappears.
//!
//! A driver can also crash the process or hang, which nothing inside it can catch. Each attempt
//! leaves a marker in the log folder until the window has drawn a few frames; if the next start
//! finds one, the previous start died in that attempt, so it goes last, this time and for the
//! starts after it ([`DIED_STARTS`], #335: going last for one start only brought the crash back
//! on every second start). The log (the previous run's is kept beside it) records each attempt,
//! the graphics adapter and driver, panics, and a note when the window is still not up after a
//! while.

use crate::prefs::WindowBackend;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

/// One way to open the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub backend: WindowBackend,
    /// Ask for the low-power (integrated) GPU rather than the fastest one.
    pub low_power: bool,
}

impl Attempt {
    /// A stable name for the log and the crash marker (English: it is a log).
    pub fn label(&self) -> String {
        let name = match self.backend {
            WindowBackend::Auto => "wgpu (automatic)", // i18n-exempt: log text
            WindowBackend::Vulkan => "wgpu Vulkan", // i18n-exempt: log text
            WindowBackend::Dx12 => "wgpu DirectX 12", // i18n-exempt: log text
            WindowBackend::Metal => "wgpu Metal", // i18n-exempt: log text
            WindowBackend::OpenGl => "OpenGL", // i18n-exempt: log text
        };
        if self.low_power && self.backend != WindowBackend::OpenGl { format!("{name}, low-power GPU") } else { name.to_string() }
    }

    /// `base` set up for this attempt.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn options(&self, mut base: eframe::NativeOptions) -> eframe::NativeOptions {
        use eframe::egui_wgpu::{WgpuSetup, WgpuSetupCreateNew, wgpu};
        if self.backend == WindowBackend::OpenGl {
            base.renderer = eframe::Renderer::Glow;
            return base;
        }
        base.renderer = eframe::Renderer::Wgpu;
        // A surface that fails is reconfigured, then made anew, instead of the frame being
        // skipped for ever (ADR 0092).
        base.wgpu_options.on_surface_status = std::sync::Arc::new(crate::gpu_watch::on_surface_status);
        let mut setup = WgpuSetupCreateNew::without_display_handle();
        match self.backend {
            WindowBackend::Vulkan => setup.instance_descriptor.backends = wgpu::Backends::VULKAN,
            WindowBackend::Dx12 => setup.instance_descriptor.backends = wgpu::Backends::DX12,
            WindowBackend::Metal => setup.instance_descriptor.backends = wgpu::Backends::METAL,
            WindowBackend::Auto | WindowBackend::OpenGl => {}
        }
        if self.low_power {
            setup.power_preference = wgpu::PowerPreference::LowPower;
        }
        base.wgpu_options.wgpu_setup = WgpuSetup::CreateNew(setup);
        base
    }
}

/// The attempts in order: `forced` (the command line) or else `chosen` (Preferences) first, then
/// the platform's order `platform`, each once. The attempts named in `last` (the previous start
/// crashed or hung in one; a session lost its graphics device in another, ADR 0092) go last, in
/// that order; except `forced`, which is tried first whatever happened before (it was asked for
/// just now).
pub fn plan(forced: Option<WindowBackend>, chosen: WindowBackend, platform: &[(WindowBackend, bool)], last: &[String]) -> Vec<Attempt> {
    let mut out: Vec<Attempt> = Vec::new();
    let first = forced.unwrap_or(chosen);
    if first != WindowBackend::Auto {
        out.push(Attempt { backend: first, low_power: false });
    }
    for &(backend, low_power) in platform {
        let a = Attempt { backend, low_power };
        if !out.iter().any(|o| o.label() == a.label()) {
            out.push(a);
        }
    }
    if out.is_empty() {
        out.push(Attempt { backend: WindowBackend::Auto, low_power: false });
    }
    for dead in last {
        if let Some(i) = out.iter().position(|a| a.label() == *dead)
            && out.len() > 1
            && !(i == 0 && forced.is_some_and(|f| f != WindowBackend::Auto))
        {
            let a = out.remove(i);
            out.push(a);
        }
    }
    out
}

/// After device loss, try explicit alternatives before automatic selection can pick the
/// failed API again. The stage also runs on the CPU for this replacement.
#[cfg(not(target_arch = "wasm32"))]
pub fn recovery_plan(failed: WindowBackend, platform: &[(WindowBackend, bool)], supported: &[WindowBackend], last: &[String]) -> Vec<Attempt> {
    let mut candidates = platform.to_vec();
    for &backend in supported.iter().filter(|&&b| b != WindowBackend::Auto) {
        if !candidates.iter().any(|&(b, _)| b == backend) {
            candidates.push((backend, false));
        }
    }
    let mut attempts = plan(None, WindowBackend::Auto, &candidates, last);
    attempts.sort_by_key(|a| {
        if a.backend == failed {
            4
        } else if a.backend == WindowBackend::Auto {
            3
        } else if last.contains(&a.label()) {
            2
        } else if a.backend == WindowBackend::OpenGl {
            0
        } else {
            1
        }
    });
    attempts
}

/// Starts the record of a mid-session loss counts for: that many starts try another way first,
/// then the fastest way gets its chance again (the driver may have been updated, or the load
/// that brought it down gone).
pub const LOST_STARTS: u32 = 3;

/// The record a mid-session loss leaves (ADR 0092): the attempt's label and the starts it still
/// counts for, one per line.
pub fn lost_record(text: &str) -> Option<(String, u32)> {
    let mut lines = text.lines();
    let label = lines.next()?.trim().chars().take(200).collect::<String>();
    let left = lines.next().and_then(|l| l.trim().parse::<u32>().ok()).unwrap_or(0).min(LOST_STARTS);
    (!label.is_empty() && left > 0).then_some((label, left))
}

fn lost_record_text(label: &str, left: u32) -> String {
    format!("{label}\n{left}\n")
}

/// Starts a way that killed a start goes last for (this one included): the first time it does,
/// then each time it does so again when it gets its chance back (a driver update may have fixed
/// it, so it isn't written off for ever; a broken one costs a crash ever more rarely).
pub const DIED_STARTS: [u32; 3] = [5, 25, 100];
/// Ways remembered at once (there are three or four to try).
const MAX_DIED: usize = 8;

/// A way of opening the window that killed a start (#335): its label, the starts it still goes
/// last for, and how many times in a row it has done so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Died {
    pub label: String,
    pub left: u32,
    pub strikes: u32,
}

/// The record of ways that killed a start: a line each, `left`, `strikes` and the label,
/// separated by tabs. Lines that don't read are left out.
pub fn died_records(text: &str) -> Vec<Died> {
    let most = DIED_STARTS.iter().copied().max().unwrap_or(0);
    let mut out: Vec<Died> = Vec::new();
    for l in text.lines().take(MAX_DIED * 4) {
        let mut parts = l.splitn(3, '\t');
        let (Some(left), Some(strikes), Some(label)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let (Ok(left), Ok(strikes)) = (left.trim().parse::<u32>(), strikes.trim().parse::<u32>()) else { continue };
        let label: String = label.trim().chars().take(200).collect();
        if label.is_empty() || strikes == 0 || out.len() >= MAX_DIED || out.iter().any(|d| d.label == label) {
            continue;
        }
        out.push(Died { label, left: left.min(most), strikes: strikes.min(DIED_STARTS.len() as u32) });
    }
    out
}

fn died_text(records: &[Died]) -> String {
    records.iter().map(|d| format!("{}\t{}\t{}\n", d.left, d.strikes, d.label)).collect()
}

/// This start's turn of the record: `marker` is the way the previous start died in, if it did.
/// Returns the record to keep and the ways to try last now (the one that just died last of all).
/// A way whose starts are used up stays in the record with none left: it gets its chance, and
/// goes when it comes up ([`came_up`]) or is held back longer when it dies again.
pub fn died_turn(mut records: Vec<Died>, marker: Option<&str>) -> (Vec<Died>, Vec<String>) {
    if let Some(m) = marker {
        strike(&mut records, m);
    }
    let mut last = Vec::new();
    for d in &mut records {
        if d.left > 0 {
            d.left -= 1;
            last.push(d.label.clone());
        }
    }
    (records, last)
}

/// `label` failed once more: it goes to the end of the record, held back for the next span of
/// [`DIED_STARTS`].
fn strike(records: &mut Vec<Died>, label: &str) {
    let strikes = records.iter().find(|d| d.label == label).map_or(1, |d| d.strikes.saturating_add(1)).min(DIED_STARTS.len() as u32);
    records.retain(|d| d.label != label);
    if records.len() >= MAX_DIED {
        records.remove(0);
    }
    let left = DIED_STARTS.get(strikes.saturating_sub(1) as usize).copied().unwrap_or(1);
    records.push(Died { label: label.to_string(), left, strikes });
}

/// A way that failed before the window was up (an error or a panic, caught: the next way is
/// tried at once), in the record as a start that died is: the next starts don't open and close
/// a window with it first. This start counts as its first.
pub fn failed_turn(mut records: Vec<Died>, label: &str) -> Vec<Died> {
    strike(&mut records, label);
    if let Some(d) = records.last_mut() {
        d.left = d.left.saturating_sub(1);
    }
    records
}

/// The window came up with `label`: it works, so it is no longer held back.
pub fn came_up(mut records: Vec<Died>, label: &str) -> Vec<Died> {
    records.retain(|d| d.label != label);
    records
}

/// Longest log written in one run: enough for any start-up, bounded however long AniCraft runs.
const MAX_LOG_BYTES: u64 = 1024 * 1024;
/// Frames the window draws before the start counts as working.
const STARTED_AFTER: u32 = 3;
/// A note goes in the log when the window still isn't up after this long.
const SLOW_START_SECS: u64 = 20;

const LOG_NAME: &str = "anicraft.log";
const PREVIOUS_LOG_NAME: &str = "anicraft.previous.log";
const MARKER_NAME: &str = "starting";
const LOST_NAME: &str = "graphics-lost";
const DIED_NAME: &str = "start-died";

struct Log {
    dir: PathBuf,
    file: Option<std::fs::File>,
    since: std::time::Instant,
    written: u64,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);
static FRAMES: AtomicU32 = AtomicU32::new(0);
/// The attempt the window runs on now (for the record a mid-session loss leaves).
static CURRENT: Mutex<Option<(Attempt, WindowBackend)>> = Mutex::new(None);
/// The window closed to open again another way (ADR 0092), with the document to open then.
static REOPEN: Mutex<Option<Vec<PathBuf>>> = Mutex::new(None);

/// Opens the log in `dir` for this run (the previous run's becomes `anicraft.previous.log`) and
/// returns the attempts to try last: the one an earlier session lost its graphics device in (for
/// [`LOST_STARTS`] starts, ADR 0092), then the ones a start died in (for [`DIED_STARTS`]
/// starts), the previous start's last of all if its marker is still there. Panics are written
/// to the log from now on.
pub fn begin(dir: Option<PathBuf>) -> Vec<String> {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Never waits: the panic may have happened while the log was being written.
        write(&format!("panic: {info}"), false);
        #[cfg(not(target_arch = "wasm32"))]
        crate::gpu_watch::recover_painter_panic(info);
        previous(info);
    }));
    let Some(dir) = dir else { return Vec::new() };
    let _ = std::fs::create_dir_all(&dir);
    let died_in = std::fs::read_to_string(dir.join(MARKER_NAME)).ok().map(|s| s.trim().chars().take(200).collect::<String>()).filter(|s| !s.is_empty());
    // This start uses up one of the record's starts.
    let lost = std::fs::read_to_string(dir.join(LOST_NAME)).ok().and_then(|t| lost_record(&t));
    match &lost {
        Some((label, left)) if *left > 1 => {
            let _ = std::fs::write(dir.join(LOST_NAME), lost_record_text(label, left - 1));
        }
        _ => {
            let _ = std::fs::remove_file(dir.join(LOST_NAME));
        }
    }
    // A way that killed a start goes last for several starts, not just this one (#335).
    let before = std::fs::read_to_string(dir.join(DIED_NAME)).map(|t| died_records(&t)).unwrap_or_default();
    let (died, died_last) = died_turn(before, died_in.as_deref());
    write_died(&dir, &died);
    let _ = std::fs::rename(dir.join(LOG_NAME), dir.join(PREVIOUS_LOG_NAME));
    let file = std::fs::File::create(dir.join(LOG_NAME)).ok();
    if let Ok(mut g) = LOG.lock() {
        *g = Some(Log { dir, file, since: std::time::Instant::now(), written: 0 });
    }
    FRAMES.store(0, Ordering::Relaxed);
    let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    line(&format!("{} {} ({}), {} {}, started at {unix} (Unix time)", crate::platform::name(), env!("ANICRAFT_BUILT_VERSION"), crate::app::RELEASE_STAGE, std::env::consts::OS, std::env::consts::ARCH));
    if let Some((l, left)) = &lost {
        line(&format!("a session lost its graphics device with {l}: trying it late ({left} more start(s) counting this one)"));
    }
    for d in died.iter().filter(|d| died_last.contains(&d.label)) {
        let (label, starts) = (&d.label, d.left + 1);
        if died_in.as_deref() == Some(label.as_str()) {
            line(&format!("the previous start stopped while opening the window with {label}: trying it last ({starts} start(s) counting this one)"));
        } else {
            line(&format!("an earlier start stopped while opening the window with {label}: trying it last ({starts} more start(s) counting this one)"));
        }
    }
    lost.map(|(l, _)| l).into_iter().chain(died_last).collect()
}

/// The current attempt failed before its window was up: the next starts try it last
/// ([`failed_turn`]).
pub fn failed_to_open() {
    let Some(label) = current() else { return };
    let Some(dir) = LOG.lock().ok().and_then(|g| g.as_ref().map(|l| l.dir.clone())) else { return };
    let before = std::fs::read_to_string(dir.join(DIED_NAME)).map(|t| died_records(&t)).unwrap_or_default();
    write_died(&dir, &failed_turn(before, &label));
}

fn write_died(dir: &std::path::Path, records: &[Died]) {
    if records.is_empty() {
        let _ = std::fs::remove_file(dir.join(DIED_NAME));
    } else {
        let _ = std::fs::write(dir.join(DIED_NAME), died_text(records));
    }
}

/// The window's graphics device was lost after it was up (ADR 0092): the next [`LOST_STARTS`]
/// starts try the attempt it ran on late.
pub fn lost_mid_session() {
    let Some(label) = current() else { return };
    let dir = LOG.lock().ok().and_then(|g| g.as_ref().map(|l| l.dir.clone()));
    if let Some(d) = dir {
        let _ = std::fs::write(d.join(LOST_NAME), lost_record_text(&label, LOST_STARTS));
    }
    line(&format!("the next {LOST_STARTS} starts try {label} late"));
}

/// The attempt the window runs on now.
pub fn current() -> Option<String> {
    CURRENT.lock().ok().and_then(|g| g.map(|(attempt, _)| attempt.label()))
}

/// The window closed after a surface stall. Open these saved tabs in the next window.
pub fn ask_reopen(files: Vec<PathBuf>) {
    if let Ok(mut g) = REOPEN.lock() {
        *g = Some(files);
    }
}

/// Take the reopen request, which can have no saved paths when all work is in recovery.
pub fn take_reopen() -> Option<Vec<PathBuf>> {
    REOPEN.lock().ok().and_then(|mut g| g.take())
}

#[cfg(not(target_arch = "wasm32"))]
const REOPEN_PIPE: &str = "ANICRAFT_GPU_REOPEN_PIPE";

/// EOF orders startup after the original's final profile update. It does not order
/// Windows' release of the original process's individual recovery file locks.
#[cfg(not(target_arch = "wasm32"))]
const REOPEN_SESSIONS: &str = "ANICRAFT_GPU_REOPEN_SESSIONS";

#[cfg(not(target_arch = "wasm32"))]
pub const HANDOFF_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Neither a stalled parent nor a lingering OS handle may hang a replacement. On
/// failure the replacement exits before discovery, leaving all copies untouched.
#[cfg(not(target_arch = "wasm32"))]
fn bounded_wait(timeout: std::time::Duration, wait: impl FnOnce() -> std::io::Result<()> + Send + 'static) -> std::io::Result<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("anicraft-recovery-wait".into()).spawn(move || {
        let _ = tx.send(wait());
    })?;
    rx.recv_timeout(timeout).map_err(|error| {
        let kind = match error {
            std::sync::mpsc::RecvTimeoutError::Timeout => std::io::ErrorKind::TimedOut,
            std::sync::mpsc::RecvTimeoutError::Disconnected => std::io::ErrorKind::BrokenPipe,
        };
        std::io::Error::new(kind, format!("graphics recovery handoff: {error}. Reopen AnimateStrike to recover your work.")) // i18n-exempt: startup diagnostic
    })?
}

#[cfg(not(target_arch = "wasm32"))]
pub fn wait_for_failed_window() -> std::io::Result<Option<WindowBackend>> {
    let Some(backend) = std::env::var_os(REOPEN_PIPE) else { return Ok(None) };
    let backend = backend.to_str().and_then(|name| crate::platform::forced_backend(Some(name)))
        .ok_or_else(|| std::io::Error::other("invalid graphics recovery backend"))?; // i18n-exempt: startup diagnostic
    bounded_wait(HANDOFF_TIMEOUT, || match std::io::Read::read_exact(&mut std::io::stdin().lock(), &mut [0]) {
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(()),
        Err(e) => Err(e),
        Ok(()) => Err(std::io::Error::other("invalid graphics recovery pipe")), // i18n-exempt: startup diagnostic
    })?;
    Ok(Some(backend))
}

/// Only after profile validation is the replacement's recovery directory known.
#[cfg(not(target_arch = "wasm32"))]
pub fn wait_for_recovery_copies(timeout: std::time::Duration) -> std::io::Result<()> {
    let ids = std::env::var(REOPEN_SESSIONS).map_err(std::io::Error::other)?;
    if ids.is_empty() {
        return Ok(());
    }
    let dir = crate::platform::recovery_dir().ok_or_else(|| std::io::Error::other("missing recovery directory"))?; // i18n-exempt: startup diagnostic
    bounded_wait(timeout, move || {
        for id in ids.split(',') {
            anicraft_engine::recovery::wait_for_release(&dir, id).map_err(std::io::Error::other)?;
        }
        Ok(())
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn replacement_command(
    exe: &std::path::Path,
    profile: &craft_nightly::Profile,
    failed: WindowBackend,
    files: &[PathBuf],
    options: &crate::WindowOptions,
) -> std::process::Command {
    use std::ffi::OsString;

    let backend = match failed {
        WindowBackend::Auto => "auto",
        WindowBackend::Vulkan => "vulkan",
        WindowBackend::Dx12 => "dx12",
        WindowBackend::Metal => "metal",
        WindowBackend::OpenGl => "gl",
    };
    let mut child = std::process::Command::new(exe);
    child.env(REOPEN_PIPE, backend).env("ANICRAFT_STAGE_RENDERER", "cpu").env_remove(crate::launch_profile::ROOT_ENV)
        .stdin(std::process::Stdio::piped());
    let mut args = Vec::<OsString>::new();
    if let Some(path) = &options.shot {
        args.extend(["--screenshot".into(), path.as_os_str().to_owned()]);
        if let Some(width) = options.look.shot_width {
            args.extend(["--shot-width".into(), width.to_string().into()]);
        }
    }
    if let Some(lang) = &options.look.lang {
        args.extend(["--lang".into(), OsString::from(lang.as_str())]);
    }
    if let Some(percent) = options.look.scale_percent {
        args.extend(["--scale".into(), percent.to_string().into()]);
    }
    if let Some(path) = &options.look.theme_file {
        args.extend(["--theme".into(), path.as_os_str().to_owned()]);
    } else if let Some(palette) = options.look.theme {
        use crate::theme::Palette;
        let name = match palette {
            Palette::Graphite => "graphite",
            Palette::HighContrast => "high-contrast",
            Palette::Light => "light",
        };
        args.extend(["--theme".into(), name.into()]);
    }
    if let Some(view) = options.reopen_view(false) {
        args.extend(["--open".into(), view.into()]);
    }
    if !profile.is_nightly() && let Some(port) = options.control {
        args.extend(["--control".into(), port.to_string().into()]);
    }
    args.push("--".into());
    args.extend(files.iter().map(|path| path.as_os_str().to_owned()));
    if let Some(root) = profile.root() {
        // The shared bootstrap removes its own separator. The application separator in
        // `args` still protects document names, including a sole file named "--version".
        child.env_remove(anicraft_cli::control::PORT_ENV).args(craft_nightly::launch_arguments(root, &args));
    } else {
        child.args(args);
    }
    child
}

#[cfg(not(target_arch = "wasm32"))]
pub fn replace_lost_window(files: &[PathBuf], sessions: &[String], options: &crate::WindowOptions) -> std::io::Result<std::process::Child> {
    if options.shot.is_some() {
        return Err(std::io::Error::other("interrupted screenshot must be retried by the caller")); // i18n-exempt: console diagnostic
    }
    if std::env::var_os(REOPEN_PIPE).is_some() {
        return Err(std::io::Error::other("the replacement window also lost its device")); // i18n-exempt: startup diagnostic
    }
    let failed = CURRENT.lock().ok().and_then(|current| current.map(|(_, backend)| backend)).unwrap_or_default();
    let mut command = replacement_command(&std::env::current_exe()?, crate::launch_profile::current(), failed, files, options);
    command.env(REOPEN_SESSIONS, sessions.join(","));
    #[cfg(test)]
    if std::env::var_os(handoff_tests::ROOT).is_some() {
        return handoff_tests::spawn(&command);
    }
    command.spawn()
}

/// Whether a failure after the window was up came from the graphics (wgpu, its surface, the
/// driver): then it counts as a mid-session loss.
pub fn is_graphics_failure(why: &str) -> bool {
    let w = why.to_ascii_lowercase();
    ["wgpu", "surface", "device lost", "gpu", "dxgi", "vk_error", "vulkan", "direct3d"].iter().any(|k| w.contains(k)) // i18n-exempt: words looked for in a log line
}

/// Adds a line to the log (and the console in debug builds), with the seconds since it began.
pub fn line(text: &str) {
    write(text, true);
}

fn write(text: &str, wait: bool) {
    #[cfg(debug_assertions)]
    eprintln!("{text}");
    let Ok(mut g) = (if wait { LOG.lock().map_err(|_| ()) } else { LOG.try_lock().map_err(|_| ()) }) else { return };
    let Some(log) = g.as_mut() else { return };
    let Some(f) = log.file.as_mut() else { return };
    if log.written > MAX_LOG_BYTES {
        return;
    }
    let entry = format!("[{:8.3} s] {}\n", log.since.elapsed().as_secs_f64(), text.chars().take(4000).collect::<String>());
    log.written += entry.len() as u64;
    // Flushed at once: the next thing may be the driver taking the process down.
    let _ = f.write_all(entry.as_bytes()).and_then(|()| f.flush());
}

/// Where the log is, when there is one.
pub fn log_path() -> Option<PathBuf> {
    LOG.lock().ok()?.as_ref().map(|l| l.dir.join(LOG_NAME))
}

/// About to try `a`: logged, and the marker says so until the window has drawn. A watchdog
/// notes in the log if the window is still not up after a while (a driver that hangs).
pub fn trying(a: &Attempt, n: usize, of: usize) {
    line(&format!("opening the window with {} (attempt {n} of {of})", a.label()));
    if let Ok(mut g) = CURRENT.lock() {
        *g = Some((*a, a.backend));
    }
    let marker = LOG.lock().ok().and_then(|g| g.as_ref().map(|l| l.dir.join(MARKER_NAME)));
    if let Some(m) = marker {
        let _ = std::fs::write(m, a.label());
    }
    FRAMES.store(0, Ordering::Relaxed);
    let label = a.label();
    let _ = std::thread::Builder::new().name("anicraft-start-watch".into()).spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(SLOW_START_SECS));
        if FRAMES.load(Ordering::Relaxed) == 0 {
            line(&format!("the window has not drawn after {SLOW_START_SECS} s with {label} (a graphics driver that hangs?)"));
        }
    });
}

/// Called once a frame by the window: after a few frames the start counts as working and the
/// marker goes.
pub fn frame() {
    if FRAMES.fetch_add(1, Ordering::Relaxed) + 1 == STARTED_AFTER {
        line(&format!("the window is up ({STARTED_AFTER} frames drawn)"));
        let dir = LOG.lock().ok().and_then(|g| g.as_ref().map(|l| l.dir.clone()));
        if let Some(dir) = dir {
            let _ = std::fs::remove_file(dir.join(MARKER_NAME));
            // It works: no longer held back for having killed a start.
            if let (Some(label), Ok(text)) = (current(), std::fs::read_to_string(dir.join(DIED_NAME))) {
                let before = died_records(&text);
                let after = came_up(before.clone(), &label);
                if after != before {
                    line(&format!("{label} works: no longer tried last"));
                    write_died(&dir, &after);
                }
            }
        }
    }
}

/// Whether the window of the current attempt has drawn (then a failure is not retried: it ran).
pub fn started() -> bool {
    FRAMES.load(Ordering::Relaxed) >= STARTED_AFTER
}

/// The adapter and driver the window got (wgpu), for the log.
#[cfg(not(target_arch = "wasm32"))]
pub fn log_adapter(rs: Option<&eframe::egui_wgpu::RenderState>) {
    match rs {
        Some(rs) => {
            let i = rs.adapter.get_info();
            use eframe::wgpu::Backend;
            if let Ok(mut current) = CURRENT.lock() && let Some((_, backend)) = current.as_mut() {
                *backend = match i.backend {
                    Backend::Vulkan => WindowBackend::Vulkan,
                    Backend::Dx12 => WindowBackend::Dx12,
                    Backend::Metal => WindowBackend::Metal,
                    Backend::Gl => WindowBackend::OpenGl,
                    _ => *backend,
                };
            }
            line(&format!("window graphics: {} ({:?}, {:?}), driver {} {}", i.name, i.backend, i.device_type, i.driver, i.driver_info));
        }
        None => line("window graphics: OpenGL"), // i18n-exempt: log text
    }
}

/// The text of a panic's payload.
pub fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<&str>().map(|s| (*s).to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_else(|| "a panic".into()) // i18n-exempt: log text
}

/// Every attempt failed: the log says why, and a system message box says so (the window
/// can't), with where the log is.
#[cfg(not(target_arch = "wasm32"))]
pub fn give_up(why: &str) {
    line(&format!("no way to open the window worked; last: {why}"));
    let log = log_path().map_or_else(String::new, |p| p.display().to_string());
    let text = if log.is_empty() {
        tr!("AnimateStrike couldn't open its window with this computer's graphics driver ({why}). Updating the graphics driver usually helps.", why = why).to_string()
    } else {
        tr!("AnimateStrike couldn't open its window with this computer's graphics driver ({why}). Updating the graphics driver usually helps. If it doesn't, please attach this file to a bug report: {log}", why = why, log = log).to_string()
    };
    let _ = rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title(tr!("AnimateStrike couldn't start")).set_description(text).set_buttons(rfd::MessageButtons::Ok).show();
}

#[cfg(test)]
#[path = "gpu_handoff_tests.rs"]
mod handoff_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use WindowBackend::*;
    use crate::launch_profile;
    use craft_nightly::{BuildFlavor, Launch, Profile};
    use std::ffi::OsString;
    use std::path::Path;

    fn read_command(flavor: BuildFlavor, command: &std::process::Command) -> Launch {
        launch_profile::parse_startup(flavor, command.get_args().map(OsString::from)).unwrap()
    }

    #[test]
    fn stable_replacement_keeps_screenshot_options_and_literal_document_paths() {
        let files = [PathBuf::from("walk cycle.anicraft"), PathBuf::from("--profile-root")];
        let shot = Path::new("screen shot.png");
        let options = crate::WindowOptions { shot: Some(shot.into()), look: crate::Look { shot_width: Some(800), ..Default::default() }, ..Default::default() };
        let command = replacement_command(Path::new("anicraft"), &Profile::Stable, Dx12, &files, &options);
        let launch = read_command(BuildFlavor::Stable, &command);
        let args = crate::parse_args(launch.passthrough_args.into_iter().map(|arg| arg.into_string().unwrap())).unwrap();
        assert_eq!(launch.profile, Profile::Stable);
        assert_eq!(args.files, files);
        assert_eq!(args.shot.as_deref(), Some(shot));
        assert_eq!(args.look.shot_width, Some(800));
    }

    #[test]
    fn graphics_reopen_regression_preserves_run_options() {
        let original = crate::parse_args([
            "--lang", "pseudo", "--scale", "137.5%", "--open", "testmovie", "--control", "9878", "--theme", "theme file.json",
            "--", "scene with spaces.anicraft", "--control",
        ].into_iter().map(str::to_owned)).unwrap();
        let mut options = crate::WindowOptions { look: original.look.clone(), open: original.open.clone(), control: original.control, ..Default::default() };
        let command = replacement_command(Path::new("anicraft"), &Profile::Stable, Dx12, &original.files, &options);
        let launch = read_command(BuildFlavor::Stable, &command);
        let restarted = crate::parse_args(launch.passthrough_args.into_iter().map(|arg| arg.into_string().unwrap())).unwrap();
        assert_eq!(launch.profile, Profile::Stable);
        assert_eq!(restarted, original);
        assert_eq!(options.reopen_view(true), None, "the demo must not be recreated while its edits could be restored");

        options.open = Some("publishreport".into());
        let command = replacement_command(Path::new("anicraft"), &Profile::Stable, Dx12, &original.files, &options);
        let launch = read_command(BuildFlavor::Stable, &command);
        let args = crate::parse_args(launch.passthrough_args.into_iter().map(|arg| arg.into_string().unwrap())).unwrap();
        assert_eq!(args.open, None, "a replacement must not publish again");
    }

    #[test]
    fn nightly_replacement_uses_the_shared_launcher_grammar_and_preserves_literal_files() {
        let root = std::env::temp_dir().join("Nightly private profile").join("anicraft");
        let profile = Profile::NightlyV1(root.clone());
        let files = [PathBuf::from("--launch-profile"), PathBuf::from("scene with spaces.anicraft")];
        let exe = Path::new("anicraft");
        let command = replacement_command(exe, &profile, Vulkan, &["--version".into()], &crate::WindowOptions::default());
        assert!(command.get_envs().any(|(key, value)| key == launch_profile::ROOT_ENV && value.is_none()));
        let launch = read_command(BuildFlavor::NightlyV1, &command);
        assert_eq!(launch.profile, profile);
        assert!(!launch.is_version_query());
        let args = crate::parse_args(launch.passthrough_args.into_iter().map(|arg| arg.into_string().unwrap())).unwrap();
        assert_eq!(args.files, [PathBuf::from("--version")]);

        let shot = Path::new("nightly shot.png");
        for shot in [None, Some(shot)] {
            let options = crate::WindowOptions {
                shot: shot.map(PathBuf::from),
                look: crate::Look {
                    shot_width: shot.map(|_| 640),
                    lang: Some("pseudo".into()),
                    scale_percent: Some(125.0),
                    theme: Some(crate::theme::Palette::HighContrast),
                    ..Default::default()
                },
                open: Some("shortcuts".into()),
                control: Some(9878),
            };
            let command = replacement_command(exe, &profile, Vulkan, &files, &options);
            assert!(command.get_envs().any(|(key, value)| key == anicraft_cli::control::PORT_ENV && value.is_none()));
            let launch = read_command(BuildFlavor::NightlyV1, &command);
            let args = crate::parse_args(launch.passthrough_args.into_iter().map(|arg| arg.into_string().unwrap())).unwrap();
            assert_eq!(launch.profile, profile);
            assert_eq!(args.files, files);
            assert_eq!(args.shot.as_deref(), shot);
            assert_eq!(args.look, options.look);
            assert_eq!(args.open, options.open);
            assert_eq!(args.control, None);
        }
    }

    #[test]
    fn recovery_tries_other_explicit_apis_before_automatic_or_the_failed_api() {
        let order = recovery_plan(Vulkan, WINDOWS, &[Auto, Vulkan, Dx12, OpenGl], &[]);
        assert_eq!(order.iter().map(|a| a.backend).collect::<Vec<_>>(), [OpenGl, Dx12, Auto, Vulkan]);
        let no_gl = recovery_plan(Vulkan, &[(Auto, false), (Dx12, true)], &[Auto, Vulkan, Dx12], &[]);
        assert_eq!(no_gl.iter().map(|a| a.backend).collect::<Vec<_>>(), [Dx12, Auto, Vulkan]);
    }

    #[test]
    fn native_handoff_releases_the_profile_and_publishes_recovery_without_unwinding() {
        use anicraft_engine::{doc::sample, format, recovery::{self, Autosaver, SessionLock}};
        use crate::nightly_session::Session;
        use std::process::{Child, Command, Stdio};
        use std::time::{Duration, Instant};
        const PHASE: &str = "ANICRAFT_TEST_HANDOFF_PHASE";
        const ROOT: &str = "ANICRAFT_TEST_HANDOFF_ROOT";
        const TEST: &str = "startup::tests::native_handoff_releases_the_profile_and_publishes_recovery_without_unwinding";

        fn process(phase: &str, root: &Path) -> Command {
            let mut command = Command::new(std::env::current_exe().unwrap());
            command.args(["--exact", TEST, "--nocapture"]).env(PHASE, phase).env(ROOT, root).env_remove(launch_profile::ROOT_ENV);
            command
        }

        fn wait(mut child: Child) {
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                if let Some(status) = child.try_wait().unwrap() {
                    assert_eq!(status.code(), Some(1), "{status}");
                    return;
                }
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!("the graphics handoff subprocess stalled");
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        match std::env::var(PHASE).as_deref() {
            Ok("original") => {
                let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
                let health = Session::begin(Some(&root), "parent", None).unwrap().unwrap();
                let recovery = root.join("Recovery");
                let described = Autosaver::start(SessionLock::acquire(&recovery).unwrap()).unwrap();
                described.checkpoint(&sample::demo(), None).unwrap().flush().unwrap();
                let saver = Autosaver::start(SessionLock::acquire(&recovery).unwrap()).unwrap();
                let id = saver.id();
                std::fs::create_dir(recovery.join(format!("{id}.json"))).unwrap();
                let (result, available) = saver.checkpoint(&sample::demo(), None).unwrap().flush_for_restart();
                assert!(result.is_err() && available);
                assert!(!recovery.join(format!("{id}.json")).is_file(), "no description was written");
                assert_eq!(format::load(&recovery::document_path(&recovery, id)).unwrap(), sample::demo());
                assert!(recovery::scan(&recovery, None).is_empty());
                let _replacement = process("replacement", &root)
                    .env(REOPEN_PIPE, "dx12")
                    .env(REOPEN_SESSIONS, format!("{},{}", described.id(), id))
                    .stdin(Stdio::piped())
                    .spawn()
                    .unwrap();
                health.finish(false).unwrap();
                // Deliberately skip dropping the autosaver, just as the losing window does.
                std::process::exit(i32::from(result.is_err()));
            }
            Ok("replacement") => {
                let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
                let result = || {
                    assert_eq!(wait_for_failed_window().unwrap(), Some(Dx12));
                    assert!(replace_lost_window(&[], &[], &crate::WindowOptions::default()).is_err());
                    let command = replacement_command(
                        Path::new("anicraft"), &Profile::NightlyV1(root.clone()), Dx12, &["--version".into()], &crate::WindowOptions::default(),
                    );
                    let launch = launch_profile::prepare_launch(BuildFlavor::NightlyV1, command.get_args().map(OsString::from)).unwrap();
                    assert!(!launch.is_version_query());
                    assert_eq!(launch_profile::current().root(), Some(root.as_path()));
                    assert_eq!(crate::platform::recovery_dir(), Some(root.join("Recovery")));
                    wait_for_recovery_copies(HANDOFF_TIMEOUT).unwrap();
                    let health = Session::begin(launch_profile::current().root(), "child", None).unwrap().unwrap();
                    assert!(!health.previous_unclean());
                    let recovery = root.join("Recovery");
                    recovery::prune(&recovery);
                    let entries = recovery::scan(&recovery, None);
                    assert_eq!(entries.len(), 2);
                    assert_eq!(entries.iter().filter(|entry| !recovery.join(format!("{}.json", entry.session)).is_file()).count(), 1);
                    for entry in entries {
                        assert_eq!(recovery::find(&recovery, &entry.session).unwrap(), entry);
                        assert_eq!(recovery::load(&recovery, &entry.session).unwrap().0, sample::demo());
                    }
                    health.finish(false).unwrap();
                };
                let passed = std::panic::catch_unwind(result).is_ok();
                std::fs::write(root.join("result"), if passed { "passed" } else { "failed" }).unwrap();
                assert!(passed);
            }
            _ => {
                let root = std::env::temp_dir().join(format!("anicraft-gpu-handoff-{}-{}", std::process::id(), anicraft_engine::recovery::now_secs()));
                std::fs::create_dir(&root).unwrap();
                // The Nightly validator rejects symlink components, including temp-directory aliases.
                let root = std::fs::canonicalize(root).unwrap();
                wait(process("original", &root).env_remove(REOPEN_PIPE).spawn().unwrap());
                let deadline = Instant::now() + Duration::from_secs(20);
                let result = loop {
                    if let Ok(result) = std::fs::read_to_string(root.join("result")) && !result.is_empty() {
                        break result;
                    }
                    assert!(Instant::now() < deadline, "the replacement never reported its result");
                    std::thread::sleep(Duration::from_millis(20));
                };
                std::fs::remove_dir_all(&root).unwrap();
                assert_eq!(result, "passed");
            }
        }
    }

    /// An order with whatever wgpu finds first (as macOS and Linux have; the plan is the same
    /// for any order).
    const WINDOWS: &[(WindowBackend, bool)] = &[(Auto, false), (Dx12, true), (OpenGl, false)];

    fn labels(v: &[Attempt]) -> Vec<String> {
        v.iter().map(Attempt::label).collect()
    }

    #[test]
    fn automatic_tries_the_platform_order_ending_with_opengl() {
        assert_eq!(labels(&plan(None, Auto, WINDOWS, &[])), ["wgpu (automatic)", "wgpu DirectX 12, low-power GPU", "OpenGL"]);
    }

    #[test]
    fn a_chosen_or_forced_interface_goes_first_and_still_falls_back() {
        assert_eq!(labels(&plan(None, Vulkan, WINDOWS, &[])), ["wgpu Vulkan", "wgpu (automatic)", "wgpu DirectX 12, low-power GPU", "OpenGL"]);
        // The command line wins over Preferences; OpenGL isn't tried twice.
        assert_eq!(labels(&plan(Some(OpenGl), Dx12, WINDOWS, &[])), ["OpenGL", "wgpu (automatic)", "wgpu DirectX 12, low-power GPU"]);
        assert_eq!(labels(&plan(Some(Auto), Dx12, WINDOWS, &[])), ["wgpu (automatic)", "wgpu DirectX 12, low-power GPU", "OpenGL"], "--renderer wgpu is automatic");
    }

    /// Each attempt sets the window up as it says: OpenGL through glow, the others through
    /// wgpu on their interface and GPU.
    #[test]
    fn each_attempt_sets_up_the_window_as_it_says() {
        use eframe::egui_wgpu::{WgpuSetup, wgpu};
        let setup = |a: Attempt| {
            let o = a.options(eframe::NativeOptions::default());
            let wgpu = match o.wgpu_options.wgpu_setup {
                WgpuSetup::CreateNew(c) => Some((c.instance_descriptor.backends, c.power_preference)),
                _ => None,
            };
            (o.renderer, wgpu)
        };
        assert_eq!(setup(Attempt { backend: OpenGl, low_power: false }).0, eframe::Renderer::Glow);
        assert_eq!(setup(Attempt { backend: Dx12, low_power: true }), (eframe::Renderer::Wgpu, Some((wgpu::Backends::DX12, wgpu::PowerPreference::LowPower))));
        assert_eq!(setup(Attempt { backend: Vulkan, low_power: false }).1.map(|w| w.0), Some(wgpu::Backends::VULKAN));
        assert_eq!(setup(Attempt { backend: Metal, low_power: false }).1.map(|w| w.0), Some(wgpu::Backends::METAL));
        assert_eq!(setup(Attempt { backend: Auto, low_power: false }).0, eframe::Renderer::Wgpu);
        assert_eq!(Attempt { backend: OpenGl, low_power: true }.label(), "OpenGL", "OpenGL has no GPU choice");
    }

    #[test]
    fn panics_read_as_text() {
        assert_eq!(panic_text(&"static"), "static");
        assert_eq!(panic_text(&String::from("owned")), "owned");
        assert_eq!(panic_text(&42), "a panic");
        // No window: logged as OpenGL, never a panic (nothing is logged without `begin`).
        log_adapter(None);
    }

    /// #207: when the last start died inside a driver (nothing to catch), that way goes last.
    #[test]
    fn the_way_the_last_start_died_in_goes_last() {
        assert_eq!(labels(&plan(None, Auto, WINDOWS, &["wgpu (automatic)".into()])), ["wgpu DirectX 12, low-power GPU", "OpenGL", "wgpu (automatic)"]);
        assert_eq!(labels(&plan(None, Auto, WINDOWS, &["something else".into()])), ["wgpu (automatic)", "wgpu DirectX 12, low-power GPU", "OpenGL"]);
        assert_eq!(labels(&plan(None, Auto, &[], &[])), ["wgpu (automatic)"], "never nothing to try");
    }

    /// #335: a way that crashed the process at start goes last for five starts, not one (it
    /// came back on every second start), then gets its chance; dying again holds it back for
    /// 25, then 100. Each way is remembered on its own, and one that comes up is forgotten.
    #[test]
    fn a_way_that_killed_a_start_stays_last_for_several_starts() {
        const AUTO: &str = "wgpu (automatic)";
        const LOW: &str = "wgpu DirectX 12, low-power GPU";
        let (mut rec, last) = died_turn(Vec::new(), Some(AUTO));
        assert_eq!((last, rec.clone()), (vec![AUTO.to_string()], vec![Died { label: AUTO.into(), left: 4, strikes: 1 }]));
        // The four starts after it too; the sixth tries it first again.
        for _ in 0..4 {
            let (r, last) = died_turn(rec, None);
            assert_eq!(last, [AUTO]);
            rec = r;
        }
        let (rec, last) = died_turn(rec, None);
        assert!(last.is_empty());
        assert_eq!(rec, [Died { label: AUTO.into(), left: 0, strikes: 1 }], "kept, to know it if it dies again");
        // It dies again: 25 starts. And again: 100, and no more than that.
        let (rec, _) = died_turn(rec, Some(AUTO));
        assert_eq!(rec, [Died { label: AUTO.into(), left: 24, strikes: 2 }]);
        let (rec, _) = died_turn(rec, Some(AUTO));
        let (rec, _) = died_turn(rec, Some(AUTO));
        assert_eq!(rec, [Died { label: AUTO.into(), left: 99, strikes: 3 }]);
        // A second way dies while the first is held back: both go last, the newest last of all
        // (two ways taking turns to crash was the trap of remembering only one).
        let (rec, last) = died_turn(rec, Some(LOW));
        assert_eq!(last, [AUTO, LOW]);
        assert_eq!(labels(&plan(None, Auto, WINDOWS, &last)), ["OpenGL", AUTO, LOW]);
        // The way that came up is forgotten; the other stays.
        assert_eq!(came_up(rec.clone(), LOW).len(), 1);
        assert_eq!(came_up(rec.clone(), "OpenGL"), rec);
        // A way that failed without killing the start counts the same, this start included.
        assert_eq!(failed_turn(Vec::new(), AUTO), [Died { label: AUTO.into(), left: 4, strikes: 1 }]);
        // The record reads back as written, and survives nonsense.
        assert_eq!(died_records(&died_text(&rec)), rec);
        assert_eq!(died_records("4\t1\twgpu Vulkan\nrubbish\n\t\t\n9999\t99\tOpenGL\n4\t1\twgpu Vulkan\n-1\t1\tx\n3\t0\ty"), [
            Died { label: "wgpu Vulkan".into(), left: 4, strikes: 1 },
            Died { label: "OpenGL".into(), left: 100, strikes: 3 },
        ]);
        let many: String = (0..100).map(|i| format!("1\t1\tway {i}\n")).collect();
        assert_eq!(died_records(&many).len(), MAX_DIED);
        let mut full = died_records(&many);
        strike(&mut full, "one more");
        assert_eq!(full.len(), MAX_DIED, "never more than a handful");
    }

    /// What `--renderer` asks for is tried first even if it failed before (it was asked for
    /// now); the choice in Preferences is not, so a choice that crashes can't lock AniCraft out.
    #[test]
    fn the_command_line_is_tried_first_whatever_happened_before() {
        let dead = ["wgpu Vulkan".to_string()];
        assert_eq!(labels(&plan(Some(Vulkan), Auto, WINDOWS, &dead)).first().map(String::as_str), Some("wgpu Vulkan"));
        assert_eq!(labels(&plan(None, Vulkan, WINDOWS, &dead)).last().map(String::as_str), Some("wgpu Vulkan"));
        assert_eq!(labels(&plan(Some(Auto), Auto, WINDOWS, &["wgpu (automatic)".into()])).last().map(String::as_str), Some("wgpu (automatic)"), "--renderer wgpu is the usual order");
    }

    /// ADR 0092: a session that lost its graphics device mid-way makes the next starts try that
    /// way late (after a start that died in a driver, which goes last of all), for
    /// [`LOST_STARTS`] starts; then the fastest way gets its chance again.
    #[test]
    fn the_plan_after_a_mid_session_death_tries_that_way_late() {
        assert_eq!(lost_record("wgpu (automatic)\n3\n"), Some(("wgpu (automatic)".into(), 3)));
        assert_eq!(lost_record("wgpu (automatic)\n99"), Some(("wgpu (automatic)".into(), LOST_STARTS)), "never more than the limit");
        assert_eq!(lost_record("wgpu (automatic)\n0"), None);
        assert_eq!(lost_record("\n2"), None);
        assert_eq!(lost_record("garbage"), None);
        let last = ["wgpu (automatic)".to_string(), "wgpu DirectX 12, low-power GPU".to_string()];
        assert_eq!(labels(&plan(None, Auto, WINDOWS, &last)), ["OpenGL", "wgpu (automatic)", "wgpu DirectX 12, low-power GPU"]);
        assert_eq!(labels(&plan(None, Auto, WINDOWS, &last[..1])), ["wgpu DirectX 12, low-power GPU", "OpenGL", "wgpu (automatic)"]);
        assert!(is_graphics_failure("wgpu error: Validation Error\n\nCaused by:\n  In Surface::configure"));
        assert!(is_graphics_failure("Failed to wait for GPU to come idle before reconfiguring the Surface"));
        assert!(!is_graphics_failure("index out of bounds: the len is 3 but the index is 7"));
    }

    /// The log, the crash marker and the previous run's log, in a folder of their own.
    #[test]
    fn the_log_keeps_the_previous_run_and_finds_a_crashed_start() {
        let dir = std::env::temp_dir().join(format!("anicraft-startup-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(begin(Some(dir.clone())).is_empty(), "a first start");
        trying(&Attempt { backend: Dx12, low_power: true }, 1, 3);
        line("hello");
        // Killed here (a driver crash): the marker stays, and the next start finds it.
        assert_eq!(begin(Some(dir.clone())), ["wgpu DirectX 12, low-power GPU"]);
        let previous = std::fs::read_to_string(dir.join(PREVIOUS_LOG_NAME)).unwrap();
        assert!(previous.contains("opening the window with wgpu DirectX 12, low-power GPU (attempt 1 of 3)") && previous.contains("hello"), "{previous}");
        let now = std::fs::read_to_string(dir.join(LOG_NAME)).unwrap();
        assert!(now.contains("the previous start stopped while opening the window with wgpu DirectX 12"), "{now}");
        // This time the window comes up: the marker goes.
        trying(&Attempt { backend: OpenGl, low_power: false }, 1, 1);
        for _ in 0..STARTED_AFTER {
            frame();
        }
        assert!(started());
        assert!(!dir.join(MARKER_NAME).exists());
        assert_eq!(log_path(), Some(dir.join(LOG_NAME)));
        // The window lost its device mid-session: the next starts try it late, then not. The
        // way the start died in is still held back (#335), after it.
        lost_mid_session();
        for left in (1..=LOST_STARTS).rev() {
            assert_eq!(begin(Some(dir.clone())), ["OpenGL", "wgpu DirectX 12, low-power GPU"], "{left} start(s) left");
        }
        assert_eq!(begin(Some(dir.clone())), ["wgpu DirectX 12, low-power GPU"], "the loss's record is used up");
        assert!(begin(Some(dir.clone())).is_empty(), "and the dead start's: 5 starts, counting the one after it");
        // It gets its chance, and dies again: held back five times as long.
        trying(&Attempt { backend: Dx12, low_power: true }, 1, 3);
        for start in 0..DIED_STARTS[1] {
            assert_eq!(begin(Some(dir.clone())), ["wgpu DirectX 12, low-power GPU"], "start {start}");
            // Each of those starts comes up another way, which changes nothing for this one.
            trying(&Attempt { backend: OpenGl, low_power: false }, 2, 3);
            (0..STARTED_AFTER).for_each(|_| frame());
        }
        assert!(begin(Some(dir.clone())).is_empty());
        // This time it comes up: forgotten, so a later death starts from five again.
        trying(&Attempt { backend: Dx12, low_power: true }, 1, 3);
        (0..STARTED_AFTER).for_each(|_| frame());
        assert!(!dir.join(DIED_NAME).exists(), "it works: nothing is held back");
        // A way that fails before its window is up (an error, a caught panic) is held back the
        // same way, so the next starts don't flash a window with it first.
        trying(&Attempt { backend: Auto, low_power: false }, 1, 3);
        failed_to_open();
        trying(&Attempt { backend: OpenGl, low_power: false }, 2, 3);
        (0..STARTED_AFTER).for_each(|_| frame());
        for _ in 1..DIED_STARTS[0] {
            assert_eq!(begin(Some(dir.clone())), ["wgpu (automatic)"]);
        }
        assert!(begin(Some(dir.clone())).is_empty());
        let _ = std::fs::remove_file(dir.join(DIED_NAME));
        // A panic is written down.
        let _ = std::panic::catch_unwind(|| panic!("the driver said no"));
        assert!(std::fs::read_to_string(dir.join(LOG_NAME)).unwrap().contains("the driver said no"));
        // Closed, so the folder can go (Windows keeps open files).
        if let Ok(mut g) = LOG.lock() {
            *g = None;
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

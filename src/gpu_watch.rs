//! Keeping the window up when the graphics driver fails mid-session (ADR 0092; #207, #255).
//!
//! wgpu treats an error nobody catches as fatal: its default handler panics, eframe unwinds and
//! the window closes, unsaved work and all. Seen under heavy GPU load: `Surface::configure` →
//! "Failed to wait for GPU to come idle before reconfiguring the Surface". So the window's
//! device gets handlers of ours ([`watch`]) that write down what happened instead of panicking:
//! an uncaptured-error handler and a device-lost callback. And the window's surface statuses go
//! through [`surface_action`], which reconfigures a surface that failed and, when that keeps
//! failing, makes a new one.
//!
//! Each frame the app reads the news ([`take_news`], [`tick`]):
//! * **an error** the driver reported: unsaved work is autosaved at once and the status bar says
//!   AniCraft carried on (once a minute at most); the log has the details;
//! * **the device lost**, or the surface failing for [`STUCK_SECS`] on end: nothing can draw on
//!   this device again (eframe can't make a new one), so the work is autosaved one last time,
//!   the startup record ([`crate::startup::lost_mid_session`]) makes the next starts try another
//!   way first. A stuck surface closes normally. Confirmed device loss needs a new process:
//!   eframe can paint with the failed device again before it processes a request to close.
//!
//! The GPU stage hears of the device's loss through [`lost`] (a renderer sharing the window's
//! device can't install callbacks of its own: one per device), and drops to the CPU.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError, atomic::{AtomicBool, Ordering}};
use std::time::{Duration, Instant};

use anicraft_engine::recovery::Checkpoint;

#[derive(Default)]
struct Snapshot {
    files: Vec<PathBuf>,
    sessions: Vec<String>,
    tabs: Vec<TabSnapshot>,
}

struct TabSnapshot {
    origin: u64,
    state: anicraft_engine::StateId,
    original: Option<PathBuf>,
    recovery: TabRecovery,
}

enum TabRecovery {
    Unmodified,
    Unavailable,
    Checkpoint { copy: Checkpoint, ink: Option<Box<crate::ink::Recovery>>, was_dirty: bool },
}

impl TabSnapshot {
    fn refresh(&mut self, app: &crate::app::App, session: &anicraft_engine::Session, saver: &crate::autosave::DocSaver) {
        let dirty = session.is_dirty();
        let pending = std::ptr::eq(session, &app.s) && !app.ink.is_empty();
        let (_, state) = session.committed_document();
        let same_path = self.original == session.path;
        if !same_path {
            self.original.clone_from(&session.path);
        }
        if !dirty && !pending {
            self.recovery = TabRecovery::Unmodified;
            return;
        }
        if !same_path || self.state != state || !matches!(&self.recovery, TabRecovery::Checkpoint { copy, .. } if saver.owns_checkpoint(copy)) {
            self.state = state;
            self.recovery = match saver.graphics_checkpoint(session) {
                Some(copy) => TabRecovery::Checkpoint { copy, ink: None, was_dirty: dirty },
                None => TabRecovery::Unavailable,
            };
        }
        // A worker finishing doesn't change the queue. Only polling applies a prefix to the
        // document, leaving just the suffix to replay on top of that new state.
        if let TabRecovery::Checkpoint { ink, was_dirty, .. } = &mut self.recovery {
            *was_dirty = dirty;
            if !pending {
                *ink = None;
            } else if ink.as_ref().is_none_or(|saved| !saved.matches(app)) {
                *ink = Some(Box::new(crate::ink::Recovery::capture(app)));
            }
        }
    }
}

impl Snapshot {
    fn capture(app: &crate::app::App) -> Self {
        let mut snapshot = Self::default();
        snapshot.reconcile(app);
        snapshot
    }

    fn reconcile(&mut self, app: &crate::app::App) {
        // Typically each session is already at the front of the remaining slice. Tab
        // switches and reorders move the owned copies, keeping the active tab last.
        let mut count = 0;
        for (session, saver) in crate::tabs::graphics_sessions(app) {
            let origin = session.origin;
            if let Some(offset) = self.tabs[count..].iter().position(|tab| tab.origin == origin) {
                self.tabs.swap(count, count + offset);
            } else {
                self.tabs
                    .insert(count, TabSnapshot { origin, state: session.committed_document().1, original: None, recovery: TabRecovery::Unmodified });
            }
            self.tabs[count].refresh(app, session, saver);
            count += 1;
        }
        self.tabs.truncate(count);
    }

    fn flush(&mut self) -> usize {
        let mut failures = 0;
        for TabSnapshot { original, recovery, .. } in self.tabs.drain(..) {
            let checkpoint = match recovery {
                TabRecovery::Unmodified => None,
                TabRecovery::Unavailable => {
                    failures += 1;
                    crate::startup::line("no graphics recovery writer for a modified document"); // i18n-exempt: startup log
                    None
                }
                TabRecovery::Checkpoint { copy, ink: None, .. } => Some(copy),
                TabRecovery::Checkpoint { mut copy, ink: Some(ink), was_dirty } => {
                    let (changed, failed) = ink.apply(copy.document_mut());
                    failures += failed;
                    (changed || was_dirty).then_some(copy)
                }
            };
            if let Some(checkpoint) = checkpoint {
                let id = checkpoint.session_id().to_owned();
                let (result, available) = checkpoint.flush_for_restart();
                if let Err(error) = result {
                    failures += 1;
                    crate::startup::line(&format!("could not finish a graphics recovery checkpoint: {error}"));
                    if available {
                        crate::startup::line("a readable graphics recovery copy remains available"); // i18n-exempt: startup log
                    }
                }
                if available {
                    self.sessions.push(id);
                    continue;
                }
            }
            if let Some(path) = original && !self.files.contains(&path) {
                self.files.push(path);
            }
        }
        failures
    }
}

struct WindowRecovery {
    /// None once an ordinary quit has been accepted. Keep the exit hook armed so
    /// even a final painter panic can exit without unwinding the lost renderer.
    snapshot: Option<Snapshot>,
    options: crate::WindowOptions,
    finish_session: Box<dyn FnOnce()>,
}

thread_local! {
    /// eframe paints after returning from App::ui. Keep the last complete tab state on the
    /// window thread so its painter panic hook can use it without accessing the app or GPU.
    static BEFORE_PAINT: RefCell<Option<WindowRecovery>> = const { RefCell::new(None) };
}

pub fn begin_window(app: &crate::app::App, options: crate::WindowOptions, finish_session: impl FnOnce() + 'static) {
    BEFORE_PAINT.with(|slot| {
        slot.replace(Some(WindowRecovery { snapshot: Some(Snapshot::capture(app)), options, finish_session: Box::new(finish_session) }))
    });
}

/// Retire the paint snapshot and report whether this window was launched for a screenshot.
pub fn finished_window() -> bool {
    BEFORE_PAINT.with(|slot| slot.take().is_some_and(|window| window.options.shot.is_some()))
}

pub fn accept_quit(app: &mut crate::app::App) {
    let armed = BEFORE_PAINT.with(|slot| slot.borrow_mut().as_mut().and_then(|window| window.snapshot.take()).is_some());
    if armed {
        // Drain queued writes and remove existing copies before the final paint.
        // on_exit would otherwise do this too late for a confirmed device loss.
        crate::tabs::finish_all(app, true);
    }
}

pub fn prepare_paint(app: &crate::app::App) {
    BEFORE_PAINT.with(|slot| {
        if let Some(snapshot) = slot.borrow_mut().as_mut().and_then(|window| window.snapshot.as_mut()) {
            snapshot.reconcile(app);
        }
    });
    check_device();
}

pub fn check_device() {
    recover_window(take_recovery(lost()));
}

fn take_recovery(why: Option<String>) -> Option<(String, WindowRecovery)> {
    let why = why?;
    let window = BEFORE_PAINT.try_with(|slot| slot.try_borrow_mut().ok()?.take()).ok().flatten()?;
    Some((why, window))
}

fn recover_window(recovery: Option<(String, WindowRecovery)>) {
    if let Some((why, window)) = recovery {
        handoff(&why, window);
    }
}

/// On a confirmed loss, a painter panic can occur before the next App::ui. Handle it in the
/// hook, before unwinding through the renderer. Other panics keep the normal crash semantics.
pub fn recover_painter_panic(info: &std::panic::PanicHookInfo<'_>) {
    let Some(why) = HEALTH.painter_loss_reason() else { return };
    let file = info.location().map_or("", |location| location.file());
    recover_window(take_painter_recovery(Some(why), file, &crate::startup::panic_text(info.payload())));
}

fn take_painter_recovery(why: Option<String>, file: &str, message: &str) -> Option<(String, WindowRecovery)> {
    if lost_painter_panic(file, message) {
        return take_recovery(why);
    }
    None
}

fn lost_painter_panic(file: &str, message: &str) -> bool {
    file.contains("egui-wgpu-") || (file.contains("wgpu-hal-") && file.contains("swapchain"))
        // Packaged builds can remap dependency source paths.
        || message.starts_with("Failed to create staging buffer for ") // i18n-exempt: matching a dependency panic
}

fn handoff(why: &str, window: WindowRecovery) -> ! {
    if window.options.shot.is_some() {
        // --open can edit documents or publish. Neither replay it nor silently drop it.
        // No other process can complete this invocation's screenshot contract.
        crate::startup::lost_mid_session();
        if let Some(mut snapshot) = window.snapshot {
            snapshot.flush();
        }
        (window.finish_session)();
        let message = "AnimateStrike screenshot interrupted by graphics device loss. No new image was saved. Please retry the command."; // i18n-exempt: console diagnostic
        crate::startup::line(message);
        #[cfg(not(debug_assertions))]
        eprintln!("{message}");
        std::process::exit(1);
    }
    let Some(snapshot) = window.snapshot else {
        (window.finish_session)();
        std::process::exit(0);
    };
    crate::startup::line(&format!("reopening in a fresh process after graphics device loss ({why})"));
    crate::startup::lost_mid_session();
    let (replacement, failures) = save_and_replace(
        snapshot,
        |snapshot| crate::startup::replace_lost_window(&snapshot.files, &snapshot.sessions, &window.options),
        window.finish_session,
    );
    match replacement {
        Ok(_replacement) => {
            // Keep the pipe alive through exit. The failed graphics stack must not unwind.
            std::process::exit(i32::from(failures != 0));
        }
        Err(error) => {
            crate::startup::give_up(&tr!("The graphics device was lost and AnimateStrike could not restart: {error}", error = error));
            std::process::exit(1);
        }
    }
}

fn save_and_replace<T>(
    mut snapshot: Snapshot,
    replace: impl FnOnce(&Snapshot) -> std::io::Result<T>,
    finish_session: impl FnOnce(),
) -> (std::io::Result<T>, usize) {
    let failures = snapshot.flush();
    let replacement = replace(&snapshot);
    // Also finish if spawning failed. This was still a controlled exit, and saved copies
    // will be available on the next manual start.
    finish_session();
    (replacement, failures)
}

/// Errors written to the log in full; after that, one in [`LOG_EVERY`] (a driver can report one
/// a frame).
const LOG_FIRST: u32 = 20;
const LOG_EVERY: u32 = 500;
/// A surface failing for this long without a pause counts as lost.
pub const STUCK_SECS: f32 = 8.0;
/// A pause this long between surface failures ends the streak (the window drew in between).
const STREAK_GAP: Duration = Duration::from_millis(1500);
/// Failed reconfigures in a row before the surface is made anew.
const RECREATE_AFTER: u32 = 3;
/// The status bar says the driver reported a problem at most this often.
const NOTICE_EVERY_SECS: f64 = 60.0;

#[derive(Default)]
struct Health {
    /// Errors the driver reported (uncaptured), and the newest one's text.
    errors: u32,
    last_error: Option<String>,
    /// Errors not yet seen by the app.
    unseen: bool,
    /// The device's loss, with the driver's words.
    lost: Option<String>,
    /// The surface's current run of failures: since when, the latest, and how many reconfigures
    /// in a row failed.
    failing_since: Option<Instant>,
    last_failure: Option<Instant>,
    in_a_row: u32,
    /// The app was told the device is gone (so it acts once).
    handled: bool,
    /// When the app last said so in the status bar (app time).
    noticed_at: Option<f64>,
}

impl Health {
    /// Notes an error the driver reported; how many there have been.
    fn error(&mut self, text: &str) -> u32 {
        self.errors = self.errors.saturating_add(1);
        self.last_error = Some(text.chars().take(2000).collect());
        self.unseen = true;
        self.errors
    }

    /// Notes the device's loss, keeping the first reason; whether this was the first.
    fn lose(&mut self, why: &str) -> bool {
        let first = self.lost.is_none();
        self.lost.get_or_insert_with(|| why.chars().take(2000).collect());
        first
    }

    /// What happened since the app last looked, as of `now`: each error and the loss once.
    fn news(&mut self, now: Instant) -> News {
        let error = if std::mem::take(&mut self.unseen) { self.last_error.clone() } else { None };
        let failing = self.last_failure.is_some_and(|t| now.saturating_duration_since(t) <= STREAK_GAP);
        let stuck = failing && self.failing_since.is_some_and(|t| now.saturating_duration_since(t).as_secs_f32() >= STUCK_SECS);
        let gone_now = self.lost.clone().or_else(|| stuck.then(|| format!("the window's surface kept failing for {STUCK_SECS} s"))); // i18n-exempt: log text
        let gone = if self.handled { None } else { gone_now };
        if gone.is_some() {
            self.handled = true;
        }
        News { error, gone, failing }
    }

    /// Whether the status bar should say so at app time `at` (at most once a minute).
    fn notice_due(&mut self, at: f64) -> bool {
        let due = self.noticed_at.is_none_or(|t| at - t >= NOTICE_EVERY_SECS || at < t);
        if due {
            self.noticed_at = Some(at);
        }
        due
    }
}

/// The window's graphics health, shared by the window and the device callbacks.
static HEALTH: GraphicsHealth = GraphicsHealth::new();

struct GraphicsHealth {
    state: Mutex<Option<Health>>,
    // A panic hook runs before unwinding can release a lock held by the current thread.
    confirmed_loss: AtomicBool,
}

impl GraphicsHealth {
    const fn new() -> Self {
        Self { state: Mutex::new(None), confirmed_loss: AtomicBool::new(false) }
    }

    fn with<R>(&self, f: impl FnOnce(&mut Health) -> R) -> R {
        let mut g = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        f(g.get_or_insert_with(Health::default))
    }

    fn reset(&self) {
        self.with(|health| {
            self.confirmed_loss.store(false, Ordering::Relaxed);
            *health = Health::default();
        });
    }

    fn record_loss(&self, why: &str) -> bool {
        // Publish before waiting for the mutex. The painter only needs the confirmation.
        self.confirmed_loss.store(true, Ordering::Relaxed);
        self.with(|health| {
            // A reset may have acquired the mutex in between.
            self.confirmed_loss.store(true, Ordering::Relaxed);
            health.lose(why)
        })
    }

    fn painter_loss_reason(&self) -> Option<String> {
        self.confirmed_loss.load(Ordering::Relaxed).then(|| "confirmed window device loss during painting".into()) // i18n-exempt: startup log
    }
}

fn with<R>(f: impl FnOnce(&mut Health) -> R) -> R {
    HEALTH.with(f)
}

/// Notes an error the driver reported (never panics; the log gets the first ones in full).
pub fn record_error(text: &str) {
    let n = with(|h| h.error(text));
    if n <= LOG_FIRST || n.is_multiple_of(LOG_EVERY) {
        crate::startup::line(&format!("graphics error {n} (AnimateStrike carried on): {}", text.trim()));
    }
}

/// Notes that the device was lost (a driver reset, or the GPU taken away).
pub fn record_lost(why: &str) {
    if HEALTH.record_loss(why) {
        crate::startup::line(&format!("the window's graphics device was lost: {}", why.trim()));
    }
}

/// The device's loss, if it happened (the GPU stage then stops using the window's device).
pub fn lost() -> Option<String> {
    with(|h| h.lost.clone())
}

/// What the window's surface said when a frame couldn't be had (the cases of
/// `wgpu::CurrentSurfaceTexture` other than success).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Timeout,
    Occluded,
    Outdated,
    Lost,
    /// An error inside the call (it went to the error handler): for one, the surface could not
    /// be configured, and every frame fails until it is.
    Validation,
}

/// What to do about a frame the surface couldn't give, the `in_a_row`-th failed reconfigure
/// in a row: reconfigure it (the next frame tries again), make a new surface when reconfiguring
/// keeps failing or the surface is gone, and skip the frame while the window is hidden or the
/// GPU is busy.
pub fn surface_action(s: Surface, in_a_row: u32) -> eframe::egui_wgpu::SurfaceErrorAction {
    use eframe::egui_wgpu::SurfaceErrorAction as A;
    match s {
        Surface::Occluded | Surface::Timeout => A::SkipFrame,
        Surface::Lost => A::RecreateSurface,
        Surface::Outdated | Surface::Validation if in_a_row >= RECREATE_AFTER => A::RecreateSurface,
        Surface::Outdated | Surface::Validation => A::Reconfigure,
    }
}

/// eframe's surface-status callback (set on every wgpu attempt, [`crate::startup::Attempt::options`]).
pub fn on_surface_status(status: &eframe::wgpu::CurrentSurfaceTexture) -> eframe::egui_wgpu::SurfaceErrorAction {
    use eframe::wgpu::CurrentSurfaceTexture as C;
    let s = match status {
        C::Timeout => Surface::Timeout,
        C::Occluded => Surface::Occluded,
        C::Outdated => Surface::Outdated,
        C::Lost => Surface::Lost,
        // Success and Suboptimal never come here (egui draws those frames).
        _ => Surface::Validation,
    };
    let now = Instant::now();
    let Some(in_a_row) = with(|h| {
        if h.lost.is_some() {
            return None;
        }
        if s == Surface::Occluded {
            return Some(0);
        }
        if h.last_failure.is_none_or(|t| now.duration_since(t) > STREAK_GAP) {
            h.failing_since = Some(now);
            h.in_a_row = 0;
        }
        h.last_failure = Some(now);
        if matches!(s, Surface::Validation | Surface::Outdated) {
            h.in_a_row = h.in_a_row.saturating_add(1);
        }
        Some(h.in_a_row)
    }) else {
        return eframe::egui_wgpu::SurfaceErrorAction::SkipFrame;
    };
    let action = surface_action(s, in_a_row);
    let recreate = matches!(action, eframe::egui_wgpu::SurfaceErrorAction::RecreateSurface);
    // The first of a run, and each new surface: a failing surface would otherwise log a line a frame.
    if (s == Surface::Validation && in_a_row <= 1) || recreate {
        crate::startup::line(&format!("the window's surface: {s:?}, {} ({in_a_row} in a row)", match action {
            eframe::egui_wgpu::SurfaceErrorAction::Reconfigure => "reconfiguring it", // i18n-exempt: log text
            eframe::egui_wgpu::SurfaceErrorAction::RecreateSurface => "making it anew", // i18n-exempt: log text
            eframe::egui_wgpu::SurfaceErrorAction::SkipFrame => "skipping the frame", // i18n-exempt: log text
        }));
    }
    if in_a_row >= RECREATE_AFTER {
        with(|h| h.in_a_row = 0);
    }
    action
}

/// Installs our handlers on the window's device: errors and the device's loss are written down
/// (and the window woken to act on them) instead of panicking.
pub fn watch(device: &eframe::wgpu::Device, ctx: &egui::Context) {
    HEALTH.reset();
    let c = ctx.clone();
    device.on_uncaptured_error(std::sync::Arc::new(move |e: eframe::wgpu::Error| {
        record_error(&e.to_string());
        c.request_repaint();
    }));
    let c = ctx.clone();
    device.set_device_lost_callback(move |reason, msg| {
        // Dropping the device on purpose (closing the window) isn't a failure.
        if reason != eframe::wgpu::DeviceLostReason::Destroyed {
            record_lost(&msg);
        }
        c.request_repaint();
    });
}

/// What happened since the app last looked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct News {
    /// A new error the driver reported, the newest.
    pub error: Option<String>,
    /// The device is gone (lost, or its surface failing for [`STUCK_SECS`] on end): the window
    /// must close. Said once.
    pub gone: Option<String>,
    /// The surface is failing right now (the app keeps waking to see it through).
    pub failing: bool,
}

/// The news for this frame.
pub fn take_news() -> News {
    let now = Instant::now();
    with(|h| h.news(now))
}

/// Whether the status bar should say so now (at most once a minute).
fn notice_due(at: f64) -> bool {
    with(|h| h.notice_due(at))
}

/// Per frame (desktop): acts on the news. A reported error autosaves at once and says so; a
/// device gone saves the work for the next window, records how it went, and closes this one so
/// it can open again another way ([`crate::startup::ask_reopen`]).
pub fn tick(app: &mut crate::app::App, ctx: &egui::Context) {
    // An ordinary close (including one awaiting confirmation) gets to finish on its own.
    if app.allow_close || ctx.input(|i| i.viewport().close_requested()) {
        return;
    }
    let news = take_news();
    // App::ui handles confirmed loss before returning to the painter. Only an unconfirmed
    // stuck surface can take the ordinary close-and-reopen path below.
    if lost().is_some() {
        return;
    }
    if news.error.is_some() || news.failing {
        app.recovery.doc.write_now(&app.s);
    }
    if news.failing {
        ctx.request_repaint_after(Duration::from_millis(500));
    }
    if news.error.is_some() && news.gone.is_none() && app.shot.is_none() && notice_due(ctx.input(|i| i.time)) {
        app.status_err(tr!("The graphics driver reported a problem; AnimateStrike carried on and autosaved your work (the details are in anicraft.log)."));
    }
    let Some(why) = news.gone else { return };
    crate::startup::line(&format!("closing the window to open it again another way ({why})"));
    crate::startup::lost_mid_session();
    close_for_stuck_surface(app, ctx);
}

fn close_for_stuck_surface(app: &mut crate::app::App, ctx: &egui::Context) {
    let mut snapshot = Snapshot::capture(app);
    snapshot.flush();
    // Save the work before another paint. Keep the writers live until exit in case the device
    // reports a confirmed loss before the window closes.
    app.reopen_after_surface_stall = Some(snapshot.files);
    app.allow_close = true;
    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
}

/// Tests that share the stage renderer's test doubles take turns (`gpu_stage`).
#[cfg(test)]
pub static TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
#[path = "gpu_watch_tests.rs"]
mod checkpoint_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui_wgpu::SurfaceErrorAction as A;

    #[test]
    fn painter_panic_recognition_survives_packaged_source_paths() {
        assert!(lost_painter_panic("src/renderer.rs", "Failed to create staging buffer for index data."));
        assert!(lost_painter_panic("egui-wgpu-0.37.0/src/renderer.rs", "driver failure"));
        assert!(!lost_painter_panic("src/app.rs", "an unrelated bug"));
    }

    #[test]
    fn graphics_reopen_regression_keeps_parked_saved_tabs() {
        use anicraft_engine::Session;
        use serde_json::json;

        let dir = std::env::temp_dir().join(format!("anicraft-stuck-surface-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let ctx = egui::Context::default();
        let app = || crate::app::App::with_context(&ctx, Session::default(), Some(dir.join("unused.png")));
        eframe::App::on_exit(&mut app(), None);
        assert!(crate::startup::take_reopen().is_none(), "an ordinary exit never requests a reopen");

        for count in 0..=2 {
            let files = [dir.join(format!("parked-{count}.anicraft")), dir.join(format!("active-{count}.anicraft"))];
            let mut app = app();
            for (index, path) in files[..count].iter().enumerate() {
                if index != 0 {
                    app.request("file.new", json!({}));
                }
                app.run("file.save", json!({"path": path})).unwrap();
            }
            close_for_stuck_surface(&mut app, &ctx);
            eframe::App::on_exit(&mut app, None);
            assert_eq!(crate::startup::take_reopen().unwrap(), files[..count]);
            assert!(crate::startup::take_reopen().is_none(), "only one reopen was requested");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn graphics_reopen_regression_recovers_dirty_tabs_without_reopening_stale_files() {
        use anicraft_engine::{Session, format, recovery};
        use serde_json::json;

        let dir = std::env::temp_dir().join(format!("anicraft-stuck-mixed-{}", std::process::id()));
        crate::platform::set_recovery_dir_for_tests(Some(dir.clone()));
        let ctx = egui::Context::default();
        let mut app = crate::app::App::with_context(&ctx, Session::default(), Some(dir.join("unused.png")));
        crate::platform::set_recovery_dir_for_tests(None);
        let clean = dir.join("clean.anicraft");
        let backed = dir.join("backed.anicraft");
        let blocked = dir.join("blocked.anicraft");
        let fallback = dir.join("fallback.anicraft");
        let mut copies = Vec::new();
        for (path, edited) in [(Some(&clean), false), (Some(&backed), true), (None, true), (Some(&blocked), true), (Some(&fallback), true)] {
            if let Some(path) = path {
                app.run("file.save", json!({"path": path})).unwrap();
            }
            if path == Some(&blocked) {
                // Force the writer's document publication to fail with no earlier usable copy.
                let id = app.recovery.doc.id().unwrap();
                std::fs::create_dir(recovery::document_path(&dir, &id)).unwrap();
            }
            if edited {
                app.run("draw.rect", json!({"x": 5, "y": 5, "w": 10, "h": 10})).unwrap();
                if path == Some(&fallback) {
                    app.recovery.doc = Default::default();
                } else if path != Some(&blocked) {
                    copies.push((app.recovery.doc.id().unwrap(), app.s.doc.clone()));
                }
            }
            if path != Some(&fallback) {
                app.request("file.new", json!({}));
            }
        }
        let saved = format::load(&backed).unwrap();
        let blocked_saved = format::load(&blocked).unwrap();
        close_for_stuck_surface(&mut app, &ctx);
        assert_eq!(app.reopen_after_surface_stall.take().unwrap(), [clean, blocked.clone(), fallback]);
        crate::tabs::finish_graphics_checkpoints(&mut app);
        assert_eq!(recovery::scan(&dir, None).len(), copies.len());
        for (id, doc) in copies {
            assert_eq!(recovery::load(&dir, &id).unwrap().0, doc);
        }
        assert_eq!(format::load(&backed).unwrap(), saved);
        assert_eq!(format::load(&blocked).unwrap(), blocked_saved);
        drop(app);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn closing_frame_autosave_preserves_both_deferred_strokes() {
        use anicraft_engine::{Session, cmds_brush::{PaintMode, stroke_request}, format, geom::Vec2, recovery};
        use serde_json::json;

        let dir = std::env::temp_dir().join(format!("anicraft-closing-ink-{}", std::process::id()));
        crate::platform::set_recovery_dir_for_tests(Some(dir.clone()));
        let ctx = egui::Context::default();
        let mut app = crate::app::App::with_context(&ctx, Session::default(), Some(dir.join("unused.png")));
        crate::platform::set_recovery_dir_for_tests(None);
        let original = dir.join("saved.anicraft");
        app.run("file.save", json!({"path": original})).unwrap();
        let saved = app.s.doc.clone();
        let id = app.recovery.doc.id().unwrap();
        app.prefs.autosave = true;
        app.prefs.autosave_edits = 1;
        app.tool = crate::app::Tool::Brush;
        app.s.style.object_drawing = true;
        let mut queue = |y| {
            let samples: Vec<_> = (0..crate::ink::DEFER_SAMPLES).map(|i| (Vec2::new(10.0 + i as f32, y), None)).collect();
            let params = json!({"points": crate::brushtool::points(&samples)});
            assert!(crate::ink::defer(&mut app, &ctx, &samples, &params, PaintMode::Normal));
            let request = stroke_request(&app.s, &params).unwrap();
            (crate::ink::control_trace_for_tests(app.ink.last_mut().unwrap()), request)
        };
        let (first_ready, first) = queue(40.0);
        let (second_pending, _) = queue(80.0);

        close_for_stuck_surface(&mut app, &ctx);
        assert!(app.reopen_after_surface_stall.as_ref().unwrap().is_empty());
        let complete = format::load(&recovery::document_path(&dir, &id)).unwrap();
        assert_eq!(Session::new(complete.clone()).visible_elements().len(), 2);
        assert_eq!(app.s.doc, saved, "the checkpoint did not mutate the live document");

        first_ready.send(first.prepare()).unwrap();
        let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
            crate::ink::frame(&mut app, ui.ctx());
            assert_eq!(app.ink.len(), 1);
            assert_eq!(app.s.visible_elements().len(), 1);
            crate::autosave::tick(&mut app, ui.ctx());
        });
        frame.textures_delta.clear();
        assert!(app.recovery.doc.graphics_checkpoint(&app.s).is_some(), "confirmed loss can still use the writer");
        crate::tabs::finish_graphics_checkpoints(&mut app);
        let recovered = recovery::load(&dir, &id).unwrap().0;
        assert_eq!(recovery::scan(&dir, None).len(), 1);
        assert_eq!(format::load(&original).unwrap(), saved);
        drop(second_pending);
        drop(app);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(Session::new(recovered.clone()).visible_elements().len(), 2, "both strokes must survive writer shutdown");
        assert_eq!(recovered, complete);
    }

    #[test]
    fn the_painter_can_observe_a_confirmed_loss_while_health_is_locked() {
        let health = GraphicsHealth::new();
        assert!(health.record_loss("confirmed device loss"));
        std::thread::scope(|scope| {
            let (locked, ready) = std::sync::mpsc::channel();
            let (release, done) = std::sync::mpsc::channel();
            let held = &health;
            let holder = scope.spawn(move || {
                let _guard = held.state.lock().unwrap();
                locked.send(()).unwrap();
                // Bound only a regression that blocks on the health mutex.
                done.recv_timeout(Duration::from_secs(10)).is_ok()
            });
            ready.recv().unwrap();
            let why = health.painter_loss_reason();
            let released = release.send(()).is_ok();
            assert!(holder.join().unwrap() && released, "the painter waited for the health mutex");
            assert!(why.is_some());
        });
    }

    #[test]
    fn the_painter_can_read_loss_while_its_thread_holds_poisoned_health() {
        let (send, receive) = std::sync::mpsc::channel();
        let painter = std::thread::spawn(move || {
            let health = GraphicsHealth::new();
            let _ = std::panic::catch_unwind(|| health.with(|_| panic!("poison graphics health")));
            assert!(health.state.is_poisoned());
            assert!(health.painter_loss_reason().is_none());
            assert!(health.record_loss("confirmed device loss"));
            {
                let _guard = health.state.lock().unwrap_or_else(PoisonError::into_inner);
                send.send(health.painter_loss_reason().is_some()).unwrap();
            }
            health.reset();
            assert!(health.painter_loss_reason().is_none());
        });
        assert!(receive.recv_timeout(Duration::from_secs(10)).expect("the painter waited for its own health mutex"));
        painter.join().unwrap();
    }

    #[test]
    fn named_tabs_without_a_checkpoint_reopen_their_saved_files() {
        use anicraft_engine::{Session, format, recovery};
        use serde_json::json;

        let dir = std::env::temp_dir().join(format!("anicraft-gpu-tab-fallback-{}", std::process::id()));
        let copies = dir.join("Recovery");
        crate::platform::set_recovery_dir_for_tests(Some(copies.clone()));
        let mut app = crate::app::App::with_context(&egui::Context::default(), Session::default(), Some(dir.join("shot.png")));
        crate::platform::set_recovery_dir_for_tests(None);

        let failed = dir.join("failed.anicraft");
        let missing = dir.join("missing.anicraft");
        let good = dir.join("good.anicraft");
        let mut saved = Vec::new();
        let mut good_copy = None;
        for path in [&failed, &missing, &good] {
            app.run("file.save", json!({"path": path})).unwrap();
            saved.push(app.s.doc.clone());
            let id = app.recovery.doc.id().unwrap();
            if path == &failed {
                // Block publication of the recovery document itself.
                std::fs::create_dir(recovery::document_path(&copies, &id)).unwrap();
            } else if path == &missing {
                app.recovery.doc = Default::default();
            }
            app.run("draw.rect", json!({"x": 10, "y": 15, "w": 20, "h": 25})).unwrap();
            if path == &good {
                good_copy = Some((id, app.s.doc.clone()));
            }
            app.request("file.new", json!({}));
        }
        app.recovery.doc = Default::default();
        app.run("layer.new", json!({})).unwrap();
        assert!(app.s.path.is_none() && app.s.is_dirty());

        let (replacement, failures) = save_and_replace(
            Snapshot::capture(&app),
            |snapshot| Ok(snapshot.files.clone()),
            || {},
        );
        let files = replacement.unwrap();
        let (id, dirty) = good_copy.unwrap();
        assert_eq!(format::load(&recovery::document_path(&copies, &id)).unwrap(), dirty);
        for (path, doc) in [&failed, &missing, &good].into_iter().zip(saved) {
            assert_eq!(format::load(path).unwrap(), doc, "the original file was not overwritten");
        }
        drop(app);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(failures, 3);
        assert_eq!(files, [failed, missing], "the successful and untitled tabs do not get reopen arguments");
    }

    #[test]
    fn a_checkpoint_with_failed_metadata_keeps_its_recovery_copy_without_reopening_the_original() {
        use anicraft_engine::{Session, format, recovery};
        use serde_json::json;

        let dir = std::env::temp_dir().join(format!("anicraft-gpu-metadata-failure-{}", std::process::id()));
        let copies = dir.join("Recovery");
        crate::platform::set_recovery_dir_for_tests(Some(copies.clone()));
        let mut app = crate::app::App::with_context(&egui::Context::default(), Session::default(), Some(dir.join("shot.png")));
        crate::platform::set_recovery_dir_for_tests(None);
        let original = dir.join("saved.anicraft");
        app.run("file.save", json!({"path": original})).unwrap();
        let saved = app.s.doc.clone();
        let id = app.recovery.doc.id().unwrap();
        // Block the first description write without leaving a description marker.
        assert!(!copies.join(format!("{id}.json")).exists(), "no description exists before the blocked write");
        std::fs::create_dir(copies.join(format!("{id}.json"))).unwrap();
        app.run("draw.rect", json!({"x": 10, "y": 15, "w": 20, "h": 25})).unwrap();
        let dirty = app.s.doc.clone();

        let (replacement, failures) = save_and_replace(
            Snapshot::capture(&app),
            |snapshot| Ok(snapshot.files.clone()),
            || {},
        );
        assert_eq!(failures, 1);
        assert!(replacement.unwrap().is_empty(), "a usable checkpoint suppresses the saved-file fallback");
        assert!(!copies.join(format!("{id}.json")).is_file(), "no description was written");
        assert_eq!(format::load(&recovery::document_path(&copies, &id)).unwrap(), dirty);
        assert!(recovery::is_live(&copies, &id));
        assert!(recovery::scan(&copies, None).is_empty());
        crate::tabs::finish_all(&mut app, false);
        drop(app);
        assert!(!recovery::is_live(&copies, &id));

        crate::platform::set_recovery_dir_for_tests(Some(copies.clone()));
        let mut successor = crate::app::App::with_context(&egui::Context::default(), Session::default(), Some(dir.join("shot.png")));
        crate::platform::set_recovery_dir_for_tests(None);
        assert!(successor.recovery.show);
        assert_eq!(successor.recovery.found, [recovery::find(&copies, &id).unwrap()]);
        assert_eq!(recovery::load(&copies, &id).unwrap().0, dirty);
        successor.request("file.recover", json!({"dir": copies, "session": id}));
        assert_eq!(successor.s.doc, dirty);
        assert!(successor.s.is_dirty() && successor.s.path.is_none());
        assert_eq!(successor.tabs.len(), 1);
        assert_eq!(format::load(&original).unwrap(), saved);
        drop(successor);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_completed_deferred_stroke_is_checkpointed_in_a_clean_saved_tab() {
        use anicraft_engine::{Session, format, geom::Vec2, recovery};
        use serde_json::json;

        let dir = std::env::temp_dir().join(format!("anicraft-gpu-deferred-ink-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        crate::platform::set_recovery_dir_for_tests(Some(dir.clone()));
        let ctx = egui::Context::default();
        let mut app = crate::app::App::with_context(&ctx, Session::default(), Some(dir.join("shot.png")));
        crate::platform::set_recovery_dir_for_tests(None);
        let original = dir.join("saved.anicraft");
        app.run("file.save", json!({"path": original})).unwrap();
        let before = app.s.doc.clone();
        let id = app.recovery.doc.id().unwrap();

        app.tool = crate::app::Tool::Brush;
        app.s.style.object_drawing = true;
        app.brush_samples = (0..crate::ink::DEFER_SAMPLES).map(|i| (Vec2::new(10.0 + i as f32, 20.0), None)).collect();
        crate::brushtool::commit(&mut app, &ctx, crate::pathtools::Xf { origin: egui::Pos2::ZERO, zoom: 1.0 });
        assert_eq!(app.ink.len(), 1, "the completed stroke still belongs to the deferred queue");
        assert!(!app.s.is_dirty());

        begin_window(&app, crate::WindowOptions::default(), || {});
        prepare_paint(&app);
        let (_, mut window) = take_recovery(Some("confirmed device loss".into())).unwrap();
        assert_eq!(window.snapshot.as_mut().unwrap().flush(), 0);
        assert!(window.snapshot.as_ref().unwrap().files.is_empty(), "reopening the saved file alone would lose the stroke");
        let recovered = format::load(&recovery::document_path(&dir, &id)).unwrap();
        let recovered = Session::new(recovered);
        assert_eq!(recovered.visible_elements().len(), 1);
        assert_eq!(format::load(&original).unwrap(), before);
        drop(app);
        assert_eq!(recovery::load(&dir, &id).unwrap().1.original, Some(original));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn painter_handoff_replays_pending_ink_in_order_without_waiting_during_frames() {
        use anicraft_engine::{Session, cmds_brush::{PaintMode, stroke_request}, format, geom::Vec2, recovery};
        use serde_json::json;

        let dir = std::env::temp_dir().join(format!("anicraft-gpu-painter-ink-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        crate::platform::set_recovery_dir_for_tests(Some(dir.clone()));
        let ctx = egui::Context::default();
        let mut app = crate::app::App::with_context(&ctx, Session::default(), Some(dir.join("shot.png")));
        crate::platform::set_recovery_dir_for_tests(None);

        let parked = app.recovery.doc.id().unwrap();
        app.run("draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10})).unwrap();
        let parked_doc = app.s.doc.clone();
        app.request("file.new", json!({}));
        let active = app.recovery.doc.id().unwrap();
        app.run("scene.new", json!({"name": "Ink"})).unwrap();
        app.run("draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10, "object": true})).unwrap();
        app.run("modify.convert_to_symbol", json!({"name": "Brush target"})).unwrap();
        app.run("symbol.edit", json!({})).unwrap();
        app.run("timeline.insert_frame", json!({"count": 2, "advance": true})).unwrap();
        assert!(app.s.editing_symbol().is_some() && app.s.frame > 0);
        let before = app.s.doc.clone();
        let before_shapes = app.s.visible_elements().len();
        let before_undo = app.s.history_len();
        let origin = app.s.origin;
        app.s.style.object_drawing = true;
        app.tool = crate::app::Tool::Brush;

        let mut queue = |y, color| {
            let samples: Vec<_> = (0..crate::ink::DEFER_SAMPLES).map(|i| (Vec2::new(10.0 + i as f32, y), None)).collect();
            let params = json!({"points": crate::brushtool::points(&samples), "color": color});
            assert!(crate::ink::defer(&mut app, &ctx, &samples, &params, PaintMode::Normal));
            let request = stroke_request(&app.s, &params).unwrap();
            (crate::ink::control_trace_for_tests(app.ink.last_mut().unwrap()), request)
        };
        let (running, first) = queue(40.0, "#cc0000");
        let (ready, second) = queue(60.0, "#00cc00");
        ready.send(second.prepare()).unwrap();
        drop(ready);
        let (failed, _) = queue(80.0, "#0000cc");
        drop(failed);
        let (release, gate) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            // A timeout only prevents a regression that waits for the trace from hanging the
            // suite. The assertions check the queue, with no frame-time threshold.
            let _ = gate.recv_timeout(Duration::from_secs(30));
            let _ = running.send(first.prepare());
        });

        begin_window(&app, crate::WindowOptions::default(), || {});
        let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| crate::ink::frame(&mut app, ui.ctx()));
        frame.textures_delta.clear();
        prepare_paint(&app);
        assert_eq!(app.ink.len(), 3);
        assert_eq!(app.s.doc, before);

        let health = GraphicsHealth::new();
        let confirmed = || health.painter_loss_reason();
        let panic = "Failed to create staging buffer for index data.";
        assert!(take_painter_recovery(confirmed(), "src/renderer.rs", panic).is_none());
        assert!(health.record_loss("confirmed device loss"));
        assert!(take_painter_recovery(confirmed(), "src/app.rs", "an unrelated panic").is_none());
        let (_, window) = take_painter_recovery(confirmed(), "src/renderer.rs", panic).unwrap();
        assert!(take_recovery(confirmed()).is_none(), "the paint snapshot is consumed once");
        let (result, failures) = save_and_replace(
            window.snapshot.unwrap(),
            |_| {
                let load = |id| format::load(&recovery::document_path(&dir, id)).unwrap();
                assert_eq!(load(&parked), parked_doc);
                Ok(load(&active))
            },
            window.finish_session,
        );
        assert_eq!(failures, 0);
        let recovered = result.unwrap();
        assert_eq!(app.s.doc, before, "the handoff did not paint into the live session");
        assert_eq!(app.s.history_len(), before_undo);
        assert_eq!(app.s.origin, origin);

        release.send(()).unwrap();
        worker.join().unwrap();
        crate::ink::flush(&mut app);
        assert_eq!(app.s.visible_elements().len(), before_shapes + 3);
        assert_eq!(app.s.history_len(), before_undo + 3);
        assert_eq!(recovered, app.s.doc, "recovery paints the same three strokes in the same order and symbol frame");

        begin_window(&app, crate::WindowOptions::default(), || {});
        prepare_paint(&app);
        let (_, mut window) = take_recovery(confirmed()).unwrap();
        assert_eq!(window.snapshot.as_mut().unwrap().flush(), 0);
        assert_eq!(format::load(&recovery::document_path(&dir, &active)).unwrap(), recovered, "a refreshed snapshot does not paint strokes twice");
        drop(app);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn handoff_collects_dirty_active_and_parked_tabs_and_reopens_saved_tabs() {
        use anicraft_engine::{Session, doc::sample, recovery};
        use serde_json::json;

        let dir = std::env::temp_dir().join(format!("anicraft-gpu-tab-snapshots-{}-{}", std::process::id(), recovery::now_secs()));
        std::fs::create_dir(&dir).unwrap();
        crate::platform::set_recovery_dir_for_tests(Some(dir.clone()));
        let mut app = crate::app::App::with_context(&egui::Context::default(), Session::new(sample::demo()), Some(dir.join("shot.png")));
        crate::platform::set_recovery_dir_for_tests(None);
        let parked = app.recovery.doc.id().unwrap();
        app.run("draw.rect", json!({"x": 0, "y": 0, "w": 10, "h": 10})).unwrap();
        let parked_doc = app.s.doc.clone();
        app.request("file.new", json!({}));
        let saved = dir.join("--saved scene.anicraft");
        app.run("file.save", json!({"path": saved})).unwrap();
        app.request("file.new", json!({}));
        let active = app.recovery.doc.id().unwrap();
        app.run("layer.new", json!({})).unwrap();

        let mut snapshot = Snapshot::capture(&app);
        assert_eq!(snapshot.flush(), 0);
        assert_eq!(snapshot.files, [saved]);
        let load = |id| anicraft_engine::format::load(&recovery::document_path(&dir, id)).unwrap();
        assert_eq!(load(&parked), parked_doc);
        assert_eq!(load(&active), app.s.doc);
        drop(app);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn failed_spawn_still_flushes_all_possible_copies_and_finishes_nightly() {
        use anicraft_engine::{doc::sample, recovery::{self, Autosaver, SessionLock}};
        use crate::nightly_session::Session;
        use std::sync::{Arc, atomic::AtomicBool};

        let root = std::env::temp_dir().join(format!("anicraft-gpu-spawn-failure-{}-{}", std::process::id(), recovery::now_secs()));
        std::fs::create_dir(&root).unwrap();
        let dir = root.join("Recovery");
        let health = Session::begin(Some(&root), "before", None).unwrap().unwrap();
        let nightly = crate::Nightly {
            session: Arc::new(Mutex::new(Some(health))),
            previous_unclean: false,
            health_warning: false,
            notice_shown: Arc::new(AtomicBool::new(false)),
        };
        let original = Autosaver::start(SessionLock::acquire(&dir).unwrap()).unwrap();
        let latest = sample::demo();
        let broken = original.checkpoint(&latest, Some(&recovery::document_path(&dir, original.id()))).unwrap();
        let good = original.checkpoint(&latest, None).unwrap();

        let (spawned, failures) = save_and_replace(
            Snapshot {
                tabs: [broken, good]
                    .into_iter()
                    .map(|copy| TabSnapshot {
                        origin: 0,
                        state: 0,
                        original: None,
                        recovery: TabRecovery::Checkpoint { copy, ink: None, was_dirty: true },
                    })
                    .collect(),
                ..Snapshot::default()
            },
            |_| -> std::io::Result<()> {
                assert_eq!(anicraft_engine::format::load(&recovery::document_path(&dir, original.id())).unwrap(), latest);
                std::process::Command::new(root.join("missing exe")).spawn().map(|_| ())
            },
            || nightly.finish(true),
        );
        assert!(spawned.is_err());
        assert_eq!(failures, 1);
        let successor = Session::begin(Some(&root), "after", None).unwrap().unwrap();
        assert!(!successor.previous_unclean());
        successor.finish(false).unwrap();
        original.finish(Some((latest, None)));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The surface policy: a failed configure (the error of #255) is retried by reconfiguring,
    /// then by a new surface; a hidden window or a busy GPU skips the frame.
    #[test]
    fn a_failing_surface_is_reconfigured_then_made_anew() {
        assert!(matches!(surface_action(Surface::Validation, 1), A::Reconfigure));
        assert!(matches!(surface_action(Surface::Outdated, 2), A::Reconfigure));
        assert!(matches!(surface_action(Surface::Validation, RECREATE_AFTER), A::RecreateSurface));
        assert!(matches!(surface_action(Surface::Lost, 0), A::RecreateSurface));
        assert!(matches!(surface_action(Surface::Occluded, 9), A::SkipFrame));
        assert!(matches!(surface_action(Surface::Timeout, 0), A::SkipFrame));
    }

    /// Errors and the device's loss are written down, never a panic; the app hears of each
    /// once. On a `Health` of its own: the process's is read by every app frame, so a test
    /// running an app on another thread took this test's news between its lines (and could be
    /// told by this test's loss to close its window).
    #[test]
    fn errors_and_the_loss_come_to_the_app_once() {
        let mut h = Health::default();
        let now = Instant::now();
        assert_eq!(h.news(now), News::default());
        assert_eq!(h.error("Failed to wait for GPU to come idle before reconfiguring the Surface"), 1);
        let n = h.news(now);
        assert!(n.error.as_deref().is_some_and(|e| e.contains("come idle")) && n.gone.is_none());
        assert_eq!(h.news(now).error, None, "said once");
        assert_eq!(h.lost, None);
        assert!(h.lose("Device lost: DXGI_ERROR_DEVICE_HUNG"));
        assert!(!h.lose("a second loss keeps the first reason"));
        assert_eq!(h.lost.as_deref(), Some("Device lost: DXGI_ERROR_DEVICE_HUNG"));
        assert!(h.news(now).gone.is_some());
        assert_eq!(h.news(now).gone, None, "the app acts once");
        // The notice comes at most once a minute.
        assert!(h.notice_due(10.0) && !h.notice_due(30.0) && h.notice_due(75.0));
    }

    /// A surface failing without a pause for [`STUCK_SECS`] counts as the device gone; one
    /// that drew again since does not.
    #[test]
    fn a_surface_stuck_failing_counts_as_gone() {
        let start = Instant::now();
        let later = start + Duration::from_secs(9);
        let mut h = Health { failing_since: Some(start), last_failure: Some(later), ..Health::default() };
        let n = h.news(later);
        assert!(n.failing && n.gone.is_some_and(|why| why.contains("kept failing")));
        let mut h = Health { failing_since: Some(start), last_failure: Some(start + Duration::from_secs(1)), ..Health::default() };
        let n = h.news(later);
        assert!(!n.failing && n.gone.is_none(), "it drew again since");
    }

    /// The process's health is read by app frames on any thread while this module's tests
    /// run: what they take from it is no longer anything a test here asserts on.
    #[test]
    fn app_frames_on_other_threads_do_not_disturb_the_tests() {
        let readers: Vec<_> = (0..4).map(|_| std::thread::spawn(|| (0..200).for_each(|_| drop(take_news())))).collect();
        for _ in 0..200 {
            errors_and_the_loss_come_to_the_app_once();
        }
        assert!(readers.into_iter().all(|t| t.join().is_ok()));
    }
}

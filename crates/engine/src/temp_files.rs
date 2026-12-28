//! Temporary files an export leaves beside its output while it runs, and removing them when
//! the process is interrupted (#1097).
//!
//! A video export writes to a hidden temporary file beside the output and renames it into
//! place, so a failure never destroys an existing file. The failure paths remove the
//! temporary file, but a signal (Ctrl-C in the CLI) ends the process before any of them run,
//! and the hidden file stayed. So an export registers its temporary file here for as long as
//! it exists, and the CLI's signal handler calls [`cleanup_registered`] before it exits.
//! The encoder writing the file is registered too: a signal sent to the CLI alone does not
//! reach it, and a surviving encoder could create the file again after the sweep.
//! The shell registers too and has no handler: its publish cancel already removes the file,
//! and the registry is empty again once an export ends either way.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Default)]
struct Registry {
    paths: Vec<PathBuf>,
    children: Vec<ChildEntry>,
    /// Encoders being spawned, not yet registered: the sweep waits for these, so it
    /// cannot finish in the gap between spawning an encoder and registering it.
    starting: usize,
}

/// A registered encoder: its process id, and whether it has been reaped. The sweep
/// signals the id only while holding the reaped flag's lock, and the export marks the
/// flag as soon as its wait reaps the encoder, so the sweep does not signal an id whose
/// encoder is gone and whose number the system may have handed to another process.
#[derive(Clone)]
struct ChildEntry {
    pid: u32,
    reaped: Arc<Mutex<bool>>,
}

fn registry() -> &'static Mutex<Registry> {
    static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(Registry::default()))
}

/// A registered temporary file: registered while the guard lives, which is while the file
/// may exist. Dropping the guard only unregisters; removing the file stays the export's own
/// success and failure paths.
pub struct Registered {
    path: PathBuf,
    registry: &'static Mutex<Registry>,
}

/// Registers `path` for removal if the process is interrupted.
pub fn register(path: &Path) -> Registered {
    register_in(registry(), path)
}

/// An encoder being spawned: held from before the spawn until the encoder is
/// registered, so the interruption sweep waits out that gap instead of finishing
/// before the encoder is known to it.
pub struct Starting {
    registry: &'static Mutex<Registry>,
}

/// Marks an encoder as starting; drop the guard once it is registered (or failed).
pub fn starting() -> Starting {
    starting_in(registry())
}

fn starting_in(registry: &'static Mutex<Registry>) -> Starting {
    if let Ok(mut registry) = registry.lock() {
        registry.starting += 1;
    }
    Starting { registry }
}

impl Drop for Starting {
    fn drop(&mut self) {
        if let Ok(mut registry) = self.registry.lock() {
            registry.starting = registry.starting.saturating_sub(1);
        }
    }
}

/// Whether interruption cleanup has begun: an export that has finished encoding checks
/// this before renaming its temporary file over the output, so an interruption that
/// arrived first preserves the existing output.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

pub fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::SeqCst)
}

/// Serialises recording an interruption with an export's final rename: whichever takes
/// the lock first wins, so an interruption recorded first preserves the existing
/// output and a rename completed first is a finished export that stands.
static COMMIT: Mutex<()> = Mutex::new(());

/// Renames `tmp` over `path` unless interruption cleanup has begun, in which case
/// nothing is published and this returns `Ok(false)`.
pub fn commit_rename(tmp: &Path, path: &Path) -> std::io::Result<bool> {
    commit_rename_in(&COMMIT, &INTERRUPTED, tmp, path)
}

fn commit_rename_in(commit: &Mutex<()>, interrupted: &AtomicBool, tmp: &Path, path: &Path) -> std::io::Result<bool> {
    let _commit = commit.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if interrupted.load(Ordering::SeqCst) {
        return Ok(false);
    }
    crate::vfs::rename(tmp, path)?;
    Ok(true)
}

fn register_in(registry: &'static Mutex<Registry>, path: &Path) -> Registered {
    if let Ok(mut registry) = registry.lock() {
        registry.paths.push(path.to_path_buf());
    }
    Registered { path: path.to_path_buf(), registry }
}

impl Drop for Registered {
    fn drop(&mut self) {
        if let Ok(mut registry) = self.registry.lock()
            && let Some(i) = registry.paths.iter().position(|p| p == &self.path)
        {
            registry.paths.remove(i);
        }
    }
}

/// A registered encoder process: registered while the guard lives, which is while it runs.
pub struct RegisteredChild {
    pid: u32,
    registry: &'static Mutex<Registry>,
    reaped: Arc<Mutex<bool>>,
}

/// Registers the encoder process `pid` to be stopped if this process is interrupted, so it
/// cannot write its temporary file after the sweep has removed it.
pub fn register_child(pid: u32) -> RegisteredChild {
    register_child_in(registry(), pid)
}

fn register_child_in(registry: &'static Mutex<Registry>, pid: u32) -> RegisteredChild {
    let reaped = Arc::new(Mutex::new(false));
    if let Ok(mut registry) = registry.lock() {
        registry.children.push(ChildEntry { pid, reaped: Arc::clone(&reaped) });
    }
    RegisteredChild { pid, registry, reaped }
}

impl RegisteredChild {
    /// Waits for the encoder, polling so the interruption sweep can still stop it
    /// during the wait, and marks it reaped the moment the wait collects it.
    pub fn wait(&self, child: &mut std::process::Child) -> std::io::Result<std::process::ExitStatus> {
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    *self.reaped.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = true;
                    return Ok(status);
                }
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(10)),
                Err(e) => return Err(e),
            }
        }
    }
}

impl Drop for RegisteredChild {
    fn drop(&mut self) {
        if let Ok(mut registry) = self.registry.lock()
            && let Some(i) = registry.children.iter().position(|child| child.pid == self.pid)
        {
            registry.children.remove(i);
        }
    }
}

/// Stops an encoder process. Best effort: it may already be gone.
fn stop_child(pid: u32) {
    #[cfg(unix)]
    let _ = std::process::Command::new("kill").args(["-TERM", &pid.to_string()]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    #[cfg(windows)]
    let _ = std::process::Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    #[cfg(not(any(unix, windows)))]
    let _ = pid;
}

/// Removes the files in `paths` that can be removed, keeping the ones that cannot yet.
/// While an encoder is still starting or being stopped, a path that does not exist yet
/// is kept too: the encoder may create it on a later pass, and dropping it now would
/// leave the created file behind.
fn remove(paths: &mut Vec<PathBuf>, keep_absent: bool) {
    paths.retain(|path| std::fs::remove_file(path).is_err() && (keep_absent || path.exists()));
}

/// Stops every registered encoder and removes every registered temporary file. Called from
/// the CLI's signal handler, after which the process exits. The sweep repeats briefly:
/// an encoder that was still starting may register or create its file after the first
/// pass, and on Windows it may hold the file open a moment after being stopped.
pub fn cleanup_registered() {
    {
        let _commit = COMMIT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        INTERRUPTED.store(true, Ordering::SeqCst);
    }
    cleanup_in(registry());
}

fn cleanup_in(registry: &Mutex<Registry>) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let mut pending: Vec<PathBuf> = Vec::new();
    let mut pending_children: Vec<ChildEntry> = Vec::new();
    let mut stopped_a_child = false;
    loop {
        let (paths, children) = registry.lock().map(|mut registry| (std::mem::take(&mut registry.paths), std::mem::take(&mut registry.children))).unwrap_or_default();
        pending.extend(paths);
        pending_children.extend(children);
        pending_children.retain(|child| match child.reaped.try_lock() {
            // Not reaped and nobody waiting: stop it, under the lock, so its number
            // cannot be reaped and reused between the check and the signal.
            Ok(reaped) if !*reaped => {
                stop_child(child.pid);
                stopped_a_child = true;
                false
            }
            // Reaped already: its number may belong to another process now.
            Ok(_) => false,
            // Being marked reaped this instant; look again on the next pass.
            Err(_) => true,
        });
        let starting = registry.lock().map(|registry| registry.starting).unwrap_or(0);
        remove(&mut pending, starting > 0 || !pending_children.is_empty());
        let registry_empty = registry.lock().map(|registry| registry.paths.is_empty() && registry.children.is_empty() && registry.starting == 0).unwrap_or(true);
        if pending.is_empty() && pending_children.is_empty() && registry_empty {
            if !stopped_a_child {
                return;
            }
            // A stopped encoder may still be on its way out: settle, then sweep again.
            stopped_a_child = false;
            std::thread::sleep(std::time::Duration::from_millis(100));
            continue;
        }
        if std::time::Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("anicraft-temp-files-{tag}-{}", std::process::id()))
    }

    #[test]
    fn a_registered_file_is_listed_until_its_guard_drops() {
        let path = temp("guard");
        let guard = register(&path);
        assert!(registry().lock().unwrap().paths.contains(&path));
        drop(guard);
        assert!(!registry().lock().unwrap().paths.contains(&path));
    }

    #[test]
    fn remove_takes_the_files_it_is_given_and_leaves_the_rest() {
        let (gone, kept) = (temp("gone"), temp("kept"));
        std::fs::write(&gone, b"x").unwrap();
        std::fs::write(&kept, b"x").unwrap();
        let mut paths = vec![gone.clone()];
        remove(&mut paths, false);
        assert!(paths.is_empty() && !gone.exists());
        assert!(kept.exists());
        let _ = std::fs::remove_file(kept);
    }

    /// The whole sweep, on a registry of its own so other tests' exports are untouched:
    /// the encoder is stopped and its file removed.
    #[cfg(unix)]
    #[test]
    fn cleanup_stops_the_encoder_and_removes_its_file() {
        let registry: &'static Mutex<Registry> = Box::leak(Box::new(Mutex::new(Registry::default())));
        let path = temp("sweep");
        std::fs::write(&path, b"partial").unwrap();
        let _file = register_in(registry, &path);
        let mut child = std::process::Command::new("sleep").arg("60").spawn().unwrap();
        let _encoder = register_child_in(registry, child.id());
        cleanup_in(registry);
        assert!(!path.exists(), "the temporary file stayed");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while child.try_wait().unwrap().is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(child.try_wait().unwrap().is_some(), "the encoder kept running");
    }

    /// An encoder already reaped through its guard is never signalled by the sweep, so a
    /// reused process number cannot be hit.
    #[cfg(unix)]
    #[test]
    fn cleanup_never_signals_a_reaped_encoder() {
        let registry: &'static Mutex<Registry> = Box::leak(Box::new(Mutex::new(Registry::default())));
        let path = temp("reaped");
        std::fs::write(&path, b"partial").unwrap();
        let _file = register_in(registry, &path);
        let mut child = std::process::Command::new("sleep").arg("60").spawn().unwrap();
        let encoder = register_child_in(registry, child.id());
        let _ = child.kill();
        encoder.wait(&mut child).unwrap();
        cleanup_in(registry);
        assert!(!path.exists(), "the temporary file stayed");
    }

    /// The sweep waits out an encoder that is still starting, then stops it once it
    /// registers: it cannot finish in the spawn-to-register gap.
    #[cfg(unix)]
    #[test]
    fn cleanup_waits_for_a_starting_encoder() {
        let registry: &'static Mutex<Registry> = Box::leak(Box::new(Mutex::new(Registry::default())));
        let starting = starting_in(registry);
        let sweep = std::thread::spawn(move || cleanup_in(registry));
        std::thread::sleep(std::time::Duration::from_millis(150));
        assert!(!sweep.is_finished(), "the sweep finished while an encoder was starting");
        let mut child = std::process::Command::new("sleep").arg("60").spawn().unwrap();
        let _encoder = register_child_in(registry, child.id());
        drop(starting);
        sweep.join().unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while child.try_wait().unwrap().is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(child.try_wait().unwrap().is_some(), "the encoder kept running");
    }

    /// The rename and the interruption record are serialised: interruption first
    /// publishes nothing, rename first stands.
    #[test]
    fn commit_rename_loses_to_an_interruption_recorded_first() {
        let commit = Mutex::new(());
        let interrupted = AtomicBool::new(true);
        let (tmp, out) = (temp("commit-tmp"), temp("commit-out"));
        std::fs::write(&tmp, b"new").unwrap();
        std::fs::write(&out, b"old").unwrap();
        assert!(!commit_rename_in(&commit, &interrupted, &tmp, &out).unwrap());
        assert_eq!(std::fs::read(&out).unwrap(), b"old", "the existing output stands");
        interrupted.store(false, Ordering::SeqCst);
        assert!(commit_rename_in(&commit, &interrupted, &tmp, &out).unwrap());
        assert_eq!(std::fs::read(&out).unwrap(), b"new", "the finished export stands");
        let _ = std::fs::remove_file(out);
    }

    #[cfg(unix)]
    #[test]
    fn stopping_a_child_ends_it() {
        let mut child = std::process::Command::new("sleep").arg("60").spawn().unwrap();
        stop_child(child.id());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while child.try_wait().unwrap().is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(child.try_wait().unwrap().is_some(), "the child kept running");
    }
}

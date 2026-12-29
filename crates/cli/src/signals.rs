//! Interruption handling for the CLI binary (#1097): an interrupted export removes its
//! registered temporary files before the process goes, and the exit code stays
//! 128 + the signal, as the shell reports it. Without a handler the signal ends the
//! process before the export's own cleanup can run.

use std::sync::atomic::{AtomicI32, Ordering};

/// The signal that interrupted this process, once one has: the handler records it before
/// cleaning up, so a command that finishes at the same moment cannot exit with its own
/// code (or cut the cleanup short) instead of the signal's.
static INTERRUPTED: AtomicI32 = AtomicI32::new(0);

/// Removes an interrupted export's registered temporary files, then exits with
/// 128 + the signal.
fn interrupted(signal: i32) -> ! {
    if !claim_exit(&INTERRUPTED, signal) {
        // Normal completion claimed the exit first: it is already on its way out.
        loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
    }
    anicraft_engine::temp_files::cleanup_registered();
    std::process::exit(128 + signal);
}

/// Claims the process exit for `claim` (a signal number, or -1 for normal completion):
/// exactly one side wins, so a signal arriving as the command finishes cannot cut the
/// cleanup short or report the wrong status, and normal completion already claimed is
/// where a newly arriving signal stops taking precedence.
fn claim_exit(state: &AtomicI32, claim: i32) -> bool {
    state.compare_exchange(0, claim, Ordering::SeqCst, Ordering::SeqCst).is_ok()
}

/// Installs the interruption handler. The signals are registered inside the listener
/// thread on Unix: if the thread cannot start, nothing is registered and the signals
/// keep their default action.
#[cfg(unix)]
pub fn install() {
    // Registration stays inside the listener thread, so a thread that cannot start
    // leaves the signals at their default action; the command waits for registration
    // either way, so no export can create its temporary file before the handler is in.
    let (registered, wait) = std::sync::mpsc::channel::<()>();
    let started = std::thread::Builder::new().name("anicraft-signals".into()).spawn(move || {
        use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
        let signals = signal_hook::iterator::Signals::new([SIGINT, SIGTERM, SIGHUP]);
        let _ = registered.send(());
        if let Ok(mut signals) = signals
            && let Some(signal) = signals.forever().next()
        {
            interrupted(signal);
        }
    });
    if started.is_ok() {
        let _ = wait.recv();
    }
}

#[cfg(windows)]
pub fn install() {
    let _ = ctrlc::set_handler(|| interrupted(2));
}

#[cfg(not(any(unix, windows)))]
pub fn install() {}

/// Exits after a command, unless an interruption claimed the exit first, in which
/// case the handler exits with the signal's code once its cleanup is done.
pub fn finish(code: i32) -> ! {
    if claim_exit(&INTERRUPTED, -1) {
        std::process::exit(code);
    }
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exactly_one_side_claims_the_exit() {
        let state = AtomicI32::new(0);
        assert!(claim_exit(&state, 2), "the interruption claims first");
        assert!(!claim_exit(&state, -1), "normal completion cannot take it back");
        let state = AtomicI32::new(0);
        assert!(claim_exit(&state, -1), "normal completion claims first");
        assert!(!claim_exit(&state, 15), "a late signal does not take precedence");
    }

    /// Installing registers the handler without interrupting anything.
    #[cfg(unix)]
    #[test]
    fn installing_the_handler_interrupts_nothing() {
        install();
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(INTERRUPTED.load(Ordering::SeqCst), 0);
    }
}

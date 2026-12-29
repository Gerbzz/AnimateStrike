//! Crash recovery (ADR 0015): autosaved copies of open documents in a recovery folder, so a
//! crash, power cut or killed process loses at most the last autosave interval of work.
//!
//! One running editor is one *recovery session* with an id (`SessionLock`). Its files in the
//! recovery folder are:
//!
//! * `<id>.anicraft`: the document, an ordinary `.anicraft` file (it opens like any other);
//! * `<id>.json`: what it is ([`RecoveryMeta`]: original path, name, when, which version);
//! * `<id>.lock`: held with an exclusive OS file lock while the session runs. The OS drops
//!   the lock when the process dies, however it dies, so "locked" means "alive" and an
//!   unlockable-free file means "left behind by a session that didn't close cleanly".
//!
//! Writes are atomic: each file goes to a new `<name>.<random>.tmp`, is flushed to disk and renamed
//! over the old one, so a crash mid-write leaves the previous autosave intact. Recovery files only ever
//! live in the recovery folder under a validated session id, and [`write`] refuses a target
//! that is the user's own document, so autosave never writes over the user's file.
//!
//! [`Autosaver`] does the writing on a background thread: the caller hands it a snapshot of
//! the persistent document (an `Arc` clone, O(1)) and never waits for serialization or disk.

use crate::{EngineError, Result, format};
use anicraft_doc::Document;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, Weak};
use web_time::{Instant, SystemTime, UNIX_EPOCH};

/// Version of the `<id>.json` description.
pub const META_VERSION: u32 = 1;
/// Longest session id accepted (ids are generated; anything else is someone else's file).
const MAX_ID: usize = 64;
/// Most entries looked at in a recovery folder.
const MAX_SCAN: usize = 4096;
/// Largest description file read.
const MAX_META_BYTES: u64 = 64 * 1024;
/// An optional first member of the native JSON envelope, ignored by ordinary document readers.
const DESCRIPTION_DIGEST_PREFIX: &str = "{\"recovery_sha256\":\"";

/// What a recovery file holds, written beside it as `<id>.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecoveryMeta {
    pub version: u32,
    /// The session that wrote it.
    pub session: String,
    /// Where the document was saved before (`None`: never saved, or imported).
    pub original: Option<PathBuf>,
    /// Display name: the original's file name, else "Untitled".
    pub name: String,
    /// Seconds since 1970 (UTC) when it was written.
    pub saved_at: u64,
    /// The AniCraft version that wrote it.
    pub app: String,
    /// Movie frames and scenes, for the restore list.
    pub frames: u32,
    pub scenes: usize,
}

impl RecoveryMeta {
    /// Describes `doc`, last saved at `original`, for session `session`.
    pub fn describe(session: &str, doc: &Document, original: Option<&Path>) -> RecoveryMeta {
        RecoveryMeta {
            version: META_VERSION,
            session: session.to_string(),
            original: original.map(Path::to_path_buf),
            name: display_name(original),
            saved_at: now_secs(),
            app: env!("CARGO_PKG_VERSION").to_string(),
            frames: doc.frame_count(),
            scenes: doc.scenes.len(),
        }
    }

    /// Whether the original was saved after this copy was written.
    pub fn original_is_newer(&self) -> bool {
        let Some(o) = &self.original else { return false };
        let modified = std::fs::metadata(o).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        modified.is_some_and(|m| m.as_secs() > self.saved_at)
    }
}

/// "walk.anicraft" for a saved document, "Untitled" otherwise.
pub fn display_name(original: Option<&Path>) -> String {
    original.and_then(Path::file_name).map_or_else(|| "Untitled".to_string(), |n| n.to_string_lossy().into_owned())
}

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A recovery file left behind by a session that is no longer running.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub session: String,
    /// The `.anicraft` copy.
    pub document: PathBuf,
    pub meta: RecoveryMeta,
    pub bytes: u64,
}

impl Entry {
    /// The original file changed after this copy was written (saved later, e.g. just before
    /// the crash): restoring must not put the older copy back over it.
    pub fn original_is_newer(&self) -> bool {
        self.meta.original_is_newer()
    }

    pub fn to_json(&self) -> Value {
        json!({
            "session": self.session,
            "document": self.document.display().to_string(),
            "name": self.meta.name,
            "original": self.meta.original.as_ref().map(|p| p.display().to_string()),
            "saved_at": self.meta.saved_at,
            "frames": self.meta.frames,
            "scenes": self.meta.scenes,
            "app": self.meta.app,
            "bytes": self.bytes,
            "original_newer": self.original_is_newer(),
        })
    }
}

/// Session ids are ours: ASCII letters, digits, `-` and `_`, so they can never name a path
/// outside the recovery folder.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_ID && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn check_id(id: &str) -> Result<()> {
    if valid_id(id) { Ok(()) } else { Err(EngineError::Param(format!("'{}' is not a recovery session id", id.chars().take(80).collect::<String>()))) }
}

fn file(dir: &Path, id: &str, ext: &str) -> PathBuf {
    dir.join(format!("{id}.{ext}"))
}

/// The recovery copy of session `id` in `dir`.
pub fn document_path(dir: &Path, id: &str) -> PathBuf {
    file(dir, id, "anicraft")
}

/// Writes `bytes` to `path` atomically: a temp file beside it, flushed to disk, renamed over it.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    // Unguessable and created exclusively, so a planted file or symlink can't redirect the write.
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", crate::vfs::random_suffix()));
    let tmp = PathBuf::from(tmp);
    let result = (|| -> std::io::Result<()> {
        {
            // Closed before the rename (Windows can't rename an open file).
            let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
            f.write_all(bytes)?;
            f.sync_all()?;
        }
        injected_failure(path)?;
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(result?)
}

/// The path whose next [`write_atomic`] fails after its temp file is written, before the rename.
#[cfg(test)]
static FAIL_NEXT_WRITE_TO: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Test-only: fails once, for `path` only, so the write error path runs deterministically.
#[cfg(test)]
fn injected_failure(path: &Path) -> std::io::Result<()> {
    let mut slot = FAIL_NEXT_WRITE_TO.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if slot.as_deref() == Some(path) {
        *slot = None;
        return Err(std::io::Error::other("injected test failure"));
    }
    Ok(())
}

#[cfg(not(test))]
fn injected_failure(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

/// Same file, after resolving links and `..` where the file exists.
fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Only a copy with a session lock or description beside it belongs to recovery.
fn has_recovery_marker(dir: &Path, id: &str) -> bool {
    file(dir, id, "lock").is_file() || file(dir, id, "json").is_file()
}

/// Keep the marker if a regular copy survives or its presence cannot be checked.
fn recovery_document_missing(dir: &Path, id: &str) -> bool {
    match std::fs::symlink_metadata(document_path(dir, id)) {
        Ok(meta) => !meta.is_file(),
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Timings of one autosave, for the performance budget.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WriteStats {
    pub bytes: u64,
    pub serialize_ms: f64,
    pub write_ms: f64,
}

fn description_digest(document_body: &str, description: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(document_body);
    hash.update([0]); // JSON has no literal NUL, so this separates the two byte strings.
    hash.update(description);
    format!("{:x}", hash.finalize())
}

fn description_matches(document: &str, description: &str) -> bool {
    let Some((digest, body)) = document.strip_prefix(DESCRIPTION_DIGEST_PREFIX).and_then(|s| s.split_once("\",")) else { return false };
    digest.len() == 64 && digest == description_digest(body, description)
}

/// Writes the recovery copy of session `id`: the document, then its description, each atomic.
pub fn write(dir: &Path, id: &str, doc: &Document, meta: &RecoveryMeta) -> Result<WriteStats> {
    check_id(id)?;
    let target = document_path(dir, id);
    if meta.original.as_deref().is_some_and(|o| same_file(o, &target)) {
        return Err(EngineError::State(format!("{} is the document itself; autosave never writes over it", target.display())));
    }
    // A file there that isn't a recovery copy (no lock or description beside it) is someone's.
    if target.exists() && !has_recovery_marker(dir, id) {
        return Err(EngineError::State(format!("{} is not an autosave; autosave never writes over it", target.display())));
    }
    let t = Instant::now();
    let mut json = format::to_json(doc)?;
    let mut meta = meta.clone();
    meta.session = id.to_string();
    let description = serde_json::to_string_pretty(&meta).map_err(|e| EngineError::Format(e.to_string()));
    if let Ok(description) = &description {
        let body = json.strip_prefix('{').ok_or_else(|| EngineError::Format("expected an .anicraft document object".into()))?;
        let digest = description_digest(body, description);
        json.replace_range(..1, &format!("{DESCRIPTION_DIGEST_PREFIX}{digest}\","));
    }
    let serialize_ms = t.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    std::fs::create_dir_all(dir)?;
    write_atomic(&target, json.as_bytes())?;
    write_atomic(&file(dir, id, "json"), description?.as_bytes())?;
    Ok(WriteStats { bytes: json.len() as u64, serialize_ms, write_ms: t.elapsed().as_secs_f64() * 1000.0 })
}

/// Removes session `id`'s recovery copy and description (and leftover temp files), keeping its
/// lock. Returns how many files went.
pub fn clear(dir: &Path, id: &str) -> Result<usize> {
    check_id(id)?;
    // Keep the recovery markers and description if the copy could not be removed.
    let mut n = match std::fs::remove_file(document_path(dir, id)) {
        Ok(()) => 1,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error.into()),
    };
    // Known names are removed directly, so they go even when the folder can't be listed. A
    // NotFound is the normal case and is ignored, as elsewhere in this module.
    for path in [file(dir, id, "json"), legacy_temp(dir, id, "anicraft"), legacy_temp(dir, id, "json")] {
        if std::fs::remove_file(path).is_ok() {
            n += 1;
        }
    }
    // Leftover randomized temp files of a write that never finished: only listing finds these
    // (see `is_random_temp_of`).
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.file_name().to_str().is_some_and(|name| is_random_temp_of(name, id)) && std::fs::remove_file(e.path()).is_ok() {
                n += 1;
            }
        }
    }
    Ok(n)
}

/// Wait for one known handoff session, keeping the normal scan's liveness checks
/// intact. Called on the replacement's bounded startup worker, never the UI thread.
pub fn wait_for_release(dir: &Path, id: &str) -> Result<()> {
    check_id(id)?;
    let lock = match OpenOptions::new().read(true).write(true).open(file(dir, id, "lock")) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    match lock.lock() {
        Ok(()) => lock.unlock()?,
        Err(e) if e.kind() == std::io::ErrorKind::Unsupported => {} // Same as SessionLock::acquire.
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

/// The legacy temp name of session `id`'s file `ext`: `<id>.<ext>.tmp`.
fn legacy_temp(dir: &Path, id: &str, ext: &str) -> PathBuf {
    dir.join(format!("{id}.{ext}.tmp"))
}

/// Whether `name` is a randomized temp file of session `id`'s writes: `<id>.<ext>.<16 lowercase
/// hex digits>.tmp` (what [`write_atomic`] makes), where `<ext>` is one of the session's two files.
/// Anything else sharing the prefix, including the legacy name, is not matched here.
fn is_random_temp_of(name: &str, id: &str) -> bool {
    let Some(rest) = name.strip_prefix(id).and_then(|r| r.strip_prefix('.')) else { return false };
    ["anicraft", "json"].iter().any(|ext| {
        rest.strip_prefix(ext)
            .and_then(|r| r.strip_prefix('.'))
            .and_then(|r| r.strip_suffix(".tmp"))
            .is_some_and(|hex| hex.len() == 16 && hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    })
}

/// Whether session `id` is running: its lock file is locked by a live process.
pub fn is_live(dir: &Path, id: &str) -> bool {
    let Ok(f) = OpenOptions::new().read(true).write(true).open(file(dir, id, "lock")) else { return false };
    match f.try_lock() {
        Ok(()) => {
            let _ = f.unlock();
            false
        }
        Err(std::fs::TryLockError::WouldBlock) => true,
        // No locking on this file system: we can't tell, so offer it (restoring only reads).
        Err(std::fs::TryLockError::Error(_)) => false,
    }
}

fn read_description(dir: &Path, id: &str) -> Option<String> {
    let path = file(dir, id, "json");
    if std::fs::metadata(&path).ok()?.len() > MAX_META_BYTES {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

fn parse_description(id: &str, text: Option<&str>) -> RecoveryMeta {
    let meta = text.and_then(|t| serde_json::from_str::<RecoveryMeta>(t).ok());
    let mut meta = meta.unwrap_or_else(|| RecoveryMeta { name: "Untitled".into(), ..Default::default() });
    meta.session = id.to_string();
    if meta.name.trim().is_empty() {
        meta.name = display_name(meta.original.as_deref());
    }
    meta.name = meta.name.chars().take(256).collect();
    meta
}

fn read_meta(dir: &Path, id: &str) -> RecoveryMeta {
    parse_description(id, read_description(dir, id).as_deref())
}

/// Recovery copies in `dir` left by sessions that are no longer running (not `own`), newest
/// first. A missing or unreadable folder has none.
pub fn scan(dir: &Path, own: Option<&str>) -> Vec<Entry> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<Entry> = rd
        .take(MAX_SCAN)
        .flatten()
        .filter_map(|e| {
            let name = e.file_name();
            let id = name.to_str()?.strip_suffix(".anicraft")?.to_string();
            // Ours only: a session's lock or description sits beside its copy (a document the
            // user saved into this folder has neither).
            if !valid_id(&id) || !has_recovery_marker(dir, &id) || own == Some(id.as_str()) || is_live(dir, &id) {
                return None;
            }
            let bytes = e.metadata().ok().filter(|m| m.is_file())?.len();
            let meta = read_meta(dir, &id);
            Some(Entry { document: e.path(), session: id, meta, bytes })
        })
        .collect();
    out.sort_by(|a, b| b.meta.saved_at.cmp(&a.meta.saved_at).then_with(|| a.session.cmp(&b.session)));
    out
}

/// The entry for session `id`, if it was left behind.
pub fn find(dir: &Path, id: &str) -> Result<Entry> {
    let (document, bytes) = find_document(dir, id)?;
    Ok(Entry { session: id.to_string(), document, meta: read_meta(dir, id), bytes })
}

fn find_document(dir: &Path, id: &str) -> Result<(PathBuf, u64)> {
    check_id(id)?;
    if is_live(dir, id) {
        return Err(EngineError::State("that document is open in another AniCraft window; it is still being autosaved there".into()));
    }
    let document = document_path(dir, id);
    let ours = has_recovery_marker(dir, id);
    let bytes = std::fs::symlink_metadata(&document).ok().filter(|m| ours && m.is_file()).ok_or_else(|| EngineError::State(format!("no autosaved document '{id}' in {}", dir.display())))?.len();
    Ok((document, bytes))
}

/// Removes lock files of ended sessions that left no recovery copy (sessions that crashed
/// with nothing unsaved). Returns how many went.
pub fn prune(dir: &Path) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let stale: Vec<String> = rd
        .take(MAX_SCAN)
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_suffix(".lock").map(str::to_string))
        .filter(|id| valid_id(id) && !is_live(dir, id) && recovery_document_missing(dir, id))
        .collect();
    stale.iter().filter(|id| std::fs::remove_file(file(dir, id, "lock")).is_ok()).count()
}

/// Loads a left-behind recovery copy.
pub fn load(dir: &Path, id: &str) -> Result<(Document, RecoveryMeta)> {
    let (path, _) = find_document(dir, id)?;
    let text = format::read_json(&path)?;
    let doc = format::from_json(&text)?;
    let description = read_description(dir, id).filter(|description| description_matches(&text, description));
    Ok((doc, parse_description(id, description.as_deref())))
}

/// Deletes a left-behind recovery copy and everything else of its session. Irreversible.
pub fn discard(dir: &Path, id: &str) -> Result<usize> {
    find(dir, id)?;
    let n = clear(dir, id)?;
    let _ = std::fs::remove_file(file(dir, id, "lock"));
    Ok(n)
}

// ----- the running session ----------------------------------------------------------------------

/// A running session's identity, held as an exclusive lock on `<id>.lock` until it is
/// [released](SessionLock::release) or the process ends.
#[derive(Debug)]
pub struct SessionLock {
    file: File,
    dir: PathBuf,
    id: String,
}

impl SessionLock {
    /// Creates the folder if needed and takes a fresh session id.
    pub fn acquire(dir: &Path) -> Result<SessionLock> {
        std::fs::create_dir_all(dir)?;
        let millis = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let base = format!("{millis:x}-{}", std::process::id());
        for n in 0..64u32 {
            let id = if n == 0 { base.clone() } else { format!("{base}-{n}") };
            let path = file(dir, &id, "lock");
            // `create_new`: two sessions never share a lock file, even when started together.
            let Ok(f) = OpenOptions::new().read(true).write(true).create_new(true).open(&path) else { continue };
            match f.try_lock() {
                Ok(()) => return Ok(SessionLock { file: f, dir: dir.to_path_buf(), id }),
                Err(std::fs::TryLockError::Error(e)) if e.kind() == std::io::ErrorKind::Unsupported => {
                    // A file system without locks: run without liveness (see `is_live`).
                    return Ok(SessionLock { file: f, dir: dir.to_path_buf(), id });
                }
                Err(_) => continue,
            }
        }
        Err(EngineError::State(format!("could not start a recovery session in {}", dir.display())))
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Releases the OS lock. A surviving copy keeps its lock file as a recovery marker,
    /// including when its description could not be written. Call [`clear`] to discard the copy.
    // (On wasm32 `File` can't exist, so there it has no `Drop`; the desktop needs the close.)
    #[cfg_attr(target_arch = "wasm32", allow(clippy::drop_non_drop))]
    pub fn release(self) {
        let remove_marker = recovery_document_missing(&self.dir, &self.id);
        let _ = self.file.unlock();
        drop(self.file);
        if remove_marker {
            let _ = std::fs::remove_file(file(&self.dir, &self.id, "lock"));
        }
    }
}

// ----- background writer ------------------------------------------------------------------------

enum Job {
    Write { doc: Box<Document>, meta: Box<RecoveryMeta>, tag: u64 },
    Clear { tag: u64 },
    Checkpoint { doc: Box<Document>, original: Option<PathBuf>, done: Sender<Result<WriteStats>> },
}

/// An owned recovery copy the window can flush even if its painter fails outside the app.
/// It uses the same writer and session as the normal autosave, so the writes cannot race.
pub struct Checkpoint {
    tx: Weak<Sender<Job>>,
    doc: Box<Document>,
    original: Option<PathBuf>,
    dir: PathBuf,
    id: String,
}

impl Checkpoint {
    pub fn session_id(&self) -> &str {
        &self.id
    }

    /// The document this checkpoint will write. Recovery can finish deferred edits in this
    /// copy while keeping the same writer and original file association.
    pub fn document_mut(&mut self) -> &mut Document {
        &mut self.doc
    }

    /// Wait for this snapshot's write, including any I/O error, before releasing the process.
    pub fn flush(self) -> Result<WriteStats> {
        let (done, result) = std::sync::mpsc::channel();
        self.tx.upgrade().ok_or_else(|| EngineError::State("the recovery writer stopped".into()))?
            .send(Job::Checkpoint { doc: self.doc, original: self.original, done })
            .map_err(|_| EngineError::State("the recovery writer stopped".into()))?;
        result.recv().map_err(|_| EngineError::State("the recovery write did not finish".into()))?
    }

    /// Flush before restarting, and report whether the replacement can offer a readable copy.
    /// A failed write may leave an earlier copy intact, or publish the document before its
    /// description fails. The lock file remains a marker after release if the document survives.
    pub fn flush_for_restart(self) -> (Result<WriteStats>, bool) {
        let (dir, id, original) = (self.dir.clone(), self.id.clone(), self.original.clone());
        let result = self.flush();
        let available = result.is_ok() || {
            let target = document_path(&dir, &id);
            !original.as_deref().is_some_and(|path| same_file(path, &target))
                && has_recovery_marker(&dir, &id)
                && std::fs::symlink_metadata(&target).is_ok_and(|meta| meta.is_file())
                && format::load(&target).is_ok()
        };
        (result, available)
    }
}

/// What the background writer finished.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Written { tag: u64, stats: WriteStats },
    Cleared { tag: u64 },
    Failed { tag: u64, error: String },
}

/// Writes recovery copies on its own thread. Jobs run in order; when several are waiting only
/// the newest runs (each write replaces the last, and a clear removes it), so a slow disk never
/// builds a queue. Dropping it stops the thread but leaves the files: only
/// [`Autosaver::finish`] decides whether a session ended cleanly.
pub struct Autosaver {
    lock: Option<SessionLock>,
    tx: Option<Arc<Sender<Job>>>,
    done: Receiver<Outcome>,
    thread: Option<std::thread::JoinHandle<()>>,
    next_tag: u64,
}

impl Autosaver {
    pub fn start(lock: SessionLock) -> Result<Autosaver> {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        let (done_tx, done) = std::sync::mpsc::channel();
        let dir = lock.dir.clone();
        let id = lock.id.clone();
        let thread = std::thread::Builder::new().name("anicraft-autosave".into()).spawn(move || worker(&dir, &id, &rx, &done_tx))?;
        Ok(Autosaver { lock: Some(lock), tx: Some(Arc::new(tx)), done, thread: Some(thread), next_tag: 0 })
    }

    pub fn id(&self) -> &str {
        self.lock.as_ref().map_or("", |l| l.id.as_str())
    }

    pub fn dir(&self) -> Option<&Path> {
        self.lock.as_ref().map(|l| l.dir.as_path())
    }

    fn send(&mut self, job: impl FnOnce(u64) -> Job) -> u64 {
        self.next_tag += 1;
        let tag = self.next_tag;
        if let Some(tx) = &self.tx {
            let _ = tx.send(job(tag));
        }
        tag
    }

    /// Queues a write of `doc` (a cheap snapshot). Returns its tag.
    pub fn write(&mut self, doc: Document, original: Option<&Path>) -> u64 {
        let meta = RecoveryMeta::describe(self.id(), &doc, original);
        self.send(|tag| Job::Write { doc: Box::new(doc), meta: Box::new(meta), tag })
    }

    /// The sender and its destination belong to one writer for its entire lifetime. A
    /// replacement writer must receive a new checkpoint, even if its paths look the same.
    pub fn owns_checkpoint(&self, checkpoint: &Checkpoint) -> bool {
        self.tx.as_ref().is_some_and(|tx| Weak::ptr_eq(&checkpoint.tx, &Arc::downgrade(tx)))
            && self.lock.as_ref().is_some_and(|lock| lock.id == checkpoint.id && lock.dir == checkpoint.dir)
    }

    pub fn checkpoint(&self, doc: &Document, original: Option<&Path>) -> Option<Checkpoint> {
        let lock = self.lock.as_ref()?;
        Some(Checkpoint {
            tx: Arc::downgrade(self.tx.as_ref()?),
            doc: Box::new(doc.clone()),
            original: original.map(Path::to_path_buf),
            dir: lock.dir.clone(),
            id: lock.id.clone(),
        })
    }

    /// Queues removal of this session's recovery copy (after a save, or when the work is gone).
    pub fn clear(&mut self) -> u64 {
        self.send(|tag| Job::Clear { tag })
    }

    /// Finished jobs since the last call.
    pub fn poll(&self) -> Vec<Outcome> {
        let mut v = Vec::new();
        loop {
            match self.done.try_recv() {
                Ok(o) => v.push(o),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return v,
            }
        }
    }

    /// Ends the session. `Some(doc)`: the work isn't safe yet, so write it one last time and
    /// keep it for the next start. `None`: a clean exit, so the recovery copy and the lock go.
    /// Waits for the writer (at most one write).
    pub fn finish(mut self, last: Option<(Document, Option<PathBuf>)>) -> Vec<Outcome> {
        match last {
            Some((doc, original)) => {
                self.write(doc, original.as_deref());
            }
            None => {
                self.clear();
            }
        }
        self.stop();
        let out = self.poll();
        if let Some(lock) = self.lock.take() {
            lock.release();
        }
        out
    }

    fn stop(&mut self) {
        self.tx = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Autosaver {
    fn drop(&mut self) {
        self.stop();
    }
}

fn worker(dir: &Path, id: &str, rx: &Receiver<Job>, done: &Sender<Outcome>) {
    while let Ok(mut job) = rx.recv() {
        // Only the newest ordinary job matters. A checkpoint must be acknowledged, even
        // when a later write or clear is already queued.
        while !matches!(job, Job::Checkpoint { .. }) && let Ok(newer) = rx.try_recv() {
            job = newer;
        }
        let outcome = match job {
            Job::Write { doc, meta, tag } => match write(dir, id, &doc, &meta) {
                Ok(stats) => Outcome::Written { tag, stats },
                Err(e) => Outcome::Failed { tag, error: e.to_string() },
            },
            Job::Clear { tag } => match clear(dir, id) {
                Ok(_) => Outcome::Cleared { tag },
                Err(e) => Outcome::Failed { tag, error: e.to_string() },
            },
            Job::Checkpoint { doc, original, done } => {
                let meta = RecoveryMeta::describe(id, &doc, original.as_deref());
                let _ = done.send(write(dir, id, &doc, &meta));
                continue;
            }
        };
        if done.send(outcome).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use anicraft_doc::sample;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("anicraft-recovery-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn painter_checkpoint_flushes_the_latest_edits_through_the_recovery_writer() {
        let dir = tmp("painter-checkpoint");
        let mut saver = Autosaver::start(SessionLock::acquire(&dir).unwrap()).unwrap();
        let id = saver.id().to_owned();
        let before = Document::default();
        let latest = sample::demo();
        saver.write(before, None);
        saver.checkpoint(&latest, None).unwrap().flush().unwrap();
        assert_eq!(format::load(&document_path(&dir, &id)).unwrap(), latest);
        // The checkpoint uses the writer's ordinary safeguards and reports a refusal without
        // replacing the good copy.
        let (refused, available) = saver.checkpoint(&sample::demo(), Some(&document_path(&dir, &id))).unwrap().flush_for_restart();
        assert!(refused.is_err() && !available, "never offer the user's original as a recovery copy");
        assert_eq!(format::load(&document_path(&dir, &id)).unwrap(), latest);
        let abandoned = saver.checkpoint(&latest, None).unwrap();
        saver.finish(Some((latest.clone(), None)));
        let (stopped, available) = abandoned.flush_for_restart();
        assert!(stopped.is_err() && available, "keep the earlier copy even if the writer stopped");
        assert_eq!(load(&dir, &id).unwrap().0, latest);
    }

    fn restore_save_as_checkpoint(block_description: bool) -> (Option<PathBuf>, PathBuf) {
        let root = tmp(if block_description { "save-as-description-error" } else { "save-as-description-success" });
        let dir = root.join("recovery");
        let lock = SessionLock::acquire(&dir).unwrap();
        let id = lock.id().to_owned();
        let original = root.join("A.anicraft");
        let renamed = root.join("B.anicraft");

        let mut session = Session::new(sample::demo());
        session.execute("file.save", &json!({"path": original})).unwrap();
        let original_bytes = std::fs::read(&original).unwrap();
        session.execute("doc.set_stage", &json!({"width": session.doc.stage.width + 1})).unwrap();
        session.execute("file.autosave", &json!({"dir": dir, "session": id})).unwrap();
        assert_eq!(read_meta(&dir, &id).original.as_deref(), Some(original.as_path()));

        session.execute("file.save_as", &json!({"path": renamed})).unwrap();
        assert!(!session.is_dirty());
        let renamed_bytes = std::fs::read(&renamed).unwrap();
        let (job_tx, job_rx) = std::sync::mpsc::channel();
        let job_tx = Arc::new(job_tx);
        let (done_tx, done) = std::sync::mpsc::channel();
        let mut saver = Autosaver { lock: Some(lock), tx: Some(Arc::clone(&job_tx)), done, thread: None, next_tag: 0 };
        saver.clear();

        session.execute("doc.set_stage", &json!({"width": session.doc.stage.width + 1})).unwrap();
        assert!(session.is_dirty());
        // Writes go through a random temp file and rename it over the target, so a directory at
        // the target is what makes the description write fail. The earlier description cannot
        // survive beside that directory, so it is removed to make room.
        let blocked = file(&dir, &id, "json");
        let expected_io = block_description.then(|| {
            std::fs::remove_file(&blocked).unwrap();
            std::fs::create_dir(&blocked).unwrap();
            let probe = dir.join("probe.part");
            File::create(&probe).unwrap();
            let error = std::fs::rename(&probe, &blocked).unwrap_err();
            std::fs::remove_file(&probe).unwrap();
            error
        });

        // Model a busy writer: the real worker sees both jobs queued before reading either.
        let (checkpoint_tx, checkpoint_rx) = std::sync::mpsc::channel();
        let checkpoint_tx = Arc::new(checkpoint_tx);
        let mut checkpoint = saver.checkpoint(&session.doc, session.path.as_deref()).unwrap();
        checkpoint.tx = Arc::downgrade(&checkpoint_tx);
        let (worker_dir, worker_id) = (dir.clone(), id.clone());
        saver.thread = Some(std::thread::spawn(move || {
            job_tx.send(checkpoint_rx.recv().unwrap()).unwrap();
            drop(job_tx);
            worker(&worker_dir, &worker_id, &job_rx, &done_tx);
        }));
        let (result, available) = checkpoint.flush_for_restart();
        if let Some(expected) = expected_io {
            let EngineError::Io(actual) = result.unwrap_err() else { panic!("expected the metadata write's I/O error") };
            assert_eq!(actual.kind(), expected.kind());
            assert_eq!(actual.raw_os_error(), expected.raw_os_error());
            assert!(file(&dir, &id, "json").is_dir(), "the blocker still stands; no stale description was written");
        } else {
            result.unwrap();
        }
        assert!(available);
        assert!(scan(&dir, None).is_empty(), "the original session still owns the copy");
        drop(saver);

        let entries = scan(&dir, None);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].session, id);
        assert_eq!(load(&dir, &id).unwrap().0, session.doc);
        let mut restored = Session::new(Document::default());
        restored.execute("file.recover", &json!({"dir": dir, "session": id})).unwrap();
        assert_eq!(restored.doc, session.doc);
        assert!(restored.is_dirty());
        assert_eq!(std::fs::read(&original).unwrap(), original_bytes);
        assert_eq!(std::fs::read(&renamed).unwrap(), renamed_bytes);
        std::fs::remove_dir_all(&root).unwrap();
        (restored.path, renamed)
    }

    #[test]
    fn save_as_checkpoint_restores_the_new_save_target_when_description_is_written() {
        let (target, renamed) = restore_save_as_checkpoint(false);
        assert_eq!(target.as_deref(), Some(renamed.as_path()));
    }

    #[test]
    fn save_as_checkpoint_does_not_restore_a_stale_save_target_when_description_fails() {
        let (target, _) = restore_save_as_checkpoint(true);
        assert_eq!(target.as_deref().and_then(Path::file_name), None, "Restore should ask where to save");
    }

    #[test]
    fn identical_artwork_does_not_make_a_stale_save_target_valid() {
        let dir = tmp("same-artwork-different-path");
        let id = "same-artwork";
        let doc = sample::demo();
        let mut meta = RecoveryMeta::describe(id, &doc, Some(Path::new("A.anicraft")));
        write(&dir, id, &doc, &meta).unwrap();
        let sidecar = file(&dir, id, "json");
        let old_description = std::fs::read(&sidecar).unwrap();

        meta.original = Some(PathBuf::from("B.anicraft"));
        meta.name = display_name(meta.original.as_deref());
        write(&dir, id, &doc, &meta).unwrap();
        std::fs::write(sidecar, old_description).unwrap();
        let (restored, description) = load(&dir, id).unwrap();
        assert_eq!(restored, doc);
        assert!(description.original.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn legacy_recovery_copy_restores_without_a_save_target() {
        let dir = tmp("legacy-description");
        let id = "legacy";
        std::fs::create_dir_all(&dir).unwrap();
        let doc = sample::demo();
        format::save(&doc, &document_path(&dir, id)).unwrap();
        let description = RecoveryMeta::describe(id, &doc, Some(Path::new("legacy-original.anicraft")));
        std::fs::write(file(&dir, id, "json"), serde_json::to_string(&description).unwrap()).unwrap();

        assert_eq!(scan(&dir, None).len(), 1, "the legacy description still marks a recovery copy");
        let mut restored = Session::default();
        restored.execute("file.recover", &json!({"dir": dir, "session": id})).unwrap();
        assert_eq!(restored.doc, doc);
        assert!(restored.path.is_none());
        assert!(restored.is_dirty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ids_cannot_escape_the_folder() {
        for bad in ["", "..", "../x", "a/b", "a\\b", "C:", "x.y", "é", &"a".repeat(65)] {
            assert!(!valid_id(bad), "{bad}");
        }
        assert!(valid_id("19a0b3c-1234-2"));
        let dir = tmp("ids");
        assert!(write(&dir, "../evil", &Document::default(), &RecoveryMeta::default()).is_err());
        assert!(load(&dir, "..\\evil").is_err());
        assert!(discard(&dir, "a/b").is_err());
    }

    #[test]
    fn write_is_atomic_and_round_trips() {
        let dir = tmp("write");
        let doc = sample::demo();
        let meta = RecoveryMeta::describe("s1", &doc, Some(Path::new("/work/walk.anicraft")));
        let st = write(&dir, "s1", &doc, &meta).unwrap();
        assert!(st.bytes > 0);
        // No temp files survive a write.
        let names: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(names.iter().all(|n| !n.ends_with(".tmp")), "{names:?}");
        let (back, m) = load(&dir, "s1").unwrap();
        assert_eq!(back, doc);
        assert_eq!(m.name, "walk.anicraft");
        assert_eq!(m.original.as_deref(), Some(Path::new("/work/walk.anicraft")));
        // A crash mid-write (a temp file left half-written) keeps the previous copy intact.
        std::fs::write(dir.join("s1.anicraft.tmp"), b"{\"format\":\"anica").unwrap();
        assert_eq!(load(&dir, "s1").unwrap().0, doc);
        assert_eq!(scan(&dir, None).len(), 1, "temp files are not entries");
        // The next write replaces both.
        let mut d2 = doc.clone();
        d2.stage.width = 77;
        write(&dir, "s1", &d2, &meta).unwrap();
        assert_eq!(load(&dir, "s1").unwrap().0.stage.width, 77);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_atomic_ignores_a_planted_temp_file() {
        let dir = tmp("planted");
        std::fs::create_dir_all(&dir).unwrap();
        let victim = dir.join("victim.txt");
        std::fs::write(&victim, b"precious").unwrap();
        let planted = dir.join("s1.anicraft.tmp");
        std::fs::write(&planted, b"planted").unwrap();
        write_atomic(&dir.join("s1.anicraft"), b"new").unwrap();
        assert_eq!(std::fs::read(dir.join("s1.anicraft")).unwrap(), b"new");
        assert_eq!(std::fs::read(&planted).unwrap(), b"planted");
        assert_eq!(std::fs::read(&victim).unwrap(), b"precious");
        // Clearing the session removes its leftover temp files: the legacy `<id>.<ext>.tmp` and
        // the current `<id>.<ext>.<16 lowercase hex>.tmp`. Other files sharing the prefix stay.
        let removed = [dir.join("s1.anicraft.0123456789abcdef.tmp"), dir.join("s1.json.0123456789abcdef.tmp"), dir.join("s1.json.tmp")];
        let kept = [
            dir.join("s1.notes.tmp"),
            // Uppercase hex is not the writer's name; a different value, so this is a
            // different file even where the filesystem folds case (Windows).
            dir.join("s1.anicraft.ABCDEF0123456789.tmp"),
            dir.join("s1.anicraft.0123456789abcdef0.tmp"),
            dir.join("s1.anicraft.0123456789abcde.tmp"),
            dir.join("s1.anicraft.0123.tmp"),
            dir.join("s1.anicraft.0123456789abcdef.tmp.bak"),
            dir.join("s1.json.bak.tmp"),
            dir.join("s10.anicraft.tmp"),
            dir.join("s10.json.0123456789abcdef.tmp"),
            dir.join("s2.anicraft.0123456789abcdef.tmp"),
        ];
        for p in removed.iter().chain(&kept) {
            std::fs::write(p, b"half").unwrap();
        }
        clear(&dir, "s1").unwrap();
        assert!(removed.iter().all(|p| !p.exists()), "{removed:?}");
        assert!(kept.iter().all(|p| p.exists()), "{kept:?}");
        assert!(!planted.exists() && victim.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_removes_legacy_temp_names_directly_and_counts_them() {
        let dir = tmp("legacy");
        std::fs::create_dir_all(&dir).unwrap();
        // Only the two legacy names exist: no randomized files for listing to find.
        std::fs::write(dir.join("s1.anicraft.tmp"), b"half").unwrap();
        std::fs::write(dir.join("s1.json.tmp"), b"half").unwrap();
        assert_eq!(clear(&dir, "s1").unwrap(), 2);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        // A clear with nothing to remove removes nothing, and is not an error.
        assert_eq!(clear(&dir, "s1").unwrap(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn never_writes_over_the_users_file() {
        let dir = tmp("own");
        std::fs::create_dir_all(&dir).unwrap();
        // A user who saved their document inside the recovery folder under a session-like name.
        let theirs = dir.join("mine.anicraft");
        std::fs::write(&theirs, b"precious").unwrap();
        let meta = RecoveryMeta::describe("mine", &Document::default(), Some(&theirs));
        assert!(write(&dir, "mine", &Document::default(), &meta).is_err());
        assert_eq!(std::fs::read(&theirs).unwrap(), b"precious");
        // Even when the copy doesn't claim to be it: a file that isn't an autosave stays.
        let meta = RecoveryMeta::describe("mine", &Document::default(), None);
        assert!(write(&dir, "mine", &Document::default(), &meta).is_err());
        assert_eq!(std::fs::read(&theirs).unwrap(), b"precious");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn live_sessions_are_not_offered_and_crashed_ones_are() {
        let dir = tmp("live");
        let lock = SessionLock::acquire(&dir).unwrap();
        let id = lock.id().to_string();
        write(&dir, &id, &sample::demo(), &RecoveryMeta::describe(&id, &sample::demo(), None)).unwrap();
        assert!(is_live(&dir, &id));
        assert!(scan(&dir, None).is_empty(), "a running session's copy is not offered");
        assert!(load(&dir, &id).is_err() && discard(&dir, &id).is_err());
        // The process "crashes": the OS drops the lock but the files stay.
        drop(lock);
        let found = scan(&dir, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].session, id);
        assert_eq!(found[0].meta.name, "Untitled");
        assert_eq!(scan(&dir, Some(&id)).len(), 0, "a session never offers its own copy");
        assert!(discard(&dir, &id).unwrap() >= 2);
        assert!(scan(&dir, None).is_empty());
        assert!(!file(&dir, &id, "lock").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn explicit_release_keeps_a_copy_whose_first_description_failed() {
        let dir = tmp("release-without-description");
        let lock = SessionLock::acquire(&dir).unwrap();
        let id = lock.id().to_owned();
        let original = dir.join("user-drawing.anicraft");
        let saved = Document::default();
        format::save(&saved, &original).unwrap();
        let edited = sample::demo();
        let blocked = file(&dir, &id, "json");
        std::fs::create_dir(&blocked).unwrap();
        assert!(write(&dir, &id, &edited, &RecoveryMeta::describe(&id, &edited, Some(&original))).is_err());
        assert!(!file(&dir, &id, "json").is_file(), "no description was written");
        assert_eq!(format::load(&document_path(&dir, &id)).unwrap(), edited);
        assert!(is_live(&dir, &id));
        assert!(scan(&dir, None).is_empty());
        assert!(find(&dir, &id).is_err() && load(&dir, &id).is_err() && discard(&dir, &id).is_err());

        lock.release();
        assert!(!is_live(&dir, &id));
        prune(&dir);
        let found = scan(&dir, None);
        assert_eq!(found.len(), 1, "offer the ended session's copy and ignore the unrelated document");
        assert_eq!(found[0], find(&dir, &id).unwrap());
        let (restored, meta) = load(&dir, &id).unwrap();
        assert_eq!(restored, edited);
        assert!(meta.original.is_none(), "a missing description cannot associate a save target");
        let mut session = Session::default();
        session.execute("file.recover", &json!({"dir": dir, "session": id})).unwrap();
        assert!(session.path.is_none() && session.is_dirty());
        assert_eq!(session.doc, edited);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_SHARE_READ allows inspection while preventing removal.
            let _reader = OpenOptions::new().read(true).share_mode(1).open(document_path(&dir, &id)).unwrap();
            assert!(discard(&dir, &id).is_err());
            assert_eq!(find(&dir, &id).unwrap(), found[0], "a failed discard leaves the copy discoverable");
        }
        std::fs::remove_dir(&blocked).unwrap();
        assert_eq!(discard(&dir, &id).unwrap(), 1);
        assert!(!file(&dir, &id, "lock").exists());
        assert!(scan(&dir, None).is_empty());
        assert!(discard(&dir, "user-drawing").is_err());
        assert_eq!(format::load(&original).unwrap(), saved);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn failed_checkpoint_update_preserves_the_earlier_copy_until_retry() {
        let dir = tmp("failed-update");
        let saver = Autosaver::start(SessionLock::acquire(&dir).unwrap()).unwrap();
        let id = saver.id().to_owned();
        let earlier = sample::demo();
        let mut latest = earlier.clone();
        latest.stage.width += 1;
        let (first, available) = saver.checkpoint(&earlier, None).unwrap().flush_for_restart();
        assert!(first.is_ok() && available);

        // The document write fails after its temp file is written, before the rename.
        *FAIL_NEXT_WRITE_TO.lock().unwrap() = Some(document_path(&dir, &id));
        let (update, available) = saver.checkpoint(&latest, None).unwrap().flush_for_restart();
        assert!(update.is_err() && available);
        assert_eq!(format::load(&document_path(&dir, &id)).unwrap(), earlier);
        assert!(file(&dir, &id, "json").is_file());

        let original = dir.join("saved.anicraft");
        format::save(&earlier, &original).unwrap();
        let outcomes = saver.finish(Some((latest.clone(), Some(original.clone()))));
        assert!(outcomes.iter().any(|outcome| matches!(outcome, Outcome::Written { .. })));
        assert!(!is_live(&dir, &id));
        let (copy, meta) = load(&dir, &id).unwrap();
        assert_eq!(copy, latest);
        assert_eq!(meta.original.as_deref(), Some(original.as_path()));
        assert_eq!(format::load(&original).unwrap(), earlier);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn two_sessions_get_different_ids() {
        let dir = tmp("two");
        let a = SessionLock::acquire(&dir).unwrap();
        let b = SessionLock::acquire(&dir).unwrap();
        assert_ne!(a.id(), b.id());
        a.release();
        b.release();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "a clean release leaves nothing");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn garbage_in_the_folder_is_ignored_or_reported() {
        let dir = tmp("garbage");
        std::fs::create_dir_all(dir.join("folder.anicraft")).unwrap();
        std::fs::write(dir.join("bad id.anicraft"), b"x").unwrap();
        std::fs::write(dir.join("broken.anicraft"), b"not json").unwrap();
        std::fs::write(dir.join("broken.json"), b"{{{").unwrap();
        // A user's own document saved into the folder is not a recovery copy, and is never
        // discarded as one.
        std::fs::write(dir.join("mine.anicraft"), b"precious").unwrap();
        assert!(discard(&dir, "mine").is_err());
        assert_eq!(std::fs::read(dir.join("mine.anicraft")).unwrap(), b"precious");
        let found = scan(&dir, None);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].meta.name, "Untitled");
        assert!(load(&dir, "broken").is_err(), "a corrupt copy is an error, not a panic");
        assert!(scan(Path::new("/no/such/folder/anicraft"), None).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn autosaver_writes_in_the_background_and_cleans_up_on_a_clean_exit() {
        let dir = tmp("saver");
        let mut a = Autosaver::start(SessionLock::acquire(&dir).unwrap()).unwrap();
        let id = a.id().to_string();
        let doc = sample::demo();
        for _ in 0..5 {
            a.write(doc.clone(), None);
        }
        let mut written = false;
        for _ in 0..500 {
            if a.poll().iter().any(|o| matches!(o, Outcome::Written { .. })) {
                written = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(written);
        assert!(document_path(&dir, &id).exists());
        a.finish(None);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "clean exit removes the copy and the lock");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unclean_finish_keeps_the_work_for_next_time() {
        let dir = tmp("unclean");
        let a = Autosaver::start(SessionLock::acquire(&dir).unwrap()).unwrap();
        let mut doc = sample::demo();
        doc.stage.width = 640;
        let out = a.finish(Some((doc.clone(), Some(PathBuf::from("/w/a.anicraft")))));
        assert!(out.iter().any(|o| matches!(o, Outcome::Written { .. })), "{out:?}");
        // A child forked while the lock file was open keeps the flock until it execs, so in a
        // full parallel run this session can still look alive right after finish and scan
        // skips it. Give any straggler a bounded moment before calling the copy missing.
        let mut found = scan(&dir, None);
        for _ in 0..3000 {
            if found.len() == 1 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            found = scan(&dir, None);
        }
        assert_eq!(found.len(), 1, "scan never saw the finished session's copy");
        assert_eq!(found[0].meta.name, "a.anicraft");
        assert_eq!(load(&dir, &found[0].session).unwrap().0.stage.width, 640);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_then_clear_leaves_no_copy() {
        let dir = tmp("clear");
        let mut a = Autosaver::start(SessionLock::acquire(&dir).unwrap()).unwrap();
        let id = a.id().to_string();
        a.write(sample::demo(), None);
        a.clear();
        // In order: the clear never races ahead of the write. Under a full parallel run the
        // worker can need much longer than 5 s, so wait until it reports Cleared and say so if
        // it never does, instead of failing on the file check below.
        let mut cleared = false;
        for _ in 0..3000 {
            if a.poll().iter().any(|o| matches!(o, Outcome::Cleared { .. })) {
                cleared = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        cleared = cleared || a.poll().iter().any(|o| matches!(o, Outcome::Cleared { .. }));
        assert!(cleared, "the autosave thread did not report Cleared within 30 s");
        assert!(!document_path(&dir, &id).exists());
        drop(a); // dropped without finish (a crash): the lock goes with the process
        assert!(scan(&dir, None).is_empty());
        assert_eq!(prune(&dir), 1, "the stale lock is tidied away");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

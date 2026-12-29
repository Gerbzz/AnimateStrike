//! AniCraft's [`craft_nightly::AppProfileSpec`] configuration for nightly profile isolation.
//!
//! Nightly keeps every piece of user state in one private folder: `prefs.json`, `Recovery`,
//! `Logs`, `plugins`, `Templates`, `Commands`, `themes`, `Thumbnails`, the user guide's cache, and
//! the Nightly session record (`src/platform.rs`, `src/nightly_session.rs`). The filesystem and
//! environment security fence itself lives in [`craft_nightly`].

use std::ffi::OsString;
use std::path::PathBuf;

/// Directory names used by the stable AniCraft build under OS config/data/cache directories.
pub const STABLE_DIR_NAMES: &[&str] = &["anicraft", "AniCraft"];

/// Environment variables that would redirect one of AniCraft's profile folders outside the
/// isolated nightly profile root.
pub const FORBIDDEN_ENV_VARS: &[&str] =
    &["ANICRAFT_RECOVERY_DIR", "ANICRAFT_TEMPLATES_DIR", "ANICRAFT_COMMANDS_DIR", "ANICRAFT_THEMES_DIR", "ANICRAFT_LOG_DIR", "ANICRAFT_PLUGINS"];

/// Filenames next to the executable that indicate portable mode (unsupported in nightly builds).
pub const PORTABLE_MARKERS: &[&str] = &[crate::platform::PORTABLE_MARKER];

/// Top-level entries inside the nightly profile root that, if present, must be directories.
// i18n-exempt: these are fixed on-disk profile directory names.
pub const FOLDER_ONLY_ENTRIES: &[&str] = &["Recovery", "Logs", "plugins", "Templates", "Commands", "themes", "Thumbnails"];

/// Builds AniCraft's [`craft_nightly::AppProfileSpec`].
pub fn app_profile_spec() -> craft_nightly::AppProfileSpec {
    craft_nightly::AppProfileSpec {
        app_id: "anicraft",
        display_name: "AniCraft",
        stable_dir_names: STABLE_DIR_NAMES,
        stable_package_id: crate::platform::APP_ID,
        nightly_package_id: crate::platform::APP_ID_NIGHTLY_PACKAGE,
        profile_root_env: Some(crate::launch_profile::ROOT_ENV),
        forbidden_env_vars: FORBIDDEN_ENV_VARS,
        portable_markers: PORTABLE_MARKERS,
        folder_only_entries: FOLDER_ONLY_ENTRIES,
        extra_forbidden_roots: extra_forbidden_roots(|key| std::env::var_os(key)),
    }
}

#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
fn non_empty_abs(env: &impl Fn(&str) -> Option<OsString>, key: &str) -> Option<PathBuf> {
    let value = env(key)?;
    if value.is_empty() {
        return None;
    }
    let path = PathBuf::from(value);
    if path.is_absolute() { Some(path) } else { None }
}

/// Platform-specific install directories and stable package state paths beyond the standard OS
/// config/data/cache bases that `craft_nightly` fences automatically.
fn extra_forbidden_roots(env: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let mut roots = Vec::new();
        // The MSI's default folder (packaging/windows/anicraft.wxs): ProgramFiles64\ArtCraft\
        // AniCraft, which a per-user install makes %LOCALAPPDATA%\Programs\ArtCraft\AniCraft.
        if let Some(local) = non_empty_abs(&env, "LOCALAPPDATA") {
            roots.push(local.join("Programs").join("ArtCraft").join("AniCraft")); // i18n-exempt: a path component
        }
        // i18n-exempt: these are Windows environment variable names.
        for key in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(base) = non_empty_abs(&env, key) {
                roots.push(base.join("ArtCraft").join("AniCraft")); // i18n-exempt: a path component
            }
        }
        roots
    }

    #[cfg(target_os = "linux")]
    {
        let mut roots = vec![PathBuf::from("/usr/bin/anicraft"), PathBuf::from("/usr/local/bin/anicraft"), PathBuf::from("/opt/anicraft")];
        if let Some(home) = non_empty_abs(&env, "HOME") {
            roots.push(home.join(".var/app/ai.storyteller.anicraft"));
        }
        roots
    }

    #[cfg(target_os = "macos")]
    {
        let mut roots = vec![PathBuf::from("/Applications").join("AniCraft.app")];
        if let Some(home) = non_empty_abs(&env, "HOME") {
            let library = home.join("Library"); // i18n-exempt: a path component
            roots.push(library.join("Preferences").join("ai.storyteller.anicraft.plist")); // i18n-exempt: a path component
            roots.push(library.join("Saved Application State").join("ai.storyteller.anicraft.savedState")); // i18n-exempt: a path component
            roots.push(home.join("Applications").join("AniCraft.app")); // i18n-exempt: a path component
        }
        roots
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        let _ = env;
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let base = std::fs::canonicalize(std::env::temp_dir()).unwrap_or_else(|_| std::env::temp_dir());
            let path = loop {
                let candidate = base.join(format!("anicraft-profile-spec-{label}-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
                match std::fs::create_dir(&candidate) {
                    Ok(()) => break std::fs::canonicalize(candidate).unwrap(),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("cannot create temp dir: {error}"),
                }
            };
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn app_profile_spec_matches_anicraft_contract() {
        let spec = app_profile_spec();
        assert_eq!(spec.app_id, "anicraft");
        assert_eq!(spec.display_name, "AniCraft");
        assert_eq!(spec.stable_dir_names, STABLE_DIR_NAMES);
        assert_eq!(spec.stable_package_id, crate::platform::APP_ID);
        assert_eq!(spec.nightly_package_id, crate::platform::APP_ID_NIGHTLY_PACKAGE);
        assert_eq!(spec.profile_root_env, Some("ANICRAFT_PROFILE_ROOT"));
        assert_eq!(spec.forbidden_env_vars, FORBIDDEN_ENV_VARS);
        assert_eq!(spec.portable_markers, &[crate::platform::PORTABLE_MARKER]);
        assert_eq!(spec.folder_only_entries, FOLDER_ONLY_ENTRIES);
    }

    #[test]
    fn validate_and_prepare_root_creates_clean_profile_and_rejects_unsafe_roots() {
        let tmp = TempDir::new("fence");
        let spec = app_profile_spec();

        let clean = tmp.path().join("nightly-profile");
        let canonical = craft_nightly::validate_and_prepare_root(&clean, &spec).unwrap();
        assert_eq!(canonical, std::fs::canonicalize(&clean).unwrap());

        assert!(matches!(
            craft_nightly::validate_and_prepare_root(Path::new("relative/profile"), &spec),
            Err(craft_nightly::ProfileError::RelativeProfileRoot(_))
        ));
        // Use a non-verbatim absolute path: on Windows `fs::canonicalize` returns a `\\?\`
        // verbatim prefix where `Path::components()` does not parse `..` as `ParentDir`.
        let traversal = std::env::temp_dir().join("sub").join("..").join("escape");
        assert!(matches!(
            craft_nightly::validate_and_prepare_root(&traversal, &spec),
            Err(craft_nightly::ProfileError::ParentTraversalInProfileRoot(_))
        ));

        let file_root = tmp.path().join("not-a-dir");
        std::fs::write(&file_root, b"file").unwrap();
        assert!(matches!(craft_nightly::validate_and_prepare_root(&file_root, &spec), Err(craft_nightly::ProfileError::NotADirectory(_))));

        for entry in FOLDER_ONLY_ENTRIES {
            let profile = tmp.path().join(format!("bad-entry-{entry}"));
            std::fs::create_dir_all(&profile).unwrap();
            std::fs::write(profile.join(entry), b"not a directory").unwrap();
            assert!(
                matches!(craft_nightly::validate_and_prepare_root(&profile, &spec), Err(craft_nightly::ProfileError::ExpectedDirectoryEntry(_))),
                "expected directory check for {entry}"
            );
        }

        let forbidden = tmp.path().join("forbidden-install");
        std::fs::create_dir_all(&forbidden).unwrap();
        let mut custom_spec = spec;
        custom_spec.extra_forbidden_roots.push(forbidden.clone());
        assert!(matches!(
            craft_nightly::validate_and_prepare_root(&forbidden.join("nested"), &custom_spec),
            Err(craft_nightly::ProfileError::ForbiddenRootOverlap { .. })
        ));
    }

    #[test]
    fn nightly_profile_reopens_with_preferences_and_an_unclean_session() {
        let tmp = TempDir::new("saved-state");
        let spec = app_profile_spec();
        let profile = tmp.path().join("nightly-profile");
        let root = craft_nightly::validate_and_prepare_root(&profile, &spec).unwrap();
        let preferences = br#"{"recent_files":[]}"#;
        std::fs::write(root.join("prefs.json"), preferences).unwrap();
        std::fs::create_dir(root.join("Recovery")).unwrap();
        let first = crate::nightly_session::Session::begin(Some(&root), "nightly-first", None).unwrap().unwrap();
        assert!(!first.previous_unclean());
        drop(first);

        let reopened = craft_nightly::validate_and_prepare_root(&profile, &spec).unwrap();
        assert_eq!(reopened, root);
        assert_eq!(std::fs::read(reopened.join("prefs.json")).unwrap(), preferences);
        assert!(reopened.join("Recovery").is_dir());
        // Another test in this binary can fork a child while `first` still holds the lease; the
        // flock then stays with the inherited descriptor until that child execs. Wait briefly for
        // the lease instead of assuming `drop(first)` has already released it.
        let mut second = None;
        for _ in 0..500 {
            second = crate::nightly_session::Session::begin(Some(&reopened), "nightly-second", None).unwrap();
            if second.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let second = second.expect("the lease is free once no session owns it");
        assert!(second.previous_unclean());
        second.complete().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn validate_and_prepare_root_rejects_symlinks_inside_profile() {
        let tmp = TempDir::new("symlink");
        let spec = app_profile_spec();
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();

        let profile = tmp.path().join("nightly-symlink");
        std::fs::create_dir_all(&profile).unwrap();
        std::os::unix::fs::symlink(&outside, profile.join("Recovery")).unwrap();

        assert!(matches!(craft_nightly::validate_and_prepare_root(&profile, &spec), Err(craft_nightly::ProfileError::SymlinkEntry(_))));
    }
}

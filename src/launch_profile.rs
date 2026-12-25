//! Nightly-v1 bootstrap backed by [`craft_nightly`]. Selected before logging, updates, fonts or
//! saved state. Stable launches retain their original arguments and directory policy.

use std::ffi::OsString;

use craft_nightly::{BuildFlavor, Launch, Profile, ProfileError, StartupOptions};

/// Environment variable allowing a distribution wrapper to specify the nightly profile root when
/// it cannot prepend `--launch-profile` / `--profile-root` arguments. Read only by nightly builds
/// and cannot be combined with the Launcher CLI flags.
pub const ROOT_ENV: &str = "ANICRAFT_PROFILE_ROOT";

static STABLE: Profile = Profile::Stable;

pub fn current() -> &'static Profile {
    craft_nightly::current().unwrap_or(&STABLE)
}

/// Parses startup CLI arguments and environment overrides for `flavor` using AniCraft's profile
/// specification. Direct nightly launches self-isolate into `craft_nightly::canonical_profile_root("anicraft")`.
#[cfg(test)]
pub fn parse_startup(flavor: BuildFlavor, args: impl IntoIterator<Item = OsString>) -> Result<Launch, ProfileError> {
    let spec = crate::profile_root::app_profile_spec();
    craft_nightly::parse_startup(flavor, &spec, args, &StartupOptions::default())
}

/// Parses startup arguments for `flavor`, validates and prepares the isolated nightly profile root
/// when running as [`BuildFlavor::NightlyV1`], and installs the resolved [`Profile`] into the
/// process-wide `OnceLock`. Version-only queries perform no filesystem preparation and do not
/// install a profile.
pub fn prepare_launch(flavor: BuildFlavor, args: impl IntoIterator<Item = OsString>) -> Result<Launch, ProfileError> {
    let spec = crate::profile_root::app_profile_spec();
    craft_nightly::prepare_launch(flavor, &spec, args, &StartupOptions::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    fn absolute() -> &'static str {
        if cfg!(windows) { r"C:\NightlyData\profiles\anicraft" } else { "/nightly-data/profiles/anicraft" }
    }

    fn nightly(user_args: &[&str]) -> Vec<OsString> {
        craft_nightly::launch_arguments(Path::new(absolute()), &args(user_args))
    }

    #[test]
    fn stable_arguments_and_directory_policy_are_unchanged() {
        for argv in [args(&[]), args(&["walk.anicraft"]), args(&["--", "--launch-profile", "shot.png"])] {
            let launch = parse_startup(BuildFlavor::Stable, argv.clone()).unwrap();
            assert_eq!(launch.profile, Profile::Stable);
            assert_eq!(launch.passthrough_args, argv);
            assert!(launch.leading_flags.is_empty());
        }
    }

    #[test]
    fn direct_nightly_launch_self_isolates_and_preserves_user_arguments() {
        let expected_root = craft_nightly::canonical_profile_root("anicraft").unwrap();
        let launch = parse_startup(BuildFlavor::NightlyV1, args(&["--theme", "dark", "walk.anicraft"])).unwrap();
        assert_eq!(launch.profile, Profile::NightlyV1(expected_root));
        assert_eq!(launch.passthrough_args, args(&["--theme", "dark", "walk.anicraft"]));
        assert!(!launch.is_version_query());
    }

    #[test]
    fn exact_version_and_root_are_parsed_without_reinterpreting_file_names() {
        let argv = nightly(&["--profile-root", "scene with spaces.anicraft"]);
        let launch = parse_startup(BuildFlavor::NightlyV1, argv).unwrap();
        assert_eq!(launch.profile, Profile::NightlyV1(PathBuf::from(absolute())));
        assert_eq!(launch.passthrough_args, args(&["--profile-root", "scene with spaces.anicraft"]));
    }

    #[test]
    fn missing_duplicate_unknown_and_misplaced_profile_arguments_are_refused() {
        let contract = craft_nightly::NIGHTLY_V1_CONTRACT;
        for argv in [
            args(&["--launch-profile", contract]),
            args(&["--profile-root", absolute()]),
            args(&["--launch-profile", "future-v2", "--profile-root", absolute(), "--"]),
            args(&["--launch-profile", contract, "--launch-profile", contract, "--profile-root", absolute(), "--"]),
            args(&["--launch-profile", contract, "--profile-root", absolute(), "--profile-root", absolute(), "--"]),
            args(&["--launch-profile", contract, "--profile-root", "", "--"]),
            args(&["walk.anicraft", "--profile-root", absolute()]),
            args(&["--launch-profile", contract, "--profile-root", absolute(), "file.anicraft", "--profile-root", absolute()]),
        ] {
            assert!(parse_startup(BuildFlavor::NightlyV1, argv.clone()).is_err(), "{argv:?}");
        }
        assert!(matches!(parse_startup(BuildFlavor::Stable, nightly(&[])), Err(ProfileError::NightlyFlagsInStableBuild)));
    }

    #[test]
    fn launcher_and_plain_version_queries_are_recognized() {
        let contract = craft_nightly::NIGHTLY_V1_CONTRACT;
        for flag in ["--version", "-V"] {
            assert!(parse_startup(BuildFlavor::NightlyV1, args(&[flag])).unwrap().is_version_query());
            assert!(parse_startup(BuildFlavor::Stable, args(&[flag])).unwrap().is_version_query());
            assert!(parse_startup(BuildFlavor::NightlyV1, nightly(&[flag])).unwrap().is_version_query());
            assert!(
                parse_startup(BuildFlavor::NightlyV1, args(&["--launch-profile", contract, "--profile-root", absolute(), flag]))
                    .unwrap()
                    .is_version_query()
            );
            assert!(
                parse_startup(BuildFlavor::NightlyV1, args(&["--profile-root", absolute(), "--launch-profile", contract, flag]))
                    .unwrap()
                    .is_version_query()
            );
        }
        for argv in [args(&["--", "--version"]), nightly(&["--screenshot", "--version"]), nightly(&["--version", "--version"]), nightly(&["--help"])]
        {
            assert!(!parse_startup(BuildFlavor::NightlyV1, argv.clone()).unwrap().is_version_query(), "{argv:?}");
        }
    }
}

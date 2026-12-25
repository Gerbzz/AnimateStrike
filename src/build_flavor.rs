//! Build-time channel is distinct from a launch selector. A runtime environment cannot promote a
//! stable build.

pub use craft_nightly::BuildFlavor;

pub const COMPILED: BuildFlavor = if cfg!(anicraft_nightly_v1) { BuildFlavor::NightlyV1 } else { BuildFlavor::Stable };

/// Whether a refusal should be shown in a native dialog: only a nightly desktop launch has no
/// console to print it on.
pub fn needs_native_error(flavor: BuildFlavor, desktop_session: bool) -> bool {
    desktop_session && flavor == BuildFlavor::NightlyV1
}

/// The line `--version` prints; the Nightly build answers in the Launcher's own form.
pub fn version(flavor: BuildFlavor, stable: &str) -> String {
    match flavor {
        BuildFlavor::Stable => stable.to_owned(),
        BuildFlavor::NightlyV1 => format!("{stable} (nightly-v1)"), // i18n-exempt: a version suffix, not prose
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launch_profile;
    use craft_nightly::Profile;
    use std::ffi::OsString;
    use std::path::Path;

    #[test]
    fn only_a_nightly_desktop_refusal_requests_a_native_dialog() {
        assert!(needs_native_error(BuildFlavor::NightlyV1, true));
        assert!(!needs_native_error(BuildFlavor::NightlyV1, false));
        assert!(!needs_native_error(BuildFlavor::Stable, true));
        assert!(!needs_native_error(BuildFlavor::Stable, false));
    }

    #[test]
    fn direct_nightly_launch_self_isolates_into_canonical_profile_root() {
        let expected_root = craft_nightly::canonical_profile_root("anicraft").unwrap();
        let launch = launch_profile::parse_startup(BuildFlavor::NightlyV1, [OsString::from("walk.anicraft")]).unwrap();
        assert_eq!(launch.profile, Profile::NightlyV1(expected_root));
        assert!(launch.profile.is_nightly());
        assert_eq!(launch.passthrough_args, vec![OsString::from("walk.anicraft")]);
    }

    #[test]
    fn stable_and_nightly_flavors_enforce_channel_boundaries() {
        let stable = launch_profile::parse_startup(BuildFlavor::Stable, [OsString::from("walk.anicraft")]).unwrap();
        assert_eq!(stable.profile, Profile::Stable);
        assert!(!stable.profile.is_nightly());

        let root = if cfg!(windows) { Path::new(r"C:\NightlyData\profiles\anicraft") } else { Path::new("/nightly-data/profiles/anicraft") };
        let launcher_args = craft_nightly::launch_arguments(root, &[]);
        assert!(matches!(
            launch_profile::parse_startup(BuildFlavor::Stable, launcher_args.clone()),
            Err(craft_nightly::ProfileError::NightlyFlagsInStableBuild)
        ));

        let nightly = launch_profile::parse_startup(BuildFlavor::NightlyV1, launcher_args).unwrap();
        assert_eq!(nightly.profile, Profile::NightlyV1(root.to_path_buf()));
    }

    #[test]
    fn nightly_version_query_is_unambiguous_and_never_reinterprets_file_arguments() {
        assert_eq!(version(BuildFlavor::Stable, "0.3.0"), "0.3.0");
        assert_eq!(version(BuildFlavor::NightlyV1, "0.3.0"), "0.3.0 (nightly-v1)");
        assert!(launch_profile::parse_startup(BuildFlavor::NightlyV1, [OsString::from("--version")]).unwrap().is_version_query());
        assert!(launch_profile::parse_startup(BuildFlavor::NightlyV1, [OsString::from("-V")]).unwrap().is_version_query());
        assert!(
            !launch_profile::parse_startup(BuildFlavor::NightlyV1, [OsString::from("--"), OsString::from("--version")]).unwrap().is_version_query()
        );
        assert!(!launch_profile::parse_startup(BuildFlavor::NightlyV1, std::iter::empty()).unwrap().is_version_query());
    }
}

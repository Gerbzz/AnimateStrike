//! The installers in `packaging/` agree with the app (ADR 0026): one app id everywhere, every
//! document type the Open dialog accepts is registered on each OS, the Windows registry
//! inventory the installer-policy check guards matches the WiX source, and every icon file the
//! packaging names exists. These run in `cargo test`, so a change on one side that forgets the
//! other fails on any OS, not only in the platform's release job.

use crate::platform::{APP_ID, filters};
use std::path::Path;

/// Extensions the Open dialog offers that the installers don't claim from the OS: most `.json`
/// files are not animations, so "Open with" would list AniCraft for every one. A Lottie `.json`
/// opens from the dialog or by dropping it; a `.lottie` archive is claimed (ADR 0146).
const OPENED_NOT_CLAIMED: &[&str] = &["json"];

fn read(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).replace("\r\n", "\n")
}

/// The value of `<key>name</key>` followed by `<string>value</string>` in a plist.
fn plist_string(plist: &str, key: &str) -> Option<String> {
    let rest = &plist[plist.find(&format!("<key>{key}</key>"))?..];
    let start = rest.find("<string>")? + "<string>".len();
    let end = rest[start..].find("</string>")?;
    Some(rest[start..start + end].to_string())
}

/// `Key=value` from a desktop entry.
fn desktop_value(entry: &str, key: &str) -> Option<String> {
    entry.lines().find_map(|l| l.strip_prefix(&format!("{key}=")).map(str::to_string))
}

fn env_pkg_id() -> String {
    read("packaging/env.sh")
        .lines()
        .find_map(|l| l.strip_prefix("export APP_ID="))
        .expect("packaging/env.sh exports APP_ID")
        .trim()
        .to_string()
}

#[test]
fn one_app_id_everywhere() {
    assert_eq!(APP_ID, crate::brand::APP_ID, "platform APP_ID must match AnimateStrike brand identity");
    let pkg_id = env_pkg_id();
    let linux = format!("packaging/linux/{pkg_id}");
    let desktop = read(&format!("{linux}.desktop"));
    assert_eq!(desktop_value(&desktop, "StartupWMClass").as_deref(), Some(pkg_id.as_str()), "the window's app id must match the desktop entry");
    assert_eq!(desktop_value(&desktop, "Icon").as_deref(), Some(pkg_id.as_str()));
    let metainfo = read(&format!("{linux}.metainfo.xml.in"));
    assert!(metainfo.contains(&format!("<id>{pkg_id}</id>")));
    assert!(metainfo.contains(&format!("<launchable type=\"desktop-id\">{pkg_id}.desktop</launchable>")));
    assert!(read(&format!("{linux}.mime.xml")).contains(&format!("<icon name=\"{pkg_id}\"/>")));
    for manifest in [format!("packaging/linux/flatpak/{pkg_id}.yml"), format!("packaging/linux/flatpak/{pkg_id}.bundle.yml")] {
        assert!(read(&manifest).lines().any(|l| l == format!("id: {pkg_id}")), "{manifest}");
    }
    assert!(read("packaging/env.sh").contains(&format!("export APP_ID={pkg_id}\n")));
    let plist = read("packaging/macos/Info.plist.in");
    assert_eq!(plist_string(&plist, "CFBundleIdentifier").as_deref(), Some(pkg_id.as_str()));
    assert!(Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/branding/AnimateStrike.png").is_file());
}

#[test]
fn every_openable_document_type_is_registered() {
    let (_, extensions) = filters("file.open");
    assert!(extensions.contains(&"anicraft"));
    let pkg_id = env_pkg_id();
    let wxs = read("packaging/windows/anicraft.wxs");
    let plist = read("packaging/macos/Info.plist.in");
    let mime = read(&format!("packaging/linux/{pkg_id}.mime.xml"));
    let desktop_types = desktop_value(&read(&format!("packaging/linux/{pkg_id}.desktop")), "MimeType").unwrap_or_default();
    for ext in extensions.iter().filter(|e| !OPENED_NOT_CLAIMED.contains(e)) {
        assert!(wxs.contains(&format!("SupportedTypes\" Name=\".{ext}\"")), "Windows: .{ext} is not in Open with");
        assert!(plist.contains(&format!("<array><string>{ext}</string></array>")), "macOS: .{ext} has no type declaration");
        let glob = format!("<glob pattern=\"*.{ext}\"");
        let at = mime.find(&glob).unwrap_or_else(|| panic!("Linux: no MIME type has *.{ext}"));
        let open = mime[..at].rfind("<mime-type type=\"").map(|i| i + "<mime-type type=\"".len()).unwrap_or(0);
        let mime_type = &mime[open..open + mime[open..].find('"').unwrap_or(0)];
        assert!(desktop_types.split(';').any(|t| t == mime_type), "Linux: the desktop entry doesn't list {mime_type} (.{ext})");
    }
    // .anicraft is AniCraft's own: the default app on each OS, never only an alternative.
    assert!(wxs.contains("<Extension Id=\"anicraft\" ContentType=\"application/x-anicraft\">"));
    assert!(plist.contains("<string>Owner</string>"));
}

#[test]
fn windows_registry_inventory_matches_the_installer() {
    let wxs = read("packaging/windows/anicraft.wxs");
    let policy: serde_json::Value = serde_json::from_str(&read("packaging/windows/install-policy.json")).unwrap();
    let mut from_wxs = Vec::new();
    for line in wxs.lines().map(str::trim).filter(|l| l.starts_with("<RegistryValue Root=\"HKMU\"")) {
        let attr = |name: &str| {
            let key = format!(" {name}=\"");
            line.find(&key).map(|i| {
                let v = &line[i + key.len()..];
                v[..v.find('"').unwrap_or(0)].replace("&quot;", "\"")
            })
        };
        from_wxs.push(vec!["-1".to_string(), attr("Key").unwrap_or_default(), attr("Name").unwrap_or_default(), attr("Value").unwrap_or_default()]);
    }
    let from_policy: Vec<Vec<String>> = policy["registry"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row.as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect())
        .collect();
    assert!(!from_wxs.is_empty());
    assert_eq!(from_wxs, from_policy, "update packaging/windows/install-policy.json with anicraft.wxs");
    assert_eq!(policy["name"], "AniCraft");
    assert!(wxs.contains(&format!("UpgradeCode=\"{}\"", policy["upgradeCode"].as_str().unwrap())));
}

#[test]
fn packaging_icons_exist() {
    let branding = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/branding");
    for f in ["AnimateStrike.ico", "AnimateStrike.png", "AnimateStrike-128.rgba"] {
        assert!(branding.join(f).is_file(), "{f}");
    }
    // Upstream ArtCraft trademarks and icons must never leak back into AnimateStrike.
    assert!(!Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/app-icon").exists());
    assert!(!Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/brand").exists());
}

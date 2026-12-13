//! Auto-update: ask a release feed for the latest build of this app, compare it with
//! the running version, and fetch a newer build on request.
//!
//! There is no published release feed yet, so the feed URL comes from
//! `CLIPROXY_GUI_UPDATE_FEED` (a GitHub-style `/releases/latest` JSON endpoint); without
//! it the check reports that updates are not configured. The running executable is
//! never replaced: a downloaded build is written to a staging folder for the user to
//! run, which is the only safe path on Windows while the old binary is running.

use std::path::PathBuf;

use crate::api::{self, ApiError};

/// The environment variable naming the release feed.
pub const FEED_ENV: &str = "CLIPROXY_GUI_UPDATE_FEED";

/// The version this binary was built as.
pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// A parsed version: numeric core plus optional pre-release parts.
#[derive(Debug, PartialEq)]
struct Version<'a> {
    core: Vec<u64>,
    pre: Vec<&'a str>,
}

/// Parses `v1.2.3-beta.1` into `([1, 2, 3], [beta, 1])`. Tolerant of short or odd
/// tags: non-numeric core parts count as 0, matching how tags are written in practice.
fn parse(version: &str) -> Version<'_> {
    let version = version.trim().trim_start_matches(['v', 'V']);
    let version = version.split_once('+').map_or(version, |(core, _)| core);
    let (core, pre) = version.split_once('-').unwrap_or((version, ""));
    Version {
        core: core.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect(),
        pre: if pre.is_empty() { Vec::new() } else { pre.split('.').collect() },
    }
}

fn compare_part(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(x), Ok(y)) => x.cmp(&y),
        // Numeric identifiers rank below alphanumeric ones.
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(_), Err(_)) => a.cmp(b),
    }
}

/// Whether `latest` is a strictly newer version than `current`, using semantic
/// version precedence: a pre-release (`1.2.3-beta`) is older than its release.
pub fn is_newer(latest: &str, current: &str) -> bool {
    use std::cmp::Ordering;
    let a = parse(latest);
    let b = parse(current);
    for i in 0..a.core.len().max(b.core.len()) {
        match a.core.get(i).copied().unwrap_or(0).cmp(&b.core.get(i).copied().unwrap_or(0)) {
            Ordering::Greater => return true,
            Ordering::Less => return false,
            Ordering::Equal => {}
        }
    }
    // Same core: a release outranks a pre-release, and pre-releases compare part by part.
    match (a.pre.is_empty(), b.pre.is_empty()) {
        (true, false) => true,
        (false, true) => false,
        (true, true) => false,
        (false, false) => {
            for i in 0..a.pre.len().max(b.pre.len()) {
                match (a.pre.get(i), b.pre.get(i)) {
                    (Some(x), Some(y)) => match compare_part(x, y) {
                        Ordering::Greater => return true,
                        Ordering::Less => return false,
                        Ordering::Equal => {}
                    },
                    // A longer pre-release list is newer when the prefix is equal.
                    (Some(_), None) => return true,
                    (None, Some(_)) => return false,
                    (None, None) => {}
                }
            }
            false
        }
    }
}

/// A release as announced by the feed.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Release {
    pub tag: String,
    /// The download URL of the asset for this platform (empty when none matches).
    pub url: String,
    pub notes: String,
}

impl Release {
    pub fn is_newer(&self) -> bool {
        is_newer(&self.tag, current())
    }
}

/// The configured release feed, if any.
pub fn feed() -> Option<String> {
    std::env::var(FEED_ENV).ok().map(|f| f.trim().to_string()).filter(|f| !f.is_empty())
}

/// Fetches the latest published release from `feed`.
pub fn latest_from(feed: &str) -> Result<Release, ApiError> {
    let value = api::public_json(feed)?;
    parse_release(&value)
}

/// Fetches the latest published release from the configured feed.
pub fn latest() -> Result<Release, ApiError> {
    let feed = feed().ok_or_else(|| ApiError::Invalid(crate::t!("update.noFeed").to_string()))?;
    latest_from(&feed)
}

/// Picks the asset for `os` (`std::env::consts::OS`): skips checksums and metadata
/// files, and prefers an artifact whose name names the platform.
pub fn pick_asset(assets: &[serde_json::Value], os: &str) -> Option<String> {
    let name_of = |a: &serde_json::Value| a.get("name").and_then(|n| n.as_str()).unwrap_or_default().to_ascii_lowercase();
    let usable = |a: &serde_json::Value| {
        let name = name_of(a);
        a.get("browser_download_url").and_then(|u| u.as_str()).is_some_and(|u| !u.is_empty())
            && !name.contains("sha")
            && !name.contains("checksum")
            && !name.contains("source")
            && !name.ends_with(".txt")
            && !name.ends_with(".json")
            && !name.ends_with(".sig")
            && !name.ends_with(".asc")
    };
    let mut fallback = None;
    for asset in assets.iter().filter(|a| usable(a)) {
        let name = name_of(asset);
        let platform = name.split(|c: char| !c.is_ascii_alphanumeric()).find_map(|token| match token {
            "windows" | "win" | "win32" | "win64" | "exe" | "msi" => Some("windows"),
            "macos" | "darwin" | "mac" | "osx" | "dmg" | "pkg" => Some("macos"),
            "linux" | "appimage" | "deb" | "rpm" => Some("linux"),
            _ => None,
        });
        let url = asset["browser_download_url"].as_str();
        if platform == Some(os) { return url.map(str::to_string); }
        if platform.is_none() && fallback.is_none() { fallback = url; }
    }
    fallback.map(str::to_string)
}

/// Reads a release out of a GitHub-style release object.
pub fn parse_release(value: &serde_json::Value) -> Result<Release, ApiError> {
    let tag = value
        .get("tag_name")
        .and_then(|t| t.as_str())
        .map(str::trim).filter(|tag| !tag.is_empty())
        .ok_or_else(|| ApiError::Invalid(crate::t!("error.response").to_string()))?;
    let assets = value.get("assets").and_then(|a| a.as_array());
    let url = assets.and_then(|a| pick_asset(a, std::env::consts::OS)).unwrap_or_default();
    let notes = value.get("body").and_then(|b| b.as_str()).unwrap_or_default();
    Ok(Release { tag: tag.to_string(), url, notes: notes.chars().take(600).collect() })
}

/// Where downloaded builds are staged.
pub fn staging_dir() -> PathBuf {
    std::env::temp_dir().join("cliproxy-gui-update")
}

fn asset_name(url: &str) -> Result<&str, ApiError> {
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let name = path.rsplit('/').next().unwrap_or_default();
    // Keep the final URL component a filename on both Unix and Windows (including
    // drive prefixes, alternate data streams and trailing-dot normalization).
    if name.is_empty() || name.ends_with(['.', ' ']) || name.contains(['\\', ':']) || name.chars().any(char::is_control) {
        return Err(ApiError::Invalid(crate::t!("settings.noReleaseAsset").to_string()));
    }
    Ok(name)
}

/// Downloads `url` into the staging folder and returns the written file.
pub fn download(url: &str) -> Result<PathBuf, ApiError> {
    let path = staging_dir().join(asset_name(url)?);
    api::public_download(url, &path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_versions_compare_numerically() {
        assert!(is_newer("v0.2.0", "0.1.9"));
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(!is_newer("1.0", "v1.0.0"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(is_newer("2", "1.99.99"));
        assert!(!is_newer("1.0.0", "1.0.0+build-42"));
    }

    #[test]
    fn prereleases_rank_below_their_release() {
        assert!(is_newer("1.2.3", "1.2.3-beta.1"));
        assert!(!is_newer("1.2.3-beta.1", "1.2.3"));
        assert!(is_newer("1.2.3-beta.2", "1.2.3-beta.1"));
        assert!(is_newer("1.2.3-beta.1", "1.2.3-alpha.2"));
        // Numeric identifiers rank below alphanumeric ones.
        assert!(is_newer("1.2.3-alpha", "1.2.3-1"));
    }

    #[test]
    fn assets_are_picked_for_the_platform() {
        let assets = vec![
            serde_json::json!({"name": "cliproxy-gui-0.3.0-sha256.txt", "browser_download_url": "https://e/sums"}),
            serde_json::json!({"name": "cliproxy-gui-0.3.0-linux.tar.gz", "browser_download_url": "https://e/linux"}),
            serde_json::json!({"name": "cliproxy-gui-0.3.0-windows.exe", "browser_download_url": "https://e/win"}),
        ];
        assert_eq!(pick_asset(&assets, "windows").as_deref(), Some("https://e/win"));
        assert_eq!(pick_asset(&assets, "linux").as_deref(), Some("https://e/linux"));
        assert_eq!(pick_asset(&assets, "macos"), None);
        // No platform match: the first non-metadata asset is used.
        let plain = vec![serde_json::json!({"name": "build.bin", "browser_download_url": "https://e/bin"})];
        assert_eq!(pick_asset(&plain, "windows").as_deref(), Some("https://e/bin"));
        assert_eq!(pick_asset(&[], "windows"), None);
    }

    #[test]
    fn downloads_use_only_a_safe_filename_from_the_url_path() {
        assert_eq!(asset_name("https://e/app.exe?sig=a/b#c").unwrap(), "app.exe");
        for bad in ["", "https://e/..", "https://e/.. ", r"https://e/..\other.exe", r"https://e/C:\file", "https://e/file:stream"] {
            assert!(asset_name(bad).is_err());
        }
    }

    #[test]
    fn releases_parse_from_github_json() {
        let value = serde_json::json!({
            "tag_name": "v0.3.0",
            "body": "Fixes",
            "assets": [{"name": "app-windows.exe", "browser_download_url": "https://example.com/cliproxy-gui.exe"}],
        });
        let release = parse_release(&value).unwrap();
        assert_eq!(release.tag, "v0.3.0");
        assert_eq!(release.notes, "Fixes");
        if std::env::consts::OS == "windows" {
            assert_eq!(release.url, "https://example.com/cliproxy-gui.exe");
        }
        assert!(parse_release(&serde_json::json!({})).is_err());
    }
}

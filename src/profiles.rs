//! Saved server profiles and the last-used connection, persisted as JSON next to other app data.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// A named server the app can connect to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub base: String,
    #[serde(default)]
    pub key: String,
}

/// Everything persisted between runs.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub profiles: Vec<Profile>,
    /// The profile last connected to, by name.
    #[serde(default)]
    pub active: Option<String>,
    /// Path to a CLIProxyAPI binary the app can start, if the user located one.
    #[serde(default)]
    pub binary: Option<String>,
    /// The port the local server listens on.
    #[serde(default = "default_port")]
    pub port: u16,
    /// The chosen catalog locale id, or none to follow the system language.
    #[serde(default)]
    pub locale: Option<String>,
    /// A forced light ("light") or dark ("dark") appearance, or none to follow the system.
    #[serde(default)]
    pub appearance: Option<String>,
}

fn default_port() -> u16 {
    8317
}

impl Default for Settings {
    fn default() -> Self {
        Self { profiles: Vec::new(), active: None, binary: None, port: default_port(), locale: None, appearance: None }
    }
}

impl Settings {
    /// Reads the saved settings, or the defaults when there are none (or they don't parse).
    pub fn load() -> Self {
        let mut settings: Self = std::fs::read_to_string(path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if settings.port == 0 { settings.port = default_port(); }
        settings
    }

    pub fn save(&self) -> std::io::Result<()> {
        let file = path();
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let data = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(file, data)
    }

    /// The active profile, if one is set.
    pub fn active_profile(&self) -> Option<&Profile> {
        let name = self.active.as_ref()?;
        self.profiles.iter().find(|p| &p.name == name)
    }

    /// Adds or replaces a profile by name and makes it active.
    pub fn upsert(&mut self, profile: Profile) {
        if let Some(existing) = self.profiles.iter_mut().find(|p| p.name == profile.name) {
            *existing = profile.clone();
        } else {
            self.profiles.push(profile.clone());
        }
        self.active = Some(profile.name);
    }

    /// The base URL of the local server on its configured port.
    pub fn local_base(&self) -> String {
        format!("http://localhost:{}", self.port)
    }

    /// Whether the UI should render dark, given the system preference and any forced appearance.
    pub fn dark(&self, system: bool) -> bool {
        match self.appearance.as_deref() {
            Some("dark") => true,
            Some("light") => false,
            _ => system,
        }
    }

    /// The native color scheme matching the saved appearance.
    pub fn color_scheme(&self) -> rune::ColorScheme {
        match self.appearance.as_deref() {
            Some("dark") => rune::ColorScheme::Dark,
            Some("light") => rune::ColorScheme::Light,
            _ => rune::ColorScheme::System,
        }
    }
}

/// Where settings live: the platform's config dir for this app.
pub fn path() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    }
    .unwrap_or_else(|| PathBuf::from("."));
    base.join("cliproxy-gui").join("settings.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upsert_replaces_by_name_and_activates() {
        let mut s = Settings::default();
        s.upsert(Profile { name: "local".into(), base: "http://localhost:8317".into(), key: "k1".into() });
        s.upsert(Profile { name: "local".into(), base: "http://localhost:9000".into(), key: "k2".into() });
        assert_eq!(s.profiles.len(), 1);
        assert_eq!(s.active.as_deref(), Some("local"));
        assert_eq!(s.active_profile().unwrap().base, "http://localhost:9000");
    }

    #[test]
    fn settings_round_trip_json() {
        let mut s = Settings::default();
        s.upsert(Profile { name: "remote".into(), base: "http://10.0.0.5:8317".into(), key: "k".into() });
        let json = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.active_profile().unwrap().key, "k");
        assert_eq!(back.port, 8317);
    }

    #[test]
    fn appearance_overrides_the_system_preference() {
        let mut s = Settings::default();
        assert_eq!(s.appearance, None);
        assert!(s.dark(true));
        assert!(!s.dark(false));
        s.appearance = Some("light".into());
        assert!(!s.dark(true));
        assert_eq!(s.color_scheme(), rune::ColorScheme::Light);
        s.appearance = Some("dark".into());
        assert!(s.dark(false));
        assert_eq!(s.color_scheme(), rune::ColorScheme::Dark);
    }
}

//! Saved settings of the app.

use crate::bluetooth::Device;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Whether the app lives on in the notification area without its window.
pub const TRAY: bool = false;

/// Accent colors ordered by hue, same set as the other LTF apps.
pub const ACCENT_PRESETS: [(&str, &str); 12] = [
    ("Red", "#EF4444"),
    ("Orange", "#F97316"),
    ("Amber", "#F59E0B"),
    ("Lime", "#84CC16"),
    ("Green", "#22C55E"),
    ("Emerald", "#10B981"),
    ("Teal", "#14B8A6"),
    ("Cyan", "#06B6D4"),
    ("Blue", "#3B82F6"),
    ("Indigo", "#6366F1"),
    ("Violet", "#8B5CF6"),
    ("Pink", "#EC4899"),
];

/// Missing values get their default, so a new version can add settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    /// Only when Windows starts the app.
    pub start_minimized: bool,
    pub minimize_to_tray: bool,
    pub close_to_tray: bool,
    /// Look for a new version when the app starts.
    pub check_updates: bool,
    /// Install it without asking.
    pub auto_update: bool,
    pub theme: String,
    pub accent_color: String,
    /// Icon library.
    pub icon_pack: String,
    /// "filled" or "outline".
    pub icon_type: String,
    pub font: String,
    /// The printer to use.
    pub printer: Option<Device>,
    /// 0 is light, 2 is dark.
    pub density: u8,
    /// Moves every print, in dots of an eighth of a millimeter.
    pub shift_right: i32,
    pub shift_down: i32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            start_minimized: true,
            minimize_to_tray: true,
            close_to_tray: true,
            check_updates: true,
            auto_update: false,
            theme: "dark".into(),
            accent_color: "#2878D8".into(),
            icon_pack: "tabler".into(),
            icon_type: "filled".into(),
            font: crate::fonts::DEFAULT.into(),
            printer: None,
            density: 1,
            shift_right: 0,
            shift_down: 0,
        }
    }
}

impl AppSettings {
    pub fn parse_accent(value: &str) -> Option<(u8, u8, u8)> {
        let value = value.strip_prefix('#')?;
        if value.len() != 6 || !value.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        Some((
            u8::from_str_radix(&value[0..2], 16).ok()?,
            u8::from_str_radix(&value[2..4], 16).ok()?,
            u8::from_str_radix(&value[4..6], 16).ok()?,
        ))
    }

    pub fn is_valid_theme(theme: &str) -> bool {
        matches!(theme, "system" | "light" | "dark")
    }

    pub fn closes_to_tray(&self) -> bool {
        TRAY && self.close_to_tray
    }

    pub fn minimizes_to_tray(&self) -> bool {
        TRAY && self.minimize_to_tray
    }
}

/// Settings are kept in AppData\Roaming\LTF\LTF Fichero Printer.
pub fn config_path() -> Result<PathBuf, String> {
    // Debug builds only: a separate data folder, for previews and tests.
    #[cfg(debug_assertions)]
    if let Some(folder) = std::env::var_os("LTF_DATA_DIR") {
        return Ok(PathBuf::from(folder).join("settings.json"));
    }
    directories::ProjectDirs::from("", "LTF", "LTF Fichero Printer")
        .and_then(|folders| folders.config_dir().parent().map(|folder| folder.join("settings.json")))
        .ok_or_else(|| "Cannot locate application settings".into())
}

/// A debug build with a data folder of its own, next to the installed app.
pub fn is_separate() -> bool {
    cfg!(debug_assertions) && std::env::var_os("LTF_DATA_DIR").is_some()
}

/// A separate copy that runs everything on a hidden desktop, which has no
/// notification area.
pub fn is_hidden_test() -> bool {
    is_separate() && std::env::var_os("LTF_HIDDEN_TEST").is_some()
}

/// A separate copy that only shows the window, without a background process.
pub fn is_preview() -> bool {
    is_separate() && !is_hidden_test()
}

pub fn load() -> Result<AppSettings, String> {
    load_from(&config_path()?)
}

fn load_from(path: &Path) -> Result<AppSettings, String> {
    if !path.exists() {
        // A port reads the settings of the old app here, once.
        return Ok(AppSettings::default());
    }
    let contents = std::fs::read_to_string(path).map_err(|_| "Cannot read settings")?;
    serde_json::from_str(&contents).map_err(|_| "Invalid settings file".into())
}

pub fn save(settings: &AppSettings) -> Result<(), String> {
    save_to(&config_path()?, settings)
}

fn save_to(path: &Path, settings: &impl Serialize) -> Result<(), String> {
    std::fs::create_dir_all(path.parent().ok_or("Invalid settings path")?)
        .map_err(|_| "Cannot create settings directory")?;
    let data = serde_json::to_vec_pretty(settings).map_err(|_| "Cannot serialize settings")?;
    atomicwrites::AtomicFile::new(path, atomicwrites::AllowOverwrite)
        .write(|file| std::io::Write::write_all(file, &data))
        .map_err(|_| "Cannot save settings".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_and_a_broken_file_is_not_taken_for_defaults() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("settings.json");
        assert_eq!(load_from(&path).unwrap(), AppSettings::default());
        // From an earlier version, without the newer settings.
        std::fs::write(&path, r#"{"theme":"light"}"#).unwrap();
        let settings = load_from(&path).unwrap();
        assert_eq!(settings, AppSettings { theme: "light".into(), ..AppSettings::default() });
        save_to(&path, &settings).unwrap();
        assert_eq!(load_from(&path).unwrap(), settings);
        std::fs::write(&path, "broken").unwrap();
        assert!(load_from(&path).is_err());
    }
}

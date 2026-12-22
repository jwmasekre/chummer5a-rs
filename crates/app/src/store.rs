//! Preferences, and the small things the standard library lacks.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use chummer_books::Books;
use serde::{Deserialize, Serialize};

use crate::theme::ThemeId;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub theme: ThemeId,
    pub scanlines: bool,
    pub motion: bool,
    /// Where the characters are.
    pub folder: Option<PathBuf>,
    /// Where else to look for custom data and rules.
    pub custom: Vec<PathBuf>,
    /// The player's own rulebooks, and where they were found.
    pub books: Books,
    pub books_folder: Option<PathBuf>,
    /// Whether to offer what is from books that only came out in German.
    pub german: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            theme: ThemeId::default(),
            scanlines: true,
            motion: true,
            folder: None,
            custom: Vec::new(),
            books: Books::new(),
            books_folder: None,
            german: true,
        }
    }
}

/// The folder for what belongs to the player.
pub fn home() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("chummer-rs"))
}

fn path() -> Option<PathBuf> {
    Some(home()?.join("settings.json"))
}

impl Prefs {
    pub fn load() -> Prefs {
        let text = path().and_then(|p| std::fs::read_to_string(p).ok());
        text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = path() else { return Ok(()) };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self)?)
    }
}

/// The current UTC time the way Chummer writes dates: `2080-05-01T20:00:00`.
pub fn now() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    timestamp(secs)
}

fn timestamp(secs: u64) -> String {
    let (days, s) = ((secs / 86_400) as i64, secs % 86_400);
    // Days to a calendar date, counting years from March (Howard Hinnant's
    // civil_from_days).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}", s / 3_600, s / 60 % 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(timestamp(0), "1970-01-01T00:00:00");
        assert_eq!(timestamp(951_782_400), "2000-02-29T00:00:00");
        assert_eq!(timestamp(1_798_761_599), "2026-12-31T23:59:59");
    }

    #[test]
    fn old_settings_files_still_load() {
        let p: Prefs = serde_json::from_str("{\"scanlines\": false, \"gone\": 1}").unwrap();
        assert_eq!(p, Prefs { scanlines: false, ..Prefs::default() });
    }
}

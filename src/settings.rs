//! What the program remembers between launches. Nothing here belongs to a song.

use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::file;
use crate::text::Language;
use crate::theme::Theme;

pub const MAX_LISTENING: u8 = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Without a file the settings live until the program quits.
    file: Option<PathBuf>,
    pub theme: Theme,
    /// Listening volume in percent.
    pub volume: u8,
    /// Without a choice the system language is used.
    pub language: Option<Language>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            file: None,
            theme: Theme::default(),
            volume: MAX_LISTENING,
            language: None,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        let folder = if cfg!(target_os = "macos") {
            "Library/Application Support"
        } else {
            ".config"
        };
        std::env::home_dir().map_or_else(Self::default, |home| {
            Self::read(&home.join(folder).join("rowbeat/settings.txt"))
        })
    }

    fn read(path: &Path) -> Self {
        let text = fs::read_to_string(path).unwrap_or_else(|error| {
            if error.kind() != io::ErrorKind::NotFound {
                log::warn!("settings were not read: {error}");
            }
            String::new()
        });
        let mut settings = Self {
            file: Some(path.to_owned()),
            ..Self::default()
        };
        for line in text.lines() {
            if !settings.apply(line) {
                log::warn!("unknown setting: {line}");
            }
        }
        settings
    }

    fn apply(&mut self, line: &str) -> bool {
        match line.split_once('=') {
            Some(("theme", key)) => Theme::from_key(key)
                .map(|theme| self.theme = theme)
                .is_some(),
            Some(("volume", percent)) => percent
                .parse()
                .ok()
                .filter(|percent| *percent <= MAX_LISTENING)
                .map(|percent| self.volume = percent)
                .is_some(),
            Some(("language", key)) => Language::from_key(key)
                .map(|language| self.language = Some(language))
                .is_some(),
            _ => false,
        }
    }

    pub fn save(&self) -> io::Result<()> {
        let Some(path) = &self.file else {
            return Ok(());
        };
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut text = format!("theme={}\nvolume={}\n", self.theme.key(), self.volume);
        if let Some(language) = self.language {
            text.push_str(&format!("language={}\n", language.key()));
        }
        file::replace(path, text.as_bytes())
    }

    /// The ear hears loudness unevenly: squaring makes the middle of the slider sound like half.
    pub fn gain(&self) -> f32 {
        (f32::from(self.volume) / f32::from(MAX_LISTENING)).powi(2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_restart() {
        let folder = std::env::temp_dir().join(format!("rowbeat-settings-{}", std::process::id()));
        let path = folder.join("settings.txt");
        let mut settings = Settings::read(&path);
        assert_eq!(
            (settings.theme, settings.volume, settings.language),
            (Theme::Dark, 100, None)
        );
        for theme in Theme::ALL {
            settings.theme = theme;
            settings.volume = 35;
            assert!(settings.save().is_ok());
            assert_eq!(Settings::read(&path), settings);
        }
        for language in Language::ALL {
            settings.language = Some(language);
            assert!(settings.save().is_ok());
            assert_eq!(Settings::read(&path), settings);
        }
        assert!(fs::remove_dir_all(&folder).is_ok());
    }

    #[test]
    fn damaged_lines_change_nothing() {
        let mut settings = Settings::default();
        for line in [
            "",
            "theme=pink",
            "volume=101",
            "volume=-1",
            "volume",
            "x=1",
            "language=de",
        ] {
            assert!(!settings.apply(line), "{line}");
        }
        assert_eq!(settings, Settings::default());
    }
}

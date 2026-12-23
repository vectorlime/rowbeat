//! Every word the interface shows. Each language is a module with the same functions; until the user
//! picks one, the system language decides, and anything but Russian and Kazakh gets English.

mod en;
mod kk;
mod ru;

use std::cell::Cell;

use gpui::SharedString;

use crate::audio::AudioError;
use crate::composer::{ApiKey, ComposerError};
use crate::editor::{Field, NoRoom};
use crate::format::FormatError;
use crate::module::Kind;
use crate::synth::{Preset, Setting, Unit};
use crate::theme::Theme;
use crate::wave::Shape;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    Russian,
    Kazakh,
}

impl Language {
    pub const ALL: [Self; 3] = [Self::English, Self::Russian, Self::Kazakh];

    pub fn system() -> Self {
        Self::from_locale(sys_locale::get_locale().as_deref())
    }

    /// `locale` is a BCP 47 tag such as `ru-RU`.
    fn from_locale(locale: Option<&str>) -> Self {
        match locale {
            Some(tag) => match tag.split(['-', '_']).next() {
                Some("ru") => Self::Russian,
                Some("kk") => Self::Kazakh,
                _ => Self::English,
            },
            None => Self::English,
        }
    }

    /// The name in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Russian => "ru",
            Self::Kazakh => "kk",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|language| language.key() == key)
    }

    /// The label of its button, the same in every language.
    pub fn label(self) -> &'static str {
        match self {
            Self::English => "EN",
            Self::Russian => "RU",
            Self::Kazakh => "KK",
        }
    }
}

thread_local! {
    /// The window and its menu are made on one thread.
    static LANGUAGE: Cell<Language> = Cell::default();
}

pub fn set_language(language: Language) {
    LANGUAGE.set(language);
}

pub fn language() -> Language {
    LANGUAGE.get()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    App,
    Untitled,
    MenuFile,
    MenuEdit,
    MenuPlay,
    New,
    Open,
    Save,
    SaveAs,
    Export,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    InsertRow,
    DeleteRow,
    SemitoneUp,
    SemitoneDown,
    OctaveUp,
    OctaveDown,
    PlaySong,
    PlayPattern,
    Stop,
    Record,
    Octave,
    Step,
    Channels,
    Title,
    Orders,
    AddPattern,
    RepeatPattern,
    CopyPattern,
    Remove,
    Compose,
    ComposeHint,
    Composing,
    Access,
    AddKey,
    KeyHint,
    KeyUnknown,
    KeyLoading,
    Samples,
    Kit,
    KitTitle,
    TakeFromMod,
    ClearSample,
    Take,
    Close,
    DonorEmpty,
    WaveLength,
    DrawHint,
    EmptySample,
    UnsavedTitle,
    UnsavedDetail,
    Discard,
    Cancel,
    LatinOnly,
    SongFull,
    OutOfOctaves,
    NotOpened,
    Understood,
    Listening,
    Theme,
    Language,
    Generator,
    Listen,
    SoundHint,
    Invent,
    Inventing,
    Done,
}

/// Calls the function of the same name in the module of the current language.
macro_rules! localized {
    ($name:ident($($arg:expr),*)) => {
        match LANGUAGE.get() {
            Language::English => en::$name($($arg),*),
            Language::Russian => ru::$name($($arg),*),
            Language::Kazakh => kk::$name($($arg),*),
        }
    };
}

pub fn t(text: Text) -> &'static str {
    localized!(t(text))
}

pub fn shape(shape: Shape) -> &'static str {
    localized!(shape(shape))
}

pub fn theme(theme: Theme) -> &'static str {
    localized!(theme(theme))
}

pub fn preset(preset: Preset) -> &'static str {
    localized!(preset(preset))
}

pub fn setting(setting: Setting) -> &'static str {
    localized!(setting(setting))
}

pub fn setting_value(setting: Setting, value: i32) -> SharedString {
    match setting.unit() {
        Unit::Semitones => format!("{value:+}").into(),
        Unit::Percent => format!("{value}%").into(),
        Unit::Milliseconds => localized!(milliseconds(value)),
    }
}

/// Which slot the generator fills: `number` as the sample column shows it.
pub fn writes_into(number: &str, instrument: bool) -> String {
    localized!(writes_into(number, instrument))
}

pub fn recording_failed(error: &impl std::fmt::Display) -> String {
    localized!(recording_failed(error))
}

/// Only the beginning of a long recording was taken.
pub fn recording_cut(seconds: u32) -> String {
    localized!(recording_cut(seconds))
}

/// Where the song for other trackers went.
pub fn exported(path: &std::path::Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    localized!(exported(&name))
}

pub fn percent(value: u8) -> SharedString {
    format!("{value}%").into()
}

pub fn field(field: Field) -> &'static str {
    localized!(field(field))
}

pub fn channel(number: usize) -> SharedString {
    localized!(channel(number))
}

pub fn sample_size(bytes: usize) -> SharedString {
    localized!(sample_size(bytes))
}

pub fn format_error(error: FormatError) -> &'static str {
    localized!(format_error(error))
}

pub fn read_failed(error: &std::io::Error) -> String {
    localized!(read_failed(error))
}

pub fn write_failed(error: &std::io::Error) -> String {
    localized!(write_failed(error))
}

pub fn settings_failed(error: &std::io::Error) -> String {
    localized!(settings_failed(error))
}

pub fn dialog_failed(error: &impl std::fmt::Display) -> String {
    localized!(dialog_failed(error))
}

pub fn audio_error(error: &AudioError) -> String {
    localized!(audio_error(error))
}

pub fn composer_error(error: &ComposerError) -> String {
    localized!(composer_error(error))
}

pub fn access(key: Option<&ApiKey>) -> String {
    localized!(access(key))
}

pub fn key_store_failed(error: &impl std::fmt::Display) -> String {
    localized!(key_store_failed(error))
}

pub fn no_room(reason: NoRoom) -> &'static str {
    localized!(no_room(reason))
}

/// What the effect under the cursor does.
pub fn effect(effect: u8, param: u8, kind: Kind) -> Option<&'static str> {
    localized!(effect(effect, param, kind))
}

/// What the volume column under the cursor does.
pub fn volume_command(volume: u8, kind: Kind) -> Option<&'static str> {
    localized!(volume_command(volume, kind))
}

/// Numbers of sounds are decimal in MOD and hexadecimal in XM, as everywhere.
pub fn sound_number(number: usize, kind: Kind) -> String {
    if kind.is_xm() {
        format!("{number:02X}")
    } else {
        format!("{number:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn russian_only_for_russian_systems() {
        for (locale, language) in [
            (Some("ru-RU"), Language::Russian),
            (Some("ru"), Language::Russian),
            (Some("ru_UA"), Language::Russian),
            (Some("kk-KZ"), Language::Kazakh),
            (Some("kk"), Language::Kazakh),
            (Some("en-US"), Language::English),
            (Some("uk-UA"), Language::English),
            (Some("rup"), Language::English),
            (Some(""), Language::English),
            (None, Language::English),
        ] {
            assert_eq!(Language::from_locale(locale), language, "{locale:?}");
        }
    }

    #[test]
    fn every_language_explains_the_same_commands() {
        let kinds = [
            Kind::Mod,
            Kind::Xm { linear: true },
            Kind::S3m,
            Kind::It { linear: true },
        ];
        for kind in kinds {
            for value in 0..=u8::MAX {
                let volume = en::volume_command(value, kind).is_some();
                assert_eq!(
                    ru::volume_command(value, kind).is_some(),
                    volume,
                    "{kind:?} volume {value}"
                );
                assert_eq!(
                    kk::volume_command(value, kind).is_some(),
                    volume,
                    "{kind:?} volume {value}"
                );
                for effect in 0..=36 {
                    let known = en::effect(effect, value, kind).is_some();
                    let at = format!("{kind:?} effect {effect} {value:02X}");
                    assert_eq!(ru::effect(effect, value, kind).is_some(), known, "{at}");
                    assert_eq!(kk::effect(effect, value, kind).is_some(), known, "{at}");
                }
            }
        }
    }
}

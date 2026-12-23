//! English.

use gpui::SharedString;

use crate::audio::AudioError;
use crate::composer::{ApiKey, ComposerError};
use crate::editor::{Field, NoRoom};
use crate::format::FormatError;
use crate::module::Kind;
use crate::synth::{Preset, Setting};
use crate::theme::Theme;
use crate::wave::Shape;

use super::Text;

pub fn t(text: Text) -> &'static str {
    match text {
        Text::App => "Rowbeat",
        Text::Untitled => "Untitled",
        Text::MenuFile => "File",
        Text::MenuEdit => "Edit",
        Text::MenuPlay => "Play",
        Text::New => "New",
        Text::Open => "Open…",
        Text::Save => "Save",
        Text::SaveAs => "Save As…",
        Text::Export => "Export…",
        Text::Quit => "Quit",
        Text::Undo => "Undo",
        Text::Redo => "Redo",
        Text::Cut => "Cut",
        Text::Copy => "Copy",
        Text::Paste => "Paste",
        Text::SelectAll => "Select Pattern",
        Text::InsertRow => "Insert Row",
        Text::DeleteRow => "Delete Row",
        Text::SemitoneUp => "Semitone Up",
        Text::SemitoneDown => "Semitone Down",
        Text::OctaveUp => "Octave Up",
        Text::OctaveDown => "Octave Down",
        Text::PlaySong => "Song",
        Text::PlayPattern => "Pattern",
        Text::Stop => "Stop",
        Text::Record => "Record",
        Text::Octave => "Octave",
        Text::Step => "Step",
        Text::Channels => "Channels",
        Text::Title => "Title",
        Text::Orders => "Order",
        Text::AddPattern => "New",
        Text::RepeatPattern => "Repeat",
        Text::CopyPattern => "Copy",
        Text::Remove => "Remove",
        Text::Compose => "Compose",
        Text::ComposeHint => "Describe the music: style, mood, tempo",
        Text::Composing => "Composing…",
        Text::Access => "Access",
        Text::AddKey => "API key…",
        Text::KeyHint => "Paste an API key",
        Text::KeyUnknown => "Not a Claude API key: it starts with sk-ant-api",
        Text::KeyLoading => "Reading the key from the keychain…",
        Text::Samples => "Samples",
        Text::Kit => "Sounds",
        Text::KitTitle => "Ready-made sounds",
        Text::TakeFromMod => "From a file…",
        Text::ClearSample => "Clear",
        Text::Take => "Take",
        Text::Close => "Close",
        Text::DonorEmpty => "This file has no samples",
        Text::WaveLength => "Wave length",
        Text::DrawHint => "Draw on the wave with the mouse",
        Text::EmptySample => "Empty: pick a wave or a ready-made sound",
        Text::UnsavedTitle => "Save changes?",
        Text::UnsavedDetail => "Otherwise they will be lost.",
        Text::Discard => "Don't Save",
        Text::Cancel => "Cancel",
        Text::LatinOnly => "Latin letters, digits and symbols only",
        Text::SongFull => "No more: the song is out of places or patterns",
        Text::OutOfOctaves => "Notes would leave the octaves of the format",
        Text::NotOpened => "The file was not opened",
        Text::Understood => "OK",
        Text::Listening => "Listening volume",
        Text::Language => "Language",
        Text::Theme => "Theme",
        Text::Generator => "Generator",
        Text::Listen => "Listen",
        Text::SoundHint => "Describe the sound: a dull kick, a bright bass",
        Text::Invent => "Make",
        Text::Inventing => "Making…",
        Text::Done => "Done",
    }
}

pub fn shape(shape: Shape) -> &'static str {
    match shape {
        Shape::Sine => "Sine",
        Shape::Triangle => "Triangle",
        Shape::Saw => "Saw",
        Shape::Square => "Square",
        Shape::Noise => "Noise",
    }
}

pub fn theme(theme: Theme) -> &'static str {
    match theme {
        Theme::Dark => "Dark",
        Theme::Light => "Light",
        Theme::Blue => "Blue",
        Theme::Green => "Green",
        Theme::Violet => "Violet",
        Theme::Rose => "Rose",
    }
}

pub fn preset(preset: Preset) -> &'static str {
    match preset {
        Preset::Kick => "Kick",
        Preset::Snare => "Snare",
        Preset::Hat => "Hi-hat",
        Preset::Tom => "Tom",
        Preset::Bass => "Bass",
        Preset::Pluck => "Pluck",
        Preset::Lead => "Lead",
        Preset::Pad => "Pad",
    }
}

pub fn setting(setting: Setting) -> &'static str {
    match setting {
        Setting::Pitch => "Pitch",
        Setting::Bend => "Bend",
        Setting::BendTime => "Bend time",
        Setting::Noise => "Noise",
        Setting::Attack => "Attack",
        Setting::Decay => "Decay",
        Setting::Hold => "Hold",
    }
}

pub fn milliseconds(value: i32) -> SharedString {
    format!("{value} ms").into()
}

pub fn writes_into(number: &str, instrument: bool) -> String {
    if instrument {
        format!("The sound goes into instrument {number}")
    } else {
        format!("The sound goes into sample {number}")
    }
}

pub fn recording_failed(error: &impl std::fmt::Display) -> String {
    format!("Cannot read the sound: {error}")
}

pub fn recording_cut(seconds: u32) -> String {
    format!("The recording is long: its first {seconds} s are taken")
}

pub fn exported(name: &str) -> String {
    format!("Exported: {name}")
}

pub fn field(field: Field) -> &'static str {
    match field {
        Field::Title => t(Text::Title),
        Field::Rows => "Rows",
        Field::InstrumentName => "Instrument",
        Field::SampleName => "Sample",
        Field::Volume => "Volume",
        Field::Finetune => "Finetune",
        Field::Panning => "Panning",
        Field::Relative => "Semitones",
        Field::Rate => "Rate",
        Field::LoopStart => "Loop start",
        Field::LoopLength => "Loop length",
    }
}

pub fn channel(number: usize) -> SharedString {
    format!("Channel {number}").into()
}

pub fn sample_size(bytes: usize) -> SharedString {
    format!("{bytes} bytes").into()
}

pub fn format_error(error: FormatError) -> &'static str {
    match error {
        FormatError::UnknownTag => "Not a MOD, XM, S3M or IT, or a rare variety of one",
        FormatError::Adlib => "The song has AdLib synthesizer sounds, they are not supported",
        FormatError::TooManySounds => "The song has more than 99 samples or instruments",
        FormatError::Channels => "The song has too many channels",
        FormatError::Compressed => "The samples are compressed, such files are not supported",
        FormatError::Damaged => "The file is damaged",
        FormatError::TooDense => "Cannot save: a pattern has too many notes",
        FormatError::Truncated => "The file is cut short: patterns are incomplete",
        FormatError::BadLength => "The file is damaged: wrong song length",
        FormatError::UnreachablePattern => {
            "Cannot save: a pattern is outside the order. Add it or shorten the order"
        }
        FormatError::Newer => "Made by a newer version of Rowbeat: update the program",
    }
}

pub fn read_failed(error: &std::io::Error) -> String {
    format!("Could not read the file: {error}")
}

pub fn write_failed(error: &std::io::Error) -> String {
    format!("Could not save the file: {error}")
}

pub fn settings_failed(error: &std::io::Error) -> String {
    format!("Could not save the settings: {error}")
}

pub fn dialog_failed(error: &impl std::fmt::Display) -> String {
    format!("The file dialog did not open: {error}")
}

pub fn audio_error(error: &AudioError) -> String {
    match error {
        AudioError::NoDevice => "No audio output device".to_owned(),
        AudioError::Format(format) => format!("The device wants unsupported audio: {format}"),
        AudioError::Device(error) => format!("Audio error: {error}"),
        AudioError::Stuck => "Audio is not responding".to_owned(),
    }
}

pub fn composer_error(error: &ComposerError) -> String {
    match error {
        ComposerError::Missing => "Claude Code not found: install it and log in".to_owned(),
        ComposerError::Broken(error) => format!("Claude Code did not start: {error}"),
        ComposerError::Refused(reason) => format!("Claude Code refused: {reason}"),
        ComposerError::Nonsense(_) => "Claude Code gave an unclear answer. Try again".to_owned(),
    }
}

pub fn access(key: Option<&ApiKey>) -> String {
    key.map_or_else(
        || "Claude Code login".to_owned(),
        |key| format!("API key …{}", key.ending()),
    )
}

pub fn key_store_failed(error: &impl std::fmt::Display) -> String {
    format!("The keychain is unavailable: {error}")
}

pub fn no_room(reason: NoRoom) -> &'static str {
    match reason {
        NoRoom::Orders => t(Text::SongFull),
        NoRoom::Samples => "Not enough empty samples: clear the ones you don't need",
    }
}

pub fn effect(effect: u8, param: u8, kind: Kind) -> Option<&'static str> {
    if kind.has_letters() {
        return letter_effect(effect, param, kind.is_it());
    }
    Some(match (effect, param >> 4) {
        (0x0, _) if param == 0 => return None,
        (0x0, _) => "0xy — arpeggio: semitones x and y",
        (0x1, _) => "1xx — slide up",
        (0x2, _) => "2xx — slide down",
        (0x3, _) => "3xx — slide to note",
        (0x4, _) => "4xy — vibrato: speed x, depth y",
        (0x5, _) => "5xy — to note and volume: +x or −y",
        (0x6, _) => "6xy — vibrato and volume: +x or −y",
        (0x7, _) => "7xy — tremolo: speed x, depth y",
        (0x8, _) => "8xx — panning: 00 left, FF right",
        (0x9, _) => "9xx — start the sample at xx00",
        (0xA, _) => "Axy — volume: +x or −y",
        (0xB, _) => "Bxx — jump to place xx in the order",
        (0xC, _) => "Cxx — volume, up to 40",
        (0xD, _) => "Dxx — next pattern from row xx",
        (0xE, 0x0) => "E0x — Amiga filter: silent",
        (0xE, 0x1) => "E1x — fine up",
        (0xE, 0x2) => "E2x — fine down",
        (0xE, 0x3) => "E3x — 3xx slides by semitones",
        (0xE, 0x4) => "E4x — vibrato waveform",
        (0xE, 0x5) => "E5x — finetune",
        (0xE, 0x6) => "E6x — loop: E60 start, repeat x times",
        (0xE, 0x7) => "E7x — tremolo waveform",
        (0xE, 0x8) => "E8x — panning: 0 left, F right",
        (0xE, 0x9) => "E9x — retrigger the note every x ticks",
        (0xE, 0xA) => "EAx — volume +x",
        (0xE, 0xB) => "EBx — volume −x",
        (0xE, 0xC) => "ECx — cut the note after x ticks",
        (0xE, 0xD) => "EDx — start the note after x ticks",
        (0xE, 0xE) => "EEx — hold the row x times",
        (0xE, _) => "EFx — invert loop: silent",
        (0xF, _) => "Fxx — up to 1F ticks per row, from 20 tempo",
        (16, _) => "Gxx — global volume, up to 40",
        (17, _) => "Hxy — global volume: +x or −y",
        (20, _) => "Kxx — release the note after xx ticks",
        (21, _) => "Lxx — envelope position",
        (25, _) => "Pxy — panning: right x or left y",
        (27, _) => "Rxy — retrigger every y ticks, x changes volume",
        (29, _) => "Txy — tremor: sound x, silence y ticks",
        (33, 0x1) => "X1x — extra fine up",
        (33, 0x2) => "X2x — extra fine down",
        _ => return None,
    })
}

fn letter_effect(effect: u8, param: u8, it: bool) -> Option<&'static str> {
    let name = char::from((b'A' - 1).saturating_add(effect));
    Some(match (name, param >> 4) {
        ('A', _) => "Axx — ticks per row",
        ('B', _) => "Bxx — jump to place xx in the order",
        ('C', _) => "Cxx — next pattern from row xx",
        ('D', _) => "Dxy — volume: +x or −y, with F at once",
        ('E', _) => "Exx — slide down, EFx and EEx fine",
        ('F', _) => "Fxx — slide up, FFx and FEx fine",
        ('G', _) => "Gxx — slide to note",
        ('H', _) => "Hxy — vibrato: speed x, depth y",
        ('I', _) => "Ixy — tremor: sound x, silence y ticks",
        ('J', _) => "Jxy — arpeggio: semitones x and y",
        ('K', _) => "Kxy — vibrato and volume: +x or −y",
        ('L', _) => "Lxy — to note and volume: +x or −y",
        ('M', _) => "Mxx — channel volume, up to 40",
        ('N', _) => "Nxy — channel volume: +x or −y",
        ('O', _) => "Oxx — start the sample at xx00",
        ('P', _) => "Pxy — panning: left x or right y",
        ('Q', _) => "Qxy — retrigger every y ticks, x changes volume",
        ('R', _) => "Rxy — tremolo: speed x, depth y",
        ('S', 0x1) => "S1x — Gxx slides by semitones",
        ('S', 0x2) => "S2x — finetune",
        ('S', 0x3) => "S3x — vibrato waveform",
        ('S', 0x4) => "S4x — tremolo waveform",
        ('S', 0x5) => "S5x — panbrello waveform",
        ('S', 0x6) if it => "S6x — extend the row by x ticks",
        ('S', 0x7) if it => "S7x — past notes, envelopes",
        ('S', 0x8) => "S8x — panning: 0 left, F right",
        ('S', 0x9) if it => "S91 — surround",
        ('S', 0xA) if it => "SAx — offset for Oxx: plus x0000",
        ('S', 0xB) => "SBx — loop: SB0 start, repeat x times",
        ('S', 0xC) => "SCx — cut the note after x ticks",
        ('S', 0xD) => "SDx — start the note after x ticks",
        ('S', 0xE) => "SEx — hold the row x times",
        ('S', 0xF) if it => "SFx — choose the macro for Zxx",
        ('T', 0x0 | 0x1) if it => "T0x, T1x — tempo slower, faster",
        ('T', _) => "Txx — tempo, from 20",
        ('U', _) => "Uxy — fine vibrato: speed x, depth y",
        ('V', _) if it => "Vxx — global volume, up to 80",
        ('V', _) => "Vxx — global volume, up to 40",
        ('W', _) => "Wxy — global volume: +x or −y",
        ('X', _) if it => "Xxx — panning: 00 left, FF right",
        ('X', _) => "Xxx — panning: 00 left, 80 right",
        ('Y', _) => "Yxy — panbrello: speed x, depth y",
        ('Z', _) if it => "Zxx — filter: up to 7F cutoff, 80–8F resonance",
        _ => return None,
    })
}

pub fn volume_command(volume: u8, kind: Kind) -> Option<&'static str> {
    if kind.has_letters() {
        return Some(match volume.checked_sub(1)? {
            0..=64 => "v — volume, up to 64",
            65..=74 => "a — fine volume up",
            75..=84 => "b — fine volume down",
            85..=94 => "c — volume up",
            95..=104 => "d — volume down",
            105..=114 => "e — slide down",
            115..=124 => "f — slide up",
            128..=192 => "p — panning: 0 left, 64 right",
            193..=202 => "g — slide to note",
            203..=212 => "h — vibrato",
            _ => return None,
        });
    }
    Some(match volume >> 4 {
        0x1..=0x5 => "00–40 — volume",
        0x6 => "−x — volume down",
        0x7 => "+x — volume up",
        0x8 => "Dx — fine volume −x",
        0x9 => "Ux — fine volume +x",
        0xA => "Sx — vibrato speed",
        0xB => "Vx — vibrato of depth x",
        0xC => "Px — panning: 0 left, F right",
        0xD => "Lx — panning left",
        0xE => "Rx — panning right",
        0xF => "Mx — slide to note",
        _ => return None,
    })
}

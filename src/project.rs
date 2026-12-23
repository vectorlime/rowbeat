//! Songs of Rowbeat itself: the song as a file of its tracker format, together with what that
//! format cannot keep — the settings its sounds were made from.
//!
//! The file starts with `MAGIC`, then come the length of the notes as four bytes from the lowest,
//! the notes in JSON and the song in its own format, so any version can at least export it.

use serde::{Deserialize, Serialize};

use crate::format::{self, FormatError};
use crate::module::Module;
use crate::synth::Synth;

const MAGIC: &[u8] = b"ROWBEAT\n";
const VERSION: u32 = 1;
const LENGTH: usize = 4;
pub const EXTENSION: &str = "rowbeat";

#[derive(Serialize, Deserialize)]
struct Notes {
    version: u32,
    sounds: Vec<Made>,
}

/// A sound made from settings. Its place is told the way the sample column tells it: slots of
/// formats with instruments are counted anew when the song is read.
#[derive(Serialize, Deserialize)]
struct Made {
    /// The number in the sample column, from zero.
    number: usize,
    /// Which of the samples under that number: instruments of XM and IT may have several.
    part: usize,
    synth: Synth,
}

pub fn is_project(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

pub fn write(module: &Module) -> Result<Vec<u8>, FormatError> {
    let song = format::write(module)?;
    let sounds = places(module)
        .into_iter()
        .filter_map(|(number, part, sample)| {
            let synth = module.samples[sample].synth?;
            Some(Made {
                number,
                part,
                synth,
            })
        })
        .collect();
    let notes = Notes {
        version: VERSION,
        sounds,
    };
    let notes = serde_json::to_vec(&notes).map_err(|_| FormatError::Damaged)?;
    let length = u32::try_from(notes.len()).map_err(|_| FormatError::Damaged)?;
    let mut bytes = Vec::with_capacity(MAGIC.len() + LENGTH + notes.len() + song.len());
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(&notes);
    bytes.extend_from_slice(&song);
    Ok(bytes)
}

pub fn read(bytes: &[u8]) -> Result<Module, FormatError> {
    let rest = bytes.strip_prefix(MAGIC).ok_or(FormatError::UnknownTag)?;
    let (length, rest) = rest
        .split_first_chunk::<LENGTH>()
        .ok_or(FormatError::Truncated)?;
    let length = usize::try_from(u32::from_le_bytes(*length)).map_err(|_| FormatError::Damaged)?;
    let (notes, song) = rest
        .split_at_checked(length)
        .ok_or(FormatError::Truncated)?;
    let version = serde_json::from_slice::<Version>(notes).map_err(|_| FormatError::Damaged)?;
    if version.version > VERSION {
        return Err(FormatError::Newer);
    }
    let notes: Notes = serde_json::from_slice(notes).map_err(|_| FormatError::Damaged)?;
    let mut module = format::read(song)?;
    let places = places(&module);
    for made in notes.sounds {
        let sample = places
            .iter()
            .find(|&&(number, part, _)| (number, part) == (made.number, made.part))
            .map(|&(_, _, sample)| sample);
        if let Some(sample) = sample.map(|sample| &mut module.samples[sample])
            && !sample.data.is_empty()
        {
            sample.synth = Some(made.synth.clamped());
        }
    }
    Ok(module)
}

/// Read first on its own: a newer file may have notes this version does not understand.
#[derive(Deserialize)]
struct Version {
    version: u32,
}

/// The number, the part under it and the slot of every sound.
fn places(module: &Module) -> Vec<(usize, usize, usize)> {
    let mut places: Vec<(usize, usize, usize)> = Vec::new();
    for sound in module.sounds() {
        let part = places
            .iter()
            .filter(|&&(number, _, _)| number == sound.index)
            .count();
        places.push((sound.index, part, sound.sample));
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::module::Kind;
    use crate::synth::{Preset, Setting};
    use crate::{it, xm};

    fn with_sounds(mut module: Module) -> Module {
        for (line, preset) in [(0, Preset::Kick), (2, Preset::Pad)] {
            let sound = module.sounds()[line];
            let synth = Setting::Pitch.with(preset.synth(), 3);
            let mut sample = synth
                .render(preset.name())
                .converted(Kind::Mod, module.kind);
            sample.synth = Some(synth);
            module.samples[sound.sample] = sample;
            module.samples[sound.sample].fix_loop(module.kind);
            module.connect(sound);
        }
        module
    }

    #[test]
    fn the_settings_of_sounds_survive_saving_in_every_format() {
        for module in [Module::new(4), xm::tests::song(), it::tests::song()] {
            let module = with_sounds(module);
            let saved = write(&module);
            assert!(saved.as_ref().is_ok_and(|bytes| is_project(bytes)));
            let read = saved.and_then(|bytes| read(&bytes));
            let synths = |module: &Module| -> Vec<_> {
                module.samples.iter().map(|sample| sample.synth).collect()
            };
            assert!(read.as_ref().is_ok(), "{:?}", module.kind);
            if let Ok(read) = read {
                assert_eq!(synths(&read), synths(&module), "{:?}", module.kind);
                assert_eq!(read.kind, module.kind);
            }
        }
    }

    #[test]
    fn damaged_and_newer_files_are_refused() {
        let Ok(bytes) = write(&Module::new(4)) else {
            panic!("a new song is not written");
        };
        assert!(matches!(read(&bytes[..10]), Err(FormatError::Truncated)));
        let mut newer = MAGIC.to_vec();
        let notes = br#"{"version": 99, "anything": true}"#;
        newer.extend_from_slice(&(notes.len() as u32).to_le_bytes());
        newer.extend_from_slice(notes);
        assert!(matches!(read(&newer), Err(FormatError::Newer)));
        let mut broken = bytes.clone();
        broken[MAGIC.len() + LENGTH] = b'!';
        assert!(matches!(read(&broken), Err(FormatError::Damaged)));
    }
}

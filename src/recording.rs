//! Sound files — WAV, MP3, Ogg Vorbis — taken into a sample. They are decoded into plain values,
//! so a song keeps them the way its format keeps any sample; stereo becomes one side.

use std::io::Cursor;
use std::path::Path;

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::module::{Kind, MAX_VOLUME, Sample};

/// The endings of the files that are taken as sound.
const EXTENSIONS: [&str; 4] = ["wav", "mp3", "ogg", "oga"];
/// Longer recordings are cut: about a minute and a half at 44.1 kHz, already 8 MB in a song.
const MOST_FRAMES: usize = 1 << 22;

pub struct Recording {
    /// Values per second.
    pub rate: u32,
    /// One side, within -1..1.
    pub values: Vec<f32>,
    /// The end did not fit under `MOST_FRAMES`.
    pub cut: bool,
}

impl Recording {
    /// The format of `sample`.
    pub const FORMAT: Kind = Kind::S3m;

    /// A sample of S3M, which keeps the rate as it is; `Sample::converted` brings it into any
    /// other format, lower in quality where MOD cannot hold it whole.
    pub fn sample(&self, name: &str) -> Sample {
        let values: Vec<i16> = self
            .values
            .iter()
            .map(|value| (value.clamp(-1.0, 1.0) * 32767.0).round() as i16)
            .collect();
        Sample {
            name: name.to_owned(),
            data: values.into(),
            volume: MAX_VOLUME,
            rate: self.rate,
            ..Sample::default()
        }
    }

    pub fn seconds(&self) -> u32 {
        (self.values.len() / self.rate.max(1) as usize) as u32
    }
}

pub fn is_recording(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        EXTENSIONS
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    })
}

/// `extension` helps to tell the format; the contents decide.
pub fn read(bytes: Vec<u8>, extension: Option<&str>) -> Result<Recording, Error> {
    let source = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = extension {
        hint.with_extension(extension);
    }
    let mut format = symphonia::default::get_probe().probe(
        &hint,
        source,
        FormatOptions::default(),
        MetadataOptions::default(),
    )?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or(Error::Unsupported("no sound in the file"))?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .ok_or(Error::Unsupported("no sound in the file"))?;
    let mut rate = params.sample_rate.unwrap_or(0);
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())?;
    let mut values: Vec<f32> = Vec::new();
    let mut planes: Vec<Vec<f32>> = Vec::new();
    let mut damaged = 0_usize;
    let mut cut = false;
    while let Some(packet) = format.next_packet()? {
        if packet.track_id != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            // A damaged frame of MP3 is a moment of silence, not the end of the file.
            Err(Error::DecodeError(reason)) => {
                damaged += 1;
                log::debug!("a damaged packet is skipped: {reason}");
                continue;
            }
            Err(error) => return Err(error),
        };
        rate = decoded.spec().rate();
        decoded.copy_to_vecs_planar(&mut planes);
        let sides = planes.len().max(1) as f32;
        let frames = planes.first().map_or(0, Vec::len);
        let room = MOST_FRAMES - values.len();
        cut |= frames > room;
        values.extend(
            (0..frames.min(room))
                .map(|frame| planes.iter().map(|plane| plane[frame]).sum::<f32>() / sides),
        );
        if cut {
            break;
        }
    }
    if damaged > 0 {
        log::warn!("{damaged} damaged packets were skipped");
    }
    if values.is_empty() || rate == 0 {
        return Err(Error::Unsupported("no sound in the file"));
    }
    Ok(Recording { rate, values, cut })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A WAV of 16 bits: one second of a rising saw in stereo, the right side silent.
    pub fn wav(rate: u32) -> Vec<u8> {
        let frames = rate as usize;
        let data: Vec<u8> = (0..frames)
            .flat_map(|frame| {
                let left = ((frame % 100) as i32 * 600 - 30000) as i16;
                [left.to_le_bytes(), 0_i16.to_le_bytes()].concat()
            })
            .collect();
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * 4).to_le_bytes());
        bytes.extend_from_slice(&4_u16.to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&data);
        bytes
    }

    #[test]
    fn a_wav_becomes_one_side_at_its_rate() {
        let read = read(wav(22050), Some("wav"));
        assert!(read.is_ok(), "{:?}", read.err());
        let Ok(recording) = read else {
            return;
        };
        assert_eq!((recording.rate, recording.values.len()), (22050, 22050));
        assert!(!recording.cut);
        assert_eq!(recording.seconds(), 1);
        // The left side mixed with silence is at half its level.
        assert!((recording.values[0] + 30000.0 / 32768.0 / 2.0).abs() < 0.001);
        let sample = recording.sample("saw");
        assert_eq!((sample.rate, sample.data.len()), (22050, 22050));
    }

    #[test]
    fn every_format_takes_the_recording_and_mod_shrinks_it() {
        let Ok(recording) = read(wav(44100), Some("wav")) else {
            panic!("the WAV is not read");
        };
        let sample = recording.sample("saw");
        for kind in [
            Kind::Mod,
            Kind::Xm { linear: true },
            Kind::S3m,
            Kind::It { linear: true },
        ] {
            let taken = sample.converted(Recording::FORMAT, kind);
            assert!(!taken.data.is_empty(), "{kind:?}");
            if kind == Kind::Mod {
                // One second at the rate of C-2, about 8.3 thousand values of 8 bits.
                assert!(
                    (8000..8800).contains(&taken.data.len()),
                    "{}",
                    taken.data.len()
                );
            } else {
                assert_eq!(taken.data.len(), 44100, "{kind:?}");
            }
        }
    }

    #[test]
    fn what_is_no_sound_is_refused() {
        assert!(read(b"not a sound at all".to_vec(), Some("wav")).is_err());
        assert!(is_recording(Path::new("/a/Drum.WAV")) && !is_recording(Path::new("song.mod")));
    }
}

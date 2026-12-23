//! Ready sounds computed from formulas, so nobody else has rights to them.
//!
//! All of them sound natural at C-2; tuned ones are then in tune with the drawn waves.

use std::f32::consts::TAU;

use crate::module::{DEFAULT_CHANNELS, MAX_VOLUME, Module, Sample};

/// Samples per second when played at C-2.
pub const RATE: f32 = 8287.0;
const PEAK: f32 = 124.0;
/// One-shot sounds end in silence over this many samples, without a click.
pub const FADE: usize = 64;

/// The sounds as a module, to be chosen from like the samples of any other file.
pub fn module() -> Module {
    let mut module = Module::new(DEFAULT_CHANNELS);
    for (slot, sound) in module.samples.iter_mut().zip(sounds()) {
        *slot = sound;
    }
    module
}

fn sounds() -> [Sample; 12] {
    [
        one_shot("kick", 0.35, |t, _| {
            let sweep = 48.0 * t + 4.5 * (1.0 - (-t * 30.0).exp());
            (TAU * sweep).sin() * (-t * 9.0).exp()
        }),
        one_shot("snare", 0.28, |t, noise| {
            let body = (TAU * 185.0 * t).sin() * (-t * 28.0).exp();
            body * 0.8 + noise.white() * (-t * 17.0).exp()
        }),
        one_shot("hat closed", 0.07, |t, noise| {
            noise.bright() * (-t * 70.0).exp()
        }),
        one_shot("hat open", 0.45, |t, noise| {
            noise.bright() * (-t * 9.0).exp()
        }),
        one_shot("clap", 0.25, |t, noise| {
            // Three quick hands and then the room.
            let hands = if t < 0.03 {
                (-(t % 0.01) * 250.0).exp()
            } else {
                0.0
            };
            let room = if t < 0.03 {
                0.0
            } else {
                (-(t - 0.03) * 22.0).exp()
            };
            noise.white() * (hands + room)
        }),
        one_shot("tom", 0.4, |t, _| {
            let sweep = 95.0 * t + 2.5 * (1.0 - (-t * 18.0).exp());
            (TAU * sweep).sin() * (-t * 8.0).exp()
        }),
        one_shot("crash", 1.4, |t, noise| noise.bright() * (-t * 3.0).exp()),
        // Period of 64: an octave below the drawn waves.
        sustained("bass", 64, 40, |t, phase| {
            harmonics(phase, 24, |k| {
                (-k * (0.02 + 0.2 * (1.0 - (-t * 9.0).exp()))).exp() / k
            })
        }),
        one_shot("pluck", 1.4, |t, _| {
            let phase = t * RATE / 32.0;
            harmonics(phase, 15, |k| {
                // Plucked at a fifth of the string; high harmonics die first.
                (k * TAU / 10.0).sin() / k * (-t * (1.5 + k * 1.6)).exp()
            })
        }),
        sustained("organ", 32, 1, |_, phase| {
            [(1.0, 1.0), (2.0, 0.7), (3.0, 0.5), (4.0, 0.35), (8.0, 0.2)]
                .iter()
                .map(|(k, level)| level * (TAU * phase * k).sin())
                .sum()
        }),
        one_shot("bell", 1.6, |t, _| {
            let pitch = RATE / 32.0;
            let ring = (TAU * pitch * 3.5 * t).sin() * 2.2 * (-t * 4.0).exp();
            (TAU * pitch * t + ring).sin() * (-t * 3.0).exp()
        }),
        strings(),
    ]
}

/// A sound that plays once. The formula gets the time in seconds.
fn one_shot(name: &str, seconds: f32, mut wave: impl FnMut(f32, &mut Noise) -> f32) -> Sample {
    let len = (seconds * RATE) as usize & !1;
    let mut noise = Noise::new();
    let values = (0..len)
        .map(|index| {
            let fade = (len - 1 - index).min(FADE) as f32 / FADE as f32;
            wave(index as f32 / RATE, &mut noise) * fade
        })
        .collect();
    sample(name, values, 0)
}

/// A sound held for as long as the note: `periods` of attack, the last of them repeated. Time
/// stands still within a period, so the repeated one has no seam.
fn sustained(name: &str, period: usize, periods: usize, wave: impl Fn(f32, f32) -> f32) -> Sample {
    let values = (0..period * periods)
        .map(|index| {
            let time = (index / period * period) as f32 / RATE;
            wave(time, (index % period) as f32 / period as f32)
        })
        .collect();
    sample(name, values, period)
}

/// Three slightly detuned voices. Each fits the loop a whole number of times.
fn strings() -> Sample {
    const LEN: usize = 8192;
    let values = (0..LEN)
        .map(|index| {
            let place = index as f32 / LEN as f32;
            [(254.0, 0.0), (256.0, 0.3), (259.0, 0.7)]
                .iter()
                .map(|(cycles, shift)| harmonics(place * cycles + shift, 12, |k| 1.0 / k.powf(1.3)))
                .sum()
        })
        .collect();
    sample("strings", values, LEN)
}

fn harmonics(phase: f32, count: u8, level: impl Fn(f32) -> f32) -> f32 {
    let phase = phase.fract();
    (1..=count)
        .map(f32::from)
        .map(|k| level(k) * (TAU * phase * k).sin())
        .sum()
}

/// Brings the loudest value to the peak. The last `loop_len` values repeat.
pub fn sample(name: &str, values: Vec<f32>, loop_len: usize) -> Sample {
    let loudest = values.iter().fold(0.0_f32, |peak, v| peak.max(v.abs()));
    let gain = PEAK / loudest.max(f32::EPSILON);
    let data: Vec<i8> = values.iter().map(|v| (v * gain).round() as i8).collect();
    Sample {
        name: name.to_owned(),
        loop_start: values.len() - loop_len,
        loop_len,
        data: data.into(),
        volume: MAX_VOLUME,
        ..Sample::default()
    }
}

/// The same noise every time, so the sounds never change between versions of a song.
pub struct Noise {
    state: u32,
    last: f32,
}

impl Noise {
    pub fn new() -> Self {
        Self {
            state: 0x9E37_79B9,
            last: 0.0,
        }
    }

    pub fn white(&mut self) -> f32 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 17;
        self.state ^= self.state << 5;
        self.state as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    /// Without the low part: a hiss like metal.
    fn bright(&mut self) -> f32 {
        let white = self.white();
        let bright = white - self.last;
        self.last = white;
        bright
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::module::{Data, Kind};

    fn values(sound: &Sample) -> &[i8] {
        match &sound.data {
            Data::Eight(values) => values,
            Data::Sixteen(_) => &[],
        }
    }

    #[test]
    fn every_sound_is_loud_named_and_fits_the_format() {
        for sound in sounds() {
            let name = &sound.name;
            let peak = values(&sound).iter().map(|v| v.unsigned_abs()).max();
            assert_eq!(peak, Some(PEAK as u8), "{name}");
            let mut fixed = sound.clone();
            fixed.fix_loop(Kind::Mod);
            assert_eq!(fixed, sound, "{name}");
            assert!(sound.data.len().is_multiple_of(2) && !name.is_empty());
        }
    }

    #[test]
    fn single_sounds_end_in_silence() {
        for sound in sounds().iter().filter(|sound| sound.loop_len == 0) {
            assert_eq!(values(sound).last(), Some(&0), "{}", sound.name);
        }
    }

    #[test]
    fn loops_have_no_seam() {
        for sound in sounds().iter().filter(|sound| sound.loop_len > 0) {
            let steps = |data: &[i8]| {
                data.windows(2)
                    .map(|w| i32::from(w[1]).abs_diff(i32::from(w[0])))
                    .max()
            };
            let data = values(sound);
            let last = data[data.len() - 1];
            let seam = i32::from(last).abs_diff(i32::from(data[sound.loop_start]));
            let body = steps(&data[sound.loop_start..]);
            assert!(Some(seam) <= body, "{}: {seam} over {body:?}", sound.name);
        }
    }
}

//! A sound made from a few settings instead of a recording: a wave mixed with noise, its pitch
//! falling from above at the start, and a volume that rises, falls and may hold.
//!
//! The settings stay with the sample, so the sound can be changed later. Files of other trackers
//! keep only the values it made.

use std::f32::consts::TAU;
use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

use crate::kit::{self, FADE, Noise, RATE};
use crate::module::Sample;
use crate::wave::Shape;

/// The pitch at C-2 with no change: that of the drawn waves of 32 values.
const BASE: f32 = RATE / 32.0;
/// A held sound repeats at least this many values: a shorter noise buzzes.
const NOISE_LOOP: usize = 4096;
const TONE_LOOP: usize = 512;
/// The volume has gone this part of its way down when the fall ends.
const FALLEN: f32 = 0.01;
/// So many time constants of the bend pass before a held sound repeats: then it is inaudible.
const BEND_OVER: f32 = 7.0;
/// The name of a new sound in a slot without one.
pub const NAME: &str = "synth";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Wave {
    Sine,
    Triangle,
    Saw,
    Square,
}

impl Wave {
    pub const ALL: [Self; 4] = [Self::Sine, Self::Triangle, Self::Saw, Self::Square];

    /// The drawn wave of the same form, for its picture and name.
    pub fn shape(self) -> Shape {
        match self {
            Self::Sine => Shape::Sine,
            Self::Triangle => Shape::Triangle,
            Self::Saw => Shape::Saw,
            Self::Square => Shape::Square,
        }
    }

    /// The name in files and in the answers of Claude.
    pub fn key(self) -> &'static str {
        match self {
            Self::Sine => "sine",
            Self::Triangle => "triangle",
            Self::Saw => "saw",
            Self::Square => "square",
        }
    }

    fn at(self, phase: f64) -> f32 {
        let phase = phase.fract() as f32;
        match self {
            Self::Sine => (TAU * phase).sin(),
            Self::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
            Self::Saw => 2.0 * phase - 1.0,
            Self::Square => {
                if phase < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Synth {
    pub wave: Wave,
    /// Semitones from C-2.
    pub pitch: i32,
    /// Semitones the sound starts above its pitch.
    pub bend: i32,
    /// How fast the pitch comes down: in this time it goes about two thirds of the way.
    pub bend_ms: i32,
    /// Percent of noise in the mix.
    pub noise: i32,
    pub attack_ms: i32,
    pub decay_ms: i32,
    /// Percent of the volume that stays while the note is held; with zero the sound plays once.
    pub hold: i32,
}

impl Synth {
    /// Brings every setting into its range, as a file from elsewhere may have any numbers.
    pub fn clamped(self) -> Self {
        Setting::ALL.into_iter().fold(self, |synth, setting| {
            setting.with(synth, setting.of(&synth))
        })
    }

    /// The sound itself, as a sample of MOD.
    pub fn render(&self, name: &str) -> Sample {
        let values = |ms: i32| ms as f32 * RATE / 1000.0;
        let (attack, decay) = (values(self.attack_ms), values(self.decay_ms));
        let bend_time = values(self.bend_ms).max(1.0);
        let hold = self.hold as f32 / 100.0;
        let noise_part = self.noise as f32 / 100.0;
        let fall = FALLEN.ln() / decay.max(1.0);
        let level = |at: f32| {
            if at < attack {
                at / attack
            } else {
                hold + (1.0 - hold) * (fall * (at - attack)).exp()
            }
        };
        let mut pitch = BASE * 2_f32.powf(self.pitch as f32 / 12.0);
        let held = self.hold > 0;
        let mut head = attack + decay;
        let mut loop_len = 0;
        if held {
            head = head.max(bend_time * BEND_OVER);
            // A whole number of periods fits the loop exactly, so it has no seam.
            let period = RATE / pitch;
            let least = if self.noise > 0 {
                NOISE_LOOP
            } else {
                TONE_LOOP
            };
            let cycles = (least as f32 / period).ceil().max(1.0);
            loop_len = ((cycles * period).round() as usize + 1) & !1;
            pitch = cycles * RATE / loop_len as f32;
        }
        let head = ((head.ceil() as usize).max(2 * FADE) + 1) & !1;
        let len = head + loop_len;
        let steady = level(head as f32);
        let mut noise = Noise::new();
        let mut phase = 0.0_f64;
        let values = (0..len)
            .map(|index| {
                let at = index as f32;
                let (volume, bend) = if held && index >= head {
                    (steady, 0.0)
                } else {
                    (level(at), self.bend as f32 * (-at / bend_time).exp())
                };
                let fade = if held {
                    1.0
                } else {
                    (len - 1 - index).min(FADE) as f32 / FADE as f32
                };
                let tone = self.wave.at(phase);
                let step = pitch * 2_f32.powf(bend / 12.0) / RATE;
                phase = (phase + f64::from(step)).fract();
                volume * fade * (tone * (1.0 - noise_part) + noise.white() * noise_part)
            })
            .collect();
        kit::sample(name, values, loop_len)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Semitones,
    Milliseconds,
    Percent,
}

/// One number of the sound, for its slider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Pitch,
    Bend,
    BendTime,
    Noise,
    Attack,
    Decay,
    Hold,
}

impl Setting {
    pub const ALL: [Self; 7] = [
        Self::Pitch,
        Self::Bend,
        Self::BendTime,
        Self::Noise,
        Self::Attack,
        Self::Decay,
        Self::Hold,
    ];

    pub fn range(self) -> RangeInclusive<i32> {
        match self {
            Self::Pitch => -24..=24,
            Self::Bend => 0..=48,
            Self::BendTime => 5..=500,
            Self::Noise | Self::Hold => 0..=100,
            Self::Attack => 0..=1000,
            Self::Decay => 10..=3000,
        }
    }

    pub fn unit(self) -> Unit {
        match self {
            Self::Pitch | Self::Bend => Unit::Semitones,
            Self::BendTime | Self::Attack | Self::Decay => Unit::Milliseconds,
            Self::Noise | Self::Hold => Unit::Percent,
        }
    }

    /// The name in files and in the answers of Claude.
    pub fn key(self) -> &'static str {
        match self {
            Self::Pitch => "pitch",
            Self::Bend => "bend",
            Self::BendTime => "bend_ms",
            Self::Noise => "noise",
            Self::Attack => "attack_ms",
            Self::Decay => "decay_ms",
            Self::Hold => "hold",
        }
    }

    pub fn of(self, synth: &Synth) -> i32 {
        match self {
            Self::Pitch => synth.pitch,
            Self::Bend => synth.bend,
            Self::BendTime => synth.bend_ms,
            Self::Noise => synth.noise,
            Self::Attack => synth.attack_ms,
            Self::Decay => synth.decay_ms,
            Self::Hold => synth.hold,
        }
    }

    fn place(self, synth: &mut Synth) -> &mut i32 {
        match self {
            Self::Pitch => &mut synth.pitch,
            Self::Bend => &mut synth.bend,
            Self::BendTime => &mut synth.bend_ms,
            Self::Noise => &mut synth.noise,
            Self::Attack => &mut synth.attack_ms,
            Self::Decay => &mut synth.decay_ms,
            Self::Hold => &mut synth.hold,
        }
    }

    /// The value is brought into the range.
    pub fn with(self, mut synth: Synth, value: i32) -> Synth {
        let range = self.range();
        *self.place(&mut synth) = value.clamp(*range.start(), *range.end());
        synth
    }

    /// Where the value is along the slider, from 0 to 1. Short times need finer steps, so they
    /// take more of its way.
    pub fn part(self, value: i32) -> f32 {
        let range = self.range();
        let part = (value - range.start()) as f32 / (range.end() - range.start()) as f32;
        if self.unit() == Unit::Milliseconds {
            part.clamp(0.0, 1.0).sqrt()
        } else {
            part.clamp(0.0, 1.0)
        }
    }

    pub fn at_part(self, part: f32) -> i32 {
        let range = self.range();
        let part = part.clamp(0.0, 1.0);
        let part = if self.unit() == Unit::Milliseconds {
            part * part
        } else {
            part
        };
        let span = (range.end() - range.start()) as f32;
        range.start() + (part * span).round() as i32
    }
}

/// A starting point for the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Kick,
    Snare,
    Hat,
    Tom,
    Bass,
    Pluck,
    Lead,
    Pad,
}

impl Preset {
    pub const ALL: [Self; 8] = [
        Self::Kick,
        Self::Snare,
        Self::Hat,
        Self::Tom,
        Self::Bass,
        Self::Pluck,
        Self::Lead,
        Self::Pad,
    ];

    /// The name of the sample it makes.
    pub fn name(self) -> &'static str {
        match self {
            Self::Kick => "kick",
            Self::Snare => "snare",
            Self::Hat => "hat",
            Self::Tom => "tom",
            Self::Bass => "bass",
            Self::Pluck => "pluck",
            Self::Lead => "lead",
            Self::Pad => "pad",
        }
    }

    pub fn synth(self) -> Synth {
        let sound = |wave, pitch, bend, bend_ms, noise, attack_ms, decay_ms, hold| Synth {
            wave,
            pitch,
            bend,
            bend_ms,
            noise,
            attack_ms,
            decay_ms,
            hold,
        };
        match self {
            Self::Kick => sound(Wave::Sine, -24, 24, 30, 0, 0, 350, 0),
            Self::Snare => sound(Wave::Triangle, -7, 7, 20, 70, 0, 250, 0),
            Self::Hat => sound(Wave::Square, 0, 0, 5, 100, 0, 80, 0),
            Self::Tom => sound(Wave::Sine, -14, 12, 60, 5, 0, 400, 0),
            Self::Bass => sound(Wave::Saw, -12, 0, 5, 0, 5, 300, 60),
            Self::Pluck => sound(Wave::Saw, 0, 1, 15, 5, 0, 700, 0),
            Self::Lead => sound(Wave::Square, 0, 0, 5, 0, 10, 200, 80),
            Self::Pad => sound(Wave::Triangle, 0, 0, 5, 0, 600, 1000, 70),
        }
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
    fn every_preset_is_loud_and_fits_the_format() {
        for preset in Preset::ALL {
            let sound = preset.synth().render(preset.name());
            let peak = values(&sound).iter().map(|v| v.unsigned_abs()).max();
            assert!(peak >= Some(120), "{preset:?}");
            let mut fixed = sound.clone();
            fixed.fix_loop(Kind::Mod);
            assert_eq!(fixed, sound, "{preset:?}");
            assert_eq!(preset.synth().clamped(), preset.synth(), "{preset:?}");
        }
    }

    #[test]
    fn single_sounds_end_in_silence_and_held_ones_have_no_seam() {
        for preset in Preset::ALL {
            let sound = preset.synth().render(preset.name());
            let data = values(&sound);
            if sound.loop_len == 0 {
                assert_eq!(data.last(), Some(&0), "{preset:?}");
                continue;
            }
            let steps = data[sound.loop_start..]
                .windows(2)
                .map(|w| i32::from(w[1]).abs_diff(i32::from(w[0])))
                .max();
            let last = data[data.len() - 1];
            let seam = i32::from(last).abs_diff(i32::from(data[sound.loop_start]));
            assert!(Some(seam) <= steps, "{preset:?}: {seam} over {steps:?}");
        }
    }

    #[test]
    fn the_longest_sound_fits_a_mod() {
        let mut synth = Preset::Pad.synth();
        for setting in Setting::ALL {
            synth = setting.with(synth, *setting.range().end());
        }
        assert!(synth.render(NAME).data.bytes() <= 131_070);
    }

    #[test]
    fn names_are_those_of_files() {
        for wave in Wave::ALL {
            let written = serde_json::to_value(wave).ok();
            assert_eq!(written.as_ref().and_then(|v| v.as_str()), Some(wave.key()));
        }
        let synth = Preset::Snare.synth();
        let written = serde_json::to_value(synth).ok();
        for setting in Setting::ALL {
            let value = written.as_ref().and_then(|v| v[setting.key()].as_i64());
            assert_eq!(value, Some(i64::from(setting.of(&synth))), "{setting:?}");
        }
    }

    #[test]
    fn sliders_reach_both_ends_and_numbers_stay_in_range() {
        for setting in Setting::ALL {
            let range = setting.range();
            assert_eq!(setting.at_part(0.0), *range.start());
            assert_eq!(setting.at_part(1.0), *range.end());
            for value in [*range.start(), *range.end()] {
                assert_eq!(setting.at_part(setting.part(value)), value);
            }
        }
        let wild = Setting::Decay.with(Preset::Kick.synth(), 1_000_000);
        assert_eq!(wild.decay_ms, 3000);
        let read = Synth {
            pitch: -99,
            ..Preset::Kick.synth()
        };
        assert_eq!(read.clamped().pitch, -24);
    }
}

//! Carries notes and samples from one format into another, as closely as it can write them.
//! XM is in the middle: whatever the others know, it has something like it.

use crate::module::{
    CENTRE, Cell, Extra, KEY_CUT, KEY_FADE, KEY_OFF, KEYS, Kind, Loop, MIDDLE_RATE, MOD_FIRST,
    Note, Sample, semitone_of,
};

/// Bytes of a MOD sample: its length is 16 bits of words.
const MOD_SAMPLE_LEN: usize = 0xFFFF * 2;

/// The number of an effect of S3M and IT.
const fn letter(name: char) -> u8 {
    name as u8 - b'A' + 1
}

/// Effects of XM and MOD next to those of S3M and IT whose value means the same.
const SAME: [(u8, char); 14] = [
    (0x1, 'F'),
    (0x2, 'E'),
    (0x3, 'G'),
    (0x4, 'H'),
    (0x5, 'L'),
    (0x6, 'K'),
    (0x7, 'R'),
    (0x9, 'O'),
    (0xA, 'D'),
    (0xB, 'B'),
    (16, 'V'),
    (17, 'W'),
    (27, 'Q'),
    (29, 'I'),
];
/// The same for effects with a number inside: `Exy` and `Sxy`.
const SAME_INSIDE: [(u8, u8); 9] = [
    (0x3, 0x1),
    (0x4, 0x3),
    (0x5, 0x2),
    (0x6, 0xB),
    (0x7, 0x4),
    (0x8, 0x8),
    (0xC, 0xC),
    (0xD, 0xD),
    (0xE, 0xE),
];

impl Cell {
    pub fn converted(self, from: Kind, to: Kind) -> Self {
        if from.is_like(to) {
            return self;
        }
        let mut cell = match from {
            Kind::Mod => from_mod(self),
            Kind::Xm { .. } => self,
            Kind::S3m | Kind::It { .. } => from_letters(self, from),
        };
        cell = match to {
            Kind::Mod => to_mod(cell),
            Kind::Xm { .. } => cell,
            Kind::S3m | Kind::It { .. } => to_letters(cell, to),
        };
        if usize::from(cell.sample) > to.max_sounds() {
            cell.sample = 0;
        }
        cell
    }
}

fn from_mod(mut cell: Cell) -> Cell {
    if cell.period > 0 {
        let key = i32::from(MOD_FIRST) + semitone_of(cell.period);
        cell.key = key.clamp(1, KEYS as i32) as u8;
    }
    cell.period = 0;
    cell
}

fn to_mod(from: Cell) -> Cell {
    let mut cell = Cell {
        key: 0,
        volume: 0,
        ..from
    };
    if let Some(note) = Note::from_key(usize::from(from.key)) {
        cell.period = note.period();
    }
    if cell.effect > 0xF {
        (cell.effect, cell.param) = (0, 0);
    }
    if !cell.has_effect() {
        if from.key == KEY_OFF {
            (cell.effect, cell.param) = (0xC, 0);
        } else if (0x10..=0x50).contains(&from.volume) {
            (cell.effect, cell.param) = (0xC, from.volume - 0x10);
        }
    }
    cell
}

/// Moves the key so that the middle C stays the middle C.
fn moved(key: u8, from: Kind, to: Kind) -> u8 {
    if Note::from_key(usize::from(key)).is_none() {
        return key;
    }
    let mut moved = i32::from(key) + i32::from(to.middle()) - i32::from(from.middle());
    while moved < 1 {
        moved += 12;
    }
    while moved > to.keys() as i32 {
        moved -= 12;
    }
    moved as u8
}

fn to_letters(from: Cell, to: Kind) -> Cell {
    let xm = Kind::Xm { linear: true };
    let it = to.is_it();
    let mut cell = Cell {
        key: match from.key {
            KEY_OFF if !it => KEY_CUT,
            key => moved(key, xm, to),
        },
        volume: 0,
        effect: 0,
        param: 0,
        ..from
    };
    let value = from.volume & 0xF;
    // The column holds one more than the file.
    cell.volume = match from.volume >> 4 {
        1..=5 => from.volume - 0x10 + 1,
        0xC => 128 + value * 4 + value / 4 + 1,
        0x6 if it => 95 + value.min(9) + 1,
        0x7 if it => 85 + value.min(9) + 1,
        0x8 if it => 75 + value.min(9) + 1,
        0x9 if it => 65 + value.min(9) + 1,
        0xB if it => 203 + value.min(9) + 1,
        0xF if it => 193 + value.min(9) + 1,
        _ => 0,
    };
    if !it && cell.volume > 65 {
        cell.volume = 0;
    }
    let param = from.param;
    let (high, low) = (param >> 4, param & 0xF);
    let mut set = |name: char, param: u8| (cell.effect, cell.param) = (letter(name), param);
    match from.effect {
        0x0 if param > 0 => set('J', param),
        0x8 if it => set('X', param),
        0x8 => set('X', param / 2),
        0xC => cell.volume = param.min(64) + 1,
        // The row is decimal everywhere but in IT.
        0xD => set('C', if it { high * 10 + low } else { param }),
        0xE => match high {
            0x1 => set('F', 0xF0 | low),
            0x2 => set('E', 0xF0 | low),
            0x9 => set('Q', low),
            0xA => set('D', low << 4 | 0xF),
            0xB => set('D', 0xF0 | low),
            _ => {
                if let Some((_, inside)) = SAME_INSIDE.iter().find(|(inside, _)| *inside == high) {
                    set('S', inside << 4 | low);
                }
            }
        },
        0xF if param < 0x20 => set('A', param),
        0xF => set('T', param),
        // The whole volume of IT is twice as fine.
        16 if it => set('V', param.min(64) * 2),
        // P slides the other way round.
        25 if it => set('P', low << 4 | high),
        33 if high == 1 => set('F', 0xE0 | low),
        33 if high == 2 => set('E', 0xE0 | low),
        other => {
            if let Some((_, name)) = SAME.iter().find(|(number, _)| *number == other) {
                set(*name, param);
            }
        }
    }
    cell
}

fn from_letters(from: Cell, kind: Kind) -> Cell {
    let it = kind.is_it();
    let mut cell = Cell {
        key: match from.key {
            KEY_CUT | KEY_FADE => KEY_OFF,
            key => moved(key, kind, Kind::Xm { linear: true }),
        },
        volume: 0,
        effect: 0,
        param: 0,
        ..from
    };
    cell.volume = match from.volume {
        0 => 0,
        raw => match raw - 1 {
            volume @ 0..=64 => 0x10 + volume,
            by @ 65..=74 => 0x90 | (by - 65),
            by @ 75..=84 => 0x80 | (by - 75),
            by @ 85..=94 => 0x70 | (by - 85),
            by @ 95..=104 => 0x60 | (by - 95),
            panning @ 128..=192 => 0xC0 | ((panning - 128) / 4).min(15),
            by @ 193..=202 => 0xF0 | (by - 193),
            by @ 203..=212 => 0xB0 | (by - 203),
            _ => 0,
        },
    };
    let param = from.param;
    let (high, low) = (param >> 4, param & 0xF);
    let mut set = |effect: u8, param: u8| (cell.effect, cell.param) = (effect, param);
    match char::from((b'A' - 1).saturating_add(from.effect)) {
        'A' => set(0xF, param.min(0x1F)),
        'C' if it => set(0xD, ((param / 10) << 4) | (param % 10)),
        'C' => set(0xD, param),
        'D' if low == 0xF && high > 0 => set(0xE, 0xA0 | high),
        'D' if high == 0xF && low > 0 => set(0xE, 0xB0 | low),
        'E' if high == 0xF => set(0xE, 0x20 | low),
        'E' if high == 0xE => set(33, 0x20 | low),
        'F' if high == 0xF => set(0xE, 0x10 | low),
        'F' if high == 0xE => set(33, 0x10 | low),
        'J' => set(0x0, param),
        'P' if it => set(25, low << 4 | high),
        'S' => {
            if let Some((inside, _)) = SAME_INSIDE.iter().find(|(_, inside)| *inside == high) {
                set(0xE, inside << 4 | low);
            }
        }
        'T' if param >= 0x20 => set(0xF, param),
        'V' if it => set(16, param / 2),
        'X' if it => set(0x8, param),
        'X' => set(0x8, param.saturating_mul(2)),
        name => {
            if let Some((number, _)) = SAME.iter().find(|(_, same)| *same == name) {
                set(*number, param);
            }
        }
    }
    cell
}

impl Sample {
    /// The same sound for a song of another format.
    pub fn converted(&self, from: Kind, to: Kind) -> Self {
        let mut sample = if from.is_like(to) {
            self.clone()
        } else {
            let middle = match from {
                Kind::Mod => Self {
                    finetune: self.finetune * 16,
                    ..self.clone()
                },
                Kind::Xm { .. } => self.clone(),
                Kind::S3m | Kind::It { .. } => self.tuned(),
            };
            match to {
                Kind::Mod => middle.reduced(),
                Kind::Xm { .. } => middle,
                Kind::S3m => Self {
                    ping_pong: false,
                    ..middle.unfolded_loop().rated()
                },
                Kind::It { .. } => middle.rated(),
            }
        };
        sample.name = sample.name.chars().take(to.name_len()).collect();
        sample
    }

    /// From a rate to semitones, and without what only IT has.
    fn tuned(&self) -> Self {
        let semitones = 12.0 * (f64::from(self.rate.max(1)) / f64::from(MIDDLE_RATE)).log2();
        let relative = semitones.round().clamp(-96.0, 95.0);
        let volume = u16::from(self.volume) * u16::from(self.extra.volume) / 64;
        Self {
            relative: relative as i8,
            finetune: ((semitones - relative) * 128.0)
                .round()
                .clamp(-128.0, 127.0) as i8,
            volume: volume as u8,
            panning: if self.extra.pans {
                self.panning
            } else {
                CENTRE
            },
            rate: MIDDLE_RATE,
            extra: Extra::default(),
            ..self.clone()
        }
    }

    fn rated(self) -> Self {
        let semitones = f64::from(self.relative) + f64::from(self.finetune) / 128.0;
        Self {
            rate: (f64::from(MIDDLE_RATE) * 2f64.powf(semitones / 12.0)).round() as u32,
            relative: 0,
            finetune: 0,
            extra: Extra {
                pans: self.panning != CENTRE,
                ..Extra::default()
            },
            ..self
        }
    }

    /// Writes out the way back of a loop that goes there and back.
    fn unfolded_loop(self) -> Self {
        let repeated = self.main_loop();
        if !repeated.ping_pong {
            return self;
        }
        let len = repeated.start + repeated.cycle();
        let values: Vec<i16> = (0..len)
            .map(|index| (self.between(index as f64, &repeated) * 32767.0) as i16)
            .collect();
        Self {
            data: values.into(),
            loop_len: repeated.cycle(),
            ping_pong: false,
            ..self
        }
    }

    /// MOD knows neither relative notes nor loops that go back, so both go into the data.
    fn reduced(&self) -> Self {
        let repeated = self.main_loop();
        let cycle = repeated.cycle();
        let len = if cycle > 0 {
            self.loop_start + cycle
        } else {
            self.data.len()
        };
        let semitones = f64::from(self.relative) + f64::from(self.finetune) / 128.0;
        let mut pace = 2f64.powf(semitones / 12.0);
        // A longer sample than MOD can hold is better lower in quality than cut.
        let shortest = len as f64 / MOD_SAMPLE_LEN as f64;
        let wanted = pace;
        pace = pace.max(shortest);
        if cycle > 0 {
            // The loop has to be a whole even number of values, or the pitch would drift.
            let fitted = ((cycle as f64 / pace / 2.0).round().max(2.0)) * 2.0;
            pace = cycle as f64 / fitted;
        }
        let start = (self.loop_start as f64 / pace / 2.0).floor() as usize * 2;
        let loop_len = (cycle as f64 / pace).round() as usize;
        let count = if cycle > 0 {
            start + loop_len
        } else {
            (len as f64 / pace) as usize & !1
        };
        // The data may begin a little later than it did, so that the loop starts on a word.
        let skipped = if cycle > 0 {
            self.loop_start as f64 - start as f64 * pace
        } else {
            0.0
        };
        let values: Vec<i8> = (0..count.min(MOD_SAMPLE_LEN))
            .map(|index| {
                let from = skipped + index as f64 * pace;
                (average(self, from, pace, &repeated) * 127.0).round() as i8
            })
            .collect();
        let rest = 12.0 * (wanted / pace).log2();
        let mut sample = Self {
            name: self.name.clone(),
            data: values.into(),
            finetune: (rest * 8.0).round().clamp(-8.0, 7.0) as i8,
            volume: self.volume,
            loop_start: start,
            loop_len,
            ..Self::default()
        };
        sample.fix_loop(Kind::Mod);
        sample
    }
}

/// The mean over `width` values, so that a faster pace does not turn treble into noise.
fn average(sample: &Sample, from: f64, width: f64, repeated: &Loop) -> f32 {
    let steps = (width.ceil() as usize).max(1);
    let sum: f32 = (0..steps)
        .map(|step| sample.between(from + width * step as f64 / steps as f64, repeated))
        .sum();
    sum / steps as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_keep_their_pitch_between_formats() {
        let xm = Kind::Xm { linear: true };
        let cell = Cell {
            period: 428,
            sample: 3,
            ..Cell::default()
        };
        let there = cell.converted(Kind::Mod, xm);
        assert_eq!(there.note_name().as_deref(), Some("C-4"));
        assert_eq!(there.converted(xm, Kind::Mod), cell);
        let off = Cell {
            key: KEY_OFF,
            ..Cell::default()
        };
        let cut = off.converted(xm, Kind::Mod);
        assert_eq!((cut.effect, cut.param, cut.key), (0xC, 0, 0));
    }

    #[test]
    fn a_sample_for_mod_is_resampled_to_its_natural_pitch() {
        let values: Vec<i16> = (0..256u16)
            .map(|i| ((f32::from(i) / 64.0 * std::f32::consts::TAU).sin() * 30_000.0) as i16)
            .collect();
        let sample = Sample {
            data: values.into(),
            volume: 50,
            loop_start: 64,
            loop_len: 192,
            relative: 12,
            ..Sample::default()
        };
        let made = sample.converted(Kind::Xm { linear: true }, Kind::Mod);
        // An octave up is half as long.
        assert_eq!((made.loop_start, made.loop_len), (32, 96));
        assert_eq!((made.data.len(), made.finetune, made.relative), (128, 0, 0));
        assert!((made.data.at(8) - 0.9).abs() < 0.05, "{}", made.data.at(8));
    }

    #[test]
    fn a_loop_that_goes_back_is_written_out() {
        let sample = Sample {
            data: vec![0i8, 10, 20, 30].into(),
            loop_len: 4,
            ping_pong: true,
            ..Sample::default()
        };
        let made = sample.converted(Kind::Xm { linear: true }, Kind::Mod);
        assert_eq!(
            (made.loop_len, made.data.len(), made.ping_pong),
            (8, 8, false)
        );
        assert!((made.data.at(4) - made.data.at(3)).abs() < 0.01);
    }

    #[test]
    fn effects_keep_their_meaning_between_digits_and_letters() {
        let xm = Kind::Xm { linear: true };
        let it = Kind::It { linear: true };
        let cell = |effect, param| Cell {
            key: 49,
            effect,
            param,
            ..Cell::default()
        };
        for (effect, param, name, there) in [
            (0x0, 0x37, 'J', 0x37),
            (0x3, 0x10, 'G', 0x10),
            (0xD, 0x12, 'C', 12),
            (0xE, 0xA3, 'D', 0x3F),
            (0xE, 0x15, 'F', 0xF5),
            (0xE, 0x62, 'S', 0xB2),
            (0xF, 0x06, 'A', 0x06),
            (0xF, 0x90, 'T', 0x90),
            (25, 0x20, 'P', 0x02),
            (33, 0x21, 'E', 0xE1),
        ] {
            let made = cell(effect, param).converted(xm, it);
            assert_eq!((made.effect, made.param), (letter(name), there), "{name}");
            assert_eq!(made.key, 61);
            assert_eq!(made.converted(it, xm), cell(effect, param), "{name}");
        }
        let volume = cell(0xC, 0x20).converted(xm, Kind::S3m);
        assert_eq!((volume.volume, volume.effect, volume.key), (33, 0, 49));
        assert_eq!(volume.converted(Kind::S3m, it).volume, 33);
    }

    #[test]
    fn the_rate_of_a_sample_becomes_semitones_and_back() {
        let it = Kind::It { linear: true };
        let sample = Sample {
            data: vec![1i8, 2, 3, 4].into(),
            rate: 44_100,
            ..Sample::silent()
        };
        let tuned = sample.converted(it, Kind::Xm { linear: true });
        assert_eq!((tuned.relative, tuned.rate), (29, MIDDLE_RATE));
        let back = tuned.converted(Kind::Xm { linear: true }, it);
        assert!(back.rate.abs_diff(44_100) < 20, "{}", back.rate);
    }
}

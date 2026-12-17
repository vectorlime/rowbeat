//! A channel of an XM song, the way FastTracker II plays it.
//!
//! Periods are in FastTracker's units: 64 to a semitone when slides are linear, four times the
//! Amiga's otherwise. Smaller periods are higher notes.

use std::f32::consts::PI;

use super::{Voice, Wobble, height, recall, retriggered, semitones_lower, up_or_down};
use crate::module::{
    Cell, Envelope, Instrument, KEY_OFF, KEYS, Kind, MAX_VOLUME, Module, Note, Sample, Vibrato,
};

/// Samples per second at C-4 without tuning.
const C4_RATE: f64 = 8363.0;
const C4_KEY: f64 = 49.0;
const LINEAR_C4: f64 = 4608.0;
const LINEAR_OCTAVE: f64 = 768.0;
const LINEAR_SEMITONE: f64 = 64.0;
const AMIGA_C4: f64 = 1712.0;
const LONGEST_PERIOD: f64 = 31_999.0;
/// Ten octaves with the relative note.
const HIGHEST_KEY: i32 = 119;
const FULL_FADE: i32 = 32_768;
/// A new level is reached, and a cut note dies, in this many seconds; at once it would click.
const RAMP: f32 = 0.004;

/// Values per second for a key of the sample.
pub(super) fn key_rate(kind: Kind, sample: &Sample, note: Note) -> Option<f64> {
    Some(rate_of(kind, key_period(kind, sample, note.key())?))
}

fn key_period(kind: Kind, sample: &Sample, key: u8) -> Option<f64> {
    let real = i32::from(key) + i32::from(sample.relative);
    if !(1..=HIGHEST_KEY).contains(&real) {
        return None;
    }
    let above = f64::from(real) - C4_KEY + f64::from(sample.finetune) / 128.0;
    Some(match kind {
        Kind::Xm { linear: true } => LINEAR_C4 - above * LINEAR_SEMITONE,
        _ => semitones_lower(AMIGA_C4, above),
    })
}

fn rate_of(kind: Kind, period: f64) -> f64 {
    match kind {
        Kind::Xm { linear: true } => C4_RATE * 2f64.powf((LINEAR_C4 - period) / LINEAR_OCTAVE),
        _ => C4_RATE * AMIGA_C4 / period.max(1.0),
    }
}

/// What effects without a value repeat.
#[derive(Clone, Copy, Default)]
struct Memory {
    up: u8,
    down: u8,
    fine_up: u8,
    fine_down: u8,
    finest_up: u8,
    finest_down: u8,
    volume: u8,
    louder: u8,
    quieter: u8,
    global: u8,
    pan: u8,
    retrigger: u8,
    tremor: u8,
    offset: u8,
}

/// A cut note that still dies away.
#[derive(Clone, Copy)]
struct Ghost {
    voice: Voice,
    step: f64,
    level: [f32; 2],
}

#[derive(Clone, Copy, Default)]
pub(super) struct Channel {
    cell: Cell,
    instrument: Option<usize>,
    pub(super) voice: Voice,
    ghost: Option<Ghost>,
    pub(super) volume: i32,
    pan: i32,
    /// Zero until the first note.
    pub(super) period: f64,
    target: f64,
    slide_speed: f64,
    glissando: bool,
    /// What arpeggio and vibrato add to the period this tick.
    bend: f64,
    /// What tremolo adds to the volume this tick.
    swell: i32,
    vibrato: Wobble,
    tremolo: Wobble,
    memory: Memory,
    key_on: bool,
    fade: i32,
    volume_at: u16,
    panning_at: u16,
    auto_at: u8,
    auto_ticks: u32,
    retrigger_count: u8,
    tremor_count: u8,
    tremor_silent: bool,
    step: f64,
    /// Not heard yet: takes its level at once, because an attack must not be smoothed.
    fresh: bool,
    level: [f32; 2],
    goal: [f32; 2],
}

impl Channel {
    pub(super) fn new() -> Self {
        Self {
            pan: 128,
            fade: FULL_FADE,
            ..Self::default()
        }
    }

    pub(super) fn start_row(&mut self, cell: Cell, module: &Module, global: &mut i32) {
        let same_wobble = |effect: u8| matches!(effect, 0x4 | 0x6);
        if !(same_wobble(self.cell.effect) && same_wobble(cell.effect)) {
            self.bend = 0.0;
        }
        self.swell = 0;
        self.cell = cell;
        if cell.effect != 29 {
            self.tremor_silent = false;
        }
        let delayed = cell.effect == 0xE && cell.param >> 4 == 0xD && cell.param & 0xF > 0;
        if !delayed {
            self.strike(module);
            self.start_volume_column();
        }
        self.start_effect(module, global);
    }

    fn slides_to_note(&self) -> bool {
        self.cell.volume >> 4 == 0xF || matches!(self.cell.effect, 0x3 | 0x5)
    }

    /// The note and the instrument of the cell.
    fn strike(&mut self, module: &Module) {
        let cell = self.cell;
        if cell.volume >> 4 == 0xF && cell.volume & 0xF > 0 {
            self.slide_speed = f64::from(cell.volume & 0xF) * 64.0;
        } else if cell.effect == 0x3 && cell.param > 0 {
            self.slide_speed = f64::from(cell.param) * 4.0;
        }
        if cell.sample > 0 {
            self.instrument = Some(usize::from(cell.sample) - 1);
        }
        if cell.key == KEY_OFF {
            self.let_go(module);
        } else if let Some(note) = Note::from_key(usize::from(cell.key)) {
            if self.slides_to_note() && self.voice.active {
                let sample = module.samples.get(self.voice.sample);
                if let Some(period) = sample.and_then(|s| key_period(module.kind, s, note.key())) {
                    self.target = period;
                }
            } else {
                self.trigger(module, note);
            }
        }
        if cell.sample > 0 {
            if let Some(sample) = module.samples.get(self.voice.sample) {
                self.volume = i32::from(sample.volume);
                self.pan = i32::from(sample.panning);
            }
            if cell.key != KEY_OFF {
                self.restart_envelopes();
            }
        }
    }

    fn trigger(&mut self, module: &Module, note: Note) {
        let index = self
            .instrument
            .and_then(|index| module.instruments.get(index))
            .and_then(|instrument| instrument.voice(note))
            .map(|(sample, _)| sample);
        let Some((index, sample)) = index.and_then(|i| Some((i, module.samples.get(i)?))) else {
            self.cut();
            return;
        };
        let Some(mut period) = key_period(module.kind, sample, note.key()) else {
            return;
        };
        if self.cell.effect == 0xE && self.cell.param >> 4 == 0x5 {
            let finetune = i16::from(self.cell.param & 0xF) * 16 - 128;
            let tuned = Sample {
                finetune: finetune as i8,
                relative: sample.relative,
                ..Sample::default()
            };
            period = key_period(module.kind, &tuned, note.key()).unwrap_or(period);
        }
        self.period = period;
        self.target = period;
        let offset = if self.cell.effect == 0x9 {
            usize::from(recall(&mut self.memory.offset, self.cell.param)) * 256
        } else {
            0
        };
        self.restart(index, offset);
        self.voice.active = offset < sample.data.len();
    }

    fn restart(&mut self, sample: usize, offset: usize) {
        self.cut();
        self.voice = Voice::start(sample, offset);
        self.fresh = true;
    }

    fn cut(&mut self) {
        if self.voice.active && !self.fresh {
            self.ghost = Some(Ghost {
                voice: self.voice,
                step: self.step,
                level: self.level,
            });
        }
        self.voice.active = false;
    }

    fn restart_envelopes(&mut self) {
        self.vibrato.retrigger();
        self.tremolo.retrigger();
        self.retrigger_count = 0;
        self.tremor_count = 0;
        self.key_on = true;
        self.fade = FULL_FADE;
        self.volume_at = 0;
        self.panning_at = 0;
        self.auto_at = 0;
        self.auto_ticks = 0;
    }

    fn let_go(&mut self, module: &Module) {
        self.key_on = false;
        let instrument = self.playing(module);
        if !instrument.is_some_and(|i| i.volume.has(Envelope::ON)) {
            self.volume = 0;
        }
    }

    fn playing<'a>(&self, module: &'a Module) -> Option<&'a Instrument> {
        module.instruments.get(self.instrument?)
    }

    fn start_volume_column(&mut self) {
        let value = self.cell.volume & 0xF;
        match self.cell.volume >> 4 {
            1..=5 => self.volume = i32::from(self.cell.volume - 0x10).min(MAX_VOLUME.into()),
            0x8 => self.change_volume(-i32::from(value)),
            0x9 => self.change_volume(i32::from(value)),
            0xA if value > 0 => self.vibrato.speed = value,
            0xB if value > 0 => self.vibrato.depth = value,
            0xC => self.pan = i32::from(value) * 16,
            _ => {}
        }
    }

    fn change_volume(&mut self, change: i32) {
        self.volume = (self.volume + change).clamp(0, MAX_VOLUME.into());
    }

    fn change_pan(&mut self, change: i32) {
        self.pan = (self.pan + change).clamp(0, 255);
    }

    fn slide_period(&mut self, change: i32) {
        if self.period > 0.0 {
            self.period = (self.period + f64::from(change)).clamp(1.0, LONGEST_PERIOD);
        }
    }

    fn slide_to_target(&mut self) {
        self.period = if self.period < self.target {
            (self.period + self.slide_speed).min(self.target)
        } else {
            (self.period - self.slide_speed).max(self.target)
        };
    }

    fn slide_volume(&mut self) {
        let param = recall(&mut self.memory.volume, self.cell.param);
        self.change_volume(up_or_down(param));
    }

    /// What effects do at the start of the row.
    fn start_effect(&mut self, module: &Module, global: &mut i32) {
        let param = self.cell.param;
        let value = param & 0xF;
        match self.cell.effect {
            0x4 => self.vibrato.set(param),
            0x7 => self.tremolo.set(param),
            0x8 => self.pan = param.into(),
            0xC => self.volume = param.min(MAX_VOLUME).into(),
            0xE => match param >> 4 {
                0x1 => {
                    let by = recall(&mut self.memory.fine_up, value);
                    self.slide_period(-i32::from(by) * 4);
                }
                0x2 => {
                    let by = recall(&mut self.memory.fine_down, value);
                    self.slide_period(i32::from(by) * 4);
                }
                0x3 => self.glissando = value > 0,
                0x4 => self.vibrato.waveform = value,
                0x7 => self.tremolo.waveform = value,
                0x8 => self.pan = i32::from(value) * 17,
                0xA => {
                    let by = recall(&mut self.memory.louder, value);
                    self.change_volume(by.into());
                }
                0xB => {
                    let by = recall(&mut self.memory.quieter, value);
                    self.change_volume(-i32::from(by));
                }
                0xC if value == 0 => self.volume = 0,
                _ => {}
            },
            // G
            16 => *global = param.min(MAX_VOLUME).into(),
            // K
            20 if param == 0 => self.let_go(module),
            // L
            21 => {
                self.volume_at = param.into();
                self.panning_at = param.into();
            }
            // R
            27 if self.cell.volume == 0 => self.retrigger(),
            // X
            33 => match param >> 4 {
                0x1 => {
                    let by = recall(&mut self.memory.finest_up, value);
                    self.slide_period(-i32::from(by));
                }
                0x2 => {
                    let by = recall(&mut self.memory.finest_down, value);
                    self.slide_period(i32::from(by));
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// Effects on the ticks between rows; `left` is how many ticks there are to the next row.
    pub(super) fn continue_row(&mut self, tick: u32, left: u32, module: &Module, global: &mut i32) {
        let value = self.cell.volume & 0xF;
        match self.cell.volume >> 4 {
            0x6 => self.change_volume(-i32::from(value)),
            0x7 => self.change_volume(i32::from(value)),
            0xB => self.shake(),
            0xD => self.change_pan(-i32::from(value)),
            0xE => self.change_pan(i32::from(value)),
            0xF => self.slide_to_target(),
            _ => {}
        }
        let param = self.cell.param;
        match self.cell.effect {
            0x0 if param > 0 => {
                let semitones = match left % 3 {
                    0 => 0,
                    1 => param >> 4,
                    _ => param & 0xF,
                };
                self.bend = match module.kind {
                    Kind::Xm { linear: true } => -f64::from(semitones) * LINEAR_SEMITONE,
                    _ => semitones_lower(self.period, semitones.into()) - self.period,
                };
            }
            0x1 => {
                let by = recall(&mut self.memory.up, param);
                self.slide_period(-i32::from(by) * 4);
            }
            0x2 => {
                let by = recall(&mut self.memory.down, param);
                self.slide_period(i32::from(by) * 4);
            }
            0x3 => self.slide_to_target(),
            0x4 => self.shake(),
            0x5 => {
                self.slide_to_target();
                self.slide_volume();
            }
            0x6 => {
                self.shake();
                self.slide_volume();
            }
            0x7 => {
                self.swell = (self.tremolo.value() / 64.0) as i32;
                self.tremolo.advance();
            }
            0xA => self.slide_volume(),
            0xE => {
                let value = u32::from(param & 0xF);
                match param >> 4 {
                    0x9 if value > 0 && tick.is_multiple_of(value) => {
                        self.restart(self.voice.sample, 0);
                    }
                    0xC if tick == value => self.volume = 0,
                    0xD if tick == value => {
                        self.strike(module);
                        self.start_volume_column();
                    }
                    _ => {}
                }
            }
            // H
            17 => {
                let param = recall(&mut self.memory.global, param);
                *global = (*global + up_or_down(param)).clamp(0, MAX_VOLUME.into());
            }
            // K
            20 if tick == u32::from(param) => self.let_go(module),
            // P
            25 => {
                let param = recall(&mut self.memory.pan, param);
                self.change_pan(up_or_down(param));
            }
            27 => self.retrigger(),
            // T
            29 => self.tremble(),
            _ => {}
        }
    }

    fn shake(&mut self) {
        self.bend = f64::from((self.vibrato.value() / 32.0).trunc());
        self.vibrato.advance();
    }

    /// `Rxy`: the note again every y ticks, louder or quieter each time.
    fn retrigger(&mut self) {
        let param = self.cell.param;
        // Both halves are remembered apart.
        let old = self.memory.retrigger;
        let high = if param >> 4 > 0 {
            param & 0xF0
        } else {
            old & 0xF0
        };
        let low = if param & 0xF > 0 {
            param & 0xF
        } else {
            old & 0xF
        };
        self.memory.retrigger = high | low;
        self.retrigger_count = self.retrigger_count.saturating_add(1);
        if low == 0 || self.retrigger_count < low {
            return;
        }
        self.retrigger_count = 0;
        self.volume = retriggered(self.volume, high >> 4);
        if self.voice.active {
            self.restart(self.voice.sample, 0);
        }
    }

    /// `Txy`: heard for x + 1 ticks, silent for y + 1.
    fn tremble(&mut self) {
        let param = recall(&mut self.memory.tremor, self.cell.param);
        if self.tremor_count == 0 {
            self.tremor_silent = !self.tremor_silent;
            let ticks = if self.tremor_silent {
                param & 0xF
            } else {
                param >> 4
            };
            self.tremor_count = ticks + 1;
        }
        self.tremor_count -= 1;
    }

    /// Whatever the effects did, the pitch and the loudness of this tick.
    pub(super) fn finish_tick(&mut self, module: &Module, global: i32, rate: f64) {
        let mut volume = (self.volume + self.swell).clamp(0, MAX_VOLUME.into()) as f32;
        if self.tremor_silent {
            volume = 0.0;
        }
        let mut pan = self.pan as f32;
        let mut period = self.period + self.bend;
        if self.glissando && self.slides_to_note() {
            period = self.nearest_key(module, period);
        }
        if let Some(instrument) = self.playing(module) {
            if !self.key_on {
                self.fade = (self.fade - i32::from(instrument.fadeout)).max(0);
            }
            volume *= self.fade as f32 / FULL_FADE as f32;
            if instrument.volume.has(Envelope::ON) {
                volume *= height(&instrument.volume, self.volume_at) / 64.0;
                self.volume_at = following(&instrument.volume, self.volume_at, self.key_on);
            }
            if instrument.panning.has(Envelope::ON) {
                let way = height(&instrument.panning, self.panning_at) - 32.0;
                pan += way * (128.0 - (pan - 128.0).abs()) / 32.0;
                self.panning_at = following(&instrument.panning, self.panning_at, self.key_on);
            }
            period += self.auto_vibrato(instrument.vibrato);
        }
        self.step = rate_of(module.kind, period.max(1.0)) / rate;
        let volume = (volume / 64.0).clamp(0.0, 1.0) * global as f32 / 64.0;
        let right = (pan / 256.0).clamp(0.0, 1.0);
        self.goal = [(1.0 - right).sqrt(), right.sqrt()].map(|side| side * volume);
        if std::mem::take(&mut self.fresh) {
            self.level = self.goal;
        }
    }

    fn nearest_key(&self, module: &Module, period: f64) -> f64 {
        let Some(sample) = module.samples.get(self.voice.sample) else {
            return period;
        };
        let keys = (1..=KEYS).filter_map(|key| key_period(module.kind, sample, key as u8));
        keys.min_by(|a, b| (a - period).abs().total_cmp(&(b - period).abs()))
            .unwrap_or(period)
    }

    fn auto_vibrato(&mut self, vibrato: Vibrato) -> f64 {
        if vibrato.depth == 0 {
            return 0.0;
        }
        let grown = if vibrato.sweep == 0 {
            1.0
        } else {
            (self.auto_ticks as f32 / f32::from(vibrato.sweep)).min(1.0)
        };
        if self.key_on {
            self.auto_ticks += 1;
        }
        self.auto_at = self.auto_at.wrapping_add(vibrato.rate);
        let phase = f32::from(self.auto_at) / 256.0;
        let wave = match vibrato.shape {
            0 => -(phase * 2.0 * PI).sin(),
            1 if phase < 0.5 => -1.0,
            1 => 1.0,
            2 => ((phase + 0.5).fract() - 0.5) * 2.0,
            _ => (0.5 - (phase + 0.5).fract()) * 2.0,
        };
        f64::from(wave * grown * f32::from(vibrato.depth))
    }

    pub(super) fn next(&mut self, module: &Module, rate: f64) -> [f32; 2] {
        let ramp = 1.0 / (RAMP * rate as f32);
        let mut sides = [0.0; 2];
        if self.voice.active {
            let value = self.voice.next(module, self.step);
            for side in 0..2 {
                let way = self.goal[side] - self.level[side];
                self.level[side] += way.clamp(-ramp, ramp);
                sides[side] = value * self.level[side];
            }
        }
        if let Some(ghost) = &mut self.ghost {
            let value = ghost.voice.next(module, ghost.step);
            for (side, level) in sides.iter_mut().zip(&mut ghost.level) {
                *side += value * *level;
                *level = (*level - ramp).max(0.0);
            }
            if !ghost.voice.active || ghost.level == [0.0; 2] {
                self.ghost = None;
            }
        }
        sides
    }
}

/// The place on the next tick.
fn following(envelope: &Envelope, at: u16, key_on: bool) -> u16 {
    let line = envelope.line();
    let place = |point: u8| line.get(usize::from(point)).map(|&(x, _)| x);
    let holds = envelope.has(Envelope::SUSTAIN);
    if holds && key_on && place(envelope.sustain) == Some(at) {
        return at;
    }
    let next = at.saturating_add(1);
    if envelope.has(Envelope::LOOP)
        && let (Some(start), Some(end)) = (place(envelope.loop_start), place(envelope.loop_end))
        && next == end
        && start < end
        // Letting go at the loop's end is the way out of it.
        && (key_on || !holds || envelope.sustain != envelope.loop_end)
    {
        return start;
    }
    next.min(line.last().map_or(0, |&(x, _)| x))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn envelope(flags: u8) -> Envelope {
        let mut envelope = Envelope {
            count: 3,
            sustain: 1,
            loop_start: 0,
            loop_end: 2,
            flags,
            ..Envelope::default()
        };
        envelope.points[1] = (4, 64);
        envelope.points[2] = (8, 32);
        envelope
    }

    fn walk(envelope: &Envelope, key_on: bool, ticks: usize) -> u16 {
        (0..ticks).fold(0, |at, _| following(envelope, at, key_on))
    }

    #[test]
    fn envelopes_are_lines_between_points() {
        let line = envelope(Envelope::ON);
        let heights = [0, 2, 4, 6, 8, 100].map(|at| height(&line, at));
        assert_eq!(heights, [0.0, 32.0, 64.0, 48.0, 32.0, 32.0]);
        assert_eq!(walk(&line, true, 20), 8);
    }

    #[test]
    fn envelopes_hold_and_repeat() {
        let held = envelope(Envelope::ON | Envelope::SUSTAIN);
        assert_eq!(walk(&held, true, 20), 4);
        assert_eq!(walk(&held, false, 20), 8);
        let repeated = envelope(Envelope::ON | Envelope::LOOP);
        assert_eq!(walk(&repeated, true, 9), 1);
    }

    #[test]
    fn keys_have_the_same_pitch_in_both_tables() {
        let sample = Sample {
            relative: 12,
            ..Sample::default()
        };
        for linear in [true, false] {
            let kind = Kind::Xm { linear };
            let rate = Note::from_key(49).and_then(|note| key_rate(kind, &sample, note));
            assert!(rate.is_some_and(|rate| (rate - 16_726.0).abs() < 0.1));
        }
    }
}

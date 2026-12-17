//! The replayer: turns a module into stereo sound, tick by tick: a MOD the way ProTracker does,
//! an XM the way FastTracker II does (`xm`), S3M and IT like their own programs (`letters`). How
//! rows follow each other is common to all.
//!
//! Runs on the audio thread, so nothing here allocates after construction. Effects `E0x` (Amiga
//! filter) and `EFx` (invert loop) are not played.

mod letters;
mod xm;

use std::f32::consts::PI;
use std::sync::Arc;

use crate::module::{
    Cell, Envelope, Kind, MAX_CHANNELS, MAX_VOLUME, Marker, Module, Note, Sample, Tempo, place_in,
};
use letters::{Channels, Song};

/// PAL Amiga: sample rate of a note is this divided by its period.
const PAULA_CLOCK: f64 = 3_546_894.6;
/// The Amiga puts channels hard left and right; on headphones that is tiring.
const PAN_LEFT: f32 = 0.25;
const PAN_RIGHT: f32 = 0.75;
/// A sudden change of volume clicks, so the whole range takes this many seconds.
const VOLUME_RAMP: f32 = 0.02;
/// Centred channels of XM sound at 0.7 on both sides, not at 0.5, so they need less.
const XM_GAIN: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Stopped,
    Song,
    /// Repeats the pattern at the current order.
    Pattern,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub playing: bool,
    pub order: usize,
    pub row: usize,
}

#[derive(Debug)]
pub enum Command {
    SetModule(Arc<Module>),
    Play {
        mode: Mode,
        order: usize,
        row: usize,
        tempo: Tempo,
    },
    Stop,
    /// Bit per channel.
    Mute(u64),
    /// Listening volume: what the whole sound is multiplied by, 0..=1.
    Volume(f32),
    Preview {
        module: Arc<Module>,
        sample: usize,
        note: Note,
    },
    StopPreview,
}

#[derive(Clone, Copy, Default)]
struct Voice {
    sample: usize,
    position: f64,
    active: bool,
    /// Goes round in the sustained loop until the note is let go.
    holds: bool,
}

impl Voice {
    fn start(sample: usize, offset: usize) -> Self {
        Self {
            sample,
            position: offset as f64,
            active: true,
            holds: false,
        }
    }

    /// Leaves the sustained loop from the place it is at.
    fn release(&mut self, sample: &Sample) {
        if std::mem::take(&mut self.holds) {
            let place = place_in(&sample.extra.sustain, self.position as usize);
            self.position = place as f64 + self.position.fract();
        }
    }

    /// The next value in -1..=1. The sample may have been edited since the last call.
    fn next(&mut self, module: &Module, step: f64) -> f32 {
        if !self.active {
            return 0.0;
        }
        let Some(sample) = module.samples.get(self.sample) else {
            self.active = false;
            return 0.0;
        };
        let repeated = if self.holds && sample.extra.sustain.len > 0 {
            sample.extra.sustain
        } else {
            sample.main_loop()
        };
        let cycle = repeated.cycle();
        let end = if cycle > 0 {
            repeated.start + cycle
        } else {
            sample.data.len()
        };
        if self.position >= end as f64 {
            if cycle == 0 {
                self.active = false;
                return 0.0;
            }
            let start = repeated.start as f64;
            self.position = start + (self.position - start) % cycle as f64;
        }
        let value = sample.between(self.position, &repeated);
        self.position += step;
        value
    }
}

/// Oscillator of vibrato and tremolo.
#[derive(Clone, Copy, Default)]
struct Wobble {
    position: u8,
    speed: u8,
    depth: u8,
    waveform: u8,
}

impl Wobble {
    fn set(&mut self, param: u8) {
        if param >> 4 != 0 {
            self.speed = param >> 4;
        }
        if param & 0xF != 0 {
            self.depth = param & 0xF;
        }
    }

    fn retrigger(&mut self) {
        if self.waveform < 4 {
            self.position = 0;
        }
    }

    /// -255..=255 scaled by the depth.
    fn value(self) -> f32 {
        let phase = f32::from(self.position) / 64.0;
        let wave = match self.waveform & 3 {
            0 => (phase * 2.0 * PI).sin(),
            1 => 1.0 - 2.0 * phase,
            _ => {
                if phase < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
        };
        wave * 255.0 * f32::from(self.depth)
    }

    fn advance(&mut self) {
        self.position = (self.position + self.speed) % 64;
    }
}

/// What an effect says about the order and the length of rows.
#[derive(Clone, Copy)]
enum Order {
    /// To a place of the song.
    Jump(usize),
    /// To a row of the next place.
    Break(usize),
    LoopStart,
    LoopBack(u8),
    /// The row lasts this many times longer.
    Delay(u32),
    /// The row lasts this many ticks longer.
    Pause(u32),
}

impl Order {
    fn of(cell: Cell, kind: Kind) -> Option<Self> {
        let param = cell.param;
        let (high, low) = (param >> 4, param & 0xF);
        let decimal = usize::from(high) * 10 + usize::from(low);
        Some(match (cell.effect, kind) {
            (0xB, Kind::Mod | Kind::Xm { .. }) | (2, Kind::S3m | Kind::It { .. }) => {
                Self::Jump(param.into())
            }
            (0xD, Kind::Mod | Kind::Xm { .. }) | (3, Kind::S3m) => Self::Break(decimal),
            (3, Kind::It { .. }) => Self::Break(param.into()),
            (0xE, Kind::Mod | Kind::Xm { .. }) => match (high, low) {
                (0x6, 0) => Self::LoopStart,
                (0x6, times) => Self::LoopBack(times),
                (0xE, rows) => Self::Delay(rows.into()),
                _ => return None,
            },
            // S
            (19, Kind::S3m | Kind::It { .. }) => match (high, low) {
                (0xB, 0) => Self::LoopStart,
                (0xB, times) => Self::LoopBack(times),
                (0xE, rows) => Self::Delay(rows.into()),
                (0x6, ticks) if kind.is_it() => Self::Pause(ticks.into()),
                _ => return None,
            },
            _ => return None,
        })
    }
}

/// What a channel has to say about the order of rows.
#[derive(Clone, Copy, Default)]
struct Flow {
    order: Option<Order>,
    loop_row: usize,
    loops_left: u8,
}

#[derive(Clone, Copy, Default)]
struct Channel {
    cell: Cell,
    voice: Voice,
    sample: Option<usize>,
    finetune: i8,
    volume: i32,
    period: f64,
    target: f64,
    slide_speed: u8,
    glissando: bool,
    vibrato: Wobble,
    tremolo: Wobble,
    offset: usize,
    pan: f32,
    /// What is heard this tick, after arpeggio, vibrato and tremolo.
    heard_period: f64,
    heard_volume: i32,
}

impl Channel {
    fn new(index: usize) -> Self {
        Self {
            pan: if matches!(index % 4, 0 | 3) {
                PAN_LEFT
            } else {
                PAN_RIGHT
            },
            ..Self::default()
        }
    }

    fn trigger(&mut self, offset: usize) {
        if let Some(sample) = self.sample {
            self.voice = Voice::start(sample, offset);
            self.vibrato.retrigger();
            self.tremolo.retrigger();
        }
    }

    fn strike(&mut self, offset: usize) {
        self.period = tuned(self.cell.period, self.finetune);
        self.trigger(offset);
    }

    fn slide_volume(&mut self, param: u8) {
        let up = i32::from(param >> 4);
        let change = if up > 0 { up } else { -i32::from(param & 0xF) };
        self.change_volume(change);
    }

    fn change_volume(&mut self, change: i32) {
        self.volume = (self.volume + change).clamp(0, i32::from(MAX_VOLUME));
    }

    /// Slides never pass the range, but a note already beyond it is not pulled back.
    fn slide_period(&mut self, change: i32, (low, high): (f64, f64)) {
        let period = self.period + f64::from(change);
        self.period = if change < 0 {
            period.max(low.min(self.period))
        } else {
            period.min(high.max(self.period))
        };
    }

    fn slide_to_target(&mut self) {
        let speed = f64::from(self.slide_speed);
        self.period = if self.period < self.target {
            (self.period + speed).min(self.target)
        } else {
            (self.period - speed).max(self.target)
        };
    }

    fn start_row(&mut self, cell: Cell, module: &Module) {
        self.cell = cell;
        if cell.sample > 0 {
            let index = usize::from(cell.sample) - 1;
            let sample = &module.samples[index];
            self.sample = Some(index);
            self.volume = i32::from(sample.volume);
            self.finetune = sample.finetune;
        }
        let (kind, value) = (cell.param >> 4, cell.param & 0xF);
        if cell.effect == 0xE && kind == 0x5 {
            self.finetune = if value > 7 {
                value.cast_signed() - 16
            } else {
                value.cast_signed()
            };
        }
        if cell.effect == 0x9 && cell.param > 0 {
            self.offset = usize::from(cell.param) * 256;
        }
        if cell.period > 0 {
            let slides = matches!(cell.effect, 0x3 | 0x5) && self.voice.active;
            let delayed = cell.effect == 0xE && kind == 0xD && value > 0;
            if slides {
                self.target = tuned(cell.period, self.finetune);
            } else if !delayed {
                self.strike(if cell.effect == 0x9 { self.offset } else { 0 });
                self.target = self.period;
            }
        }
        match cell.effect {
            0x3 if cell.param > 0 => self.slide_speed = cell.param,
            0x4 => self.vibrato.set(cell.param),
            0x7 => self.tremolo.set(cell.param),
            0x8 => self.pan = f32::from(cell.param) / 255.0,
            0xC => self.volume = i32::from(cell.param.min(MAX_VOLUME)),
            _ => {}
        }
    }

    /// The `Exy` effects that act once, at the start of the row.
    fn start_extended(&mut self, range: (f64, f64)) {
        let value = self.cell.param & 0xF;
        match self.cell.param >> 4 {
            0x1 => self.slide_period(-i32::from(value), range),
            0x2 => self.slide_period(i32::from(value), range),
            0x3 => self.glissando = value > 0,
            0x4 => self.vibrato.waveform = value,
            0x7 => self.tremolo.waveform = value,
            0x8 => self.pan = f32::from(value) / 15.0,
            0xA => self.change_volume(i32::from(value)),
            0xB => self.change_volume(-i32::from(value)),
            0xC if value == 0 => self.volume = 0,
            _ => {}
        }
    }

    /// Effects on the ticks between rows. `tick` counts from the start of the row.
    fn continue_row(&mut self, tick: u32, range: (f64, f64)) {
        let param = self.cell.param;
        match self.cell.effect {
            0x1 => self.slide_period(-i32::from(param), range),
            0x2 => self.slide_period(i32::from(param), range),
            0x3 => self.slide_to_target(),
            0x5 => {
                self.slide_to_target();
                self.slide_volume(param);
            }
            0x6 | 0xA => self.slide_volume(param),
            0xE => {
                let value = u32::from(param & 0xF);
                match param >> 4 {
                    0x9 if value > 0 && tick.is_multiple_of(value) => self.trigger(0),
                    0xC if tick == value => self.volume = 0,
                    0xD if tick == value && self.cell.period > 0 => self.strike(0),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn hear(&mut self, tick: u32, between_rows: bool) {
        self.heard_period = self.period;
        self.heard_volume = self.volume;
        match self.cell.effect {
            0x0 if self.cell.param > 0 => {
                let semitones = match tick % 3 {
                    0 => 0,
                    1 => self.cell.param >> 4,
                    _ => self.cell.param & 0xF,
                };
                self.heard_period = semitones_lower(self.period, semitones.into());
            }
            0x3 | 0x5 if self.glissando => {
                let base = tuned(856, self.finetune);
                let semitone = (12.0 * (base / self.period).log2()).round();
                self.heard_period = semitones_lower(base, semitone);
            }
            0x4 | 0x6 if between_rows => {
                self.heard_period += f64::from((self.vibrato.value() / 128.0).trunc());
                self.vibrato.advance();
            }
            0x7 if between_rows => {
                let change = (self.tremolo.value() / 64.0) as i32;
                self.heard_volume = (self.volume + change).clamp(0, i32::from(MAX_VOLUME));
                self.tremolo.advance();
            }
            _ => {}
        }
    }
}

/// Finetune is in eighths of a semitone.
fn tuned(period: u16, finetune: i8) -> f64 {
    (f64::from(period) * 2f64.powf(-f64::from(finetune) / 96.0)).round()
}

/// The period of a note that many semitones higher.
fn semitones_lower(period: f64, semitones: f64) -> f64 {
    period * 2f64.powf(-semitones / 12.0)
}

/// The new value, or the remembered one when there is none.
fn recall(memory: &mut u8, value: u8) -> u8 {
    if value > 0 {
        *memory = value;
    }
    *memory
}

/// Effects with two speeds: the high half goes up, otherwise the low one goes down.
fn up_or_down(param: u8) -> i32 {
    if param >> 4 > 0 {
        i32::from(param >> 4)
    } else {
        -i32::from(param & 0xF)
    }
}

/// The height of the line at this tick, 0..=64.
fn height(envelope: &Envelope, at: u16) -> f32 {
    let line = envelope.line();
    let value = match line.iter().position(|&(x, _)| x > at) {
        None => line.last().map_or(64.0, |&(_, y)| f32::from(y)),
        Some(0) => f32::from(line[0].1),
        Some(next) => {
            let ((x0, y0), (x1, y1)) = (line[next - 1], line[next]);
            let share = f32::from(at - x0) / f32::from(x1 - x0);
            f32::from(y0) + (f32::from(y1) - f32::from(y0)) * share
        }
    };
    value.min(64.0)
}

/// The volume after one more start of the same note; `how` is the high half of the effect.
fn retriggered(volume: i32, how: u8) -> i32 {
    let changed = match how {
        by @ 1..=5 => volume - (1 << (by - 1)),
        0x6 => volume * 2 / 3,
        0x7 => volume / 2,
        by @ 0x9..=0xD => volume + (1 << (by - 9)),
        0xE => volume * 3 / 2,
        0xF => volume * 2,
        _ => volume,
    };
    changed.clamp(0, MAX_VOLUME.into())
}

/// Values per second, if the sample can play this note at all.
fn preview_rate(module: &Module, sample: usize, note: Note) -> Option<f64> {
    let played = &module.samples[sample];
    match module.kind {
        Kind::Mod => Some(PAULA_CLOCK / tuned(note.period(), played.finetune)),
        Kind::Xm { .. } => xm::key_rate(module.kind, played, note),
        Kind::S3m | Kind::It { .. } => Some(letters::key_rate(module.kind, played, note)),
    }
}

pub struct Player {
    module: Arc<Module>,
    rate: f64,
    mode: Mode,
    order: usize,
    row: usize,
    tick: u32,
    /// Ticks in the current row, including pattern delay.
    row_ticks: u32,
    tempo: Tempo,
    frames_left: f64,
    channels: [Channel; MAX_CHANNELS],
    xm_channels: [xm::Channel; MAX_CHANNELS],
    letter_channels: Channels,
    flow: [Flow; MAX_CHANNELS],
    /// Set by effects: 0..=64 in XM, 0..=128 in S3M and IT.
    global_volume: i32,
    muted: u64,
    volume: f32,
    /// Follows `volume` smoothly.
    heard_volume: f32,
    preview: Option<(Arc<Module>, Voice, f64)>,
}

impl Player {
    pub fn new(module: Arc<Module>, rate: u32) -> Self {
        let letter_channels = Channels::new(&module);
        Self {
            module,
            rate: f64::from(rate),
            mode: Mode::Stopped,
            order: 0,
            row: 0,
            tick: 0,
            row_ticks: 0,
            tempo: Tempo::default(),
            frames_left: 0.0,
            channels: std::array::from_fn(Channel::new),
            xm_channels: [xm::Channel::new(); MAX_CHANNELS],
            letter_channels,
            flow: [Flow::default(); MAX_CHANNELS],
            global_volume: i32::from(MAX_VOLUME),
            muted: 0,
            volume: 1.0,
            heard_volume: 1.0,
            preview: None,
        }
    }

    pub fn position(&self) -> Position {
        Position {
            playing: self.mode != Mode::Stopped,
            order: self.order,
            row: self.row,
        }
    }

    pub fn handle(&mut self, command: Command) {
        match command {
            Command::SetModule(module) => {
                self.order = self.order.min(module.orders.len() - 1);
                self.module = module;
            }
            Command::Play {
                mode,
                order,
                row,
                tempo,
            } => {
                self.mode = mode;
                self.order = order.min(self.module.orders.len() - 1);
                self.row = row;
                self.tempo = tempo;
                self.tick = 0;
                self.row_ticks = 0;
                self.frames_left = 0.0;
                self.channels = std::array::from_fn(Channel::new);
                self.xm_channels = [xm::Channel::new(); MAX_CHANNELS];
                self.flow = [Flow::default(); MAX_CHANNELS];
                self.letter_channels = Channels::new(&self.module);
                self.global_volume = if self.module.kind.has_letters() {
                    self.module.desk.global_volume.into()
                } else {
                    MAX_VOLUME.into()
                };
                self.pass_markers();
            }
            Command::Stop => {
                self.mode = Mode::Stopped;
                self.preview = None;
            }
            Command::Mute(mask) => self.muted = mask,
            Command::Volume(volume) => {
                self.volume = volume;
                if self.mode == Mode::Stopped && self.preview.is_none() {
                    self.heard_volume = volume;
                }
            }
            Command::Preview {
                module,
                sample,
                note,
            } => {
                self.preview = preview_rate(&module, sample, note).map(|rate| {
                    let step = rate / self.rate;
                    (module, Voice::start(sample, 0), step)
                });
            }
            Command::StopPreview => self.preview = None,
        }
    }

    /// One stereo frame, each side within -1..=1.
    pub fn frame(&mut self) -> [f32; 2] {
        let mut sides = [0.0; 2];
        if self.mode != Mode::Stopped {
            if self.frames_left <= 0.0 {
                self.next_tick();
                self.frames_left += self.rate * 2.5 / f64::from(self.tempo.bpm);
            }
            self.frames_left -= 1.0;
            sides = self.mix();
        }
        if let Some((module, voice, step)) = &mut self.preview {
            let volume = f32::from(module.samples[voice.sample].volume) / f32::from(MAX_VOLUME);
            let value = voice.next(module, *step) * volume * 0.5;
            sides = sides.map(|side| side + value);
        }
        let ramp = 1.0 / (VOLUME_RAMP * self.rate as f32);
        self.heard_volume += (self.volume - self.heard_volume).clamp(-ramp, ramp);
        sides.map(|side| side.clamp(-1.0, 1.0) * self.heard_volume)
    }

    fn mix(&mut self) -> [f32; 2] {
        let count = self.module.channels();
        let clock = PAULA_CLOCK / self.rate;
        let mut sides = [0.0; 2];
        if self.module.kind.has_letters() {
            return self
                .letter_channels
                .next(&self.module, self.rate, self.muted);
        }
        if self.module.kind.is_xm() {
            for (index, channel) in self.xm_channels[..count].iter_mut().enumerate() {
                let [left, right] = channel.next(&self.module, self.rate);
                if self.muted >> index & 1 == 0 {
                    sides[0] += left;
                    sides[1] += right;
                }
            }
            let gain = XM_GAIN / (count.max(4) as f32 / 4.0).sqrt();
            return sides.map(|side| side * gain);
        }
        for (index, channel) in self.channels[..count].iter_mut().enumerate() {
            let step = clock / channel.heard_period.max(1.0);
            let value = channel.voice.next(&self.module, step);
            if self.muted >> index & 1 == 0 {
                let value = value * channel.heard_volume as f32 / f32::from(MAX_VOLUME);
                sides[0] += value * (1.0 - channel.pan);
                sides[1] += value * channel.pan;
            }
        }
        // Four full channels reach exactly 1; more of them rarely peak together.
        let gain = 0.5 / (count.max(4) as f32 / 4.0).sqrt();
        sides.map(|side| side * gain)
    }

    fn next_tick(&mut self) {
        if self.tick >= self.row_ticks {
            if self.row_ticks > 0 {
                self.leave_row();
            }
            self.enter_row();
            self.tick = 0;
        }
        let range = self.slide_range();
        let between_rows = !self.tick.is_multiple_of(u32::from(self.tempo.speed));
        let count = self.module.channels();
        if self.module.kind.has_letters() {
            let mut state = Song {
                global: self.global_volume,
                bpm: self.tempo.bpm,
            };
            let channels = &mut self.letter_channels;
            let tick = self.tick % u32::from(self.tempo.speed);
            for index in 0..count {
                if between_rows {
                    channels.continue_row(index, self.tick, &self.module, &mut state);
                }
            }
            (self.global_volume, self.tempo.bpm) = (state.global, state.bpm);
            channels.finish_tick(tick, &self.module, self.global_volume, self.rate);
            self.tick += 1;
            return;
        }
        if self.module.kind.is_xm() {
            let speed = u32::from(self.tempo.speed);
            let left = speed - self.tick % speed;
            for channel in &mut self.xm_channels[..count] {
                if between_rows {
                    channel.continue_row(self.tick, left, &self.module, &mut self.global_volume);
                }
            }
            for channel in &mut self.xm_channels[..count] {
                channel.finish_tick(&self.module, self.global_volume, self.rate);
            }
            self.tick += 1;
            return;
        }
        for channel in &mut self.channels[..count] {
            if between_rows {
                channel.continue_row(self.tick, range);
            }
            channel.hear(self.tick % u32::from(self.tempo.speed), between_rows);
        }
        self.tick += 1;
    }

    /// ProTracker stops slides at its three octaves; multichannel songs use five.
    fn slide_range(&self) -> (f64, f64) {
        if self.module.channels() == 4 {
            (113.0, 856.0)
        } else {
            (28.0, 1712.0)
        }
    }

    fn enter_row(&mut self) {
        let module = Arc::clone(&self.module);
        let pattern = module.pattern_at(self.order);
        // The pattern may have become shorter meanwhile.
        if self.row >= pattern.row_count() {
            self.row = 0;
        }
        let range = self.slide_range();
        let mut delay = 0;
        let mut pause = 0;
        for index in 0..module.channels() {
            let cell = pattern.cell(self.row, index);
            let order = Order::of(cell, module.kind);
            self.flow[index].order = order;
            match module.kind {
                Kind::Mod => {
                    self.channels[index].start_row(cell, &module);
                    if cell.effect == 0xE {
                        self.channels[index].start_extended(range);
                    }
                }
                Kind::Xm { .. } => {
                    self.xm_channels[index].start_row(cell, &module, &mut self.global_volume);
                }
                Kind::S3m | Kind::It { .. } => {
                    let mut state = Song {
                        global: self.global_volume,
                        bpm: self.tempo.bpm,
                    };
                    self.letter_channels
                        .start_row(index, cell, &module, &mut state);
                    self.global_volume = state.global;
                }
            }
            match order {
                Some(Order::Delay(rows)) => delay = rows,
                Some(Order::Pause(ticks)) => pause += ticks,
                _ => {}
            }
            self.tempo.follow(cell, module.kind);
        }
        self.row_ticks = u32::from(self.tempo.speed) * (1 + delay) + pause;
    }

    /// Decides where the song goes after the current row.
    fn leave_row(&mut self) {
        let count = self.module.channels();
        let mut order = None;
        let mut row = None;
        let mut repeat = None;
        for channel in &mut self.flow[..count] {
            match channel.order {
                Some(Order::Jump(to)) => order = Some(to),
                Some(Order::Break(to)) => row = Some(to),
                Some(Order::LoopStart) => channel.loop_row = self.row,
                Some(Order::LoopBack(times)) => {
                    if channel.loops_left == 0 {
                        channel.loops_left = times;
                        repeat = Some(channel.loop_row);
                    } else {
                        channel.loops_left -= 1;
                        if channel.loops_left > 0 {
                            repeat = Some(channel.loop_row);
                        }
                    }
                }
                _ => {}
            }
        }
        if order.is_some() || row.is_some() {
            self.enter_order(order.unwrap_or(self.order + 1));
            let rows = self.module.pattern_at(self.order).row_count();
            self.row = row.filter(|&row| row < rows).unwrap_or(0);
        } else if let Some(row) = repeat {
            self.row = row;
        } else if self.row + 1 < self.module.pattern_at(self.order).row_count() {
            self.row += 1;
        } else {
            self.enter_order(self.order + 1);
            self.row = 0;
        }
    }

    fn enter_order(&mut self, order: usize) {
        for channel in &mut self.flow {
            channel.loop_row = 0;
            channel.loops_left = 0;
        }
        if self.mode == Mode::Pattern {
            return;
        }
        let len = self.module.orders.len();
        let restart = usize::from(self.module.restart);
        self.order = if order < len {
            order
        } else if restart < len {
            restart
        } else {
            0
        };
        self.pass_markers();
    }

    /// Goes on to the next pattern if there is a marker at this place.
    fn pass_markers(&mut self) {
        // A song of markers only has nowhere to go.
        for _ in 0..self.module.orders.len() {
            self.order = match self.module.marker_at(self.order) {
                None => return,
                Some(Marker::Skip) if self.order + 1 < self.module.orders.len() => self.order + 1,
                Some(_) => 0,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::module::{KEY_CUT, KEY_FADE, KEY_OFF, Pattern};
    use crate::wave::{Shape, generate};

    const RATE: u32 = 48_000;

    fn module(cells: &[(usize, usize, Cell)]) -> Module {
        let mut module = Module::new(4);
        let data = generate(Shape::Sine, 32);
        module.samples[0].loop_len = data.len();
        module.samples[0].data = data.into();
        let pattern = Arc::make_mut(&mut module.patterns[0]);
        for &(row, channel, cell) in cells {
            *pattern.cell_mut(row, channel) = cell;
        }
        module
    }

    fn cell(period: u16, effect: u8, param: u8) -> Cell {
        Cell {
            period,
            sample: u8::from(period > 0),
            effect,
            param,
            ..Cell::default()
        }
    }

    fn playing(module: Module) -> Player {
        let mut player = Player::new(Arc::new(module), RATE);
        player.handle(Command::Play {
            mode: Mode::Song,
            order: 0,
            row: 0,
            tempo: Tempo::default(),
        });
        player
    }

    #[test]
    fn listening_volume_changes_smoothly_and_reaches_silence() {
        let mut player = playing(module(&[(0, 0, cell(428, 0, 0))]));
        let peak = |player: &mut Player| {
            (0..2_000)
                .map(|_| player.frame()[0].abs())
                .fold(0.0, f32::max)
        };
        let full = peak(&mut player);
        player.handle(Command::Volume(0.5));
        assert!(player.heard_volume > 0.99);
        peak(&mut player);
        let half = peak(&mut player);
        assert!((half / full - 0.5).abs() < 0.02, "{half} of {full}");
        player.handle(Command::Volume(0.0));
        peak(&mut player);
        assert!(peak(&mut player) < 1e-6);
    }

    #[test]
    fn volume_set_in_silence_applies_at_once() {
        let mut player = Player::new(Arc::new(module(&[])), RATE);
        player.handle(Command::Volume(0.25));
        assert!((player.heard_volume - 0.25).abs() < f32::EPSILON);
    }

    /// Rows in the order they sound.
    fn rows(player: &mut Player, count: usize) -> Vec<(usize, usize)> {
        (0..count)
            .map(|_| {
                player.next_tick();
                let at = (player.order, player.row);
                while player.tick < player.row_ticks {
                    player.next_tick();
                }
                at
            })
            .collect()
    }

    fn after_ticks(cells: &[(usize, usize, Cell)], ticks: usize) -> Channel {
        let mut player = playing(module(cells));
        for _ in 0..ticks {
            player.next_tick();
        }
        player.channels[0]
    }

    #[test]
    fn a_note_sounds_at_its_pitch() {
        let mut player = playing(module(&[(0, 0, cell(428, 0, 0))]));
        let frames: Vec<f32> = (0..RATE / 2).map(|_| player.frame()[0]).collect();
        let crossings = frames
            .windows(2)
            .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
            .count();
        // 3546894.6 / 428 / 32 is about 259 Hz, heard for half a second.
        assert!((128..=131).contains(&crossings), "{crossings}");
    }

    #[test]
    fn a_row_lasts_six_ticks_of_twenty_milliseconds() {
        let mut player = playing(module(&[]));
        for _ in 0..RATE * 12 / 100 {
            player.frame();
        }
        assert_eq!(player.position().row, 0);
        player.frame();
        assert_eq!(player.position().row, 1);
    }

    #[test]
    fn pitch_effects() {
        assert_eq!(after_ticks(&[(0, 0, cell(428, 0x1, 2))], 6).period, 418.0);
        assert_eq!(after_ticks(&[(0, 0, cell(428, 0x2, 2))], 6).period, 438.0);
        assert_eq!(
            after_ticks(&[(0, 0, cell(428, 0xE, 0x13))], 6).period,
            425.0
        );
        assert_eq!(after_ticks(&[(0, 0, cell(120, 0x1, 99))], 6).period, 113.0);
        let slide = [(0, 0, cell(428, 0, 0)), (1, 0, cell(404, 0x3, 10))];
        assert_eq!(after_ticks(&slide, 8).period, 418.0);
        assert_eq!(after_ticks(&slide, 12).period, 404.0);
        let octave = after_ticks(&[(0, 0, cell(428, 0x0, 0xC0))], 2);
        assert!((octave.heard_period - 214.0).abs() < 0.001);
    }

    #[test]
    fn volume_effects() {
        assert_eq!(after_ticks(&[(0, 0, cell(428, 0xC, 0x20))], 1).volume, 32);
        assert_eq!(after_ticks(&[(0, 0, cell(428, 0xA, 0x03))], 6).volume, 49);
        assert_eq!(after_ticks(&[(0, 0, cell(428, 0xE, 0xB4))], 6).volume, 60);
        assert_eq!(after_ticks(&[(0, 0, cell(428, 0xE, 0xC2))], 2).volume, 64);
        assert_eq!(after_ticks(&[(0, 0, cell(428, 0xE, 0xC2))], 3).volume, 0);
    }

    #[test]
    fn a_delayed_note_starts_late() {
        let delayed = [(0, 0, cell(428, 0xE, 0xD3))];
        assert!(!after_ticks(&delayed, 3).voice.active);
        assert!(after_ticks(&delayed, 4).voice.active);
    }

    #[test]
    fn jumps_breaks_and_loops() {
        let mut song = module(&[
            (0, 1, cell(0, 0xE, 0x60)),
            (1, 1, cell(0, 0xE, 0x62)),
            (2, 0, cell(0, 0xD, 0x10)),
        ]);
        let mut second = Pattern::new(4);
        *second.cell_mut(10, 0) = cell(0, 0xB, 0);
        song.patterns.push(Arc::new(second));
        song.orders = vec![0, 1];
        let heard = rows(&mut playing(song), 9);
        let expected = [
            (0, 0),
            (0, 1),
            (0, 0),
            (0, 1),
            (0, 0),
            (0, 1),
            (0, 2),
            (1, 10),
            (0, 0),
        ];
        assert_eq!(heard, expected);
    }

    #[test]
    fn pattern_delay_holds_the_row() {
        let mut player = playing(module(&[(0, 0, cell(0, 0xE, 0xE2))]));
        for _ in 0..18 {
            player.next_tick();
        }
        assert_eq!(player.position().row, 0);
        player.next_tick();
        assert_eq!(player.position().row, 1);
    }

    #[test]
    fn pattern_mode_stays_on_its_order() {
        let mut song = module(&[(1, 0, cell(0, 0xD, 0))]);
        song.orders = vec![0, 0];
        let mut player = playing(song);
        player.mode = Mode::Pattern;
        assert_eq!(rows(&mut player, 3), [(0, 0), (0, 1), (0, 0)]);
    }

    #[test]
    fn muted_channels_are_silent_and_editing_while_playing_is_safe() {
        let mut player = playing(module(&[(0, 0, cell(428, 0, 0))]));
        player.handle(Command::Mute(1));
        assert!((0..1000).all(|_| player.frame() == [0.0, 0.0]));
        player.handle(Command::Mute(0));
        player.handle(Command::SetModule(Arc::new(Module::new(32))));
        assert!((0..100_000).all(|_| player.frame() == [0.0, 0.0]));
    }

    #[test]
    fn any_effect_keeps_the_sound_in_range() {
        for effect in 0..16 {
            for param in 0..=255 {
                let mut player = playing(module(&[
                    (0, 0, cell(428, effect, param)),
                    (1, 0, cell(113, effect, param)),
                ]));
                for _ in 0..40 {
                    player.next_tick();
                    for side in player.mix() {
                        assert!(
                            side.is_finite() && side.abs() <= 1.0,
                            "{effect:X}{param:02X}"
                        );
                    }
                }
            }
        }
    }

    /// One plain instrument with a looped sine, linear slides.
    fn xm_song(cells: &[(usize, Cell)]) -> Module {
        let mut module = crate::xm::tests::song();
        module.orders = vec![0];
        module.tempo = Tempo::default();
        module.instruments[0] = crate::module::Instrument::plain(String::new(), 0);
        let data = generate(Shape::Sine, 32);
        module.samples[0] = crate::module::Sample {
            loop_len: data.len(),
            data: data.into(),
            ..crate::module::Sample::silent()
        };
        let pattern = Arc::make_mut(&mut module.patterns[0]);
        *pattern = Pattern::with_rows(20, 6);
        for &(row, cell) in cells {
            *pattern.cell_mut(row, 0) = cell;
        }
        module
    }

    fn key(key: u8, volume: u8, effect: u8, param: u8) -> Cell {
        Cell {
            key,
            sample: u8::from(key > 0 && key < KEY_OFF),
            volume,
            effect,
            param,
            ..Cell::default()
        }
    }

    fn xm_after_ticks(cells: &[(usize, Cell)], ticks: usize) -> xm::Channel {
        let mut player = playing(xm_song(cells));
        for _ in 0..ticks {
            player.next_tick();
        }
        player.xm_channels[0]
    }

    #[test]
    fn an_xm_note_sounds_at_its_pitch() {
        let mut player = playing(xm_song(&[(0, key(49, 0, 0, 0))]));
        let frames: Vec<f32> = (0..RATE / 2).map(|_| player.frame()[0]).collect();
        let crossings = frames.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0);
        // 8363 / 32 is about 261 Hz, heard for half a second.
        assert!((130..=132).contains(&crossings.count()));
    }

    #[test]
    fn xm_pitch_effects() {
        let period = |cells: &[(usize, Cell)], ticks| xm_after_ticks(cells, ticks).period;
        assert_eq!(period(&[(0, key(49, 0, 0x1, 2))], 6), 4608.0 - 40.0);
        // Without a value the last one goes on.
        let goes_on = [(0, key(49, 0, 0x2, 2)), (1, key(0, 0, 0x2, 0))];
        assert_eq!(period(&goes_on, 12), 4608.0 + 80.0);
        assert_eq!(period(&[(0, key(49, 0, 33, 0x13))], 6), 4605.0);
        let slide = [(0, key(49, 0, 0, 0)), (1, key(50, 0xF1, 0, 0))];
        assert_eq!(period(&slide, 7), 4608.0);
        assert_eq!(period(&slide, 8), 4544.0);
    }

    #[test]
    fn xm_volume_column_and_key_off() {
        let volume = |cells: &[(usize, Cell)], ticks| xm_after_ticks(cells, ticks).volume;
        assert_eq!(volume(&[(0, key(49, 0x30, 0, 0))], 1), 32);
        assert_eq!(volume(&[(0, key(49, 0x62, 0, 0))], 6), 54);
        assert_eq!(volume(&[(0, key(49, 0x85, 0, 0))], 6), 59);
        assert_eq!(
            volume(&[(0, key(49, 0, 0, 0)), (1, key(KEY_OFF, 0, 0, 0))], 7),
            0
        );
        assert_eq!(volume(&[(0, key(49, 0, 20, 3))], 3), 64);
        assert_eq!(volume(&[(0, key(49, 0, 20, 3))], 4), 0);
        // Halved every third tick: on the ticks 2 and 5 from the start of the row.
        assert_eq!(volume(&[(0, key(49, 0, 27, 0x73))], 6), 16);
    }

    #[test]
    fn xm_patterns_have_their_own_length() {
        let mut song = xm_song(&[]);
        song.orders = vec![0, 1];
        let heard = rows(&mut playing(song), 21);
        assert_eq!((heard[19], heard[20]), ((0, 19), (1, 0)));
    }

    #[test]
    fn any_xm_effect_keeps_the_sound_in_range() {
        for effect in 0..36 {
            for param in 0..=255 {
                let mut player = playing(xm_song(&[
                    (0, key(49, param, effect, param)),
                    (1, key(96, 0, effect, param)),
                    (2, key(1, param, effect, 0)),
                ]));
                for _ in 0..40 {
                    player.next_tick();
                    for side in player.mix() {
                        assert!(
                            side.is_finite() && side.abs() <= 1.0,
                            "{effect:X}{param:02X}"
                        );
                    }
                }
            }
        }
    }

    /// A looped sine under the first number, three channels of it in use.
    fn letter_song(mut module: Module, cells: &[(usize, Cell)]) -> Module {
        let data = generate(Shape::Sine, 32);
        module.samples[0] = Sample {
            loop_len: data.len(),
            data: data.into(),
            ..Sample::silent()
        };
        module.orders = vec![0];
        module.tempo = Tempo::default();
        module.desk = crate::module::Desk::default();
        let pattern = Arc::make_mut(&mut module.patterns[0]);
        *pattern = Pattern::new(6);
        for &(row, cell) in cells {
            *pattern.cell_mut(row, 0) = cell;
        }
        module
    }

    fn s3m_song(cells: &[(usize, Cell)]) -> Module {
        letter_song(crate::s3m::tests::song(), cells)
    }

    fn it_song(cells: &[(usize, Cell)]) -> Module {
        let mut module = letter_song(crate::it::tests::song(), cells);
        module.instruments[0] = crate::module::Instrument::plain_it(String::new(), 1);
        module
    }

    fn letter(key: u8, volume: u8, name: char, param: u8) -> Cell {
        Cell {
            key,
            sample: u8::from(key > 0 && key < 121),
            volume,
            effect: if name == '.' {
                0
            } else {
                name as u8 - b'A' + 1
            },
            param,
            ..Cell::default()
        }
    }

    /// The loudest value of every row.
    fn loud_rows(module: Module, rows: usize) -> Vec<f32> {
        let mut player = playing(module);
        (0..rows)
            .map(|_| {
                let row = (0..RATE * 12 / 100).map(|_| player.frame()[0].abs());
                row.fold(0.0, f32::max)
            })
            .collect()
    }

    #[test]
    fn s3m_and_it_sound_at_the_rate_of_the_sample() {
        for song in [
            s3m_song(&[(0, letter(49, 0, '.', 0))]),
            it_song(&[(0, letter(61, 0, '.', 0))]),
        ] {
            let mut player = playing(song);
            let frames: Vec<f32> = (0..RATE / 2).map(|_| player.frame()[0]).collect();
            let crossings = frames.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0);
            assert!((130..=132).contains(&crossings.count()));
        }
    }

    #[test]
    fn notes_end_in_their_own_ways() {
        let ended = |key| {
            let mut song = it_song(&[(0, letter(61, 0, '.', 0)), (1, letter(key, 0, '.', 0))]);
            song.instruments[0].fadeout = 512;
            loud_rows(song, 4)
        };
        for key in [KEY_CUT, KEY_OFF, KEY_FADE] {
            let rows = ended(key);
            assert!(rows[0] > 0.01 && rows[3] < 1e-6, "{key}: {rows:?}");
        }
    }

    #[test]
    fn an_old_note_goes_on_behind_the_new_one() {
        let cells = [
            (0, letter(61, 65, '.', 0)),
            // Nothing is heard of the new note.
            (1, letter(61, 1, '.', 0)),
        ];
        let cut = it_song(&cells);
        let mut goes_on = it_song(&cells);
        if let Some(traits) = &mut goes_on.instruments[0].traits {
            traits.farewell = crate::module::Farewell::Continue;
        }
        assert!(loud_rows(cut, 3)[2] < 1e-6);
        let rows = loud_rows(goes_on, 3);
        assert!((rows[2] - rows[0]).abs() < 0.001, "{rows:?}");
    }

    #[test]
    fn letters_change_volume_and_tempo() {
        let half = loud_rows(it_song(&[(0, letter(61, 33, '.', 0))]), 1)[0];
        let full = loud_rows(it_song(&[(0, letter(61, 65, '.', 0))]), 1)[0];
        assert!((half / full - 0.5).abs() < 0.02);
        let silent = loud_rows(it_song(&[(0, letter(61, 65, 'V', 0))]), 2);
        assert!(silent[1] < 1e-6);
        let mut player = playing(s3m_song(&[
            (0, letter(0, 0, 'A', 3)),
            (1, letter(0, 0, 'C', 0x12)),
        ]));
        player.mode = Mode::Pattern;
        assert_eq!(rows(&mut player, 3), [(0, 0), (0, 1), (0, 12)]);
        assert_eq!(player.tempo.speed, 3);
    }

    #[test]
    fn markers_are_passed_by() {
        use crate::module::{ORDER_END, ORDER_SKIP};
        let mut song = it_song(&[(0, letter(0, 0, 'C', 0))]);
        song.orders = vec![ORDER_SKIP, 0, ORDER_SKIP, 0, ORDER_END, 0];
        let mut player = playing(song);
        let orders: Vec<usize> = rows(&mut player, 3).into_iter().map(|(o, _)| o).collect();
        assert_eq!(orders, [1, 3, 1]);
        let mut song = it_song(&[]);
        song.orders = vec![ORDER_SKIP, ORDER_SKIP];
        assert!(
            (0..100_000)
                .zip(std::iter::repeat_with({
                    let mut player = playing(song);
                    move || player.frame()
                }))
                .all(|(_, frame)| frame == [0.0, 0.0])
        );
    }

    #[test]
    fn any_letter_keeps_the_sound_finite() {
        for name in 'A'..='Z' {
            for param in (0..=255).step_by(17) {
                for (song, key) in [(true, 61), (false, 49)] {
                    let cells = [
                        (0, letter(key, param, name, param)),
                        (1, letter(120, 0, name, param)),
                        (2, letter(1, param, name, 0)),
                    ];
                    let song = if song {
                        it_song(&cells)
                    } else {
                        s3m_song(&cells)
                    };
                    let mut player = playing(song);
                    let mut loudest = 0.0f32;
                    // A frame is cut off at 1, so the sum before it is what matters.
                    for _ in 0..RATE / 2 {
                        if player.frames_left <= 0.0 {
                            player.next_tick();
                            player.frames_left += f64::from(RATE) / 50.0;
                        }
                        player.frames_left -= 1.0;
                        let [left, right] = player.mix();
                        assert!(left.is_finite() && right.is_finite(), "{name}{param:02X}");
                        loudest = loudest.max(left.abs()).max(right.abs());
                    }
                    assert!(loudest <= 1.0, "{name}{param:02X}: {loudest}");
                }
            }
        }
    }
}

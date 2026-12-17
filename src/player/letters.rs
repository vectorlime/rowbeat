//! The channels of S3M and IT songs, the way ScreamTracker 3 and Impulse Tracker play them.
//!
//! In IT a note may go on when its channel already plays another one, so notes live apart from
//! channels: each channel has its own, and those left behind are in a common pool. Pitch is kept
//! as the rate of the sample; slides are in 64ths of a semitone or in four times the Amiga's units.

use std::f64::consts::TAU;

use super::{Voice, height, recall, retriggered, semitones_lower, up_or_down};
use crate::module::{
    Cell, Envelope, Farewell, KEY_CUT, KEY_FADE, KEY_OFF, Kind, MAX_CHANNELS, MAX_VOLUME, Module,
    Note, SURROUND, Sample,
};

/// Notes that may go on without a channel. When there are more, the quietest gives way.
const LEFT_BEHIND: usize = 160;
/// The rate of a sample is this divided by its period.
const CLOCK: f64 = 14_317_056.0;
const FULL_FADE: i32 = 1024;
/// A new level is reached, and a cut note dies, in this many seconds; at once it would click.
const RAMP: f32 = 0.003;
/// Slides to the note of the volume column, by its digit.
const SLIDE_SPEEDS: [u8; 10] = [0, 1, 4, 8, 16, 32, 64, 96, 128, 255];
const OPEN: u8 = 127;
/// Brings these songs to the loudness of the other formats.
const FULL_MIX: f32 = 160.0;

const fn letter(name: char) -> u8 {
    name as u8 - b'A' + 1
}

/// Values per second for a key of the sample.
pub(super) fn key_rate(kind: Kind, sample: &Sample, note: Note) -> f64 {
    let above = f64::from(note.key()) - f64::from(kind.middle());
    semitones_lower(f64::from(sample.rate), -above)
}

/// Moves the rate up by that many units.
fn slid(rate: f64, by: f64, kind: Kind) -> f64 {
    match kind {
        Kind::It { linear: true } => semitones_lower(rate, -by / 64.0),
        _ => {
            let period = CLOCK / rate.max(1.0) - by;
            CLOCK / period.clamp(8.0, 1e6)
        }
    }
}

/// Oscillator: 256 steps around, from -1 to 1.
#[derive(Clone, Copy, Default)]
struct Wave {
    at: u8,
    speed: u8,
    depth: u8,
    shape: u8,
}

impl Wave {
    fn set(&mut self, param: u8) {
        if param >> 4 != 0 {
            self.speed = param >> 4;
        }
        if param & 0xF != 0 {
            self.depth = param & 0xF;
        }
    }

    fn value(&self, seed: &mut u32) -> f64 {
        shape_value(self.shape, self.at, seed)
    }

    fn advance(&mut self) {
        self.at = self.at.wrapping_add(self.speed * 4);
    }
}

fn shape_value(shape: u8, at: u8, seed: &mut u32) -> f64 {
    let phase = f64::from(at) / 256.0;
    match shape & 3 {
        0 => (phase * TAU).sin(),
        1 => 1.0 - 2.0 * phase,
        2 if phase < 0.5 => 1.0,
        2 => 0.0,
        _ => random(seed),
    }
}

/// Between -1 and 1. No randomness of the system may be asked for in the audio thread.
fn random(seed: &mut u32) -> f64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    f64::from(*seed) / f64::from(u32::MAX) * 2.0 - 1.0
}

/// Resonant low-pass filter of IT.
#[derive(Clone, Copy, Default)]
struct Filter {
    on: bool,
    input: f32,
    once: f32,
    twice: f32,
    last: f32,
    before: f32,
}

impl Filter {
    /// `opening` comes from the envelope, 0..=1.
    fn tune(&mut self, cutoff: u8, resonance: u8, opening: f64, rate: f64) {
        let cutoff = f64::from(cutoff.min(OPEN)) * opening;
        self.on = cutoff < f64::from(OPEN) || resonance > 0;
        if !self.on {
            return;
        }
        let edge = (110.0 * 2f64.powf(0.25 + cutoff / 24.0)).min(rate / 2.0);
        let damping = 10f64.powf(-f64::from(resonance.min(OPEN)) * (24.0 / 128.0) / 20.0);
        let r = rate / (TAU * edge);
        let d = damping * r + damping - 1.0;
        let e = r * r;
        let whole = 1.0 + d + e;
        self.input = (1.0 / whole) as f32;
        self.once = ((d + 2.0 * e) / whole) as f32;
        self.twice = (-e / whole) as f32;
    }

    fn pass(&mut self, value: f32) -> f32 {
        if !self.on {
            return value;
        }
        let out = value * self.input + self.last * self.once + self.before * self.twice;
        // A strong resonance must not run away.
        let out = out.clamp(-4.0, 4.0);
        self.before = self.last;
        self.last = out;
        out
    }
}

/// Which envelopes work: the instrument says it, effects change it.
#[derive(Clone, Copy, Default)]
struct Lines {
    volume: bool,
    panning: bool,
    pitch: bool,
}

/// A sounding note with everything it keeps when its channel goes on without it.
#[derive(Clone, Copy, Default)]
struct Tone {
    voice: Voice,
    channel: usize,
    instrument: Option<usize>,
    key: u8,
    rate: f64,
    volume: i32,
    channel_volume: i32,
    /// 0..=64.
    pan: i32,
    surround: bool,
    key_on: bool,
    fading: bool,
    fade: i32,
    lines: Lines,
    volume_at: u16,
    panning_at: u16,
    pitch_at: u16,
    auto_at: u8,
    auto_depth: u32,
    /// Random parts, decided when the note starts.
    louder: f32,
    aside: f32,
    cutoff: u8,
    resonance: u8,
    filter: Filter,
    dying: bool,
    step: f64,
    fresh: bool,
    level: [f32; 2],
    goal: [f32; 2],
}

/// What the channel adds to its note for one tick.
#[derive(Clone, Copy)]
struct Bend {
    rate: f64,
    volume: f32,
    pan: f32,
}

impl Tone {
    fn let_go(&mut self, module: &Module) {
        self.key_on = false;
        if let Some(sample) = module.samples.get(self.voice.sample) {
            self.voice.release(sample);
        }
        let envelope = self.instrument.and_then(|i| module.instruments.get(i));
        let held = envelope.is_some_and(|i| self.lines.volume && !i.volume.has(Envelope::LOOP));
        // Without an envelope, or with one that never ends, only fading ends the note.
        if !held {
            self.fading = true;
        }
    }

    fn cut(&mut self) {
        self.dying = true;
    }

    fn finish_tick(&mut self, bend: Bend, module: &Module, global: i32, rate: f64, seed: &mut u32) {
        let desk = &module.desk;
        let mut volume = bend.volume / 64.0 * self.channel_volume as f32 / 64.0;
        let mut pan = self.pan as f32 + bend.pan + self.aside;
        let mut pitch = bend.rate;
        let mut opening = 1.0;
        let sample = module.samples.get(self.voice.sample);
        if let Some(sample) = sample {
            volume *= f32::from(sample.extra.volume) / 64.0;
            let vibrato = sample.extra.vibrato;
            if vibrato.depth > 0 {
                let most = u32::from(vibrato.depth) << 8;
                self.auto_depth = (self.auto_depth + u32::from(vibrato.sweep)).min(most);
                let depth = f64::from(self.auto_depth) / 256.0;
                let shape = match vibrato.shape {
                    1 => 1,
                    2 => 2,
                    3 => 3,
                    _ => 0,
                };
                let by = shape_value(shape, self.auto_at, seed) * depth;
                pitch = semitones_lower(pitch, -by / 64.0);
                self.auto_at = self.auto_at.wrapping_add(vibrato.rate);
            }
        }
        if let Some(instrument) = self.instrument.and_then(|i| module.instruments.get(i))
            && let Some(traits) = &instrument.traits
        {
            volume *= f32::from(traits.volume) / 128.0 * self.louder;
            if self.lines.volume && instrument.volume.count > 0 {
                volume *= height(&instrument.volume, self.volume_at) / 64.0;
                let last = instrument.volume.line().last().copied().unwrap_or_default();
                let next = following(&instrument.volume, self.volume_at, self.key_on);
                // The end of the line lets the note fade, and at zero it is over.
                if next == self.volume_at && next >= last.0 && !self.waits(&instrument.volume) {
                    self.fading = true;
                    self.dying |= last.1 == 0;
                }
                self.volume_at = next;
            }
            if self.lines.panning && instrument.panning.count > 0 {
                let way = height(&instrument.panning, self.panning_at) - 32.0;
                pan += way * (32.0 - (pan - 32.0).abs()) / 32.0;
                self.panning_at = following(&instrument.panning, self.panning_at, self.key_on);
            }
            if self.lines.pitch && traits.pitch.count > 0 {
                let at = height(&traits.pitch, self.pitch_at);
                if traits.pitch.has(Envelope::FILTER) {
                    opening = f64::from(at) / 64.0;
                } else {
                    // A unit is half a semitone.
                    pitch = semitones_lower(pitch, -f64::from(at - 32.0) / 2.0);
                }
                self.pitch_at = following(&traits.pitch, self.pitch_at, self.key_on);
            }
            if self.fading {
                self.fade = (self.fade - i32::from(instrument.fadeout)).max(0);
                self.dying |= self.fade == 0;
            }
            volume *= self.fade as f32 / FULL_FADE as f32;
        }
        self.filter.tune(self.cutoff, self.resonance, opening, rate);
        self.step = pitch / rate;
        let volume = volume.clamp(0.0, 1.0) * global as f32 / 128.0;
        let wide = if desk.stereo {
            f32::from(desk.separation) / 128.0
        } else {
            0.0
        };
        let right = 0.5 + (pan.clamp(0.0, 64.0) / 64.0 - 0.5) * wide;
        self.goal = if self.dying {
            [0.0; 2]
        } else if self.surround {
            [volume * 0.5, -volume * 0.5]
        } else {
            [(1.0 - right) * volume, right * volume]
        };
        if std::mem::take(&mut self.fresh) {
            self.level = self.goal;
        }
    }

    /// The envelope stands still only until the note is let go.
    fn waits(&self, envelope: &Envelope) -> bool {
        envelope.has(Envelope::LOOP) || (self.key_on && envelope.has(Envelope::SUSTAIN))
    }

    fn next(&mut self, module: &Module, ramp: f32) -> [f32; 2] {
        if !self.voice.active {
            return [0.0; 2];
        }
        let value = self.voice.next(module, self.step);
        let value = self.filter.pass(value);
        let mut sides = [0.0; 2];
        for (side, out) in sides.iter_mut().enumerate() {
            self.level[side] += (self.goal[side] - self.level[side]).clamp(-ramp, ramp);
            *out = value * self.level[side];
        }
        if self.dying && self.level == [0.0; 2] {
            self.voice.active = false;
        }
        sides
    }
}

/// Where a letter's value is remembered. Some letters share one place.
fn memory_of(effect: u8, kind: Kind, own_slide_memory: bool) -> usize {
    let name = char::from(b'A' + effect.clamp(1, 26) - 1);
    let place = if kind == Kind::S3m {
        match name {
            'D' | 'E' | 'F' | 'I' | 'J' | 'K' | 'L' | 'Q' | 'R' | 'S' => 'D',
            other => other,
        }
    } else {
        match name {
            'K' | 'L' => 'D',
            'F' => 'E',
            'G' if !own_slide_memory => 'E',
            other => other,
        }
    };
    usize::from(letter(place))
}

#[derive(Clone, Copy, Default)]
struct Channel {
    cell: Cell,
    number: u8,
    tone: Tone,
    volume: i32,
    strip_volume: i32,
    pan: i32,
    surround: bool,
    rate: f64,
    target: f64,
    vibrato: Wave,
    /// `Uxy` is four times finer than `Hxy`.
    fine_vibrato: bool,
    tremolo: Wave,
    panbrello: Wave,
    memory: [u8; 27],
    column_memory: u8,
    glissando: bool,
    high_offset: usize,
    farewell: Option<Farewell>,
    retrigger_count: u8,
    tremor_count: u8,
    tremor_silent: bool,
    cutoff: u8,
    resonance: u8,
    macro_number: u8,
    bend: Option<Bend>,
}

pub(super) struct Channels {
    own: [Channel; MAX_CHANNELS],
    behind: [Tone; LEFT_BEHIND],
    seed: u32,
}

impl Channels {
    pub(super) fn new(module: &Module) -> Self {
        Self {
            own: std::array::from_fn(|index| {
                let strip = module.desk.strips.get(index);
                let panning = strip.map_or(32, |strip| strip.panning);
                Channel {
                    strip_volume: strip.map_or(64, |strip| strip.volume).into(),
                    pan: if panning == SURROUND {
                        32
                    } else {
                        panning.into()
                    },
                    surround: panning == SURROUND,
                    cutoff: OPEN,
                    ..Channel::default()
                }
            }),
            behind: [Tone::default(); LEFT_BEHIND],
            seed: 0x9E37_79B9,
        }
    }

    pub(super) fn start_row(
        &mut self,
        index: usize,
        cell: Cell,
        module: &Module,
        state: &mut Song,
    ) {
        self.own[index].cell = cell;
        self.own[index].bend = None;
        if cell.effect != letter('I') {
            self.own[index].tremor_silent = false;
        }
        if self.delay_of(index, module.kind).is_none() {
            self.strike(index, module);
            self.own[index].start_volume_column(module);
        }
        self.start_effect(index, module, state);
    }

    /// On which tick the note of the row starts, if not at once.
    fn delay_of(&self, index: usize, kind: Kind) -> Option<u32> {
        let cell = self.own[index].cell;
        if cell.effect != letter('S') || cell.param >> 4 != 0xD {
            return None;
        }
        match (cell.param & 0xF, kind) {
            (0, Kind::S3m) => None,
            (0, _) => Some(1),
            (ticks, _) => Some(ticks.into()),
        }
    }

    fn strike(&mut self, index: usize, module: &Module) {
        let channel = &mut self.own[index];
        let cell = channel.cell;
        if cell.sample > 0 {
            channel.number = cell.sample;
        }
        match cell.key {
            KEY_OFF => channel.tone.let_go(module),
            KEY_CUT => channel.tone.cut(),
            KEY_FADE => channel.tone.fading = true,
            _ => {}
        }
        let note = Note::from_key(usize::from(cell.key));
        let slides = channel.slides_to_note() && channel.tone.voice.active && !channel.tone.dying;
        let mut started = false;
        if let Some(note) = note {
            let found = find(module, channel.number, note);
            match found {
                Some((sample, key)) if slides => {
                    channel.target = key_rate(module.kind, &module.samples[sample], key);
                }
                Some((sample, key)) => {
                    self.begin(index, module, sample, note, key);
                    started = true;
                }
                None => channel.tone.cut(),
            }
        }
        let channel = &mut self.own[index];
        if cell.sample > 0 && cell.key < KEY_FADE {
            // Which sample the number means may depend on the key.
            let key = note.map_or(channel.tone.key, Note::key);
            let sample = Note::from_key(key.into())
                .and_then(|note| find(module, cell.sample, note))
                .map(|(sample, _)| &module.samples[sample]);
            if let Some(sample) = sample {
                channel.volume = sample.volume.into();
            }
            if !started {
                channel.tone.restart_envelopes(module);
            }
        }
    }

    /// A new note; the old one gets what its instrument wants.
    fn begin(&mut self, index: usize, module: &Module, sample: usize, note: Note, key: Note) {
        let number = usize::from(self.own[index].number);
        let instrument = (!module.instruments.is_empty()).then(|| number - 1);
        self.part(index, module, instrument, sample, note);
        let channel = &mut self.own[index];
        let old = channel.tone;
        let played = &module.samples[sample];
        channel.rate = key_rate(module.kind, played, key);
        channel.target = channel.rate;
        channel.vibrato.at = 0;
        channel.tremolo.at = 0;
        channel.retrigger_count = 0;
        channel.tremor_count = 0;

        let mut tone = Tone {
            voice: Voice::start(sample, 0),
            channel: index,
            instrument,
            key: note.key(),
            key_on: true,
            fade: FULL_FADE,
            louder: 1.0,
            fresh: true,
            ..Tone::default()
        };
        tone.voice.holds = played.extra.sustain.len > 0;
        if let Some(traits) = instrument
            .and_then(|i| module.instruments.get(i))
            .and_then(|i| i.traits.as_ref())
        {
            if traits.panning & 128 == 0 {
                channel.pan = traits.panning.min(64).into();
                channel.surround = false;
            }
            let apart = i32::from(note.key()) - 1 - i32::from(traits.pitch_pan_centre);
            tone.aside = (apart * i32::from(traits.pitch_pan)) as f32 / 8.0;
            let random_volume = random(&mut self.seed) * f64::from(traits.random_volume) / 100.0;
            tone.louder = 1.0 + random_volume as f32;
            tone.aside += (random(&mut self.seed) * f64::from(traits.random_panning)) as f32;
            if traits.cutoff & 128 != 0 {
                channel.cutoff = traits.cutoff & 127;
            }
            if traits.resonance & 128 != 0 {
                channel.resonance = traits.resonance & 127;
            }
        }
        if played.extra.pans {
            channel.pan = (i32::from(played.panning) + 2) / 4;
            channel.surround = false;
        }
        tone.restart_envelopes(module);
        if old.instrument == instrument
            && let Some(instrument) = instrument.and_then(|i| module.instruments.get(i))
        {
            if instrument.volume.has(Envelope::CARRY) {
                tone.volume_at = old.volume_at;
            }
            if instrument.panning.has(Envelope::CARRY) {
                tone.panning_at = old.panning_at;
            }
            if instrument
                .traits
                .as_ref()
                .is_some_and(|t| t.pitch.has(Envelope::CARRY))
            {
                tone.pitch_at = old.pitch_at;
            }
        }
        channel.tone = tone;
        if channel.cell.effect == letter('O') {
            channel.start_from_offset(module);
        }
    }

    /// Sends the sounding note of the channel behind and ends those that are like the new one.
    fn part(
        &mut self,
        index: usize,
        module: &Module,
        instrument: Option<usize>,
        sample: usize,
        note: Note,
    ) {
        let of = |instrument: Option<usize>| {
            let instrument = instrument.and_then(|i| module.instruments.get(i));
            instrument.and_then(|i| i.traits.as_ref())
        };
        let mut old = self.own[index].tone;
        if old.voice.active && !old.dying {
            let wanted = of(old.instrument).map_or(Farewell::Cut, |traits| traits.farewell);
            match self.own[index].farewell.unwrap_or(wanted) {
                _ if old.instrument.is_none() => old.cut(),
                Farewell::Cut => old.cut(),
                Farewell::Continue => {}
                Farewell::Off => old.let_go(module),
                Farewell::Fade => old.fading = true,
            }
        }
        self.leave_behind(old);
        self.own[index].farewell = None;
        self.own[index].tone.voice.active = false;
        let Some(traits) = of(instrument) else {
            return;
        };
        for tone in &mut self.behind {
            let like = tone.voice.active
                && tone.channel == index
                && match traits.duplicates {
                    1 => tone.key == note.key() && tone.instrument == instrument,
                    2 => tone.voice.sample == sample && tone.instrument == instrument,
                    3 => tone.instrument == instrument,
                    _ => false,
                };
            if like {
                match traits.duplicate_action {
                    0 => tone.cut(),
                    1 => tone.let_go(module),
                    _ => tone.fading = true,
                }
            }
        }
    }

    fn leave_behind(&mut self, tone: Tone) {
        if !tone.voice.active || tone.fresh {
            return;
        }
        let loudness = |tone: &Tone| {
            if tone.voice.active {
                tone.level[0].abs() + tone.level[1].abs()
            } else {
                -1.0
            }
        };
        let quietest = self
            .behind
            .iter_mut()
            .min_by(|a, b| loudness(a).total_cmp(&loudness(b)));
        if let Some(place) = quietest {
            *place = tone;
        }
    }

    fn restart(&mut self, index: usize) {
        let tone = self.own[index].tone;
        if !tone.voice.active || tone.dying {
            return;
        }
        let mut old = tone;
        old.cut();
        self.leave_behind(old);
        let tone = &mut self.own[index].tone;
        let holds = tone.voice.holds;
        tone.voice = Voice::start(tone.voice.sample, 0);
        tone.voice.holds = holds;
        tone.fresh = true;
    }

    /// What effects do at the start of the row.
    fn start_effect(&mut self, index: usize, module: &Module, state: &mut Song) {
        let kind = module.kind;
        let it = kind.is_it();
        let channel = &mut self.own[index];
        let cell = channel.cell;
        let param = channel.recalled(module);
        let (high, low) = (param >> 4, param & 0xF);
        match name_of(cell.effect) {
            'D' => channel.volume = fine_slid(channel.volume, param, module),
            'E' | 'F' => {
                let way = if cell.effect == letter('F') {
                    1.0
                } else {
                    -1.0
                };
                let by = match high {
                    0xF => f64::from(low) * 4.0,
                    0xE => f64::from(low),
                    _ => 0.0,
                };
                if by > 0.0 {
                    channel.rate = slid(channel.rate, way * by, kind);
                    channel.target = channel.rate;
                }
            }
            'H' | 'U' => {
                channel.vibrato.set(cell.param);
                channel.fine_vibrato = cell.effect == letter('U');
            }
            'K' | 'L' => channel.volume = fine_slid(channel.volume, param, module),
            'M' if cell.param <= MAX_VOLUME => channel.strip_volume = cell.param.into(),
            'N' => channel.strip_volume = fine_slid(channel.strip_volume, param, module),
            'P' => {
                // The low half is to the right.
                if high == 0xF && low > 0 {
                    channel.pan = (channel.pan + i32::from(low)).min(64);
                } else if low == 0xF && high > 0 {
                    channel.pan = (channel.pan - i32::from(high)).max(0);
                }
            }
            'Q' if cell.key == 0 || cell.key >= KEY_FADE => self.retrigger(index, param),
            'R' => channel.tremolo.set(cell.param),
            'S' => self.start_special(index, param, module),
            'V' => {
                let most = if it { 128 } else { 64 };
                if cell.param <= most {
                    state.global = i32::from(cell.param) * if it { 1 } else { 2 };
                }
            }
            'W' => state.global = fine_slid_to(state.global, param, 128),
            'X' => {
                channel.surround = !it && cell.param == 0xA4;
                channel.pan = if it {
                    (i32::from(cell.param) + 2) / 4
                } else {
                    (i32::from(cell.param) / 2).min(64)
                };
            }
            'Y' => channel.panbrello.set(cell.param),
            // Only the first macro has a meaning everybody agrees on: the filter.
            'Z' if it && channel.macro_number == 0 => match cell.param {
                cutoff @ 0..=127 => channel.cutoff = cutoff,
                resonance @ 0x80..=0x8F => channel.resonance = (resonance - 0x80) * 8,
                _ => {}
            },
            _ => {}
        }
    }

    fn start_special(&mut self, index: usize, param: u8, module: &Module) {
        let it = module.kind.is_it();
        let value = param & 0xF;
        if param >> 4 == 0x7 && value < 3 {
            let behind = self.behind.iter_mut();
            for tone in behind.filter(|tone| tone.voice.active && tone.channel == index) {
                match value {
                    0 => tone.cut(),
                    1 => tone.let_go(module),
                    _ => tone.fading = true,
                }
            }
        }
        let channel = &mut self.own[index];
        let lines = &mut channel.tone.lines;
        match (param >> 4, value) {
            (0x1, _) => channel.glissando = value > 0,
            (0x2, _) if !it => {
                // The sixteen finetunes of MOD around the middle rate.
                let tuned = Sample {
                    rate: semitones_lower(8363.0, -(f64::from(value) - 8.0) / 8.0) as u32,
                    ..Sample::default()
                };
                if let Some(note) = Note::from_key(channel.cell.key.into()) {
                    channel.rate = key_rate(module.kind, &tuned, note);
                    channel.target = channel.rate;
                }
            }
            (0x3, _) => channel.vibrato.shape = value,
            (0x4, _) => channel.tremolo.shape = value,
            (0x5, _) => channel.panbrello.shape = value,
            (0x7, 0x3) => channel.farewell = Some(Farewell::Cut),
            (0x7, 0x4) => channel.farewell = Some(Farewell::Continue),
            (0x7, 0x5) => channel.farewell = Some(Farewell::Off),
            (0x7, 0x6) => channel.farewell = Some(Farewell::Fade),
            (0x7, 0x7 | 0x8) => lines.volume = value == 8,
            (0x7, 0x9 | 0xA) => lines.panning = value == 0xA,
            (0x7, 0xB | 0xC) => lines.pitch = value == 0xC,
            (0x8, _) => {
                channel.pan = (i32::from(value) * 64 + 7) / 15;
                channel.surround = false;
            }
            (0x9, 0x1) if it => channel.surround = true,
            (0xA, _) if it => channel.high_offset = usize::from(value) << 16,
            (0xF, _) if it => channel.macro_number = value,
            _ => {}
        }
    }

    /// Effects on the ticks between rows. `tick` counts from the start of the row.
    pub(super) fn continue_row(
        &mut self,
        index: usize,
        tick: u32,
        module: &Module,
        state: &mut Song,
    ) {
        let kind = module.kind;
        if self.delay_of(index, kind) == Some(tick) {
            self.strike(index, module);
            self.own[index].start_volume_column(module);
        }
        let channel = &mut self.own[index];
        channel.continue_volume_column(module);
        let cell = channel.cell;
        let param = channel.recalled(module);
        let (high, low) = (param >> 4, param & 0xF);
        match name_of(cell.effect) {
            'D' => channel.volume = slid_level(channel.volume, param),
            'E' if high < 0xE => channel.slide(-f64::from(param) * 4.0, kind),
            'F' if high < 0xE => channel.slide(f64::from(param) * 4.0, kind),
            'G' => channel.slide_to_target(f64::from(param) * 4.0, kind),
            'K' => channel.volume = slid_level(channel.volume, param),
            'L' => {
                let place = memory_of(letter('G'), kind, module.desk.own_slide_memory);
                channel.slide_to_target(f64::from(channel.memory[place]) * 4.0, kind);
                channel.volume = slid_level(channel.volume, param);
            }
            'N' => channel.strip_volume = slid_level(channel.strip_volume, param),
            'P' if low == 0 || high == 0 => {
                channel.pan = (channel.pan + i32::from(low) - i32::from(high)).clamp(0, 64);
            }
            'Q' => self.retrigger(index, param),
            'S' if high == 0xC && tick == u32::from(low.max(1)) => {
                if kind.is_it() || low > 0 {
                    channel.tone.cut();
                }
            }
            'T' if kind.is_it() => match high {
                0 => state.bpm = state.bpm.saturating_sub(low).max(32),
                1 => state.bpm = state.bpm.saturating_add(low),
                _ => {}
            },
            'W' => state.global = slid_level_to(state.global, param, 128),
            _ => {}
        }
    }

    /// `Qxy`: the note again every y ticks, louder or quieter each time.
    fn retrigger(&mut self, index: usize, param: u8) {
        let channel = &mut self.own[index];
        channel.retrigger_count = channel.retrigger_count.saturating_add(1);
        if channel.retrigger_count < (param & 0xF).max(1) {
            return;
        }
        channel.retrigger_count = 0;
        channel.volume = retriggered(channel.volume, param >> 4);
        self.restart(index);
    }

    /// The pitch and the loudness of this tick for every note.
    pub(super) fn finish_tick(&mut self, tick: u32, module: &Module, global: i32, rate: f64) {
        let Self { own, behind, seed } = self;
        for channel in &mut own[..module.channels()] {
            let bend = channel.bend(tick, module, seed);
            let tone = &mut channel.tone;
            if !tone.voice.active {
                continue;
            }
            tone.volume = channel.volume;
            tone.channel_volume = channel.strip_volume;
            tone.pan = channel.pan;
            tone.surround = channel.surround;
            tone.rate = channel.rate;
            tone.cutoff = channel.cutoff;
            tone.resonance = channel.resonance;
            tone.finish_tick(bend, module, global, rate, seed);
        }
        for tone in behind.iter_mut().filter(|tone| tone.voice.active) {
            let still = Bend {
                rate: tone.rate,
                volume: tone.volume as f32,
                pan: 0.0,
            };
            tone.finish_tick(still, module, global, rate, seed);
        }
    }

    pub(super) fn next(&mut self, module: &Module, rate: f64, muted: u64) -> [f32; 2] {
        let ramp = 1.0 / (RAMP * rate as f32);
        let own = self.own[..module.channels()].iter_mut();
        let tones = own.map(|channel| &mut channel.tone);
        let mut sides = [0.0; 2];
        for tone in tones.chain(&mut self.behind) {
            let [left, right] = tone.next(module, ramp);
            if muted >> tone.channel & 1 == 0 {
                sides[0] += left;
                sides[1] += right;
            }
        }
        sides.map(|side| side * f32::from(module.desk.mixing_volume) / FULL_MIX)
    }
}

/// What effects of any channel change for the whole song.
pub(super) struct Song {
    /// 0..=128.
    pub global: i32,
    pub bpm: u8,
}

fn name_of(effect: u8) -> char {
    char::from((b'A' - 1).saturating_add(effect))
}

/// The sample under a number of the sample column and the key it sounds at.
fn find(module: &Module, number: u8, note: Note) -> Option<(usize, Note)> {
    let index = usize::from(number).checked_sub(1)?;
    let (sample, key) = if module.instruments.is_empty() {
        (index, note)
    } else {
        module.instruments.get(index)?.voice(note)?
    };
    let there = module.samples.get(sample)?;
    (!there.data.is_empty()).then_some((sample, key))
}

impl Tone {
    fn restart_envelopes(&mut self, module: &Module) {
        self.key_on = true;
        self.fading = false;
        self.fade = FULL_FADE;
        self.volume_at = 0;
        self.panning_at = 0;
        self.pitch_at = 0;
        if let Some(instrument) = self.instrument.and_then(|i| module.instruments.get(i)) {
            let pitch = instrument.traits.as_ref().map(|traits| traits.pitch);
            self.lines = Lines {
                volume: instrument.volume.has(Envelope::ON),
                panning: instrument.panning.has(Envelope::ON),
                pitch: pitch.is_some_and(|pitch| pitch.has(Envelope::ON)),
            };
        }
    }
}

impl Channel {
    /// The value of the effect, or the remembered one when there is none.
    fn recalled(&mut self, module: &Module) -> u8 {
        let Cell { effect, param, .. } = self.cell;
        if effect == 0 {
            return param;
        }
        let place = memory_of(effect, module.kind, module.desk.own_slide_memory);
        recall(&mut self.memory[place], param)
    }

    fn slides_to_note(&self) -> bool {
        matches!(name_of(self.cell.effect), 'G' | 'L') || (194..=203).contains(&self.cell.volume)
    }

    /// The column holds one more than the file.
    fn start_volume_column(&mut self, module: &Module) {
        let mut remembered = |value: u8| i32::from(recall(&mut self.column_memory, value));
        match self.cell.volume.wrapping_sub(1) {
            volume @ 0..=64 => self.volume = volume.into(),
            by @ 65..=74 => self.volume = (self.volume + remembered(by - 65)).min(64),
            by @ 75..=84 => self.volume = (self.volume - remembered(by - 75)).max(0),
            panning @ 128..=192 => {
                self.pan = i32::from(panning) - 128;
                self.surround = false;
            }
            by @ 193..=202 => {
                let speed = SLIDE_SPEEDS[usize::from(by - 193)];
                let place = memory_of(letter('G'), module.kind, module.desk.own_slide_memory);
                recall(&mut self.memory[place], speed);
            }
            by @ 203..=212 if by > 203 => self.vibrato.depth = by - 203,
            _ => {}
        }
    }

    fn continue_volume_column(&mut self, module: &Module) {
        let kind = module.kind;
        match self.cell.volume.wrapping_sub(1) {
            by @ 85..=94 => {
                let by = recall(&mut self.column_memory, by - 85);
                self.volume = (self.volume + i32::from(by)).min(64);
            }
            by @ 95..=104 => {
                let by = recall(&mut self.column_memory, by - 95);
                self.volume = (self.volume - i32::from(by)).max(0);
            }
            by @ 105..=114 => self.slide(-f64::from(by - 105) * 16.0, kind),
            by @ 115..=124 => self.slide(f64::from(by - 115) * 16.0, kind),
            193..=202 => {
                let place = memory_of(letter('G'), kind, module.desk.own_slide_memory);
                self.slide_to_target(f64::from(self.memory[place]) * 4.0, kind);
            }
            _ => {}
        }
    }

    fn slide(&mut self, by: f64, kind: Kind) {
        if self.rate > 0.0 {
            self.rate = slid(self.rate, by, kind);
        }
    }

    fn slide_to_target(&mut self, by: f64, kind: Kind) {
        if self.rate <= 0.0 {
            return;
        }
        self.rate = if self.rate < self.target {
            slid(self.rate, by, kind).min(self.target)
        } else {
            slid(self.rate, -by, kind).max(self.target)
        };
    }

    fn start_from_offset(&mut self, module: &Module) {
        let place = usize::from(letter('O'));
        let offset = usize::from(recall(&mut self.memory[place], self.cell.param)) << 8;
        let offset = offset + self.high_offset;
        let len = module.samples[self.tone.voice.sample].data.len();
        // Beyond the end the newer program plays from the start, the older one the end.
        if offset < len {
            self.tone.voice.position = offset as f64;
        } else if module.kind.is_it() && module.desk.old_effects {
            self.tone.voice.position = len.saturating_sub(1) as f64;
        }
    }

    /// Arpeggio, vibrato, tremolo, tremor and panbrello of this tick.
    fn bend(&mut self, tick: u32, module: &Module, seed: &mut u32) -> Bend {
        let kind = module.kind;
        let old = module.desk.old_effects;
        let between_rows = tick > 0;
        let moves = between_rows || !old;
        let param = self.recalled(module);
        let name = name_of(self.cell.effect);
        let mut rate = self.rate;
        let mut volume = self.volume;
        let mut pan = 0.0;
        if self.glissando && self.slides_to_note() {
            let semitones = (12.0 * (rate / self.target).log2()).round();
            rate = semitones_lower(self.target, -semitones);
        }
        match name {
            'J' => {
                let semitones = match tick % 3 {
                    0 => 0,
                    1 => param >> 4,
                    _ => param & 0xF,
                };
                rate = semitones_lower(rate, -f64::from(semitones));
            }
            'R' => {
                let by = self.tremolo.value(seed) * f64::from(self.tremolo.depth) * 4.0;
                volume = (volume + by as i32).clamp(0, 64);
                if moves {
                    self.tremolo.advance();
                }
            }
            'I' => {
                if moves {
                    self.tremble(param, old);
                }
                if self.tremor_silent {
                    volume = 0;
                }
            }
            'Y' => {
                pan = (self.panbrello.value(seed) * f64::from(self.panbrello.depth) * 4.0) as f32;
                self.panbrello.advance();
            }
            _ => {}
        }
        if matches!(name, 'H' | 'U' | 'K') || (204..=213).contains(&self.cell.volume) {
            let fine = self.fine_vibrato && name != 'H';
            let unit = if old { 8.0 } else { 4.0 } / if fine { 4.0 } else { 1.0 };
            let by = self.vibrato.value(seed) * f64::from(self.vibrato.depth) * unit;
            rate = slid(rate, by, kind);
            if moves {
                self.vibrato.advance();
            }
        }
        Bend {
            rate,
            volume: volume as f32,
            pan,
        }
    }

    /// `Ixy`: heard for x ticks, silent for y; in the older program one more each.
    fn tremble(&mut self, param: u8, old: bool) {
        if self.tremor_count == 0 {
            self.tremor_silent = !self.tremor_silent;
            let ticks = if self.tremor_silent {
                param & 0xF
            } else {
                param >> 4
            };
            self.tremor_count = if old { ticks + 1 } else { ticks.max(1) };
        }
        self.tremor_count -= 1;
    }
}

/// Slides with an F in one half work once, at the start of the row.
fn is_fine(param: u8) -> bool {
    let (high, low) = (param >> 4, param & 0xF);
    (high == 0xF && low > 0) || (low == 0xF && high > 0)
}

fn fine_slid_to(level: i32, param: u8, most: i32) -> i32 {
    let (high, low) = (i32::from(param >> 4), i32::from(param & 0xF));
    let by = match (high, low) {
        (high, 0xF) if high > 0 => high,
        (0xF, low) if low > 0 => -low,
        _ => 0,
    };
    (level + by).clamp(0, most)
}

fn fine_slid(level: i32, param: u8, module: &Module) -> i32 {
    if module.desk.fast_slides && !is_fine(param) {
        return slid_level(level, param);
    }
    fine_slid_to(level, param, 64)
}

fn slid_level(level: i32, param: u8) -> i32 {
    slid_level_to(level, param, 64)
}

fn slid_level_to(level: i32, param: u8, most: i32) -> i32 {
    if is_fine(param) {
        return level;
    }
    (level + up_or_down(param)).clamp(0, most)
}

/// The place on the next tick.
fn following(envelope: &Envelope, at: u16, key_on: bool) -> u16 {
    let line = envelope.line();
    let place = |point: u8| line.get(usize::from(point)).map_or(0, |&(x, _)| x);
    let next = at.saturating_add(1);
    let round = |start: u8, end: u8| (next > place(end)).then(|| place(start));
    let back = if key_on && envelope.has(Envelope::SUSTAIN) {
        round(envelope.sustain, envelope.sustain_end)
    } else if envelope.has(Envelope::LOOP) {
        round(envelope.loop_start, envelope.loop_end)
    } else {
        None
    };
    back.unwrap_or_else(|| next.min(line.last().map_or(0, |&(x, _)| x)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelopes_go_round_until_let_go() {
        let mut envelope = Envelope {
            count: 3,
            sustain: 1,
            sustain_end: 1,
            flags: Envelope::ON | Envelope::SUSTAIN,
            ..Envelope::default()
        };
        envelope.points[1] = (4, 64);
        envelope.points[2] = (8, 0);
        let walk = |envelope: &Envelope, key_on, ticks: usize| {
            (0..ticks).fold(0, |at, _| following(envelope, at, key_on))
        };
        assert_eq!(walk(&envelope, true, 20), 4);
        assert_eq!(walk(&envelope, false, 20), 8);
        envelope.sustain_end = 2;
        assert_eq!(walk(&envelope, true, 9), 4);
    }

    #[test]
    fn the_filter_lets_low_sounds_through_and_stops_high_ones() {
        let loudness = |hertz: f32| {
            let mut filter = Filter::default();
            filter.tune(60, 0, 1.0, 48_000.0);
            (0..4_800)
                .map(|at| (at as f32 * hertz / 48_000.0 * std::f32::consts::TAU).sin())
                .map(|value| filter.pass(value).abs())
                .skip(2_400)
                .fold(0.0, f32::max)
        };
        assert!(loudness(60.0) > 0.8 && loudness(6_000.0) < 0.1);
        let mut open = Filter::default();
        open.tune(OPEN, 0, 1.0, 48_000.0);
        assert!(!open.on);
    }

    #[test]
    fn slides_go_up_by_semitones_or_by_periods() {
        let linear = slid(8363.0, 64.0 * 12.0, Kind::It { linear: true });
        assert!((linear - 16_726.0).abs() < 0.01);
        let period = CLOCK / slid(8363.0, 40.0, Kind::S3m);
        assert!((period - (CLOCK / 8363.0 - 40.0)).abs() < 0.01);
    }
}

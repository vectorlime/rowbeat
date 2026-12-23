//! The song itself: what a file of any format holds, with the limits of that format.
//!
//! Patterns and sample data sit behind `Arc`, so cloning a module for undo or for the audio
//! thread copies only pointers.

use std::ops::{Range, RangeInclusive};
use std::sync::Arc;

use crate::synth::Synth;

/// Rows of MOD and S3M patterns and of a new one anywhere.
pub const ROWS: usize = 64;
pub const MAX_ROWS: usize = 256;
pub const SAMPLE_SLOTS: usize = 31;
/// Instruments of XM.
pub const INSTRUMENT_SLOTS: usize = 128;
/// Samples and instruments of S3M and IT.
pub const LETTER_SLOTS: usize = 99;
pub const MAX_CHANNELS: usize = 64;
pub const MAX_VOLUME: u8 = 64;
pub const DEFAULT_CHANNELS: usize = 8;
/// Keys of XM, from C-0 to B-7.
pub const KEYS: usize = 96;
/// Keys of IT, from C-0 to B-9: the most there are.
pub const ALL_KEYS: usize = 120;
/// Instead of a key: lets the note go.
pub const KEY_OFF: u8 = 255;
/// Instead of a key in S3M and IT: silence at once.
pub const KEY_CUT: u8 = 254;
/// Instead of a key in IT: the note fades away.
pub const KEY_FADE: u8 = 253;
pub const CENTRE: u8 = 128;
pub const ENVELOPE_POINTS: usize = 25;
/// Values per second of an untuned sample at the middle C of its format.
pub const MIDDLE_RATE: u32 = 8363;
/// Panning of S3M and IT: 0 is left, 64 is right, and this is all around.
pub const SURROUND: u8 = 100;
/// In the order list of S3M and IT: a place to pass by and the end of the song.
pub const ORDER_SKIP: u8 = 254;
pub const ORDER_END: u8 = 255;

/// The format of the song, which decides what can be in it and how it sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mod,
    /// `linear` slides change the pitch evenly, the others imitate the Amiga.
    Xm {
        linear: bool,
    },
    S3m,
    It {
        linear: bool,
    },
}

impl Kind {
    pub fn is_xm(self) -> bool {
        matches!(self, Self::Xm { .. })
    }

    pub fn is_it(self) -> bool {
        matches!(self, Self::It { .. })
    }

    /// S3M and IT: effects are letters from A, and samples have a rate instead of tuning.
    pub fn has_letters(self) -> bool {
        matches!(self, Self::S3m | Self::It { .. })
    }

    /// The same format, whatever its settings.
    pub fn is_like(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }

    /// The greatest number of places in the order list.
    pub fn max_orders(self) -> usize {
        match self {
            Self::Mod => 128,
            Self::Xm { .. } => 256,
            Self::S3m | Self::It { .. } => 255,
        }
    }

    pub fn max_patterns(self) -> usize {
        match self {
            Self::Mod => 128,
            Self::Xm { .. } => 256,
            Self::S3m => 100,
            Self::It { .. } => 200,
        }
    }

    /// The greatest number in the sample column.
    pub fn max_sounds(self) -> usize {
        match self {
            Self::Mod => SAMPLE_SLOTS,
            Self::Xm { .. } => INSTRUMENT_SLOTS,
            Self::S3m | Self::It { .. } => LETTER_SLOTS,
        }
    }

    /// How many channels the editor makes.
    pub fn max_channels(self) -> usize {
        if self.is_it() { 64 } else { 32 }
    }

    /// Lengths of a pattern, if they can be chosen.
    pub fn pattern_rows(self) -> Option<RangeInclusive<usize>> {
        match self {
            Self::Xm { .. } => Some(1..=MAX_ROWS),
            Self::It { .. } => Some(1..=200),
            Self::Mod | Self::S3m => None,
        }
    }

    /// The key every sample is recorded at: C-2 of MOD, C-4 of XM and S3M, C-5 of IT. They all
    /// sound the same; MOD is counted like XM.
    pub fn middle(self) -> u8 {
        if self.is_it() { 61 } else { 49 }
    }

    /// The highest key to type.
    pub fn keys(self) -> usize {
        if self.is_it() { ALL_KEYS } else { KEYS }
    }

    pub fn title_len(self) -> usize {
        match self {
            Self::Mod | Self::Xm { .. } => 20,
            Self::S3m => 27,
            Self::It { .. } => 25,
        }
    }

    pub fn name_len(self) -> usize {
        match self {
            Self::Mod | Self::Xm { .. } => 22,
            Self::S3m => 27,
            Self::It { .. } => 25,
        }
    }
}

/// Amiga periods of the octave C-1..B-1; other octaves are halves and doubles of it.
const OCTAVE_1: [u16; 12] = [856, 808, 762, 720, 678, 640, 604, 570, 538, 508, 480, 453];
/// The three octaves every MOD player understands.
const PROTRACKER_PERIODS: [u16; 36] = [
    856, 808, 762, 720, 678, 640, 604, 570, 538, 508, 480, 453, //
    428, 404, 381, 360, 339, 320, 302, 285, 269, 254, 240, 226, //
    214, 202, 190, 180, 170, 160, 151, 143, 135, 127, 120, 113,
];
const NOTE_NAMES: [&str; 12] = [
    "C-", "C#", "D-", "D#", "E-", "F-", "F#", "G-", "G#", "A-", "A#", "B-",
];

/// The key of XM that sounds like C-1 of MOD.
pub const MOD_FIRST: u8 = 37;

/// A key: 1 is C-0. The three octaves of MOD are the keys from 37 to 72, as they are in XM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note(u8);

impl Note {
    /// A note of MOD: 0 is C-1, 35 is B-3.
    pub fn new(semitone: usize) -> Option<Self> {
        (semitone < PROTRACKER_PERIODS.len()).then(|| Self(MOD_FIRST + semitone as u8))
    }

    pub fn from_key(key: usize) -> Option<Self> {
        (1..=ALL_KEYS).contains(&key).then_some(Self(key as u8))
    }

    pub fn key(self) -> u8 {
        self.0
    }

    /// Notes outside the three octaves of MOD are moved into the nearest of them.
    pub fn period(self) -> u16 {
        let semitone = i32::from(self.0) - i32::from(MOD_FIRST);
        let octave = semitone.div_euclid(12).clamp(0, 2);
        PROTRACKER_PERIODS[(octave * 12 + semitone.rem_euclid(12)) as usize]
    }

    /// All notes of MOD from C-1 up, the way they are written.
    pub fn names() -> impl Iterator<Item = String> {
        PROTRACKER_PERIODS.into_iter().map(period_name)
    }

    /// The note with exactly this period. Files may hold periods between or beyond the notes.
    pub fn from_period(period: u16) -> Option<Self> {
        PROTRACKER_PERIODS
            .iter()
            .position(|&p| p == period)
            .and_then(Self::new)
    }

    pub fn transposed(self, semitones: i32, kind: Kind) -> Option<Self> {
        let key = usize::try_from(i32::from(self.0) + semitones).ok()?;
        if kind == Kind::Mod {
            key.checked_sub(usize::from(MOD_FIRST)).and_then(Self::new)
        } else {
            Self::from_key(key).filter(|_| key <= kind.keys())
        }
    }
}

fn key_name(key: u8) -> String {
    let semitone = usize::from(key - 1);
    format!("{}{}", NOTE_NAMES[semitone % 12], semitone / 12)
}

/// The closest note name of any period, including the octaves outside ProTracker's range.
pub fn period_name(period: u16) -> String {
    let semitone = semitone_of(period);
    let name = NOTE_NAMES[semitone.rem_euclid(12) as usize];
    format!("{name}{}", (semitone.div_euclid(12) + 1).clamp(0, 9))
}

/// The nearest semitone above C-1.
pub fn semitone_of(period: u16) -> i32 {
    let semitones = 12.0 * (f64::from(OCTAVE_1[0]) / f64::from(period.max(1))).log2();
    semitones.round() as i32
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    /// The note of MOD, zero means none. Kept raw so that a file survives loading and saving
    /// unchanged.
    pub period: u16,
    /// The note of the other formats: a key from 1, `KEY_OFF`, `KEY_CUT`, `KEY_FADE` or zero for
    /// none.
    pub key: u8,
    /// One-based number of the sample or, where there are instruments, of the instrument; zero
    /// means none.
    pub sample: u8,
    /// The volume column: in XM as it is in the file, in S3M and IT one more than in the file.
    /// Zero means nothing.
    pub volume: u8,
    /// In S3M and IT 1 is the effect A, 26 is Z.
    pub effect: u8,
    pub param: u8,
}

impl Cell {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn has_effect(&self) -> bool {
        self.effect != 0 || self.param != 0
    }

    pub fn set_note(&mut self, note: Note, kind: Kind) {
        if kind == Kind::Mod {
            self.period = note.period();
        } else {
            self.key = note.key();
        }
    }

    pub fn clear_note(&mut self) {
        self.period = 0;
        self.key = 0;
    }

    /// The note with a known place on the keyboard; MOD may have others.
    pub fn note(&self) -> Option<Note> {
        Note::from_period(self.period).or_else(|| Note::from_key(usize::from(self.key)))
    }

    pub fn has_note(&self) -> bool {
        self.period > 0 || self.key > 0
    }

    pub fn note_name(&self) -> Option<String> {
        match (self.period, self.key) {
            (0, 0) => None,
            (0, KEY_OFF) => Some("===".to_owned()),
            (0, KEY_CUT) => Some("^^^".to_owned()),
            (0, KEY_FADE) => Some("~~~".to_owned()),
            (0, key) => Some(key_name(key)),
            (period, _) => Some(period_name(period)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    channels: usize,
    cells: Vec<Cell>,
}

impl Pattern {
    pub fn new(channels: usize) -> Self {
        Self::with_rows(ROWS, channels)
    }

    pub fn with_rows(rows: usize, channels: usize) -> Self {
        Self {
            channels,
            cells: vec![Cell::default(); rows * channels],
        }
    }

    pub fn row_count(&self) -> usize {
        self.cells.len() / self.channels
    }

    /// New rows are empty, the ones cut off are lost.
    pub fn set_rows(&mut self, rows: usize) {
        self.cells.resize(rows * self.channels, Cell::default());
    }

    pub fn cell(&self, row: usize, channel: usize) -> Cell {
        self.cells[row * self.channels + channel]
    }

    pub fn cell_mut(&mut self, row: usize, channel: usize) -> &mut Cell {
        &mut self.cells[row * self.channels + channel]
    }

    pub fn rows(&self) -> impl Iterator<Item = &[Cell]> {
        self.cells.chunks_exact(self.channels)
    }

    pub fn is_empty(&self) -> bool {
        self.cells.iter().all(Cell::is_empty)
    }

    fn with_channels(&self, channels: usize) -> Self {
        let rows = self.row_count();
        let mut resized = Self::with_rows(rows, channels);
        for row in 0..rows {
            for channel in 0..channels.min(self.channels) {
                *resized.cell_mut(row, channel) = self.cell(row, channel);
            }
        }
        resized
    }
}

/// Recorded values. MOD has only 8-bit ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    Eight(Arc<Vec<i8>>),
    Sixteen(Arc<Vec<i16>>),
}

impl Default for Data {
    fn default() -> Self {
        Self::Eight(Arc::default())
    }
}

impl From<Vec<i8>> for Data {
    fn from(values: Vec<i8>) -> Self {
        Self::Eight(Arc::new(values))
    }
}

impl From<Vec<i16>> for Data {
    fn from(values: Vec<i16>) -> Self {
        Self::Sixteen(Arc::new(values))
    }
}

impl Data {
    pub fn len(&self) -> usize {
        match self {
            Self::Eight(values) => values.len(),
            Self::Sixteen(values) => values.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The value within -1..1.
    pub fn at(&self, index: usize) -> f32 {
        match self {
            Self::Eight(values) => f32::from(values[index]) / 128.0,
            Self::Sixteen(values) => f32::from(values[index]) / 32768.0,
        }
    }

    /// The middle between two sides of a stereo recording.
    pub fn mixed(&self, other: &Self) -> Self {
        match (self, other) {
            (Self::Eight(a), Self::Eight(b)) => {
                let pairs = a.iter().zip(b.iter());
                pairs
                    .map(|(a, b)| i8::midpoint(*a, *b))
                    .collect::<Vec<_>>()
                    .into()
            }
            (Self::Sixteen(a), Self::Sixteen(b)) => {
                let pairs = a.iter().zip(b.iter());
                pairs
                    .map(|(a, b)| i16::midpoint(*a, *b))
                    .collect::<Vec<_>>()
                    .into()
            }
            _ => self.clone(),
        }
    }

    pub fn bytes(&self) -> usize {
        match self {
            Self::Eight(values) => values.len(),
            Self::Sixteen(values) => values.len() * 2,
        }
    }
}

/// The part of a sample that repeats; without a length there is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Loop {
    pub start: usize,
    pub len: usize,
    pub ping_pong: bool,
}

impl Loop {
    /// How many values it takes to come back to the start.
    pub fn cycle(&self) -> usize {
        self.len * if self.ping_pong { 2 } else { 1 }
    }

    fn fit(&mut self, data: usize) {
        self.start = self.start.min(data);
        self.len = self.len.min(data - self.start);
        self.ping_pong &= self.len > 0;
    }
}

/// What only IT knows about a sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extra {
    /// Repeats until the note is let go.
    pub sustain: Loop,
    /// Multiplies every volume, 0..=64.
    pub volume: u8,
    /// Whether the panning of the sample applies.
    pub pans: bool,
    pub vibrato: Vibrato,
}

impl Default for Extra {
    fn default() -> Self {
        Self {
            sustain: Loop::default(),
            volume: 64,
            pans: false,
            vibrato: Vibrato::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    pub name: String,
    /// The name of the file it came from, in S3M and IT.
    pub file: String,
    /// The length is always even in MOD.
    pub data: Data,
    /// Eighths of a semitone, -8..=7, in MOD; its 128ths, -128..=127, in XM.
    pub finetune: i8,
    pub volume: u8,
    pub loop_start: usize,
    /// Zero means the sample does not loop.
    pub loop_len: usize,
    /// The loop goes there and back, in XM and IT.
    pub ping_pong: bool,
    /// Semitones added to every note, in XM.
    pub relative: i8,
    /// In XM and IT; 0 is left, 255 is right.
    pub panning: u8,
    /// Values per second at the middle C, in S3M and IT.
    pub rate: u32,
    pub extra: Extra,
    /// The settings the sound was made from, while its values are as they made them.
    pub synth: Option<Synth>,
}

impl Default for Sample {
    fn default() -> Self {
        Self {
            name: String::new(),
            file: String::new(),
            data: Data::default(),
            finetune: 0,
            volume: 0,
            loop_start: 0,
            loop_len: 0,
            ping_pong: false,
            relative: 0,
            panning: CENTRE,
            rate: MIDDLE_RATE,
            extra: Extra::default(),
            synth: None,
        }
    }
}

impl Sample {
    /// What an unused slot holds.
    pub fn silent() -> Self {
        Self {
            volume: MAX_VOLUME,
            ..Self::default()
        }
    }

    /// Forces the loops into the data. MOD stores words, so there they go onto even offsets.
    pub fn fix_loop(&mut self, kind: Kind) {
        let mut whole = self.main_loop();
        whole.fit(self.data.len());
        if kind == Kind::Mod {
            whole.start &= !1;
            whole.len &= !1;
            // One word is how MOD spells "no loop".
            if whole.len <= 2 {
                whole.len = 0;
            }
        }
        self.set_loop(whole);
        self.extra.sustain.fit(self.data.len());
    }

    pub fn main_loop(&self) -> Loop {
        Loop {
            start: self.loop_start,
            len: self.loop_len,
            ping_pong: self.ping_pong,
        }
    }

    pub fn set_loop(&mut self, to: Loop) {
        self.loop_start = to.start;
        self.loop_len = to.len;
        self.ping_pong = to.ping_pong;
    }

    /// The value between two recorded ones, as if the loop were written out again and again.
    pub fn between(&self, position: f64, repeated: &Loop) -> f32 {
        let index = position as usize;
        let a = self.unfolded(index, repeated);
        let b = self.unfolded(index + 1, repeated);
        a + (b - a) * position.fract() as f32
    }

    fn unfolded(&self, index: usize, repeated: &Loop) -> f32 {
        self.data
            .at(place_in(repeated, index).min(self.data.len() - 1))
    }
}

/// Which recorded value sounds at this place of the written out loop.
pub fn place_in(repeated: &Loop, index: usize) -> usize {
    let cycle = repeated.cycle();
    if cycle == 0 || index < repeated.start {
        return index;
    }
    let into = (index - repeated.start) % cycle;
    repeated.start
        + if into < repeated.len {
            into
        } else {
            cycle - 1 - into
        }
}

/// A line through points: the place in ticks and the height, 0..=64.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Envelope {
    pub points: [(u16, u16); ENVELOPE_POINTS],
    pub count: u8,
    /// Where it waits for the note to be let go.
    pub sustain: u8,
    /// In IT it waits going round from `sustain` to this point.
    pub sustain_end: u8,
    pub loop_start: u8,
    pub loop_end: u8,
    /// `ON` and the others.
    pub flags: u8,
}

impl Envelope {
    pub const ON: u8 = 1;
    pub const SUSTAIN: u8 = 2;
    pub const LOOP: u8 = 4;
    /// The next note goes on from the same place. Only in IT, like the next one.
    pub const CARRY: u8 = 8;
    /// The line moves the filter instead of the pitch.
    pub const FILTER: u8 = 0x80;

    pub fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0 && self.count > 0
    }

    /// The points in use.
    pub fn line(&self) -> &[(u16, u16)] {
        &self.points[..usize::from(self.count).min(ENVELOPE_POINTS)]
    }
}

/// The vibrato every note of the instrument has by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Vibrato {
    pub shape: u8,
    pub sweep: u8,
    pub depth: u8,
    pub rate: u8,
}

/// What becomes of a note when its channel plays another one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Farewell {
    #[default]
    Cut,
    Continue,
    Off,
    Fade,
}

/// What only instruments of IT have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Traits {
    pub file: String,
    /// For every key, the key that sounds, from 1, and the number of the sample, zero for none.
    pub table: [(u8, u8); ALL_KEYS],
    pub pitch: Envelope,
    pub farewell: Farewell,
    /// Which notes of the channel are the same: none, by key, by sample, by instrument.
    pub duplicates: u8,
    /// What becomes of those: cut, let go, fade.
    pub duplicate_action: u8,
    /// Higher notes move to the right of this key.
    pub pitch_pan: i8,
    pub pitch_pan_centre: u8,
    /// Multiplies every volume, 0..=128.
    pub volume: u8,
    /// 0..=64, or with 128 added if it does not apply.
    pub panning: u8,
    pub random_volume: u8,
    pub random_panning: u8,
    /// Of the filter, with 128 added if they apply.
    pub cutoff: u8,
    pub resonance: u8,
    /// Channel, program and bank of MIDI: kept for other programs.
    pub midi: [u8; 4],
}

impl Traits {
    /// All keys play this sample, or nothing if the number is zero.
    pub fn plain(number: u8) -> Self {
        Self {
            file: String::new(),
            table: std::array::from_fn(|key| (key as u8 + 1, number)),
            pitch: Envelope::default(),
            farewell: Farewell::Cut,
            duplicates: 0,
            duplicate_action: 0,
            pitch_pan: 0,
            pitch_pan_centre: 60,
            volume: 128,
            panning: 32 | 128,
            random_volume: 0,
            random_panning: 0,
            cutoff: 0,
            resonance: 0,
            midi: [0, 255, 255, 255],
        }
    }

    /// No key has a sample.
    pub fn is_blank(&self) -> bool {
        self.table.iter().all(|&(_, number)| number == 0)
    }
}

/// What XM and IT have around the samples.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instrument {
    pub name: String,
    /// In XM its samples among the module's: at least one, maybe without data.
    pub samples: Range<usize>,
    /// In XM, which of its samples every key plays.
    pub keymap: [u8; KEYS],
    /// Only in IT, where samples belong to nobody.
    pub traits: Option<Box<Traits>>,
    pub volume: Envelope,
    pub panning: Envelope,
    pub vibrato: Vibrato,
    pub fadeout: u16,
}

impl Instrument {
    /// One sample that sounds as it is.
    pub fn plain(name: String, sample: usize) -> Self {
        Self {
            name,
            samples: sample..sample + 1,
            keymap: [0; KEYS],
            traits: None,
            volume: Envelope::default(),
            panning: Envelope::default(),
            vibrato: Vibrato::default(),
            fadeout: 0,
        }
    }

    /// An instrument of IT; the number of the sample may be zero.
    pub fn plain_it(name: String, number: u8) -> Self {
        Self {
            samples: 0..0,
            traits: Some(Box::new(Traits::plain(number))),
            ..Self::plain(name, 0)
        }
    }

    /// Nothing in it changes how its only sample sounds.
    pub fn is_plain(&self) -> bool {
        let same = match &self.traits {
            Some(traits) => Self {
                traits: Some(Box::new(Traits {
                    file: traits.file.clone(),
                    ..Traits::plain(traits.table[0].1)
                })),
                ..Self::plain_it(self.name.clone(), 0)
            },
            None => Self::plain(self.name.clone(), self.samples.start),
        };
        *self
            == Self {
                fadeout: self.fadeout,
                ..same
            }
    }

    /// The sample listed first under its number.
    pub fn first_sample(&self) -> Option<usize> {
        match &self.traits {
            Some(traits) => traits
                .table
                .iter()
                .filter_map(|&(_, number)| usize::from(number).checked_sub(1))
                .min(),
            None => Some(self.samples.start),
        }
    }

    /// The sample of the key, if there is one, and the key it sounds at.
    pub fn voice(&self, note: Note) -> Option<(usize, Note)> {
        let key = usize::from(note.key()) - 1;
        if let Some(traits) = &self.traits {
            let (key, number) = *traits.table.get(key)?;
            let sample = usize::from(number).checked_sub(1)?;
            return Some((sample, Note::from_key(key.into())?));
        }
        let number = usize::from(*self.keymap.get(key)?);
        (number < self.samples.len()).then(|| (self.samples.start + number, note))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tempo {
    /// Ticks per row.
    pub speed: u8,
    pub bpm: u8,
}

impl Default for Tempo {
    fn default() -> Self {
        Self { speed: 6, bpm: 125 }
    }
}

impl Tempo {
    /// What the cell does to the tempo at the start of its row.
    pub fn follow(&mut self, cell: Cell, kind: Kind) {
        match (cell.effect, kind.has_letters()) {
            (0xF, false) => self.apply(cell.param),
            // A
            (1, true) if cell.param > 0 => self.speed = cell.param,
            // T
            (20, true) if cell.param >= 0x20 => self.bpm = cell.param,
            _ => {}
        }
    }

    /// Effect `Fxx`: small values are ticks per row, the rest are beats per minute.
    fn apply(&mut self, param: u8) {
        match param {
            0 => {}
            1..=0x1F => self.speed = param,
            _ => self.bpm = param,
        }
    }
}

/// How a channel of S3M and IT starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Strip {
    /// 0..=64 or `SURROUND`.
    pub panning: u8,
    pub volume: u8,
    pub muted: bool,
}

impl Default for Strip {
    fn default() -> Self {
        Self {
            panning: 32,
            volume: 64,
            muted: false,
        }
    }
}

/// Settings of the whole song in S3M and IT.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Desk {
    /// 0..=128.
    pub global_volume: u8,
    /// How loud a single channel is, 0..=128.
    pub mixing_volume: u8,
    /// 0..=128: at zero everything is in the middle.
    pub separation: u8,
    pub stereo: bool,
    /// Effects as in the older program: vibrato is deeper, tremor longer.
    pub old_effects: bool,
    /// The slide to a note has a memory of its own.
    pub own_slide_memory: bool,
    /// Volume slides of S3M work on the first tick too.
    pub fast_slides: bool,
    /// Always `MAX_CHANNELS` of them.
    pub strips: Vec<Strip>,
    pub message: Vec<u8>,
    /// MIDI settings of IT, kept as they are for other programs.
    pub macros: Arc<Vec<u8>>,
}

impl Default for Desk {
    fn default() -> Self {
        Self {
            global_volume: 128,
            mixing_volume: 48,
            separation: 128,
            stereo: true,
            old_effects: false,
            own_slide_memory: false,
            fast_slides: false,
            strips: vec![Strip::default(); MAX_CHANNELS],
            message: Vec::new(),
            macros: Arc::default(),
        }
    }
}

/// Places of the order list that are not patterns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marker {
    Skip,
    End,
}

/// One line in the list of sounds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sound {
    /// Counted from zero, what the sample column says: an instrument, if there are any.
    pub index: usize,
    pub sample: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub kind: Kind,
    pub title: String,
    /// What the song starts with.
    pub tempo: Tempo,
    pub desk: Desk,
    /// In XM who the samples belong to, in the same order; in IT there may be none.
    pub instruments: Vec<Instrument>,
    pub samples: Vec<Sample>,
    /// Pattern numbers in playing order; never empty. Every number exists in `patterns` or is a
    /// marker.
    pub orders: Vec<u8>,
    /// Order to continue from after the end; a value outside the song means the beginning.
    pub restart: u8,
    pub patterns: Vec<Arc<Pattern>>,
    /// What is at the places with markers.
    nothing: Arc<Pattern>,
    channels: usize,
}

impl Module {
    pub fn new(channels: usize) -> Self {
        Self::from_parts(
            channels,
            vec![Arc::new(Pattern::new(channels))],
            vec![Sample::silent(); SAMPLE_SLOTS],
        )
    }

    /// A MOD; what makes it another format is filled in by its reader.
    pub fn from_parts(channels: usize, patterns: Vec<Arc<Pattern>>, samples: Vec<Sample>) -> Self {
        Self {
            kind: Kind::Mod,
            title: String::new(),
            tempo: Tempo::default(),
            desk: Desk::default(),
            instruments: Vec::new(),
            samples,
            orders: vec![0],
            restart: 127,
            patterns,
            nothing: Arc::new(Pattern::new(channels)),
            channels,
        }
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn set_channels(&mut self, channels: usize) {
        self.channels = channels;
        for pattern in &mut self.patterns {
            *pattern = Arc::new(pattern.with_channels(channels));
        }
        self.nothing = Arc::new(Pattern::new(channels));
    }

    pub fn pattern_at(&self, order: usize) -> &Arc<Pattern> {
        match self.marker_at(order) {
            Some(_) => &self.nothing,
            None => &self.patterns[usize::from(self.orders[order])],
        }
    }

    pub fn marker_at(&self, order: usize) -> Option<Marker> {
        match self.orders[order] {
            ORDER_SKIP if self.kind.has_letters() => Some(Marker::Skip),
            ORDER_END if self.kind.has_letters() => Some(Marker::End),
            _ => None,
        }
    }

    /// Adds the patterns the order list mentions but the file does not have: those are empty.
    /// Returns whether the song has anything to play.
    pub fn complete_patterns(&mut self) -> bool {
        let places = 0..self.orders.len();
        let real = places.filter(|&order| self.marker_at(order).is_none());
        let Some(last) = real.map(|order| usize::from(self.orders[order])).max() else {
            return false;
        };
        while self.patterns.len() <= last {
            self.patterns.push(Arc::new(Pattern::new(self.channels)));
        }
        true
    }

    /// The channels the song's author switched off, a bit for each.
    pub fn muted(&self) -> u64 {
        if !self.kind.has_letters() {
            return 0;
        }
        let strips = self.desk.strips.iter().take(self.channels).enumerate();
        strips
            .filter(|(_, strip)| strip.muted)
            .fold(0, |mask, (index, _)| mask | 1 << index)
    }

    /// The numbers of the sample column with the samples behind them. Instruments of IT without
    /// samples are offered the free ones, so that something can be put into them.
    pub fn sounds(&self) -> Vec<Sound> {
        if self.instruments.is_empty() {
            let alone = |index| Sound {
                index,
                sample: index,
            };
            return (0..self.samples.len()).map(alone).collect();
        }
        let mut taken = vec![false; self.samples.len()];
        let mut tables = self.instruments.iter().filter_map(|i| i.traits.as_ref());
        for &(_, number) in tables.by_ref().flat_map(|traits| &traits.table) {
            if let Some(slot) = usize::from(number)
                .checked_sub(1)
                .filter(|&n| n < taken.len())
            {
                taken[slot] = true;
            }
        }
        let mut free = (0..self.samples.len())
            .filter(|&sample| !taken[sample] && self.samples[sample].data.is_empty());
        let mut sounds = Vec::new();
        for (index, instrument) in self.instruments.iter().enumerate() {
            let Some(traits) = &instrument.traits else {
                let own = instrument.samples.clone();
                sounds.extend(own.map(|sample| Sound { index, sample }));
                continue;
            };
            if traits.is_blank() {
                sounds.extend(free.next().map(|sample| Sound { index, sample }));
                continue;
            }
            let mut own: Vec<usize> = traits
                .table
                .iter()
                .filter_map(|&(_, number)| usize::from(number).checked_sub(1))
                .filter(|&sample| sample < self.samples.len())
                .collect();
            own.sort_unstable();
            own.dedup();
            sounds.extend(own.into_iter().map(|sample| Sound { index, sample }));
        }
        sounds
    }

    /// Whether the instrument has only this sample and sounds just like it.
    pub fn is_plain(&self, sound: Sound) -> bool {
        self.instruments
            .get(sound.index)
            .is_none_or(Instrument::is_plain)
    }

    /// After a sample of IT got something in it: its instrument starts to play it.
    pub fn connect(&mut self, sound: Sound) {
        if let Some(instrument) = self.instruments.get_mut(sound.index)
            && let Some(traits) = &mut instrument.traits
            && traits.is_blank()
        {
            for (_, number) in &mut traits.table {
                *number = sound.sample as u8 + 1;
            }
        }
    }

    /// The name under a number from the sample column.
    pub fn sound_name(&self, number: u8) -> Option<&str> {
        let index = usize::from(number).checked_sub(1)?;
        if self.instruments.is_empty() {
            self.samples.get(index).map(|s| s.name.as_str())
        } else {
            self.instruments.get(index).map(|i| i.name.as_str())
        }
    }

    /// The tempo a listener would have on reaching this place, reading the song straight through.
    pub fn tempo_at(&self, order: usize, row: usize) -> Tempo {
        let mut tempo = self.tempo;
        for index in 0..=order {
            let rows = if index == order { row } else { MAX_ROWS };
            for cells in self.pattern_at(index).rows().take(rows) {
                for cell in cells {
                    tempo.follow(*cell, self.kind);
                }
            }
        }
        tempo
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_notes_inside_and_outside_protracker_range() {
        assert_eq!(period_name(856), "C-1");
        assert_eq!(period_name(428), "C-2");
        assert_eq!(period_name(254), "A-2");
        assert_eq!(period_name(113), "B-3");
        assert_eq!(period_name(1712), "C-0");
        assert_eq!(period_name(57), "B-4");
    }

    #[test]
    fn transposing_stops_at_the_edges() {
        let lowest = Note::new(0);
        assert_eq!(lowest.and_then(|n| n.transposed(-1, Kind::Mod)), None);
        assert_eq!(
            lowest.and_then(|n| n.transposed(12, Kind::Mod)),
            Note::from_period(428)
        );
        assert_eq!(lowest.and_then(|n| n.transposed(36, Kind::Mod)), None);
    }

    #[test]
    fn changing_channels_keeps_the_remaining_notes() {
        let mut module = Module::new(8);
        let cell = Cell {
            period: 428,
            ..Cell::default()
        };
        *Arc::make_mut(&mut module.patterns[0]).cell_mut(5, 3) = cell;
        module.set_channels(4);
        assert_eq!(module.patterns[0].cell(5, 3), cell);
        module.set_channels(32);
        assert_eq!(module.patterns[0].cell(5, 3), cell);
        assert_eq!(module.patterns[0].rows().count(), ROWS);
    }

    #[test]
    fn tempo_follows_the_song_up_to_the_row() {
        let mut module = Module::new(4);
        let pattern = Arc::make_mut(&mut module.patterns[0]);
        *pattern.cell_mut(0, 0) = Cell {
            effect: 0xF,
            param: 3,
            ..Cell::default()
        };
        *pattern.cell_mut(10, 1) = Cell {
            effect: 0xF,
            param: 150,
            ..Cell::default()
        };
        assert_eq!(module.tempo_at(0, 0), Tempo::default());
        assert_eq!(module.tempo_at(0, 10), Tempo { speed: 3, bpm: 125 });
        assert_eq!(module.tempo_at(0, 11), Tempo { speed: 3, bpm: 150 });
    }
}

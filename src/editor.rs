//! The open song and everything that can be done to it, without any interface.

use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::Arc;

use crate::arrange::{self, Arrangement};
use crate::format::can_write;
use crate::module::{
    ALL_KEYS, CENTRE, Cell, Data, Extra, Instrument, KEY_CUT, KEY_OFF, Kind, MAX_VOLUME, Module,
    Note, Pattern, Sample, Sound,
};
use crate::synth::{self, Synth};
use crate::wave::{self, DRAWABLE, Point, Shape};

const UNDO_LIMIT: usize = 500;
pub const MAX_STEP: usize = 16;
/// Commands of the volume column besides the volume itself, from `6x` on: slides down and up,
/// the same at once, speed and depth of vibrato, panning, its slides and the slide to the note.
const VOLUME_COMMANDS: [char; 10] = ['-', '+', 'D', 'U', 'S', 'V', 'P', 'L', 'R', 'M'];
/// Effects of XM after the F, as they are typed.
const XM_EFFECTS: [char; 8] = ['G', 'H', 'K', 'L', 'P', 'R', 'T', 'X'];

/// The volume column of S3M and IT: the command, its first number and its greatest value. Those
/// after the panning are fine slides up and down, slides up and down, the same of the pitch, the
/// slide to the note and vibrato.
const LETTER_VOLUMES: [(char, u8, u8); 10] = [
    ('v', 0, 64),
    ('p', 128, 64),
    ('a', 65, 9),
    ('b', 75, 9),
    ('c', 85, 9),
    ('d', 95, 9),
    ('e', 105, 9),
    ('f', 115, 9),
    ('g', 193, 9),
    ('h', 203, 9),
];
/// S3M has only the first ones.
const S3M_VOLUMES: usize = 2;

/// Two octaves fit on the keyboard; these are the choices for the lower one.
pub fn octaves(kind: Kind) -> RangeInclusive<usize> {
    match kind {
        Kind::Mod => 1..=2,
        Kind::Xm { .. } | Kind::S3m => 0..=7,
        Kind::It { .. } => 0..=9,
    }
}

/// The octave of the key all samples are recorded at.
fn middle_octave(kind: Kind) -> usize {
    match kind {
        Kind::Mod => 2,
        _ => usize::from(kind.middle()) / 12,
    }
}

/// The command and the value in the volume column of S3M and IT.
fn letter_volume(volume: u8) -> Option<(usize, u8)> {
    let raw = volume.checked_sub(1)?;
    LETTER_VOLUMES
        .iter()
        .position(|&(_, first, most)| (first..=first + most).contains(&raw))
        .map(|command| (command, raw - LETTER_VOLUMES[command].1))
}

/// The volume column as it is shown, or nothing if it is empty.
pub fn volume_text(volume: u8, kind: Kind) -> Option<String> {
    if kind.has_letters() {
        let (command, value) = letter_volume(volume)?;
        return Some(format!("{}{value:02}", LETTER_VOLUMES[command].0));
    }
    match volume {
        0x10..=0x50 => Some(format!("{:02X}", volume - 0x10)),
        0x60.. => {
            let command = VOLUME_COMMANDS[usize::from(volume >> 4) - 6];
            Some(format!("{command}{:X}", volume & 0xF))
        }
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Note,
    SampleTens,
    SampleOnes,
    /// The letter in S3M and IT.
    VolumeCommand,
    /// Not in MOD, like the next one.
    VolumeHigh,
    VolumeLow,
    Effect,
    ParamHigh,
    ParamLow,
}

impl Column {
    const MOD: [Self; 6] = [
        Self::Note,
        Self::SampleTens,
        Self::SampleOnes,
        Self::Effect,
        Self::ParamHigh,
        Self::ParamLow,
    ];
    const XM: [Self; 8] = [
        Self::Note,
        Self::SampleTens,
        Self::SampleOnes,
        Self::VolumeHigh,
        Self::VolumeLow,
        Self::Effect,
        Self::ParamHigh,
        Self::ParamLow,
    ];

    const LETTERS: [Self; 9] = [
        Self::Note,
        Self::SampleTens,
        Self::SampleOnes,
        Self::VolumeCommand,
        Self::VolumeHigh,
        Self::VolumeLow,
        Self::Effect,
        Self::ParamHigh,
        Self::ParamLow,
    ];

    pub fn all(kind: Kind) -> &'static [Self] {
        match kind {
            Kind::Mod => &Self::MOD,
            Kind::Xm { .. } => &Self::XM,
            Kind::S3m | Kind::It { .. } => &Self::LETTERS,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub row: usize,
    pub channel: usize,
    pub column: Column,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub rows: RangeInclusive<usize>,
    pub channels: RangeInclusive<usize>,
}

/// Values edited as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Title,
    /// Length of the pattern.
    Rows,
    InstrumentName,
    SampleName,
    Volume,
    Finetune,
    Panning,
    Relative,
    /// Values per second at the middle C.
    Rate,
    LoopStart,
    LoopLength,
}

impl Field {
    pub fn max_len(self, kind: Kind) -> usize {
        match self {
            Self::Title => kind.title_len(),
            Self::InstrumentName | Self::SampleName => kind.name_len(),
            _ => 7,
        }
    }

    pub fn accepts(self, c: char, kind: Kind) -> bool {
        match self {
            Self::Title | Self::InstrumentName | Self::SampleName => can_write(kind, c),
            Self::Finetune | Self::Relative | Self::Panning => c == '-' || c.is_ascii_digit(),
            _ => c.is_ascii_digit(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewOrder {
    Empty,
    SamePattern,
    PatternCopy,
}

/// Why an arrangement does not fit into the song.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoRoom {
    Orders,
    Samples,
}

pub struct Editor {
    module: Arc<Module>,
    saved: Arc<Module>,
    pub path: Option<PathBuf>,
    undo: Vec<Arc<Module>>,
    redo: Vec<Arc<Module>>,
    order: usize,
    pub cursor: Cursor,
    /// The corner of the selection opposite to the cursor.
    anchor: Option<(usize, usize)>,
    /// The chosen line in the list of sounds.
    sound: Sound,
    pub octave: usize,
    pub step: usize,
    clipboard: Vec<Vec<Cell>>,
}

/// Where the samples of the arrangement go in the song.
struct Slots {
    module: Module,
    /// The number for the cells by the number of the sound.
    numbers: Vec<u8>,
}

impl Editor {
    pub fn new(module: Module, path: Option<PathBuf>) -> Self {
        let octave = middle_octave(module.kind);
        let sound = module.sounds().first().copied().unwrap_or_default();
        let module = Arc::new(module);
        Self {
            saved: Arc::clone(&module),
            module,
            path,
            undo: Vec::new(),
            redo: Vec::new(),
            order: 0,
            cursor: Cursor {
                row: 0,
                channel: 0,
                column: Column::Note,
            },
            anchor: None,
            sound,
            octave,
            step: 1,
            clipboard: Vec::new(),
        }
    }

    /// Opens another song, keeping what was copied and how notes are typed.
    pub fn replace(&mut self, module: Module, path: Option<PathBuf>) {
        let mut next = Self::new(module, path);
        let (from, to) = (self.module.kind, next.module.kind);
        // The keyboard goes on sounding the same.
        let octave = (self.octave + middle_octave(to)).saturating_sub(middle_octave(from));
        next.octave = octave.clamp(*octaves(to).start(), *octaves(to).end());
        next.step = self.step;
        next.clipboard = std::mem::take(&mut self.clipboard);
        for cell in next.clipboard.iter_mut().flatten() {
            *cell = cell.converted(from, to);
        }
        *self = next;
    }

    pub fn module(&self) -> &Arc<Module> {
        &self.module
    }

    pub fn order(&self) -> usize {
        self.order
    }

    pub fn mark_saved(&mut self, path: PathBuf) {
        self.saved = Arc::clone(&self.module);
        self.path = Some(path);
    }

    pub fn is_dirty(&self) -> bool {
        self.module != self.saved
    }

    pub fn pattern(&self) -> &Arc<Pattern> {
        self.module.pattern_at(self.order)
    }

    pub fn cell(&self) -> Cell {
        self.pattern().cell(self.cursor.row, self.cursor.channel)
    }

    pub fn sound(&self) -> Sound {
        self.sound
    }

    pub fn choose(&mut self, sound: Sound) {
        self.sound = sound;
    }

    pub fn current_sample(&self) -> &Sample {
        &self.module.samples[self.sound.sample]
    }

    // --- Undo ---

    fn edit(&mut self, change: impl FnOnce(&mut Module)) {
        let before = Arc::clone(&self.module);
        change(Arc::make_mut(&mut self.module));
        if self.module == before {
            self.module = before;
            return;
        }
        if self.undo.len() == UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.undo.push(before);
        self.redo.clear();
        self.keep_inside();
    }

    pub fn undo(&mut self) {
        if let Some(module) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.module, module));
            self.keep_inside();
        }
    }

    pub fn redo(&mut self) {
        if let Some(module) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.module, module));
            self.keep_inside();
        }
    }

    fn keep_inside(&mut self) {
        self.order = self.order.min(self.module.orders.len() - 1);
        let last = self.module.channels() - 1;
        let last_row = self.rows() - 1;
        self.cursor.row = self.cursor.row.min(last_row);
        self.cursor.channel = self.cursor.channel.min(last);
        self.anchor = self
            .anchor
            .map(|(row, channel)| (row.min(last_row), channel.min(last)));
    }

    /// Goes to another place of the song; its pattern may be shorter.
    pub fn go_to(&mut self, order: usize) {
        self.order = order;
        self.keep_inside();
    }

    /// Rows of the current pattern.
    pub fn rows(&self) -> usize {
        self.pattern().row_count()
    }

    // --- Cursor and selection ---

    /// Call before moving the cursor: keeps the selection growing or drops it.
    pub fn select(&mut self, extend: bool) {
        self.anchor = extend.then(|| {
            self.anchor
                .unwrap_or((self.cursor.row, self.cursor.channel))
        });
    }

    pub fn selection(&self) -> Option<Block> {
        let (row, channel) = self.anchor?;
        let Cursor {
            row: to_row,
            channel: to_channel,
            ..
        } = self.cursor;
        Some(Block {
            rows: row.min(to_row)..=row.max(to_row),
            channels: channel.min(to_channel)..=channel.max(to_channel),
        })
    }

    pub fn select_pattern(&mut self) {
        self.anchor = Some((0, 0));
        self.cursor.row = self.rows() - 1;
        self.cursor.channel = self.module.channels() - 1;
    }

    fn block(&self) -> Block {
        self.selection().unwrap_or(Block {
            rows: self.cursor.row..=self.cursor.row,
            channels: self.cursor.channel..=self.cursor.channel,
        })
    }

    pub fn move_rows(&mut self, by: isize) {
        let last = self.rows() - 1;
        self.cursor.row = self.cursor.row.saturating_add_signed(by).min(last);
    }

    pub fn move_channels(&mut self, by: isize) {
        let count = self.module.channels();
        self.cursor.channel = self.cursor.channel.saturating_add_signed(by).min(count - 1);
    }

    /// Moves between the columns, going on into the next channel.
    pub fn move_columns(&mut self, by: isize) {
        let columns = Column::all(self.module.kind);
        let per_channel = columns.len();
        let column = columns
            .iter()
            .position(|&column| column == self.cursor.column)
            .unwrap_or(0);
        let last = self.module.channels() * per_channel - 1;
        let place = (self.cursor.channel * per_channel + column)
            .saturating_add_signed(by)
            .min(last);
        self.cursor.channel = place / per_channel;
        self.cursor.column = columns[place % per_channel];
    }

    fn advance(&mut self) {
        self.cursor.row = (self.cursor.row + self.step) % self.rows();
    }

    // --- Cells ---

    fn edit_pattern(&mut self, change: impl FnOnce(&mut Pattern)) {
        // There is nothing to edit at a marker.
        if self.module.marker_at(self.order).is_some() {
            return;
        }
        let index = usize::from(self.module.orders[self.order]);
        self.edit(|module| change(Arc::make_mut(&mut module.patterns[index])));
    }

    /// The note of a piano key counted from the lower octave's C.
    pub fn note(&self, key: usize) -> Option<Note> {
        let kind = self.module.kind;
        if kind == Kind::Mod {
            Note::new((self.octave - 1) * 12 + key)
        } else {
            let key = self.octave * 12 + key + 1;
            Note::from_key(key).filter(|_| key <= kind.keys())
        }
    }

    pub fn put_note(&mut self, note: Note) {
        let Cursor { row, channel, .. } = self.cursor;
        let kind = self.module.kind;
        let sample = self.sound.index as u8 + 1;
        self.edit_pattern(|pattern| {
            let cell = pattern.cell_mut(row, channel);
            cell.set_note(note, kind);
            cell.sample = sample;
        });
        self.advance();
    }

    /// Writes the end of a note: in S3M it is cut, elsewhere let go. MOD has neither.
    pub fn put_key_off(&mut self) {
        match self.module.kind {
            Kind::Mod => {}
            Kind::S3m => self.put_end(KEY_CUT),
            Kind::Xm { .. } | Kind::It { .. } => self.put_end(KEY_OFF),
        }
    }

    pub fn put_key_cut(&mut self) {
        if self.module.kind.has_letters() {
            self.put_end(KEY_CUT);
        }
    }

    fn put_end(&mut self, key: u8) {
        let Cursor { row, channel, .. } = self.cursor;
        self.edit_pattern(|pattern| {
            let cell = pattern.cell_mut(row, channel);
            cell.key = key;
            cell.sample = 0;
        });
        self.advance();
    }

    /// Types a character under the cursor. Returns whether the column takes it.
    pub fn put_symbol(&mut self, symbol: char) -> bool {
        let symbol = symbol.to_ascii_uppercase();
        let digit = symbol.to_digit(16).map(|digit| digit as u8);
        let mut cell = self.cell();
        let kind = self.module.kind;
        match self.cursor.column {
            Column::Effect if kind.has_letters() => {
                if !symbol.is_ascii_uppercase() {
                    return false;
                }
                cell.effect = symbol as u8 - b'A' + 1;
            }
            Column::VolumeCommand => {
                let known = if kind == Kind::S3m {
                    &LETTER_VOLUMES[..S3M_VOLUMES]
                } else {
                    &LETTER_VOLUMES[..]
                };
                let typed = symbol.to_ascii_lowercase();
                let Some(&(_, first, most)) = known.iter().find(|(name, ..)| *name == typed) else {
                    return false;
                };
                let value = letter_volume(cell.volume).map_or(0, |(_, value)| value);
                cell.volume = first + value.min(most) + 1;
            }
            Column::VolumeHigh if kind.has_letters() => {
                return digit.is_some_and(|digit| self.put_digit(digit));
            }
            Column::Effect if digit.is_none() => {
                let number = symbol.to_digit(36).map(|number| number as u8);
                let known = kind.is_xm() && XM_EFFECTS.contains(&symbol);
                let Some(number) = number.filter(|_| known) else {
                    return false;
                };
                cell.effect = number;
            }
            Column::VolumeHigh => {
                let low = cell.volume & 0xF;
                cell.volume = match (digit, VOLUME_COMMANDS.iter().position(|&c| c == symbol)) {
                    (_, Some(command)) => (command as u8 + 6) << 4 | low,
                    (Some(digit @ 0..=4), None) => ((digit + 1) << 4 | low).min(0x50),
                    _ => return false,
                };
            }
            _ => return digit.is_some_and(|digit| self.put_digit(digit)),
        }
        let Cursor { row, channel, .. } = self.cursor;
        self.edit_pattern(|pattern| *pattern.cell_mut(row, channel) = cell);
        self.advance();
        true
    }

    /// Types a digit under the cursor. Returns whether the column takes it.
    pub fn put_digit(&mut self, digit: u8) -> bool {
        let Cursor {
            row,
            channel,
            column,
        } = self.cursor;
        let mut cell = self.cell();
        let decimal = digit < 10;
        let hexadecimal = self.module.kind.is_xm();
        let last = self.module.kind.max_sounds();
        let letters = self.module.kind.has_letters();
        match column {
            Column::VolumeHigh | Column::VolumeLow if letters && decimal => {
                let (command, value) = letter_volume(cell.volume).unwrap_or_default();
                let (_, first, most) = LETTER_VOLUMES[command];
                let value = if column == Column::VolumeHigh {
                    digit * 10 + value % 10
                } else {
                    value / 10 * 10 + digit
                };
                cell.volume = first + value.min(most) + 1;
            }
            Column::VolumeLow | Column::Effect if letters => return false,
            Column::SampleTens if hexadecimal => cell.sample = digit << 4 | cell.sample & 0x0F,
            Column::SampleOnes if hexadecimal => cell.sample = cell.sample & 0xF0 | digit,
            Column::SampleTens if decimal => {
                cell.sample = digit * 10 + cell.sample % 10;
                // 3 typed over 05 means one of the thirties, where 35 does not exist.
                if digit == 3 && usize::from(cell.sample) > last {
                    cell.sample = 30;
                }
            }
            Column::SampleOnes if decimal => cell.sample = cell.sample / 10 * 10 + digit,
            Column::VolumeLow if cell.volume < 0x10 => cell.volume = 0x10 | digit,
            Column::VolumeLow if cell.volume < 0x60 => {
                cell.volume = (cell.volume & 0xF0 | digit).min(0x50);
            }
            Column::VolumeLow => cell.volume = cell.volume & 0xF0 | digit,
            Column::Effect => cell.effect = digit,
            Column::ParamHigh => cell.param = digit << 4 | cell.param & 0x0F,
            Column::ParamLow => cell.param = cell.param & 0xF0 | digit,
            Column::Note
            | Column::SampleTens
            | Column::SampleOnes
            | Column::VolumeCommand
            | Column::VolumeHigh => return false,
        }
        if usize::from(cell.sample) > last {
            return false;
        }
        self.edit_pattern(|pattern| *pattern.cell_mut(row, channel) = cell);
        self.advance();
        true
    }

    /// Clears the selection, or only the part of the cell the cursor is on.
    pub fn clear(&mut self) {
        if let Some(block) = self.selection() {
            self.edit_block(&block, |cell| *cell = Cell::default());
            return;
        }
        let Cursor {
            row,
            channel,
            column,
        } = self.cursor;
        self.edit_pattern(|pattern| {
            let cell = pattern.cell_mut(row, channel);
            match column {
                Column::Note => {
                    cell.clear_note();
                    cell.sample = 0;
                }
                Column::VolumeCommand | Column::VolumeHigh | Column::VolumeLow => cell.volume = 0,
                Column::SampleTens | Column::SampleOnes => cell.sample = 0,
                Column::Effect | Column::ParamHigh | Column::ParamLow => {
                    cell.effect = 0;
                    cell.param = 0;
                }
            }
        });
        self.advance();
    }

    fn edit_block(&mut self, block: &Block, change: impl Fn(&mut Cell)) {
        self.edit_pattern(|pattern| {
            for row in block.rows.clone() {
                for channel in block.channels.clone() {
                    change(pattern.cell_mut(row, channel));
                }
            }
        });
    }

    /// Pushes the channel's notes down from the cursor; the last one falls out.
    pub fn insert_row(&mut self) {
        let Cursor { row, channel, .. } = self.cursor;
        self.edit_pattern(|pattern| {
            for to in (row + 1..pattern.row_count()).rev() {
                *pattern.cell_mut(to, channel) = pattern.cell(to - 1, channel);
            }
            *pattern.cell_mut(row, channel) = Cell::default();
        });
    }

    pub fn delete_row(&mut self) {
        let Cursor { row, channel, .. } = self.cursor;
        self.edit_pattern(|pattern| {
            let last = pattern.row_count() - 1;
            for to in row..last {
                *pattern.cell_mut(to, channel) = pattern.cell(to + 1, channel);
            }
            *pattern.cell_mut(last, channel) = Cell::default();
        });
    }

    pub fn copy(&mut self) {
        let block = self.block();
        let pattern = self.pattern();
        self.clipboard = block
            .rows
            .map(|row| {
                let channels = block.channels.clone();
                channels.map(|channel| pattern.cell(row, channel)).collect()
            })
            .collect();
    }

    pub fn cut(&mut self) {
        self.copy();
        let block = self.block();
        self.edit_block(&block, |cell| *cell = Cell::default());
    }

    /// Puts the copied cells at the selection's corner, dropping what does not fit.
    pub fn paste(&mut self) {
        let block = self.block();
        let (top, left) = (*block.rows.start(), *block.channels.start());
        let channels = self.module.channels();
        let cells = std::mem::take(&mut self.clipboard);
        self.edit_pattern(|pattern| {
            for (row, line) in (top..pattern.row_count()).zip(&cells) {
                for (channel, cell) in (left..channels).zip(line) {
                    *pattern.cell_mut(row, channel) = *cell;
                }
            }
        });
        self.clipboard = cells;
    }

    /// Moves all selected notes or, if any would leave the octaves, none of them.
    pub fn transpose(&mut self, semitones: i32) -> bool {
        let block = self.block();
        let kind = self.module.kind;
        let shifted = |cell: &Cell| cell.note()?.transposed(semitones, kind);
        let fits = {
            let pattern = self.pattern();
            block.rows.clone().all(|row| {
                block.channels.clone().all(|channel| {
                    let cell = pattern.cell(row, channel);
                    !cell.has_note() || cell.key > ALL_KEYS as u8 || shifted(&cell).is_some()
                })
            })
        };
        if fits {
            self.edit_block(&block, |cell| {
                if let Some(note) = shifted(cell) {
                    cell.set_note(note, kind);
                }
            });
        }
        fits
    }

    pub fn set_channels(&mut self, channels: usize) {
        self.edit(|module| module.set_channels(channels));
    }

    // --- Order list ---

    /// Adds a place after the current one. Returns false when the song is full.
    pub fn add_order(&mut self, kind: NewOrder) -> bool {
        let patterns = self.module.patterns.len();
        let limits = self.module.kind;
        if self.module.orders.len() >= limits.max_orders()
            || (kind != NewOrder::SamePattern && patterns >= limits.max_patterns())
        {
            return false;
        }
        let at = self.order;
        self.edit(|module| {
            let number = match kind {
                NewOrder::SamePattern => module.orders[at],
                NewOrder::Empty | NewOrder::PatternCopy => {
                    let pattern = if kind == NewOrder::Empty {
                        Arc::new(Pattern::new(module.channels()))
                    } else {
                        Arc::clone(module.pattern_at(at))
                    };
                    module.patterns.push(pattern);
                    patterns as u8
                }
            };
            module.orders.insert(at + 1, number);
        });
        self.go_to(at + 1);
        true
    }

    /// Writes the arrangement into the pattern at `order` if it is empty, otherwise into a new one
    /// right after it. Sounds the song already has are shared, the others take free slots.
    pub fn add_arrangement(&mut self, order: usize, made: &Arrangement) -> Result<(), NoRoom> {
        let at = order.min(self.module.orders.len() - 1);
        let fills = self.module.marker_at(at).is_none() && self.module.pattern_at(at).is_empty();
        let limits = self.module.kind;
        if !fills
            && (self.module.orders.len() >= limits.max_orders()
                || self.module.patterns.len() >= limits.max_patterns())
        {
            return Err(NoRoom::Orders);
        }
        let Slots { module, numbers } = self.slots_for(&made.sounds)?;
        let kind = module.kind;
        let channels = module.channels().max(arrange::CHANNELS);
        let mut pattern = Pattern::new(channels);
        for (row, cells) in made.pattern.rows().enumerate() {
            for (channel, cell) in cells.iter().enumerate() {
                let sample = match cell.sample {
                    0 => 0,
                    number => numbers[usize::from(number) - 1],
                };
                *pattern.cell_mut(row, channel) =
                    Cell { sample, ..*cell }.converted(Kind::Mod, kind);
            }
        }
        self.edit(|song| {
            *song = module;
            let module = song;
            module.set_channels(channels);
            if fills {
                let number = usize::from(module.orders[at]);
                module.patterns[number] = Arc::new(pattern);
            } else {
                module.orders.insert(at + 1, module.patterns.len() as u8);
                module.patterns.push(Arc::new(pattern));
            }
        });
        self.go_to(if fills { at } else { at + 1 });
        Ok(())
    }

    /// The song with these sounds in it.
    fn slots_for(&self, sounds: &[Sample]) -> Result<Slots, NoRoom> {
        let mut module = Module::clone(&self.module);
        let mut numbers = Vec::new();
        for sample in sounds {
            let sample = sample.converted(Kind::Mod, module.kind);
            let same = |slot: &Sample| {
                // Everything but the name and the volume, which every note says itself.
                *slot
                    == Sample {
                        name: slot.name.clone(),
                        file: slot.file.clone(),
                        volume: slot.volume,
                        ..sample.clone()
                    }
            };
            let lines = module.sounds();
            let unnamed = |sound: Sound| {
                let name = module.sound_name(sound.index as u8 + 1);
                module.samples[sound.sample].name.is_empty() && name.is_none_or(str::is_empty)
            };
            // Envelopes or several samples of an instrument would change the sound.
            let find = |fits: &dyn Fn(Sound, &Sample) -> bool| {
                let mut lines = lines.iter().copied();
                lines
                    .find(|&line| fits(line, &module.samples[line.sample]) && module.is_plain(line))
            };
            let sound = match find(&|_, slot| same(slot)) {
                Some(sound) => sound,
                None => {
                    // Song authors write messages in the names of empty samples and instruments.
                    let sound = find(&|line, slot| slot.data.is_empty() && unnamed(line))
                        .or_else(|| find(&|_, slot| slot.data.is_empty()))
                        .ok_or(NoRoom::Samples)?;
                    put_sample(&mut module, sound, sample);
                    sound
                }
            };
            numbers.push(sound.index as u8 + 1);
        }
        Ok(Slots { module, numbers })
    }

    /// The pattern itself stays and can be chosen again.
    pub fn remove_order(&mut self) {
        let at = self.order;
        if self.module.orders.len() > 1 {
            self.edit(|module| {
                module.orders.remove(at);
            });
        }
    }

    pub fn move_order(&mut self, by: isize) {
        let from = self.order;
        let to = from
            .saturating_add_signed(by)
            .min(self.module.orders.len() - 1);
        self.edit(|module| module.orders.swap(from, to));
        self.go_to(to);
    }

    /// Chooses another existing pattern for the current place.
    pub fn change_pattern(&mut self, by: isize) {
        let at = self.order;
        let last = self.module.patterns.len() - 1;
        let number = usize::from(self.module.orders[at])
            .saturating_add_signed(by)
            .min(last);
        self.edit(|module| module.orders[at] = number as u8);
    }

    // --- Samples ---

    fn edit_sample(&mut self, change: impl FnOnce(&mut Sample)) {
        let sound = self.sound;
        self.edit(|module| {
            let sample = &mut module.samples[sound.sample];
            change(sample);
            sample.fix_loop(module.kind);
            module.connect(sound);
        });
    }

    /// `from` is the format of the song the sample comes from.
    pub fn take_sample(&mut self, sample: &Sample, from: Kind) {
        let sound = self.sound;
        let sample = sample.converted(from, self.module.kind);
        self.edit(|module| put_sample(module, sound, sample));
    }

    /// Empties the slot together with its instrument, if that has no other samples.
    pub fn clear_sample(&mut self) {
        let Sound { index, sample } = self.sound;
        let alone = self.shares(self.sound.index) < 2;
        self.edit(|module| {
            module.samples[sample] = Sample::silent();
            if let Some(instrument) = module.instruments.get_mut(index)
                && alone
            {
                *instrument = if instrument.traits.is_some() {
                    Instrument::plain_it(String::new(), 0)
                } else {
                    Instrument::plain(String::new(), sample)
                };
            }
        });
    }

    /// How many samples there are under this number.
    fn shares(&self, index: usize) -> usize {
        let sounds = self.module.sounds();
        sounds.iter().filter(|sound| sound.index == index).count()
    }

    /// Replaces the data with a looped wave.
    pub fn generate(&mut self, shape: Shape, len: usize) {
        let data = wave::generate(shape, len);
        self.edit_sample(|sample| {
            sample.loop_start = 0;
            sample.loop_len = data.len();
            sample.ping_pong = false;
            sample.extra = Extra::default();
            sample.synth = None;
            sample.data = data.into();
        });
    }

    /// Makes the sound of the chosen slot from settings. A new `name` replaces only a missing one
    /// or that of another made sound; without one a nameless slot gets `synth::NAME`.
    /// With `continues` the sound made by the last call changes in place, so that a slider moved
    /// from press to release is one undo step. Returns whether a new undo step was made.
    pub fn synthesize(&mut self, synth: Synth, name: Option<&str>, continues: bool) -> bool {
        let current = self.current_sample();
        let kind = self.module.kind;
        let name: String = match name {
            Some(name) if current.name.is_empty() || current.synth.is_some() => name
                .chars()
                .filter(|&c| Field::SampleName.accepts(c, kind))
                .take(Field::SampleName.max_len(kind))
                .collect(),
            _ if current.name.is_empty() => synth::NAME.to_owned(),
            _ => current.name.clone(),
        };
        let mut sample = synth.render(name.trim()).converted(Kind::Mod, kind);
        // A volume set by hand stays while the sound is being tuned.
        if current.synth.is_some() {
            sample.volume = current.volume;
        }
        sample.synth = Some(synth);
        let sound = self.sound;
        if continues {
            put_sample(Arc::make_mut(&mut self.module), sound, sample);
            return false;
        }
        let before = Arc::clone(&self.module);
        self.edit(|module| put_sample(module, sound, sample));
        !Arc::ptr_eq(&before, &self.module)
    }

    pub fn can_draw(&self) -> bool {
        (1..=DRAWABLE).contains(&self.current_sample().data.len())
    }

    /// Puts the pen down at `from == to`, then follows it; the whole stroke is one undo step.
    pub fn draw(&mut self, from: Point, to: Point) {
        if from == to {
            self.undo.push(Arc::clone(&self.module));
            self.redo.clear();
        }
        let sample = &mut Arc::make_mut(&mut self.module).samples[self.sound.sample];
        // The settings would no longer make these values.
        sample.synth = None;
        let len = sample.data.len();
        match &mut sample.data {
            Data::Eight(values) => {
                let values = Arc::make_mut(values);
                wave::draw(len, from, to, |index, value| values[index] = value);
            }
            Data::Sixteen(values) => {
                let values = Arc::make_mut(values);
                wave::draw(len, from, to, |index, value| {
                    values[index] = i16::from(value) << 8;
                });
            }
        }
    }

    pub fn field(&self, field: Field) -> String {
        let sample = self.current_sample();
        match field {
            Field::Title => self.module.title.clone(),
            Field::Rows => self.rows().to_string(),
            Field::InstrumentName => {
                let instrument = self.module.instruments.get(self.sound.index);
                instrument.map(|i| i.name.clone()).unwrap_or_default()
            }
            Field::SampleName => sample.name.clone(),
            Field::Volume => sample.volume.to_string(),
            Field::Finetune => sample.finetune.to_string(),
            Field::Panning if self.module.kind.is_it() => {
                if sample.extra.pans {
                    (u16::from(sample.panning) + 2).div_euclid(4).to_string()
                } else {
                    "-".to_owned()
                }
            }
            Field::Panning => sample.panning.to_string(),
            Field::Rate => sample.rate.to_string(),
            Field::Relative => sample.relative.to_string(),
            Field::LoopStart => sample.loop_start.to_string(),
            Field::LoopLength => sample.loop_len.to_string(),
        }
    }

    /// Numbers are brought into their range; text that is no number changes nothing.
    pub fn set_field(&mut self, field: Field, text: &str) {
        match field {
            Field::Title => {
                let title = text.trim_end().to_owned();
                self.edit(|module| module.title = title);
                return;
            }
            Field::InstrumentName => {
                let name = text.trim_end().to_owned();
                let index = self.sound.index;
                self.edit(|module| {
                    if let Some(instrument) = module.instruments.get_mut(index) {
                        instrument.name = name;
                    }
                });
                return;
            }
            Field::SampleName => {
                let name = text.trim_end().to_owned();
                self.edit_sample(|sample| sample.name = name);
                return;
            }
            // A dash leaves the panning to the channel.
            Field::Panning if self.module.kind.is_it() && text == "-" => {
                self.edit_sample(|sample| {
                    sample.extra.pans = false;
                    sample.panning = CENTRE;
                });
                return;
            }
            _ => {}
        }
        let Ok(number) = text.parse::<i32>() else {
            return;
        };
        let size = usize::try_from(number).unwrap_or(0);
        if field == Field::Rows {
            if let Some(range) = self.module.kind.pattern_rows() {
                let rows = size.clamp(*range.start(), *range.end());
                self.edit_pattern(|pattern| pattern.set_rows(rows));
            }
            return;
        }
        let it = self.module.kind.is_it();
        let finest = if self.module.kind.is_xm() {
            -128..=127
        } else {
            -8..=7
        };
        self.edit_sample(|sample| match field {
            Field::Volume => sample.volume = number.clamp(0, i32::from(MAX_VOLUME)) as u8,
            Field::Finetune => {
                sample.finetune = number.clamp(*finest.start(), *finest.end()) as i8;
            }
            Field::Panning if it => {
                sample.extra.pans = true;
                sample.panning = (number.clamp(0, 64) * 4).min(255) as u8;
            }
            Field::Panning => sample.panning = number.clamp(0, 255) as u8,
            Field::Rate => sample.rate = number.clamp(100, 9_999_999) as u32,
            Field::Relative => sample.relative = number.clamp(-96, 95) as i8,
            Field::LoopStart => sample.loop_start = size,
            Field::LoopLength => sample.loop_len = size,
            Field::Title | Field::Rows | Field::InstrumentName | Field::SampleName => {}
        });
    }
}

/// Puts the sample into the slot, together with its name.
fn put_sample(module: &mut Module, sound: Sound, sample: Sample) {
    let sounds = module.sounds();
    let alone = sounds.iter().filter(|s| s.index == sound.index).count() < 2;
    if let Some(instrument) = module.instruments.get_mut(sound.index)
        && alone
    {
        instrument.name.clone_from(&sample.name);
    }
    module.samples[sound.sample] = sample;
    module.samples[sound.sample].fix_loop(module.kind);
    module.connect(sound);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::module::{ROWS, SAMPLE_SLOTS};
    use crate::{it, s3m, xm};

    /// Chooses a line of the list of sounds.
    fn choose(editor: &mut Editor, line: usize) {
        let sound = editor.module().sounds()[line];
        editor.choose(sound);
    }

    fn editor() -> Editor {
        Editor::new(Module::new(8), None)
    }

    fn with_note(key: usize) -> Editor {
        let mut editor = editor();
        if let Some(note) = editor.note(key) {
            editor.put_note(note);
        }
        editor.cursor.row = 0;
        editor
    }

    #[test]
    fn typing_notes_advances_and_can_be_undone() {
        let mut editor = editor();
        editor.step = 4;
        choose(&mut editor, 2);
        if let Some(note) = editor.note(0) {
            editor.put_note(note);
        }
        assert_eq!(editor.cursor.row, 4);
        let cell = editor.pattern().cell(0, 0);
        assert_eq!((cell.period, cell.sample), (428, 3));
        assert!(editor.is_dirty());
        editor.undo();
        assert!(!editor.is_dirty());
        editor.redo();
        assert_eq!(editor.pattern().cell(0, 0), cell);
    }

    #[test]
    fn keys_beyond_the_octaves_have_no_note() {
        assert!(editor().note(23).is_some());
        assert!(editor().note(24).is_none());
    }

    #[test]
    fn typing_digits() {
        let mut editor = editor();
        editor.step = 0;
        assert!(!editor.put_digit(1));
        for (column, digit) in [
            (Column::SampleOnes, 5),
            (Column::SampleTens, 2),
            (Column::Effect, 0xC),
            (Column::ParamHigh, 0x4),
            (Column::ParamLow, 0xF),
        ] {
            editor.cursor.column = column;
            assert!(editor.put_digit(digit));
        }
        let expected = Cell {
            period: 0,
            sample: 25,
            effect: 0xC,
            param: 0x4F,
            ..Cell::default()
        };
        assert_eq!(editor.cell(), expected);
        editor.cursor.column = Column::SampleTens;
        assert!(!editor.put_digit(4) && !editor.put_digit(0xA));
        assert_eq!(editor.cell(), expected);
        assert!(editor.put_digit(3));
        assert_eq!(editor.cell().sample, 30);
    }

    #[test]
    fn columns_lead_into_the_next_channel() {
        let mut editor = editor();
        editor.move_columns(-1);
        assert_eq!(
            (editor.cursor.channel, editor.cursor.column),
            (0, Column::Note)
        );
        editor.move_columns(6);
        assert_eq!(
            (editor.cursor.channel, editor.cursor.column),
            (1, Column::Note)
        );
        editor.move_columns(1000);
        assert_eq!(
            (editor.cursor.channel, editor.cursor.column),
            (7, Column::ParamLow)
        );
    }

    #[test]
    fn copying_a_block_to_the_edge_drops_the_rest() {
        let mut editor = with_note(0);
        let cell = editor.cell();
        editor.select(true);
        editor.move_rows(1);
        editor.move_channels(1);
        editor.cut();
        assert!(editor.pattern().is_empty());
        editor.select(false);
        editor.cursor.row = ROWS - 1;
        editor.cursor.channel = 7;
        editor.paste();
        assert_eq!(editor.pattern().cell(ROWS - 1, 7), cell);
    }

    #[test]
    fn transposing_is_all_or_nothing() {
        let mut editor = with_note(23);
        editor.cursor.row = 1;
        if let Some(note) = editor.note(0) {
            editor.put_note(note);
        }
        editor.cursor.row = 0;
        editor.select(true);
        editor.cursor.row = 1;
        assert!(!editor.transpose(1));
        assert_eq!(editor.pattern().cell(1, 0).period, 428);
        assert!(editor.transpose(-12));
        assert_eq!(editor.pattern().cell(0, 0).period, 226);
        assert_eq!(editor.pattern().cell(1, 0).period, 856);
    }

    #[test]
    fn rows_shift_only_in_their_channel() {
        let mut editor = with_note(0);
        let cell = editor.cell();
        editor.insert_row();
        assert_eq!(editor.pattern().cell(1, 0), cell);
        editor.delete_row();
        assert_eq!(editor.pattern().cell(0, 0), cell);
    }

    #[test]
    fn order_list() {
        let mut editor = with_note(0);
        assert!(editor.add_order(NewOrder::PatternCopy));
        assert_eq!(editor.module().orders, [0, 1]);
        assert!(!editor.pattern().is_empty());
        assert!(editor.add_order(NewOrder::Empty));
        assert!(editor.pattern().is_empty());
        editor.move_order(-1);
        assert_eq!(
            (editor.module().orders.as_slice(), editor.order),
            ([0, 2, 1].as_slice(), 1)
        );
        editor.change_pattern(-5);
        assert_eq!(editor.module().orders, [0, 0, 1]);
        for _ in 0..5 {
            editor.remove_order();
        }
        assert_eq!(editor.module().orders.len(), 1);
    }

    fn arrangement() -> Arrangement {
        let mut pattern = Pattern::new(arrange::CHANNELS);
        *pattern.cell_mut(0, 11) = Cell {
            period: 428,
            sample: 1,
            ..Cell::default()
        };
        Arrangement {
            pattern,
            sounds: vec![Sample {
                data: vec![1i8, 2].into(),
                ..Sample::default()
            }],
        }
    }

    #[test]
    fn an_arrangement_is_one_undo_step_and_shares_sounds() {
        let mut editor = with_note(0);
        editor.generate(Shape::Sine, 32);
        let before = Arc::clone(editor.module());
        assert_eq!(editor.add_arrangement(0, &arrangement()), Ok(()));
        assert_eq!((editor.order, editor.module().channels()), (1, 12));
        assert_eq!(editor.pattern().cell(0, 11).sample, 2);
        assert_eq!(editor.add_arrangement(1, &arrangement()), Ok(()));
        assert_eq!(editor.module().orders, [0, 1, 2]);
        assert!(editor.module().samples[2].data.is_empty());
        editor.undo();
        editor.undo();
        assert_eq!(*editor.module(), before);
    }

    #[test]
    fn an_arrangement_without_room_changes_nothing() {
        let mut editor = editor();
        for index in 0..SAMPLE_SLOTS {
            choose(&mut editor, index);
            editor.generate(Shape::Sine, 32);
        }
        let before = Arc::clone(editor.module());
        let refused = editor.add_arrangement(0, &arrangement());
        assert_eq!(refused, Err(NoRoom::Samples));
        assert_eq!(*editor.module(), before);
    }

    #[test]
    fn fewer_channels_bring_the_cursor_back() {
        let mut editor = editor();
        editor.cursor.channel = 7;
        editor.set_channels(4);
        assert_eq!(editor.cursor.channel, 3);
    }

    #[test]
    fn sample_fields_stay_in_range() {
        let mut editor = editor();
        editor.generate(Shape::Sine, 32);
        assert_eq!(editor.current_sample().loop_len, 32);
        for (field, text, expected) in [
            (Field::Volume, "99", "64"),
            (Field::Finetune, "-99", "-8"),
            (Field::Finetune, "-", "-8"),
            (Field::LoopStart, "9", "8"),
            (Field::LoopLength, "900", "24"),
        ] {
            editor.set_field(field, text);
            assert_eq!(editor.field(field), expected);
        }
    }

    #[test]
    fn a_stroke_is_one_undo_step() {
        let mut editor = editor();
        assert!(!editor.can_draw());
        editor.generate(Shape::Square, 16);
        let before = editor.current_sample().data.clone();
        let points = [0, 5, 9].map(|index| Point { index, value: 1 });
        editor.draw(points[0], points[0]);
        editor.draw(points[0], points[1]);
        editor.draw(points[1], points[2]);
        let data = &editor.current_sample().data;
        assert!((0..10).all(|index| data.at(index) * 128.0 == 1.0));
        editor.undo();
        assert_eq!(editor.current_sample().data, before);
    }

    #[test]
    fn a_sound_is_tuned_in_one_undo_step_and_drawing_forgets_its_settings() {
        use crate::synth::{Preset, Setting};
        for mut editor in [editor(), xm_editor()] {
            choose(&mut editor, 1);
            let kick = Preset::Kick.synth();
            let named = editor.current_sample().name.clone();
            assert!(editor.synthesize(kick, Some("kick"), false));
            assert!(!editor.synthesize(Setting::Decay.with(kick, 100), None, true));
            let sample = editor.current_sample();
            assert_eq!(sample.synth.map(|s| s.decay_ms), Some(100));
            let name = if named.is_empty() { "kick" } else { &named };
            assert_eq!(sample.name, name);
            assert!(!sample.data.is_empty());
            editor.undo();
            assert!(!editor.is_dirty());
        }
        let mut editor = editor();
        editor.synthesize(Preset::Lead.synth(), Some("лид lead"), false);
        assert_eq!(editor.current_sample().name, "lead");
        editor.synthesize(Preset::Bass.synth(), Some("bass"), false);
        assert_eq!(editor.current_sample().name, "bass");
        editor.generate(Shape::Saw, 16);
        assert_eq!(editor.current_sample().synth, None);
        editor.synthesize(Preset::Pad.synth(), Some("pad"), false);
        assert_eq!(editor.current_sample().name, "bass");
    }

    fn xm_editor() -> Editor {
        Editor::new(xm::tests::song(), None)
    }

    #[test]
    fn xm_has_its_own_columns_and_limits() {
        let mut editor = xm_editor();
        editor.step = 0;
        choose(&mut editor, 1);
        assert_eq!(editor.octave, 4);
        if let Some(note) = editor.note(0) {
            editor.put_note(note);
        }
        for (column, symbol) in [
            (Column::VolumeLow, 'f'),
            (Column::VolumeHigh, '4'),
            (Column::Effect, 'x'),
            (Column::ParamLow, 'a'),
        ] {
            editor.cursor.column = column;
            assert!(editor.put_symbol(symbol), "{symbol}");
        }
        let cell = editor.cell();
        // The second sample belongs to the first instrument.
        assert_eq!((cell.key, cell.sample, cell.volume), (49, 1, 0x50));
        assert_eq!((cell.effect, cell.param), (33, 0x0A));
        editor.cursor.column = Column::VolumeHigh;
        assert!(!editor.put_symbol('9') && editor.put_symbol('v'));
        assert_eq!(
            volume_text(editor.cell().volume, editor.module().kind).as_deref(),
            Some("V0")
        );
        editor.cursor.column = Column::Effect;
        assert!(!editor.put_symbol('z'));
        editor.cursor.column = Column::SampleTens;
        assert!(editor.put_symbol('7') && !editor.put_symbol('8'));
        editor.put_key_off();
        assert_eq!(editor.cell().key, KEY_OFF);
    }

    #[test]
    fn the_cursor_stays_in_patterns_of_any_length() {
        let mut editor = xm_editor();
        editor.go_to(1);
        editor.move_rows(isize::MAX);
        assert_eq!(editor.cursor.row, 255);
        editor.go_to(0);
        assert_eq!(editor.cursor.row, 19);
        editor.set_field(Field::Rows, "999");
        assert_eq!(editor.rows(), 256);
        editor.select_pattern();
        editor.set_field(Field::Rows, "0");
        assert_eq!((editor.rows(), editor.cursor.row), (1, 0));
        editor.undo();
        editor.undo();
        assert!(!editor.is_dirty());
    }

    #[test]
    fn an_arrangement_fits_into_xm() {
        let mut editor = xm_editor();
        assert_eq!(editor.add_arrangement(0, &arrangement()), Ok(()));
        let cell = editor.pattern().cell(0, 11);
        assert_eq!((cell.key, cell.period, cell.sample), (49, 0, 2));
        assert_eq!(editor.add_arrangement(1, &arrangement()), Ok(()));
        assert_eq!(editor.pattern().cell(0, 11).sample, 2);
    }

    #[test]
    fn copied_notes_go_into_another_format() {
        let mut editor = with_note(0);
        editor.copy();
        editor.replace(xm::tests::song(), None);
        assert_eq!(editor.octave, 4);
        editor.paste();
        assert_eq!(editor.cell().key, 49);
    }

    #[test]
    fn a_sample_is_taken_and_cleared_with_its_instrument() {
        let mut editor = xm_editor();
        choose(&mut editor, 4);
        let sound = Sample {
            name: "bass".into(),
            data: vec![1i8, 2].into(),
            finetune: 2,
            ..Sample::silent()
        };
        editor.take_sample(&sound, Kind::Mod);
        assert_eq!(editor.field(Field::InstrumentName), "bass");
        assert_eq!(editor.current_sample().finetune, 32);
        editor.clear_sample();
        assert_eq!(*editor.module(), editor.saved);
    }

    #[test]
    fn s3m_and_it_are_typed_with_letters() {
        for (song, octave, middle) in [(s3m::tests::song(), 4, 49), (it::tests::song(), 5, 61)] {
            let mut editor = Editor::new(song, None);
            editor.step = 0;
            assert_eq!(editor.octave, octave);
            if let Some(note) = editor.note(0) {
                editor.put_note(note);
            }
            for (column, symbol) in [
                (Column::VolumeHigh, '4'),
                (Column::VolumeLow, '8'),
                (Column::Effect, 'd'),
                (Column::ParamLow, '4'),
            ] {
                editor.cursor.column = column;
                assert!(editor.put_symbol(symbol), "{symbol}");
            }
            let cell = editor.cell();
            assert_eq!((cell.key, cell.sample, cell.volume), (middle, 1, 49));
            assert_eq!((cell.effect, cell.param), (4, 0x04));
            editor.cursor.column = Column::Effect;
            assert!(!editor.put_symbol('1'));
            editor.cursor.column = Column::VolumeCommand;
            assert!(editor.put_symbol('p') && !editor.put_symbol('x'));
            let kind = editor.module().kind;
            assert_eq!(editor.put_symbol('g'), kind.is_it());
            let shown = volume_text(editor.cell().volume, kind);
            let expected = if kind.is_it() { "g09" } else { "p48" };
            assert_eq!(shown.as_deref(), Some(expected));
            editor.put_key_cut();
            assert_eq!(editor.cell().key, KEY_CUT);
        }
    }

    #[test]
    fn nothing_is_written_at_a_marker() {
        let mut editor = Editor::new(it::tests::song(), None);
        editor.go_to(1);
        if let Some(note) = editor.note(0) {
            editor.put_note(note);
        }
        assert!(!editor.is_dirty() && editor.pattern().is_empty());
        editor.change_pattern(-1);
        assert_eq!(editor.module().orders[1], 1);
    }

    #[test]
    fn an_arrangement_fits_into_s3m_and_it() {
        for song in [s3m::tests::song(), it::tests::song()] {
            let mut editor = Editor::new(song, None);
            let middle = editor.module().kind.middle();
            assert_eq!(editor.add_arrangement(0, &arrangement()), Ok(()));
            let cell = editor.pattern().cell(0, 11);
            assert_eq!(cell.key, middle);
            let sounds = editor.module().sounds();
            let number = usize::from(cell.sample) - 1;
            let sound = sounds.iter().find(|sound| sound.index == number);
            let sample = sound.map(|sound| &editor.module().samples[sound.sample]);
            assert_eq!(sample.map(|sample| sample.data.len()), Some(2));
        }
    }

    #[test]
    fn a_wave_goes_into_a_blank_instrument_of_it() {
        let mut editor = Editor::new(it::tests::song(), None);
        let line = editor.module().sounds().iter().position(|s| s.index == 3);
        choose(&mut editor, line.unwrap_or_default());
        assert_eq!(editor.sound().index, 3);
        editor.generate(Shape::Sine, 32);
        assert_eq!(editor.current_sample().data.len(), 32);
        assert!(editor.module().sounds().contains(&editor.sound()));
        editor.set_field(Field::Panning, "64");
        assert_eq!(editor.field(Field::Panning), "64");
        editor.set_field(Field::Panning, "-");
        assert_eq!(editor.field(Field::Panning), "-");
        editor.clear_sample();
        assert_eq!(*editor.module(), editor.saved);
    }
}

//! The pattern: channels side by side, rows downwards.

use std::sync::Arc;

use gpui::{
    Bounds, Canvas, Hsla, Pixels, Point, SharedString, TextAlign, TextRun, Window, canvas, fill,
    font, point, prelude::*, px, size,
};

use super::style;
use crate::editor::{Block, Column, Cursor, volume_text};
use crate::module::{Cell, Kind, Pattern};
use crate::text;

const FONT_SIZE: f32 = 13.0;
/// Menlo is 0.602 of its size wide.
const CHAR: f32 = FONT_SIZE * 0.602;
const ROW: f32 = 18.0;
const HEADER: f32 = 26.0;
const NUMBERS: f32 = 34.0;
const PADDING: f32 = 9.0;

/// `C-2 01 C40` in MOD, `C-4 01 40 C40` in XM, `C-5 01 v64 D04` in S3M and IT.
fn cell_chars(kind: Kind) -> usize {
    match kind {
        Kind::Mod => 10,
        Kind::Xm { .. } => 13,
        Kind::S3m | Kind::It { .. } => 14,
    }
}

fn channel_width(kind: Kind) -> f32 {
    CHAR * cell_chars(kind) as f32 + PADDING * 2.0
}

/// Which part of the pattern is on the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Scroll {
    pub row: usize,
    pub channel: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    pub rows: usize,
    pub channels: usize,
}

impl Room {
    /// The room for a pattern of this kind and length.
    pub fn within(width: f32, height: f32, kind: Kind, rows: usize) -> Self {
        Self {
            rows: (((height - HEADER) / ROW).max(1.0) as usize).min(rows),
            channels: ((width - NUMBERS) / channel_width(kind)).max(1.0) as usize,
        }
    }
}

impl Scroll {
    pub fn clamp(self, room: Room, rows: usize, channels: usize) -> Self {
        Self {
            row: self.row.min(rows.saturating_sub(room.rows)),
            channel: self.channel.min(channels.saturating_sub(room.channels)),
        }
    }

    /// The smallest move that shows the cursor.
    pub fn reveal(self, cursor: Cursor, room: Room) -> Self {
        let show = |first: usize, at: usize, count: usize| {
            first.min(at).max((at + 1).saturating_sub(count))
        };
        Self {
            row: show(self.row, cursor.row, room.rows),
            channel: show(self.channel, cursor.channel, room.channels),
        }
    }

    pub fn centre(self, row: usize, room: Room) -> Self {
        Self {
            row: row.saturating_sub(room.rows / 2),
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Header(usize),
    Cell(Cursor),
}

/// What is at this point, counted from the grid's corner.
pub fn target(
    at: Point<Pixels>,
    scroll: Scroll,
    kind: Kind,
    rows: usize,
    channels: usize,
) -> Option<Target> {
    let width = channel_width(kind);
    let x = f32::from(at.x) - NUMBERS;
    let y = f32::from(at.y);
    if x < 0.0 || y < 0.0 {
        return None;
    }
    let channel = scroll.channel + (x / width) as usize;
    if channel >= channels {
        return None;
    }
    if y < HEADER {
        return Some(Target::Header(channel));
    }
    let row = scroll.row + ((y - HEADER) / ROW) as usize;
    let character = ((x % width - PADDING) / CHAR).max(0.0) as usize;
    let column = Column::all(kind)
        .iter()
        .rfind(|&&column| place(column, kind).0 <= character)
        .copied()
        .unwrap_or(Column::Note);
    (row < rows).then_some(Target::Cell(Cursor {
        row,
        channel,
        column,
    }))
}

/// Where the column's text is in the cell: first character and width.
fn place(column: Column, kind: Kind) -> (usize, usize) {
    let effect = cell_chars(kind) - 3;
    match column {
        Column::Note => (0, 3),
        Column::SampleTens => (4, 1),
        Column::SampleOnes => (5, 1),
        Column::VolumeCommand => (7, 1),
        Column::VolumeHigh => (effect - 3, 1),
        Column::VolumeLow => (effect - 2, 1),
        Column::Effect => (effect, 1),
        Column::ParamHigh => (effect + 1, 1),
        Column::ParamLow => (effect + 2, 1),
    }
}

/// Everything the canvas needs, detached from the window's state.
pub struct Grid {
    pub kind: Kind,
    pub pattern: Arc<Pattern>,
    pub channels: usize,
    pub cursor: Cursor,
    pub selection: Option<Block>,
    pub scroll: Scroll,
    pub room: Room,
    pub muted: u64,
    pub playing: bool,
    pub recording: bool,
}

impl Grid {
    pub fn into_canvas(self) -> Canvas<()> {
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                let mut pen = Pen {
                    origin: bounds.origin,
                    window,
                    failed: None,
                };
                self.paint(bounds, &mut pen, cx);
            },
        )
        .size_full()
    }

    fn paint(&self, bounds: Bounds<Pixels>, pen: &mut Pen, cx: &mut gpui::App) {
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        let last = (self.scroll.channel + self.room.channels + 1).min(self.channels);
        let visible = self.scroll.channel..last;
        let channel_width = channel_width(self.kind);
        // Numbers of long patterns have three digits.
        let digits = if self.pattern.row_count() > 100 { 3 } else { 2 };
        let left_of =
            |channel: usize| NUMBERS + (channel - self.scroll.channel) as f32 * channel_width;
        let right = left_of(last).min(width);

        for row in self.scroll.row..self.pattern.row_count() {
            let y = HEADER + (row - self.scroll.row) as f32 * ROW;
            if y >= height {
                break;
            }
            let current = row == self.cursor.row;
            if row.is_multiple_of(4) {
                pen.rect(0.0, y, right, ROW, style::beat());
            }
            if let Some(block) = self.selection.as_ref().filter(|b| b.rows.contains(&row)) {
                for channel in visible.clone().filter(|c| block.channels.contains(c)) {
                    pen.rect(left_of(channel), y, channel_width, ROW, style::selected());
                }
            }
            if current {
                let colour = if self.playing {
                    style::accent()
                } else {
                    style::faint()
                };
                pen.rect(0.0, y, right, 1.0, colour);
                pen.rect(0.0, y + ROW - 1.0, right, 1.0, colour);
            }
            let number = if current {
                style::ink()
            } else {
                style::muted()
            };
            let indent = if digits == 3 { 5.0 } else { 8.0 };
            pen.text(indent, y, vec![(format!("{row:0digits$}"), number)], cx);
            for channel in visible.clone() {
                let x = left_of(channel) + PADDING;
                let cell = self.pattern.cell(row, channel);
                let silent = self.muted >> channel & 1 == 1;
                if current && channel == self.cursor.channel {
                    let (first, count) = place(self.cursor.column, self.kind);
                    let colour = if self.recording {
                        style::accent()
                    } else {
                        style::ink()
                    };
                    let under = x + first as f32 * CHAR - 1.0;
                    pen.rect(under, y + 1.0, count as f32 * CHAR + 2.0, ROW - 2.0, colour);
                    pen.text(x, y, with_cursor(cell, self.kind, first, count), cx);
                } else {
                    pen.text(x, y, parts(cell, self.kind, silent), cx);
                }
            }
        }

        pen.rect(0.0, 0.0, width, HEADER, style::paper());
        pen.rect(0.0, HEADER - 1.0, width, 1.0, style::line());
        for channel in visible {
            let x = left_of(channel);
            pen.rect(x, 0.0, 1.0, height, style::line());
            let silent = self.muted >> channel & 1 == 1;
            let own = style::channel(channel);
            let colour = if silent {
                style::faint()
            } else {
                own.unwrap_or_else(style::ink)
            };
            if own.is_some() {
                pen.rect(x + 1.0, HEADER - 3.0, channel_width - 1.0, 2.0, colour);
            }
            let label = text::channel(channel + 1).to_string();
            pen.text(x + PADDING, 4.0, vec![(label, colour)], cx);
        }
        pen.rect(right, 0.0, 1.0, height, style::line());
        pen.report();
    }
}

/// The words of the cell with their colours; `absent` is for the dashes.
fn words(cell: Cell, kind: Kind, silent: bool, absent: Hsla) -> Vec<(String, Hsla)> {
    let word = |text: Option<String>, dashes: &str, colour: Hsla| match text {
        Some(text) if silent => (text, style::faint()),
        Some(text) => (text, colour),
        None => (dashes.to_owned(), absent),
    };
    let sample = (cell.sample > 0).then(|| text::sound_number(cell.sample.into(), kind));
    let effect = cell.has_effect().then(|| {
        // Letters go on after the digits in XM and start at once in S3M and IT.
        let from = if kind.has_letters() { 9 } else { 0 };
        let letter = char::from_digit((from + cell.effect).into(), 36).unwrap_or('?');
        let letter = match cell.effect {
            0 if kind.has_letters() => '.',
            _ => letter.to_ascii_uppercase(),
        };
        format!("{letter}{:02X}", cell.param)
    });
    let mut words = vec![
        word(cell.note_name(), "---", style::note()),
        word(sample, "--", style::sample()),
    ];
    if kind != Kind::Mod {
        let dashes = if kind.is_xm() { "--" } else { "---" };
        words.push(word(volume_text(cell.volume, kind), dashes, style::ink()));
    }
    words.push(word(effect, "---", style::effect()));
    words
}

fn parts(cell: Cell, kind: Kind, silent: bool) -> Vec<(String, Hsla)> {
    let mut words = words(cell, kind, silent, style::faint());
    let last = words.len() - 1;
    for (word, _) in &mut words[..last] {
        word.push(' ');
    }
    words
}

/// The same text, brighter, with the characters under the cursor in the paper's colour.
fn with_cursor(cell: Cell, kind: Kind, first: usize, count: usize) -> Vec<(String, Hsla)> {
    let mut at = 0;
    let mut parts = Vec::new();
    for (word, colour) in words(cell, kind, false, style::ink()) {
        for character in word.chars().chain([' ']) {
            let under = (first..first + count).contains(&at);
            let shade = if under { style::paper() } else { colour };
            parts.push((character.to_string(), shade));
            at += 1;
        }
    }
    parts
}

struct Pen<'a> {
    origin: Point<Pixels>,
    window: &'a mut Window,
    failed: Option<String>,
}

impl Pen<'_> {
    fn rect(&mut self, x: f32, y: f32, width: f32, height: f32, colour: Hsla) {
        let corner = self.origin + point(px(x), px(y));
        let area = Bounds::new(corner, size(px(width), px(height)));
        self.window.paint_quad(fill(area, colour));
    }

    fn text(&mut self, x: f32, y: f32, parts: Vec<(String, Hsla)>, cx: &mut gpui::App) {
        let runs: Vec<TextRun> = parts
            .iter()
            .map(|(text, color)| TextRun {
                len: text.len(),
                font: font(style::MONO),
                color: *color,
                background_color: None,
                underline: None,
                strikethrough: None,
            })
            .collect();
        let text: SharedString = parts
            .into_iter()
            .map(|(text, _)| text)
            .collect::<String>()
            .into();
        let shaped = self
            .window
            .text_system()
            .shape_line(text, px(FONT_SIZE), &runs, None);
        let at = self.origin + point(px(x), px(y));
        if let Err(error) = shaped.paint(at, px(ROW), TextAlign::Left, None, self.window, cx) {
            self.failed = Some(error.to_string());
        }
    }

    /// One message per frame is enough when a font cannot be drawn.
    fn report(&self) {
        if let Some(error) = &self.failed {
            log::error!("pattern text was not painted: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOD: Kind = Kind::Mod;
    const XM: Kind = Kind::Xm { linear: true };
    const ROOM: Room = Room {
        rows: 10,
        channels: 4,
    };

    fn cursor(row: usize, channel: usize) -> Cursor {
        Cursor {
            row,
            channel,
            column: Column::Note,
        }
    }

    #[test]
    fn scrolling_follows_the_cursor_only_when_it_leaves() {
        let scroll = Scroll { row: 5, channel: 1 };
        assert_eq!(scroll.reveal(cursor(14, 4), ROOM), scroll);
        assert_eq!(
            scroll.reveal(cursor(15, 5), ROOM),
            Scroll { row: 6, channel: 2 }
        );
        assert_eq!(scroll.reveal(cursor(0, 0), ROOM), Scroll::default());
        assert_eq!(
            Scroll {
                row: 99,
                channel: 99
            }
            .clamp(ROOM, 64, 8),
            Scroll {
                row: 54,
                channel: 4
            }
        );
    }

    #[test]
    fn every_column_is_hit_by_its_own_characters() {
        for kind in [MOD, XM, Kind::S3m] {
            for &column in Column::all(kind) {
                let (first, _) = place(column, kind);
                let x = NUMBERS + channel_width(kind) * 2.0 + PADDING + (first as f32 + 0.5) * CHAR;
                let at = point(px(x), px(HEADER + ROW * 3.5));
                let scroll = Scroll {
                    row: 10,
                    channel: 1,
                };
                assert_eq!(
                    target(at, scroll, kind, 64, 8),
                    Some(Target::Cell(Cursor {
                        row: 13,
                        channel: 3,
                        column
                    }))
                );
            }
        }
    }

    #[test]
    fn nothing_is_hit_outside() {
        let at = |x: f32, y: f32| target(point(px(x), px(y)), Scroll::default(), MOD, 2, 4);
        assert_eq!(at(5.0, 50.0), None);
        assert_eq!(at(NUMBERS + channel_width(MOD) * 4.0 + 1.0, 50.0), None);
        assert_eq!(at(NUMBERS + 1.0, HEADER + ROW * 2.5), None);
        assert_eq!(at(NUMBERS + 1.0, 5.0), Some(Target::Header(0)));
    }

    #[test]
    fn the_text_has_the_width_of_its_kind() {
        for kind in [MOD, XM, Kind::S3m] {
            let text: String = parts(Cell::default(), kind, false)
                .into_iter()
                .map(|(word, _)| word)
                .collect();
            assert_eq!(text.chars().count(), cell_chars(kind));
        }
    }
}

//! Telling the formats apart; reading and writing MOD files: ProTracker's 4 channels and the later 1 to 32 channel tags.

use std::sync::Arc;

use thiserror::Error;

use crate::bytes::pc_byte;
use crate::module::{Cell, Data, Kind, MAX_VOLUME, Module, Pattern, ROWS, SAMPLE_SLOTS, Sample};
use crate::{it, s3m, xm};

const TITLE_LEN: usize = 20;
const SAMPLE_NAME_LEN: usize = 22;
const MAX_CHANNELS: usize = 32;
const SAMPLE_HEADER: usize = 30;
const MAX_ORDERS: usize = 128;
const ORDERS_AT: usize = TITLE_LEN + SAMPLE_SLOTS * SAMPLE_HEADER + 2;
const TAG_AT: usize = ORDERS_AT + MAX_ORDERS;
const HEADER: usize = TAG_AT + 4;
const CELL: usize = 4;
/// Patterns the plain `M.K.` tag allows.
const CLASSIC_PATTERNS: usize = 64;

#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum FormatError {
    #[error("not a MOD file, or a variant that is not supported")]
    UnknownTag,
    #[error("synthesizer sounds of AdLib are not supported")]
    Adlib,
    #[error("more samples or instruments than the original program could have")]
    TooManySounds,
    #[error("the number of channels is not supported")]
    Channels,
    #[error("the samples are compressed")]
    Compressed,
    #[error("impossible numbers in the file")]
    Damaged,
    #[error("a pattern has more notes than the format can hold")]
    TooDense,
    #[error("the file ends before its patterns do")]
    Truncated,
    #[error("the song has no valid length")]
    BadLength,
    #[error("a pattern is in use that a full order list cannot mention")]
    UnreachablePattern,
    #[error("made by a newer version of Rowbeat")]
    Newer,
}

/// Goes by the contents: many files are named .mod whatever they are.
pub fn read(bytes: &[u8]) -> Result<Module, FormatError> {
    if bytes.starts_with(xm::MAGIC) {
        return xm::read(bytes);
    }
    if bytes.starts_with(it::MAGIC) {
        return it::read(bytes);
    }
    if s3m::is_s3m(bytes) {
        return s3m::read(bytes);
    }
    read_mod(bytes)
}

pub fn write(module: &Module) -> Result<Vec<u8>, FormatError> {
    match module.kind {
        Kind::Mod => write_mod(module),
        Kind::Xm { .. } => xm::write(module),
        Kind::S3m => s3m::write(module),
        Kind::It { .. } => it::write(module),
    }
}

fn read_mod(bytes: &[u8]) -> Result<Module, FormatError> {
    let tag = bytes.get(TAG_AT..HEADER).ok_or(FormatError::UnknownTag)?;
    let channels = channels_of(tag).ok_or(FormatError::UnknownTag)?;

    let song_len = usize::from(bytes[ORDERS_AT - 2]);
    if song_len == 0 || song_len > MAX_ORDERS {
        return Err(FormatError::BadLength);
    }
    let table = &bytes[ORDERS_AT..TAG_AT];
    let mut samples: Vec<Sample> = Vec::with_capacity(SAMPLE_SLOTS);
    let mut lengths = Vec::with_capacity(SAMPLE_SLOTS);
    for header in bytes[TITLE_LEN..ORDERS_AT - 2]
        .as_chunks::<SAMPLE_HEADER>()
        .0
    {
        let (sample, len) = read_sample_header(header);
        samples.push(sample);
        lengths.push(len);
    }

    let pattern_size = ROWS * channels * CELL;
    let count = pattern_count(table, song_len, |count| {
        HEADER + count * pattern_size + lengths.iter().sum::<usize>() <= bytes.len()
    });
    let samples_at = HEADER + count * pattern_size;
    let patterns = bytes
        .get(HEADER..samples_at)
        .ok_or(FormatError::Truncated)?
        .chunks_exact(pattern_size)
        .map(|chunk| Arc::new(read_pattern(chunk, channels)))
        .collect();

    // Files cut short in the last samples are common and still playable.
    let mut rest = &bytes[samples_at..];
    for (sample, len) in samples.iter_mut().zip(lengths) {
        let (data, tail) = rest.split_at(len.min(rest.len()) & !1);
        sample.data = data
            .iter()
            .map(|b| b.cast_signed())
            .collect::<Vec<_>>()
            .into();
        sample.fix_loop(Kind::Mod);
        rest = tail;
    }

    let mut module = Module::from_parts(channels, patterns, samples);
    module.title = read_text(&bytes[..TITLE_LEN]);
    module.orders = table[..song_len].to_vec();
    module.restart = bytes[ORDERS_AT - 1];
    Ok(module)
}

/// The whole order table counts, even past the song's end: that is where unused patterns are
/// mentioned. Some files have garbage there, seen by the patterns not fitting the file.
fn pattern_count(table: &[u8], song_len: usize, fits: impl Fn(usize) -> bool) -> usize {
    let highest = |orders: &[u8]| {
        orders
            .iter()
            .copied()
            .max()
            .map_or(1, |n| usize::from(n) + 1)
    };
    let all = highest(table);
    if fits(all) {
        all
    } else {
        highest(&table[..song_len])
    }
}

fn channels_of(tag: &[u8]) -> Option<usize> {
    let digit = |byte: u8| char::from(byte).to_digit(10).map(|d| d as usize);
    let channels = match tag {
        b"M.K." | b"M!K!" | b"M&K!" | b"N.T." | b"FLT4" => 4,
        b"CD81" | b"OKTA" | b"OCTA" => 8,
        [n, b'C', b'H', b'N'] | [b'T', b'D', b'Z', n] => digit(*n)?,
        [tens, ones, b'C', b'H' | b'N'] => digit(*tens)? * 10 + digit(*ones)?,
        _ => return None,
    };
    (1..=MAX_CHANNELS).contains(&channels).then_some(channels)
}

fn read_sample_header(header: &[u8; SAMPLE_HEADER]) -> (Sample, usize) {
    let words = |at: usize| usize::from(u16::from_be_bytes([header[at], header[at + 1]])) * 2;
    let nibble = (header[24] & 0xF).cast_signed();
    let sample = Sample {
        name: read_text(&header[..SAMPLE_NAME_LEN]),
        data: Data::default(),
        finetune: if nibble > 7 { nibble - 16 } else { nibble },
        volume: header[25].min(MAX_VOLUME),
        loop_start: words(26),
        loop_len: words(28),
        ..Sample::default()
    };
    (sample, words(22))
}

fn read_pattern(bytes: &[u8], channels: usize) -> Pattern {
    let mut pattern = Pattern::new(channels);
    for (index, raw) in bytes.as_chunks::<CELL>().0.iter().enumerate() {
        *pattern.cell_mut(index / channels, index % channels) = Cell {
            period: u16::from(raw[0] & 0x0F) << 8 | u16::from(raw[1]),
            sample: ((raw[0] & 0xF0) | (raw[2] >> 4)).min(SAMPLE_SLOTS as u8),
            effect: raw[2] & 0x0F,
            param: raw[3],
            ..Cell::default()
        };
    }
    pattern
}

fn read_text(bytes: &[u8]) -> String {
    let text: String = bytes
        .iter()
        .map(|&b| if b < 0x20 { ' ' } else { char::from(b) })
        .collect();
    text.trim_end().to_owned()
}

fn write_mod(module: &Module) -> Result<Vec<u8>, FormatError> {
    let channels = module.channels();
    let used_by_song = module
        .orders
        .iter()
        .copied()
        .max()
        .map_or(1, |n| usize::from(n) + 1);
    let with_notes = module
        .patterns
        .iter()
        .rposition(|pattern| !pattern.is_empty())
        .map_or(0, |index| index + 1);
    let count = used_by_song.max(with_notes);

    let mut table = [0u8; MAX_ORDERS];
    table[..module.orders.len()].copy_from_slice(&module.orders);
    if count > used_by_song {
        // Readers learn the number of patterns from the table only.
        if module.orders.len() == MAX_ORDERS {
            return Err(FormatError::UnreachablePattern);
        }
        table[MAX_ORDERS - 1] = (count - 1) as u8;
    }

    let mut out = Vec::with_capacity(HEADER + count * ROWS * channels * CELL);
    write_text(&mut out, &module.title, TITLE_LEN);
    for sample in &module.samples {
        write_sample_header(&mut out, sample);
    }
    out.push(module.orders.len() as u8);
    out.push(module.restart);
    out.extend_from_slice(&table);
    out.extend_from_slice(&tag_for(channels, count));
    for pattern in &module.patterns[..count] {
        for cell in pattern.rows().flatten() {
            out.extend_from_slice(&[
                (cell.sample & 0xF0) | (cell.period >> 8) as u8 & 0x0F,
                (cell.period & 0xFF) as u8,
                (cell.sample << 4) | cell.effect & 0x0F,
                cell.param,
            ]);
        }
    }
    for sample in &module.samples {
        if let Data::Eight(values) = &sample.data {
            out.extend(values.iter().map(|value| value.cast_unsigned()));
        }
    }
    Ok(out)
}

fn tag_for(channels: usize, patterns: usize) -> [u8; 4] {
    let digit = |n: usize| b'0' + (n % 10) as u8;
    match channels {
        4 if patterns <= CLASSIC_PATTERNS => *b"M.K.",
        4 => *b"M!K!",
        1..=9 => [digit(channels), b'C', b'H', b'N'],
        _ => [digit(channels / 10), digit(channels), b'C', b'H'],
    }
}

fn write_sample_header(out: &mut Vec<u8>, sample: &Sample) {
    let words = |bytes: usize| ((bytes / 2) as u16).to_be_bytes();
    write_text(out, &sample.name, SAMPLE_NAME_LEN);
    out.extend_from_slice(&words(sample.data.len()));
    out.push(sample.finetune.cast_unsigned() & 0x0F);
    out.push(sample.volume);
    out.extend_from_slice(&words(sample.loop_start));
    out.extend_from_slice(&words(sample.loop_len.max(2)));
}

/// Whether names in a file of this kind can hold the letter.
pub fn can_write(kind: Kind, c: char) -> bool {
    match kind {
        Kind::Mod => u8::try_from(c).is_ok() && !c.is_control(),
        Kind::Xm { .. } | Kind::S3m | Kind::It { .. } => pc_byte(c).is_some(),
    }
}

fn write_text(out: &mut Vec<u8>, text: &str, len: usize) {
    let encoded = text
        .chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'));
    out.extend(encoded.chain(std::iter::repeat(0)).take(len));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(channels: usize) -> Module {
        let mut module = Module::new(channels);
        module.title = "test song".into();
        module.patterns.push(Arc::new(Pattern::new(channels)));
        module.orders = vec![0, 1, 0];
        *Arc::make_mut(&mut module.patterns[1]).cell_mut(63, channels - 1) = Cell {
            period: 113,
            sample: 31,
            effect: 0xF,
            param: 0xA5,
            ..Cell::default()
        };
        module.samples[30] = Sample {
            name: "wave".into(),
            data: vec![0i8, 127, -128, -1, 5, 6].into(),
            finetune: -8,
            volume: 40,
            loop_start: 2,
            loop_len: 4,
            ..Sample::default()
        };
        module
    }

    #[test]
    fn every_channel_count_survives_saving() -> Result<(), FormatError> {
        for channels in 1..=MAX_CHANNELS {
            let module = song(channels);
            assert_eq!(read(&write(&module)?)?, module, "{channels} channels");
        }
        Ok(())
    }

    #[test]
    fn tags_match_the_usual_ones() {
        assert_eq!(&tag_for(4, 64), b"M.K.");
        assert_eq!(&tag_for(4, 65), b"M!K!");
        assert_eq!(&tag_for(8, 1), b"8CHN");
        assert_eq!(&tag_for(32, 1), b"32CH");
    }

    #[test]
    fn a_pattern_outside_the_order_list_is_kept() -> Result<(), FormatError> {
        let mut module = song(4);
        module.orders = vec![0];
        assert_eq!(read(&write(&module)?)?.patterns, module.patterns);
        module.orders = vec![0; MAX_ORDERS];
        assert_eq!(write(&module), Err(FormatError::UnreachablePattern));
        Ok(())
    }

    #[test]
    fn a_file_cut_inside_samples_still_opens() -> Result<(), FormatError> {
        let mut bytes = write(&song(4))?;
        bytes.truncate(bytes.len() - 3);
        let module = read(&bytes)?;
        assert_eq!(module.samples[30].data, vec![0i8, 127].into());
        assert_eq!(module.samples[30].loop_len, 0);
        Ok(())
    }

    #[test]
    fn broken_files_are_refused_without_panicking() -> Result<(), FormatError> {
        assert_eq!(read(b""), Err(FormatError::UnknownTag));
        assert_eq!(read(&[0; 4000]), Err(FormatError::UnknownTag));
        let mut bytes = write(&song(8))?;
        assert_eq!(read(&bytes[..HEADER + 10]), Err(FormatError::Truncated));
        bytes[ORDERS_AT - 2] = 0;
        assert_eq!(read(&bytes), Err(FormatError::BadLength));
        Ok(())
    }
}

//! Reading and writing XM files of FastTracker II, version 1.04.

use std::sync::Arc;

use crate::bytes::{Reader, put16, put32, read_pc_text, write_pc_text};
use crate::format::FormatError;
use crate::module::{
    Cell, Data, Envelope, INSTRUMENT_SLOTS, Instrument, KEY_OFF, KEYS, Kind, MAX_CHANNELS,
    MAX_ROWS, MAX_VOLUME, Module, Pattern, ROWS, Sample, Tempo, Vibrato,
};

pub const MAGIC: &[u8] = b"Extended Module: ";
const TITLE_LEN: usize = 20;
const SAMPLE_NAME_LEN: usize = 22;
const POINTS: usize = 12;
/// The key that lets the note go.
const RAW_KEY_OFF: u8 = 97;
/// Other programs decide by this name how to play the song.
const TRACKER: &str = "FastTracker v2.00   ";
const VERSION: u16 = 0x0104;
/// The header's size counts from its own field.
const HEADER_AT: usize = 60;
const ORDER_TABLE: usize = 256;
const HEADER: usize = 20 + ORDER_TABLE;
const PATTERN_HEADER: usize = 9;
const EMPTY_INSTRUMENT: usize = 29;
const INSTRUMENT: usize = 263;
const SAMPLE_HEADER: usize = 40;
/// In the type of a sample.
const SIXTEEN_BITS: u8 = 0x10;
const STEREO: u8 = 0x20;
/// In the reserved byte of a sample: compressed by ModPlug.
const ADPCM: u8 = 0xAD;

pub fn read(bytes: &[u8]) -> Result<Module, FormatError> {
    let title = bytes
        .get(MAGIC.len()..MAGIC.len() + TITLE_LEN)
        .ok_or(FormatError::Truncated)?;
    let mut file = Reader {
        bytes,
        at: HEADER_AT,
    };
    let header = file.size()?;
    let song_len = usize::from(file.u16()?);
    let restart = file.u16()?;
    let channels = usize::from(file.u16()?);
    let pattern_count = usize::from(file.u16()?);
    let instrument_count = usize::from(file.u16()?);
    let linear = file.u16()? & 1 == 1;
    let speed = file.u16()?;
    let bpm = file.u16()?;
    if song_len == 0 || song_len > ORDER_TABLE {
        return Err(FormatError::BadLength);
    }
    if !(1..=MAX_CHANNELS).contains(&channels) {
        return Err(FormatError::Channels);
    }
    if pattern_count > ORDER_TABLE || instrument_count > INSTRUMENT_SLOTS {
        return Err(FormatError::Damaged);
    }
    let orders = file.take(song_len)?.to_vec();
    file.at = HEADER_AT
        .checked_add(header)
        .ok_or(FormatError::Truncated)?;

    let mut patterns = Vec::with_capacity(pattern_count);
    for _ in 0..pattern_count {
        patterns.push(Arc::new(read_pattern(&mut file, channels)?));
    }
    // Places may mention patterns the file does not have: those are empty.
    let mentioned = orders.iter().max().map_or(1, |&n| usize::from(n) + 1);
    while patterns.len() < mentioned {
        patterns.push(Arc::new(Pattern::new(channels)));
    }

    let mut samples = Vec::new();
    let mut instruments = Vec::new();
    for _ in 0..instrument_count {
        // Files cut short in the instruments are still playable.
        if file.at >= bytes.len() {
            break;
        }
        instruments.push(read_instrument(&mut file, &mut samples)?);
    }
    while instruments.len() < INSTRUMENT_SLOTS {
        instruments.push(Instrument::plain(String::new(), samples.len()));
        samples.push(Sample::silent());
    }

    let mut module = Module::from_parts(channels, patterns, samples);
    module.kind = Kind::Xm { linear };
    module.title = read_pc_text(title);
    module.tempo = Tempo {
        speed: speed.clamp(1, 31) as u8,
        bpm: bpm.clamp(32, 255) as u8,
    };
    module.instruments = instruments;
    module.orders = orders;
    module.restart = if usize::from(restart) < song_len {
        restart as u8
    } else {
        0
    };
    Ok(module)
}

fn read_pattern(file: &mut Reader, channels: usize) -> Result<Pattern, FormatError> {
    let start = file.at;
    let header = file.size()?;
    file.u8()?;
    let rows = usize::from(file.u16()?);
    let packed = usize::from(file.u16()?);
    if rows > MAX_ROWS {
        return Err(FormatError::Damaged);
    }
    let rows = if rows == 0 { ROWS } else { rows };
    file.at = start.checked_add(header).ok_or(FormatError::Truncated)?;
    let mut cells = Reader {
        bytes: file.take(packed)?,
        at: 0,
    };
    let mut pattern = Pattern::with_rows(rows, channels);
    for index in 0..rows * channels {
        if cells.at >= packed {
            break;
        }
        *pattern.cell_mut(index / channels, index % channels) = read_cell(&mut cells)?;
    }
    Ok(pattern)
}

fn read_cell(cells: &mut Reader) -> Result<Cell, FormatError> {
    let first = cells.u8()?;
    let packed = first & 0x80 != 0;
    let mut next = |bit: u8| {
        if !packed || first & bit != 0 {
            cells.u8()
        } else {
            Ok(0)
        }
    };
    let key = if packed { next(1)? } else { first };
    Ok(Cell {
        period: 0,
        key: match key {
            RAW_KEY_OFF => KEY_OFF,
            key if usize::from(key) > KEYS => 0,
            key => key,
        },
        sample: next(2)?,
        volume: next(4)?,
        effect: next(8)?,
        param: next(16)?,
    })
}

fn read_instrument(file: &mut Reader, all: &mut Vec<Sample>) -> Result<Instrument, FormatError> {
    let start = file.at;
    let size = file.size()?;
    let name = read_pc_text(file.take(SAMPLE_NAME_LEN)?);
    file.u8()?;
    let count = usize::from(file.u16()?);
    let mut instrument = Instrument::plain(name, all.len());
    let end = start.checked_add(size).ok_or(FormatError::Truncated)?;
    if count == 0 {
        file.at = end;
        all.push(Sample::silent());
        return Ok(instrument);
    }
    if count > u8::MAX.into() {
        return Err(FormatError::Damaged);
    }
    file.u32()?;
    // Short headers of old programs end early: the rest is zeros.
    let mut header = [0; INSTRUMENT - EMPTY_INSTRUMENT - 4];
    let there = file.take_up_to(header.len().min(end.saturating_sub(file.at)));
    header[..there.len()].copy_from_slice(there);
    file.at = end;

    instrument.keymap.copy_from_slice(&header[..KEYS]);
    let rest = &header[KEYS + POINTS * 8..];
    instrument.volume = read_envelope(
        &header[KEYS..],
        rest[0],
        [rest[2], rest[3], rest[4]],
        rest[8],
    );
    instrument.panning = read_envelope(
        &header[KEYS + POINTS * 4..],
        rest[1],
        [rest[5], rest[6], rest[7]],
        rest[9],
    );
    instrument.vibrato = Vibrato {
        shape: rest[10],
        sweep: rest[11],
        depth: rest[12],
        rate: rest[13],
    };
    instrument.fadeout = u16::from_le_bytes([rest[14], rest[15]]);

    let mut headers = Vec::with_capacity(count);
    for _ in 0..count {
        headers.push(read_sample_header(file)?);
    }
    for (mut sample, layout) in headers {
        layout.fill(&mut sample, file.take_up_to(layout.size));
        all.push(sample);
    }
    instrument.samples = all.len() - count..all.len();
    Ok(instrument)
}

fn read_envelope(points: &[u8], count: u8, places: [u8; 3], flags: u8) -> Envelope {
    let mut envelope = Envelope {
        count: count.min(POINTS as u8),
        sustain: places[0],
        loop_start: places[1],
        loop_end: places[2],
        flags,
        ..Envelope::default()
    };
    let places = envelope.points[..POINTS].iter_mut();
    for (point, raw) in places.zip(points.as_chunks::<4>().0) {
        *point = (
            u16::from_le_bytes([raw[0], raw[1]]),
            u16::from_le_bytes([raw[2], raw[3]]),
        );
    }
    envelope
}

/// How the values lie in the file.
struct Layout {
    size: usize,
    wide: bool,
    stereo: bool,
}

fn read_sample_header(file: &mut Reader) -> Result<(Sample, Layout), FormatError> {
    let size = file.size()?;
    let loop_start = file.size()?;
    let loop_len = file.size()?;
    let volume = file.u8()?.min(MAX_VOLUME);
    let finetune = file.u8()?.cast_signed();
    let kind = file.u8()?;
    let panning = file.u8()?;
    let relative = file.u8()?.cast_signed();
    if file.u8()? == ADPCM && kind & SIXTEEN_BITS == 0 {
        return Err(FormatError::Compressed);
    }
    let layout = Layout {
        size,
        wide: kind & SIXTEEN_BITS != 0,
        stereo: kind & STEREO != 0,
    };
    let loops = kind & 3 != 0;
    let sample = Sample {
        name: read_pc_text(file.take(SAMPLE_NAME_LEN)?),
        data: Data::default(),
        finetune,
        volume,
        loop_start: if loops {
            loop_start / layout.frame()
        } else {
            0
        },
        loop_len: if loops { loop_len / layout.frame() } else { 0 },
        ping_pong: kind & 2 != 0,
        relative,
        panning,
        ..Sample::default()
    };
    Ok((sample, layout))
}

impl Layout {
    /// Bytes of one moment of sound.
    fn frame(&self) -> usize {
        (1 + usize::from(self.wide)) * (1 + usize::from(self.stereo))
    }

    /// The file holds differences between neighbours. Stereo, which FastTracker does not know,
    /// is the left side and then the right one; here they become one.
    fn fill(&self, sample: &mut Sample, raw: &[u8]) {
        let half = raw.len() / self.frame() * self.frame() / 2;
        sample.data = if self.wide {
            let side = |raw: &[u8]| -> Vec<i16> {
                let steps = raw.as_chunks::<2>().0.iter();
                steps
                    .scan(0i16, |value, step| {
                        *value = value.wrapping_add(i16::from_le_bytes(*step));
                        Some(*value)
                    })
                    .collect()
            };
            if self.stereo {
                let pairs = side(&raw[..half]).into_iter().zip(side(&raw[half..]));
                pairs
                    .map(|(a, b)| i16::midpoint(a, b))
                    .collect::<Vec<_>>()
                    .into()
            } else {
                side(raw).into()
            }
        } else {
            let side = |raw: &[u8]| -> Vec<i8> {
                raw.iter()
                    .scan(0i8, |value, step| {
                        *value = value.wrapping_add(step.cast_signed());
                        Some(*value)
                    })
                    .collect()
            };
            if self.stereo {
                let pairs = side(&raw[..half]).into_iter().zip(side(&raw[half..]));
                pairs
                    .map(|(a, b)| i8::midpoint(a, b))
                    .collect::<Vec<_>>()
                    .into()
            } else {
                side(raw).into()
            }
        };
        sample.fix_loop(Kind::Xm { linear: true });
    }
}

pub fn write(module: &Module) -> Result<Vec<u8>, FormatError> {
    let linear = matches!(module.kind, Kind::Xm { linear: true });
    let used = module
        .instruments
        .iter()
        .rposition(|i| !i.name.is_empty() || i.samples.len() > 1 || !is_blank(module, i))
        .map_or(0, |index| index + 1);

    let mut out = MAGIC.to_vec();
    write_pc_text(&mut out, &module.title, TITLE_LEN);
    out.push(0x1A);
    write_pc_text(&mut out, TRACKER, TITLE_LEN);
    put16(&mut out, VERSION);
    put32(&mut out, HEADER);
    for number in [
        module.orders.len() as u16,
        u16::from(module.restart),
        module.channels() as u16,
        module.patterns.len() as u16,
        used as u16,
        u16::from(linear),
        u16::from(module.tempo.speed),
        u16::from(module.tempo.bpm),
    ] {
        put16(&mut out, number);
    }
    out.extend_from_slice(&module.orders);
    out.resize(HEADER_AT + HEADER, 0);
    for pattern in &module.patterns {
        write_pattern(&mut out, pattern)?;
    }
    for instrument in &module.instruments[..used] {
        write_instrument(&mut out, module, instrument);
    }
    Ok(out)
}

/// An instrument of one empty sample is written without it.
fn is_blank(module: &Module, instrument: &Instrument) -> bool {
    instrument.is_plain() && module.samples[instrument.samples.start] == Sample::silent()
}

fn write_pattern(out: &mut Vec<u8>, pattern: &Pattern) -> Result<(), FormatError> {
    let mut packed = Vec::new();
    if !pattern.is_empty() {
        for cell in pattern.rows().flatten() {
            let key = match cell.key {
                KEY_OFF => RAW_KEY_OFF,
                key if usize::from(key) > KEYS => 0,
                key => key,
            };
            let values = [key, cell.sample, cell.volume, cell.effect, cell.param];
            if values.iter().all(|&value| value > 0) {
                packed.extend_from_slice(&values);
                continue;
            }
            let mask = values
                .iter()
                .enumerate()
                .filter(|(_, value)| **value > 0)
                .fold(0x80, |mask, (bit, _)| mask | 1 << bit);
            packed.push(mask);
            packed.extend(values.iter().filter(|value| **value > 0));
        }
    }
    put32(out, PATTERN_HEADER);
    out.push(0);
    put16(out, pattern.row_count() as u16);
    let size = u16::try_from(packed.len()).map_err(|_| FormatError::TooDense)?;
    put16(out, size);
    out.extend_from_slice(&packed);
    Ok(())
}

fn write_instrument(out: &mut Vec<u8>, module: &Module, instrument: &Instrument) {
    let blank = is_blank(module, instrument);
    let samples = &module.samples[instrument.samples.clone()];
    put32(out, if blank { EMPTY_INSTRUMENT } else { INSTRUMENT });
    write_pc_text(out, &instrument.name, SAMPLE_NAME_LEN);
    out.push(0);
    put16(out, if blank { 0 } else { samples.len() as u16 });
    if blank {
        return;
    }
    let end = out.len() - EMPTY_INSTRUMENT + INSTRUMENT;
    put32(out, SAMPLE_HEADER);
    out.extend_from_slice(&instrument.keymap);
    let (volume, panning) = (&instrument.volume, &instrument.panning);
    for (at, height) in volume.points[..POINTS]
        .iter()
        .chain(&panning.points[..POINTS])
    {
        put16(out, *at);
        put16(out, *height);
    }
    out.extend_from_slice(&[volume.count, panning.count]);
    for envelope in [volume, panning] {
        out.extend_from_slice(&[envelope.sustain, envelope.loop_start, envelope.loop_end]);
    }
    let Vibrato {
        shape,
        sweep,
        depth,
        rate,
    } = instrument.vibrato;
    out.extend_from_slice(&[volume.flags, panning.flags, shape, sweep, depth, rate]);
    put16(out, instrument.fadeout);
    out.resize(end, 0);

    for sample in samples {
        write_sample_header(out, sample);
    }
    for sample in samples {
        match &sample.data {
            Data::Eight(values) => {
                let mut last = 0;
                for &value in values.iter() {
                    out.push(value.wrapping_sub(last).cast_unsigned());
                    last = value;
                }
            }
            Data::Sixteen(values) => {
                let mut last = 0;
                for &value in values.iter() {
                    out.extend_from_slice(&value.wrapping_sub(last).to_le_bytes());
                    last = value;
                }
            }
        }
    }
}

fn write_sample_header(out: &mut Vec<u8>, sample: &Sample) {
    let wide = matches!(sample.data, Data::Sixteen(_));
    let width = if wide { 2 } else { 1 };
    let loops = match (sample.loop_len > 0, sample.ping_pong) {
        (false, _) => 0,
        (true, false) => 1,
        (true, true) => 2,
    };
    put32(out, sample.data.bytes());
    put32(out, sample.loop_start * width);
    put32(out, sample.loop_len * width);
    out.extend_from_slice(&[
        sample.volume,
        sample.finetune.cast_unsigned(),
        loops | if wide { SIXTEEN_BITS } else { 0 },
        sample.panning,
        sample.relative.cast_unsigned(),
        0,
    ]);
    write_pc_text(out, &sample.name, SAMPLE_NAME_LEN);
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Two samples in the first instrument, patterns of different lengths.
    pub fn song() -> Module {
        let mut pattern = Pattern::with_rows(20, 6);
        *pattern.cell_mut(19, 5) = Cell {
            key: 96,
            sample: 128,
            volume: 0x50,
            effect: 33,
            param: 0x12,
            ..Cell::default()
        };
        pattern.cell_mut(3, 0).key = KEY_OFF;
        let patterns = vec![Arc::new(pattern), Arc::new(Pattern::with_rows(256, 6))];
        let mut samples = vec![
            Sample {
                name: "low".into(),
                data: vec![0i8, 127, -128, 5, 7].into(),
                finetune: -100,
                volume: 40,
                loop_start: 1,
                loop_len: 3,
                ping_pong: true,
                relative: -12,
                panning: 200,
                ..Sample::default()
            },
            Sample {
                name: "high".into(),
                data: vec![0i16, i16::MAX, i16::MIN, 9].into(),
                loop_len: 4,
                ..Sample::silent()
            },
        ];
        let mut envelope = Envelope {
            count: 3,
            sustain: 1,
            loop_start: 0,
            loop_end: 2,
            flags: Envelope::ON | Envelope::SUSTAIN,
            ..Envelope::default()
        };
        envelope.points[1] = (10, 64);
        envelope.points[2] = (500, 3);
        let mut first = Instrument {
            samples: 0..2,
            volume: envelope,
            vibrato: Vibrato {
                shape: 1,
                sweep: 2,
                depth: 3,
                rate: 4,
            },
            fadeout: 4095,
            ..Instrument::plain("piano".into(), 0)
        };
        first.keymap[50..].fill(1);
        let mut instruments = vec![first];
        while instruments.len() < INSTRUMENT_SLOTS {
            instruments.push(Instrument::plain(String::new(), samples.len()));
            samples.push(Sample::silent());
        }
        instruments[9].name = "a message".into();
        let mut module = Module::from_parts(6, patterns, samples);
        module.kind = Kind::Xm { linear: true };
        module.title = "test".into();
        module.instruments = instruments;
        module.orders = vec![0, 1, 0];
        module.restart = 1;
        module.tempo = Tempo { speed: 3, bpm: 140 };
        module
    }

    #[test]
    fn everything_survives_saving() -> Result<(), FormatError> {
        let module = song();
        assert_eq!(read(&write(&module)?)?, module);
        Ok(())
    }

    #[test]
    fn a_pattern_the_file_lacks_is_empty() -> Result<(), FormatError> {
        let mut bytes = write(&song())?;
        bytes[HEADER_AT + 20 + 1] = 4;
        let module = read(&bytes)?;
        assert_eq!(module.patterns.len(), 5);
        assert!(module.pattern_at(1).is_empty());
        Ok(())
    }

    #[test]
    fn stereo_becomes_one_side() {
        let layout = Layout {
            size: 4,
            wide: false,
            stereo: true,
        };
        let mut sample = Sample::silent();
        layout.fill(&mut sample, &[10, 10, 30, 10]);
        assert_eq!(sample.data, vec![20i8, 30].into());
    }

    #[test]
    fn broken_files_never_panic() -> Result<(), FormatError> {
        let bytes = write(&song())?;
        for len in 0..bytes.len() {
            if let Ok(module) = read(&bytes[..len]) {
                assert_eq!(module.instruments.len(), INSTRUMENT_SLOTS);
            }
        }
        // Every byte of the headers, spoiled in turn.
        for at in MAGIC.len()..bytes.len() {
            for value in [0, 1, 0x7F, 0xFF] {
                let mut spoiled = bytes.clone();
                spoiled[at] = value;
                if let Ok(module) = read(&spoiled) {
                    assert!(!module.orders.is_empty());
                }
            }
        }
        Ok(())
    }
}

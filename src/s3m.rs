//! Reading and writing S3M files of ScreamTracker 3.

use std::sync::Arc;

use crate::bytes::{Reader, put16, put32, read_pc_text, write_pc_text};
use crate::format::FormatError;
use crate::module::{
    Cell, Data, Desk, KEY_CUT, Kind, LETTER_SLOTS, MAX_VOLUME, Module, ORDER_END, Pattern, ROWS,
    Sample, Strip, Tempo,
};

const CHANNELS: usize = 32;
const TITLE_LEN: usize = 28;
const SAMPLE_NAME_LEN: usize = 28;
const FILE_NAME_LEN: usize = 12;
const MAGIC_AT: usize = 44;
pub const MAGIC: &[u8] = b"SCRM";
const HEADER: usize = 96;
const SAMPLE_HEADER: usize = 80;
/// Places in the file are counted in these.
const PARAGRAPH: usize = 16;
const VERSION: u16 = 0x1320;
/// The version whose volume slides were always fast.
const FAST_VERSION: u16 = 0x1300;
const FAST_SLIDES: u16 = 64;
const UNSIGNED: u16 = 2;
/// Says that panning follows the list of patterns.
const HAS_PANNING: u8 = 252;
const UNUSED: u8 = 255;
const SWITCHED_OFF: u8 = 128;
const LEFT: u8 = 3;
const RIGHT: u8 = 12;
const NO_NOTE: u8 = 255;
const CUT: u8 = 254;

pub fn is_s3m(bytes: &[u8]) -> bool {
    bytes.get(MAGIC_AT..MAGIC_AT + MAGIC.len()) == Some(MAGIC)
}

/// From 0..=15 to 0..=64.
fn wide_panning(panning: u8) -> u8 {
    ((u16::from(panning) * 64 + 7) / 15) as u8
}

fn narrow_panning(panning: u8) -> u8 {
    ((u16::from(panning.min(64)) * 15 + 32) / 64) as u8
}

pub fn read(bytes: &[u8]) -> Result<Module, FormatError> {
    let mut file = Reader { bytes, at: 0 };
    let title = read_pc_text(file.take(TITLE_LEN)?);
    file.at = 32;
    let order_count = usize::from(file.u16()?);
    let sample_count = usize::from(file.u16()?);
    let pattern_count = usize::from(file.u16()?);
    let flags = file.u16()?;
    let version = file.u16()?;
    let unsigned = file.u16()? == UNSIGNED;
    file.at += MAGIC.len();
    let global_volume = file.u8()?.min(MAX_VOLUME);
    let speed = file.u8()?;
    let bpm = file.u8()?;
    let master = file.u8()?;
    file.u8()?;
    let has_panning = file.u8()? == HAS_PANNING;
    file.at = HEADER - CHANNELS;
    let settings = file.take(CHANNELS)?;
    if sample_count > LETTER_SLOTS {
        return Err(FormatError::TooManySounds);
    }
    if pattern_count >= usize::from(CUT) {
        return Err(FormatError::Damaged);
    }
    let mut orders = file.take(order_count)?.to_vec();
    while orders.last() == Some(&ORDER_END) {
        orders.pop();
    }
    let sample_places = read_places(&mut file, sample_count)?;
    let pattern_places = read_places(&mut file, pattern_count)?;
    let panning = if has_panning {
        file.take_up_to(CHANNELS)
    } else {
        &[]
    };

    let mut desk = Desk {
        global_volume: global_volume * 2,
        mixing_volume: master & 0x7F,
        stereo: master & 0x80 != 0,
        old_effects: true,
        fast_slides: version == FAST_VERSION || flags & FAST_SLIDES != 0,
        ..Desk::default()
    };
    for (index, (&setting, strip)) in settings.iter().zip(&mut desk.strips).enumerate() {
        strip.muted = setting & SWITCHED_OFF != 0;
        let side = if setting & 8 == 0 { LEFT } else { RIGHT };
        strip.panning = wide_panning(match panning.get(index) {
            Some(own) if own & 0x20 != 0 => own & 0xF,
            _ => side,
        });
    }

    let mut patterns = Vec::with_capacity(pattern_count);
    let mut used = settings
        .iter()
        .rposition(|&setting| setting != UNUSED)
        .map_or(0, |last| last + 1);
    for place in pattern_places {
        let pattern = if place == 0 {
            Pattern::new(CHANNELS)
        } else {
            read_pattern(file.from(place))?
        };
        used = used.max(last_used(&pattern));
        patterns.push(Arc::new(pattern));
    }
    let mut samples = Vec::with_capacity(LETTER_SLOTS);
    for place in sample_places {
        samples.push(if place == 0 {
            Sample::silent()
        } else {
            read_sample(file.from(place), unsigned)?
        });
    }
    samples.resize(LETTER_SLOTS, Sample::silent());

    let mut module = Module::from_parts(CHANNELS, patterns, samples);
    module.kind = Kind::S3m;
    module.title = title;
    module.desk = desk;
    module.tempo = Tempo {
        speed: if speed == 0 || speed == 255 { 6 } else { speed },
        bpm: if bpm < 33 { 125 } else { bpm },
    };
    module.orders = orders;
    module.restart = 0;
    if module.orders.is_empty() || !module.complete_patterns() {
        return Err(FormatError::BadLength);
    }
    module.set_channels(used.max(1));
    // What the file says about channels that are not there means nothing.
    for strip in &mut module.desk.strips[used..] {
        *strip = Strip::default();
    }
    Ok(module)
}

fn read_places(file: &mut Reader, count: usize) -> Result<Vec<usize>, FormatError> {
    (0..count)
        .map(|_| Ok(usize::from(file.u16()?) * PARAGRAPH))
        .collect()
}

/// One more than the last channel with anything in it.
pub fn last_used(pattern: &Pattern) -> usize {
    pattern
        .rows()
        .filter_map(|cells| cells.iter().rposition(|cell| !cell.is_empty()))
        .max()
        .map_or(0, |last| last + 1)
}

fn read_pattern(mut file: Reader) -> Result<Pattern, FormatError> {
    let mut pattern = Pattern::new(CHANNELS);
    file.u16()?;
    let mut row = 0;
    while row < ROWS {
        // Files cut short in a pattern are still playable.
        let Ok(mask) = file.u8() else { break };
        if mask == 0 {
            row += 1;
            continue;
        }
        let mut cell = Cell::default();
        if mask & 32 != 0 {
            cell.key = match file.u8()? {
                CUT => KEY_CUT,
                note if note & 0xF < 12 && note >> 4 < 10 => (note >> 4) * 12 + (note & 0xF) + 1,
                _ => 0,
            };
            cell.sample = file.u8()?;
        }
        if mask & 64 != 0 {
            let volume = file.u8()?;
            if volume <= MAX_VOLUME || (128..=192).contains(&volume) {
                cell.volume = volume + 1;
            }
        }
        if mask & 128 != 0 {
            cell.effect = file.u8()?;
            cell.param = file.u8()?;
            if cell.effect > 26 {
                (cell.effect, cell.param) = (0, 0);
            }
        }
        *pattern.cell_mut(row, usize::from(mask & 31)) = cell;
    }
    Ok(pattern)
}

fn read_sample(mut file: Reader, unsigned: bool) -> Result<Sample, FormatError> {
    let kind = file.u8()?;
    if kind > 1 {
        return Err(FormatError::Adlib);
    }
    let file_name = read_pc_text(file.take(FILE_NAME_LEN)?);
    let high = usize::from(file.u8()?);
    let place = (high << 16 | usize::from(file.u16()?)) * PARAGRAPH;
    let len = file.size()?;
    let loop_start = file.size()?;
    let loop_end = file.size()?;
    let volume = file.u8()?.min(MAX_VOLUME);
    file.u8()?;
    let packed = file.u8()? != 0;
    let flags = file.u8()?;
    let rate = file.u32()?;
    file.at += 12;
    let mut sample = Sample {
        name: read_pc_text(file.take(SAMPLE_NAME_LEN)?),
        file: file_name,
        volume,
        rate: if rate == 0 { 8363 } else { rate },
        ..Sample::silent()
    };
    if kind == 0 {
        return Ok(sample);
    }
    if packed {
        return Err(FormatError::Compressed);
    }
    if flags & 1 != 0 {
        sample.loop_start = loop_start;
        sample.loop_len = loop_end.saturating_sub(loop_start);
    }
    let mut data = file.from(place);
    let mut side = |wide: bool| -> Data {
        if wide {
            let raw = data.take_up_to(len.saturating_mul(2)).as_chunks::<2>().0;
            let flip = if unsigned { 0x8000 } else { 0 };
            raw.iter()
                .map(|raw| (u16::from_le_bytes(*raw) ^ flip).cast_signed())
                .collect::<Vec<i16>>()
                .into()
        } else {
            let flip = if unsigned { 0x80 } else { 0 };
            data.take_up_to(len)
                .iter()
                .map(|raw| (raw ^ flip).cast_signed())
                .collect::<Vec<i8>>()
                .into()
        }
    };
    sample.data = side(flags & 4 != 0);
    if flags & 2 != 0 {
        sample.data = sample.data.mixed(&side(flags & 4 != 0));
    }
    sample.fix_loop(Kind::S3m);
    Ok(sample)
}

pub fn write(module: &Module) -> Result<Vec<u8>, FormatError> {
    let used = module
        .samples
        .iter()
        .rposition(|sample| *sample != Sample::silent())
        .map_or(0, |index| index + 1);
    let mut orders = module.orders.clone();
    orders.push(ORDER_END);
    // ScreamTracker wants an even number.
    if !orders.len().is_multiple_of(2) {
        orders.push(ORDER_END);
    }
    let desk = &module.desk;

    let mut out = Vec::new();
    write_pc_text(&mut out, &module.title, TITLE_LEN);
    out.extend_from_slice(&[0x1A, 16, 0, 0]);
    for number in [
        orders.len() as u16,
        used as u16,
        module.patterns.len() as u16,
        if desk.fast_slides { FAST_SLIDES } else { 0 },
        VERSION,
        UNSIGNED,
    ] {
        put16(&mut out, number);
    }
    out.extend_from_slice(MAGIC);
    let master = desk.mixing_volume.min(0x7F) | if desk.stereo { 0x80 } else { 0 };
    out.extend_from_slice(&[
        desk.global_volume / 2,
        module.tempo.speed,
        module.tempo.bpm,
        master,
        8,
        HAS_PANNING,
    ]);
    out.resize(HEADER - CHANNELS, 0);
    let strips = desk.strips.iter().take(module.channels().min(CHANNELS));
    let (mut left, mut right) = (0, 8);
    for strip in strips.clone() {
        // Every channel has to have a setting of its own, eight to a side.
        let is_left = (strip.panning < 32 && left < 8) || right == 16;
        let side = if is_left { &mut left } else { &mut right };
        let setting = if *side < 16 { *side } else { 15 };
        *side += 1;
        out.push(setting | if strip.muted { SWITCHED_OFF } else { 0 });
    }
    out.resize(HEADER, UNUSED);
    out.extend_from_slice(&orders);
    let places_at = out.len();
    out.resize(places_at + (used + module.patterns.len()) * 2, 0);
    let panning_at = out.len();
    out.extend(strips.map(|strip| 0x20 | narrow_panning(strip.panning)));
    out.resize(panning_at + CHANNELS, 0);

    let mut places = Vec::new();
    let mut headers = Vec::new();
    for sample in &module.samples[..used] {
        places.push(align(&mut out)?);
        headers.push(out.len());
        write_sample_header(&mut out, sample);
    }
    for pattern in &module.patterns {
        if pattern.is_empty() {
            places.push(0);
            continue;
        }
        places.push(align(&mut out)?);
        write_pattern(&mut out, pattern)?;
    }
    for (sample, header) in module.samples.iter().zip(headers) {
        if sample.data.is_empty() {
            continue;
        }
        out.resize(out.len().next_multiple_of(PARAGRAPH), 0);
        let place = out.len() / PARAGRAPH;
        out[header + 13] = (place >> 16) as u8;
        out[header + 14..header + 16].copy_from_slice(&(place as u16).to_le_bytes());
        match &sample.data {
            Data::Eight(values) => {
                out.extend(values.iter().map(|value| value.cast_unsigned() ^ 0x80));
            }
            Data::Sixteen(values) => {
                for value in values.iter() {
                    out.extend_from_slice(&(value.cast_unsigned() ^ 0x8000).to_le_bytes());
                }
            }
        }
    }
    for (index, place) in places.into_iter().enumerate() {
        out[places_at + index * 2..][..2].copy_from_slice(&place.to_le_bytes());
    }
    Ok(out)
}

/// Moves to the next place that can be mentioned and returns its number.
fn align(out: &mut Vec<u8>) -> Result<u16, FormatError> {
    out.resize(out.len().next_multiple_of(PARAGRAPH), 0);
    u16::try_from(out.len() / PARAGRAPH).map_err(|_| FormatError::TooDense)
}

fn write_sample_header(out: &mut Vec<u8>, sample: &Sample) {
    let end = out.len() + SAMPLE_HEADER;
    let wide = matches!(sample.data, Data::Sixteen(_));
    let loops = sample.loop_len > 0;
    out.push(u8::from(!sample.data.is_empty()));
    write_pc_text(out, &sample.file, FILE_NAME_LEN);
    out.extend_from_slice(&[0; 3]);
    put32(out, sample.data.len());
    put32(out, sample.loop_start);
    put32(out, sample.loop_start + sample.loop_len);
    out.extend_from_slice(&[
        sample.volume,
        0,
        0,
        u8::from(loops) | if wide { 4 } else { 0 },
    ]);
    put32(out, sample.rate as usize);
    out.extend_from_slice(&[0; 12]);
    write_pc_text(out, &sample.name, SAMPLE_NAME_LEN);
    out.extend_from_slice(if sample.data.is_empty() {
        &[0; 4]
    } else {
        b"SCRS"
    });
    out.resize(end, 0);
}

fn write_pattern(out: &mut Vec<u8>, pattern: &Pattern) -> Result<(), FormatError> {
    let start = out.len();
    put16(out, 0);
    for cells in pattern.rows() {
        for (channel, cell) in cells.iter().enumerate().take(CHANNELS) {
            let has_note = cell.key > 0 || cell.sample > 0;
            let mask = channel as u8
                | if has_note { 32 } else { 0 }
                | if cell.volume > 0 { 64 } else { 0 }
                | if cell.has_effect() { 128 } else { 0 };
            if mask >> 5 == 0 {
                continue;
            }
            out.push(mask);
            if has_note {
                out.push(match cell.key {
                    0 => NO_NOTE,
                    key @ 1..=120 => (((key - 1) / 12) << 4) | ((key - 1) % 12),
                    _ => CUT,
                });
                out.push(cell.sample);
            }
            if cell.volume > 0 {
                out.push(cell.volume - 1);
            }
            if cell.has_effect() {
                out.extend_from_slice(&[cell.effect, cell.param]);
            }
        }
        out.push(0);
    }
    let size = u16::try_from(out.len() - start).map_err(|_| FormatError::TooDense)?;
    out[start..start + 2].copy_from_slice(&size.to_le_bytes());
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::module::{Marker, ORDER_SKIP};

    pub fn song() -> Module {
        let mut pattern = Pattern::new(6);
        *pattern.cell_mut(63, 5) = Cell {
            key: 49,
            sample: 99,
            volume: 65,
            effect: 4,
            param: 0x0F,
            ..Cell::default()
        };
        pattern.cell_mut(3, 0).key = KEY_CUT;
        let mut samples = vec![Sample::silent(); LETTER_SLOTS];
        samples[0] = Sample {
            name: "sine".into(),
            file: "SINE.SMP".into(),
            data: vec![0i8, 127, -128, 5].into(),
            loop_start: 1,
            loop_len: 3,
            volume: 40,
            rate: 22_050,
            ..Sample::silent()
        };
        samples[98].data = vec![0i16, i16::MAX, i16::MIN].into();
        samples[5].name = "a message".into();
        let patterns = vec![Arc::new(pattern), Arc::new(Pattern::new(6))];
        let mut module = Module::from_parts(6, patterns, samples);
        module.kind = Kind::S3m;
        module.title = "test".into();
        module.orders = vec![0, ORDER_SKIP, 1, ORDER_END, 0];
        module.restart = 0;
        module.tempo = Tempo { speed: 3, bpm: 140 };
        module.desk.old_effects = true;
        module.desk.global_volume = 100;
        for (index, strip) in module.desk.strips.iter_mut().enumerate().take(6) {
            strip.panning = wide_panning(index as u8 * 3);
        }
        module.desk.strips[2].muted = true;
        module
    }

    #[test]
    fn everything_survives_saving() -> Result<(), FormatError> {
        let module = song();
        assert_eq!(read(&write(&module)?)?, module);
        assert_eq!(module.marker_at(1), Some(Marker::Skip));
        assert_eq!(module.muted(), 4);
        Ok(())
    }

    #[test]
    fn panning_has_the_same_sixteen_steps_both_ways() {
        assert!((0..16).all(|step| narrow_panning(wide_panning(step)) == step));
    }

    #[test]
    fn broken_files_never_panic() -> Result<(), FormatError> {
        let bytes = write(&song())?;
        for len in 0..bytes.len() {
            if let Ok(module) = read(&bytes[..len]) {
                assert!(!module.orders.is_empty());
            }
        }
        for at in 0..bytes.len() {
            for value in [0, 1, 0x7F, 0xFF] {
                let mut spoiled = bytes.clone();
                spoiled[at] = value;
                if let Ok(module) = read(&spoiled) {
                    assert!(module.channels() > 0);
                }
            }
        }
        Ok(())
    }
}

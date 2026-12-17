//! Reading and writing IT files of Impulse Tracker.

mod unpack;

use std::sync::Arc;

use crate::bytes::{Reader, put16, put32, read_pc_text, write_pc_text};
use crate::format::FormatError;
use crate::module::{
    ALL_KEYS, CENTRE, Cell, Data, Desk, ENVELOPE_POINTS, Envelope, Extra, Farewell, Instrument,
    KEY_CUT, KEY_FADE, KEY_OFF, Kind, LETTER_SLOTS, Loop, MAX_CHANNELS, MAX_ROWS, MAX_VOLUME,
    Module, ORDER_END, Pattern, ROWS, SURROUND, Sample, Strip, Tempo, Traits, Vibrato,
};
use crate::s3m::last_used;

pub const MAGIC: &[u8] = b"IMPM";
const NAME_LEN: usize = 26;
const FILE_NAME_LEN: usize = 12;
const HEADER: usize = 192;
const INSTRUMENT: usize = 554;
const SAMPLE_HEADER: usize = 80;
const ENVELOPE: usize = 82;
const VERSION: u16 = 0x0214;
/// Instruments of older programs are laid out differently.
const NEW_INSTRUMENTS: u16 = 0x0200;
/// The macros of MIDI: 9 general ones, 16 and 128 to choose from, 32 characters each.
const MACROS: usize = (9 + 16 + 128) * 32;
const SWITCHED_OFF: u8 = 128;

// Flags of the song.
const STEREO: u16 = 1;
const INSTRUMENTS: u16 = 4;
const LINEAR: u16 = 8;
const OLD_EFFECTS: u16 = 16;
const OWN_SLIDE_MEMORY: u16 = 32;
// What else is in the file.
const MESSAGE: u16 = 1;
const HISTORY: u16 = 2;
const HAS_MACROS: u16 = 8;

// Flags of a sample.
const PRESENT: u8 = 1;
const WIDE: u8 = 2;
const TWO_SIDES: u8 = 4;
const COMPRESSED: u8 = 8;
const LOOP: u8 = 16;
const SUSTAIN: u8 = 32;
const PING_PONG_LOOP: u8 = 64;
const PING_PONG_SUSTAIN: u8 = 128;

pub fn read(bytes: &[u8]) -> Result<Module, FormatError> {
    let mut file = Reader {
        bytes,
        at: MAGIC.len(),
    };
    let title = read_pc_text(file.take(NAME_LEN)?);
    file.u16()?;
    let order_count = usize::from(file.u16()?);
    let instrument_count = usize::from(file.u16()?);
    let sample_count = usize::from(file.u16()?);
    let pattern_count = usize::from(file.u16()?);
    file.u16()?;
    let version = file.u16()?;
    let flags = file.u16()?;
    let special = file.u16()?;
    let mut desk = Desk {
        global_volume: file.u8()?.min(128),
        mixing_volume: file.u8()?.min(128),
        ..Desk::default()
    };
    let speed = file.u8()?;
    let bpm = file.u8()?;
    desk.separation = file.u8()?.min(128);
    file.u8()?;
    let message_len = usize::from(file.u16()?);
    let message_at = file.size()?;
    file.u32()?;
    let panning = file.take(MAX_CHANNELS)?;
    let volumes = file.take(MAX_CHANNELS)?;
    if sample_count > LETTER_SLOTS || instrument_count > LETTER_SLOTS {
        return Err(FormatError::TooManySounds);
    }
    if pattern_count > usize::from(ORDER_END) {
        return Err(FormatError::Damaged);
    }
    desk.stereo = flags & STEREO != 0;
    desk.old_effects = flags & OLD_EFFECTS != 0;
    desk.own_slide_memory = flags & OWN_SLIDE_MEMORY != 0;
    let sides = panning.iter().zip(volumes);
    desk.strips = sides
        .map(|(&panning, &volume)| Strip {
            panning: match panning & !SWITCHED_OFF {
                side @ 0..=64 => side,
                _ => SURROUND,
            },
            volume: volume.min(MAX_VOLUME),
            muted: panning & SWITCHED_OFF != 0,
        })
        .collect();
    if special & MESSAGE != 0 {
        desk.message = file.from(message_at).take_up_to(message_len).to_vec();
    }

    let mut orders = file.take(order_count)?.to_vec();
    while orders.last() == Some(&ORDER_END) {
        orders.pop();
    }
    let mut places = |count: usize| -> Result<Vec<usize>, FormatError> {
        (0..count).map(|_| file.size()).collect()
    };
    let instrument_places = places(instrument_count)?;
    let sample_places = places(sample_count)?;
    let pattern_places = places(pattern_count)?;
    if special & HAS_MACROS != 0 {
        if special & HISTORY != 0 {
            let edits = usize::from(file.u16()?);
            file.take(edits * 8)?;
        }
        desk.macros = Arc::new(file.take(MACROS)?.to_vec());
    }

    let mut patterns = Vec::with_capacity(pattern_count);
    for place in pattern_places {
        patterns.push(Arc::new(if place == 0 {
            Pattern::new(MAX_CHANNELS)
        } else {
            read_pattern(file.from(place))?
        }));
    }
    let used = patterns.iter().map(|pattern| last_used(pattern)).max();

    let mut samples = Vec::with_capacity(LETTER_SLOTS);
    for place in sample_places {
        samples.push(read_sample(file.from(place))?);
    }
    samples.resize(LETTER_SLOTS, Sample::silent());
    let mut instruments = Vec::new();
    if flags & INSTRUMENTS != 0 {
        for place in instrument_places {
            let place = file.from(place);
            instruments.push(if version < NEW_INSTRUMENTS {
                read_old_instrument(place)?
            } else {
                read_instrument(place)?
            });
        }
        instruments.resize(LETTER_SLOTS, Instrument::plain_it(String::new(), 0));
    }

    let mut module = Module::from_parts(MAX_CHANNELS, patterns, samples);
    module.kind = Kind::It {
        linear: flags & LINEAR != 0,
    };
    module.title = title;
    module.desk = desk;
    module.tempo = Tempo {
        speed: speed.max(1),
        bpm: bpm.max(32),
    };
    module.instruments = instruments;
    module.orders = orders;
    module.restart = 0;
    if module.orders.is_empty() || !module.complete_patterns() {
        return Err(FormatError::BadLength);
    }
    module.set_channels(used.unwrap_or(0).max(4));
    Ok(module)
}

fn read_pattern(mut file: Reader) -> Result<Pattern, FormatError> {
    let size = usize::from(file.u16()?);
    let rows = usize::from(file.u16()?);
    file.u32()?;
    if !(1..=MAX_ROWS).contains(&rows) {
        return Err(FormatError::Damaged);
    }
    let mut cells = Reader {
        bytes: file.take_up_to(size),
        at: 0,
    };
    let mut pattern = Pattern::with_rows(rows, MAX_CHANNELS);
    let mut masks = [0; MAX_CHANNELS];
    let mut last = [Cell::default(); MAX_CHANNELS];
    let mut row = 0;
    while row < rows {
        // Files cut short in a pattern are still playable.
        let Ok(first) = cells.u8() else { break };
        if first == 0 {
            row += 1;
            continue;
        }
        let channel = usize::from((first - 1) & 63);
        if first & 128 != 0 {
            masks[channel] = cells.u8()?;
        }
        let (mask, last) = (masks[channel], &mut last[channel]);
        if mask & 1 != 0 {
            last.key = match cells.u8()? {
                note @ 0..=119 => note + 1,
                note @ (KEY_CUT | KEY_OFF) => note,
                _ => KEY_FADE,
            };
        }
        if mask & 2 != 0 {
            last.sample = cells.u8()?;
        }
        if mask & 4 != 0 {
            let volume = cells.u8()?;
            last.volume = if volume <= 212 { volume + 1 } else { 0 };
        }
        if mask & 8 != 0 {
            last.effect = cells.u8()?;
            last.param = cells.u8()?;
            if last.effect > 26 {
                (last.effect, last.param) = (0, 0);
            }
        }
        let cell = pattern.cell_mut(row, channel);
        if mask & 0x11 != 0 {
            cell.key = last.key;
        }
        if mask & 0x22 != 0 {
            cell.sample = last.sample;
        }
        if mask & 0x44 != 0 {
            cell.volume = last.volume;
        }
        if mask & 0x88 != 0 {
            (cell.effect, cell.param) = (last.effect, last.param);
        }
    }
    Ok(pattern)
}

fn read_sample(mut file: Reader) -> Result<Sample, FormatError> {
    file.take(MAGIC.len())?;
    let file_name = read_pc_text(file.take(FILE_NAME_LEN)?);
    file.u8()?;
    let own_volume = file.u8()?.min(64);
    let flags = file.u8()?;
    let volume = file.u8()?.min(MAX_VOLUME);
    let name = read_pc_text(file.take(NAME_LEN)?);
    let convert = file.u8()?;
    let panning = file.u8()?;
    let len = file.size()?;
    let main = read_loop(&mut file, flags & LOOP != 0, flags & PING_PONG_LOOP != 0)?;
    let rate = file.u32()?;
    let sustain = read_loop(
        &mut file,
        flags & SUSTAIN != 0,
        flags & PING_PONG_SUSTAIN != 0,
    )?;
    let place = file.size()?;
    let vibrato = file.take(4)?;
    let mut sample = Sample {
        name,
        file: file_name,
        volume,
        panning: (panning & 0x7F).saturating_mul(4),
        rate: if rate == 0 { 8363 } else { rate },
        extra: Extra {
            sustain,
            volume: own_volume,
            pans: panning & 0x80 != 0,
            vibrato: Vibrato {
                rate: vibrato[0],
                depth: vibrato[1],
                sweep: vibrato[2],
                shape: vibrato[3],
            },
        },
        ..Sample::default()
    };
    if !sample.extra.pans {
        sample.panning = CENTRE;
    }
    sample.set_loop(main);
    if flags & PRESENT != 0 {
        let mut data = file.from(place);
        sample.data = read_data(&mut data, len, flags, convert)?;
        if flags & TWO_SIDES != 0 {
            let other = read_data(&mut data, len, flags, convert)?;
            sample.data = sample.data.mixed(&other);
        }
    }
    sample.fix_loop(Kind::It { linear: true });
    Ok(sample)
}

fn read_loop(file: &mut Reader, there: bool, ping_pong: bool) -> Result<Loop, FormatError> {
    let (start, end) = (file.size()?, file.size()?);
    if !there {
        return Ok(Loop::default());
    }
    Ok(Loop {
        start,
        len: end.saturating_sub(start),
        ping_pong,
    })
}

fn read_data(file: &mut Reader, len: usize, flags: u8, convert: u8) -> Result<Data, FormatError> {
    let wide = flags & WIDE != 0;
    // Differences between neighbours; when compressed, taken twice.
    let delta = convert & 4 != 0;
    if flags & COMPRESSED != 0 {
        return Ok(if wide {
            unpack::sixteen(file, len, delta).into()
        } else {
            unpack::eight(file, len, delta).into()
        });
    }
    if convert & !5 != 0 {
        return Err(FormatError::Compressed);
    }
    let signed = convert & 1 != 0;
    Ok(if wide {
        let flip = if signed { 0 } else { 0x8000 };
        let raw = file.take_up_to(len.saturating_mul(2)).as_chunks::<2>().0;
        let values = raw
            .iter()
            .map(|raw| (u16::from_le_bytes(*raw) ^ flip).cast_signed());
        let mut last = 0i16;
        values
            .map(|value| {
                last = if delta {
                    last.wrapping_add(value)
                } else {
                    value
                };
                last
            })
            .collect::<Vec<_>>()
            .into()
    } else {
        let flip = if signed { 0 } else { 0x80 };
        let values = file.take_up_to(len).iter();
        let mut last = 0i8;
        values
            .map(|raw| {
                let value = (raw ^ flip).cast_signed();
                last = if delta {
                    last.wrapping_add(value)
                } else {
                    value
                };
                last
            })
            .collect::<Vec<_>>()
            .into()
    })
}

fn read_instrument(mut file: Reader) -> Result<Instrument, FormatError> {
    file.take(MAGIC.len())?;
    let file_name = read_pc_text(file.take(FILE_NAME_LEN)?);
    let raw = file.take(16)?;
    let name = read_pc_text(file.take(NAME_LEN)?);
    let filter = file.take(6)?;
    let table = read_table(&mut file)?;
    let mut traits = Traits {
        file: file_name,
        table,
        farewell: farewell(raw[1]),
        duplicates: raw[2].min(3),
        duplicate_action: raw[3].min(2),
        pitch_pan: raw[6].cast_signed().clamp(-32, 32),
        pitch_pan_centre: raw[7].min(119),
        volume: raw[8].min(128),
        panning: raw[9],
        random_volume: raw[10].min(100),
        random_panning: raw[11].min(64),
        cutoff: filter[0],
        resonance: filter[1],
        midi: [filter[2], filter[3], filter[4], filter[5]],
        ..Traits::plain(0)
    };
    let volume = read_envelope(file.take(ENVELOPE)?, false);
    let panning = read_envelope(file.take(ENVELOPE)?, true);
    traits.pitch = read_envelope(file.take(ENVELOPE)?, true);
    Ok(Instrument {
        volume,
        panning,
        fadeout: u16::from_le_bytes([raw[4], raw[5]]),
        traits: Some(Box::new(traits)),
        ..Instrument::plain_it(name, 0)
    })
}

fn farewell(raw: u8) -> Farewell {
    match raw {
        1 => Farewell::Continue,
        2 => Farewell::Off,
        3 => Farewell::Fade,
        _ => Farewell::Cut,
    }
}

fn read_table(file: &mut Reader) -> Result<[(u8, u8); ALL_KEYS], FormatError> {
    let mut table = [(0, 0); ALL_KEYS];
    let raw = file.take(ALL_KEYS * 2)?.as_chunks::<2>().0;
    for (entry, [key, number]) in table.iter_mut().zip(raw) {
        *entry = ((*key).min(ALL_KEYS as u8 - 1) + 1, *number);
    }
    Ok(table)
}

/// The order of flags in the file is not that of `Envelope`.
fn swapped(flags: u8) -> u8 {
    flags & !6 | (flags & 2) << 1 | (flags & 4) >> 1
}

fn read_envelope(raw: &[u8], around_zero: bool) -> Envelope {
    let mut envelope = Envelope {
        flags: swapped(raw[0]),
        count: raw[1].min(ENVELOPE_POINTS as u8),
        loop_start: raw[2],
        loop_end: raw[3],
        sustain: raw[4],
        sustain_end: raw[5],
        ..Envelope::default()
    };
    for (point, raw) in envelope.points.iter_mut().zip(raw[6..].as_chunks::<3>().0) {
        let height = if around_zero {
            raw[0].wrapping_add(32)
        } else {
            raw[0]
        };
        *point = (u16::from_le_bytes([raw[1], raw[2]]), height.into());
    }
    envelope
}

/// Before version 2.00 there was only the volume envelope.
fn read_old_instrument(mut file: Reader) -> Result<Instrument, FormatError> {
    file.take(MAGIC.len())?;
    let file_name = read_pc_text(file.take(FILE_NAME_LEN)?);
    let raw = file.take(16)?;
    let name = read_pc_text(file.take(NAME_LEN)?);
    file.take(6)?;
    let table = read_table(&mut file)?;
    file.take(200)?;
    let mut volume = Envelope {
        flags: swapped(raw[1] & 7),
        loop_start: raw[2],
        loop_end: raw[3],
        sustain: raw[4],
        sustain_end: raw[5],
        ..Envelope::default()
    };
    for (point, [at, height]) in volume.points.iter_mut().zip(file.take(50)?.as_chunks().0) {
        if *at == 0xFF {
            break;
        }
        *point = ((*at).into(), (*height).into());
        volume.count += 1;
    }
    Ok(Instrument {
        volume,
        fadeout: u16::from_le_bytes([raw[8], raw[9]]).saturating_mul(2),
        traits: Some(Box::new(Traits {
            file: file_name,
            table,
            farewell: farewell(raw[10]),
            duplicates: raw[11].min(1),
            ..Traits::plain(0)
        })),
        ..Instrument::plain_it(name, 0)
    })
}

pub fn write(module: &Module) -> Result<Vec<u8>, FormatError> {
    let blank = Instrument::plain_it(String::new(), 0);
    let instruments = match module.instruments.iter().rposition(|i| *i != blank) {
        Some(last) => &module.instruments[..=last],
        None => &module.instruments[..module.instruments.len().min(1)],
    };
    let samples = match module.samples.iter().rposition(|s| *s != Sample::silent()) {
        Some(last) => &module.samples[..=last],
        None => &[],
    };
    let mut orders = module.orders.clone();
    orders.push(ORDER_END);
    let desk = &module.desk;
    let flag = |on: bool, flag: u16| if on { flag } else { 0 };

    let mut out = MAGIC.to_vec();
    write_pc_text(&mut out, &module.title, NAME_LEN);
    out.extend_from_slice(&[4, 16]);
    for number in [
        orders.len() as u16,
        instruments.len() as u16,
        samples.len() as u16,
        module.patterns.len() as u16,
        VERSION,
        VERSION,
        flag(desk.stereo, STEREO)
            | flag(!instruments.is_empty(), INSTRUMENTS)
            | flag(module.kind == Kind::It { linear: true }, LINEAR)
            | flag(desk.old_effects, OLD_EFFECTS)
            | flag(desk.own_slide_memory, OWN_SLIDE_MEMORY),
        flag(!desk.message.is_empty(), MESSAGE) | flag(!desk.macros.is_empty(), HAS_MACROS),
    ] {
        put16(&mut out, number);
    }
    out.extend_from_slice(&[
        desk.global_volume,
        desk.mixing_volume,
        module.tempo.speed,
        module.tempo.bpm,
        desk.separation,
        0,
    ]);
    put16(&mut out, desk.message.len() as u16);
    let message_at = out.len();
    out.resize(message_at + 8, 0);
    let strips = desk.strips.iter();
    out.extend(strips.clone().map(|strip| {
        let off = if strip.muted { SWITCHED_OFF } else { 0 };
        strip.panning | off
    }));
    out.extend(strips.map(|strip| strip.volume));
    out.resize(HEADER, 0);
    out.extend_from_slice(&orders);
    let places_at = out.len();
    let count = instruments.len() + samples.len() + module.patterns.len();
    out.resize(places_at + count * 4, 0);
    out.extend_from_slice(&desk.macros);
    let message = out.len();
    set32(&mut out, message_at, message);
    out.extend_from_slice(&desk.message);

    let mut places = Vec::with_capacity(count);
    for instrument in instruments {
        places.push(out.len());
        write_instrument(&mut out, instrument);
    }
    let headers = out.len();
    for sample in samples {
        places.push(out.len());
        write_sample_header(&mut out, sample);
    }
    for pattern in &module.patterns {
        if pattern.is_empty() && pattern.row_count() == ROWS {
            places.push(0);
            continue;
        }
        places.push(out.len());
        write_pattern(&mut out, pattern)?;
    }
    for (index, sample) in samples.iter().enumerate() {
        let place = out.len();
        set32(&mut out, headers + index * SAMPLE_HEADER + 72, place);
        match &sample.data {
            Data::Eight(values) => out.extend(values.iter().map(|value| value.cast_unsigned())),
            Data::Sixteen(values) => {
                for value in values.iter() {
                    out.extend_from_slice(&value.to_le_bytes());
                }
            }
        }
    }
    for (index, place) in places.into_iter().enumerate() {
        set32(&mut out, places_at + index * 4, place);
    }
    Ok(out)
}

fn set32(out: &mut [u8], at: usize, value: usize) {
    out[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
}

fn write_pattern(out: &mut Vec<u8>, pattern: &Pattern) -> Result<(), FormatError> {
    let start = out.len();
    put16(out, 0);
    put16(out, pattern.row_count() as u16);
    put32(out, 0);
    let mut masks = [0; MAX_CHANNELS];
    let mut last = [Cell::default(); MAX_CHANNELS];
    for cells in pattern.rows() {
        for (channel, cell) in cells
            .iter()
            .enumerate()
            .filter(|(_, cell)| !cell.is_empty())
        {
            let before = &mut last[channel];
            let mut mask = 0;
            // What is the same as before is only mentioned.
            let mut mention = |there: bool, same: bool, bit: u8| {
                if there {
                    mask |= if same { bit << 4 } else { bit };
                }
            };
            mention(cell.key > 0, cell.key == before.key, 1);
            mention(cell.sample > 0, cell.sample == before.sample, 2);
            mention(cell.volume > 0, cell.volume == before.volume, 4);
            let same = (cell.effect, cell.param) == (before.effect, before.param);
            mention(cell.has_effect(), same, 8);
            let number = channel as u8 + 1;
            if masks[channel] == mask {
                out.push(number);
            } else {
                out.extend_from_slice(&[number | 128, mask]);
                masks[channel] = mask;
            }
            if mask & 1 != 0 {
                before.key = cell.key;
                out.push(if usize::from(cell.key) <= ALL_KEYS {
                    cell.key - 1
                } else {
                    cell.key
                });
            }
            if mask & 2 != 0 {
                before.sample = cell.sample;
                out.push(cell.sample);
            }
            if mask & 4 != 0 {
                before.volume = cell.volume;
                out.push(cell.volume - 1);
            }
            if mask & 8 != 0 {
                (before.effect, before.param) = (cell.effect, cell.param);
                out.extend_from_slice(&[cell.effect, cell.param]);
            }
        }
        out.push(0);
    }
    let size = u16::try_from(out.len() - start - 8).map_err(|_| FormatError::TooDense)?;
    out[start..start + 2].copy_from_slice(&size.to_le_bytes());
    Ok(())
}

fn write_instrument(out: &mut Vec<u8>, instrument: &Instrument) {
    let end = out.len() + INSTRUMENT;
    let plain = Traits::plain(0);
    let traits = instrument.traits.as_deref().unwrap_or(&plain);
    out.extend_from_slice(b"IMPI");
    write_pc_text(out, &traits.file, FILE_NAME_LEN);
    let farewell = match traits.farewell {
        Farewell::Cut => 0,
        Farewell::Continue => 1,
        Farewell::Off => 2,
        Farewell::Fade => 3,
    };
    out.extend_from_slice(&[0, farewell, traits.duplicates, traits.duplicate_action]);
    put16(out, instrument.fadeout);
    out.extend_from_slice(&[
        traits.pitch_pan.cast_unsigned(),
        traits.pitch_pan_centre,
        traits.volume,
        traits.panning,
        traits.random_volume,
        traits.random_panning,
    ]);
    put16(out, VERSION);
    out.extend_from_slice(&[0, 0]);
    write_pc_text(out, &instrument.name, NAME_LEN);
    out.extend_from_slice(&[traits.cutoff, traits.resonance]);
    out.extend_from_slice(&traits.midi);
    for (key, number) in &traits.table {
        out.extend_from_slice(&[key - 1, *number]);
    }
    for (envelope, around_zero) in [
        (&instrument.volume, false),
        (&instrument.panning, true),
        (&traits.pitch, true),
    ] {
        write_envelope(out, envelope, around_zero);
    }
    out.resize(end, 0);
}

fn write_envelope(out: &mut Vec<u8>, envelope: &Envelope, around_zero: bool) {
    let end = out.len() + ENVELOPE;
    out.extend_from_slice(&[
        swapped(envelope.flags),
        envelope.count,
        envelope.loop_start,
        envelope.loop_end,
        envelope.sustain,
        envelope.sustain_end,
    ]);
    for (at, height) in &envelope.points {
        let height = *height as u8;
        out.push(if around_zero {
            height.wrapping_sub(32)
        } else {
            height
        });
        put16(out, *at);
    }
    out.resize(end, 0);
}

fn write_sample_header(out: &mut Vec<u8>, sample: &Sample) {
    let extra = &sample.extra;
    let flag = |on: bool, flag: u8| if on { flag } else { 0 };
    out.extend_from_slice(b"IMPS");
    write_pc_text(out, &sample.file, FILE_NAME_LEN);
    out.extend_from_slice(&[
        0,
        extra.volume,
        flag(!sample.data.is_empty(), PRESENT)
            | flag(matches!(sample.data, Data::Sixteen(_)), WIDE)
            | flag(sample.loop_len > 0, LOOP)
            | flag(extra.sustain.len > 0, SUSTAIN)
            | flag(sample.ping_pong, PING_PONG_LOOP)
            | flag(extra.sustain.ping_pong, PING_PONG_SUSTAIN),
        sample.volume,
    ]);
    write_pc_text(out, &sample.name, NAME_LEN);
    let panning = (u16::from(sample.panning) + 2) / 4;
    out.extend_from_slice(&[1, panning as u8 | flag(extra.pans, 0x80)]);
    put32(out, sample.data.len());
    put32(out, sample.loop_start);
    put32(out, sample.loop_start + sample.loop_len);
    put32(out, sample.rate as usize);
    put32(out, extra.sustain.start);
    put32(out, extra.sustain.start + extra.sustain.len);
    put32(out, 0);
    let Vibrato {
        shape,
        sweep,
        depth,
        rate,
    } = extra.vibrato;
    out.extend_from_slice(&[rate, depth, sweep, shape]);
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::module::ORDER_SKIP;

    pub fn song() -> Module {
        let mut pattern = Pattern::with_rows(20, 6);
        let cell = Cell {
            key: 120,
            sample: 1,
            volume: 213,
            effect: 26,
            param: 0x7F,
            ..Cell::default()
        };
        *pattern.cell_mut(18, 5) = cell;
        *pattern.cell_mut(19, 5) = Cell { param: 1, ..cell };
        pattern.cell_mut(3, 0).key = KEY_OFF;
        pattern.cell_mut(4, 0).key = KEY_FADE;
        pattern.cell_mut(5, 0).key = KEY_CUT;
        let mut samples = vec![Sample::silent(); LETTER_SLOTS];
        samples[0] = Sample {
            name: "sine".into(),
            file: "SINE.ITS".into(),
            data: vec![0i8, 127, -128, 5].into(),
            loop_start: 1,
            loop_len: 3,
            ping_pong: true,
            volume: 40,
            rate: 22_050,
            panning: 60,
            extra: Extra {
                sustain: Loop {
                    start: 0,
                    len: 2,
                    ping_pong: false,
                },
                volume: 50,
                pans: true,
                vibrato: Vibrato {
                    shape: 1,
                    sweep: 2,
                    depth: 3,
                    rate: 4,
                },
            },
            ..Sample::silent()
        };
        samples[1].data = vec![0i16, i16::MAX, i16::MIN].into();
        let mut envelope = Envelope {
            count: 3,
            sustain: 1,
            sustain_end: 2,
            loop_end: 2,
            flags: Envelope::ON | Envelope::SUSTAIN | Envelope::CARRY,
            ..Envelope::default()
        };
        // The unused points of the lines around zero are in their middle.
        envelope.points[1] = (10, 64);
        envelope.points[2] = (500, 3);
        let mut first = Instrument::plain_it("piano".into(), 1);
        first.volume = envelope;
        first.panning = envelope;
        first.fadeout = 256;
        if let Some(traits) = &mut first.traits {
            traits.file = "PIANO.ITI".into();
            traits.pitch = envelope;
            traits.pitch.flags = Envelope::ON | Envelope::FILTER;
            traits.farewell = Farewell::Fade;
            traits.pitch_pan = -5;
            traits.cutoff = 128 | 100;
            traits.table[70..].fill((71, 2));
        }
        let mut instruments = vec![Instrument::plain_it(String::new(), 0); LETTER_SLOTS];
        instruments[0] = first;
        instruments[9].name = "a message".into();
        let patterns = vec![Arc::new(pattern), Arc::new(Pattern::new(6))];
        let mut module = Module::from_parts(6, patterns, samples);
        module.kind = Kind::It { linear: true };
        module.title = "test".into();
        module.instruments = instruments;
        module.orders = vec![0, ORDER_SKIP, 1, 0];
        module.restart = 0;
        module.tempo = Tempo { speed: 3, bpm: 140 };
        module.desk.strips[1].panning = SURROUND;
        module.desk.strips[2].muted = true;
        module.desk.message = b"hello".to_vec();
        module.desk.macros = Arc::new(vec![7; MACROS]);
        module
    }

    #[test]
    fn everything_survives_saving() -> Result<(), FormatError> {
        let module = song();
        assert_eq!(read(&write(&module)?)?, module);
        Ok(())
    }

    #[test]
    fn a_free_sample_is_offered_to_a_blank_instrument() {
        let mut module = song();
        let sounds = module.sounds();
        let at = |index| sounds.iter().filter(move |sound| sound.index == index);
        assert_eq!(at(0).map(|s| s.sample).collect::<Vec<_>>(), [0, 1]);
        let Some(&second) = at(1).next() else {
            return assert!(at(1).next().is_some());
        };
        assert_eq!(second.sample, 2);
        module.connect(second);
        assert!(module.is_plain(second));
    }

    #[test]
    fn broken_files_never_panic() -> Result<(), FormatError> {
        let mut module = song();
        module.desk.macros = Arc::default();
        let bytes = write(&module)?;
        for len in (0..bytes.len()).step_by(3) {
            if let Ok(module) = read(&bytes[..len]) {
                assert!(!module.orders.is_empty());
            }
        }
        // The headers byte by byte, the long instruments here and there.
        for at in (0..HEADER).chain((HEADER..bytes.len()).step_by(7)) {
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

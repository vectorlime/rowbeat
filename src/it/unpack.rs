//! Samples of IT squeezed by version 2.14 and, with differences taken twice, 2.15.
//!
//! Values come in blocks, each with its own size. Within a block they are differences written in
//! as few bits as they need; special values change how many bits the next ones take.

use crate::bytes::Reader;

/// Bits of a block, from the lowest one.
struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn take(&mut self, count: u32) -> Option<u32> {
        let mut value = 0;
        for bit in 0..count {
            let byte = *self.bytes.get(self.at / 8)?;
            value |= u32::from(byte >> (self.at % 8) & 1) << bit;
            self.at += 1;
        }
        Some(value)
    }
}

/// How the two sizes of values differ.
struct Size {
    /// Bits of a value.
    value: u32,
    /// Values in a block.
    block: usize,
    /// Bits that say the new width when the width is small.
    short: u32,
    /// How many values around the middle change the width when it is average.
    border: u32,
}

const EIGHT: Size = Size {
    value: 8,
    block: 0x8000,
    short: 3,
    border: 4,
};
const SIXTEEN: Size = Size {
    value: 16,
    block: 0x4000,
    short: 4,
    border: 8,
};

/// Damaged data ends in silence.
pub fn eight(file: &mut Reader, len: usize, twice: bool) -> Vec<i8> {
    let values = unpack(file, len, twice, &EIGHT);
    values.into_iter().map(|value| value as i8).collect()
}

pub fn sixteen(file: &mut Reader, len: usize, twice: bool) -> Vec<i16> {
    let values = unpack(file, len, twice, &SIXTEEN);
    values.into_iter().map(|value| value as i16).collect()
}

fn unpack(file: &mut Reader, len: usize, twice: bool, size: &Size) -> Vec<i32> {
    // Spoiled files promise more than they have.
    let rest = file.bytes.len().saturating_sub(file.at);
    let len = len.min(rest.saturating_mul(8));
    let mut values = Vec::with_capacity(len);
    while values.len() < len {
        let Ok(packed) = file.u16() else { break };
        let block = Bits {
            bytes: file.take_up_to(packed.into()),
            at: 0,
        };
        let count = size.block.min(len - values.len());
        let before = values.len();
        unpack_block(block, count, twice, size, &mut values);
        values.resize(before + count, 0);
    }
    values.resize(len, 0);
    values
}

fn unpack_block(mut bits: Bits, count: usize, twice: bool, size: &Size, out: &mut Vec<i32>) {
    let widest = size.value + 1;
    let mut width = widest;
    let (mut once, mut sum) = (0i32, 0i32);
    let end = out.len() + count;
    while out.len() < end {
        let Some(value) = bits.take(width) else {
            return;
        };
        let next = if width < 7 {
            if value == 1 << (width - 1) {
                match bits.take(size.short) {
                    Some(short) => Some(skipping(short + 1, width)),
                    None => return,
                }
            } else {
                None
            }
        } else if width < widest {
            let middle = ((1 << size.value) - 1) >> (widest - width);
            let border = middle - size.border;
            (value > border && value <= border + size.border * 2)
                .then(|| skipping(value - border, width))
        } else {
            (value >> size.value & 1 == 1).then_some((value + 1) & 0xFF)
        };
        if let Some(next) = next {
            if next == 0 || next > widest {
                return;
            }
            width = next;
            continue;
        }
        // The highest bit is the sign.
        let shift = 32 - width.min(size.value);
        let step = (value << shift).cast_signed() >> shift;
        once = once.wrapping_add(step);
        sum = sum.wrapping_add(once);
        let full = if twice { sum } else { once };
        let shift = 32 - size.value;
        out.push(full << shift >> shift);
    }
}

/// The present width is never among the new ones, so those above it are one less.
fn skipping(new: u32, width: u32) -> u32 {
    if new < width { new } else { new + 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes values bit by bit, the way the block holds them.
    fn block(parts: &[(u32, u32)]) -> Vec<u8> {
        let bits: Vec<bool> = parts
            .iter()
            .flat_map(|&(value, width)| (0..width).map(move |bit| value >> bit & 1 == 1))
            .collect();
        let bytes: Vec<u8> = bits
            .chunks(8)
            .map(|byte| {
                let set = byte.iter().enumerate().filter(|(_, set)| **set);
                set.fold(0, |byte, (bit, _)| byte | 1 << bit)
            })
            .collect();
        let mut out = (bytes.len() as u16).to_le_bytes().to_vec();
        out.extend(bytes);
        out
    }

    #[test]
    fn widths_change_on_the_way() {
        // Nine bits: 5, then the width 3; three bits: -1, 2, then the width 7 and 10.
        let bytes = block(&[(5, 9), (0x102, 9), (7, 3), (2, 3), (4, 3), (5, 3), (10, 7)]);
        let read = |twice| {
            let mut file = Reader {
                bytes: &bytes,
                at: 0,
            };
            eight(&mut file, 4, twice)
        };
        assert_eq!(read(false), [5, 4, 6, 16]);
        assert_eq!(read(true), [5, 9, 15, 31]);
    }

    #[test]
    fn damaged_blocks_end_in_silence() {
        let mut file = Reader {
            bytes: &[9, 0, 1],
            at: 0,
        };
        assert_eq!(sixteen(&mut file, 5, false), [0; 5]);
    }
}

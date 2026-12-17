//! Short waves made in the editor instead of recorded ones.

use std::f32::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Sine,
    Triangle,
    Saw,
    Square,
    Noise,
}

impl Shape {
    pub const ALL: [Self; 5] = [
        Self::Sine,
        Self::Triangle,
        Self::Saw,
        Self::Square,
        Self::Noise,
    ];
}

/// Lengths of one period; every doubling sounds an octave lower.
pub const LENGTHS: [usize; 4] = [16, 32, 64, 128];
/// Longer samples are recordings: a pen a pixel wide would wipe hundreds of values at once.
pub const DRAWABLE: usize = 512;
/// A noise as short as a wave would buzz on a note.
const NOISE_LEN: usize = 8192;

pub fn generate(shape: Shape, len: usize) -> Vec<i8> {
    if shape == Shape::Noise {
        let mut state = 0x9E37_79B9_u32;
        return (0..NOISE_LEN)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state.to_le_bytes()[3].cast_signed()
            })
            .collect();
    }
    (0..len)
        .map(|index| {
            let phase = index as f32 / len as f32;
            let value = match shape {
                Shape::Sine | Shape::Noise => (phase * 2.0 * PI).sin(),
                Shape::Triangle => 1.0 - 4.0 * ((phase + 0.25).fract() - 0.5).abs(),
                Shape::Saw => 2.0 * phase - 1.0,
                Shape::Square => {
                    if phase < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
            };
            (value * 127.0).round() as i8
        })
        .collect()
}

/// A point of the wave under the pen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub index: usize,
    pub value: i8,
}

/// Draws a straight line between two places of the pen, leaving no gaps on a fast move.
pub fn draw(len: usize, from: Point, to: Point, mut put: impl FnMut(usize, i8)) {
    let (left, right) = if from.index <= to.index {
        (from, to)
    } else {
        (to, from)
    };
    let span = (right.index - left.index).max(1) as f32;
    for index in left.index..(right.index + 1).min(len) {
        let share = (index - left.index) as f32 / span;
        let height =
            f32::from(left.value) + (f32::from(right.value) - f32::from(left.value)) * share;
        put(index, height.round() as i8);
    }
    if to.index < len {
        put(to.index, to.value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waves_have_their_shapes() {
        assert_eq!(generate(Shape::Sine, 16)[4], 127);
        assert_eq!(generate(Shape::Triangle, 16)[..5], [0, 32, 64, 95, 127]);
        assert_eq!(generate(Shape::Saw, 16)[0], -127);
        assert_eq!(generate(Shape::Square, 16)[7..9], [127, -127]);
        assert_eq!(generate(Shape::Noise, 16).len(), NOISE_LEN);
    }

    #[test]
    fn the_pen_fills_the_gap_both_ways() {
        let (a, b) = (
            Point { index: 1, value: 0 },
            Point {
                index: 5,
                value: 40,
            },
        );
        let mut data = [0; 7];
        draw(7, a, b, |index, value| data[index] = value);
        assert_eq!(data, [0, 0, 10, 20, 30, 40, 0]);
        let mut back = [0; 7];
        draw(7, b, a, |index, value| back[index] = value);
        assert_eq!(back, data);
    }
}

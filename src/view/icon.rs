//! Pictures on the buttons. Only their shape matters: the colour comes from the button.

use gpui::{Hsla, Svg, prelude::*, px, svg};

use crate::wave::Shape;

const SIZE: f32 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Open,
    Save,
    Play,
    Repeat,
    Stop,
    Record,
    New,
    Copy,
    Remove,
    Sounds,
    Import,
    Take,
    Close,
    Compose,
    Synth,
    Sine,
    Triangle,
    Saw,
    Square,
    Noise,
}

impl Icon {
    fn data(self) -> &'static [u8] {
        match self {
            Self::Open => include_bytes!("../../assets/icons/open.svg"),
            Self::Save => include_bytes!("../../assets/icons/save.svg"),
            Self::Play => include_bytes!("../../assets/icons/play.svg"),
            Self::Repeat => include_bytes!("../../assets/icons/repeat.svg"),
            Self::Stop => include_bytes!("../../assets/icons/stop.svg"),
            Self::Record => include_bytes!("../../assets/icons/record.svg"),
            Self::New => include_bytes!("../../assets/icons/new.svg"),
            Self::Copy => include_bytes!("../../assets/icons/copy.svg"),
            Self::Remove => include_bytes!("../../assets/icons/remove.svg"),
            Self::Sounds => include_bytes!("../../assets/icons/sounds.svg"),
            Self::Import => include_bytes!("../../assets/icons/import.svg"),
            Self::Take => include_bytes!("../../assets/icons/take.svg"),
            Self::Close => include_bytes!("../../assets/icons/close.svg"),
            Self::Compose => include_bytes!("../../assets/icons/compose.svg"),
            Self::Synth => include_bytes!("../../assets/icons/synth.svg"),
            Self::Sine => include_bytes!("../../assets/icons/sine.svg"),
            Self::Triangle => include_bytes!("../../assets/icons/triangle.svg"),
            Self::Saw => include_bytes!("../../assets/icons/saw.svg"),
            Self::Square => include_bytes!("../../assets/icons/square.svg"),
            Self::Noise => include_bytes!("../../assets/icons/noise.svg"),
        }
    }

    pub fn draw(self, colour: Hsla) -> Svg {
        svg()
            .data(self.data())
            .flex_none()
            .size(px(SIZE))
            .text_color(colour)
    }
}

impl From<Shape> for Icon {
    fn from(shape: Shape) -> Self {
        match shape {
            Shape::Sine => Self::Sine,
            Shape::Triangle => Self::Triangle,
            Shape::Saw => Self::Saw,
            Shape::Square => Self::Square,
            Shape::Noise => Self::Noise,
        }
    }
}

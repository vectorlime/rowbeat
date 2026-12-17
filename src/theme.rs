//! Colour themes as plain numbers; the window turns them into its own colours.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Dark,
    Light,
    Blue,
    Green,
    Violet,
    Rose,
}

/// Colours are `0xRRGGBB`.
#[derive(Debug)]
pub struct Palette {
    pub paper: u32,
    pub ink: u32,
    pub muted: u32,
    pub faint: u32,
    pub line: u32,
    pub beat: u32,
    pub selected: u32,
    pub accent: u32,
    pub note: u32,
    pub sample: u32,
    pub effect: u32,
    /// Taken in turn by the channels; none leaves them in the ink.
    pub channels: &'static [u32],
}

/// Neighbours differ in hue, so that channels are told apart at a glance.
const ON_DARK: [u32; 8] = [
    0xFF8F80, 0x6FD3E8, 0xF5C65B, 0xB9A2FF, 0x8FDC82, 0xFF9AD2, 0x84B6FF, 0xF2A65E,
];

const DARK: Palette = Palette {
    paper: 0x1A1917,
    ink: 0xECE7DC,
    muted: 0x9C968A,
    faint: 0x575349,
    line: 0x35322D,
    beat: 0x24221F,
    selected: 0x45402F,
    accent: 0xEE6C4D,
    note: 0xF2C46D,
    sample: 0x7FC8BE,
    effect: 0xE79BC0,
    channels: &ON_DARK,
};

const LIGHT: Palette = Palette {
    paper: 0xF6F2EA,
    ink: 0x2A2722,
    muted: 0x6A6357,
    faint: 0xA89F8F,
    line: 0xD8D0C1,
    beat: 0xEBE5D8,
    selected: 0xE2D3AB,
    accent: 0xC2412A,
    note: 0x2A2722,
    sample: 0x6A6357,
    effect: 0x2A2722,
    channels: &[],
};

const BLUE: Palette = Palette {
    paper: 0x141B26,
    ink: 0xDCE6F2,
    muted: 0x8A9BB0,
    faint: 0x4A5A70,
    line: 0x283445,
    beat: 0x1B2533,
    selected: 0x2A4466,
    accent: 0x4FB3F6,
    note: 0x9AD7FF,
    sample: 0xF0C674,
    effect: 0xC9A8FF,
    channels: &ON_DARK,
};

const GREEN: Palette = Palette {
    paper: 0x121C17,
    ink: 0xDDEBE0,
    muted: 0x8BA394,
    faint: 0x4A6253,
    line: 0x273830,
    beat: 0x19261F,
    selected: 0x2A4D3A,
    accent: 0x5FD38D,
    note: 0xA4EDB8,
    sample: 0xEBCB7A,
    effect: 0x8CCBF2,
    channels: &ON_DARK,
};

const VIOLET: Palette = Palette {
    paper: 0x1C1726,
    ink: 0xE8E0F2,
    muted: 0x9F93B3,
    faint: 0x5C5070,
    line: 0x352C46,
    beat: 0x261F33,
    selected: 0x48366B,
    accent: 0xB98CFF,
    note: 0xD9BFFF,
    sample: 0x7FD8D0,
    effect: 0xFFB38A,
    channels: &ON_DARK,
};

const ROSE: Palette = Palette {
    paper: 0x23161B,
    ink: 0xF2DFE4,
    muted: 0xB3929B,
    faint: 0x6E4E59,
    line: 0x45303A,
    beat: 0x2F1E25,
    selected: 0x5E3042,
    accent: 0xFF7FA3,
    note: 0xFFB3C8,
    sample: 0xF2CB85,
    effect: 0xA9C4FF,
    channels: &ON_DARK,
};

impl Theme {
    pub const ALL: [Self; 6] = [
        Self::Dark,
        Self::Light,
        Self::Blue,
        Self::Green,
        Self::Violet,
        Self::Rose,
    ];

    pub fn palette(self) -> &'static Palette {
        match self {
            Self::Dark => &DARK,
            Self::Light => &LIGHT,
            Self::Blue => &BLUE,
            Self::Green => &GREEN,
            Self::Violet => &VIOLET,
            Self::Rose => &ROSE,
        }
    }

    /// The name in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::Blue => "blue",
            Self::Green => "green",
            Self::Violet => "violet",
            Self::Rose => "rose",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|theme| theme.key() == key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Contrast ratio as WCAG defines it.
    fn contrast(a: u32, b: u32) -> f64 {
        let luminance = |colour: u32| {
            let part = |shift: u32| {
                let value = f64::from(colour >> shift & 0xFF) / 255.0;
                if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_is_readable_in_every_theme() {
        for theme in Theme::ALL {
            let palette = theme.palette();
            for under in [palette.paper, palette.beat, palette.selected] {
                assert!(contrast(palette.ink, under) >= 7.0, "{theme:?} ink");
            }
            for under in [palette.paper, palette.beat, palette.selected] {
                for (name, colour) in [("note", palette.note), ("effect", palette.effect)] {
                    assert!(contrast(colour, under) >= 4.5, "{theme:?} {name}");
                }
            }
            for &colour in palette.channels.iter().chain([&palette.sample]) {
                assert!(
                    contrast(colour, palette.paper) >= 4.5,
                    "{theme:?} {colour:06X}"
                );
            }
            for (name, colour) in [("muted", palette.muted), ("accent", palette.accent)] {
                assert!(contrast(colour, palette.paper) >= 4.5, "{theme:?} {name}");
            }
        }
    }
}

//! Little-endian numbers and texts of the formats from the PC.

use crate::format::FormatError;

/// Walks over the file; beyond its end there is an error, never a panic.
pub struct Reader<'a> {
    pub bytes: &'a [u8],
    pub at: usize,
}

impl<'a> Reader<'a> {
    pub fn take(&mut self, len: usize) -> Result<&'a [u8], FormatError> {
        let end = self.at.checked_add(len).ok_or(FormatError::Truncated)?;
        let taken = self.bytes.get(self.at..end);
        self.at = end;
        taken.ok_or(FormatError::Truncated)
    }

    /// The same file from another place.
    pub fn from(&self, at: usize) -> Self {
        Self {
            bytes: self.bytes,
            at,
        }
    }

    /// As much as there is.
    pub fn take_up_to(&mut self, len: usize) -> &'a [u8] {
        let rest = self.bytes.get(self.at..).unwrap_or_default();
        self.at = self.at.saturating_add(len);
        &rest[..len.min(rest.len())]
    }

    pub fn u8(&mut self) -> Result<u8, FormatError> {
        Ok(self.take(1)?[0])
    }

    pub fn u16(&mut self) -> Result<u16, FormatError> {
        let bytes = self.take(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    pub fn u32(&mut self) -> Result<u32, FormatError> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub fn size(&mut self) -> Result<usize, FormatError> {
        Ok(self.u32()? as usize)
    }
}

pub fn put16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub fn put32(out: &mut Vec<u8>, value: usize) {
    out.extend_from_slice(&(value as u32).to_le_bytes());
}

/// What the PC showed for the bytes from 0x7F on: code page 437.
const PC_CHARS: &str = "\
    ⌂ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒ\
    áíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐\
    └┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀\
    αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";
const PC_CHARS_FROM: u8 = 0x7F;

/// A text as the trackers of the PC wrote it.
pub fn read_pc_text(bytes: &[u8]) -> String {
    let text: String = bytes
        .iter()
        .map(|&byte| match byte.checked_sub(PC_CHARS_FROM) {
            Some(index) => PC_CHARS.chars().nth(index.into()).unwrap_or(' '),
            None if byte < 0x20 => ' ',
            None => char::from(byte),
        })
        .collect();
    text.trim_end().to_owned()
}

pub fn pc_byte(c: char) -> Option<u8> {
    if c == ' ' || c.is_ascii_graphic() {
        return u8::try_from(c).ok();
    }
    let index = PC_CHARS.chars().position(|known| known == c)?;
    u8::try_from(index).ok()?.checked_add(PC_CHARS_FROM)
}

pub fn write_pc_text(out: &mut Vec<u8>, text: &str, len: usize) {
    let encoded = text.chars().map(|c| pc_byte(c).unwrap_or(b'?'));
    out.extend(encoded.chain(std::iter::repeat(0)).take(len));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_of_the_pc_are_read_and_written_back() {
        assert_eq!(read_pc_text(b"J\x84rf\x84lla\0\0"), "Järfälla");
        assert_eq!(read_pc_text(&[0xFA, 0xDB, 0xDF, 0xDB]), "·█▀█");
        let all: Vec<u8> = (0x20..=0xFF).chain(*b".").collect();
        let text = read_pc_text(&all);
        let mut out = Vec::new();
        write_pc_text(&mut out, &text, all.len());
        assert_eq!(out, all);
    }

    #[test]
    fn a_letter_the_pc_did_not_have_becomes_a_question_mark() {
        let mut out = Vec::new();
        write_pc_text(&mut out, "Яa", 4);
        assert_eq!(out, b"?a\0\0");
    }
}

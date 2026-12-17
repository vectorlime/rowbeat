//! The computer keyboard as a piano: two rows of keys, an octave each.

/// Semitones above the lower octave's C. Names are those of the US layout; the system reports
/// them for other alphabets too.
pub fn piano(key: &str) -> Option<usize> {
    const LOWER: [&str; 12] = ["z", "s", "x", "d", "c", "v", "g", "b", "h", "n", "j", "m"];
    const UPPER: [&str; 12] = ["q", "2", "w", "3", "e", "r", "5", "t", "6", "y", "7", "u"];
    let find = |keys: [&str; 12]| keys.iter().position(|&k| k == key);
    find(LOWER).or_else(|| find(UPPER).map(|semitone| semitone + 12))
}

/// What a key of one character types into the columns of numbers and commands.
pub fn symbol(key: &str) -> Option<char> {
    let mut chars = key.chars();
    let symbol = match chars.next()? {
        // The plus is on this key; Shift is not worth asking for.
        '=' => '+',
        other => other,
    };
    chars.next().is_none().then_some(symbol)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_rows_are_an_octave_apart() {
        assert_eq!((piano("z"), piano("q")), (Some(0), Some(12)));
        assert_eq!((piano("m"), piano("u")), (Some(11), Some(23)));
        assert_eq!(piano("enter"), None);
    }

    #[test]
    fn named_keys_type_nothing() {
        assert_eq!(symbol("f"), Some('f'));
        assert_eq!(symbol("f5"), None);
        assert_eq!(symbol("="), Some('+'));
    }
}

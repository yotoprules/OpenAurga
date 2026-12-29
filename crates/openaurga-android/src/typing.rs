//! The keys that type a character on a US keyboard, which is the layout the connected computer sees.

const SHIFT: u8 = 2;

/// Modifiers and a USB key code, or `None` for a character without a key.
pub fn stroke(c: char) -> Option<(u8, u8)> {
    /// Plain and shifted characters of the keys from 0x2d on, without the one that US keyboards lack.
    const SIGNS: [(char, char, u8); 11] = [
        ('-', '_', 0x2d),
        ('=', '+', 0x2e),
        ('[', '{', 0x2f),
        (']', '}', 0x30),
        ('\\', '|', 0x31),
        (';', ':', 0x33),
        ('\'', '"', 0x34),
        ('`', '~', 0x35),
        (',', '<', 0x36),
        ('.', '>', 0x37),
        ('/', '?', 0x38),
    ];
    Some(match c {
        'a'..='z' => (0, c as u8 - b'a' + 4),
        'A'..='Z' => (SHIFT, c as u8 - b'A' + 4),
        '1'..='9' => (0, c as u8 - b'1' + 0x1e),
        '0' => (0, 0x27),
        '\n' | '\r' => (0, 0x28),
        '\u{8}' => (0, 0x2a),
        '\t' => (0, 0x2b),
        ' ' | '\u{a0}' => (0, 0x2c),
        '\u{2018}' | '\u{2019}' => (0, 0x34),
        '\u{201c}' | '\u{201d}' => (SHIFT, 0x34),
        '\u{2013}' | '\u{2014}' => (0, 0x2d),
        _ => {
            if let Some(i) = "!@#$%^&*()".find(c) {
                return Some((SHIFT, 0x1e + i as u8));
            }
            let (plain, _, key) = *SIGNS.iter().find(|s| s.0 == c || s.1 == c)?;
            (if plain == c { 0 } else { SHIFT }, key)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_printable_character_has_its_own_stroke() {
        let mut seen = std::collections::HashSet::new();
        for c in ' '..='~' {
            assert!(seen.insert(stroke(c).unwrap_or_else(|| panic!("{c}"))), "{c}");
        }
    }

    #[test]
    fn known_strokes() {
        for (c, s) in [('a', (0, 4)), ('Z', (2, 0x1d)), (')', (2, 0x27)), ('0', (0, 0x27)), ('?', (2, 0x38)), ('\n', (0, 0x28))] {
            assert_eq!(stroke(c), Some(s));
        }
        assert_eq!(stroke('é'), None);
    }
}

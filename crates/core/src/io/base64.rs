//! Base64 (RFC 4648) as glTF files use it for data inside their text.

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `None` when the text is not Base64. The `=` at the end may be missing.
pub(super) fn decode(text: &[u8]) -> Option<Vec<u8>> {
    let padding = text.iter().rev().take_while(|&&letter| letter == b'=');
    let text = text.get(..text.len() - padding.count().min(2))?;
    let mut values = [None; 256];
    for (value, &letter) in (0_u32..).zip(LETTERS) {
        values[usize::from(letter)] = Some(value);
    }

    let mut bytes = Vec::with_capacity(text.len() / 4 * 3 + 2);
    for group in text.chunks(4) {
        // Four letters of 6 bits are three bytes; fewer letters at the end are one or two.
        let mut bits = 0;
        for &letter in group {
            bits = bits << 6 | values[usize::from(letter)]?;
        }
        bits <<= 6 * (4 - group.len());
        let [_, a, b, c] = bits.to_be_bytes();
        match group.len() {
            4 => bytes.extend_from_slice(&[a, b, c]),
            3 => bytes.extend_from_slice(&[a, b]),
            2 => bytes.push(a),
            _ => return None,
        }
    }
    Some(bytes)
}

#[cfg(test)]
pub(super) fn encode(bytes: &[u8]) -> String {
    let mut text = String::new();
    for group in bytes.chunks(3) {
        let mut padded = [0; 4];
        padded[1..=group.len()].copy_from_slice(group);
        let bits = u32::from_be_bytes(padded);
        for position in 0..4 {
            if position <= group.len() {
                text.push(LETTERS[(bits >> (18 - 6 * position) & 63) as usize].into());
            } else {
                text.push('=');
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_examples_of_the_standard() {
        for (text, expected) in [
            ("", ""),
            ("Zg==", "f"),
            ("Zg", "f"),
            ("Zm8=", "fo"),
            ("Zm9v", "foo"),
            ("Zm9vYmFy", "foobar"),
        ] {
            assert_eq!(decode(text.as_bytes()).unwrap(), expected.as_bytes());
        }
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(decode(encode(&all).as_bytes()).unwrap(), all);
    }

    #[test]
    fn refuses_everything_else() {
        for text in ["Z", "Zm9vY", "Zm 9", "Zm9v\n", "====", "Z===", "%20"] {
            assert_eq!(decode(text.as_bytes()), None, "{text}");
        }
    }
}

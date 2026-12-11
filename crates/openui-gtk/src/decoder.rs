//! Byte → text decoding for streamed replies, kept apart from chunk handling.
//!
//! A transport reads bytes; a network chunk can end inside a multibyte UTF-8 character. The
//! decoder holds such an incomplete tail until the next chunk completes it, so the program
//! text never sees half a character. Invalid bytes become U+FFFD (as the WHATWG `TextDecoder`
//! does with `fatal: false`) and are counted; an incomplete tail at the end of the stream is
//! one U+FFFD.

/// Streaming UTF-8 decoder. `decode` may be called with any split of the byte stream;
/// concatenating its outputs plus `finish()` gives `String::from_utf8_lossy` of all bytes.
#[derive(Clone, Debug, Default)]
pub struct Utf8Decoder {
    /// Bytes of a character that has not arrived completely (at most 3).
    tail: Vec<u8>,
    replaced: usize,
}

/// The expected length of a UTF-8 sequence starting with `b`, or `None` for a byte that cannot
/// start one.
fn sequence_len(b: u8) -> Option<usize> {
    match b {
        0x00..=0x7F => Some(1),
        0xC2..=0xDF => Some(2),
        0xE0..=0xEF => Some(3),
        0xF0..=0xF4 => Some(4),
        _ => None,
    }
}

impl Utf8Decoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Decodes `bytes`, returning the complete characters; an incomplete character at the end
    /// is kept for the next call.
    pub fn decode(&mut self, bytes: &[u8]) -> String {
        let mut buf;
        let input: &[u8] = if self.tail.is_empty() {
            bytes
        } else {
            buf = std::mem::take(&mut self.tail);
            buf.extend_from_slice(bytes);
            &buf
        };
        // Find where a possibly incomplete last character starts.
        let mut cut = input.len();
        let start = input.len().saturating_sub(3);
        for i in (start..input.len()).rev() {
            let b = input[i];
            if b & 0xC0 == 0x80 {
                continue; // continuation byte: look further back
            }
            if let Some(n) = sequence_len(b)
                && i + n > input.len()
                && std::str::from_utf8(&input[i..]).err().is_some_and(|e| e.error_len().is_none())
            {
                cut = i;
            }
            break;
        }
        let (done, rest) = input.split_at(cut);
        let text = String::from_utf8_lossy(done);
        if let std::borrow::Cow::Owned(t) = &text {
            self.replaced += t.matches('\u{FFFD}').count();
        }
        let out = text.into_owned();
        self.tail = rest.to_vec();
        out
    }

    /// Ends the stream: an incomplete character left over becomes U+FFFD.
    pub fn finish(&mut self) -> String {
        if self.tail.is_empty() {
            return String::new();
        }
        self.tail.clear();
        self.replaced += 1;
        "\u{FFFD}".to_string()
    }

    /// Bytes held back waiting for the rest of a character.
    pub fn pending_bytes(&self) -> usize {
        self.tail.len()
    }

    /// How many U+FFFD replacements were produced for invalid or truncated input (an upper
    /// bound when the input itself contained U+FFFD).
    pub fn replacements(&self) -> usize {
        self.replaced
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_split(bytes: &[u8], cuts: &[usize]) -> String {
        let mut d = Utf8Decoder::new();
        let mut out = String::new();
        let mut at = 0;
        for &c in cuts {
            out.push_str(&d.decode(&bytes[at..c]));
            at = c;
        }
        out.push_str(&d.decode(&bytes[at..]));
        out.push_str(&d.finish());
        out
    }

    #[test]
    fn every_split_of_multibyte_text_decodes_the_same() {
        let text = "a€ç😀 Çanakkale ✓\u{10FFFF}z";
        let bytes = text.as_bytes();
        for i in 0..=bytes.len() {
            assert_eq!(decode_split(bytes, &[i]), text, "cut at {i}");
            for j in i..=bytes.len() {
                assert_eq!(decode_split(bytes, &[i, j]), text, "cuts at {i},{j}");
            }
        }
        // One byte at a time.
        let cuts: Vec<usize> = (1..bytes.len()).collect();
        assert_eq!(decode_split(bytes, &cuts), text);
    }

    #[test]
    fn invalid_and_truncated_bytes_match_lossy_decoding() {
        let cases: &[&[u8]] = &[
            b"ok\xFFok",
            b"\xC3",
            b"ab\xE2\x82",
            b"\xF0\x9F\x98",
            b"\xED\xA0\x80x", // a UTF-16 surrogate encoded in UTF-8 is invalid
            b"\xC0\xAFz",
            b"\x80\x80",
        ];
        for bytes in cases {
            let want = String::from_utf8_lossy(bytes).into_owned();
            for i in 0..=bytes.len() {
                assert_eq!(decode_split(bytes, &[i]), want, "{bytes:?} cut at {i}");
            }
        }
    }

    #[test]
    fn holds_only_an_incomplete_tail() {
        let mut d = Utf8Decoder::new();
        assert_eq!(d.decode("x€".as_bytes().split_at(2).0), "x");
        assert_eq!(d.pending_bytes(), 1);
        assert_eq!(d.decode(&"€".as_bytes()[1..]), "€");
        assert_eq!(d.pending_bytes(), 0);
        assert_eq!(d.finish(), "");
        assert_eq!(d.replacements(), 0);
        assert_eq!(d.decode(b"\xE2\x82"), "");
        assert_eq!(d.finish(), "\u{FFFD}");
        assert_eq!(d.replacements(), 1);
    }
}

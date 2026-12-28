//! Conversions between Rust strings and `TW_STR32`.

use crate::raw::Str32;

/// Reads a `TW_STR32` written by a data source.
///
/// The text ends at the first NUL, or at the end of the array if a source left
/// out the NUL. Apple's `TWAIN.h` describes its strings as Pascal strings (a
/// length byte first), while sources built from twain.h 2.x write C strings, so
/// on macOS a leading length byte that matches the text after it is dropped.
/// Text that is not UTF-8 (for example a Windows code page) is converted
/// lossily.
pub(crate) fn from_str32(raw: &Str32) -> String {
    let text = pascal_text(raw).unwrap_or(raw);
    let end = text
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(text.len());
    let text = text.get(..end).unwrap_or_default();
    String::from_utf8_lossy(text).trim().to_owned()
}

/// The text of a Pascal string, if `raw` is one: a control character that
/// gives the length of the NUL-free text after it.
fn pascal_text(raw: &Str32) -> Option<&[u8]> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let (&length, rest) = raw.split_first()?;
    let length = usize::from(length);
    let text = rest.get(..length)?;
    let is_pascal = (1..0x20).contains(&length)
        && !text.contains(&0)
        && rest.get(length).is_none_or(|&byte| byte == 0);
    is_pascal.then_some(text)
}

/// Writes `text` as a NUL-terminated `TW_STR32`, cut to the 33 bytes that fit
/// without splitting a character.
pub(crate) fn to_str32(text: &str) -> Str32 {
    let mut raw = [0; 34];
    let mut end = text.len().min(raw.len() - 1);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let bytes = text.as_bytes().get(..end).unwrap_or_default();
    if let Some(target) = raw.get_mut(..end) {
        target.copy_from_slice(bytes);
    }
    raw
}

#[cfg(test)]
mod tests {
    use super::*;

    fn str32(bytes: &[u8]) -> Str32 {
        let mut raw = [0; 34];
        raw[..bytes.len()].copy_from_slice(bytes);
        raw
    }

    #[test]
    fn reads_up_to_the_first_nul() {
        assert_eq!(from_str32(&str32(b"ScanJet\0junk")), "ScanJet");
    }

    #[test]
    fn reads_a_full_array_without_a_nul() {
        assert_eq!(from_str32(&[b'a'; 34]), "a".repeat(34));
    }

    #[test]
    fn reads_an_empty_string() {
        assert_eq!(from_str32(&[0; 34]), "");
    }

    #[test]
    fn replaces_invalid_utf8_and_trims() {
        assert_eq!(from_str32(&str32(b" Caf\xe9 \0")), "Caf\u{fffd}");
    }

    #[test]
    fn reads_pascal_strings_on_macos_only() {
        let raw = str32(b"\x05Epson");
        let expected = if cfg!(target_os = "macos") {
            "Epson"
        } else {
            "\u{5}Epson"
        };
        assert_eq!(from_str32(&raw), expected);
    }

    #[test]
    fn a_length_byte_that_does_not_match_is_text() {
        assert_eq!(from_str32(&str32(b"\x03Epson")), "\u{3}Epson");
    }

    #[test]
    fn writes_a_terminated_string() {
        let raw = to_str32("FINN");
        assert_eq!(&raw[..5], b"FINN\0");
        assert_eq!(from_str32(&raw), "FINN");
    }

    #[test]
    fn cuts_long_strings_to_33_bytes() {
        let raw = to_str32(&"x".repeat(40));
        assert_eq!(raw[32], b'x');
        assert_eq!(raw[33], 0);
    }

    #[test]
    fn does_not_split_a_character() {
        // 16 two-byte characters fill 32 bytes; the 17th does not fit in 33.
        let raw = to_str32(&"é".repeat(17));
        assert_eq!(from_str32(&raw), "é".repeat(16));
        assert_eq!(raw[32], 0);
    }
}

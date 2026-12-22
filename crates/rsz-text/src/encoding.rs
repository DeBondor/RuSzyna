// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/utilities.cpp
//! The code page of the data files. Most of them are in Windows-1250, some in UTF-8, and none says which.

use std::borrow::Cow;

/// The characters of the upper half of Windows-1250. The bytes it has nothing for (81, 83, 88, 90, 98) are question marks.
const UPPER_HALF: [char; 128] = [
    '\u{20AC}', '?', '\u{201A}', '?', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '?', '\u{2030}',
    '\u{0160}', '\u{2039}', '\u{015A}', '\u{0164}', '\u{017D}', '\u{0179}', '?', '\u{2018}', '\u{2019}',
    '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}', '?', '\u{2122}', '\u{0161}', '\u{203A}',
    '\u{015B}', '\u{0165}', '\u{017E}', '\u{017A}', '\u{00A0}', '\u{02C7}', '\u{02D8}', '\u{0141}',
    '\u{00A4}', '\u{0104}', '\u{00A6}', '\u{00A7}', '\u{00A8}', '\u{00A9}', '\u{015E}', '\u{00AB}',
    '\u{00AC}', '\u{00AD}', '\u{00AE}', '\u{017B}', '\u{00B0}', '\u{00B1}', '\u{02DB}', '\u{0142}',
    '\u{00B4}', '\u{00B5}', '\u{00B6}', '\u{00B7}', '\u{00B8}', '\u{0105}', '\u{015F}', '\u{00BB}',
    '\u{013D}', '\u{02DD}', '\u{013E}', '\u{017C}', '\u{0154}', '\u{00C1}', '\u{00C2}', '\u{0102}',
    '\u{00C4}', '\u{0139}', '\u{0106}', '\u{00C7}', '\u{010C}', '\u{00C9}', '\u{0118}', '\u{00CB}',
    '\u{011A}', '\u{00CD}', '\u{00CE}', '\u{010E}', '\u{0110}', '\u{0143}', '\u{0147}', '\u{00D3}',
    '\u{00D4}', '\u{0150}', '\u{00D6}', '\u{00D7}', '\u{0158}', '\u{016E}', '\u{00DA}', '\u{0170}',
    '\u{00DC}', '\u{00DD}', '\u{0162}', '\u{00DF}', '\u{0155}', '\u{00E1}', '\u{00E2}', '\u{0103}',
    '\u{00E4}', '\u{013A}', '\u{0107}', '\u{00E7}', '\u{010D}', '\u{00E9}', '\u{0119}', '\u{00EB}',
    '\u{011B}', '\u{00ED}', '\u{00EE}', '\u{010F}', '\u{0111}', '\u{0144}', '\u{0148}', '\u{00F3}',
    '\u{00F4}', '\u{0151}', '\u{00F6}', '\u{00F7}', '\u{0159}', '\u{016F}', '\u{00FA}', '\u{0171}',
    '\u{00FC}', '\u{00FD}', '\u{0163}', '\u{02D9}',
];

/// Text of a data file whose code page is not known: kept if it reads as UTF-8, taken for Windows-1250 otherwise.
///
/// Two capital Polish letters in a row are valid UTF-8 by chance (the bytes D3 A3 of "WÓŁKA"), but of a letter between
/// U+0180 and U+07FF, which the data files do not have; such a text is Windows-1250 too.
pub fn decode(bytes: &[u8]) -> Cow<'_, str> {
    match std::str::from_utf8(bytes) {
        Ok(text) if !text.chars().any(|c| ('\u{180}'..'\u{800}').contains(&c)) => Cow::Borrowed(text),
        _ => decode_1250(bytes),
    }
}

/// Text of a file which says that it is UTF-8 by its byte order mark. What is not UTF-8 in it is Windows-1250 all the same.
pub(crate) fn decode_marked(bytes: &[u8]) -> Cow<'_, str> {
    std::str::from_utf8(bytes).map_or_else(|_| decode_1250(bytes), Cow::Borrowed)
}

/// Text known to be in Windows-1250. The bytes the code page has no character for become question marks.
pub fn decode_1250(bytes: &[u8]) -> Cow<'_, str> {
    if bytes.is_ascii()
        && let Ok(text) = std::str::from_utf8(bytes)
    {
        return Cow::Borrowed(text);
    }
    let decoded = bytes.iter().map(|&byte| match byte.checked_sub(0x80) {
        None => char::from(byte),
        Some(index) => UPPER_HALF[usize::from(index)],
    });
    Cow::Owned(decoded.collect())
}

/// Text as a Windows-1250 file has it. The characters the code page lacks become question marks.
pub fn encode_1250(text: &str) -> Vec<u8> {
    let encoded = text.chars().map(|c| {
        if c.is_ascii() {
            return c as u8;
        }
        let index = UPPER_HALF.iter().position(|&known| known == c);
        index.map_or(b'?', |index| 0x80 + index as u8)
    });
    encoded.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const POLISH: &str = "ĄĆĘŁŃÓŚŹŻąćęłńóśźż";
    const POLISH_1250: &[u8] = b"\xA5\xC6\xCA\xA3\xD1\xD3\x8C\x8F\xAF\xB9\xE6\xEA\xB3\xF1\xF3\x9C\x9F\xBF";

    // the cases of tests/unit/test_win1250.cpp

    #[test]
    fn polish_czech_and_signs_go_both_ways() {
        let czech = "Příliš žluťoučký kůň úpěl ďábelské ódy";
        let czech_1250: &[u8] =
            b"P\xF8\xEDli\x9A \x9Elu\x9Dou\xE8k\xFD k\xF9\xF2 \xFAp\xECl \xEF\xE1belsk\xE9 \xF3dy";
        let signs = "\u{201E}\u{201D}\u{2013}\u{2014}\u{2026}\u{20AC}\u{B0}\u{A7}\u{A0}";
        let signs_1250: &[u8] = b"\x84\x94\x96\x97\x85\x80\xB0\xA7\xA0";
        for (bytes, text) in [(POLISH_1250, POLISH), (czech_1250, czech), (signs_1250, signs)] {
            assert_eq!(decode_1250(bytes), text);
            assert_eq!(encode_1250(text), bytes);
        }
        assert_eq!(decode_1250(b"tor 1, km 0.178"), "tor 1, km 0.178");
        // known to be 1250, valid UTF-8 or not
        assert_eq!(decode_1250(b"\xC5\x82"), "\u{139}\u{201A}");
    }

    #[test]
    fn every_byte_comes_back_or_is_a_question_mark() {
        for byte in 0x20..=0xFF_u8 {
            let expected = if b"\x81\x83\x88\x90\x98".contains(&byte) {
                b'?'
            } else {
                byte
            };
            assert_eq!(
                encode_1250(&decode_1250(&[b'a', byte, b'b'])),
                [b'a', expected, b'b'],
                "{byte:x}"
            );
        }
        assert_eq!(encode_1250("mañana Жuk a🚂b"), b"ma?ana ?uk a?b");
    }

    #[test]
    fn code_page_is_told_by_the_text() {
        assert_eq!(decode(b""), "");
        assert_eq!(decode(POLISH_1250), POLISH);
        assert_eq!(decode(POLISH.as_bytes()), POLISH);
        assert_eq!(decode(b"Bia\xB3a_Podlaska"), "Biała_Podlaska");
        assert_eq!(decode("Biała Podlaska".as_bytes()), "Biała Podlaska");
        assert_eq!(decode(b"n\xE1dra\x9E\xED"), "nádraží");
        assert_eq!(decode(b"5 \x80"), "5 €");
        assert_eq!(decode(b"a\x81b"), "a?b");
        assert_eq!(decode("│ 60 │".as_bytes()), "│ 60 │");
        // valid UTF-8 by chance
        assert_eq!(decode(b"W\xD3\xA3KA"), "WÓŁKA");
        assert_eq!(decode(b"R\xD3\xAFA"), "RÓŻA");
    }

    #[test]
    fn marked_text_may_have_any_letters() {
        assert_eq!(decode_marked("Київ".as_bytes()), "Київ");
        assert_eq!(decode_marked(b"Bia\xB3a"), "Biała");
    }
}

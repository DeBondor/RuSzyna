// SPDX-License-Identifier: MPL-2.0
//! The names of files in an archive: finding out their code page, and refusing the hostile ones.

use rsz_vfs::{PathFault, VfsPath};
use unicode_normalization::{UnicodeNormalization, is_nfc};

use crate::fault::Fault;

/// A name as the archive has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RawName {
    /// Bytes in a code page the archive doesn't tell.
    Bytes(Vec<u8>),
    /// A text, as in a 7z.
    Text(String),
}

/// The upper half of the code page 852, in which the archives packed on a Polish Windows have their names.
const CP852: [char; 128] = [
    '\u{c7}', '\u{fc}', '\u{e9}', '\u{e2}', '\u{e4}', '\u{16f}', '\u{107}', '\u{e7}', '\u{142}', '\u{eb}',
    '\u{150}', '\u{151}', '\u{ee}', '\u{179}', '\u{c4}', '\u{106}', '\u{c9}', '\u{139}', '\u{13a}', '\u{f4}',
    '\u{f6}', '\u{13d}', '\u{13e}', '\u{15a}', '\u{15b}', '\u{d6}', '\u{dc}', '\u{164}', '\u{165}',
    '\u{141}', '\u{d7}', '\u{10d}', '\u{e1}', '\u{ed}', '\u{f3}', '\u{fa}', '\u{104}', '\u{105}', '\u{17d}',
    '\u{17e}', '\u{118}', '\u{119}', '\u{ac}', '\u{17a}', '\u{10c}', '\u{15f}', '\u{ab}', '\u{bb}',
    '\u{2591}', '\u{2592}', '\u{2593}', '\u{2502}', '\u{2524}', '\u{c1}', '\u{c2}', '\u{11a}', '\u{15e}',
    '\u{2563}', '\u{2551}', '\u{2557}', '\u{255d}', '\u{17b}', '\u{17c}', '\u{2510}', '\u{2514}', '\u{2534}',
    '\u{252c}', '\u{251c}', '\u{2500}', '\u{253c}', '\u{102}', '\u{103}', '\u{255a}', '\u{2554}', '\u{2569}',
    '\u{2566}', '\u{2560}', '\u{2550}', '\u{256c}', '\u{a4}', '\u{111}', '\u{110}', '\u{10e}', '\u{cb}',
    '\u{10f}', '\u{147}', '\u{cd}', '\u{ce}', '\u{11b}', '\u{2518}', '\u{250c}', '\u{2588}', '\u{2584}',
    '\u{162}', '\u{16e}', '\u{2580}', '\u{d3}', '\u{df}', '\u{d4}', '\u{143}', '\u{144}', '\u{148}',
    '\u{160}', '\u{161}', '\u{154}', '\u{da}', '\u{155}', '\u{170}', '\u{fd}', '\u{dd}', '\u{163}', '\u{b4}',
    '\u{ad}', '\u{2dd}', '\u{2db}', '\u{2c7}', '\u{2d8}', '\u{a7}', '\u{f7}', '\u{b8}', '\u{b0}', '\u{a8}',
    '\u{2d9}', '\u{171}', '\u{158}', '\u{159}', '\u{25a0}', '\u{a0}',
];

/// Text known to be in the code page 852.
pub(crate) fn decode_852(bytes: &[u8]) -> String {
    let decoded = bytes.iter().map(|&byte| match byte.checked_sub(0x80) {
        None => char::from(byte),
        Some(index) => CP852[usize::from(index)],
    });
    decoded.collect()
}

/// The names of one archive as text. Those which aren't UTF-8 are in 852 or 1250, all of them in the same: whichever gives
/// more Polish words.
pub(crate) fn decode_all(names: Vec<RawName>) -> Vec<String> {
    let foreign = names.iter().filter_map(|name| match name {
        RawName::Bytes(bytes) if std::str::from_utf8(bytes).is_err() => Some(bytes.as_slice()),
        _ => None,
    });
    let page = guess_page(foreign);
    let decode = |name| {
        let text = match name {
            RawName::Text(text) => text,
            RawName::Bytes(bytes) => match String::from_utf8(bytes) {
                Ok(text) => text,
                Err(error) => page(error.as_bytes()),
            },
        };
        if is_nfc(&text) { text } else { text.nfc().collect() }
    };
    names.into_iter().map(decode).collect()
}

/// Text in UTF-8, UTF-16, 1250 or 852, as readmes are.
pub(crate) fn decode_text(bytes: &[u8]) -> String {
    let wide = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.as_chunks().0.iter().map(|&pair| unit(pair)).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.to_owned(),
            // cut in the middle of a letter
            Err(error) if error.error_len().is_none() => String::from_utf8_lossy(bytes).into_owned(),
            Err(_) => guess_page(std::iter::once(bytes))(bytes),
        },
    }
}

/// The code page these are in. When nothing tells, it's 852, as the zip format has it on Windows.
fn guess_page<'a>(names: impl Iterator<Item = &'a [u8]>) -> fn(&[u8]) -> String {
    let decode_1250 = |bytes: &[u8]| rsz_text::decode_1250(bytes).into_owned();
    let (mut oem, mut ansi) = (0i64, 0i64);
    for name in names {
        oem += likeness(&decode_852(name));
        ansi += likeness(&decode_1250(name));
    }
    if ansi > oem { decode_1250 } else { decode_852 }
}

/// How much a text looks like Polish, or at least like words.
fn likeness(text: &str) -> i64 {
    let mut before = ' ';
    let mut sum = 0;
    for c in text.chars() {
        if !c.is_ascii() {
            sum += match c {
                'ą' | 'ć' | 'ę' | 'ł' | 'ń' | 'ó' | 'ś' | 'ź' | 'ż' => 4,
                'Ą' | 'Ć' | 'Ę' | 'Ł' | 'Ń' | 'Ó' | 'Ś' | 'Ź' | 'Ż' => 3,
                c if c.is_alphabetic() => 1,
                '„' | '”' | '–' | '§' | '°' => 0,
                _ => -4,
            };
        }
        // a capital in the middle of a word
        if before.is_lowercase() && c.is_uppercase() && !(before.is_ascii() && c.is_ascii()) {
            sum -= 3;
        }
        before = c;
    }
    sum
}

/// A name taken apart. Slashes of both kinds separate folders, and dots and spaces at the end of a part are dropped, as
/// Windows does. A name which leads out of the archive is a fault which refuses the whole of it, since only a hostile
/// archive has one.
pub(crate) fn clean(name: &str) -> Result<VfsPath, Fault> {
    let path = shown(name);
    let mut letters = name.chars();
    if name.starts_with(['/', '\\'])
        || (letters.next().is_some_and(|c| c.is_ascii_alphabetic()) && letters.next() == Some(':'))
    {
        return Err(Fault::Absolute { path });
    }
    let hides = |c: char| {
        c.is_control()
            || c == ':'
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    if name.contains(hides) {
        return Err(Fault::BadCharacter { path });
    }
    let mut parts = Vec::new();
    for part in name.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        let kept = part.trim_end_matches(['.', ' ']);
        if kept.is_empty() {
            // `..`, and what Windows makes of it, as `.. ` and `...`
            return Err(Fault::LeadsOut { path });
        }
        parts.push(kept);
    }
    VfsPath::parse(&parts.join("/")).map_err(|error| match error.fault {
        PathFault::Absolute | PathFault::Drive => Fault::Absolute { path },
        PathFault::Parent | PathFault::Outside => Fault::LeadsOut { path },
        PathFault::Device(_) => Fault::Device { path },
        PathFault::TooLong => Fault::TooLong { path },
        // * ? " < > |, which some archives have in the place of letters their code page lacked
        PathFault::Character(_) | PathFault::Ending(_) => Fault::UnusableName { path },
    })
}

/// A name as it can be shown: without what could hide it, and not too long.
pub(crate) fn shown(name: &str) -> String {
    let visible = |c: char| {
        if c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
        {
            char::REPLACEMENT_CHARACTER
        } else {
            c
        }
    };
    name.chars().take(200).map(visible).collect()
}

/// Names of folders and ids: small letters without their marks, digits, `-` and `_`. `None` when nothing is left, or when
/// Windows or the game keeps the name for itself.
pub(crate) fn slug(name: &str) -> Option<String> {
    let mut slug = String::new();
    for c in name.nfd().flat_map(char::to_lowercase) {
        match c {
            'ł' => slug.push('l'),
            'a'..='z' | '0'..='9' | '_' => slug.push(c),
            // the marks taken off the letters
            '\u{300}'..='\u{36f}' | '\'' => {}
            _ if slug.ends_with('-') => {}
            _ => slug.push('-'),
        }
    }
    let end = slug.len().min(MAX_SLUG);
    let slug = slug[..end].trim_matches(['-', '_']);
    is_slug(slug).then(|| slug.to_owned())
}

const MAX_SLUG: usize = 64;

/// Whether this can be the id of an add-on.
pub(crate) fn is_slug(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_SLUG
        && name
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_'))
        && !name.starts_with(['-', '_'])
        // the layer of the installation
        && name != "maszyna"
        && VfsPath::parse(name).is_ok()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn encode_852(text: &str) -> Vec<u8> {
        let byte = |c: char| match CP852.iter().position(|&known| known == c) {
            Some(index) => 0x80 + index as u8,
            None => c as u8,
        };
        text.chars().map(byte).collect()
    }

    fn decoded(names: &[Vec<u8>]) -> Vec<String> {
        decode_all(names.iter().cloned().map(RawName::Bytes).collect())
    }

    #[test]
    fn the_code_page_is_found() {
        for names in [
            vec!["Dodatki/Świętochłowice/żółta_tablica.dds", "readme.txt"],
            vec!["CZYTAJ KONIECZNIE - ŹRÓDŁA.txt"],
            vec!["scenery/l053_wągrowiec.scn"],
            vec!["textures/łódź.dds"],
            vec!["Krzyżówka", "Przełęcz", "Gdańsk Główny"],
            vec!["dynamic/pkp/ŁÓDŹ"],
        ] {
            let oem: Vec<_> = names.iter().map(|name| encode_852(name)).collect();
            assert_eq!(decoded(&oem), names);
            let ansi: Vec<_> = names.iter().map(|name| rsz_text::encode_1250(name)).collect();
            assert_eq!(decoded(&ansi), names);
            let utf8: Vec<_> = names.iter().map(|name| name.as_bytes().to_vec()).collect();
            assert_eq!(decoded(&utf8), names);
        }
    }

    #[test]
    fn letters_in_two_pieces_are_put_together() {
        let name = RawName::Text("z\u{307}o\u{301}łw".into());
        assert_eq!(decode_all(vec![name]), ["żółw"]);
    }

    #[test]
    fn readmes_in_any_code_page() {
        let text = "Zażółć gęślą jaźń.\r\nAutor: Łukasz";
        let utf16: Vec<u8> = std::iter::once(0xfeff)
            .chain(text.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        let marked = [b"\xef\xbb\xbf", text.as_bytes()].concat();
        for bytes in [
            encode_852(text),
            rsz_text::encode_1250(text),
            text.into(),
            utf16,
            marked,
        ] {
            assert_eq!(decode_text(&bytes), text);
        }
        // the first bytes of a longer text
        assert_eq!(decode_text(&"aż".as_bytes()[..2]), "a\u{fffd}");
    }

    #[test]
    fn names_out_of_the_archive_are_refused() {
        for name in [
            "../x",
            "a/../../x",
            "a\\..\\x",
            "..",
            "a/.. /x",
            "a/.../x",
            " . /x",
        ] {
            assert!(matches!(clean(name), Err(Fault::LeadsOut { .. })), "{name}");
        }
        for name in [
            "/etc/x",
            "\\x",
            "\\\\server\\share\\x",
            "C:\\x",
            "c:x",
            "\\\\?\\C:\\x",
        ] {
            assert!(matches!(clean(name), Err(Fault::Absolute { .. })), "{name}");
        }
        for name in ["a/nul", "COM1.txt", "aux .txt", "con."] {
            assert!(matches!(clean(name), Err(Fault::Device { .. })), "{name}");
        }
        for name in ["ab:c", "x.txt::$DATA", "a\0b", "gnp.\u{202e}exe.dds", "a\nb"] {
            assert!(matches!(clean(name), Err(Fault::BadCharacter { .. })), "{name}");
        }
        assert!(matches!(clean("a/w?ski.dds"), Err(Fault::UnusableName { .. })));
        assert!(matches!(clean(&"a/".repeat(100)), Err(Fault::TooLong { .. })));
    }

    #[test]
    fn usable_names_are_tidied() {
        for (name, tidy) in [
            (".\\Dynamic\\PKP//x", "Dynamic/PKP/x"),
            ("folder /plik.dds ", "folder/plik.dds"),
            ("setup.exe. .", "setup.exe"),
            ("a/", "a"),
            ("", ""),
        ] {
            assert_eq!(clean(name).unwrap().as_str(), tidy, "{name}");
        }
    }

    #[test]
    fn slugs() {
        for (name, expected) in [
            ("EP07 - Łódź (nowa)", Some("ep07---lodz-nowa")),
            ("ep07_v1", Some("ep07_v1")),
            ("!!!", None),
            ("con", None),
            ("MaSzyna", None),
            ("żółw", Some("zolw")),
        ] {
            let expected = expected.map(|slug: &str| slug.replace("---", "-"));
            assert_eq!(slug(name), expected, "{name}");
        }
        assert_eq!(slug(&"a".repeat(500)).unwrap().len(), MAX_SLUG);
        assert!(!is_slug("a/b") && !is_slug("..") && !is_slug("A") && !is_slug(""));
    }

    proptest! {
        #[test]
        fn a_clean_name_stays_in_its_folder(name in prop_oneof![any::<String>(), "[a-c./\\\\: nul]{0,20}"]) {
            if let Ok(path) = clean(&name) {
                let path = std::path::Path::new(path.as_str());
                prop_assert!(path.components().all(|c| matches!(c, std::path::Component::Normal(_))));
            }
            if let Some(slug) = slug(&name) {
                prop_assert!(is_slug(&slug));
            }
        }

        #[test]
        fn any_bytes_are_some_text(bytes in proptest::collection::vec(any::<u8>(), 0..60)) {
            decode_text(&bytes);
            prop_assert_eq!(decode_all(vec![RawName::Bytes(bytes)]).len(), 1);
        }
    }
}

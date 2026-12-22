// SPDX-License-Identifier: MPL-2.0
//! Whatever the bytes are, the reader comes to their end.

use proptest::prelude::*;
use rsz_text::{
    Breaks, Case, Diagnostics, FromToken, MemoryFiles, Reader, decode, decode_1250, leading_f64, leading_i64,
};

/// Text made of what the reader tells apart, with a few bytes of any kind.
fn text() -> impl Strategy<Value = Vec<u8>> {
    let words: Vec<&'static [u8]> = vec![
        b"include",
        b" ",
        b" ",
        b"\n",
        b"\r\n",
        b";",
        b"end",
        b" end ",
        b"a.inc",
        b"b.inc",
        b"c.inc",
        b"(p1)",
        b"(p",
        b")",
        b"(p99999999999999999999)",
        b"\"",
        b"\\",
        b"//",
        b"/*",
        b"*/",
        b"[",
        b" [ ",
        b" ] ",
        b"1.5",
        b"-1e999",
        b"word",
        b"\xB3",
        b"\xD3\xA3",
        b"\xEF\xBB\xBF",
        b"\0",
    ];
    let piece = prop_oneof![
        8 => proptest::sample::select(words).prop_map(<[u8]>::to_vec),
        1 => proptest::collection::vec(any::<u8>(), 0..6),
    ];
    proptest::collection::vec(piece, 0..40).prop_map(|pieces| pieces.concat())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1500, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn reading_ends(main in text(), a in text(), b in text(), actions in proptest::collection::vec(0..14_u8, 1..30)) {
        let mut files = MemoryFiles::default();
        files.insert("main", &main);
        files.insert("a.inc", &a);
        files.insert("b.inc", &b);
        let diagnostics = Diagnostics::default();
        let mut rng = rsz_core::Rng::named(1, "garbage");
        let mut includes = 0;
        let mut reader = Reader::open(&files, "", "main", &diagnostics).unwrap()
            .with_random(&mut rng)
            .with_random_includes()
            // the files include each other; the limits of the reader are tested elsewhere
            .on_include(|_| {
                includes += 1;
                if includes > 200 { rsz_text::IncludeAction::Skip } else { rsz_text::IncludeAction::Read }
            });
        let mut inserted = 0;
        for action in actions.iter().cycle().take(5000) {
            match action {
                0 => { reader.read::<f64>("x"); }
                1 => { reader.read::<i32>("x"); }
                2 => { reader.read::<bool>("x"); }
                3 => { reader.vec3("x"); }
                4 => { reader.line(); }
                5 => { reader.peek(); }
                6 => reader.put_back(),
                7 => { reader.names(&Breaks::WORDS); }
                8 => { reader.pick_name(&Breaks::COMMAS); }
                9 if inserted < 5 => { inserted += 1; reader.insert_text("", "text", "include a.inc (p1) end \"x"); }
                10 => { reader.expect("end"); }
                11 => if let Some(rest) = reader.rest() { rest.split_at(3); reader.skip_bytes(1); },
                12 => { reader.token_with(&Breaks::new(b""), Case::Kept); }
                _ => { reader.token(); }
            }
            prop_assert!((0.0..=1.0).contains(&reader.progress()));
            reader.location();
            reader.template();
        }
        while let Some(token) = reader.token_cased() {
            prop_assert!(!token.text.is_empty() && token.line > 0);
        }
        prop_assert!(reader.token().is_none());
    }

    /// Words without anything special in them come out as they were put in, on their lines.
    #[test]
    fn plain_words_come_back(words in proptest::collection::vec("[a-zA-Z0-9.,:_łóŻ-]{1,12}[ \n;\t]{1,3}", 0..50)) {
        let text = words.concat();
        prop_assume!(!text.contains("include"));
        let diagnostics = Diagnostics::default();
        let mut reader = Reader::from_text(&rsz_text::NoFiles, "", "t", &text, &diagnostics);
        for (index, line) in text.split('\n').enumerate() {
            for word in line.split([' ', ';', '\t']).filter(|word| !word.is_empty()) {
                let token = reader.token().unwrap();
                prop_assert_eq!(token.text, word.to_ascii_lowercase());
                prop_assert_eq!(token.line as usize, index + 1);
            }
        }
        prop_assert!(reader.token().is_none());
    }

    #[test]
    fn values_never_panic(text in "\\PC{0,20}", bytes in proptest::collection::vec(any::<u8>(), 0..30)) {
        f64::from_token(&text);
        i32::from_token(&text);
        prop_assert!(leading_f64(&text).is_none_or(|(value, rest)| value.is_finite() && text.ends_with(rest)));
        leading_i64(&text);
        decode(&bytes);
        prop_assert_eq!(decode_1250(&bytes).chars().count(), bytes.len());
    }

    #[test]
    fn numbers_are_what_they_say(value in any::<f64>().prop_filter("finite", |v| v.is_finite())) {
        prop_assert_eq!(f64::from_token(&value.to_string()), rsz_text::Parsed::Exact(value));
        prop_assert_eq!(f64::from_token(&format!("{value:e}")), rsz_text::Parsed::Exact(value));
    }
}

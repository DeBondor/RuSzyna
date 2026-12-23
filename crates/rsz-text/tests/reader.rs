// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_parser.cpp,
// tests/unit/test_parser_include_characterisation.cpp

use rsz_text::{
    Breaks, Case, Diagnostics, FileBytes, IncludeAction, MemoryFiles, Message, NoFiles, RandomSource, Reader,
    Severity,
};

/// The tokens left in the reader, joined with `|`.
fn rest(reader: &mut Reader) -> String {
    rest_with(reader, &Breaks::WORDS, Case::Lower)
}

fn rest_with(reader: &mut Reader, breaks: &Breaks, case: Case) -> String {
    let mut tokens = Vec::new();
    while let Some(token) = reader.token_with(breaks, case) {
        tokens.push(token.text.to_owned());
    }
    tokens.join("|")
}

/// The tokens of a text without faults.
fn tokens(text: &str) -> String {
    let diagnostics = Diagnostics::default();
    let result = rest(&mut Reader::from_text(&NoFiles, "", "text", text, &diagnostics));
    assert_eq!(diagnostics.list(), [], "{text}");
    result
}

fn files(list: &[(&str, &str)]) -> MemoryFiles {
    let mut files = MemoryFiles::default();
    for (name, content) in list {
        files.insert(&format!("dir/{name}"), content);
    }
    files
}

/// The tokens of a text which may include the files, and the faults.
fn expanded(list: &[(&str, &str)], text: &str) -> (String, Vec<String>) {
    let (files, diagnostics) = (files(list), Diagnostics::default());
    let result = rest(&mut Reader::from_text(&files, "dir/", "text", text, &diagnostics));
    (result, faults(&diagnostics))
}

fn faults(diagnostics: &Diagnostics) -> Vec<String> {
    diagnostics.list().iter().map(ToString::to_string).collect()
}

struct Always(usize);

impl RandomSource for Always {
    fn below(&mut self, count: usize) -> usize {
        self.0.min(count - 1)
    }
}

#[test]
fn separators_and_case() {
    let text = "Alpha\tBETA;gamma\r\nDelta  ;; epsilon";
    assert_eq!(tokens(text), "alpha|beta|gamma|delta|epsilon");
    let diagnostics = Diagnostics::default();
    let mut reader = Reader::from_text(&NoFiles, "", "text", text, &diagnostics);
    assert_eq!(
        rest_with(&mut reader, &Breaks::WORDS, Case::Kept),
        "Alpha|BETA|gamma|Delta|epsilon"
    );
    assert_eq!(tokens("pos: [1,2] end"), "pos:|[1,2]|end");
    // only the letters of ASCII are changed
    assert_eq!(tokens("ŁÓDŹ"), "ŁÓdŹ");

    let mut reader = Reader::from_text(&NoFiles, "", "text", "a,b c;d", &diagnostics);
    assert_eq!(
        reader.token_with(&Breaks::new(b","), Case::Lower).unwrap().text,
        "a"
    );
    assert_eq!(
        reader.token_with(&Breaks::new(b" "), Case::Lower).unwrap().text,
        "b"
    );
    assert_eq!(rest(&mut reader), "c|d");
}

#[test]
fn comments_and_quotes() {
    assert_eq!(
        tokens("one // rest of the line\ntwo /* a\nblock */ three"),
        "one|two|three"
    );
    assert_eq!(tokens("abc//x\ndef ab/*x*/cd"), "abc|def|ab|cd");
    assert_eq!(tokens("1/2 a*b / *"), "1/2|a*b|/|*");
    assert_eq!(tokens("a // the last line"), "a");
    assert_eq!(tokens("Name \"Two Words\" Tail"), "name|Two Words|tail");
    assert_eq!(tokens("\"http://host/path\" x"), "http://host/path|x");
    assert_eq!(tokens("Pre\"In Side\"Post next"), "preIn Sidepost|next");
    assert_eq!(tokens("\"say \\\"hi\\\" \\\\ done\" x"), "say \"hi\" \\ done|x");
    // empty quotes give no token
    assert_eq!(tokens("x \"\" y"), "x|y");

    let diagnostics = Diagnostics::default();
    let mut reader = Reader::from_text(&NoFiles, "", "t", "a // b /* c */", &diagnostics).keep_comments();
    assert_eq!(rest(&mut reader), "a|//|b|/*|c|*/");
}

#[test]
fn what_is_left_open_is_reported_where_it_opens() {
    assert_eq!(
        expanded(&[], "a\n\"open\nended"),
        (
            "a|open\nended".into(),
            vec!["text:2: error: the quotes opened here are not closed".into()]
        )
    );
    assert_eq!(
        expanded(&[], "a\n\n/* x\n y"),
        (
            "a".into(),
            vec!["text:3: warning: the comment opened here is not closed".into()]
        )
    );
}

#[test]
fn tokens_know_their_file_and_line() {
    let (files, diagnostics) = (files(&[("part.inc", "\n\nx\n y")]), Diagnostics::default());
    let text = "one\ntwo\n\n\nthree // note\nfour \"a\nb\" /* x\ny */ five include part.inc end six";
    let mut reader = Reader::from_text(&files, "dir/", "text", text, &diagnostics);
    let mut places = Vec::new();
    while let Some(token) = reader.token() {
        places.push(format!("{} {}", token.location(), token.text.replace('\n', " ")));
    }
    let expected = [
        "text:1 one",
        "text:2 two",
        "text:5 three",
        "text:6 four",
        "text:6 a b",
        "text:8 five",
        "dir/part.inc:3 x",
        "dir/part.inc:4 y",
        "text:8 six",
    ];
    assert_eq!(places, expected);
    assert_eq!(reader.location().to_string(), "text:8");
}

#[test]
fn code_pages() {
    let mut files = MemoryFiles::default();
    files.insert("1250.txt", b"Bia\xB3a \"Bia\xB3a P\"X\xB3 W\xD3\xA3KA");
    files.insert("utf8.txt", "Biała \"Biała P\"Xł WÓŁKA");
    files.insert("marked.txt", "\u{FEFF}Київ");
    files.insert("mark.txt", "\u{FEFF}\nfirst \u{FEFF}b");
    let diagnostics = Diagnostics::default();
    for (name, expected) in [
        ("1250.txt", "biała|Biała Pxł|wÓŁka"),
        ("utf8.txt", "biała|Biała Pxł|wÓŁka"),
        ("marked.txt", "Київ"),
        ("mark.txt", "first|\u{FEFF}b"),
    ] {
        let mut reader = Reader::open(&files, "", name, &diagnostics).unwrap();
        assert_eq!(rest(&mut reader), expected, "{name}");
    }
}

#[test]
fn values_and_faults_of_values() {
    let diagnostics = Diagnostics::default();
    let text = "1 2.5 -3 Word yes 3.9\n1,5 word\n maybe";
    let mut reader = Reader::from_text(&NoFiles, "", "t", text, &diagnostics);
    assert_eq!(reader.read("a"), Some(1));
    assert_eq!(reader.read("b"), Some(2.5));
    assert_eq!(reader.read("c"), Some(-3.0_f32));
    assert_eq!(reader.text("d").as_deref(), Some("Word"));
    assert_eq!(reader.read("e"), Some(true));
    assert!(diagnostics.is_empty());
    assert_eq!(reader.read("the count"), Some(3));
    assert_eq!(reader.read("the width"), Some(1.0));
    assert_eq!(reader.read::<f64>("the height"), None);
    assert_eq!(reader.read("the lamp"), Some(false));
    assert_eq!(reader.read::<i32>("the age"), None);
    assert_eq!(reader.text("the name"), None);
    assert_eq!(
        faults(&diagnostics),
        [
            "t:1: warning: expected a whole number for the count, only a part of \"3.9\" is one",
            "t:2: warning: expected a number for the width, only a part of \"1,5\" is one",
            "t:2: warning: expected a number for the height, found \"word\"",
            "t:3: warning: expected yes or no for the lamp, only a part of \"maybe\" is one",
            "t:3: error: expected a whole number for the age, but the text ends here",
            "t:3: error: expected text for the name, but the text ends here",
        ]
    );
}

#[test]
fn vectors() {
    let diagnostics = Diagnostics::default();
    let mut reader = Reader::from_text(
        &NoFiles,
        "",
        "t",
        "[ 1, 2.5 ; -3 ] next 1 x 3 after",
        &diagnostics,
    );
    assert_eq!(reader.vec3("p").map(|v| v.to_array()), Some([1.0, 2.5, -3.0]));
    // the closing bracket is left for the next read
    assert!(reader.expect("]") && reader.expect("next"));
    assert_eq!(reader.vec3("p"), None);
    assert_eq!(rest(&mut reader), "after");
    assert_eq!(
        faults(&diagnostics),
        ["t:1: warning: expected a number for p, found \"x\""]
    );
}

#[test]
fn expecting_and_skipping() {
    let diagnostics = Diagnostics::default();
    let mut reader = Reader::from_text(&NoFiles, "", "t", "alpha Beta gamma x\n y END z\nq", &diagnostics);
    assert!(reader.expect("alpha") && reader.expect("beta"));
    assert!(!reader.expect("delta"));
    assert!(reader.skip_until("end"));
    assert_eq!(reader.token().unwrap().text, "z");
    assert!(!reader.skip_until("end"));
    assert!(!reader.expect("x"));
    assert_eq!(
        faults(&diagnostics),
        [
            "t:1: error: expected \"delta\", found \"gamma\"",
            "t:2: error: the text ends before the \"end\" which belongs here",
            "t:3: error: expected \"x\", but the text ends here",
        ]
    );
}

#[test]
fn looking_ahead() {
    let (files, diagnostics) = (files(&[("p.inc", "In")]), Diagnostics::default());
    let text = "a Beta \"Q R\" include p.inc end z";
    let mut reader = Reader::from_text(&files, "dir/", "t", text, &diagnostics);
    assert_eq!(reader.peek().unwrap().text, "a");
    assert_eq!(reader.peek().unwrap().text, "a");
    assert_eq!(reader.token().unwrap().text, "a");
    // as written, then in lower case, with the text put in after it
    assert_eq!(reader.token_cased().unwrap().text, "Beta");
    reader.put_back();
    reader.insert_text("dir/", "inserted", "m include p.inc end");
    let token = reader.token().unwrap();
    assert_eq!((token.text, &**token.file), ("beta", "t"));
    let token = reader.token().unwrap();
    assert_eq!((token.text, &**token.file), ("m", "inserted"));
    assert_eq!(reader.token().unwrap().text, "in");
    // quoted text keeps its case
    assert_eq!(reader.token_cased().unwrap().text, "Q R");
    reader.put_back();
    assert_eq!(reader.token().unwrap().text, "Q R");
    assert_eq!(rest(&mut reader), "in|z");
    assert!(reader.peek().is_none());
    reader.insert_text("", "more", "x");
    assert_eq!(rest(&mut reader), "x");
    assert!(diagnostics.is_empty());
}

#[test]
fn texts_put_in_front_come_last_first() {
    let diagnostics = Diagnostics::default();
    let mut reader = Reader::from_text(&NoFiles, "", "t", "m1 m2", &diagnostics);
    reader.insert_text("", "1", "a b");
    reader.insert_text("", "2", "x y");
    assert_eq!(rest(&mut reader), "x|y|a|b|m1|m2");
}

#[test]
fn progress() {
    let diagnostics = Diagnostics::default();
    let mut reader = Reader::from_text(&NoFiles, "", "t", "aaaa bbbb ", &diagnostics);
    assert_eq!(reader.progress(), 0.0);
    reader.token();
    assert_eq!(reader.progress(), 0.5);
    reader.insert_text("", "i", "cc dd eeee");
    reader.token();
    assert!((reader.progress() - 0.65).abs() < 1e-9);
    assert_eq!(
        Reader::from_text(&NoFiles, "", "t", "", &diagnostics).progress(),
        1.0
    );
}

#[test]
fn parameters() {
    let text = "(p1) x(p2)y (p3) (P1) (p0) (p1)-(p2) (part) (p1";
    let parameters = vec!["First".to_owned(), "Second".to_owned()];
    let diagnostics = Diagnostics::default();
    let reader = || Reader::from_text(&NoFiles, "", "t", text, &diagnostics);
    assert_eq!(
        rest(&mut reader().with_parameters(parameters.clone())),
        "first|xsecondy|none|first|none|first-second|none|(p1"
    );
    // with the case kept, a capital P isn't a parameter
    assert_eq!(
        rest_with(
            &mut reader().with_parameters(parameters),
            &Breaks::WORDS,
            Case::Kept
        ),
        "First|xSecondy|none|(P1)|none|First-Second|none|(p1"
    );
    // without parameters nothing is replaced
    assert_eq!(tokens("(p1) (p3)"), "(p1)|(p3)");
}

#[test]
fn includes() {
    let list = [
        ("part.inc", "Body (p1) (p2) (p3)\n"),
        ("outer.inc", "o1 include sub/inner.inc (p1) end o2"),
        ("sub/inner.inc", "i1 (p1)"),
        ("sub/a.inc", "a include b.inc end"),
        ("sub/b.inc", "beside"),
        ("b.inc", "root"),
        ("bare.inc", "include sub/inner.inc end"),
        ("name.inc", "include (p1).inc end (p2)ude part.inc 1 end"),
        ("empty.inc", ""),
    ];
    for (text, expected) in [
        (
            "start include PART.inc One Two end finish",
            "start|body|one|two|none|finish",
        ),
        // a file included without parameters keeps its placeholders
        ("include part.inc end", "body|(p1)|(p2)|(p3)"),
        // unless the file it is included from has some
        ("include bare.inc X end", "i1|x"),
        ("m1 include outer.inc X end m2", "m1|o1|i1|x|o2|m2"),
        // named from the folder of the first file, not from its own
        ("include sub/a.inc end", "a|root"),
        ("include sub\\inner.inc Y end", "i1|y"),
        // the directive itself may come from a parameter
        ("include name.inc b incl end z", "root|body|1|none|none|z"),
        ("INCLUDE b.inc end", "root"),
        ("a include empty.inc 1 2 end b", "a|b"),
    ] {
        assert_eq!(expanded(&list, text), (expected.to_owned(), vec![]), "{text}");
    }
    let (files, diagnostics) = (files(&list), Diagnostics::default());
    let mut reader = Reader::from_text(
        &files,
        "dir/",
        "t",
        "Include b.inc end include part.inc O end",
        &diagnostics,
    );
    // another spelling is a token like any other when the case is kept
    assert_eq!(
        rest_with(&mut reader, &Breaks::WORDS, Case::Kept),
        "Include|b.inc|end|Body|O|none|none"
    );
    let mut reader =
        Reader::from_text(&files, "dir/", "t", "include b.inc end", &diagnostics).keep_includes();
    assert_eq!(rest(&mut reader), "include|b.inc|end");
}

#[test]
fn faults_of_includes() {
    let list = [
        ("a.inc", "x\ninclude gone.inc end"),
        ("open.inc", "q"),
        ("self.inc", "s include self.inc end"),
    ];
    assert_eq!(
        expanded(&list, "1\ninclude a.inc end 2"),
        (
            "1|x|2".into(),
            vec!["dir/a.inc:2: error: cannot include \"gone.inc\": there is no such file (included from text:2)".into()]
        )
    );
    assert_eq!(
        expanded(&list, "include open.inc 1 2"),
        (
            "q".into(),
            vec!["text:1: warning: the include has no \"end\"".into()]
        )
    );
    assert_eq!(expanded(&list, "a include").1.len(), 2);
    let (read, faults) = expanded(&list, "include self.inc end b");
    assert_eq!(read, "s|s|s|s|s|s|s|s|b");
    assert_eq!(faults.len(), 1);
    assert!(faults[0].contains("includes itself"), "{faults:?}");
}

#[test]
fn hostile_includes_come_to_an_end() {
    let directives = "include ".repeat(100_000);
    assert!(!expanded(&[], &directives).1.is_empty());
    let names: Vec<String> = (0..200).map(|i| format!("{i}.inc")).collect();
    let texts: Vec<String> = (0..200)
        .map(|i| format!("{i} include {}.inc end", i + 1))
        .collect();
    let chain: Vec<(&str, &str)> = names
        .iter()
        .zip(&texts)
        .map(|(n, t)| (n.as_str(), t.as_str()))
        .collect();
    let (read, faults) = expanded(&chain, "include 0.inc end z");
    assert_eq!(read.split('|').count(), 65);
    assert!(faults[0].contains("deep"), "{faults:?}");
    // a parameter which doubles at every level
    let doubling = [
        ("a.inc", "include b.inc (p1)(p1)(p1)(p1)(p1)(p1)(p1)(p1) end"),
        ("b.inc", "include a.inc (p1)(p1)(p1)(p1)(p1)(p1)(p1)(p1) end"),
    ];
    let (read, faults) = expanded(&doubling, "include a.inc xxxxxxxx end z");
    assert_eq!(read, "z");
    assert!(
        faults.iter().any(|fault| fault.contains("too many parameters")),
        "{faults:?}"
    );
}

#[test]
fn long_runs_of_includes_which_give_nothing() {
    let run: String = (0..100_000)
        .map(|i| format!("include missing.inc {i} end\n"))
        .collect();
    let (read, faults) = expanded(&[("empty.inc", "")], &format!("a {run} include empty.inc end b"));
    assert_eq!((read.as_str(), faults.len()), ("a|b", Diagnostics::LIMIT));
    let inner = format!("x {run}");
    assert_eq!(
        expanded(&[("inner.inc", &inner)], "a include inner.inc end b").0,
        "a|x|b"
    );
}

#[test]
fn line_by_line() {
    let list = [
        ("macro.txt", "first (p1)\nsecond (p2)\n"),
        ("main.txt", "Head\ninclude macro.txt 5 6 end\ntail\n"),
        ("yb.fiz.inc", "Mass=(p1)\r\nVmax=(p2)\r\nLength=20\r\n"),
        // the shape of the .fiz files of the wagons
        ("ended.fiz", "include\r\nyb.fiz.inc\r\n160\r\n80\r\nend"),
        ("quoted.txt", "one\ninclude \"macro.txt\" A \"B C\" end // x\ntwo"),
    ];
    let (files, diagnostics) = (files(&list), Diagnostics::default());
    for (name, expected) in [
        ("main.txt", "Head|first 5|second 6|tail"),
        ("ended.fiz", "Mass=160|Vmax=80|Length=20"),
    ] {
        let mut reader = Reader::open(&files, "dir/", name, &diagnostics).unwrap();
        assert_eq!(rest_with(&mut reader, &Breaks::LINES, Case::Kept), expected);
    }
    // the quotes of the line are gone before the directive in it is read, as in the original
    let mut reader = Reader::open(&files, "dir/", "quoted.txt", &diagnostics).unwrap();
    assert_eq!(
        rest_with(&mut reader, &Breaks::LINES, Case::Kept),
        "one|first A|second B|two"
    );
    let mut plain = Reader::open(&files, "dir/", "main.txt", &diagnostics)
        .unwrap()
        .keep_includes();
    assert_eq!(
        rest_with(&mut plain, &Breaks::LINES, Case::Kept),
        "Head|include macro.txt 5 6 end|tail"
    );
    assert!(diagnostics.is_empty());
    // any line which starts with these letters is taken for the directive
    let mut word = Reader::from_text(&files, "dir/", "t", "one\nincluded in price\ntwo", &diagnostics);
    assert_eq!(word.line().unwrap().text, "one");
    assert_eq!(word.line().unwrap().text, "two");
    assert_eq!(
        faults(&diagnostics),
        [
            "t:2: warning: the include has no \"end\"",
            "t:2: error: cannot include \"d\": there is no such file"
        ]
    );
}

#[test]
fn read_by_lines_the_end_of_an_include_may_stand_on_the_next_line() {
    let list = [("a.inc", "first (p1)\nsecond")];
    let read = |text: &str| {
        let (files, diagnostics) = (files(&list), Diagnostics::default());
        let mut reader = Reader::from_text(&files, "dir/", "t", text, &diagnostics);
        let lines = rest_with(&mut reader, &Breaks::LINES, Case::Kept);
        (lines, faults(&diagnostics))
    };
    // the end stays for the one who reads the lines, as in the original
    for end in ["\nend", "\r\n\r\n  end \r\ntail", "\nend// x\ntail"] {
        let (lines, faults) = read(&format!("include a.inc 5{end}"));
        assert!(
            lines.replace([' ', '|'], "").starts_with("first5secondend"),
            "{lines}"
        );
        assert!(faults.is_empty(), "{end:?}: {faults:?}");
    }
    for no_end in ["", "\nendL", "\nend of it", "\ntail\nend"] {
        let (_, faults) = read(&format!("include a.inc 5{no_end}"));
        assert_eq!(faults, ["t:1: warning: the include has no \"end\""], "{no_end:?}");
    }
}

#[test]
fn messages_tell_what_they_were_made_of() {
    let diagnostics = Diagnostics::default();
    let mut files = MemoryFiles::default();
    files.insert("a.inc", "{ x");
    let mut reader = Reader::from_text(&files, "", "t", "include a.inc end b", &diagnostics);
    reader.token();
    let start = reader.place();
    assert_eq!(reader.read::<f64>("the height"), None);
    reader.token();
    let open = Message::new("test.open", "the {what} is open").with("what", "block");
    reader.tell_at(&start, Severity::Error, open);
    reader.report_at(&start, Severity::Info, "just so");
    assert_eq!(
        faults(&diagnostics),
        [
            "a.inc:1: warning: expected a number for the height, found \"x\" (included from t:1)",
            "a.inc:1: error: the block is open (included from t:1)",
            "a.inc:1: info: just so (included from t:1)",
        ]
    );
    let phrases: Vec<_> = diagnostics.list().into_iter().map(|fault| fault.phrase).collect();
    let phrase = phrases[0].as_ref().unwrap();
    assert_eq!(phrase.key, "text.not-a-value");
    assert_eq!(
        ["expected", "what", "found"].map(|name| phrase.arg(name).unwrap()),
        ["a number", "the height", "x"]
    );
    assert_eq!(phrases[1].as_ref().unwrap().key, "test.open");
    assert_eq!(phrases[2], None);
}

#[test]
fn sets_of_names() {
    let diagnostics = Diagnostics::default();
    let names = |text: &str, breaks: &Breaks| {
        let mut reader = Reader::from_text(&NoFiles, "", "t", text, &diagnostics);
        (reader.names(breaks).join("|"), rest(&mut reader))
    };
    let set = |text| names(text, &Breaks::WORDS);
    assert_eq!(set("Dir\\File.T3D next"), ("dir/file.t3d".into(), "next".into()));
    assert_eq!(set("[ a B\\c d ] next"), ("a|b/c|d".into(), "next".into()));
    // the brackets have to stand apart from the names
    assert_eq!(set("[a b] next"), ("[a".into(), "b]|next".into()));
    assert_eq!(set(""), (String::new(), String::new()));
    assert_eq!(set("[ [ x ] [ ] y ] next"), ("x|y".into(), "next".into()));
    assert_eq!(names("[,a,b,]", &Breaks::COMMAS).0, "a|b");
    assert!(diagnostics.is_empty());
    assert_eq!(set("[ a b").0, "a|b");
    assert_eq!(faults(&diagnostics), ["t:1: error: the set has no closing \"]\""]);
}

#[test]
fn random_choices_are_the_callers() {
    let diagnostics = Diagnostics::default();
    let pick = |text: &str, index| {
        let mut always = Always(index);
        let mut reader = Reader::from_text(&NoFiles, "", "t", text, &diagnostics).with_random(&mut always);
        (reader.pick_name(&Breaks::WORDS), rest(&mut reader))
    };
    for (index, expected) in ["a", "b", "c"].into_iter().enumerate() {
        assert_eq!(
            pick("[ a b c ] next", index),
            (Some(expected.into()), "next".into())
        );
    }
    assert_eq!(pick("Only next", 5).0.as_deref(), Some("only"));
    assert_eq!(pick("[ [ x y ] ] next", 1), (Some("y".into()), "next".into()));
    assert_eq!(pick("[ ] next", 0), (None, "next".into()));

    let run = |seed| {
        let mut rng = rsz_core::Rng::named(seed, "text");
        let mut reader = Reader::from_text(&NoFiles, "", "t", "", &diagnostics).with_random(&mut rng);
        let mut picked = String::new();
        for _ in 0..50 {
            reader.insert_text("", "set", "[ a b c d ]");
            picked += &reader.pick_name(&Breaks::WORDS).unwrap();
        }
        picked
    };
    assert_eq!(run(7), run(7));
    assert_ne!(run(7), run(8));
    assert!("abcd".chars().all(|name| run(7).contains(name)));
}

#[test]
fn random_includes() {
    let list = [("one.inc", "first"), ("two.inc", "second")];
    let (files, diagnostics) = (files(&list), Diagnostics::default());
    for (text, index, expected) in [
        ("include [ one.inc two.inc ] end tail", 0, "first|tail"),
        ("include [ one.inc two.inc ] end tail", 1, "second|tail"),
        ("include one.inc end tail", 1, "first|tail"),
    ] {
        let mut always = Always(index);
        let reader = Reader::from_text(&files, "dir/", "t", text, &diagnostics).with_random_includes();
        assert_eq!(rest(&mut reader.with_random(&mut always)), expected);
    }
    assert!(diagnostics.is_empty());
    // a reader not told to takes the bracket for the name of the file
    assert_eq!(expanded(&list, "include [ one.inc ] end tail").0, "tail");
}

#[test]
fn hook_decides_about_includes() {
    let list = [
        ("tr/wire.inc", "wire"),
        ("map_ter.scm", "terrain include tr/wire.inc end"),
        ("tree.inc", "quads (p1)"),
        ("part.scm", "include tree.inc Inner Two end"),
    ];
    let text =
        "a include tr/wire.inc 1 end include map_ter.scm end include tree.inc One end include part.scm end b";
    let (files, diagnostics) = (files(&list), Diagnostics::default());
    let mut asked = Vec::new();
    let reader = Reader::from_text(&files, "dir/", "t", text, &diagnostics);
    let mut reader = reader.on_include(|include| {
        asked.push(format!(
            "{} {:?} {} {}",
            include.at,
            include.parameters,
            include.path,
            include.is_terrain()
        ));
        if include.is_traction() {
            IncludeAction::Skip
        } else if include.name == "tree.inc" {
            IncludeAction::Replace(FileBytes::new("model (p1)"))
        } else {
            IncludeAction::Read
        }
    });
    assert_eq!(rest(&mut reader), "a|terrain|model|one|model|inner|b");
    drop(reader);
    let expected = [
        "t:1 [\"1\"] dir/tr/wire.inc false",
        "t:1 [] dir/map_ter.scm true",
        "dir/map_ter.scm:1 [] dir/tr/wire.inc false",
        "t:1 [\"One\"] dir/tree.inc false",
        "t:1 [] dir/part.scm false",
        "dir/part.scm:1 [\"Inner\", \"Two\"] dir/tree.inc false",
    ];
    assert_eq!(asked, expected);
}

#[test]
fn templates_and_depth() {
    let list = [
        ("lamp.inc", "l include bulb.inc end m"),
        ("bulb.inc", "b"),
        ("part.scm", "p include bulb.inc end"),
    ];
    let text = "a include lamp.inc end c include lamp.inc end include part.scm end";
    let (files, diagnostics) = (files(&list), Diagnostics::default());
    let mut reader = Reader::from_text(&files, "dir/", "t", text, &diagnostics);
    let mut found = Vec::new();
    while let Some(text) = reader.token().map(|token| token.text.to_owned()) {
        let template = reader.template().map_or(0, |template| template.number);
        found.push(format!("{text}{template}{}", reader.depth()));
    }
    assert_eq!(
        found,
        [
            "a00", "l11", "b12", "m11", "c00", "l21", "b22", "m21", "p01", "b32"
        ]
    );
}

#[test]
fn rest_of_the_text() {
    let (files, diagnostics) = (files(&[("p.inc", "q (p1)")]), Diagnostics::default());
    let text = "one two\nthree four\n include p.inc 1 end z";
    let mut reader = Reader::from_text(&files, "dir/", "t", text, &diagnostics);
    reader.token();
    let part = reader.rest().unwrap();
    assert!(part.bytes.as_slice().starts_with(b"two\nthree") && part.line == 1);
    let (first, second) = part.split_at(10);
    assert_eq!(
        rest(&mut Reader::from_rest(&files, "dir/", first, &diagnostics)),
        "two|three"
    );
    assert_eq!(
        Reader::from_rest(&files, "dir/", second, &diagnostics)
            .token()
            .unwrap()
            .line,
        2
    );

    reader.skip_bytes(4);
    let token = reader.token().unwrap();
    assert_eq!((token.text, token.line), ("three", 2));
    reader.peek();
    assert!(reader.rest().is_none());
    reader.token();
    assert_eq!(reader.token().unwrap().text, "q");
    // there are parameters to put in
    assert!(reader.rest().is_none());
    assert_eq!(rest(&mut reader), "1|z");
    assert!(reader.rest().is_none());
    reader.skip_bytes(usize::MAX);
    assert!(reader.token().is_none());
}

#[test]
fn missing_file_is_the_callers_fault_to_report() {
    let diagnostics = Diagnostics::default();
    assert!(Reader::open(&NoFiles, "dir/", "nothing.txt", &diagnostics).is_err());
    let files = files(&[("a.txt", "x 1")]);
    let mut reader = Reader::open(&files, "dir/", "a.txt", &diagnostics).unwrap();
    reader.token();
    reader.report(Severity::Info, "hello");
    assert_eq!(faults(&diagnostics), ["dir/a.txt:1: info: hello"]);
}

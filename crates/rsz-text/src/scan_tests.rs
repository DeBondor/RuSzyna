// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_parser_tokens_characterisation.cpp

use super::*;

const NONE: Breaks = Breaks::new(b"");

/// Shows the tokens the way the test of the original does: the token, its place, the line the reading got to, and the state
/// of the stream the original imitates (`e` for the end, `f` for a failure).
fn trace(text: &str, case: Case, breaks: &Breaks, comments: bool) -> String {
    let data = text.as_bytes();
    let mut cursor = Cursor::new(0, 1);
    let mut buffer = Vec::new();
    let mut result = String::new();
    let (mut ended, mut failed) = (false, false);
    let mut first = true;
    loop {
        failed |= ended;
        let before = cursor;
        let scan = cursor.scan(data, breaks, case, comments, &mut buffer);
        let token = match scan.piece {
            Piece::Nothing => &[],
            Piece::Source { start, end } => &data[start..end],
            Piece::Buffer => buffer.as_slice(),
        };
        let open = matches!(scan.end, End::OpenComment { .. } | End::OpenQuote { .. });
        ended |= open || scan.end == End::Data;
        // the original looks for more after an empty first token, for the sake of the byte order mark
        failed |= open || (first && token.is_empty());
        if token.is_empty() && cursor.pos > before.pos {
            // and looks twice when something other than a comment was the last to be passed over
            let shorter = &data[..data.len() - 1];
            let end = { before }
                .scan(shorter, breaks, case, comments, &mut Vec::new())
                .end;
            failed |= !matches!(end, End::OpenComment { .. });
        }
        first = false;
        let end = cursor.pos - usize::from(scan.end == End::Break);
        let shown = std::str::from_utf8(token).unwrap().replace('\n', "<n>");
        result += &format!(
            "[{shown}]{}-{end}:{}{}{} ",
            cursor.begin,
            cursor.line,
            if ended { "e" } else { "" },
            if failed { "f" } else { "" }
        );
        if token.is_empty() {
            return result;
        }
    }
}

fn words(text: &str) -> String {
    trace(text, Case::Lower, &Breaks::WORDS, true)
}

fn cased(text: &str) -> String {
    trace(text, Case::Kept, &Breaks::WORDS, true)
}

#[test]
fn plain_characters_and_separators() {
    assert_eq!(words("Ab  cD"), "[ab]0-2:1 [cd]4-6:1e []4-6:1ef ");
    assert_eq!(cased("Ab  cD"), "[Ab]0-2:1 [cD]4-6:1e []4-6:1ef ");
    assert_eq!(
        words(" ;\r\n\n\tab;\n\ncd\n"),
        "[ab]6-8:3 [cd]11-13:6 []11-14:6e "
    );
    assert_eq!(words(""), "[]0-0:1ef ");
    assert_eq!(words(" \n ; \n"), "[]0-6:3ef ");
    assert_eq!(words("a"), "[a]0-1:1e []0-1:1ef ");
}

#[test]
fn line_end_which_is_no_separator() {
    let lower = |text, breaks: &Breaks| trace(text, Case::Lower, breaks, true);
    assert_eq!(
        lower("Ab\ncd ef\n", &Breaks::new(b" ")),
        "[ab<n>cd]0-5:2 [ef<n>]6-9:3e []6-9:3ef "
    );
    assert_eq!(
        lower("a,b\nc", &Breaks::new(b",")),
        "[a]0-1:1 [b<n>c]2-5:2e []2-5:2ef "
    );
    assert_eq!(
        trace("One two\nThree // four\n", Case::Kept, &NONE, true),
        "[One two<n>Three ]0-22:3 []0-22:3e "
    );
}

#[test]
fn quotes() {
    let glued = "Ab\"C\nd\"Ef gh";
    assert_eq!(words("\"A b\" c"), "[A b]0-5:1 [c]6-7:1e []6-7:1ef ");
    assert_eq!(words(glued), "[abC<n>def]0-9:2 [gh]10-12:2e []10-12:2ef ");
    assert_eq!(cased(glued), "[AbC<n>dEf]0-9:2 [gh]10-12:2e []10-12:2ef ");
    assert_eq!(words("\"\" a"), "[a]3-4:1e []3-4:1ef ");
    assert_eq!(words("a \"b c"), "[a]0-1:1 [b c]2-6:1ef []2-6:1ef ");
}

#[test]
fn comments() {
    assert_eq!(words("a // b\nc"), "[a]0-1:1 [c]7-8:2e []7-8:2ef ");
    assert_eq!(words("ab//c\nd"), "[ab]0-6:2 [d]6-7:2e []6-7:2ef ");
    assert_eq!(
        words("a/* b\n c */d /**/ e"),
        "[a]0-11:2 [d]11-12:2 [e]18-19:2e []18-19:2ef "
    );
    assert_eq!(
        words("a / b * c"),
        "[a]0-1:1 [/]2-3:1 [b]4-5:1 [*]6-7:1 [c]8-9:1e []8-9:1ef "
    );
    assert_eq!(words("//x\n//y\n"), "[]4-8:3ef ");
    assert_eq!(words("a //"), "[a]0-1:1 []2-4:1ef ");
    assert_eq!(words("a /* b"), "[a]0-1:1 []2-6:1ef ");
    assert_eq!(
        trace("a//b\nc/*d*/", Case::Lower, &Breaks::WORDS, false),
        "[a//b]0-4:2 [c/*d*/]5-11:2e []5-11:2ef "
    );
}

#[test]
fn comment_mark_half_in_quotes() {
    assert_eq!(words("\"x/\"/ y\nz"), "[x]0-8:2 [z]8-9:2e []8-9:2ef ");
}

/// 4000 texts made of everything the reading tells apart; the sum over what comes out of them is the one the C++ gives.
#[test]
fn random_texts_read_as_by_the_original() {
    const PIECES: [&str; 16] = [
        "a", "Bc", "DeF1.5", " ", "  ", "\n", "\r\n", "\t;", "\"", "\"x Y\"", "//", "/*", "*/", "/", "*", ",",
    ];
    let separators = [
        Breaks::WORDS,
        Breaks::new(b" "),
        Breaks::new(b"\n"),
        Breaks::new(b",\n"),
        NONE,
    ];
    let mut state = 1_u32;
    let mut next = |limit: usize| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 16) as usize % limit
    };
    let mut hash = 0xCBF2_9CE4_8422_2325_u64;
    for _ in 0..4000 {
        let count = next(24);
        let text: String = (0..count).map(|_| PIECES[next(PIECES.len())]).collect();
        let breaks = &separators[next(separators.len())];
        let case = if next(2) == 0 { Case::Lower } else { Case::Kept };
        let comments = next(4) != 0;
        for byte in trace(&text, case, breaks, comments).bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3);
        }
    }
    assert_eq!(hash, 18_065_095_995_226_037_091);
}

#[test]
fn begin_line_is_the_line_of_the_token() {
    let data = b"a\n\n// c\n\"b\nb\" c";
    let mut cursor = Cursor::new(0, 1);
    let mut lines = Vec::new();
    for _ in 0..3 {
        cursor.scan(data, &Breaks::WORDS, Case::Lower, true, &mut Vec::new());
        lines.push(cursor.begin_line);
    }
    assert_eq!(lines, [1, 4, 5]);
}

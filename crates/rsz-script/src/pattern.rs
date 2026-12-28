// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/scriptscreenrules.cpp
//! How long a pattern function of Lua may take at worst.
//!
//! `string.find`, `match`, `gmatch` and `gsub` run in C, where the instruction limit doesn't reach, and backtrack:
//! `("a"):rep(1e6):find(".-b")` would take hours. A call is refused when the steps it may take at worst are over
//! [`MAX_COST`].

/// The most steps a pattern function may take: about a tenth of a second at worst.
pub const MAX_COST: f64 = 1e8;
/// The most items of a pattern. The matcher of Lua 5.1 calls itself for each and has no limit of its own, so that a longer
/// one could use up the stack of the thread.
pub const MAX_ITEMS: usize = 500;

/// The openings held while their closing characters are looked for; a subject nested deeper counts as never closed.
const MAX_BALANCE_DEPTH: usize = 65536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// A character, `.`, a `%class` or a `[set]`, with its quantifier if any.
    Single,
    /// `(` or `)`: a capture costs nothing.
    Paren,
    /// `%bxy` or a back reference `%1`-`%9`: goes along the subject.
    Scan,
    /// `%f[set]`: a test of one position.
    Frontier,
    /// A `$` which ends the pattern.
    EndAnchor,
}

#[derive(Clone, Copy, Debug)]
struct Item {
    kind: Kind,
    /// Where it is in the pattern; of a single, without its quantifier.
    begin: usize,
    end: usize,
    quantifier: Option<u8>,
}

/// When the rest of a pattern matches, once the matcher gets to it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rest {
    /// From any position: whatever comes before it is tried once.
    Always,
    /// At least at the end of the subject.
    AtEnd,
    Maybe,
}

/// The end of the set which starts at `start` (`[`), past its `]`. As Lua's: a `]` right after `[` or `[^` is in the set,
/// and `%` escapes the character after it.
fn set_end(pattern: &[u8], start: usize) -> usize {
    let mut at = start + 1;
    if pattern.get(at) == Some(&b'^') {
        at += 1;
    }
    loop {
        match pattern.get(at) {
            None => return pattern.len(),
            Some(b'%') => at += 2,
            Some(_) => at += 1,
        }
        if pattern.get(at) == Some(&b']') {
            return at + 1;
        }
    }
}

/// The items of the pattern, up to one more than there may be.
fn items(pattern: &[u8], mut at: usize) -> Vec<Item> {
    let mut items = Vec::new();
    let mut add = |kind, begin, end, quantifier| {
        items.push(Item {
            kind,
            begin,
            end,
            quantifier,
        })
    };
    // a longer pattern is refused, so the rest of it doesn't matter
    let mut count = 0;
    while let Some(&character) = pattern.get(at).filter(|_| count <= MAX_ITEMS) {
        count += 1;
        let next = pattern.get(at + 1).copied();
        let mut end = at + 1;
        match (character, next) {
            (b'(' | b')', _) => {
                add(Kind::Paren, at, end, None);
                at = end;
                continue;
            }
            (b'$', None) => {
                add(Kind::EndAnchor, at, end, None);
                break;
            }
            (b'%', Some(b'b')) => {
                add(Kind::Scan, at, at + 4, None);
                at += 4;
                continue;
            }
            (b'%', Some(b'f')) => {
                let after = if pattern.get(at + 2) == Some(&b'[') {
                    set_end(pattern, at + 2)
                } else {
                    at + 2
                };
                add(Kind::Frontier, at, after, None);
                at = after;
                continue;
            }
            (b'%', Some(b'0'..=b'9')) => {
                add(Kind::Scan, at, at + 2, None);
                at += 2;
                continue;
            }
            (b'%', Some(_)) => end = at + 2,
            (b'[', _) => end = set_end(pattern, at),
            _ => {}
        }
        let quantifier = pattern.get(end).copied().filter(|c| b"*+-?".contains(c));
        add(Kind::Single, at, end, quantifier);
        at = end + usize::from(quantifier.is_some());
    }
    items
}

fn matches_with(pattern: &[u8], item: &Item, rest: Rest) -> Rest {
    match (item.kind, item.quantifier) {
        (Kind::Paren, _) => rest,
        (Kind::EndAnchor, _) => Rest::AtEnd,
        (Kind::Single, Some(quantifier @ (b'*' | b'-' | b'?'))) => {
            // matches nothing as well; '.' repeated goes on to the end of the subject
            let dot = quantifier != b'?' && pattern.get(item.begin..item.end) == Some(b".");
            if dot && rest == Rest::AtEnd {
                Rest::Always
            } else {
                rest
            }
        }
        _ => Rest::Maybe,
    }
}

/// Whether the character is in the `%class`, as in Lua with the "C" locale.
fn in_class(character: u8, class: u8) -> bool {
    let inside = match class.to_ascii_lowercase() {
        b'a' => character.is_ascii_alphabetic(),
        b'c' => character.is_ascii_control(),
        b'd' => character.is_ascii_digit(),
        b'l' => character.is_ascii_lowercase(),
        b'p' => character.is_ascii_punctuation(),
        b's' => character.is_ascii_whitespace() || character == 0x0b,
        b'u' => character.is_ascii_uppercase(),
        b'w' => character.is_ascii_alphanumeric(),
        b'x' => character.is_ascii_hexdigit(),
        b'z' => character == 0,
        _ => return class == character,
    };
    inside != class.is_ascii_uppercase()
}

/// The longest run of the subject which the item matches; the whole subject for `.` and a set, which isn't gone through.
fn longest_run(pattern: &[u8], item: &Item, subject: &[u8]) -> usize {
    let single = pattern.get(item.begin..item.end).unwrap_or_default();
    let is_in = |c: u8| match *single {
        [b'%', class] => in_class(c, class),
        [character] => c == character,
        _ => true,
    };
    if single == b"." || single.first() == Some(&b'[') {
        return subject.len();
    }
    let (mut longest, mut run) = (0, 0);
    for &character in subject {
        run = if is_in(character) { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    longest
}

/// The characters a `%bxy` goes along when tried in the subject, from each opening character to the one which closes it, or
/// to the end when nothing does: the longest way, and all of them together.
fn balance_walks(open: u8, close: u8, subject: &[u8]) -> (f64, f64) {
    let (mut longest, mut total) = (0.0_f64, 0.0);
    let mut add = |walk: usize| {
        longest = longest.max(walk as f64);
        total += walk as f64;
    };
    if open == close {
        // the next one closes it, and opens the try which starts there
        let mut previous = None;
        for (at, _) in subject.iter().enumerate().filter(|(_, c)| **c == open) {
            if let Some(previous) = previous.replace(at) {
                add(at - previous);
            }
        }
        if let Some(previous) = previous {
            add(subject.len() - previous);
        }
        return (longest, total);
    }
    let mut openings = Vec::new();
    for (at, &character) in subject.iter().enumerate() {
        if character == close {
            if let Some(opening) = openings.pop() {
                add(at - opening);
            }
        } else if character == open {
            if openings.len() >= MAX_BALANCE_DEPTH {
                let count = subject.iter().filter(|c| **c == open).count();
                return (subject.len() as f64, count as f64 * subject.len() as f64);
            }
            openings.push(at);
        }
    }
    for opening in openings {
        add(subject.len() - opening);
    }
    (longest, total)
}

/// How many times over a `%bxy` counts: it goes along the subject on its own, whatever follows it. `once`: it is tried once
/// from each position, so that all its ways over the positions count, and not the longest from each.
fn balance_cost(pattern: &[u8], item: &Item, subject: &[u8], positions: f64, once: bool) -> f64 {
    let (Some(&open), Some(&close)) = (pattern.get(item.begin + 2), pattern.get(item.begin + 3)) else {
        // malformed: the function raises its error
        return 1.0;
    };
    let (longest, total) = balance_walks(open, close, subject);
    if once {
        1.0 + total / positions
    } else {
        1.0 + longest
    }
}

/// The steps a pattern function may take at worst on the subject. `plain`: a search for the text as it is. `anchorable`: a
/// `^` holds the pattern to the first position, as in all of them but `gmatch`. Infinite for a pattern of more than
/// [`MAX_ITEMS`] items, and for one with which going through the subject for this would take more than [`MAX_COST`] steps itself.
/// What is over [`MAX_COST`] is somewhere over it: nothing is counted further.
///
/// The pattern is tried from every position, once more for each position at each repetition except where what follows
/// always matches, twice for each `?`; each step takes as long as the pattern. `%b` counts the way to the closing
/// character, and a repetition right before the final `$` the longest run it has in the subject.
pub fn cost(pattern: &[u8], subject: &[u8], plain: bool, anchorable: bool) -> f64 {
    let length = pattern.len().max(1) as f64;
    let positions = subject.len() as f64 + 1.0;
    // the library searches plainly for a pattern without the special characters as well
    if plain || !pattern.iter().any(|c| b"^$*+?.([%-".contains(c)) {
        return positions * length;
    }
    let anchored = anchorable && pattern.first() == Some(&b'^');
    let items = items(pattern, usize::from(anchored));
    if items.len() > MAX_ITEMS {
        return f64::INFINITY;
    }
    let mut cost = if anchored { 1.0 } else { positions };
    // from the end: what follows each item, and whether that's only the end of the subject
    let mut rest = Rest::Always;
    let mut only_end = true;
    // the first item which isn't a capture: a %bxy there is tried once from each position
    let first = items.iter().position(|item| item.kind != Kind::Paren);
    // the characters looked at here
    let mut looked = 0.0;
    for (index, item) in items.iter().enumerate().rev() {
        if cost * length > MAX_COST {
            break;
        }
        if item.quantifier == Some(b'?') {
            cost *= 2.0;
        }
        if item.kind == Kind::Scan && pattern.get(item.begin + 1) == Some(&b'b') {
            looked += subject.len() as f64;
            if looked > MAX_COST {
                return f64::INFINITY;
            }
            cost *= balance_cost(
                pattern,
                item,
                subject,
                positions,
                !anchored && first == Some(index),
            );
            only_end = false;
            rest = Rest::Maybe;
            continue;
        }
        let repeated =
            item.kind == Kind::Scan || item.quantifier.is_some_and(|quantifier| quantifier != b'?');
        if repeated && rest != Rest::Always {
            let before_end = only_end && rest == Rest::AtEnd && item.kind == Kind::Single;
            cost *= if before_end {
                longest_run(pattern, item, subject) as f64 + 1.0
            } else {
                positions
            };
        }
        only_end &= matches!(item.kind, Kind::Paren | Kind::EndAnchor);
        rest = matches_with(pattern, item, rest);
    }
    cost * length
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a subject the C++ tests give by its length only: one where every item runs along the whole of it.
    fn on(pattern: &str, character: char, anchorable: bool) -> f64 {
        cost(
            pattern.as_bytes(),
            character.to_string().repeat(999).as_bytes(),
            false,
            anchorable,
        )
    }

    fn close(left: f64, right: f64) {
        assert!(
            (left - right).abs() <= right.abs() * 1e-9,
            "{left} is not {right}"
        );
    }

    #[test]
    fn the_steps_at_worst() {
        let k = 1000.0;
        close(cost(b".-b", &[b'a'; 999], true, true), k * 3.0);
        // the pattern, the character of the subject, the steps
        for (pattern, character, steps) in [
            ("abc", 'x', k * 3.0),
            ("", 'x', k),
            (".-b", 'x', k * k * 3.0),
            ("a*", 'x', k * 2.0),
            ("(a+)", 'x', k * 4.0),
            ("a+$", 'a', k * k * 3.0),
            ("(%d+):(%d+)", 'x', k * k * 11.0),
            ("[%]x]*y", 'x', k * k * 7.0),
            ("(a)%1x", 'x', k * k * 6.0),
            ("%f[%w]%w+", 'x', k * 9.0),
            ("a?a?b", 'x', k * 4.0 * 5.0),
            ("^.-b", 'x', k * 4.0),
            // what always matches after a repetition: tried once
            ("^%s*(.-)%s*$", ' ', k * k * 12.0),
            ("^%s*(.*)", ' ', 8.0),
            ("a*.-$", 'a', k * k * 5.0),
            ("^%s*(.*%S)", ' ', k * k * 10.0),
            ("^%s*x%s*$", ' ', k * k * 9.0),
            ("a*$b", 'a', k * k * 4.0),
        ] {
            close(on(pattern, character, true), steps);
        }
        close(on("[^\n]+", 'x', false), k * 5.0);
        close(on("^.-b", 'x', false), k * k * 4.0);
        // a malformed pattern is the library's to refuse
        for pattern in ["[a", "%", "%b", "%b(", "[", "[^", "[%", "%f", "%f["] {
            assert!(on(pattern, 'x', true) > 0.0);
        }
        let optional = "a?".repeat(30) + &"a".repeat(30);
        assert!(cost(optional.as_bytes(), &[b'a'; 100], false, true) > MAX_COST);
        let lines = vec![b'a'; 1_000_000];
        assert!(cost(b".-b", &lines, false, true) > MAX_COST);
        assert!(cost(b"[^\n]+", &lines, false, false) < MAX_COST);
        assert!(cost(b"^(%w+)=(%d+)$", &lines[..1000], false, true) < MAX_COST);
        assert!(cost(b"%s+$", &[b' '; 4000], false, true) < MAX_COST);
        // cheap in steps, and too deep for the matcher
        assert!(cost("a*".repeat(MAX_ITEMS).as_bytes(), b"", false, true) < MAX_COST);
        assert!(cost("a*".repeat(MAX_ITEMS + 1).as_bytes(), b"", false, true) > MAX_COST);
    }

    #[test]
    fn a_balance_counts_the_way_to_the_closing_character() {
        let open = vec![b'('; 1_000_000];
        for pattern in ["%b()", "(%b())", "%b().*", "%b()x*"] {
            assert!(
                cost(pattern.as_bytes(), &open, false, true) > MAX_COST,
                "{pattern}"
            );
        }
        assert!(cost(b"%b()", &open[..10_000], false, false) > MAX_COST);
        assert!(cost(b"%b()", &open[..100_000], false, true) > MAX_COST);
        // the positions and the ways from the three openings, 2 + 5 + 2
        let calls = b"a(b)c(d(e))";
        close(cost(b"%b()", calls, false, true), (12.0 + 9.0) * 4.0);
        close(cost(b"(%b())", calls, false, true), (12.0 + 9.0) * 6.0);
        close(cost(b"^%b()", calls, false, true), 6.0 * 5.0);
        close(cost(b".-%b()", calls, false, true), 12.0 * 12.0 * 6.0 * 6.0);
        close(cost(b"%b\"\"", b"a\"b\"c\"", false, true), (7.0 + 5.0) * 4.0);
        close(cost(b"%b()", b"abc", false, true), 4.0 * 4.0);
        let mut text = "call(a, b) ".repeat(9_091).into_bytes();
        assert!(cost(b"%b()", &text, false, true) < MAX_COST);
        text[9] = b' ';
        assert!(cost(b"%b()", &text, false, true) < MAX_COST);
        let nested = [vec![b'('; 20_000], vec![b')'; 20_000]].concat();
        assert!(cost(b"%b()x", &nested, false, true) > MAX_COST);
    }

    #[test]
    fn a_repetition_before_the_end_counts_its_longest_run() {
        let words = "word  next\tone ".repeat(667);
        let words = words.as_bytes();
        let positions = words.len() as f64 + 1.0;
        close(cost(b"^%s*(.-)%s*$", words, false, true), positions * 3.0 * 12.0);
        close(cost(b"%d*$", words, false, true), positions * 4.0);
        close(cost(b"x*$", b"axxxa", false, true), 6.0 * 4.0 * 3.0);
        close(cost(b"%%*$", b"a%%%a", false, true), 6.0 * 4.0 * 4.0);
        close(cost(b"[ ]*$", words, false, true), positions * positions * 5.0);
        let spaces = [b"x".to_vec(), vec![b' '; 10_000], b"x".to_vec()].concat();
        assert!(cost(b"^%s*(.-)%s*$", &spaces, false, true) > MAX_COST);
    }

    #[test]
    fn the_counting_stops_with_what_is_refused_anyway() {
        let subject = b"xy".repeat(1 << 21);
        // each item would double it, and take a way through the whole subject
        let steps = cost("%bxy".repeat(200).as_bytes(), &subject, false, true);
        assert!(steps > MAX_COST && steps < 1e12, "{steps}");
        // here none of them adds a step, for the subject has no such character
        let nowhere = format!("^{}", "%bab".repeat(200));
        assert!(cost(nowhere.as_bytes(), &subject, false, true) > MAX_COST);
        assert!(cost(b"^%bab%bab%bab", &subject, false, true) < MAX_COST);
        // nor is a pattern taken apart further than it may be long
        assert_eq!(items(&b"a*".repeat(1 << 20), 0).len(), MAX_ITEMS + 1);
    }

    proptest::proptest! {
        #[test]
        fn any_pattern_has_a_cost(
            pattern in "[-a%b\\[\\]^$()*+?.f1]{0,24}",
            subject in "[a()]{0,40}",
            plain: bool,
            anchorable: bool,
        ) {
            let steps = cost(pattern.as_bytes(), subject.as_bytes(), plain, anchorable);
            proptest::prop_assert!(steps >= 1.0);
        }
    }
}

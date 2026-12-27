// SPDX-License-Identifier: MPL-2.0
//! Descriptions of the content as they are to be read: many are set with rows of dashes and stars, which are no words.

/// The most paragraphs shown of a description.
const MOST: usize = 60;

fn is_mark(letter: char) -> bool {
    matches!(letter, '-' | '=' | '*' | '_' | '~' | '#' | '+' | '|' | '>' | '<')
}

/// A sentence which is written in capitals from its beginning to its end, as others are written.
fn calm(line: &str) -> String {
    let letters = || line.chars().filter(|letter| letter.is_alphabetic());
    if letters().count() < 12 || letters().any(char::is_lowercase) {
        return line.to_owned();
    }
    // a name after a dash begins large as well
    let mut first = true;
    line.chars()
        .flat_map(|letter| {
            let keeps = first && letter.is_alphabetic();
            first = matches!(letter, '-' | '–') || (first && !letter.is_alphabetic());
            let small = if keeps { None } else { Some(letter.to_lowercase()) };
            keeps
                .then_some(letter)
                .into_iter()
                .chain(small.into_iter().flatten())
        })
        .collect()
}

/// The name of a station as it is on its sign: `WOLICA` in a timetable is only where a train stops.
pub fn station(name: &str) -> String {
    if name.chars().any(char::is_lowercase) {
        return name.to_owned();
    }
    let word = |word: &str| {
        let mut letters = word.chars();
        // short ones are signs of a post, as "R1"
        if word.chars().filter(|letter| letter.is_alphabetic()).count() < 3 {
            return word.to_owned();
        }
        let first = letters.next().into_iter();
        first.chain(letters.flat_map(char::to_lowercase)).collect()
    };
    name.split(' ').map(word).collect::<Vec<String>>().join(" ")
}

/// The paragraphs of a description, without what was only to look nice in a text file, and without a repeated `title`.
pub fn paragraphs(text: &str, title: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        // a dash which begins a line of a list stays; a row of them goes
        let bare = line.trim_matches(is_mark).trim();
        if !bare.chars().any(char::is_alphanumeric) {
            continue;
        }
        let row = |line: &str| line.chars().take_while(|letter| is_mark(*letter)).count() > 1;
        let back: String = line.chars().rev().collect();
        let line = if row(line) || row(&back) { bare } else { line };
        let words = calm(&line.split_whitespace().collect::<Vec<_>>().join(" ")).replace(" - ", " – ");
        let same = |other: &str| {
            other
                .trim_end_matches(['.', ':'])
                .eq_ignore_ascii_case(words.trim_end_matches(['.', ':']))
        };
        if same(title) || all.last().is_some_and(|last| same(last)) {
            continue;
        }
        all.push(words);
        if all.len() == MOST {
            break;
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_of_dashes_are_no_words() {
        let text =
            "-----------------\r\n  *** The line ***\n\n The line.\nFrom   A to B\n - first stop\n=====\n";
        assert_eq!(
            paragraphs(text, "Another"),
            ["The line", "From A to B", "- first stop"]
        );
        assert_eq!(paragraphs("Line 53\nFrom A", "line 53"), ["From A"]);
        assert!(paragraphs("", "").is_empty());
    }

    #[test]
    fn nobody_shouts() {
        assert_eq!(
            paragraphs("SCENERIA DOBREJ JAKOŚCI - DLA MOCNYCH", ""),
            ["Sceneria dobrej jakości – Dla mocnych"]
        );
        assert_eq!(paragraphs("PKP Cargo", ""), ["PKP Cargo"]);
        assert_eq!(station("WOLICA"), "Wolica");
        assert_eq!(station("DĘBICA TOWAROWA R1"), "Dębica Towarowa R1");
        assert_eq!(station("Wolica WoB"), "Wolica WoB");
    }

    proptest::proptest! {
        #[test]
        fn anything_can_be_written(text in ".{0,200}", title in ".{0,20}") {
            for paragraph in paragraphs(&text, &title) {
                proptest::prop_assert!(paragraph.chars().any(char::is_alphanumeric));
            }
        }
    }
}

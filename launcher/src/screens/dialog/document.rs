// SPDX-License-Identifier: MPL-2.0
//! Plain texts as they are to be read: which lines are headings, which belong to one paragraph, and which are a table or a list. Many
//! were written for a window of eighty letters, with a line broken wherever it was full.

/// The most parts shown. Nobody reads more of it here.
const MOST: usize = 4000;
/// A heading isn't longer than this.
const HEADING: usize = 70;
/// Longer lines than this were not broken by hand.
const WIDEST: usize = 130;

/// A part of a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// The heading of what follows.
    Heading(String),
    /// A paragraph.
    Paragraph(String),
    /// A line of a list, without its sign: with its number, if it has one.
    Item(Option<String>, String),
    /// Lines whose words stand below each other, exactly as they are.
    Table(String),
}

/// Whether a line is only there to look nice: a row of dashes or stars.
fn is_rule(line: &str) -> bool {
    let line = line.trim();
    line.chars().count() > 2 && line.chars().all(|letter| !letter.is_alphanumeric()) && {
        let first = line.chars().next();
        line.chars().filter(|letter| Some(*letter) == first).count() * 2 > line.chars().count()
    }
}

/// Whether words of a line stand in columns.
fn is_table(line: &str) -> bool {
    let line = line.trim();
    line.contains('\t') || line.contains("   ") || line.matches('|').count() > 1
}

/// The number and the words of a line of a list.
fn item(line: &str) -> Option<(Option<String>, &str)> {
    let line = line.trim_start();
    for sign in ["- ", "* ", "• ", "– ", "· ", "> "] {
        if let Some(words) = line.strip_prefix(sign) {
            return Some((None, words.trim()));
        }
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let rest = line.get(digits..).filter(|_| (1..=3).contains(&digits))?;
    let words = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "))?;
    Some((line.get(..digits).map(ToOwned::to_owned), words.trim()))
}

/// A heading which says so itself, as `## Name`.
fn marked(line: &str) -> Option<&str> {
    let words = line.trim_start_matches('#');
    let signs = line.len() - words.len();
    ((1..=6).contains(&signs) && words.starts_with(' ')).then(|| words.trim())
}

/// Whether a line which stands alone reads like a heading: short, without the end of a sentence, and not begun in the middle of one.
fn is_heading(line: &str) -> bool {
    let line = line.trim();
    let count = line.chars().count();
    let ends = line.ends_with(['.', ',', ';', '!', '?', '…', ')', '"', '”']);
    let begins = line
        .chars()
        .next()
        .is_some_and(|letter| letter.is_uppercase() || letter.is_ascii_digit());
    let letters = line.chars().filter(|letter| letter.is_alphabetic()).count();
    let address = line.contains("://") || line.contains('@') || line.contains("www.");
    (3..=HEADING).contains(&count) && letters * 2 > count && begins && !ends && !address
}

/// Whether a line is written in capitals, as headings were before there was any other way.
fn is_loud(line: &str) -> bool {
    let letters = || line.chars().filter(|letter| letter.is_alphabetic());
    letters().count() > 3 && !letters().any(char::is_lowercase)
}

/// The columns of a table, each with its cells from above. Nothing when its lines don't agree on how many there are.
pub fn columns(table: &str) -> Option<Vec<Vec<String>>> {
    let row = |line: &str| -> Vec<String> {
        // two spaces are a gap, one is only between words
        let line = line.trim().replace('\t', "  ");
        let cells = line.split("  ").map(str::trim).filter(|cell| !cell.is_empty());
        cells.map(ToOwned::to_owned).collect()
    };
    let rows: Vec<Vec<String>> = table.lines().map(row).collect();
    let count = rows.first()?.len();
    if !(2..=8).contains(&count) || table.contains('|') || rows.iter().any(|row| row.len() != count) {
        return None;
    }
    let mut columns = vec![Vec::with_capacity(rows.len()); count];
    for row in rows {
        for (column, cell) in columns.iter_mut().zip(row) {
            column.push(cell);
        }
    }
    Some(columns)
}

fn squeezed(line: &str) -> String {
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How wide the text was written. Nothing when its lines were not broken by hand.
fn width(text: &str) -> Option<usize> {
    let mut lengths: Vec<usize> = text
        .lines()
        .filter(|line| !is_table(line) && !is_rule(line))
        .map(|line| line.trim_end().chars().count())
        .filter(|count| *count > 0)
        .collect();
    lengths.sort_unstable();
    let widest = *lengths.last()?;
    // one line which stands out is an address, and says nothing of the others
    let usual = lengths.get(lengths.len() * 19 / 20).copied().unwrap_or(widest);
    (usual > 40 && widest <= WIDEST).then_some(usual)
}

/// Takes a text apart.
pub fn parts(text: &str) -> Vec<Part> {
    let text = text.trim_start_matches('\u{feff}');
    let width = width(text);
    // a line was broken by hand when the first word of the next one had no room in it
    let goes_on = |line: &str, next: &str| {
        let word = next
            .split_whitespace()
            .next()
            .map_or(0, |word| word.chars().count());
        width.is_some_and(|width| line.trim_end().chars().count() + 1 + word > width)
    };
    let mut parts: Vec<Part> = Vec::new();
    let lines: Vec<&str> = text.lines().take(MOST).collect();
    // the line before this one, when more of its paragraph may come
    let mut open: Option<&str> = None;
    for (place, line) in lines.iter().enumerate() {
        let bare = line.trim();
        let next = lines.get(place + 1).map_or("", |next| next.trim());
        if bare.is_empty() || is_rule(bare) {
            open = None;
            continue;
        }
        if let Some(before) = open
            && goes_on(before, bare)
            && item(bare).is_none()
            && !is_table(bare)
            && let Some(Part::Paragraph(words) | Part::Item(_, words)) = parts.last_mut()
        {
            words.push(' ');
            words.push_str(&squeezed(bare));
            open = Some(line);
            continue;
        }
        let alone = place == 0
            || lines
                .get(place - 1)
                .is_some_and(|line| line.trim().is_empty() || is_rule(line));
        open = None;
        if let Some(words) = marked(bare) {
            parts.push(Part::Heading(squeezed(words)));
        } else if let Some((Some(_), words)) = item(bare)
            && alone
            && is_heading(words)
            && !next.is_empty()
            && !is_rule(next)
            && !matches!(item(next), Some((Some(_), _)))
            && !goes_on(line, next)
        {
            // a chapter with its number, and its text right below
            parts.push(Part::Heading(squeezed(bare)));
        } else if let Some((number, words)) = item(bare) {
            parts.push(Part::Item(number, squeezed(words)));
            open = Some(line);
        } else if is_table(bare) {
            match parts.last_mut() {
                Some(Part::Table(table)) if !alone => {
                    table.push('\n');
                    table.push_str(line.trim_end());
                }
                _ => parts.push(Part::Table(line.trim_end().to_owned())),
            }
        } else if alone
            && is_heading(bare)
            && (next.is_empty() || is_rule(next) || bare.ends_with(':') || is_loud(bare))
        {
            let words = squeezed(bare.trim_end_matches(':'));
            // the last line of a text is a name or a date, and heads nothing
            let more = lines
                .iter()
                .skip(place + 1)
                .any(|line| !line.trim().is_empty() && !is_rule(line));
            parts.push(if more {
                Part::Heading(words)
            } else {
                Part::Paragraph(words)
            });
        } else {
            parts.push(Part::Paragraph(squeezed(bare)));
            open = Some(line);
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn paragraph(words: &str) -> Part {
        Part::Paragraph(words.to_owned())
    }

    #[test]
    fn lines_broken_by_hand_are_one_paragraph() {
        let text = "Linia prowadzi z Szumina przez las do Dębowej Góry, a dalej\n\
                    w kierunku granicy. Na szlaku obowiązuje blokada samoczynna,\n\
                    a na stacjach sygnalizacja świetlna.\n\nDrugi akapit jest krótki.";
        let all = parts(text);
        assert_eq!(all.len(), 2, "{all:?}");
        assert!(matches!(&all[0], Part::Paragraph(words) if words.contains("a dalej w kierunku granicy")));
        assert_eq!(all[1], paragraph("Drugi akapit jest krótki."));
    }

    #[test]
    fn short_lines_stay_apart() {
        let text =
            "Długa linia, która mówi, jak szeroko był pisany cały ten tekst.\n\nmodele: Jan\ntekstury: Ewa";
        assert_eq!(
            parts(text)[1..],
            [paragraph("modele: Jan"), paragraph("tekstury: Ewa")]
        );
        // and what was never broken has a paragraph on every line
        let long = format!("{}\nKrótka.", "Bardzo długi akapit. ".repeat(20));
        assert_eq!(parts(&long).len(), 2);
    }

    #[test]
    fn headings_are_found_with_a_sign_and_without() {
        let heading = |words: &str| Part::Heading(words.to_owned());
        assert_eq!(parts("## Licencja\nTekst.")[0], heading("Licencja"));
        assert_eq!(parts("Opis linii\n==========\nTekst.")[0], heading("Opis linii"));
        assert_eq!(parts("Autorzy:\nJan i Ewa.")[0], heading("Autorzy"));
        assert_eq!(
            parts("INSTALACJA\n\nRozpakuj archiwum.")[0],
            heading("INSTALACJA")
        );
        // a sentence, an address and the last line are none
        assert_eq!(
            parts("To jest zdanie.\n\nDrugie.")[0],
            paragraph("To jest zdanie.")
        );
        assert_eq!(
            parts("www.przyklad.pl\n\nTekst.")[0],
            paragraph("www.przyklad.pl")
        );
        assert_eq!(
            parts("Tekst na początku.\n\nJan Kowalski")[1],
            paragraph("Jan Kowalski")
        );
    }

    #[test]
    fn lists_and_tables_keep_their_lines() {
        let text = "- pierwszy\n- drugi\n3. trzeci\nStacja      km      czas\nSzumin      0,0     9:05";
        assert_eq!(
            parts(text),
            [
                Part::Item(None, "pierwszy".to_owned()),
                Part::Item(None, "drugi".to_owned()),
                Part::Item(Some("3".to_owned()), "trzeci".to_owned()),
                Part::Table("Stacja      km      czas\nSzumin      0,0     9:05".to_owned()),
            ]
        );
    }

    #[test]
    fn chapters_have_numbers_or_capitals() {
        let heading = |words: &str| Part::Heading(words.to_owned());
        let text =
            "1. Przed odjazdem\nSprawdź hamulec.\n\n2. Na szlaku\nHamuj wcześnie.\n\nAUTORZY\nJan i Ewa.";
        let all = parts(text);
        assert_eq!(all[0], heading("1. Przed odjazdem"));
        assert_eq!(all[2], heading("2. Na szlaku"));
        assert_eq!(all[4], heading("AUTORZY"));
        // a list with numbers stays one
        let list = parts("1. Hamulec\n2. Światła\n");
        assert!(
            list.iter().all(|part| matches!(part, Part::Item(Some(_), _))),
            "{list:?}"
        );
    }

    #[test]
    fn a_table_has_columns_when_its_lines_agree() {
        let columns_of = columns("Stacja      km\tperon\nLipowe Pole   7,4     1").unwrap();
        assert_eq!(
            columns_of,
            [["Stacja", "Lipowe Pole"], ["km", "7,4"], ["peron", "1"]]
        );
        assert_eq!(columns("Stacja   km\nSzumin"), None);
        assert_eq!(columns("a | b | c\nd | e | f"), None);
        assert_eq!(columns(""), None);
    }

    #[test]
    fn rows_of_dashes_are_no_words() {
        assert_eq!(parts("-----\n*** ***\n\n=====\n"), []);
        assert_eq!(parts(""), []);
    }

    proptest! {
        #[test]
        fn any_text_can_be_read(text in "(?s).{0,400}") {
            for part in parts(&text) {
                if let Part::Table(table) = part {
                    let _columns = columns(&table);
                }
            }
        }

        #[test]
        fn no_word_is_lost(lines in prop::collection::vec("[a-zA-Z ,.:]{0,90}", 0..12)) {
            let text = lines.join("\n");
            let letters = |text: &str| text.chars().filter(|letter| letter.is_alphabetic()).collect::<String>();
            let read: String = parts(&text).iter().map(|part| match part {
                Part::Heading(words) | Part::Paragraph(words) | Part::Item(_, words) | Part::Table(words) => letters(words),
            }).collect();
            prop_assert_eq!(read, letters(&text));
        }
    }
}

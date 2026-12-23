// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): launcher/vehicle_picker.cpp
//! What a player types into the search box above the vehicles.
//!
//! Words are parted by spaces and all of them have to fit. `!word` must not fit; `|word` is one of several, of which one is
//! enough; `<1990` and `>1990` are for skins with a revision before and after that year.

/// One word of a search.
#[derive(Clone, Debug, PartialEq)]
struct Term {
    alternative: bool,
    negated: bool,
    what: What,
}

#[derive(Clone, Debug, PartialEq)]
enum What {
    Text(String),
    Before(i32),
    After(i32),
}

/// A search ready for use.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Search {
    terms: Vec<Term>,
}

impl Search {
    /// Reads what was typed. An empty text fits everything.
    pub fn parse(text: &str) -> Self {
        let terms = text.split_whitespace().take(100).filter_map(|word| {
            let mut rest = word;
            let mut take = |mark: char| match rest.strip_prefix(mark) {
                Some(after) => {
                    rest = after;
                    true
                }
                None => false,
            };
            // in this order, as in the original
            let (alternative, negated, before, after) = (take('|'), take('!'), take('<'), take('>'));
            let year = rest
                .trim_end_matches(|letter: char| !letter.is_ascii_digit())
                .parse::<i32>();
            let what = match (before, after, year) {
                (true, _, Ok(year)) => What::Before(year),
                (_, true, Ok(year)) => What::After(year),
                // a sign without a year: the player is still typing
                (true, _, _) | (_, true, _) => return None,
                _ if rest.is_empty() => return None,
                _ => What::Text(crate::text::plain(rest)),
            };
            Some(Term {
                alternative,
                negated,
                what,
            })
        });
        Self {
            terms: terms.collect(),
        }
    }

    /// Whether something fits: it has these texts, made [plain](crate::text::plain), and this year if any is known.
    pub fn fits(&self, texts: &[&str], year: Option<i32>) -> bool {
        let mut alternatives = false;
        let mut one_fits = false;
        for term in &self.terms {
            let fits = term.negated
                != match &term.what {
                    What::Text(text) => texts.iter().any(|one| one.contains(text.as_str())),
                    What::Before(limit) => year.is_some_and(|year| year <= *limit),
                    What::After(limit) => year.is_some_and(|year| year >= *limit),
                };
            if term.alternative {
                alternatives = true;
                one_fits |= fits;
            } else if !fits {
                return false;
            }
        }
        !alternatives || one_fits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fits(search: &str) -> bool {
        Search::parse(search).fits(&["ep07-424", "n:ep07-424:d:warsaw_east:"], Some(1995))
    }

    #[test]
    fn words_signs_and_years() {
        for yes in [
            "",
            "  ",
            "EP07",
            "ep07 warsaw",
            "!et22",
            "<2000 >1990",
            "|et22 |ep07",
            "d:warsaw",
            "ep07 |a |4",
            "<",
            "!",
        ] {
            assert!(fits(yes), "{yes}");
        }
        for no in [
            "et22",
            "ep07 lublin",
            "!ep07",
            ">2000",
            "<1990",
            "|et22 |et41",
            "ep07 |q |x",
        ] {
            assert!(!fits(no), "{no}");
        }
        // without a year neither fits
        assert!(!Search::parse("<2000").fits(&["a"], None));
        assert!(!Search::parse(">1000").fits(&["a"], None));
    }
}

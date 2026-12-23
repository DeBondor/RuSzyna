// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/fizparser.cpp
//! The rows of the tables of a .fiz.

use super::line::{At, Value};

/// A row of a table, whose numbers are taken one after another.
pub(crate) struct Row<'a> {
    table: &'static str,
    words: Vec<&'a str>,
    next: usize,
    at: At<'a>,
}

impl<'a> Row<'a> {
    pub fn new(table: &'static str, text: &'a str, at: At<'a>) -> Self {
        Self {
            table,
            words: text
                .split([' ', '\t', ';', '\r'])
                .filter(|word| !word.is_empty())
                .collect(),
            next: 0,
            at,
        }
    }

    pub fn at(&self) -> &At<'a> {
        &self.at
    }

    /// How many words the row has.
    pub fn len(&self) -> usize {
        self.words.len()
    }

    /// Whether the row has that many words; if not, it is told and left out.
    pub fn has(&self, count: usize, expected: &str) -> bool {
        let enough = self.words.len() >= count;
        if !enough {
            self.at.warning(format!(
                "{} row of {} left out: expected {expected}",
                self.table,
                counted(self.words.len())
            ));
        }
        enough
    }

    /// Tells if the row has fewer words than that; it is taken all the same.
    pub fn wants(&self, count: usize, expected: &str) {
        if self.words.len() < count {
            self.at.warning(format!(
                "{} row of {}: expected {expected}; the missing ones are taken as 0",
                self.table,
                counted(self.words.len())
            ));
        }
    }

    /// Tells that the table has a row of the same argument already.
    pub fn repeated(&self) {
        let first = self.words.first().copied().unwrap_or_default();
        self.at.warning(format!(
            "{} {first} is given twice; the first one counts",
            self.table
        ));
    }

    /// The next word; empty at the end of the row.
    pub fn word(&mut self) -> &'a str {
        self.word_if_any().unwrap_or_default()
    }

    /// The next word, if there is one.
    pub fn word_if_any(&mut self) -> Option<&'a str> {
        let word = self.words.get(self.next).copied();
        self.next += 1;
        word
    }

    /// The next word as a number; 0 at the end of the row.
    pub fn number<T: Value + Default>(&mut self) -> T {
        let Some(word) = self.word_if_any() else {
            return T::default();
        };
        let (value, whole) = T::read(word);
        if !whole {
            self.at
                .warning(format!("{} `{word}`: expected {}", self.table, T::EXPECTED));
        }
        value
    }

    /// The next word as a number, if there is one.
    pub fn number_if_any<T: Value + Default>(&mut self) -> Option<T> {
        (self.next < self.words.len()).then(|| self.number())
    }

    /// The next word as a flag of a table, which is written as `1`, `yes` or `true`.
    pub fn flag(&mut self) -> bool {
        let word = self.word().to_ascii_lowercase();
        let yes = matches!(word.as_str(), "1" | "yes" | "true");
        if !yes && !matches!(word.as_str(), "0" | "no" | "false" | "") {
            self.at.warning(format!(
                "{} `{word}`: expected 1, yes, true, 0, no or false; taken as no",
                self.table
            ));
        }
        yes
    }

    /// All the numbers of the row.
    pub fn numbers(&mut self) -> Vec<f64> {
        (0..self.words.len()).map(|_| self.number()).collect()
    }

    /// Puts the row to the place its number in the table gives, with empty rows before it if there are none. The line is
    /// counted even if the table is full.
    pub fn place<T: Default + Clone>(
        &self,
        table: &mut Vec<T>,
        line: &mut usize,
        capacity: usize,
        put: impl FnOnce(&mut T),
    ) {
        let index = *line;
        *line += 1;
        if index >= capacity {
            if index == capacity {
                self.at.warning(format!(
                    "{} has more than {capacity} rows; those past them are left out",
                    self.table
                ));
            }
            return;
        }
        if table.len() <= index {
            table.resize(index + 1, T::default());
        }
        if let Some(slot) = table.get_mut(index) {
            put(slot);
        }
    }
}

fn counted(words: usize) -> String {
    if words == 1 {
        "1 word".to_owned()
    } else {
        format!("{words} words")
    }
}

#[cfg(test)]
mod tests {
    use rsz_text::{Diagnostics, Location};

    use super::*;

    #[test]
    fn a_row_is_split_at_blanks_and_semicolons() {
        let diagnostics = Diagnostics::default();
        let at = At {
            place: Location::new("t.fiz", 1),
            diagnostics: &diagnostics,
        };
        let mut row = Row::new("RList:", "1;2.5\t yes x", at);
        assert_eq!(row.len(), 4);
        assert_eq!(row.number::<i32>(), 1);
        assert_eq!(row.number::<f64>(), 2.5);
        assert!(row.flag());
        assert!(diagnostics.is_empty());
        assert_eq!(row.number::<i32>(), 0);
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(row.number_if_any::<i32>(), None);
        assert!(!row.has(5, "five words"));
        assert_eq!(diagnostics.len(), 2);
    }

    #[test]
    fn rows_past_the_end_are_told_and_counted() {
        let diagnostics = Diagnostics::default();
        let at = At {
            place: Location::new("t.fiz", 1),
            diagnostics: &diagnostics,
        };
        let row = Row::new("RList:", "1", at);
        let mut table = Vec::new();
        let mut line = 1;
        row.place(&mut table, &mut line, 3, |slot| *slot = 7);
        row.place(&mut table, &mut line, 3, |slot| *slot = 8);
        row.place(&mut table, &mut line, 3, |slot| *slot = 9);
        assert_eq!((table, line, diagnostics.len()), (vec![0, 7, 8], 4, 1));
    }
}

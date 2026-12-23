// SPDX-License-Identifier: MPL-2.0
//! Valve's text files of keys and values: `libraryfolders.vdf` and `appmanifest_*.acf`.

/// The deepest nesting read. Steam uses four levels.
const MAX_DEPTH: usize = 16;
/// The most entries read of a file.
const MAX_ENTRIES: usize = 100_000;

/// A value: a text, or entries of its own.
#[derive(Clone, Debug, PartialEq)]
pub enum Vdf {
    /// A text.
    Text(String),
    /// Entries in the order of the file. Keys may repeat.
    Group(Vec<(String, Vdf)>),
}

impl Vdf {
    /// Reads a file. What can't be made sense of is left out: the files belong to Steam, which may change them.
    pub fn parse(text: &str) -> Self {
        let mut tokens = Tokens { rest: text };
        let mut left = MAX_ENTRIES;
        Self::Group(group(&mut tokens, 0, &mut left))
    }

    /// The first entry with this key, in any case.
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        self.entries()
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(key))
            .map(|(_, value)| value)
    }

    /// The text of the entry with this key.
    pub fn text(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Vdf::Text(text) => Some(text),
            Vdf::Group(_) => None,
        }
    }

    /// The entries of a group; a text has none.
    pub fn entries(&self) -> &[(String, Vdf)] {
        match self {
            Vdf::Text(_) => &[],
            Vdf::Group(entries) => entries,
        }
    }
}

enum Token {
    Text(String),
    Open,
    Close,
}

struct Tokens<'t> {
    rest: &'t str,
}

impl Tokens<'_> {
    fn next(&mut self) -> Option<Token> {
        loop {
            self.rest = self.rest.trim_start();
            if !self.rest.starts_with("//") {
                break;
            }
            self.rest = self.rest.split_once('\n')?.1;
        }
        let first = self.rest.chars().next()?;
        match first {
            '{' | '}' => {
                self.rest = &self.rest[1..];
                Some(if first == '{' { Token::Open } else { Token::Close })
            }
            '"' => {
                let mut text = String::new();
                let mut escaped = false;
                for (at, letter) in self.rest.char_indices().skip(1) {
                    if escaped {
                        text.push(match letter {
                            'n' => '\n',
                            't' => '\t',
                            other => other,
                        });
                        escaped = false;
                    } else if letter == '\\' {
                        escaped = true;
                    } else if letter == '"' {
                        self.rest = &self.rest[at + 1..];
                        return Some(Token::Text(text));
                    } else {
                        text.push(letter);
                    }
                }
                self.rest = "";
                None
            }
            _ => {
                let end = self
                    .rest
                    .find(|letter: char| letter.is_whitespace() || "{}\"".contains(letter))
                    .unwrap_or(self.rest.len());
                let (word, rest) = self.rest.split_at(end);
                self.rest = rest;
                Some(Token::Text(word.to_owned()))
            }
        }
    }
}

fn group(tokens: &mut Tokens<'_>, depth: usize, left: &mut usize) -> Vec<(String, Vdf)> {
    let mut entries = Vec::new();
    let mut key = None;
    while let Some(token) = tokens.next() {
        if *left == 0 {
            break;
        }
        match (token, key.take()) {
            (Token::Close, _) => {
                if depth > 0 {
                    break;
                }
            }
            (Token::Open, _) if depth >= MAX_DEPTH => {
                *left = 0;
            }
            (Token::Open, name) => {
                *left -= 1;
                entries.push((
                    name.unwrap_or_default(),
                    Vdf::Group(group(tokens, depth + 1, left)),
                ));
            }
            (Token::Text(text), None) => key = Some(text),
            (Token::Text(text), Some(name)) => {
                *left -= 1;
                entries.push((name, Vdf::Text(text)));
            }
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn library_folders() {
        let file = Vdf::parse(
            "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"apps\"\n\t\t{\n\
             \t\t\t\"228980\"\t\t\"1\"\n\t\t}\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t}\n}\n",
        );
        let folders = file.get("LibraryFolders").unwrap();
        let paths: Vec<_> = folders
            .entries()
            .iter()
            .filter_map(|(_, folder)| folder.text("path"))
            .collect();
        assert_eq!(paths, ["C:\\Program Files (x86)\\Steam", "D:\\SteamLibrary"]);
        assert_eq!(folders.text("0"), None);
    }

    #[test]
    fn broken_files_end_early() {
        assert_eq!(Vdf::parse("\"a\" \"b").entries().len(), 0);
        assert_eq!(Vdf::parse("} } a b").text("a"), Some("b"));
        assert_eq!(Vdf::parse("// nothing\na // b\n c").text("a"), Some("c"));
        let deep = "a {".repeat(10_000);
        assert_eq!(Vdf::parse(&deep).entries().len(), 1);
    }

    proptest! {
        #[test]
        fn anything_can_be_read(text in "[\"{}\\\\/a \n\u{105}]{0,200}") {
            Vdf::parse(&text);
        }
    }
}

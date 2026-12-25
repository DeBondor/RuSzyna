// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/parser.cpp (handleIncludeIfPresent, startIncludeFromParser, readParameters, substituteParameters)
//! Files of the player which take in others: `include keys/brakes.ini end`, with parameters put in for `(p1)`, `(p2)`...

use crate::keyboard_ini::numbered_lines;
use crate::warning::{LARGEST_FILE, Warning, Warnings, decode, excerpt};

/// Files within files within files, so deep.
const DEEPEST: usize = 8;
/// So many files altogether.
const MOST_FILES: usize = 64;

/// A file with those it takes in. Its bytes go to the readers of this crate, whose warnings [`IniFile::trace`] sends home.
#[derive(Clone, Debug, Default)]
pub struct IniFile {
    text: String,
    /// The names of the files, the first one being the file itself.
    files: Vec<String>,
    /// For each line of the text the file and the line it is from.
    origins: Vec<(usize, usize)>,
    warnings: Vec<(String, Warning)>,
}

impl IniFile {
    /// Reads a file and those it takes in. `open` gives the bytes of a file by its name, relative to the folder of the first one, with
    /// `/` between its parts; a name which leads out of that folder isn't asked for. Nothing if the file itself isn't there.
    pub fn read(name: &str, mut open: impl FnMut(&str) -> Option<Vec<u8>>) -> Option<Self> {
        let bytes = open(name)?;
        let mut file = Self::default();
        file.add(name, &bytes, &[], 0, &mut open);
        Some(file)
    }

    /// The whole text, for the readers.
    pub fn bytes(&self) -> &[u8] {
        self.text.as_bytes()
    }

    /// The names of the files it is made of.
    pub fn files(&self) -> &[String] {
        &self.files
    }

    /// The warnings of a reader with the files and the lines in them they are about, after those about the taking in itself.
    pub fn trace(&self, warnings: Vec<Warning>) -> Vec<(String, Warning)> {
        let first = self.files.first().cloned().unwrap_or_default();
        let traced = warnings.into_iter().map(|warning| {
            let origin = warning
                .line
                .and_then(|line| self.origins.get(line.checked_sub(1)?));
            match origin.and_then(|(file, line)| Some((self.files.get(*file)?.clone(), *line))) {
                Some((file, line)) => (
                    file,
                    Warning {
                        line: Some(line),
                        ..warning
                    },
                ),
                None => (first.clone(), warning),
            }
        });
        self.warnings.iter().cloned().chain(traced).collect()
    }

    fn add(
        &mut self,
        name: &str,
        bytes: &[u8],
        parameters: &[&str],
        depth: usize,
        open: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) {
        let number = self.files.len();
        self.files.push(name.to_owned());
        let mut warnings = Warnings::default();
        let text = decode(bytes, &mut warnings);
        for (line, content) in numbered_lines(&text) {
            let content = with_parameters(content, parameters);
            let mut words = content
                .split([' ', '\t', ';', ','])
                .filter(|word| !word.is_empty());
            if !words
                .next()
                .is_some_and(|word| word.eq_ignore_ascii_case("include"))
            {
                if self.text.len() + content.len() >= LARGEST_FILE {
                    warnings.add(
                        line,
                        "the files are larger than 1 MiB together, the rest was left out",
                    );
                    break;
                }
                self.text.push_str(&content);
                self.text.push('\n');
                self.origins.push((number, line));
                continue;
            }
            let words: Vec<&str> = words
                .take_while(|word| !word.starts_with("//") && !word.eq_ignore_ascii_case("end"))
                .collect();
            let Some((path, parameters)) = words.split_first() else {
                warnings.add(line, "expected the name of a file after \"include\"");
                continue;
            };
            let path = path.replace('\\', "/");
            let is_inside = !path.starts_with('/')
                && !path.contains(':')
                && path.split('/').all(|part| !part.is_empty() && part != "..");
            if !is_inside {
                let path = excerpt(&path);
                warnings.add(line, format!("\"{path}\" isn't in the folder of this file"));
            } else if depth >= DEEPEST || self.files.len() >= MOST_FILES {
                let path = excerpt(&path);
                warnings.add(
                    line,
                    format!("\"{path}\" is left out: too many files take in each other"),
                );
            } else if let Some(bytes) = open(&path) {
                self.add(&path, &bytes, parameters, depth + 1, open);
            } else {
                warnings.add(line, format!("can't open the file \"{}\"", excerpt(&path)));
            }
        }
        let own = warnings.finish().into_iter();
        self.warnings
            .extend(own.map(|warning| (name.to_owned(), warning)));
    }
}

/// Puts the parameters of an `include` in for `(p1)`, `(p2)`... One which wasn't given becomes `none`.
fn with_parameters(line: &str, parameters: &[&str]) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while !parameters.is_empty()
        && let Some(start) = rest.find("(p")
    {
        let (before, place) = rest.split_at(start);
        out.push_str(before);
        let number = place
            .split_once(')')
            .and_then(|(name, after)| Some((name.get(2..)?.parse::<usize>().ok()?, after)));
        let Some((number, after)) = number else {
            out.push_str("(p");
            rest = place.get(2..).unwrap_or_default();
            continue;
        };
        let given = number.checked_sub(1).and_then(|at| parameters.get(at));
        out.push_str(given.unwrap_or(&"none"));
        rest = after;
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, KeyboardIni, read_desk_settings};
    use proptest::prelude::*;

    fn read(files: &[(&str, &str)]) -> IniFile {
        let open = |name: &str| {
            let found = files.iter().find(|(own, _)| *own == name);
            found.map(|(_, text)| text.as_bytes().to_vec())
        };
        IniFile::read(files[0].0, open).expect("the first file")
    }

    #[test]
    fn keys_from_another_file() {
        let file = read(&[
            (
                "keys.ini",
                "batterytoggle b\ninclude own\\horn.ini ctrl end\nfuelpumptoggle f",
            ),
            (
                "own/horn.ini",
                "// the horn\n\nhornlowactivate (p2) (p1) h\nnosuchcommand x",
            ),
        ]);
        let keys = KeyboardIni::read(file.bytes());
        assert_eq!(keys.entries.len(), 3);
        let horn = &keys.entries[&Command::HornLowActivate];
        assert!(horn.ctrl && horn.key.is_some());
        let warnings = file.trace(keys.warnings);
        let about: Vec<_> = warnings.iter().map(|(file, w)| (file.as_str(), w.line)).collect();
        assert!(
            about.iter().all(|(file, _)| *file == "own/horn.ini"),
            "{warnings:?}"
        );
        assert!(about.contains(&("own/horn.ini", Some(4))), "{warnings:?}");
        assert_eq!(file.files(), ["keys.ini", "own/horn.ini"]);
    }

    #[test]
    fn a_desk_in_a_file_of_its_own() {
        let file = read(&[
            ("eu07.ini", "width 800\ninclude desk.ini COM7 // mine\nheight 600"),
            ("desk.ini", "uart (p1) 9600 0.05"),
        ]);
        let (desk, warnings) = read_desk_settings(file.bytes());
        assert_eq!(
            (desk.port.as_str(), desk.baud, desk.enabled),
            ("COM7", 9600, true)
        );
        assert!(warnings.is_empty());
    }

    #[test]
    fn a_ring_ends_and_nothing_leads_out() {
        let file = read(&[("a.ini", "include a.ini\nbatterytoggle b")]);
        assert_eq!(file.files().len(), DEEPEST + 1);
        assert_eq!(file.trace(Vec::new()).len(), 1);
        for path in ["../secret", "c:/secret", "/etc/passwd", "a//b", "gone.ini", ""] {
            let mut asked = Vec::new();
            let text = format!("include {path} end");
            let file = IniFile::read("a.ini", |name| {
                asked.push(name.to_owned());
                (name == "a.ini").then(|| text.clone().into_bytes())
            })
            .expect("it is there");
            let expected: &[&str] = if path == "gone.ini" {
                &["a.ini", "gone.ini"]
            } else {
                &["a.ini"]
            };
            assert_eq!(asked, expected);
            assert_eq!(file.trace(Vec::new())[0].1.line, Some(1), "{path}");
        }
        assert!(IniFile::read("a.ini", |_| None).is_none());
    }

    proptest! {
        #[test]
        fn garbage_ends_too(text in "([a-z ]|include a|\\(p[0-9]?\\)?|\n){0,60}") {
            let file = IniFile::read("a", |name| (name == "a").then(|| text.clone().into_bytes()));
            let file = file.expect("it is there");
            prop_assert_eq!(file.text.lines().count(), file.origins.len());
        }
    }
}

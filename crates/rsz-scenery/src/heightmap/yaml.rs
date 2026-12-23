// SPDX-License-Identifier: MPL-2.0
//! A YAML text as a tree, with limits. Anchors are refused: no terrain needs them, and a few lines of them can stand for more than
//! any memory holds.

use rsz_text::{Diagnostics, Location, Severity};
use yaml_rust2::parser::{Event, Parser};

const MOST_DEPTH: usize = 16;
const MOST_NODES: usize = 20_000_000;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Value {
    Text(String),
    List(Vec<Node>),
    Map(Vec<(String, Node)>),
}

/// A value and the line it begins in.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Node {
    pub line: u32,
    pub value: Value,
}

/// What reads the values, and tells of those which aren't what they should be.
pub(super) struct Teller<'d> {
    pub file: &'d str,
    pub diagnostics: &'d Diagnostics,
}

impl Teller<'_> {
    pub fn warn(&self, line: u32, message: String) {
        let at = Location::new(self.file, line);
        self.diagnostics.report(Severity::Warning, at, message);
    }

    pub fn info(&self, line: u32, message: &str) {
        let at = Location::new(self.file, line);
        self.diagnostics.report(Severity::Info, at, message);
    }
}

/// Reads the text. A fault is told and gives nothing.
pub(super) fn parse(text: &str, teller: &Teller<'_>) -> Option<Node> {
    let mut parser = Parser::new_from_str(text);
    let mut nodes = 0;
    // the maps and the lists being read, each with the key it goes to
    let mut open: Vec<(Option<String>, Node)> = Vec::new();
    // the key read last, for the value after it
    let mut key: Option<String> = None;
    loop {
        let (event, mark) = match parser.next_token() {
            Ok(event) => event,
            Err(error) => {
                teller.fail(error.marker().line() as u32, error.info());
                return None;
            }
        };
        let line = mark.line() as u32;
        let done = match event {
            Event::Scalar(text, ..) => {
                let in_map = matches!(
                    open.last(),
                    Some((
                        _,
                        Node {
                            value: Value::Map(_),
                            ..
                        }
                    ))
                );
                if in_map && key.is_none() {
                    key = Some(text);
                    continue;
                }
                Node {
                    line,
                    value: Value::Text(text),
                }
            }
            Event::SequenceStart(..) | Event::MappingStart(..) => {
                let list = matches!(event, Event::SequenceStart(..));
                let in_map = matches!(
                    open.last(),
                    Some((
                        _,
                        Node {
                            value: Value::Map(_),
                            ..
                        }
                    ))
                );
                if open.len() >= MOST_DEPTH || (in_map && key.is_none()) {
                    teller.fail(line, "the lists and the maps are too deep inside of each other");
                    return None;
                }
                let value = if list {
                    Value::List(Vec::new())
                } else {
                    Value::Map(Vec::new())
                };
                open.push((key.take(), Node { line, value }));
                continue;
            }
            Event::SequenceEnd | Event::MappingEnd => {
                let (its_key, node) = open.pop()?;
                key = its_key;
                node
            }
            Event::Alias(_) => {
                teller.fail(line, "anchors aren't read here");
                return None;
            }
            Event::StreamEnd | Event::DocumentEnd => return None,
            _ => continue,
        };
        nodes += 1;
        if nodes > MOST_NODES {
            teller.fail(line, "there is too much in it");
            return None;
        }
        match open.last_mut() {
            None => return Some(done),
            Some((
                _,
                Node {
                    value: Value::List(list),
                    ..
                },
            )) => list.push(done),
            Some((
                _,
                Node {
                    value: Value::Map(map),
                    ..
                },
            )) => map.push((key.take().unwrap_or_default(), done)),
            Some(_) => return None,
        }
    }
}

impl Teller<'_> {
    fn fail(&self, line: u32, message: &str) {
        let at = Location::new(self.file, line);
        self.diagnostics.report(Severity::Error, at, message);
    }
}

impl Node {
    /// The value of a key in a map.
    pub fn get(&self, key: &str) -> Option<&Node> {
        let Value::Map(map) = &self.value else {
            return None;
        };
        map.iter().find(|(known, _)| known == key).map(|(_, node)| node)
    }

    /// The members of a list; none of anything else.
    pub fn list(&self) -> &[Node] {
        match &self.value {
            Value::List(list) => list,
            _ => &[],
        }
    }

    /// The members of the list a key has.
    pub fn list_of(&self, key: &str) -> &[Node] {
        self.get(key).map_or(&[], Node::list)
    }

    pub fn text(&self) -> Option<&str> {
        match &self.value {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The text a key has, if it isn't empty.
    pub fn text_of(&self, key: &str) -> Option<String> {
        let text = self.get(key)?.text()?;
        (!text.is_empty()).then(|| text.to_owned())
    }

    pub fn number(&self, teller: &Teller<'_>) -> Option<f64> {
        let text = self.text().unwrap_or_default();
        let number = text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite());
        if number.is_none() {
            teller.warn(
                self.line,
                format!("expected a number, found \"{}\"", crate::input::shown(text)),
            );
        }
        number
    }

    /// The number a key has. One which is none is told and left out.
    pub fn number_of(&self, key: &str, teller: &Teller<'_>) -> Option<f64> {
        self.get(key)?.number(teller)
    }

    /// The numbers of a list, if there are so many.
    pub fn numbers<const N: usize>(&self, teller: &Teller<'_>) -> Option<[f64; N]> {
        let list = self.list().first_chunk::<N>()?;
        let mut numbers = [0.0; N];
        for (number, node) in numbers.iter_mut().zip(list) {
            *number = node.number(teller)?;
        }
        Some(numbers)
    }

    pub fn flag_of(&self, key: &str, teller: &Teller<'_>) -> Option<bool> {
        let node = self.get(key)?;
        let text = node.text().unwrap_or_default().to_ascii_lowercase();
        match text.as_str() {
            "true" | "yes" | "on" | "y" => Some(true),
            "false" | "no" | "off" | "n" => Some(false),
            _ => {
                teller.warn(
                    node.line,
                    format!("expected yes or no, found \"{}\"", crate::input::shown(&text)),
                );
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn read(text: &str) -> (Option<Node>, Vec<String>) {
        let diagnostics = Diagnostics::default();
        let teller = Teller {
            file: "t.yaml",
            diagnostics: &diagnostics,
        };
        let node = parse(text, &teller);
        (node, diagnostics.list().iter().map(ToString::to_string).collect())
    }

    #[test]
    fn a_text_becomes_a_tree() {
        let (node, faults) = read("# note\na: 1\nb:\n  - x\n  - {c: [2, 3.5], d: \"@e\"}\nf: no\n");
        let node = node.unwrap();
        assert_eq!(faults, [""; 0]);
        let diagnostics = Diagnostics::default();
        let teller = Teller {
            file: "",
            diagnostics: &diagnostics,
        };
        assert_eq!(node.number_of("a", &teller), Some(1.0));
        let list = node.list_of("b");
        assert_eq!((list[0].text(), list[1].line), (Some("x"), 5));
        assert_eq!(list[1].get("c").unwrap().numbers(&teller), Some([2.0, 3.5]));
        assert_eq!(list[1].get("c").unwrap().numbers::<3>(&teller), None);
        assert_eq!(list[1].text_of("d").as_deref(), Some("@e"));
        assert_eq!(node.flag_of("f", &teller), Some(false));
        assert!(diagnostics.is_empty());
        assert_eq!(list[1].number_of("d", &teller), None);
        assert_eq!(diagnostics.list()[0].at.line, 5);
    }

    #[test]
    fn what_could_grow_without_end_is_refused() {
        let (node, faults) = read("a: &x [1, 2]\nb: [*x, *x]");
        assert!(node.is_none() && faults[0].contains("anchors"), "{faults:?}");
        let (node, faults) = read(&"[".repeat(100));
        assert!(node.is_none() && faults[0].contains("too deep"), "{faults:?}");
        let (node, faults) = read("a: [1, 2");
        assert!(node.is_none() && faults.len() == 1, "{faults:?}");
        assert_eq!(read("").0, None);
    }

    proptest! {
        #[test]
        fn no_text_does_harm(text in "[\\-a-c:0-9 \n\\[\\]{},\"'#&*|>?!%]{0,80}") {
            read(&text);
        }
    }
}

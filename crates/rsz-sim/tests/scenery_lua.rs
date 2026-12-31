// SPDX-License-Identifier: MPL-2.0
//! The examples of `docs/SCENERY-LUA.md`: each runs alone on the small station of that document, and prints what it says.

mod common;
#[path = "common/yard.rs"]
mod station;

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use rsz_sim::{FRAME, Rules, Simulation};
use station::{told, yard};

const DOCUMENT: &str = include_str!("../../../docs/SCENERY-LUA.md");
/// What an example prints is waited for so long \[s\].
const LONGEST: f64 = 24.0;
/// And after it for more it shouldn't print; one which prints nothing runs only for this.
const AFTER: f64 = 2.5;

/// An example of a function.
#[derive(Default)]
struct Example {
    /// The function, as `eu07.cell.get`.
    function: String,
    /// The line it begins at.
    line: usize,
    /// What the scenery needs for it.
    more: String,
    code: String,
}

impl Example {
    /// What it says it prints.
    fn expected(&self) -> Vec<&str> {
        let comments = self.code.lines().filter_map(|line| line.split_once("--> "));
        comments.map(|(_, text)| text).collect()
    }
}

fn examples() -> Vec<Example> {
    let (mut examples, mut next) = (Vec::new(), Example::default());
    let mut function = String::new();
    let mut block: Option<&str> = None;
    for (line, text) in (1..).zip(DOCUMENT.lines()) {
        match (block, text.strip_prefix("```")) {
            (None, Some(kind)) => {
                block = Some(kind);
                next.line = line;
            }
            (Some("lua"), Some(_)) => {
                next.function.clone_from(&function);
                examples.push(std::mem::take(&mut next));
                block = None;
            }
            (Some(_), Some(_)) => block = None,
            (Some("lua"), None) => next.code = std::mem::take(&mut next.code) + text + "\n",
            (Some("scenery"), None) => next.more = std::mem::take(&mut next.more) + text + "\n",
            (Some(_), None) => {}
            (None, None) => {
                if let Some(name) = text.strip_prefix("### `") {
                    name.split('(')
                        .next()
                        .unwrap_or_default()
                        .clone_into(&mut function);
                }
            }
        }
    }
    examples
}

/// Runs an example. What is wrong with it, or nothing.
fn try_out(example: &Example) -> String {
    let content = yard(&format!("line{}", example.line), &example.more, &[&example.code]);
    let rules = Rules {
        threads: Some(1),
        ..Rules::default()
    };
    let mut simulation = Simulation::new(&content, rules);
    // the order within a step isn't what the examples are about
    let mut expected = example.expected();
    expected.sort_unstable();
    let mut printed = Vec::new();
    let mut left = LONGEST;
    while left > 0.0 {
        let (lines, errors) = told(&mut simulation);
        // a text of several lines is several of them here
        printed.extend(lines.iter().flat_map(|line| line.lines()).map(str::to_owned));
        printed.extend(errors.iter().map(|error| format!("error: {error}")));
        if printed.len() >= expected.len() {
            left = left.min(AFTER);
        }
        simulation.step();
        left -= FRAME;
    }
    let mut sorted = printed.clone();
    sorted.sort_unstable();
    if sorted == expected {
        return String::new();
    }
    format!(
        "docs/SCENERY-LUA.md:{} {} printed\n    {}\n",
        example.line,
        example.function,
        printed.join("\n    ")
    )
}

#[test]
fn every_example_of_the_document_does_what_it_says() {
    let examples = examples();
    let only = std::env::var("RSZ_LUA_EXAMPLE").ok();
    let (next, wrong) = (AtomicUsize::new(0), Mutex::new(String::new()));
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some(example) = examples.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if only.as_ref().is_none_or(|only| example.function.contains(only)) {
                        let problem = try_out(example);
                        let _ = write!(wrong.lock().expect("no other test died"), "{problem}");
                    }
                }
            });
        }
    });
    let wrong = wrong.into_inner().expect("no test died");
    assert!(wrong.is_empty(), "\n{wrong}");
}

#[test]
fn every_function_has_an_example() {
    let walk = "local function walk(path, value)
            for name, inner in pairs(value) do
                if type(inner) == 'table' then walk(path .. '.' .. name, inner) else print(path .. '.' .. name) end
            end
        end
        walk('eu07', eu07)";
    let content = yard("walk", "", &[walk]);
    let mut simulation = Simulation::new(&content, Rules::default());
    let (lines, errors) = told(&mut simulation);
    assert_eq!(errors, [""; 0]);
    let there: BTreeSet<String> = lines.into_iter().collect();
    assert!(there.len() > 100, "{there:?}");

    let examples = examples();
    let called = |function: &str| {
        let is_call = |example: &&Example| {
            let mut places = example.code.match_indices(function);
            // the whole name, not the beginning of a longer one
            example.function == function
                && places.any(|(at, _)| {
                    let after = example.code[at + function.len()..].chars().next();
                    after.is_none_or(|next| !next.is_alphanumeric() && next != '_')
                })
        };
        examples.iter().any(|example| is_call(&example))
    };
    let without: Vec<_> = there.iter().filter(|function| !called(function)).collect();
    assert!(without.is_empty(), "without an example: {without:?}");
    let described: BTreeSet<_> = examples.iter().map(|example| example.function.clone()).collect();
    let gone: Vec<_> = described.difference(&there).collect();
    assert!(gone.is_empty(), "described, but not there: {gone:?}");
}

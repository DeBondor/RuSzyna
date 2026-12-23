// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/application.cpp
//! What the loads weigh. What a vehicle takes is in [`crate::fiz::Load`], and how it looks in [`crate::mmd::Models::load_models`].

use std::collections::BTreeMap;
use std::io;

use rsz_text::{Breaks, Case, Diagnostics, Files, Reader, Severity};

/// Where the weights are in the game.
pub const LOAD_WEIGHTS_FILE: &str = "data/load_weights.txt";

/// The weight of a unit of a load which has none [kg].
pub const DEFAULT_LOAD_WEIGHT: f32 = 1000.0;

/// How many loads there may be.
const MAX_LOADS: usize = 100_000;

/// Reads the weights of a unit of each load [kg] by its name in lower case, from a block `{ name: weight ... }`. The first one
/// counts of a load given twice. A load counted in tonnes needs none.
pub fn read_load_weights(
    files: &dyn Files,
    name: &str,
    diagnostics: &Diagnostics,
) -> io::Result<BTreeMap<String, f32>> {
    let mut reader = Reader::open(files, "", name, diagnostics)?;
    let mut weights = BTreeMap::new();
    let token = |reader: &mut Reader| {
        let token = reader.token_with(&Breaks::WORDS, Case::Lower)?;
        Some(token.text.to_owned())
    };
    match token(&mut reader).as_deref() {
        Some("{") => {}
        Some(_) => {
            reader.report(Severity::Error, "expected `{` before the weights");
            return Ok(weights);
        }
        None => return Ok(weights),
    }
    loop {
        let Some(key) = token(&mut reader) else {
            reader.report(
                Severity::Warning,
                "expected `}` after the weights, but the text ends here",
            );
            break;
        };
        if key == "}" {
            break;
        }
        let Some(load) = key.strip_suffix(':').filter(|load| !load.is_empty()) else {
            reader.report(
                Severity::Error,
                format!("expected the name of a load and `:`, found `{key}`; passed over"),
            );
            continue;
        };
        let weight = reader
            .read::<f32>("the weight of a unit of the load")
            .unwrap_or_default();
        if !weight.is_finite() || weight < 0.0 {
            reader.report(
                Severity::Error,
                format!("`{load}` can't weigh {weight} kg; it is left out"),
            );
        } else if weights.len() < MAX_LOADS {
            weights.entry(load.to_owned()).or_insert(weight);
        }
    }
    Ok(weights)
}

#[cfg(test)]
#[allow(clippy::float_cmp)] // the numbers are those of the text
mod tests {
    use proptest::prelude::*;
    use rsz_text::MemoryFiles;

    use super::*;

    fn read(text: &str) -> (BTreeMap<String, f32>, usize) {
        let mut files = MemoryFiles::default();
        files.insert(LOAD_WEIGHTS_FILE, text);
        let diagnostics = Diagnostics::default();
        (
            read_load_weights(&files, LOAD_WEIGHTS_FILE, &diagnostics).unwrap(),
            diagnostics.len(),
        )
    }

    #[test]
    fn the_block_gives_the_weights() {
        let (weights, faults) = read("{\n\tPeople: 80 // each\n crates: 2.5\n people: 90\n}\nafter: 5");
        assert_eq!(faults, 0);
        assert_eq!(
            weights,
            BTreeMap::from([("crates".to_owned(), 2.5), ("people".to_owned(), 80.0)])
        );
    }

    #[test]
    fn faults_are_told_and_the_rest_is_read() {
        let (weights, faults) = read("{ a: 1 b c: -5 d: 4");
        assert_eq!(faults, 3);
        assert_eq!(
            weights,
            BTreeMap::from([("a".to_owned(), 1.0), ("d".to_owned(), 4.0)])
        );
        assert_eq!(read("a: 1"), (BTreeMap::new(), 1));
        assert_eq!(read(""), (BTreeMap::new(), 0));
    }

    proptest! {
        #[test]
        fn garbage_does_no_harm(text in "([a:{} \n0-9.-]|nan|1e99|include|end){0,60}") {
            read(&text);
        }
    }
}

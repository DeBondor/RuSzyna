// SPDX-License-Identifier: MPL-2.0
//! The crate against the C++ of MaSzyna: the files of `tests/reference` hold what its code printed over runs of a random
//! track, driver and train, which `runs.rs` makes again.

#[path = "reference/runs.rs"]
mod runs;

use runs::{Line, Token, parsed};

/// The same words, the numbers within a billionth: `pow` isn't the same to the last bit everywhere.
fn check<'a>(reference: &mut impl Iterator<Item = &'a str>, line: &Line) {
    let text = reference.next().expect("a line of the reference");
    let expected = parsed(text);
    assert_eq!(line.tokens.len(), expected.len(), "\n{text}\n{:?}", line.tokens);
    for (at, (now, then)) in line.tokens.iter().zip(&expected).enumerate() {
        let same = match (now, then) {
            (Token::Number(now), Token::Number(then)) => (now - then).abs() <= 1e-9 * (1.0 + then.abs()),
            _ => now == then,
        };
        assert!(same, "the word {at} is {now:?}, not {then:?}, of\n{text}");
    }
}

#[test]
fn the_unit_on_board_runs_as_that_of_maszyna() {
    let mut reference = include_str!("reference/onboard.txt").lines();
    for seed in 0..24 {
        runs::onboard(seed, 4000, 250, |line| check(&mut reference, &line));
    }
    assert_eq!(reference.next(), None);
}

#[test]
fn the_braking_curves_are_those_of_maszyna() {
    let mut reference = include_str!("reference/curves.txt").lines();
    for seed in 0..30 {
        runs::curves(seed, |line| check(&mut reference, &line));
    }
    assert_eq!(reference.next(), None);
}

#[test]
fn the_security_system_runs_as_that_of_maszyna() {
    let mut reference = include_str!("reference/security.txt").lines();
    for seed in 0..20 {
        runs::security(seed, 2000, 100, |line| check(&mut reference, &line));
    }
    assert_eq!(reference.next(), None);
}

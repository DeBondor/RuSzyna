// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_catenary_tensioner_solve_characterisation.cpp
//! The tensioning devices of the original's own tests, with what its solver made of them (`golden/devices.txt`), and the reading of their
//! catalogue.

use std::fmt::Write;
use std::path::Path;

use proptest::prelude::*;
use rsz_core::glam::DVec3;

use super::super::tensioner::{Depth, Devices, Input, Tensioned, solve};

pub const DEVICES: &str = include_str!("golden/devices.txt");

fn numbers(values: &[f64]) -> String {
    let text = |value: &f64| match format!("{value:.6}") {
        zero if zero == "-0.000000" => " 0.000000".to_owned(),
        text => format!(" {text}"),
    };
    values.iter().map(text).collect()
}

fn dump(good: bool, made: &Tensioned, whole: bool) -> String {
    let mut text = format!("solved={}\n", u8::from(good));
    if !good {
        return text + "end\n";
    }
    let [[a, b], [c, d]] = made.turns;
    let lifted = [
        made.b,
        made.s,
        made.stack_height,
        made.height,
        made.lever_tilt,
        a,
        b,
        c,
        d,
    ];
    let pull = [
        made.weights as f64,
        made.tension,
        made.nominal_tension,
        made.shortening,
    ];
    let rest = [made.tensions[0], made.tensions[1], f64::from(made.grounded)];
    let _ = writeln!(
        text,
        "figures{}{}{}",
        numbers(&lifted),
        numbers(&pull),
        numbers(&rest)
    );
    text.push_str("ends");
    let ends = [made.messenger_end, made.messenger2_end].map(Option::unwrap_or_default);
    for end in ends.iter().chain(&made.contact_ends) {
        text.push_str(&numbers(&end.to_array()));
    }
    text.push('\n');
    for hinge in &made.hinges {
        let _ = writeln!(text, "hinge {}{}", hinge.group, numbers(&hinge.at.to_array()));
    }
    let mut sums = [0.0; 2];
    for (index, part) in made.parts.iter().enumerate() {
        if whole {
            let at = numbers(&part.position) + &numbers(&part.rotation);
            let _ = writeln!(text, "part {} {}{at}", part.role, part.part);
        } else {
            let _ = write!(text, "{}={} ", part.role, part.part);
        }
        let weighed = |values: &[f64]| {
            let each = values
                .iter()
                .enumerate()
                .map(|(at, value)| (at + 1) as f64 * value);
            each.sum::<f64>() * (1 + (index + 1) % 7) as f64
        };
        sums = [
            sums[0] + weighed(&part.position),
            sums[1] + weighed(&part.rotation),
        ];
    }
    let _ = writeln!(text, "\nsums{}", numbers(&sums));
    for rope in [&made.rope, &made.rope2] {
        let each = rope.iter().enumerate();
        let sum: f64 = each
            .map(|(at, point)| (1 + (at + 1) % 5) as f64 * (point.x + 2.0 * point.y + 3.0 * point.z))
            .sum();
        let _ = writeln!(text, "rope {}{}", rope.len(), numbers(&[sum]));
    }
    let _ = writeln!(text, "warnings {}", made.warnings.len());
    text
}

/// A case is the name of the device and what differs from the usual input.
fn run(devices: &Devices, case: &str, whole: bool) -> String {
    let mut words = case.split_whitespace();
    let name = words.next().unwrap();
    let mut input = Input::default();
    while let Some(key) = words.next() {
        let mut word = || words.next().unwrap();
        macro_rules! number {
            () => {
                word().parse().unwrap()
            };
        }
        match key {
            "code" => input.code = number!(),
            "contacts" => input.contacts = number!(),
            "messengers" => input.messengers = number!(),
            "temperature" => input.temperature = number!(),
            "distance" => input.distance = number!(),
            "elongation" => input.elongation = number!(),
            "missing" => input.missing = number!(),
            "stiffness" => input.stiffness = [number!(), number!()],
            "load" => input.load = number!(),
            "span" => input.span = number!(),
            "colour" => input.colours[0] = word().to_owned(),
            "top" => input.colours[1] = word().to_owned(),
            "old_fittings" => input.old_fittings = true,
            "old" => input.old = [word() == "1", word() == "1"],
            "beam" => input.beam = Some(number!()),
            "safety_up" => input.safety_up = true,
            "old_guide" => input.old_guide = true,
            "aim" => {
                let [x, y, rope, wires] = [number!(), number!(), number!(), number!()];
                input.aim = Some([DVec3::new(x, y, rope), DVec3::new(x, y, wires)]);
            }
            "height" => input.height = number!(),
            "rope_height" => input.rope_height = number!(),
            "shift" => input.shift = number!(),
            "slack" => input.slack = true,
            "messenger_only" => input.messenger_only = true,
            "pole" => input.pole = word().to_owned(),
            "depth" => {
                // the pole of the original's tests gets thinner all the way up
                let line: [f64; 2] = [number!(), number!()];
                input.depth = Depth {
                    at: line,
                    top: f64::MAX,
                    half: None,
                };
            }
            "turn" => input.turn = number!(),
            _ => panic!("{key}"),
        }
    }
    let (good, made) = devices
        .device(name)
        .map_or_else(Default::default, |device| solve(devices, device, &input));
    dump(good, &made, whole)
}

fn same(ours: &str, theirs: &str) -> bool {
    let (ours, theirs) = (ours.split_whitespace(), theirs.split_whitespace());
    ours.clone().count() == theirs.clone().count()
        && ours.zip(theirs).all(
            |(ours, theirs)| match (ours.parse::<f64>(), theirs.parse::<f64>()) {
                (Ok(ours), Ok(theirs)) => (ours - theirs).abs() <= 2e-5_f64.max(theirs.abs() * 1e-8),
                _ => ours == theirs,
            },
        )
}

/// Cases and results, one after another. Returns how many there were and those which differ.
fn compare(devices: &Devices, cases: &str, whole: bool) -> (usize, Vec<String>) {
    let (mut count, mut wrong) = (0, Vec::new());
    for block in cases.split("== ").skip(1) {
        let (case, theirs) = block.split_once('\n').unwrap();
        count += 1;
        let ours = run(devices, case, whole);
        if !same(&ours, theirs) {
            let lines = ours.lines().zip(theirs.lines());
            let first = lines.filter(|(ours, theirs)| !same(ours, theirs)).take(2);
            let first: Vec<_> = first
                .map(|(ours, theirs)| format!("  ours   {ours}\n  theirs {theirs}"))
                .collect();
            wrong.push(format!("{case}\n{}", first.join("\n")));
        }
    }
    (count, wrong)
}

fn read(text: &str) -> Devices {
    let (mut devices, mut faults) = (Devices::default(), Vec::new());
    devices.parse(text, "catalogue", &mut faults);
    assert_eq!(faults, Vec::<String>::new());
    devices.add_halves();
    devices
}

#[test]
fn devices_are_those_of_the_original() {
    let (catalogue, cases) = DEVICES.split_once("====\n").unwrap();
    let (count, wrong) = compare(&read(catalogue), cases, false);
    assert_eq!(count, 43);
    assert!(
        wrong.is_empty(),
        "{} of {count} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// `RSZ_DEVICES` is what the solver of the original made of every device of the installation, for every type of line, in four ways.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn devices_of_an_installation_are_those_of_the_original() {
    let (Ok(folder), Ok(made)) = (std::env::var("RSZ_MASZYNA_DIR"), std::env::var("RSZ_DEVICES")) else {
        return;
    };
    let bytes = std::fs::read(Path::new(&folder).join("data/traction_tensioners.txt")).unwrap();
    let devices = read(&rsz_text::decode(&bytes));
    let (count, wrong) = compare(&devices, &std::fs::read_to_string(made).unwrap(), true);
    println!("{count} cases, {} differ", wrong.len());
    let some: Vec<_> = wrong.iter().take(12).cloned().collect();
    assert!(wrong.is_empty(), "{}", some.join("\n"));
}

#[test]
fn weights_stand_on_the_ground_when_it_is_hot() {
    let devices = read(DEVICES.split_once("====\n").unwrap().0);
    let device = devices.device("0461").unwrap();
    let at = |temperature| {
        solve(
            &devices,
            device,
            &Input {
                temperature,
                distance: 1000.0,
                ..Input::default()
            },
        )
        .1
    };
    let (cold, warm) = (at(0.0), at(20.0));
    // the weights go four times as far as the pulley
    assert!(((cold.s - warm.s) - 4.0 * (cold.b - warm.b)).abs() < 1e-9);
    assert!(!warm.grounded && warm.tension > 0.0);
    let hot = solve(
        &devices,
        device,
        &Input {
            elongation: 1.0,
            ..Input::default()
        },
    )
    .1;
    assert!(hot.grounded && hot.tension == 0.0 && (hot.s - -0.5).abs() < 1e-9);
}

proptest! {
    #[test]
    fn any_catalogue_is_read(
        lines in prop::collection::vec(
            prop::collection::vec(
                prop::sample::select(vec![
                    "table", "t", "row", "b", "s", "temperatures", "endtable", "device", "0461", "pulley", "p", "lever",
                    "kind", "fixed", "split", "type", "3", "stack", "w", "1e9", "-1", "0", "nan", "weight", "height",
                    "mass", "mount", "holder", "messenger", "contact", "old_guide", "rings", "rod", "count", "brackets",
                    "ring_brackets", "hole", "top", "guide", "ring", "frame", "owner", "enddevice", "formula", "base",
                    "safety", "safety_series", "series", "equalizer", "messenger_equalizer", "only", "pivot", "rise",
                    "beam", "second", "I", "~a@90", "@", "-",
                ]),
                0..9,
            ),
            0..40,
        ),
        pole in prop::sample::select(vec!["", "3", "w"]),
    ) {
        let text: String = lines.iter().map(|words| words.join(" ") + "\n").collect();
        let (mut devices, mut faults) = (Devices::default(), Vec::new());
        devices.parse(&text, "any", &mut faults);
        devices.add_halves();
        for device in &devices.devices {
            for old_guide in [false, true] {
                let input = Input { pole: pole.to_owned(), old_guide, ..Input::default() };
                let _ = solve(&devices, device, &input);
            }
        }
    }
}

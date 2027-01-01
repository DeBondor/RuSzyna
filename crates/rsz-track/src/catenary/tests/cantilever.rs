// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_catenary_cantilever_solve_characterisation.cpp
//! The brackets of the original's own tests, with what its solver made of them (`golden/brackets.txt`), and the reading of the catalogue.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;

use proptest::prelude::*;
use rsz_core::glam::DVec3;

use super::super::cantilever::{Catalogue, Flat, Input, OnPole, Side, Solved, solve};
use super::super::cantilever::{share_consoles, share_umbrella};

const BRACKETS: &str = include_str!("golden/brackets.txt");

fn numbers(values: &[f64]) -> String {
    values
        .iter()
        .map(|value| format!("{value:.6}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn dump(good: bool, solved: &Solved) -> String {
    let mut text = format!("solved={good}\n");
    for placed in &solved.parts {
        let _ = writeln!(
            text,
            "  part {} {} model={} at=[ {} ] rotation=[ {} ] scale=[ {} ]",
            placed.role,
            placed.part,
            placed.model,
            numbers(&placed.position),
            numbers(&placed.rotation),
            numbers(&placed.scale)
        );
    }
    for (name, value) in &solved.values {
        let _ = writeln!(text, "  value {name} {value:.6}");
    }
    for warning in &solved.warnings {
        let _ = writeln!(text, "  warning {warning}");
    }
    text
}

/// The original also notes where the wire of each arm of a set is, for its editor only: the place of the arm itself.
fn without_editor_notes(text: &str) -> String {
    let notes = |line: &&str| {
        let name = line
            .trim_start()
            .strip_prefix("value ")
            .and_then(|rest| rest.split(' ').next());
        name.is_some_and(|name| {
            [".wire.x", ".wire.y", ".wire.z"]
                .iter()
                .any(|end| name.ends_with(end))
        })
    };
    text.lines()
        .filter(|line| !notes(line))
        .fold(String::new(), |text, line| text + line + "\n")
}

/// The same words, and the same numbers to two micrometres: the last bits of the sines differ between the compilers.
fn same(ours: &str, theirs: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        text.replace('[', "[ ")
            .replace(']', " ]")
            .split_whitespace()
            .map(str::to_owned)
            .collect()
    };
    let (ours, theirs) = (words(ours), words(theirs));
    let equal = |(a, b): (&String, &String)| {
        a == b
            || a.parse::<f64>()
                .ok()
                .zip(b.parse::<f64>().ok())
                .is_some_and(|(a, b)| (a - b).abs() < 2e-6)
    };
    ours.len() == theirs.len() && ours.iter().zip(&theirs).all(equal)
}

fn number(word: &str) -> f64 {
    word.parse().unwrap_or_else(|_| panic!("a number, not {word}"))
}

const MOUNTS: [&str; 4] = ["stay", "strut", "steady", "upper"];

fn mount_named(name: &str) -> &'static str {
    MOUNTS.into_iter().find(|mount| *mount == name).unwrap()
}

#[test]
fn brackets_are_those_of_the_original() {
    let (parts, cases) = BRACKETS.split_once('\n').unwrap();
    let parts = parts.strip_prefix("parts ").unwrap();
    let mut different = Vec::new();
    let mut count = 0;
    for case in cases.split("== ").filter(|case| case.contains("\ntext ")) {
        count += 1;
        let (given, expected) = case.split_once("expect\n").unwrap();
        let mut lines = given.lines();
        let name = lines.next().unwrap();
        let text = lines.next().unwrap().strip_prefix("text ").unwrap();
        let mut catalogue = Catalogue::default();
        catalogue.add(&format!("{parts} {text}"), "test", &mut Vec::new());
        let (&key, _) = catalogue.schemes.iter().next().unwrap();
        let scheme = &catalogue.schemes[&key];

        let (mut input, mut pole) = (Vec::new(), None);
        let (mut overrides, mut points, mut side) = (BTreeMap::new(), Vec::new(), Side::default());
        for line in lines {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words[0] {
                "input" => input = words[1..].iter().map(|word| number(word)).collect(),
                "pole" => pole = Some(words[1..].to_vec()),
                "override" => {
                    let value = words.get(2).copied().unwrap_or_default();
                    overrides.insert(words[1].to_owned(), value.to_owned());
                }
                "point" => {
                    let name: &'static str = words[1].to_owned().leak();
                    points.push((name, Flat::new(number(words[2]), number(words[3]))));
                }
                "side" => {
                    (side.pole, side.spread, side.console_parts) =
                        (words[1] == "1", words[2] == "1", words[4] == "1");
                    side.console_x = number(words[3]);
                    (side.turn, side.lean) = (number(words[5]), number(words[6]));
                }
                "shared" => drop(side.shared.insert(mount_named(words[1]), number(words[2]))),
                "nuts" => drop(side.nuts.insert(mount_named(words[1]))),
                other => panic!("{other}"),
            }
        }
        let (good, solved) = if let Some(pole) = pole {
            let task = OnPole {
                scheme,
                pole: &catalogue.poles[pole[0]],
                distance: number(pole[1]),
                rail_head: number(pole[2]),
                messenger: Flat::new(number(pole[3]), number(pole[4])),
                overrides: &overrides,
                side: &side,
            };
            task.solve(&catalogue)
        } else {
            let at = |index: usize| Flat::new(input[index * 2], input[index * 2 + 1]);
            let input = Input {
                stay_mount: at(0),
                strut_mount: at(1),
                steady_mount: at(2),
                messenger: at(3),
                overrides: &overrides,
                points,
            };
            solve(&catalogue, scheme, &input)
        };
        let ours = dump(good, &solved);
        if !same(&ours, &without_editor_notes(expected)) {
            different.push(format!("== {name}\n{ours}-- in the original\n{expected}"));
        }
    }
    assert_eq!(count, 174);
    assert!(
        different.is_empty(),
        "{} of {count}:\n{}",
        different.len(),
        different.join("\n")
    );
}

/// Every card of an installation on poles of every type, beside what the original made of them: `RSZ_BRACKETS` is the file the
/// original's solver wrote, `RSZ_MASZYNA_DIR` the installation.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn cards_of_an_installation() {
    let root = std::env::var("RSZ_MASZYNA_DIR").unwrap();
    let mut files = rsz_text::MemoryFiles::default();
    for name in ["data/traction_cantilevers.txt", "data/traction_supports.txt"] {
        files.insert(name, std::fs::read(Path::new(&root).join(name)).unwrap());
    }
    let started = std::time::Instant::now();
    let (catalogue, faults) = Catalogue::read(&files, "data/");
    println!("read in {:?}, {} faults", started.elapsed(), faults.len());
    assert!(faults.is_empty(), "{faults:?}");
    let original = std::env::var("RSZ_BRACKETS")
        .ok()
        .map(|path| std::fs::read_to_string(path).unwrap());
    let mut original = original.as_deref().map(|text| text.split("== ").skip(1));
    let (mut count, mut good, mut different) = (0, 0, Vec::new());
    let mut spent = std::time::Duration::ZERO;
    let none = BTreeMap::new();
    for (name, pole) in catalogue
        .poles
        .iter()
        .filter(|(_, pole)| !pole.strut.is_empty() && !pole.stay.is_empty())
    {
        for scheme in catalogue.schemes.values() {
            count += 1;
            if count % 7 != 0 {
                continue;
            }
            let k = count / 7;
            let rail_head = -5.0 - 0.1 * f64::from(k % 9);
            let reach = scheme.reach[0] + (scheme.reach[1] - scheme.reach[0]) * 0.1 * f64::from(k % 11);
            let side = Side {
                turn: if k % 3 == 0 { 3.0 } else { 0.0 },
                lean: if k % 4 == 0 { 1.0 } else { 0.0 },
                ..Side::default()
            };
            let task = OnPole {
                scheme,
                pole,
                distance: reach + 0.5 * pole.depth(1.0 - rail_head),
                rail_head,
                messenger: Flat::new(
                    0.02 * f64::from(k % 5),
                    scheme.height - 0.1 + 0.05 * f64::from(k % 6),
                ),
                overrides: &none,
                side: &side,
            };
            let started = std::time::Instant::now();
            let (solved_it, solved) = task.solve(&catalogue);
            spent += started.elapsed();
            good += i32::from(solved_it);
            let Some(theirs) = original.as_mut().map(|original| original.next().unwrap()) else {
                continue;
            };
            let (head, rest) = theirs.split_once('\n').unwrap();
            let (flag, rest) = rest.split_once('\n').unwrap();
            let ours = dump(solved_it, &solved);
            let theirs = without_editor_notes(&format!("{}\n{rest}", flag.split(' ').next().unwrap()));
            if !same(&ours, &theirs) {
                different.push(format!("== {name} {}\n{ours}-- {head}\n{theirs}", scheme.card));
            }
        }
    }
    println!("{} brackets, {good} put together, {spent:?}", count / 7);
    assert!(
        different.is_empty(),
        "{}:\n{}",
        different.len(),
        different[..different.len().min(4)].join("\n")
    );
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

const SMALL: &str = "
    part tube kind strut length 3.1 endpart
    rules stay_gap 0.1 0.2 0.3 endrules // with a word after it
    part tube kind strut length 9 endpart
    part odd colour red endpart
    scheme 111 2 reach 1 2 height 1.5 mount stay 1.9 mount strut 0.3 assembly a role strut tube endscheme
    assembly a repeat 3 wire point x strut_mount@1 endrepeat endassembly
    assembly b repeat 3 wire endassembly
    lpn skipped model x wire 0 0 0 pole 1 endlpn
    pole P top 8 length 8 depth 0.2 0.4 mount_max 7.5 strut M stay M foundation a\\b endpole
    mount M axis -0.1 0 twin N endmount
    mast L model bramka length 0.6 height 9 mount 8 9 offset 0.2 strut M stay M semi 4 drop X endmast
    beam B model belka span 12 drop X,Y endbeam";

fn small() -> (Catalogue, Vec<String>) {
    let (mut catalogue, mut faults) = (Catalogue::default(), Vec::new());
    catalogue.add(SMALL, "small", &mut faults);
    catalogue.check(&mut faults);
    (catalogue, faults)
}

#[test]
fn a_catalogue_keeps_what_is_right() {
    let (catalogue, faults) = small();
    assert_eq!(catalogue.parts.len(), 1);
    assert_eq!(catalogue.parts["tube"].length, 3.1);
    assert_eq!(catalogue.rules.stay_gap, [0.1, 0.2, 0.3]);
    assert_eq!(catalogue.assemblies.len(), 1);
    assert_eq!(catalogue.assemblies["a"][0].end, 3);
    assert_eq!(catalogue.poles["P"].foundation, "a/b");
    assert!(near(catalogue.poles["P"].depth(4.0), 0.3));
    // the leg of a portal with mounts carries brackets, and one with a beam in its model is a beam too
    assert!(catalogue.poles["L"].gantry);
    assert!(near(catalogue.poles["L"].mount_max, 7.85));
    assert!(catalogue.beams["L"].semi);
    assert!(catalogue.same_drop("X", "Y") && !catalogue.same_drop("X", "Z"));
    let said = faults.join("\n");
    for word in [
        "defined more than once",
        "unknown keyword \"colour\"",
        "\"repeat\" without",
    ] {
        assert!(said.contains(word), "{word}: {said}");
    }
    assert_eq!(faults.len(), 3, "{said}");
}

#[test]
fn a_lifted_pole_takes_its_mounts_along() {
    let (catalogue, _) = small();
    let pole = catalogue.poles["P"].clone().lifted(0.5);
    assert_eq!((pole.top, pole.mount_max, pole.lift), (8.5, 8.0, 0.5));
    // a leg stays where its portal is
    assert_eq!(catalogue.poles["L"].clone().lifted(0.5).top, 9.0);
}

#[test]
fn brackets_of_a_pole_share_mounts() {
    let (catalogue, _) = small();
    let pole = &catalogue.poles["P"];
    let solved = |stay: f64, strut: f64| Solved {
        values: [("mount.stay".to_owned(), stay), ("mount.strut".to_owned(), strut)].into(),
        ..Solved::default()
    };
    let (mut one, mut other) = (Side::default(), Side::default());
    share_umbrella(
        &catalogue,
        pole,
        &solved(7.0, 5.0),
        &solved(7.06, 5.3),
        [&mut one, &mut other],
    );
    assert!(one.shared.len() == 1 && near(one.shared["stay"], 7.03));
    assert!(one.nuts.is_empty() && other.nuts.contains("stay"));
    share_consoles(pole, &solved(7.6, 5.0), &solved(7.4, 5.3), [&mut one, &mut other]);
    assert!(near(one.shared["stay"], 7.5) && near(one.shared["strut"], 5.15));
    assert_eq!(one.shared, other.shared);
}

#[test]
fn a_part_stands_in_the_scenery_as_its_bracket_does() {
    let mut catalogue = Catalogue::default();
    let text =
        "part bar length 1 endpart assembly a line l strut_mount dir -1 0 place strut l@0 l -y endassembly
        scheme 1 1 assembly a role strut bar endscheme";
    catalogue.add(text, "test", &mut Vec::new());
    let overrides = BTreeMap::new();
    let input = Input {
        stay_mount: Flat::default(),
        strut_mount: Flat::new(3.0, 0.5),
        steady_mount: Flat::default(),
        messenger: Flat::new(0.0, 1.5),
        overrides: &overrides,
        points: Vec::new(),
    };
    let (good, solved) = solve(&catalogue, &catalogue.schemes[&(1, 1)], &input);
    assert!(good);
    // the support is to the east: so is the mount, and the part goes back from there
    let placed = solved.parts[0].in_scenery(std::f64::consts::FRAC_PI_2);
    assert!((placed.transform_point3(DVec3::ZERO) - DVec3::new(3.0, 0.5, 0.0)).length() < 1e-12);
    // -Y of the part is -Z of its model
    assert!((placed.transform_point3(-DVec3::Z) - DVec3::new(2.0, 0.5, 0.0)).length() < 1e-12);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    /// Whatever is cut out of a catalogue or put into it, it is read and solved without a stop.
    #[test]
    fn broken_catalogues_are_read(cuts in prop::collection::vec((0usize..3000, 0usize..3000), 1..8)) {
        let (parts, cases) = BRACKETS.split_once('\n').unwrap();
        let cases: Vec<&str> = cases.lines().filter_map(|line| line.strip_prefix("text ")).collect();
        let mut words: Vec<&str> = parts.split_whitespace().skip(1).collect();
        words.extend(cases[cuts[0].0 % cases.len()].split_whitespace());
        for (from, to) in cuts {
            let length = words.len();
            words.swap(length - 1 - from % length, length - 1 - to % length);
            words.remove(from % length);
        }
        let mut catalogue = Catalogue::default();
        catalogue.add(&words.join(" "), "test", &mut Vec::new());
        let (overrides, side) = (BTreeMap::new(), Side::default());
        for scheme in catalogue.schemes.values() {
            for pole in catalogue.poles.values() {
                let messenger = Flat::new(0.0, 1.4);
                let (distance, rail_head) = (3.2, -5.6);
                let task =
                    OnPole { scheme, pole, distance, rail_head, messenger, overrides: &overrides, side: &side };
                task.solve(&catalogue);
            }
        }
    }
}

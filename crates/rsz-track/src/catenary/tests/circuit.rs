// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_catenary_power_solve_characterisation.cpp,
// tests/unit/test_catenary_power_factor_characterisation.cpp, tests/unit/test_catenary_power_island_feed.cpp
use std::fmt::Write;

use super::{Mersenne, fnv};
use crate::catenary::circuit::{Breaker, Circuit, Feed, Resistances, Tripping};

const SEED: u64 = 1_469_598_103_934_665_603;

fn number(value: f64) -> String {
    // as `std::round`, half away from zero
    let rounded = (value * 1000.0).round() / 1000.0;
    format!("{:.3}", if rounded == 0.0 { 0.0 } else { rounded })
}

fn step(circuit: &mut Circuit, dt: f64, trace: &mut String) {
    circuit.solve(dt);
    for node in 0..circuit.nodes() {
        let _ = write!(trace, "{} ", number(circuit.voltage(node)));
    }
    for feed in circuit.feeds() {
        let _ = write!(
            trace,
            "[{} {} {} {} {} {}]",
            feed.breaker.open,
            feed.breaker.locked,
            feed.conducting,
            feed.breaker.trips,
            number(feed.current),
            number(feed.output)
        );
    }
    for breaker in circuit.breakers() {
        let _ = write!(
            trace,
            "<{} {} {} {} {} {}>",
            breaker.state.open,
            breaker.state.locked,
            breaker.shorted,
            breaker.state.trips,
            number(breaker.state.timer),
            number(breaker.current)
        );
    }
    trace.push('\n');
}

fn feed(node: usize, voltage: f64, internal: f64, recuperation: bool) -> Feed {
    Feed {
        name: format!("S{node}"),
        node,
        voltage,
        internal,
        recuperation,
        ..Feed::default()
    }
}

fn with_nodes(count: usize) -> Circuit {
    let mut circuit = Circuit::new(Resistances::default());
    for _ in 0..count {
        circuit.add_node();
    }
    circuit
}

fn hash(trace: &str) -> String {
    format!("{:016x}", fnv(trace, SEED))
}

#[test]
fn an_island_without_a_source_which_is_on_has_no_voltage() {
    let mut circuit = with_nodes(5);
    circuit.add_branch([0, 1], 0.1, None);
    circuit.add_branch([3, 4], 0.1, None);
    circuit.add_feed(feed(0, 3300.0, 0.05, false));
    circuit.add_feed(feed(3, 3300.0, 0.05, false));
    circuit.add_load(0, 200.0, 0.5);
    circuit.add_load(1, 300.0, 0.5);
    let mut trace = String::new();
    step(&mut circuit, 0.1, &mut trace);
    assert!(circuit.voltage(1) > 3000.0);
    assert_eq!(circuit.voltage(2), 0.0);
    circuit.feeds_mut()[0].breaker.open = true;
    circuit.feeds_mut()[0].tripping.reclose = 1.0e9;
    step(&mut circuit, 0.1, &mut trace);
    assert_eq!((circuit.voltage(0), circuit.voltage(1)), (0.0, 0.0));
    assert!(circuit.voltage(4) > 3000.0);
    assert_eq!(hash(&trace), "11641ac9df311b5b");
}

#[test]
fn rectifiers_and_a_source_which_takes_energy_back() {
    let mut circuit = with_nodes(4);
    for node in 0..3 {
        circuit.add_branch([node, node + 1], 0.1, None);
    }
    circuit.add_branch([1, 1], 0.5, None);
    circuit.add_feed(feed(0, 3300.0, 0.05, false));
    circuit.add_feed(feed(3, 3600.0, 0.05, false));
    circuit.add_feed(Feed {
        conducting: false,
        ..feed(2, 3000.0, 0.05, true)
    });
    let mut trace = String::new();
    circuit.add_load(3, 50.0, 0.5);
    step(&mut circuit, 0.1, &mut trace);
    assert!(circuit.feeds()[2].conducting);
    circuit.add_load(2, 8000.0, 0.3);
    step(&mut circuit, 0.1, &mut trace);
    circuit.clear_loads();
    circuit.add_load(0, -500.0, 0.25);
    circuit.add_load(1, 120.0, 0.0);
    step(&mut circuit, 0.1, &mut trace);
    step(&mut circuit, 0.1, &mut trace);
    assert_eq!(hash(&trace), "265131789a333b10");
}

#[test]
fn energy_the_line_cannot_take_is_cut_down() {
    let mut circuit = with_nodes(2);
    circuit.add_branch([0, 1], 0.2, None);
    circuit.add_feed(feed(0, 3300.0, 0.2, false));
    circuit.add_load(0, -2000.0, 0.5);
    let mut trace = String::new();
    step(&mut circuit, 0.1, &mut trace);
    assert!(!circuit.feeds()[0].conducting);
    assert!(circuit.voltage(1) <= circuit.resistances.regeneration_limit + 1.0);
    assert!(circuit.taken(0) < 1.0e-3);
    step(&mut circuit, 0.1, &mut trace);
    circuit.clear_loads();
    circuit.add_load(0, 500.0, 0.5);
    step(&mut circuit, 0.1, &mut trace);
    assert!(circuit.feeds()[0].conducting);
    assert_eq!(hash(&trace), "8ad70305a34256cf");
}

/// A braking train gives back more than the others take: these live on it, and the rectifier rests. Whatever the balance, no voltage and no
/// current is one which can't be.
#[test]
fn trains_live_on_what_a_braking_one_gives_back() {
    let currents = [0.1, 20.0, 145.0, 147.0, 147.1, 900.0];
    for (taken, ohms) in currents
        .into_iter()
        .flat_map(|taken| [(taken, 0.4), (taken, 1.5)])
    {
        for given in [0.05, 147.0, 2000.0] {
            let mut circuit = with_nodes(3);
            circuit.add_branch([0, 1], ohms, None);
            circuit.add_branch([1, 2], ohms, None);
            circuit.add_feed(Feed {
                tripping: Tripping {
                    current: 12000.0,
                    ..Tripping::default()
                },
                ..feed(0, 3480.0, 0.2, false)
            });
            circuit.add_load(0, taken, 0.5);
            circuit.add_load(1, -given, 0.5);
            for _ in 0..5 {
                circuit.solve(0.02);
                let feed = &circuit.feeds()[0];
                let told = format!("{taken} A taken, {given} A given, {ohms} ohm: {feed:?}");
                assert!(!feed.breaker.open, "{told}");
                for node in 0..3 {
                    let voltage = circuit.voltage(node);
                    let lowest = 3479.0 - taken * (0.2 + ohms);
                    assert!((lowest..3901.0).contains(&voltage), "{voltage} V, {told}");
                }
                // what isn't given comes from the substation, and nothing goes back into it
                let given = given * circuit.taken(1);
                assert!((feed.current - (taken - given)).abs() < 0.01, "{told}");
            }
        }
    }
}

#[test]
fn a_source_over_the_limit_with_hardly_any_energy_given_back() {
    let mut circuit = with_nodes(2);
    circuit.add_branch([0, 1], 0.2, None);
    circuit.add_feed(feed(0, 4000.0, 0.2, true));
    circuit.add_load(0, -1.0e-30, 0.5);
    let mut trace = String::new();
    step(&mut circuit, 0.1, &mut trace);
    assert!((circuit.voltage(1) - 4000.0).abs() < 0.01);
    assert_eq!(hash(&trace), "63cbce16a947a6bb");
}

#[test]
fn breakers_their_partners_and_the_tests_of_the_line() {
    let breaker = |current, reclose, repeats, lockout, partner| Breaker {
        tripping: Tripping {
            current,
            reclose,
            repeats,
            lockout,
        },
        partner: Some(partner),
        ..Breaker::default()
    };
    let mut circuit = with_nodes(4);
    circuit.add_breaker(breaker(1500.0, 1.0, 1, 3.0, 1));
    circuit.add_breaker(breaker(0.0, 2.0, 3, 60.0, 0));
    circuit.add_breaker(breaker(100.0, 1.0, 0, 2.0, 9));
    circuit.add_branch([0, 1], 0.1, Some(0));
    // to a node there isn't: there is no part behind it
    circuit.add_branch([2, 99], 1.0e6, Some(1));
    circuit.add_branch([0, 2], 0.1, Some(1));
    circuit.add_branch([1, 2], 0.2, None);
    circuit.add_branch([0, 0], 1.0, Some(5));
    circuit.add_branch([0, 3], 0.1, Some(2));
    circuit.add_feed(feed(0, 3300.0, 0.05, false));
    let mut earth = Feed {
        earth: true,
        ..feed(1, 0.0, 0.01, false)
    };
    earth.breaker.open = true;
    earth.tripping.reclose = 1.0e9;
    earth.tripping.lockout = 1.0e9;
    circuit.add_feed(earth);
    let mut trace = String::new();
    circuit.add_load(3, 4000.0, 0.5);
    circuit.add_load(5, 50.0, 0.5);
    step(&mut circuit, 1.0, &mut trace);
    let open: Vec<bool> = circuit
        .breakers()
        .iter()
        .map(|breaker| breaker.state.open)
        .collect();
    assert_eq!(open, [true, true, false]);
    circuit.add_load(5, 250.0, 0.5);
    for _ in 0..4 {
        step(&mut circuit, 1.0, &mut trace);
    }
    assert!(circuit.breakers()[0].state.locked);
    assert_eq!(circuit.breakers()[2].state.trips, 1);
    circuit.feeds_mut()[1].earth = false;
    circuit.clear_loads();
    circuit.add_load(3, 100.0, 0.5);
    for _ in 0..64 {
        step(&mut circuit, 1.0, &mut trace);
    }
    assert!(!circuit.breakers()[0].state.open);
    assert_eq!(circuit.breakers()[1].state.trips, 0);
    assert!(!circuit.breakers()[2].state.open && !circuit.breakers()[2].state.locked);
    circuit.breakers_mut()[1].state.open = true;
    circuit.add_load(3, 4000.0, 0.5);
    for _ in 0..4 {
        step(&mut circuit, 1.0, &mut trace);
    }
    assert_eq!(hash(&trace), "6e1c228779c4f8ac");
}

/// The voltages by Gauss elimination of the whole matrix.
fn dense(circuit: &Circuit) -> Vec<f64> {
    let count = circuit.nodes();
    let mut matrix = vec![vec![0.0; count + 1]; count];
    for (node, row) in matrix.iter_mut().enumerate() {
        row[node] = circuit.resistances.leakage;
    }
    for branch in circuit.branches() {
        let [a, b] = branch.ends;
        if a == b {
            matrix[a][count] -= branch.load;
            continue;
        }
        let conductance = 1.0 / branch.resistance;
        matrix[a][a] += conductance;
        matrix[b][b] += conductance;
        matrix[a][b] -= conductance;
        matrix[b][a] -= conductance;
        matrix[a][count] -= branch.load - branch.load_end;
        matrix[b][count] -= branch.load_end;
    }
    for feed in circuit
        .feeds()
        .iter()
        .filter(|feed| !feed.breaker.open && feed.conducting)
    {
        matrix[feed.node][feed.node] += 1.0 / feed.internal;
        matrix[feed.node][count] += feed.voltage / feed.internal;
    }
    for column in 0..count {
        let pivot = (column..count)
            .max_by(|a, b| matrix[*a][column].abs().total_cmp(&matrix[*b][column].abs()))
            .unwrap();
        matrix.swap(column, pivot);
        for row in column + 1..count {
            let factor = matrix[row][column] / matrix[column][column];
            for k in column..=count {
                matrix[row][k] -= factor * matrix[column][k];
            }
        }
    }
    let mut result = vec![0.0; count];
    for row in (0..count).rev() {
        let known: f64 = (row + 1..count).map(|k| matrix[row][k] * result[k]).sum();
        result[row] = (matrix[row][count] - known) / matrix[row][row];
    }
    result
}

fn check(circuit: &Circuit) {
    for (node, expected) in dense(circuit).into_iter().enumerate() {
        let value = circuit.voltage(node);
        assert!(
            (value - expected).abs() < 1.0e-7 * (1.0 + expected.abs()),
            "{node}: {value} and not {expected}"
        );
    }
}

#[test]
fn the_factors_give_what_the_whole_matrix_does() {
    let mut draw = Mersenne::new(20_261_219);
    for round in 0..40 {
        let nodes = 6 + draw.below(20);
        let mut circuit = with_nodes(nodes);
        let resistance = |draw: &mut Mersenne| 0.01 + 0.01 * draw.below(20) as f64;
        for node in 1..nodes {
            let ends = [draw.below(node), node];
            let ohms = resistance(&mut draw);
            circuit.add_branch(ends, ohms, None);
        }
        for _ in 0..draw.below(8) {
            let ends = [draw.below(nodes), draw.below(nodes)];
            let ohms = resistance(&mut draw);
            circuit.add_branch(ends, ohms, None);
        }
        for _ in 0..1 + round % 3 {
            let voltage = 3000.0 + 10.0 * draw.below(50) as f64;
            let internal = 0.1 + 0.05 * draw.below(6) as f64;
            circuit.add_feed(feed(draw.below(nodes), voltage, internal, round % 2 == 0));
        }
        for _ in 0..draw.below(6) {
            let branch = draw.below(circuit.branches().len());
            circuit.add_load(branch, 20.0 * draw.below(15) as f64, draw.below(5) as f64 * 0.25);
        }
        circuit.solve(0.1);
        check(&circuit);
        // the factors are kept, only the loads change
        circuit.clear_loads();
        circuit.add_load(0, 150.0, 0.25);
        circuit.solve(0.1);
        check(&circuit);
    }
}

#[test]
fn a_part_keeps_its_source_when_another_one_is_cut_off() {
    let mut circuit = with_nodes(4);
    let disconnector = circuit.add_breaker(Breaker::default());
    circuit.add_branch([0, 1], 0.1, None);
    circuit.add_branch([1, 2], 0.1, Some(disconnector));
    circuit.add_branch([2, 3], 0.1, None);
    for (name, node) in [("B", 3), ("A", 0)] {
        circuit.add_feed(Feed {
            name: name.to_owned(),
            node,
            ..Feed::default()
        });
    }
    circuit.settle();
    assert_eq!(
        (circuit.feed_name(0), circuit.feed_name(3)),
        (Some("A"), Some("A"))
    );
    circuit.breakers_mut()[disconnector].state.open = true;
    circuit.settle();
    assert_eq!(
        (circuit.feed_name(0), circuit.feed_name(3)),
        (Some("A"), Some("B"))
    );
    let mut circuit = with_nodes(2);
    circuit.add_feed(Feed {
        earth: true,
        ..feed(1, 0.0, 0.1, true)
    });
    circuit.settle();
    assert_eq!((circuit.feed_name(0), circuit.feed_name(1)), (None, None));
    assert!(circuit.is_earthed(1) && !circuit.is_fed(1) && circuit.is_powered(1));
}

// SPDX-License-Identifier: MPL-2.0
//! What 100 km of a line with two tracks take.
use std::time::Instant;

use rsz_core::WireId;
use rsz_core::glam::DVec3;
use rsz_text::Diagnostics;

use super::demo::Demo;
use super::scene::build;
use crate::Wires;
use crate::catenary::solid::Shape;
use crate::catenary::{Catenary, Detail, Resistances, Supply, Weather, WireShape};

fn megabytes(bytes: usize) -> f64 {
    bytes as f64 / 1e6
}

/// The triangles and the bytes of shapes.
fn count(shapes: &[Shape]) -> [usize; 2] {
    let triangles = shapes.iter().map(|shape| shape.indices.len() / 3).sum();
    let bytes = shapes
        .iter()
        .map(|shape| shape.vertices.len() * 32 + shape.indices.len() * 4)
        .sum();
    [triangles, bytes]
}

fn sum(parts: impl IntoIterator<Item = [usize; 2]>) -> [usize; 2] {
    parts
        .into_iter()
        .fold([0; 2], |sum, part| [sum[0] + part[0], sum[1] + part[1]])
}

/// All shapes of a line between two places along it.
fn shapes(
    line: &Catenary,
    shape: &WireShape,
    detail: Detail,
    range: std::ops::Range<f64>,
) -> [(&'static str, [usize; 2]); 5] {
    let inside = |z: f64| range.contains(&z);
    let origin = DVec3::new(0.0, 0.0, range.start);
    let spans = (0..line.spans.len()).filter(|span| inside(line.spans[*span].traction.contact[0].z));
    let held =
        || (0..line.suspensions.len()).filter(|index| inside(line.suspensions[*index].entry.at.unwrap().z));
    let anchors = (0..line.anchors.len()).filter(|index| inside(line.anchors[*index].entry.toward.z));
    let ropes = line.ropes();
    let poles = line.poles();
    let standing = poles.instances.iter().filter(|instance| inside(instance.at.z));
    [
        (
            "wires",
            sum(spans.map(|span| count(&line.span_shape(span, shape, origin, detail)))),
        ),
        (
            "brackets",
            sum(held().map(|index| count(&line.bracket(index, origin, detail)))),
        ),
        (
            "anchors",
            sum(anchors.map(|index| count(&line.device_shape(index, origin, detail)))),
        ),
        (
            "ropes",
            sum((ropes.spans.iter().filter(|span| inside(span.ends[0].z)))
                .map(|span| count(&span.shape(origin, detail)))
                .chain(
                    (ropes.holders.iter().filter(|item| inside(item.rope.z)))
                        .map(|item| count(&item.shape(origin, detail))),
                )),
        ),
        (
            "poles",
            sum(standing.map(|item| [count(&poles.models[item.model].shapes[detail as usize])[0], 0])),
        ),
    ]
}

#[test]
#[ignore = "measures; run it in a release build"]
fn a_hundred_kilometres_of_two_tracks() {
    let demo = Demo {
        length: 100_000.0,
        kind: "YC120-2C",
        pole: "1611-12",
        state: 2,
    };
    let text = demo.text();
    let start = Instant::now();
    let (line, diagnostics) = build(&text, 20.0);
    let told: Vec<String> = diagnostics
        .list()
        .iter()
        .take(5)
        .map(|item| item.to_string())
        .collect();
    assert_eq!(told, [""; 0]);
    println!(
        "{:.1} MB of text; read and put together in {:.0} ms: {} supports, {} chains, {} spans, {} anchors",
        megabytes(text.len()),
        start.elapsed().as_secs_f64() * 1e3,
        line.suspensions.len(),
        line.chains.len(),
        line.spans.len(),
        line.anchors.len()
    );
    let start = Instant::now();
    let quiet = Diagnostics::default();
    let mut wires = Wires::new(line.entries(), &quiet);
    println!(
        "joined for the pantographs in {:.0} ms",
        start.elapsed().as_secs_f64() * 1e3
    );
    assert!(quiet.is_empty(), "{:?}", quiet.list().first());

    let start = Instant::now();
    let mut supply = Supply::new(&line, line.entries(), Resistances::default(), &quiet);
    supply.update(0.01);
    let circuit = supply.circuit();
    println!(
        "circuit of {} nodes and {} branches made in {:.0} ms",
        circuit.nodes(),
        circuit.branches().len(),
        start.elapsed().as_secs_f64() * 1e3
    );
    // 40 trains of 800 A each
    let trains: Vec<WireId> = (0..40)
        .filter_map(|train| line.wire_of(train * line.spans.len() / 40 + 3))
        .collect();
    let (mut lowest, steps) = (f64::MAX, 1000);
    let start = Instant::now();
    for _ in 0..steps {
        for wire in &trains {
            lowest = lowest.min(supply.voltage(*wire, 0.5, 800.0).unwrap());
        }
        supply.update(0.01);
    }
    println!(
        "a step with {} trains: {:.3} ms, the lowest voltage {lowest:.0} V",
        trains.len(),
        start.elapsed().as_secs_f64() * 1e3 / f64::from(steps)
    );
    let start = Instant::now();
    for wire in &trains {
        wires.voltage(*wire, 3300.0, 800.0);
    }
    wires.update(0.01, &mut Vec::new());
    println!("the older way: {:.3} ms", start.elapsed().as_secs_f64() * 1e3);

    let start = Instant::now();
    let shape = WireShape::new(&line, &Weather::default());
    println!(
        "the shape of the wires for a weather: {:.1} ms",
        start.elapsed().as_secs_f64() * 1e3
    );
    let start = Instant::now();
    let lines: usize = (0..line.spans.len())
        .map(|span| line.span_lines(span, &shape, DVec3::ZERO).len())
        .sum();
    println!(
        "wires from afar: {lines} lines, {:.1} MB, in {:.0} ms",
        megabytes(lines * 32),
        start.elapsed().as_secs_f64() * 1e3
    );
    let poles = line.poles();
    let models = sum(poles
        .models
        .iter()
        .flat_map(|model| &model.shapes)
        .map(|shapes| count(shapes)));
    println!(
        "{} poles of {} models with {:.2} MB",
        poles.instances.len(),
        poles.models.len(),
        megabytes(models[1])
    );
    for (detail, range) in [
        (Detail::Near, 50_000.0..50_120.0),
        (Detail::Middle, 50_000.0..50_500.0),
        (Detail::Far, 48_000.0..52_000.0),
        (Detail::Far, 0.0..100_000.0),
    ] {
        let start = Instant::now();
        let parts = shapes(&line, &shape, detail, range.clone());
        let all = sum(parts.iter().map(|part| part.1));
        println!(
            "{detail:?} {:.2} km: {} triangles, {:.1} MB, in {:.0} ms {parts:?}",
            (range.end - range.start) / 1e3,
            all[0],
            megabytes(all[1]),
            start.elapsed().as_secs_f64() * 1e3
        );
    }
}

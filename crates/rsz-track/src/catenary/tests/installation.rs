// SPDX-License-Identifier: MPL-2.0
//! On what others have: the catalogue of the power lines of an installation, and the entries and types the tests of the original use.
use std::path::Path;

use rsz_core::glam::DVec3;
use rsz_text::{Diagnostics, MemoryFiles, decode};

use super::scene::build_from;
use crate::catenary::powerline::{
    Catalog, Family, Fitting, PoleSpec, catenary_parameter, mid_sag, stress_at,
};
use crate::catenary::{Detail, Resistances, Supply, Weather, WireShape};

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_pole_of_the_catalogue_can_be_made() {
    let Some(folder) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    let Ok(bytes) = std::fs::read(Path::new(&folder).join("data/powerline_catalog.txt")) else {
        println!("this installation has no catalogue of power lines");
        return;
    };
    let catalog = Catalog::parse(&decode(&bytes));
    assert_eq!(catalog.remarks, []);
    let mut poles = [0; 3];
    for (family, code) in catalog.poles() {
        for (fitting, count) in [
            (Fitting::None, 0),
            (Fitting::Clamp("ABC-bracket".to_owned()), 1),
            (Fitting::Crossarm("SN-flat".to_owned()), 2),
        ] {
            let spec = PoleSpec {
                family,
                code: code.to_owned(),
                fitting,
                ..PoleSpec::default()
            };
            match spec.build(&catalog, Detail::Near) {
                Ok(built) => {
                    assert!(
                        built.height > 2.0 && built.height < 20.0,
                        "{code} {}",
                        built.height
                    );
                    poles[count] += 1;
                }
                // a low one can't carry conductors
                Err(fault) => assert!(count > 0 && fault.0.contains("lower than"), "{code}: {fault}"),
            }
        }
    }
    println!("{poles:?} poles made bare, with a bracket and with a crossarm");
    assert!(catalog.pole(Family::Spun, "E10,5/12").is_some());
    for wire in catalog.conductors() {
        let sags = [-25.0, 10.0, 40.0].map(|temperature| {
            let stress = stress_at(wire, 45.0, temperature, 1.0);
            mid_sag(45.0, 0.0, catenary_parameter(wire, stress, 1.0)).unwrap()
        });
        println!(
            "{}: {:.2} {:.2} {:.2} m in 45 m at -25, 10 and 40 degrees",
            wire.code, sags[0], sags[1], sags[2]
        );
        assert!(
            sags[0] < sags[1] && sags[1] < sags[2] && sags[2] < 2.0,
            "{}",
            wire.code
        );
    }
}

/// The scene with every kind of entry the original is tested with, by its own types and catalogues.
#[test]
#[ignore = "needs the sources of the original"]
fn the_scene_of_the_original_is_put_together() {
    let Some(folder) = std::env::var_os("RSZ_CPP_DIR") else {
        return;
    };
    let folder = Path::new(&folder).join("tests/unit/data/catenary_scene");
    let mut files = MemoryFiles::default();
    for file in std::fs::read_dir(folder.join("catalogue")).unwrap() {
        let path = file.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        files.insert(&format!("data/{name}"), std::fs::read(&path).unwrap());
    }
    files.insert(
        "scenery/net.txt",
        std::fs::read(folder.join("scenes/mixed-3-bare-nodes.txt")).unwrap(),
    );
    let (line, diagnostics) = build_from(&files, 10.0);
    for told in diagnostics.list() {
        println!("{told}");
    }
    let spans: Vec<usize> = line
        .chains
        .iter()
        .map(|chain| chain.spans.iter().flatten().count())
        .collect();
    assert_eq!(spans, [5, 3, 3, 2]);
    // the gaps the original wrote down for the section insulators
    let gaps = |span: usize| {
        let traction = &line.spans[span].traction;
        [traction.contact_gap.unwrap(), traction.messenger_gap.unwrap()].concat()
    };
    let near = |found: Vec<f64>, expected: [f64; 4]| {
        assert!(
            found.iter().zip(expected).all(|(a, b)| (a - b).abs() < 2e-3),
            "{found:?} {expected:?}"
        );
    };
    near(gaps(2), [7.947, 10.853, 8.926, 9.874]);
    // the ceramic one is in the middle; the original has a bracket there which hangs loose, so its span is longer
    let middle = 0.5 * (gaps(3)[0] + gaps(3)[1]);
    near(
        gaps(3).iter().map(|at| at - middle).collect(),
        [-0.5, 0.5, -0.55, 0.55],
    );
    // the droppers of its tables
    let shape = WireShape::new(&line, &Weather::default());
    let hung = line.hang(1, &shape).unwrap();
    let droppers = hung.shape.of(crate::catenary::span::Element::Hanger).count();
    assert!(droppers > 8, "{droppers}");
    let mut supply = Supply::new(
        &line,
        line.entries(),
        Resistances::default(),
        &Diagnostics::default(),
    );
    supply.update(0.01);
    let volts: Vec<_> = (0..line.entries().len())
        .filter_map(|wire| supply.voltage((wire).into(), 0.5, 0.0))
        .collect();
    println!("{volts:?}");
    let mut triangles = 0;
    for detail in Detail::ALL {
        for span in 0..line.spans.len() {
            triangles += line.span_shape(span, &shape, DVec3::ZERO, detail).len();
        }
    }
    assert!(triangles > 30);
}

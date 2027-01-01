// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_powerline_lattice.cpp
//! The lattice towers of power lines: their conductors where the sources of the catalogue have them, and a shape for each.

use rsz_core::glam::DVec3;

use crate::catenary::look::Detail;
use crate::catenary::powerline::{Built, Catalog, Family, Fitting, LampSpec, PoleSpec};
use crate::catenary::solid::Material;

fn catalog() -> Catalog {
    let catalog = Catalog::parse(include_str!("golden/towers.txt"));
    assert!(catalog.remarks.is_empty(), "{:?}", catalog.remarks);
    catalog
}

fn spec(code: &str) -> PoleSpec {
    PoleSpec {
        family: Family::Lattice,
        code: code.into(),
        ..PoleSpec::default()
    }
}

fn build(catalog: &Catalog, code: &str, detail: Detail) -> Built {
    spec(code).build(catalog, detail).expect(code)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-5
}

/// The corners of what is of a material.
fn corners(built: &Built, material: Material) -> Vec<DVec3> {
    let own = built.shapes.iter().filter(|shape| shape.material == material);
    own.flat_map(|shape| &shape.vertices)
        .map(|vertex| vertex.position.as_dvec3())
        .collect()
}

#[test]
fn the_conductors_are_where_the_sources_have_them() {
    let catalog = catalog();
    let fixings = |code: &str| build(&catalog, code, Detail::Far).fixings;
    // three phases a string under their arms, the earth wire on the top
    let single = fixings("B2-P-14");
    assert_eq!(single.len(), 4);
    assert!(near(single[0].y, 14.0 + 3.6 - 1.7) && near(single[0].z, 2.8));
    assert!(near(single[2].z, -2.8) && near(single[3].y, 20.6));
    // tied off at the arms of a tension tower, not a string lower
    assert!(near(fixings("B2-M3-10")[1].y, 10.0));
    // two circuits with two earth wires; bundles of two and of three
    assert_eq!(fixings("C3-P-17").len(), 8);
    assert_eq!(fixings("E33-P-36,5").len(), 20);
    let flat = fixings("Y52-P-29");
    assert_eq!(flat.len(), 8);
    assert!(near((flat[1].z - flat[0].z).abs(), 0.4));
    for (code, height) in [("Y52-P-29", 32.5), ("H52-P-26,5", 30.8), ("E33-P-36,5", 62.0)] {
        assert!(near(build(&catalog, code, Detail::Far).height, height), "{code}");
    }
}

#[test]
fn each_one_is_as_high_as_it_is_told_and_of_a_bounded_size() {
    let catalog = catalog();
    assert_eq!(catalog.towers().count(), 42);
    for (code, tower) in catalog.towers() {
        for detail in Detail::ALL {
            let built = build(&catalog, code, detail);
            let all = built.shapes.iter().flat_map(|shape| &shape.vertices);
            let top = all.map(|vertex| vertex.position.y).fold(0.0, f32::max);
            assert!(
                (f64::from(top) / tower.height() - 1.0).abs() < 0.02,
                "{code}: {top}"
            );
            let triangles: usize = built.shapes.iter().map(|shape| shape.indices.len() / 3).sum();
            let most = if detail == Detail::Near { 25_000 } else { 12_000 };
            assert!(triangles < most, "{code}: {triangles}");
        }
        assert!(catalog.conductor(&tower.phase_wire).is_some());
        assert!(catalog.clearance(&format!("ground_{}", tower.voltage)).is_some());
    }
}

#[test]
fn it_takes_no_fitting_lamp_nor_depth() {
    let catalog = catalog();
    let plain = spec("B2-P-14");
    let fitted = PoleSpec {
        fitting: Fitting::Clamp("ABC-bracket".into()),
        ..plain.clone()
    };
    let lit = PoleSpec {
        lamps: vec![LampSpec::default()],
        ..plain.clone()
    };
    let deep = PoleSpec {
        depth: Some(2.0),
        ..plain.clone()
    };
    for wrong in [fitted, lit, deep, spec("B2-P-15")] {
        assert!(wrong.build(&catalog, Detail::Near).is_err(), "{wrong:?}");
    }
}

#[test]
fn the_strings_of_the_phase_at_the_body_start_at_its_faces() {
    let catalog = catalog();
    let tower = catalog.tower("B2-M3-10").expect("it is there");
    let built = build(&catalog, "B2-M3-10", Detail::Near);
    let up = tower.phases[0].up;
    let height = tower.hang + up;
    // the body there, between its waist and its top, then a link and the cap of the rod
    let half = 0.5 * (tower.waist + (tower.top - tower.waist) * up / (up + tower.arm_depth));
    assert!(half < 0.5 * tower.waist);
    let nearest = (corners(&built, Material::Porcelain).iter())
        .filter(|point| (point.y - height).abs() < 0.2 && point.z.abs() < 0.2)
        .map(|point| point.x.abs())
        .fold(100.0, f64::min);
    assert!(near(nearest, half + 0.5 * (1.7 - 1.25) + 0.09), "{nearest}");
}

#[test]
fn a_string_is_made_of_long_rods_with_their_sheds() {
    let catalog = catalog();
    // one rod to a string of 110 kV, two of 220 kV, three to the longest one
    for (code, rods) in [("B2-P-14", 1), ("H52-P-26,5", 2), ("E33-P-36,5", 3)] {
        let tower = catalog.tower(code).expect("it is there");
        let phase = tower.phases[0];
        let top = tower.hang + phase.up;
        let mut rims: Vec<f64> = Vec::new();
        for point in corners(&build(&catalog, code, Detail::Near), Material::Porcelain) {
            let off = point.x.hypot(point.z - phase.across);
            if off > 0.0751 || point.y > top || point.y < top - tower.insulator {
                continue;
            }
            assert!(off > 0.037);
            if off > 0.0749 && rims.iter().all(|rim| (rim - point.y).abs() > 0.001) {
                rims.push(point.y);
            }
        }
        assert_eq!(rims.len(), 22 * rods, "{code}");
    }
}

/// A line of the catalogue for a small mast, with a key given another value.
fn mast(key: &str, value: &str) -> String {
    let keys = [
        ("voltage", "110"),
        ("shape", "mast"),
        ("duty", "suspension"),
        ("hang", "14"),
        ("phases", "-3:0/3:0/3:3.6"),
        ("earth", "0:6"),
        ("base", "3"),
        ("waist", "1.2"),
        ("top", "1"),
        ("arm", "1"),
        ("insulator", "1.7"),
        ("phase_wire", "A"),
        ("earth_wire", "B"),
        ("src", "a"),
    ];
    let mut line = "source a url=u title=t\n\
        conductor A kind=bare cores=1 area=276 diameter=21.7 mass=974 modulus=74000 expansion=0.0000182 stress=61.5 temperature=10 src=a\n\
        conductor B kind=bare cores=1 area=97 diameter=12.8 mass=456 modulus=107500 expansion=0.0000153 stress=134 temperature=10 src=a\n\
        pole_lattice T"
        .to_owned();
    for (own, usual) in keys {
        line += &format!(" {own}={}", if own == key { value } else { usual });
    }
    line
}

#[test]
fn a_broken_line_of_a_tower_is_told_and_left_out() {
    let check = |text: &str, faults: usize| {
        let read = Catalog::parse(text);
        assert_eq!(read.remarks.len(), faults, "{text}: {:?}", read.remarks);
        assert_eq!(read.towers().count(), usize::from(faults == 0), "{text}");
    };
    check(&mast("", ""), 0);
    for (key, value) in [
        ("shape", "tree"),
        ("duty", "none"),
        ("phases", "3"),
        ("phases", "3:-1"),
        ("phases", "3:0/"),
        ("phases", "1:0/2:0/3:0/4:0/5:0/6:0/7:0"),
        ("earth", "0:4"),
        ("insulator", "14"),
        ("base", "1"),
        // a portal without its window
        ("shape", "portal"),
        ("phases", ""),
        ("earth", ""),
        ("top", ""),
        ("arm", ""),
        ("phase_wire", ""),
        // a size in millimetres
        ("hang", "14000"),
        ("phases", "-3000:0/3000:0/3000:3600"),
        // a conductor which isn't there
        ("phase_wire", "C"),
    ] {
        check(&mast(key, value), 1);
    }
    check(&(mast("", "") + " span=-100"), 1);
    // a portal hangs its phases in a row under its beam, which is longer than it is deep and than its window is wide
    for (phases, faults) in [
        ("-7:0/0:0/7:0", 0),
        ("-7:0/0:3/7:0", 1),
        ("-1:0/0:0/1:0", 1),
        ("-2.9:0/0:0/2.9:0", 1),
    ] {
        let line = mast("phases", phases).replace("shape=mast", "shape=portal window=8/9/11/5/6/4");
        check(&line, faults);
    }
}

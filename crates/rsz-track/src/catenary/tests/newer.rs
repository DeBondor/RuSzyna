// SPDX-License-Identifier: MPL-2.0
//! What the overhead line of the original got with #1050: ropes which age, number plates, foundations lifted, devices on poles of another
//! file.

use rsz_core::glam::DVec3;
use rsz_text::MemoryFiles;

use super::scene::{build, build_files, whole_line};
use crate::catenary::solid::{Gloss, Material, RopeAge, Shape};
use crate::catenary::{Catenary, Detail};

fn quiet(text: &str) -> Catenary {
    let (line, diagnostics) = build(text, 10.0);
    let told: Vec<String> = diagnostics.list().iter().map(|item| item.to_string()).collect();
    assert_eq!(told, [""; 0]);
    line
}

/// The middle of what is of a material, and how large that is.
fn place(shapes: &[Shape], of: Material) -> Option<(DVec3, DVec3)> {
    let shape = shapes.iter().find(|shape| shape.material == of)?;
    let points = || shape.vertices.iter().map(|vertex| vertex.position.as_dvec3());
    let (low, high) = (points().reduce(DVec3::min)?, points().reduce(DVec3::max)?);
    Some((0.5 * (low + high), high - low))
}

#[test]
fn steel_ropes_age_with_the_fittings() {
    let aged = |skin: &str| {
        let text = format!(
            "node 500 0 s suspension scheme 313 1 skin {skin} at 0 5.6 0 pole 1611-12 2.7 0 0 guy 270 6 0 22 0 1 endsuspension
             node -1 0 a anchor device 0461 skin {skin} network YC120-2C pole 1611-12 2.7 0 -50 toward 0 5.6 0 guy 180 6 0 22 0 1 endanchor"
        );
        let line = quiet(&text);
        [
            line.bracket(0, DVec3::ZERO, Detail::Near),
            line.guy_shape(0, DVec3::ZERO, Detail::Near),
            line.device_shape(0, DVec3::ZERO, Detail::Near),
        ]
    };
    let usual = aged("siec_trakcyjna/siec");
    for (skin, age) in [
        ("siec_trakcyjna/siec_used", Some(RopeAge::Used)),
        ("siec_trakcyjna/siec_old", Some(RopeAge::Old)),
        ("siec_trakcyjna/siec_extreme", Some(RopeAge::Extreme)),
        ("siec_trakcyjna/siec_new", None),
        ("slupy/stary_old", None),
    ] {
        let shapes = aged(skin);
        if let Some(age) = age {
            for (index, shapes) in shapes.iter().enumerate() {
                assert!(
                    place(shapes, Material::AgedSteel(age)).is_some(),
                    "{skin} {index}"
                );
            }
        } else {
            assert_eq!(shapes, usual, "{skin}");
        }
    }
    // without an old skin nothing is aged
    for shapes in &usual {
        assert!(
            !shapes
                .iter()
                .any(|shape| matches!(shape.material, Material::AgedSteel(_)))
        );
    }
}

#[test]
fn a_numbered_pole_has_its_plate_towards_the_track() {
    let text = whole_line(5).replace(
        "pole 1611-12 2.7 0 60 endsuspension",
        "pole 1611-12 2.7 0 60 number 328 6 endsuspension
         node -1 0 second suspension scheme 1124 1 at 5.2 5.6 60 pole 1611-12 2.7 0 60 number 328 7 endsuspension",
    );
    let mut line = quiet(&text);
    let origin = DVec3::new(2.7, 0.0, 60.0);
    let plate = Material::NumberPlate(Gloss::Matt);
    let shapes = line.guy_shape(1, origin, Detail::Near);
    let (middle, size) = place(&shapes, plate).expect("a plate");
    // the contact wire is at x = -0.2: the plate is on that side of the pole, 120 by 200 mm
    assert!((middle.y - 1.5).abs() < 1e-3 && middle.z.abs() < 1e-3, "{middle}");
    assert!(middle.x < -0.05 && middle.x > -0.4, "{middle}");
    assert!((size - DVec3::new(0.0, 0.2, 0.12)).length() < 1e-3, "{size}");
    let (digits, _) = place(&shapes, Material::NumberDigits(Gloss::Matt)).expect("digits");
    assert!((middle.x - digits.x - 0.001).abs() < 1e-4);
    // one plate for both suspensions of the pole, and none without a number, from afar or when they are off
    assert!(place(&line.guy_shape(2, origin, Detail::Near), plate).is_none());
    assert!(line.guy_shape(0, origin, Detail::Near).is_empty());
    assert!(place(&line.guy_shape(1, origin, Detail::Far), plate).is_none());
    line.number_plates = false;
    assert!(line.guy_shape(1, origin, Detail::Near).is_empty());
}

#[test]
fn a_lifted_foundation_leaves_the_pole_where_it_was() {
    let text = whole_line(5);
    let lifted = text.replace(
        "pole 1611-12 2.7 0 60 endsuspension",
        "pole 1611-12 2.7 0 60 foundation_lift 0.5 endsuspension",
    );
    let (usual, lifted) = (quiet(&text).poles(), quiet(&lifted).poles());
    // one more model, for the one pole
    assert_eq!(lifted.models.len(), usual.models.len() + 1);
    let of = |poles: &crate::catenary::Poles| {
        let pole = (poles.instances.iter())
            .find(|pole| (pole.at.z - 60.0).abs() < 1e-6)
            .copied()
            .expect("the pole");
        (pole, poles.models[pole.model].shapes[0].clone())
    };
    let ((before, old), (after, new)) = (of(&usual), of(&lifted));
    assert_eq!((before.at, before.turn), (after.at, after.turn));
    let top = |shapes: &[Shape], of: Material| {
        let (middle, size) = place(shapes, of)?;
        Some(middle.y + 0.5 * size.y)
    };
    let steel = |shapes: &[Shape]| {
        let steel = shapes.iter().filter(|shape| shape.material != Material::Concrete);
        steel
            .filter_map(|shape| top(shapes, shape.material))
            .fold(0.0, f64::max)
    };
    assert_eq!(steel(&old), steel(&new));
    let concrete = |shapes: &[Shape]| top(shapes, Material::Concrete).expect("a foundation");
    assert!((concrete(&new) - concrete(&old) - 0.5).abs() < 1e-4);
}

/// The anchor of one file on a pole of another one.
fn two_files(on: &str) -> (Catenary, Vec<String>) {
    let mut files = MemoryFiles::default();
    files.insert("scenery/net/Poles.inc", whole_line(5));
    files.insert(
        "scenery/net/other.inc",
        format!("node -1 0 x anchor device 0461 network YC120-2C pole 1611-12 2.7 0 200 {on} toward 0 5.6 200 endanchor"),
    );
    let (line, diagnostics) = build_files(&files, &["net/Poles.inc", "net/other.inc"], 10.0);
    let told = diagnostics.list().iter().map(|item| item.to_string()).collect();
    (line, told)
}

#[test]
fn a_device_stands_on_a_pole_of_another_file() {
    for file in ["net/Poles.inc", "net\\poles.inc"] {
        let (line, told) = two_files(&format!("on s1 file {file}"));
        assert_eq!(told, [""; 0], "{file}");
        let device = line.anchors[2].device.expect("a device");
        assert_eq!((device.foot.x, device.foot.z), (2.7, 60.0));
    }
    let (line, told) = two_files("on s1 file net/gone.inc");
    assert!(line.anchors[2].device.is_none());
    assert!(
        told.len() == 1 && told[0].contains("the scenery doesn't include"),
        "{told:?}"
    );
    let (line, told) = two_files("on s1");
    assert!(line.anchors[2].device.is_none() && told.len() == 1, "{told:?}");
}

#[test]
fn a_device_shifted_up_the_pole_is_higher_by_that() {
    let height = |shift: &str| {
        let text = whole_line(5).replace("0 -50 toward", &format!("0 -50 {shift} toward"));
        quiet(&text).anchors[0].device.expect("a device").tension.height
    };
    let usual = height("");
    assert!((height("shift -1.6") - usual + 1.6).abs() < 1e-9);
    assert_eq!(height("shift 0"), usual);
}

#[test]
fn a_portal_without_a_beam_has_its_legs_only() {
    let shapes = |beam: &str| {
        let text = format!("node 500 0 g gantry beam {beam} mast 3033-2 -4 0 0 mast 3033-2 9 0 0 endgantry");
        quiet(&text).gantry_shape(0, DVec3::ZERO, Detail::Near)
    };
    // what there is in the middle between the legs
    let spanned = |shapes: &[Shape]| {
        shapes.iter().any(|shape| {
            let between = |corners: &[u32; 3]| {
                let x = corners.map(|corner| shape.vertices[corner as usize].position.x);
                x.iter().copied().fold(f32::MAX, f32::min) < 2.5 && x.iter().any(|x| *x > 2.5)
            };
            shape.indices.as_chunks::<3>().0.iter().any(between)
        })
    };
    let (with, without) = (shapes("E124"), shapes("none"));
    assert!(spanned(&with));
    assert!(!spanned(&without) && !without.is_empty());
}

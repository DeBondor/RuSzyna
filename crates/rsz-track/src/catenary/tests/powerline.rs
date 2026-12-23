// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_powerline_span.cpp, tests/unit/test_powerline_line.cpp,
// tests/unit/test_powerline_model.cpp, tests/unit/test_powerline_poleentry.cpp, tests/unit/test_powerline_catalog.cpp
use proptest::prelude::*;
use rsz_core::glam::DVec3;
use rsz_core::math;

use crate::approx;
use crate::catenary::Detail;
use crate::catenary::powerline::{
    Built, Catalog, Conductor, Family, Fitting, LampSpec, Line, PoleSpec, catenary_parameter, colour_of,
    mid_sag, ruling_span, span_curve, stress_at,
};
use crate::catenary::solid::Material;
use crate::words::Words;

/// A catalogue written for the tests, with sizes as those of the original's cases.
const CATALOG: &str = r##"
source s url="https://example.org/a b" title="a # in quotes"   # a comment
pole_spun E10,5/12 length=10.5 force=12 break=21.6 top=218 base=375.5 mass=1500 src=s
pole_spun E12/10 length=12 force=10 break=18 top=218 base=398 mass=1700 mark=red row=3 src=s
pole_zn ZN10/200 length=10.0 top_a=100 top_b=150 base_c=170 base_d=250 force_x=246 force_y=135 mass=615 openings_from=0.21 openings_to=0.70 openings=9 tie=60 src=s check="measured"
pole_lighting EOP10,5 length=10.5 top=150 base=352 upper=262 lower=285 step=3500 force=2.5 break=4.5 mass=1000 door=400x265 door_bottom=2210 src=s
pole_steel S-80 mount=flange foundation=F150 plinth=300 bolts=200 height=8.0 top=60 base=161 wall=3 mass=69 src=s
pole_steel SSO80 mount=buried depth=1.1 height=8.0 top=60 base=170 wall=3 mass=80 src=s
arm W150/5 reach=150 tilt=5 height=60 mass=4 tube=48.3 vertical=300 bend=170 src=s
arm W150/0 reach=150 tilt=0 height=55 mass=4 tube=48.3 vertical=300 bend=170 src=s
arm W150/20 reach=150 tilt=20 height=90 mass=4 tube=48.3 vertical=300 bend=170 src=s
conductor AsXSn4x70 kind=bundle cores=4 area=70 diameter=31.2 mass=941 modulus=59000 expansion=0.000023 stress=15.4 temperature=-5 src=s
conductor AFL-6_70 kind=bare cores=1 area=81 diameter=11.3 mass=275 modulus=77000 expansion=0.0000189 stress=95 temperature=-5 load=2.6 src=s
luminaire LED110 maker=m name="a b" power=70 flux=9680 cct=4000 tilt=0 spigot=42-60 length=500 width=250 height=90 src=s
luminaire SON150 maker=m name=n power=150 flux=16600 flux_kind=lamp lor=0.5 cct=2000 tilt=15 spigot=42-60 length=635 width=375 height=195 beam=130/60 src=s
luminaire SET maker=m name=n power=50 flux=5000 cct=3000 tilt=0-15 spigot=42-60 length=600 width=250 height=100 colour=BFDDC3 src=s
luminaire STEEP maker=m name=n power=50 flux=5000 cct=3000 tilt=30 spigot=42-60 length=600 width=250 height=100 src=s
embedment spun depth=2.0 src=s
embedment zn depth=1.8 src=s
embedment lighting depth=1.6 src=s
clearance arm_conductors height=0.6 src=s
clearance fittings_ground height=4.0 src=s
clamp ABC drop=0.30 offset=0.12 width=60 height=120 depth=80 src=s
crossarm SN drop=0.25 length=1.90 section=80 positions=-0.80/0.35/0.80 insulator=210 insulator_diameter=120 src=s
photometry light reference=3183 src=s
"##;

fn catalog() -> Catalog {
    let catalog = Catalog::parse(CATALOG);
    assert_eq!(catalog.remarks, []);
    catalog
}

fn near(value: f64, expected: f64) -> bool {
    approx(value, expected, 1e-5)
}

#[test]
fn faults_of_a_catalogue_are_told() {
    let text = "source s url=u title=t
pole_spun A length=9 force=1 break=1 top=173 base=400 mass=1 src=s
pole_spun B length=9 force=1 break=1 top=173 base=308 src=s
pole_spun C length=9 force=1 break=1 top=173 base=308 mass=1 src=nobody
arm A reach=1 tilt=50 height=1 mass=1 tube=1 vertical=1 bend=1 src=s
conductor A kind=rope cores=2.5 area=1 diameter=1 mass=1 modulus=1 expansion=1 stress=1 temperature=0 src=s
newkind A x=1
clearance over height=5 colour=red src=s
clearance over height=6 src=s
clearance open height=\"6
clearance bad oops src=s
clamp";
    let told: Vec<(usize, bool)> = Catalog::parse(text)
        .remarks
        .iter()
        .map(|remark| (remark.line, remark.is_fault))
        .collect();
    let expected = [
        (2, true),
        (3, true),
        (5, true),
        (6, true),
        (7, false),
        (8, false),
        (9, true),
        (10, true),
        (11, true),
        (12, true),
        (4, true),
    ];
    assert_eq!(told, expected);
}

/// The left side of the change of state equation: the same in every state of a conductor in one span.
fn state(wire: &Conductor, length: f64, stress: f64, temperature: f64, load: f64) -> f64 {
    let weight = wire.mass * 9.80665 * load / wire.loaded_area() * length;
    stress - wire.modulus * weight * weight / (24.0 * stress * stress)
        + wire.expansion * wire.modulus * temperature
}

#[test]
fn the_stress_keeps_the_state_equation() {
    for wire in catalog().conductors() {
        let stress = stress_at(wire, 0.5, wire.temperature, wire.reference_load);
        assert!((stress / wire.stress - 1.0).abs() < 1e-4);
        for length in [20.0, 40.0, 60.0, 90.0] {
            let reference = state(wire, length, wire.stress, wire.temperature, wire.reference_load);
            for temperature in [-25.0, -5.0, 10.0, 40.0] {
                let stress = stress_at(wire, length, temperature, 1.0);
                assert!((state(wire, length, stress, temperature, 1.0) / reference - 1.0).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn warm_or_iced_a_conductor_hangs_lower() {
    let catalog = catalog();
    let wire = catalog.conductor("AsXSn4x70").unwrap();
    let sag = |temperature, load| {
        let stress = stress_at(wire, 40.0, temperature, load);
        mid_sag(40.0, 0.0, catenary_parameter(wire, stress, load)).unwrap()
    };
    assert!(sag(40.0, 1.0) > sag(10.0, 1.0) && sag(10.0, 1.0) > 0.2 && sag(40.0, 1.0) < 1.5);
    assert!(sag(-5.0, 2.0) > sag(-5.0, 1.0));
    // as the parabola of the textbooks
    let wire = catalog.conductor("AFL-6_70").unwrap();
    let stress = stress_at(wire, 80.0, 10.0, 1.0);
    let parabola = wire.mass * 9.80665 / wire.loaded_area() * 6400.0 / (8.0 * stress);
    let sag = mid_sag(80.0, 0.0, catenary_parameter(wire, stress, 1.0)).unwrap();
    assert!((sag / parabola - 1.0).abs() < 0.005);
}

#[test]
fn a_curve_reaches_both_supports() {
    for rise in [-6.0, -1.0, 0.0, 0.5, 4.0, 12.0] {
        let curve = span_curve(45.0, rise, 300.0, 31);
        assert_eq!(curve.len(), 31);
        assert!(curve[0].up == 0.0 && curve[30].up == rise && near(curve[30].along, 45.0));
        assert!(
            curve
                .iter()
                .all(|point| point.up <= rise * point.along / 45.0 + 1e-9)
        );
    }
    let level = span_curve(40.0, 0.0, 250.0, 41);
    assert!(near(level[20].up, -250.0 * (math::cosh(20.0 / 250.0) - 1.0)));
    assert!((0..41).all(|index| near(level[index].up, level[40 - index].up)));
}

#[test]
fn a_span_which_cannot_hang_has_no_curve() {
    let (nan, infinite) = (f64::NAN, f64::INFINITY);
    let cases = [
        [0.0, 0.0, 300.0],
        [-10.0, 0.0, 300.0],
        [40.0, 0.0, 0.0],
        [40.0, 0.0, -300.0],
        [40.0, 1.0, 0.39],
        [nan, 0.0, 300.0],
        [40.0, nan, 300.0],
        [40.0, 0.0, nan],
        [infinite, 0.0, 300.0],
        [40.0, infinite, 300.0],
    ];
    for [length, rise, parameter] in cases {
        assert!(
            span_curve(length, rise, parameter, 11).is_empty() && mid_sag(length, rise, parameter).is_none()
        );
    }
    for rise in [1e6, -1e6, 1e154, 1e308, -1e308] {
        for parameter in [1.0, 300.0, 1e6] {
            assert!(
                span_curve(40.0, rise, parameter, 11)
                    .iter()
                    .all(|point| point.up.is_finite())
            );
        }
    }
    for length in [0.5, 10.0, 120.0, 1000.0] {
        for parameter in [10.0, 1000.0, 10_000.0] {
            let hangs = span_curve(length, 0.25 * length, parameter, 21).len() == 21;
            assert_eq!(hangs, length / (2.0 * parameter) <= 50.0, "{length} {parameter}");
        }
    }
}

#[test]
fn a_section_behaves_as_its_ruling_span() {
    assert_eq!(ruling_span(&[40.0]), Some(40.0));
    assert!(near(ruling_span(&[30.0, 40.0, 50.0]).unwrap(), 1800.0_f64.sqrt()));
    for lengths in [
        &[][..],
        &[40.0, 0.0],
        &[40.0, -5.0],
        &[40.0, f64::NAN],
        &[40.0, f64::INFINITY],
    ] {
        assert_eq!(ruling_span(lengths), None);
    }
}

const WIRE: &str = "conductor AsXSn4x70 diameter 31.2 mass 941 cores 4 section 70 modulus 59000 expansion 2.3e-05 stress 15.4 temperature -5 ";

fn read(text: &str) -> Result<Line, String> {
    let words: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
    Line::read(&mut Words::new(&words), DVec3::X * 1000.0)
}

#[test]
fn a_line_is_read_as_it_is_written() {
    let text = format!(
        "{WIRE} colour 30 30 31 point 10 8.5 -4.25 pole s1 point 50 8.75 -4.25 pole S2 anchor point 70 8 0 Anchor point 88.5 8.2 2"
    );
    let line = read(&text).unwrap();
    assert!(near(line.wire.diameter, 0.0312) && near(line.wire.mass, 0.941) && near(line.wire.area, 70e-6));
    assert!(near(line.wire.modulus, 59e9) && near(line.wire.stress, 15.4e6));
    assert_eq!(
        (line.wire.cores, line.wire.reference_load, line.colour),
        (4, 1.0, [30, 30, 31])
    );
    let points: Vec<(f64, &str, bool)> = line
        .points
        .iter()
        .map(|point| (point.at.x, &*point.pole, point.anchor))
        .collect();
    assert_eq!(
        points,
        [
            (1010.0, "s1", false),
            (1050.0, "S2", true),
            (1070.0, "", true),
            (1088.5, "", false)
        ]
    );
}

#[test]
fn a_broken_line_is_told() {
    let whole =
        "conductor x diameter 1 mass 1 cores 1 section 1 modulus 1 expansion 1 stress 1 temperature 0";
    let cases = [
        (format!("{whole} point 0 0 0"), "two points"),
        (
            whole.replace("cores 1", "cores 2.5") + " point 0 0 0 point 1 0 0",
            "whole number",
        ),
        (
            "conductor x diameter 1 mass 1 cores 1 point 0 0 0 point 1 0 0".to_owned(),
            "incomplete",
        ),
        ("conductor x diameter 1 mass q".to_owned(), "isn't a number"),
        ("point 0 0 0 point 10 0 0".to_owned(), "conductor is missing"),
        (format!("{whole} tower 3 point 0 0 0"), "\"tower\""),
        (format!("{whole} point 0 x 0 point 1 0 0"), "three numbers"),
        (format!("{whole} point 0 0 0 point 1 0 0 pole"), "pole of point 2"),
        (format!("{whole} point 0 0 0 point 1 0 0 colour 1 2"), "colour"),
        ("conductor".to_owned(), "code of the conductor"),
    ];
    for (text, reason) in cases {
        let fault = read(&text).unwrap_err();
        assert!(fault.contains(reason), "{text}: {fault}");
    }
}

#[test]
fn one_stress_from_anchor_to_anchor() {
    let line = |points: &[(f64, bool)]| {
        let points: String = points
            .iter()
            .map(|(x, anchor)| format!("point {x} 8 0 {}", if *anchor { "anchor " } else { "" }))
            .collect();
        read(&format!("{WIRE} {points}")).unwrap()
    };
    let of = |line: &Line, lengths: &[f64]| stress_at(&line.wire, ruling_span(lengths).unwrap(), 15.0, 1.0);
    let whole = line(&[(0.0, false), (30.0, false), (70.0, false), (120.0, false)]);
    let stresses = whole.stresses(15.0, 1.0);
    assert!(
        stresses.len() == 3
            && stresses
                .iter()
                .all(|stress| near(*stress, of(&whole, &[30.0, 40.0, 50.0])))
    );
    let parted = line(&[(0.0, true), (30.0, true), (70.0, false), (120.0, true)]);
    let stresses = parted.stresses(15.0, 1.0);
    assert!(near(stresses[0], of(&parted, &[30.0])) && near(stresses[1], of(&parted, &[40.0, 50.0])));
    assert_eq!(stresses[1], stresses[2]);
    // two points on one pole: nothing hangs there
    let pole = line(&[(0.0, false), (30.0, true), (30.0, true), (70.0, false)]);
    let stresses = pole.stresses(15.0, 1.0);
    assert_eq!(stresses[1], 0.0);
    assert!(pole.curve(1, stresses[0], 1.0, 9).is_empty() && pole.curve(0, stresses[0], 1.0, 9).len() == 9);
}

#[test]
fn a_line_crosses_a_track_in_plan() {
    let line = read(&format!("{WIRE} point -1000 7 0 point -960 7 0 point -960 7 40")).unwrap();
    let crosses =
        |a: [f64; 2], b: [f64; 2]| line.crosses(DVec3::new(a[0], 5.8, a[1]), DVec3::new(b[0], 50.0, b[1]));
    assert!(crosses([20.0, -10.0], [20.0, 10.0]) && crosses([30.0, 20.0], [50.0, 20.0]));
    assert!(!crosses([50.0, -10.0], [50.0, 10.0]) && !crosses([0.0, 3.0], [30.0, 3.0]));
}

fn build(family: Family, code: &str) -> Built {
    let spec = PoleSpec {
        family,
        code: code.to_owned(),
        ..PoleSpec::default()
    };
    spec.build(&catalog(), Detail::Near)
        .unwrap_or_else(|fault| panic!("{code}: {fault}"))
}

/// The lowest and the highest place of what is of a material.
fn heights(built: &Built, material: Material) -> (f32, f32) {
    let shape = built
        .shapes
        .iter()
        .find(|shape| shape.material == material)
        .unwrap();
    let heights = || shape.vertices.iter().map(|vertex| vertex.position.y);
    (
        heights().fold(f32::MAX, f32::min),
        heights().fold(f32::MIN, f32::max),
    )
}

#[test]
fn a_pole_is_as_high_as_its_length_less_what_is_in_the_ground() {
    let spun = build(Family::Spun, "E10,5/12");
    assert!(near(spun.height, 8.5));
    assert_eq!(heights(&spun, Material::Concrete), (-0.5, 8.5));
    let top = spun.shapes[0]
        .vertices
        .iter()
        .filter(|vertex| vertex.position.y > 8.499);
    let radius = top
        .map(|vertex| vertex.position.x.hypot(vertex.position.z))
        .fold(0.0, f32::max);
    assert!((radius - 0.109).abs() < 1e-4);
    assert!(near(build(Family::Zn, "ZN10/200").height, 8.2));
    let flange = build(Family::Steel, "S-80");
    assert_eq!((flange.depth, flange.height), (0.0, 8.0));
    assert_eq!(heights(&flange, Material::Concrete), (-0.5, 0.02));
    let buried = build(Family::Steel, "SSO80");
    assert!(near(buried.depth, 1.1) && near(buried.height, 8.0));
    let deeper = |code: &str, depth| {
        let spec = PoleSpec {
            family: Family::Steel,
            code: code.to_owned(),
            depth: Some(depth),
            ..PoleSpec::default()
        };
        spec.build(&catalog(), Detail::Far)
    };
    assert!(near(deeper("SSO80", 1.5).unwrap().height, 7.6));
    assert!(deeper("S-80", 1.0).unwrap_err().0.contains("flange") && deeper("S-80", 0.0).is_ok());
    assert!(deeper("SSO80", 9.1).is_err() && deeper("E12/10", 1.0).is_err());
}

#[test]
fn a_pole_of_two_branches_is_open_between_them() {
    let pole = build(Family::Zn, "ZN10/200");
    let opening = 0.5 * (3.06 + 3.06 + (7.84 - 3.06 - 8.0 * 0.06) / 9.0) - 1.8;
    let shape = &pole.shapes[0];
    // no triangle over that height goes through the middle of the side along the line
    let through = shape.indices.as_chunks::<3>().0.iter().any(|corners| {
        let corners = [0, 1, 2].map(|corner| shape.vertices[corners[corner] as usize].position);
        let range = |axis: usize| {
            let values = corners.map(|corner| f64::from(corner[axis]));
            (
                values.iter().copied().fold(f64::MAX, f64::min),
                values.iter().copied().fold(f64::MIN, f64::max),
            )
        };
        let ((low, high), (left, right)) = (range(1), range(0));
        low < opening && high > opening && left < -0.01 && right > 0.01
    });
    assert!(!through);
}

fn with(fitting: Fitting, lamps: Vec<LampSpec>) -> PoleSpec {
    PoleSpec {
        code: "E12/10".to_owned(),
        fitting,
        lamps,
        ..PoleSpec::default()
    }
}

#[test]
fn conductors_are_fixed_where_the_fittings_hold_them() {
    let catalog = catalog();
    let bundle = with(Fitting::Clamp("ABC".to_owned()), Vec::new());
    let built = bundle.build(&catalog, Detail::Near).unwrap();
    let [fixing] = built.fixings[..] else { panic!() };
    assert!(near(fixing.y, 10.0 - 0.30 - 0.12) && fixing.x == 0.0 && fixing.z > 0.22);
    let phases = with(Fitting::Crossarm("SN".to_owned()), Vec::new())
        .build(&catalog, Detail::Near)
        .unwrap();
    let places: Vec<f64> = phases.fixings.iter().map(|fixing| fixing.z).collect();
    assert_eq!(places, [-0.80, 0.35, 0.80]);
    assert!(near(phases.fixings[0].y, 10.0 - 0.25 + 0.08 + 0.21));
    let turned = PoleSpec {
        at: DVec3::new(100.0, 5.0, 0.0),
        yaw: 90.0,
        ..bundle
    };
    let place = turned.nearest_fixing(&built, DVec3::ZERO).unwrap();
    assert!((place - DVec3::new(100.0 + fixing.z, 5.0 + fixing.y, 0.0)).length() < 1e-9);
    assert!(
        with(Fitting::Clamp("no".to_owned()), Vec::new())
            .build(&catalog, Detail::Near)
            .is_err()
    );
}

fn lamp(arm: &str, lamp: &str, heading: f64) -> LampSpec {
    LampSpec {
        arm: arm.to_owned(),
        lamp: lamp.to_owned(),
        heading,
        ..LampSpec::default()
    }
}

fn lighting(lamps: Vec<LampSpec>) -> Result<Built, String> {
    let spec = PoleSpec {
        family: Family::Lighting,
        code: "EOP10,5".to_owned(),
        lamps,
        ..PoleSpec::default()
    };
    spec.build(&catalog(), Detail::Near).map_err(|fault| fault.0)
}

#[test]
fn a_lamp_shines_as_its_sheet_says() {
    let pole = lighting(vec![
        lamp("W150/5", "LED110", 0.0),
        lamp("W150/5", "SON150", 180.0),
    ])
    .unwrap();
    let [first, second] = pole.lights[..] else {
        panic!()
    };
    assert!(first.direction.y < -math::cos(0.1) && first.at.z > 1.0 && second.at.z < -1.0);
    assert_eq!(
        (first.cone.falloff, first.cone.hotspot, second.cone.falloff),
        (120.0, 60.0, 130.0)
    );
    // 9680 lm over the cone of 120 degrees, pi steradians, against 3183 cd
    assert!(near(first.power, 100.0 * 9680.0 / std::f64::consts::PI / 3183.0));
    assert!(first.colour[0] == 255.0 && first.colour[2] < first.colour[1] && first.colour[2] > 150.0);
    assert!(
        pole.feet
            .iter()
            .all(|foot| near(foot.y, pole.height) && foot.x == 0.0 && foot.z == 0.0)
    );
    // half of the light of its bulb comes out
    let solid = std::f64::consts::TAU * (1.0 - math::cos(65.0_f64.to_radians()));
    assert!(near(second.power, 100.0 * 8300.0 / solid / 3183.0));
}

#[test]
fn the_colour_of_a_light_follows_its_temperature() {
    let sodium = colour_of(2000.0);
    assert!(sodium[0] == 255.0 && sodium[1] > sodium[2] && sodium[2] < 60.0);
    assert!(colour_of(6600.0).iter().all(|part| *part > 245.0));
    let cold = colour_of(10_000.0);
    assert!(cold[2] == 255.0 && cold[0] < 255.0);
}

#[test]
fn a_lamp_is_tilted_and_mounted_within_limits() {
    let set = |arm: &str, name: &str, tilt: Option<f64>, roll: f64, turn: f64| {
        let spec = LampSpec {
            tilt,
            roll,
            turn,
            ..lamp(arm, name, 0.0)
        };
        lighting(vec![spec])
    };
    let tilt = |arm: &str, name: &str, tilt: Option<f64>| {
        let light = set(arm, name, tilt, 0.0, 0.0).unwrap().lights[0];
        math::acos(-light.direction.y).to_degrees()
    };
    assert!(near(tilt("W150/5", "SON150", None), 20.0));
    assert!(near(tilt("W150/0", "SET", Some(0.0)) + 1.0, 1.0));
    assert!(near(tilt("W150/5", "SET", None), 5.0) && near(tilt("W150/5", "SET", Some(10.0)), 15.0));
    assert!(set("W150/20", "STEEP", None, 0.0, 0.0).is_err());
    for wrong in [20.0, -5.0] {
        assert!(set("W150/5", "SET", Some(wrong), 0.0, 0.0).is_err());
    }
    let rolled = set("W150/0", "LED110", None, 10.0, 0.0).unwrap().lights[0];
    assert!(
        near(rolled.direction.x.abs(), math::sin(10.0_f64.to_radians())) && rolled.direction.z.abs() < 1e-9
    );
    assert!(
        set("W150/0", "LED110", None, 10.6, 0.0).is_err()
            && set("W150/0", "LED110", None, 0.0, -12.0).is_err()
    );
}

/// An arm stays clear under the conductors, and nothing is too low over the ground.
#[test]
fn an_arm_stays_clear() {
    let catalog = catalog();
    let clamp = || Fitting::Clamp("ABC".to_owned());
    for arm in ["W150/0", "W150/20"] {
        let built = with(clamp(), vec![lamp(arm, "SON150", 0.0)])
            .build(&catalog, Detail::Near)
            .unwrap();
        let of_lamp = built
            .shapes
            .iter()
            .filter(|shape| shape.material == Material::PaintedSteel);
        let top = of_lamp
            .flat_map(|shape| &shape.vertices)
            .map(|vertex| vertex.position.y)
            .fold(0.0, f32::max);
        assert!(f64::from(top) <= built.fixings[0].y - 0.6 + 1e-6, "{arm} {top}");
        assert!(built.feet[0].z > 0.1);
    }
    let low = PoleSpec {
        depth: Some(8.5),
        ..with(clamp(), Vec::new())
    };
    assert!(
        low.build(&catalog, Detail::Near)
            .unwrap_err()
            .0
            .contains("lower than 4")
    );
}

#[test]
fn a_pole_is_read_as_it_is_written() {
    let read = |text: &str| {
        let words: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
        PoleSpec::read(&mut Words::new(&words), DVec3::ZERO)
    };
    let text = "1 2 3 45 model a.t3d family Lighting code EOP10,5 depth 1.7 fitting crossarm SN lamp W150/5 SET 90 tilt 5 roll -2 lamp W150/0 LED110 270 turn 3 material a\\b lean 1 -2 lights 1";
    let pole = read(text).unwrap();
    assert_eq!(
        (pole.at, pole.yaw, pole.family),
        (DVec3::new(1.0, 2.0, 3.0), 45.0, Family::Lighting)
    );
    assert_eq!(
        (pole.depth, &pole.fitting),
        (Some(1.7), &Fitting::Crossarm("SN".to_owned()))
    );
    let lamps: Vec<_> = pole
        .lamps
        .iter()
        .map(|lamp| (lamp.heading, lamp.tilt, lamp.roll, lamp.turn))
        .collect();
    assert_eq!(lamps, [(90.0, Some(5.0), -2.0, 0.0), (270.0, None, 0.0, 3.0)]);
    assert_eq!(
        (&*pole.material, pole.lean.to_array(), pole.lights),
        ("a/b", [1.0, -2.0], 1.0)
    );
    for (text, reason) in [
        ("1 2 3", "four numbers"),
        ("1 2 3 4", "code is missing"),
        ("1 2 3 4 family wood", "wood"),
        ("1 2 3 4 fitting hook x", "hook"),
        ("1 2 3 4 lamp a b x", "heading"),
        ("1 2 3 4 lamp a b 1 tilt", "tilt"),
        ("1 2 3 4 depth", "depth"),
        ("1 2 3 4 bogus", "bogus"),
    ] {
        let fault = read(text).unwrap_err();
        assert!(fault.contains(reason), "{text}: {fault}");
    }
}

proptest! {
    #[test]
    fn garbage_in_a_catalogue_is_told(text in "(pole_spun|pole_zn|arm|conductor|luminaire|clamp|crossarm|source|x)( [a-z_\"=#0-9./,-]{0,20}){0,12}\n") {
        let catalog = Catalog::parse(&text);
        prop_assert!(catalog.remarks.len() <= 30);
    }

    #[test]
    fn garbage_in_an_entry_is_told(words in prop::collection::vec(prop::sample::select(vec![
        "conductor", "diameter", "mass", "cores", "section", "modulus", "expansion", "stress", "temperature", "load", "point",
        "pole", "anchor", "colour", "1", "-3", "1e300", "nan", "x", "family", "zn", "code", "lamp", "tilt", "fitting", "clamp",
        "depth", "lean",
    ]), 0..60)) {
        let words: Vec<String> = words.into_iter().map(str::to_owned).collect();
        let _ = PoleSpec::read(&mut Words::new(&words), DVec3::ZERO);
        if let Ok(line) = Line::read(&mut Words::new(&words), DVec3::ZERO) {
            for (span, stress) in line.stresses(10.0, 1.0).into_iter().enumerate() {
                let curve = line.curve(span, stress, 1.0, 10);
                prop_assert!(curve.iter().all(|point| point.is_finite()));
            }
        }
    }
}

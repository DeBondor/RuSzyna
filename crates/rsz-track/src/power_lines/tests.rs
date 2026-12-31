// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_powerline_span.cpp, tests/unit/test_powerline_fit.cpp,
// tests/unit/test_powerline_model.cpp, tests/unit/test_powerline_catalog.cpp
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI, SQRT_2};

use rsz_core::glam::{DVec2, DVec3};
use rsz_model::{LoadOptions, Model, t3d};
use rsz_scenery::world::{FileState, Listing};
use rsz_scenery::{Options, Scenery};
use rsz_text::{Diagnostics, Files, MemoryFiles};

use super::*;
use crate::catenary::Detail;
use crate::catenary::powerline::{
    Built, Family, Fitting, LampSpec, PoleSpec, PowerLines, catenary_parameter, mid_sag, stress_at,
};
use crate::catenary::solid::Material;

/// A catalogue written for the tests, with sizes as those of the original's cases.
const CATALOG: &str = "source s url=u title=t
pole_spun E10/2 length=10 force=2.5 break=4.5 top=173 base=323 mass=900 src=s
pole_spun E12/2 length=12 force=2.5 break=4.5 top=173 base=353 mass=1300 src=s
pole_spun E12/6 length=12 force=6 break=10.8 top=218 base=398 mass=1700 src=s
pole_spun E12/6c length=12 force=6 break=10.8 top=173 base=353 mass=1500 src=s
pole_spun E12/10 length=12 force=10 break=18 top=218 base=398 mass=1650 src=s
pole_zn ZN length=10 top_a=100 top_b=150 base_c=170 base_d=250 force_x=246 force_y=135 mass=615 openings_from=0.2 openings_to=0.7 openings=9 tie=60 src=s
pole_lighting EOP length=10.5 top=150 base=352 upper=262 lower=285 step=3500 force=2.5 break=4.5 mass=1000 src=s
pole_steel S80 mount=flange foundation=F plinth=300 bolts=200 height=8 top=60 base=161 wall=3 mass=69 moment=4 src=s
arm W150 reach=150 tilt=5 height=60 mass=4 tube=48.3 vertical=300 bend=170 src=s
arm W100 reach=100 tilt=5 height=60 mass=4 tube=48.3 vertical=300 bend=170 src=s
conductor bundle kind=bundle cores=4 area=70 diameter=31.2 mass=941 modulus=59000 expansion=0.000023 stress=15.4 temperature=-5 src=s
conductor bare kind=bare cores=1 area=57 diameter=9.6 mass=195 modulus=77000 expansion=0.0000189 stress=95 temperature=-5 load=2.6 src=s
luminaire BOX maker=m name=n power=150 flux=16600 cct=2000 tilt=0 spigot=42-60 length=635 width=375 height=195 src=s
luminaire MODULE maker=m name=n power=125 flux=6200 cct=4000 colour=BFDDC3 tilt=0 spigot=42-60 length=840 width=220 height=161 model=lamps/module skin=lamps/blue src=s
luminaire OWN maker=m name=n power=125 flux=6200 cct=4000 tilt=0 spigot=42-60 length=600 width=200 height=100 model=lamps/own fit_axis=-y fit_lit=light_on fit_unlit=glass_off src=s
luminaire GONE maker=m name=n power=125 flux=6200 cct=4000 tilt=0 spigot=42-60 length=600 width=200 height=100 model=lamps/gone src=s
embedment spun depth=2.0 src=s
embedment zn depth=1.8 src=s
embedment lighting depth=1.6 src=s
clearance ground_lv height=5.0 src=s
clearance arm_conductors height=0.6 src=s
clearance fittings_ground height=4.0 src=s
clamp ABC drop=0.30 offset=0.12 width=60 height=120 depth=80 src=s
photometry light reference=3183 src=s
";

fn catalog() -> PowerCatalog {
    let catalog = PowerCatalog::parse(CATALOG, &[]);
    assert_eq!(catalog.remarks, []);
    catalog
}

#[track_caller]
fn near(value: f64, expected: f64) {
    assert!(
        (value - expected).abs() <= 1e-5 * expected.abs().max(1.0),
        "{value} isn't {expected}"
    );
}

fn pull(angle: f64, height: f64) -> Pull {
    Pull {
        toward: DVec2::new(rsz_core::math::cos(angle), rsz_core::math::sin(angle)),
        tension: 4000.0,
        height,
    }
}

#[test]
fn the_pulls_of_a_line_bend_its_poles_as_the_line_turns() {
    near(equivalent_top_force(&[pull(0.0, 8.0), pull(PI, 8.0)], 8.0), 0.0);
    near(equivalent_top_force(&[pull(0.0, 8.0)], 8.0), 4000.0);
    near(equivalent_top_force(&[pull(0.0, 8.0)], 10.0), 3200.0);
    near(
        equivalent_top_force(&[pull(0.0, 8.0), pull(FRAC_PI_2, 8.0)], 8.0),
        4000.0 * SQRT_2,
    );
    let turn = PI / 9.0;
    let bend = equivalent_top_force(&[pull(0.0, 8.0), pull(PI - turn, 8.0)], 8.0);
    near(bend, 2.0 * 4000.0 * rsz_core::math::sin(turn / 2.0));
    near(equivalent_top_force(&[pull(0.0, 8.0)], 0.0), 0.0);
}

#[test]
fn a_round_pole_bears_its_force_every_way_and_one_of_two_branches_the_weaker_way() {
    let round = |height| Strength {
        along: 5000.0,
        across: 5000.0,
        height,
        round: true,
    };
    let end = [pull(0.0, 8.0)];
    let told = |pulls: &[Pull], strength: Strength, yaw: f64| {
        let bending = bending_of(pulls, &strength, yaw).expect("its strength is given");
        (bending.force, bending.bears)
    };
    let check = |(force, bears): (f64, f64), expected: (f64, f64)| {
        near(force, expected.0);
        near(bears, expected.1);
    };
    check(told(&end, round(8.0), 0.0), (4000.0, 5000.0));
    check(told(&end, round(10.0), 0.0), (3200.0, 5000.0));
    let zn = Strength {
        along: 6000.0,
        across: 3000.0,
        height: 8.0,
        round: false,
    };
    check(told(&end, zn, 0.0), (4000.0, 6000.0));
    check(told(&end, zn, 90.0), (4000.0, 3000.0));
    check(told(&[pull(FRAC_PI_4, 8.0)], zn, 0.0), (4000.0 / SQRT_2, 3000.0));
    assert_eq!(bending_of(&end, &Strength::default(), 0.0), None);
    assert_eq!(bending_of(&end, &round(0.0), 0.0), None);
}

#[test]
fn the_least_clearance_is_the_sag_under_the_supports() {
    let catalog = catalog();
    let wire = catalog.catalog.conductor("bundle").expect("it is there");
    let parameter = |length| catenary_parameter(wire, stress_at(wire, length, 40.0, 1.0), 1.0);
    let sag = mid_sag(50.0, 0.0, parameter(50.0)).expect("it hangs");
    let clear = |length, ground| least_clearance(length, 0.0, parameter(50.0_f64.max(length)), ground);
    let level = clear(50.0, [-8.0; 2]).expect("it hangs");
    assert!((level - (8.0 - sag)).abs() < 1e-9);
    let slope = clear(50.0, [-8.0, -6.0]).expect("it hangs");
    assert!(slope < level && slope > 6.0 - sag);
    assert!(clear(90.0, [-8.0; 2]).expect("it hangs") < level);
    assert_eq!(clear(0.0, [-8.0; 2]), None);
}

#[test]
fn a_conductor_is_checked_bare_and_under_its_ice() {
    let catalog = catalog();
    let [bundle, bare] = ["bundle", "bare"].map(|code| catalog.catalog.conductor(code).expect("it is there"));
    let state = |temperature, load| WireState { temperature, load };
    assert_eq!(wire_states(bundle, 40.0), [state(40.0, 1.0)]);
    assert_eq!(wire_states(bare, 40.0), [state(40.0, 1.0), state(-5.0, 2.6)]);
    let parameter = catenary_parameter(bare, stress_at(bare, 50.0, -5.0, 2.6), 2.6);
    assert_eq!(
        clearance_in(bare, 50.0, state(-5.0, 2.6), 50.0, 0.0, [-8.0; 2]),
        least_clearance(50.0, 0.0, parameter, [-8.0; 2])
    );
    for wire in [bundle, bare] {
        let cold = tension_of(wire, stress_at(wire, 40.0, -25.0, 1.0));
        let ice = tension_of(wire, stress_at(wire, 40.0, -5.0, wire.reference_load));
        assert_eq!(greatest_tension(wire, 40.0, -25.0), cold.max(ice));
    }
    // the ice pulls more on the bare one, the cold on the bundle, which has none
    assert!(greatest_tension(bare, 40.0, -25.0) > tension_of(bare, stress_at(bare, 40.0, 40.0, 1.0)));
}

#[test]
fn the_weakest_pole_holding_the_force_is_picked() {
    let catalog = catalog();
    let pick = |length, force| catalog.pick_spun(length, force).map(|pole| &*pole.code);
    assert_eq!(pick(12.0, 1500.0), Some("E12/2"));
    // of two which hold 6 kN the lighter
    assert_eq!(pick(12.0, 5000.0), Some("E12/6c"));
    assert_eq!(pick(12.0, 9000.0), Some("E12/10"));
    assert_eq!(pick(12.0, 11_000.0), None);
    assert_eq!(pick(11.0, 1000.0), None);
}

#[test]
fn the_strength_of_a_pole_is_given_at_its_top() {
    let catalog = catalog();
    let told = |family, code: &str, depth| {
        let strength = catalog.strength(&PoleSpec {
            family,
            code: code.to_owned(),
            depth,
            ..PoleSpec::default()
        })?;
        Some((
            strength.along.round(),
            strength.across.round(),
            strength.height,
            strength.round,
        ))
    };
    assert_eq!(
        told(Family::Spun, "E12/6", None),
        Some((6000.0, 6000.0, 10.0, true))
    );
    assert_eq!(
        told(Family::Spun, "E12/6", Some(3.0)),
        Some((6000.0, 6000.0, 9.0, true))
    );
    assert_eq!(told(Family::Zn, "ZN", None), Some((2460.0, 1350.0, 8.2, false)));
    // 4 kNm at the foot of 8 m
    assert_eq!(told(Family::Steel, "S80", None), Some((500.0, 500.0, 8.0, true)));
    assert_eq!(told(Family::Spun, "E13", None), None);
}

fn lamps(arm: &str, lamp: &str, headings: &[f64]) -> Vec<LampSpec> {
    let spec = |heading: &f64| LampSpec {
        arm: arm.to_owned(),
        lamp: lamp.to_owned(),
        heading: *heading,
        ..LampSpec::default()
    };
    headings.iter().map(spec).collect()
}

fn clash(family: Family, code: &str, fitting: Fitting, lamps: Vec<LampSpec>) -> Option<(usize, usize)> {
    let catalog = catalog();
    let spec = PoleSpec {
        family,
        code: code.to_owned(),
        fitting,
        lamps,
        ..PoleSpec::default()
    };
    let built = spec
        .build(&catalog.catalog, Detail::Near)
        .expect("it can be made");
    lamps_clash(&catalog, &spec, &built.feet)
}

#[test]
fn lamps_of_one_pole_which_run_into_each_other_are_told() {
    let head = |headings: &[f64]| {
        clash(
            Family::Lighting,
            "EOP",
            Fitting::None,
            lamps("W150", "BOX", headings),
        )
    };
    // the straight part a double arm shares isn't one
    assert_eq!(head(&[0.0, 180.0]), None);
    assert_eq!(head(&[0.0, 90.0]), None);
    assert_eq!(head(&[0.0, 0.0]), Some((0, 1)));
    assert_eq!(head(&[90.0, 0.0, 20.0]), Some((1, 2)));
    let side = |headings: &[f64]| {
        let clamp = Fitting::Clamp("ABC".to_owned());
        clash(Family::Spun, "E10/2", clamp, lamps("W100", "BOX", headings))
    };
    assert_eq!(side(&[90.0, 270.0]), None);
    assert_eq!(side(&[90.0, 95.0]), Some((0, 1)));
    assert_eq!(side(&[90.0]), None);
}

const FRAME: &str = "Anim: false Ambient: 255 255 255 Diffuse: 255 255 255 Specular: 0 0 0 SelfIllum: false\n\
    Wire: false WireSize: 1 Opacity: 100 Map: none MaxDistance: 300 MinDistance: 0 Transform:\n 1 0 0 0 0 1 0 0 0 0 1 0";

/// A lamp of its own as in the test of the original: a body 0.6 m along its `-y` from its origin, a lit part under it, a dark glass and a
/// light.
fn own_lamp() -> String {
    let triangle = "0.05 0.05 0 1 0\n0 -0.05 0 0 1\n";
    format!(
        "Parent: none Type: Mesh Name: Body {FRAME} 0 0 0.1 1\nNumVerts: 6\n\
        0\n-0.1 0 0 0 0\n0.1 0 0 1 0\n0.1 -0.6 0 1 1\n0\n-0.1 0 0 0 0\n0.1 -0.6 0 1 1\n-0.1 -0.6 0 0 1\n\
        Parent: Body Type: Mesh Name: Light_On {FRAME} 0 -0.4 -0.05 1\nNumVerts: 3\n0\n-0.05 0.05 0 0 0\n{triangle}\
        Parent: Body Type: Mesh Name: glass_off {FRAME} 0 0 0 1\nNumVerts: 3\n0\n0 -0.3 0 0 0\n0 -0.5 0 1 0\n0.02 -0.4 0 1 1\n"
    )
}

/// A module as those of the original are: it hangs on `(p1)`, its parts have the number `(p3)`, and it takes the texture `(p4)`. Its body is
/// 0.84 m along `x`, and its glare is moved to 0.6, 0.02, -0.06.
fn module() -> String {
    let body = "NumVerts: 3\n0\n0 0 0 0 0\n0.84 0 0 1 0\n0 0.2 0.1 0 1\n";
    let skin = FRAME.replace("Map: none", "Map: (p4)");
    format!(
        "Parent: (p1) Type: Mesh Name: body(p3) {skin} 0 0 0 1\n{body}\
        Parent: (p1) Type: Mesh Name: light_on(p3) {FRAME} 0 0 0 1\nNumVerts: 0\n\
        Parent: (p1) Type: Mesh Name: light_off(p3) {FRAME} 0 0 0 1\n{body}\
        Parent: light_on(p3) Type: Mesh Name: glare(p3) {FRAME} 0.6 0.02 -0.06 1\n{body}"
    )
}

fn read_model(text: &str) -> Model {
    let mut files = MemoryFiles::default();
    files.insert("lamp.t3d", text);
    let diagnostics = Diagnostics::default();
    let model = t3d::read(&files, "lamp.t3d", &LoadOptions::scenery(), &diagnostics).expect("it is there");
    assert_eq!(
        diagnostics
            .list()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        [""; 0]
    );
    model
}

#[test]
fn a_fit_is_guessed_along_the_longer_side_from_the_end_at_the_origin() {
    let model = read_model(&own_lamp());
    let fit = LampFit::guess(&model);
    assert_eq!(
        (fit.axis, &*fit.lit, &*fit.unlit),
        (FitAxis::MinusY, "Light_On", "")
    );
    // the box, from 0.05 to 0.1, doesn't hold the origin: its middle
    for (value, expected) in fit.spigot.to_array().into_iter().zip([0.0, 0.0, 0.075]) {
        near(value, expected);
    }
    let measure = fit.measure(&model).expect("it has points");
    let found = [measure.low, measure.high, measure.lamp]
        .map(|at: DVec3| at.to_array())
        .concat();
    // along the arm from the spigot, the lamp under the middle of the lit part
    for (value, expected) in found
        .into_iter()
        .zip([0.0, -0.1, -0.025, 0.6, 0.1, 0.025, 0.4, 0.0, -0.025])
    {
        near(value, expected);
    }
    assert_eq!(LampFit::default().measure(&Model::default()), None);
}

#[test]
fn each_axis_lays_a_model_along_the_arm() {
    let spigot = DVec3::new(0.1, 0.2, 0.3);
    for (word, direction) in [
        ("+x", DVec3::X),
        ("-x", DVec3::NEG_X),
        ("+y", DVec3::Y),
        ("-y", DVec3::NEG_Y),
    ] {
        let axis = FitAxis::named(word).expect("it is one");
        let fit = LampFit {
            axis,
            spigot,
            ..LampFit::default()
        };
        let transform = fit.transform();
        assert!(transform.transform_point3(spigot).length() < 1e-12);
        let away = transform.transform_point3(spigot + direction);
        assert!(away.abs_diff_eq(DVec3::X, 1e-12), "{word}: {away}");
        // turned about the upright alone, and not mirrored
        near(transform.determinant(), 1.0);
        assert!(transform.transform_vector3(DVec3::Z).abs_diff_eq(DVec3::Z, 1e-12));
    }
    assert_eq!(FitAxis::named("z"), None);
}

/// Files with the folders they are in.
#[derive(Default)]
struct Folder(MemoryFiles, Vec<String>);

impl Folder {
    fn put(&mut self, path: &str, text: &str) {
        self.0.insert(path, text);
        self.1.push(path.to_owned());
    }
}

impl Files for Folder {
    fn open(&self, path: &str) -> std::io::Result<rsz_text::FileBytes> {
        self.0.open(path)
    }
}

impl Listing for Folder {
    fn folders(&self, folder: &str) -> Vec<String> {
        let below = self
            .1
            .iter()
            .filter_map(|path| path.strip_prefix(folder)?.strip_prefix('/')?.split_once('/'));
        let mut found: Vec<String> = below.map(|(name, _)| name.to_owned()).collect();
        found.sort();
        found.dedup();
        found
    }

    fn files(&self, folder: &str) -> Vec<String> {
        let inside = self
            .1
            .iter()
            .filter_map(|path| path.strip_prefix(folder)?.strip_prefix('/'));
        inside
            .filter(|name| !name.contains('/'))
            .map(str::to_owned)
            .collect()
    }

    fn state(&self, _: &str) -> Option<FileState> {
        None
    }
}

const LAMP: &str = "maker=m name=n power=70 flux=6000 cct=2000 spigot=42-60 length=700 width=300 height=200";

#[test]
fn a_catalogue_beside_the_models_adds_its_lamps_and_its_remarks_name_it() {
    let mut files = Folder::default();
    files.put("data/powerline_catalog.txt", CATALOG);
    let beside = format!(
        "source b url=y title=u\nluminaire P1 {LAMP} src=b model=set\\p1\n\
        pole_spun E9 length=9 force=6 break=10.8 top=218 base=353 mass=1058 src=b\n\
        luminaire BOX {LAMP} src=b\nluminaire P2 {LAMP} src=c\n"
    );
    files.put("models/set/powerline_catalog.txt", &beside);
    files.put(
        "models/a/b/c/d/e/f/powerline_catalog.txt",
        &format!("luminaire Q1 {LAMP} src=b\n"),
    );
    files.put(
        "models/a/b/c/d/e/f/g/powerline_catalog.txt",
        &format!("luminaire TOO_DEEP {LAMP} src=b\n"),
    );
    let read = PowerCatalog::open(&files, &files).expect("it is there");
    let lamp = |code: &str| read.catalog.lamp(code).is_some();
    assert_eq!(
        ["P1", "BOX", "Q1", "TOO_DEEP"].map(lamp),
        [true, true, true, false]
    );
    assert_eq!(read.look("P1").map(|look| &*look.model), Some("set/p1"));
    assert!(read.catalog.pole(Family::Spun, "E9").is_none());
    let told: Vec<_> = (read.remarks.iter())
        .map(|remark| (&*remark.file, remark.remark.line, remark.remark.is_fault))
        .collect();
    let set = "models/set/powerline_catalog.txt";
    assert_eq!(told, [(set, 3, false), (set, 4, true), (set, 5, true)]);
    assert!(PowerCatalog::open(&Folder::default(), &files).is_none());

    // of a code in two of them that of the first folder stays: "a/b" is before "a-b", though '-' is before '/'
    let mut two = Folder::default();
    two.put("data/powerline_catalog.txt", CATALOG);
    for folder in ["a-b", "a/b"] {
        let text = format!("luminaire R1 {LAMP} src=s model={folder}/r1\n");
        two.put(&format!("models/{folder}/powerline_catalog.txt"), &text);
    }
    let read = PowerCatalog::open(&two, &two).expect("it is there");
    assert_eq!(read.look("R1").map(|look| &*look.model), Some("a/b/r1"));
    assert_eq!(read.remarks.len(), 1);
}

#[test]
fn a_fit_with_a_fault_leaves_the_lamp_out() {
    let read = |rest: &str| {
        PowerCatalog::parse(
            &format!("source s url=u title=t\nluminaire L {LAMP} src=s {rest}\n"),
            &[],
        )
    };
    for wrong in [
        "fit_spigot=1/2/3",
        "fit_axis=+x",
        "model=a fit_axis=z",
        "model=a fit_axis=+x fit_spigot=1/2",
        "model=a fit_axis=+x fit_spigot=1/2/x",
    ] {
        let catalog = read(wrong);
        assert!(
            catalog.catalog.lamp("L").is_none() && catalog.look("L").is_none(),
            "{wrong}"
        );
        assert_eq!(
            (catalog.remarks.len(), catalog.remarks[0].remark.line),
            (1, 2),
            "{wrong}"
        );
    }
    let good = read("model=a fit_axis=-x fit_spigot=100/-20/3.5 fit_lit=on");
    assert_eq!(good.remarks, []);
    let fit = good
        .look("L")
        .and_then(|look| look.fit.clone())
        .expect("it has one");
    assert_eq!((fit.axis, &*fit.lit), (FitAxis::MinusX, "on"));
    assert!(fit.spigot.abs_diff_eq(DVec3::new(0.1, -0.02, 0.0035), 1e-12));
    assert_eq!(read("").look("L"), None);
}

/// The power lines of a scenery.
fn lines(text: &str, catalog: &PowerCatalog) -> PowerLines {
    let mut files = MemoryFiles::default();
    files.insert("scenery/a.scn", text);
    let diagnostics = Diagnostics::default();
    let scenery = Scenery::read(&files, "a.scn", &Options::default(), &diagnostics).expect("it is there");
    let lines = PowerLines::new(&scenery.entries, &catalog.catalog, &diagnostics);
    assert_eq!(
        diagnostics
            .list()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        [""; 0]
    );
    lines
}

/// How many triangles of a material a pole has.
fn triangles(built: &Built, material: impl Fn(Material) -> bool) -> usize {
    let of = built.shapes.iter().filter(|shape| material(shape.material));
    of.map(|shape| shape.indices.len() / 3).sum()
}

fn is_lamp(material: Material) -> bool {
    matches!(material, Material::PaintedSteel | Material::LampGlass(_))
}

#[test]
fn a_lamp_with_a_model_of_the_game_is_drawn_with_it_on_the_end_of_its_arm() {
    let catalog = catalog();
    let mut files = MemoryFiles::default();
    files.insert("models/lamps/module.t3d", module());
    files.insert("models/lamps/own.t3d", own_lamp());
    let text = "node 900 0 one powerpole 100 5 -20 90 family lighting code EOP \
        lamp W150 MODULE 0 lamp W150 BOX 180 lamp W150 GONE 90 lamp W150 OWN 270 endpowerpole\n\
        node 900 0 two powerpole 0 0 0 0 family lighting code EOP lamp W150 BOX 0 endpowerpole\n";
    let boxes = lines(text, &catalog);
    let mut hung = boxes.clone();
    let diagnostics = Diagnostics::default();
    let lamps = LampModels::hang(&mut hung, &catalog, &files, &diagnostics);
    // the model which isn't there is told, and its lamp stays a box
    let told: Vec<String> = diagnostics.list().iter().map(ToString::to_string).collect();
    assert!(told.len() == 1 && told[0].contains("GONE"), "{told:?}");
    assert_eq!(lamps.models.len(), 2);
    let placed: Vec<_> = lamps
        .instances(&hung)
        .map(|lamp| (lamp.pole, lamp.lamp, lamp.model))
        .collect();
    assert_eq!(placed, [(0, 0, 0), (0, 3, 1)]);
    for (before, after) in boxes.models[0].iter().zip(&hung.models[0]) {
        assert_eq!(triangles(after, is_lamp), triangles(before, is_lamp) / 2);
        let rest = |built| triangles(built, |material| !is_lamp(material));
        assert_eq!(rest(after), rest(before));
        // what is left is the box towards -z of the second lamp and that towards +x of the third
        let steel = after
            .shapes
            .iter()
            .find(|shape| shape.material == Material::PaintedSteel)
            .expect("two boxes");
        assert!(steel.vertices.iter().all(|vertex| vertex.position.z < 0.5));
        assert!(
            steel
                .indices
                .iter()
                .all(|corner| (*corner as usize) < steel.vertices.len())
        );
    }
    assert_eq!(hung.models[1], boxes.models[1]);

    // the arm of 1.5 m reaches out towards +z of the pole, which is turned by a quarter: +x of the world
    let module = lamps.instances(&hung).next().expect("it is one");
    let point = |x: f64, y: f64, z: f64| {
        // of the text, whose axes are others than those of the model
        module.at.transform_point3(DVec3::new(-x, z, y))
    };
    let end = point(0.0, 0.0, 0.0);
    near(end.x, 100.0 + 1.5);
    near(end.z, -20.0);
    let along = point(1.0, 0.0, 0.0) - end;
    let tilt = 5.0_f64.to_radians();
    assert!(
        along.abs_diff_eq(
            DVec3::new(rsz_core::math::cos(tilt), rsz_core::math::sin(tilt), 0.0),
            1e-9
        ),
        "{along}"
    );
    let up = point(0.0, 0.0, 1.0) - end;
    assert!(up.y > 0.99 && up.dot(along).abs() < 1e-9);
    assert!((point(0.0, 1.0, 0.0) - end).abs_diff_eq(up.cross(along), 1e-9));
    // its light is where the glare of the model is, and no longer under the box
    let foot = boxes.poles[0].what.turn();
    let light = |lines: &PowerLines, lamp: usize| lines.models[0][0].lights[lamp].at;
    let seen = DVec3::new(100.0, 5.0, -20.0) + foot * light(&hung, 0);
    assert!(seen.abs_diff_eq(point(0.6, 0.02, -0.06), 1e-6), "{seen}");
    assert_eq!(light(&hung, 1), light(&boxes, 1));
    // the lit parts are hidden till they are lit, and the texture is that of the catalogue
    let of = &lamps.models[0];
    let names = |ids: &[rsz_model::SubmodelId]| {
        ids.iter()
            .map(|id| of.model[*id].name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        (names(&of.lit), names(&of.dark)),
        (vec!["light_on01".to_owned()], vec!["light_off01".to_owned()])
    );
    assert!(!of.model[of.lit[0]].visible && of.model[of.dark[0]].visible);
    let body = of.model.find("body01").expect("it has one");
    assert_eq!(of.model[body].surface.to_string(), "lamps/blue");
    assert_eq!(of.texture_folder(), "textures/lamps/");

    // the one of its own lies along the arm too: its far end, 0.6 m along its -y, is that much farther out
    let own = lamps.instances(&hung).nth(1).expect("it is one");
    let far = own.at.transform_point3(DVec3::new(0.0, 0.1, -0.6))
        - own.at.transform_point3(DVec3::new(0.0, 0.1, 0.0));
    near(far.length(), 0.6);
    // towards -x of the pole, +z of the world
    assert!(far.z > 0.59, "{far}");
    assert_eq!(lamps.models[1].lit.len(), 1);
}

#[test]
fn a_line_which_could_not_stand_is_told() {
    let catalog = catalog();
    let wire = "conductor bundle diameter 31.2 mass 941 cores 4 section 70 modulus 59000 expansion 0.000023 stress 15.4 temperature -5";
    let scenery = |second: f64, code: &str, third: (f64, f64)| {
        let pole = |name: &str, x: f64, z: f64| {
            format!(
                "node -1 0 {name} powerpole {x} 0 {z} 0 family spun code {code} fitting clamp ABC endpowerpole\n"
            )
        };
        let point = |name: &str, x: f64, z: f64| format!("point {x} 9.58 {z} pole {name}\n");
        let places = [("A", 0.0, 0.0), ("B", second, 0.0), ("C", third.0, third.1)];
        let mut text: String = places.iter().map(|(name, x, z)| pole(name, *x, *z)).collect();
        text.push_str(&format!("node -1 0 wire powerline {wire}\n"));
        text.extend(places.iter().map(|(name, x, z)| point(name, *x, *z)));
        text + "endpowerline\n"
    };
    let told = |text: &str| findings(&lines(text, &catalog), &catalog);
    // straight on, in spans of 40 m: the ends of the line are the only poles which are pulled to one side
    let good = told(&scenery(40.0, "E12/10", (80.0, 0.0)));
    assert_eq!(good, []);
    // a pole of 2.5 kN is no end of a line; in the middle the pulls cancel out
    let weak = told(&scenery(40.0, "E12/2", (80.0, 0.0)));
    let names: Vec<_> = (weak.iter())
        .map(|finding| match finding {
            Finding::Bent { name, bending, .. } => {
                assert!(bending.force > 2500.0 && (bending.bears - 2500.0).abs() < 1e-6);
                &**name
            }
            other => panic!("{other}"),
        })
        .collect();
    assert_eq!(names, ["a", "c"]);
    // it turns by a quarter there
    let bent = told(&scenery(40.0, "E12/2", (40.0, 40.0)));
    assert_eq!(bent.len(), 3);
    // spans of 150 m hang into the ground
    let low = told(&scenery(150.0, "E12/10", (300.0, 0.0)));
    let spans: Vec<_> = low
        .iter()
        .filter_map(|finding| match finding {
            Finding::Low {
                span,
                height,
                least,
                iced: false,
                ..
            } => Some((*span, *height < Some(*least), *least)),
            _ => None,
        })
        .collect();
    assert_eq!(spans, [(0, true, 5.0), (1, true, 5.0)]);
    assert!(
        low[0]
            .to_string()
            .starts_with("power line \"wire\", span 0: at +40 C the conductor hangs ")
    );
}

/// The catalogue of an installation, with the cases of the original which go by its codes.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_catalogue_of_an_installation() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    let layer = rsz_vfs::Layer::scan(rsz_vfs::LayerSource::installation(std::path::Path::new(&game)));
    let layer = layer.expect("the installation can be read");
    let files = rsz_vfs::Vfs::new(vec![std::sync::Arc::new(layer)]).expect("one layer has no conflicts");
    let start = std::time::Instant::now();
    let Some(catalog) = PowerCatalog::open(&files, &files) else {
        return;
    };
    println!(
        "read in {:.2} s, {} remarks",
        start.elapsed().as_secs_f64(),
        catalog.remarks.len()
    );
    catalog
        .remarks
        .iter()
        .take(20)
        .for_each(|remark| println!("{remark}"));
    let pick = |length, force| catalog.pick_spun(length, force).map(|pole| &*pole.code);
    assert_eq!(pick(12.0, 1500.0), Some("E12/2,5"));
    assert_eq!(pick(12.0, 5000.0), Some("E12/6c"));
    assert_eq!(pick(10.5, 33_000.0), Some("E10,5/35"));
    assert_eq!((pick(10.5, 40_000.0), pick(11.0, 1000.0)), (None, None));
    // every lamp which names a model: hung, or told why not
    let mut text = String::new();
    let codes = [
        "ORZ-7",
        "ORZ-3KL",
        "ORZ-3KL-PKP",
        "OURW-250",
        "OUS-400",
        "OUSd-250",
    ];
    for (index, code) in codes.iter().enumerate() {
        let place = index * 30;
        text += &format!(
            "node -1 0 p{index} powerpole {place} 0 0 0 family lighting code EOP10,5/2,5 lamp W1-150/5 {code} 0 endpowerpole\n"
        );
    }
    let mut lines = lines(&text, &catalog);
    let diagnostics = Diagnostics::default();
    let lamps = LampModels::hang(&mut lines, &catalog, &files, &diagnostics);
    diagnostics
        .list()
        .iter()
        .take(20)
        .for_each(|fault| println!("{fault}"));
    for lamp in lamps.instances(&lines) {
        let of = &lamps.models[lamp.model];
        println!(
            "{}: {} submodels, {} lit, {} dark",
            codes[lamp.pole],
            of.model.len(),
            of.lit.len(),
            of.dark.len()
        );
    }
}

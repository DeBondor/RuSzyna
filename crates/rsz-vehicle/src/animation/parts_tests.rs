// SPDX-License-Identifier: MPL-2.0
use rsz_core::VehicleId;
use rsz_core::glam::Mat4;
use rsz_model::{Kind, Submodel};
use rsz_physics::rig::Rig;
use rsz_vehicle_def::fiz::{CurrentCollector, FizDef, SourceDetails};
use rsz_vehicle_def::mmd::{Pantographs, Wiper};

use super::*;

fn put(model: &mut Model, parent: Option<SubmodelId>, name: &str, place: Vec3) -> SubmodelId {
    let mut submodel = Submodel::new(name, Kind::Group);
    submodel.transform = Mat4::from_translation(place);
    model.add(parent, submodel)
}

fn flat(names: &[&str]) -> Model {
    let mut model = Model::default();
    for name in names {
        put(&mut model, None, name, Vec3::ZERO);
    }
    model
}

/// A vehicle of a definition, its parts, and where they are.
struct Scene {
    rig: Rig,
    id: VehicleId,
    parts: Parts,
    moves: Moves,
}

impl Scene {
    fn new(models: &Models, model: Option<&Model>, change: impl FnOnce(&mut FizDef)) -> Self {
        let mut rig = Rig::new();
        let id = rig.add_with("wagon", change);
        let parts = Parts::find(models, rig.vehicle_mut(id).definition(), model);
        let moves = parts.at_rest();
        Self {
            rig,
            id,
            parts,
            moves,
        }
    }

    fn state(&mut self) -> &mut VehicleState {
        &mut self.rig.vehicle_mut(self.id).state
    }

    fn motion(&mut self, name: &str) -> Motion {
        let vehicle = self.rig.fleet.vehicle(self.id).expect("it was put down");
        let mut motions = self
            .parts
            .motions(vehicle.definition(), &vehicle.state, &self.moves);
        motions.find(|(part, _)| part.name == name).expect(name).1
    }

    fn names(&self) -> Vec<&str> {
        self.parts.all().iter().map(|part| part.name.as_str()).collect()
    }
}

fn models() -> Models {
    Models::default()
}

#[test]
fn a_folding_door_moves_the_wing_the_one_on_it_and_its_step() {
    let mut model = Model::default();
    let wing = put(&mut model, None, "drzwi2", Vec3::ZERO);
    let larger = put(&mut model, Some(wing), "", Vec3::ZERO);
    put(&mut model, Some(larger), "stopien", Vec3::ZERO);
    let mut models = models();
    models.doors = Some("drzwi".into());
    models.animations.doors = 4;
    let mut scene = Scene::new(&models, Some(&model), |fiz| {
        fiz.doors.kind = DoorKind::Fold;
        fiz.doors.range = 80.0;
    });
    // the model has only the second one, on the right
    assert_eq!(scene.names(), ["drzwi2", "", "stopien"]);
    let doors: Vec<_> = scene.parts.all().iter().filter_map(Part::door).collect();
    let of = |piece| (2, Side::Right, piece);
    assert_eq!(
        doors,
        [of(Piece::Wing), of(Piece::Larger), of(Piece::FoldingStep)]
    );
    scene.state().doors.sides[Side::Left].position = 80.0;
    scene.state().doors.sides[Side::Right].position = 30.0;
    scene.state().doors.sides[Side::Right].fold.rock = 1.0;
    assert_eq!(
        scene.motion("drzwi2"),
        Motion::Rotate {
            axis: Vec3::Z,
            degrees: 31.0
        }
    );
    assert_eq!(
        scene.motion(""),
        Motion::Rotate {
            axis: Vec3::Z,
            degrees: -62.0
        }
    );
    assert_eq!(
        scene.motion("stopien"),
        Motion::Rotate {
            axis: Vec3::Y,
            degrees: 31.0
        }
    );
}

#[test]
fn steps_come_out_or_turn_with_their_side() {
    let mut models = models();
    models.door_steps = Some("step".into());
    models.animations.door_steps = 2;
    for shifts in [true, false] {
        let mut scene = Scene::new(&models, None, |fiz| {
            fiz.doors.step_range = 0.4;
            fiz.doors.step_shifts = shifts;
        });
        scene.state().doors.sides[Side::Left].step_position = 0.5;
        let expected = if shifts {
            Motion::Translate(Vec3::new(0.2, 0.0, 0.0))
        } else {
            Motion::turn(0.2)
        };
        assert_eq!(scene.motion("step1"), expected);
        assert_eq!(scene.parts.all()[1].door(), Some((2, Side::Right, Piece::Step)));
        let still = if shifts {
            Motion::Translate(Vec3::ZERO)
        } else {
            Motion::turn(0.0)
        };
        assert_eq!(scene.motion("step2"), still);
    }
}

#[test]
fn a_mirror_belongs_to_the_cab_it_is_at() {
    let mut model = Model::default();
    for (name, z) in [("mirror1", -8.0), ("mirror2", 8.0)] {
        put(&mut model, None, name, Vec3::new(0.0, 0.0, z));
    }
    let mut models = models();
    models.mirrors = Some("mirror".into());
    models.animations.mirrors = 2;
    let mut scene = Scene::new(&models, Some(&model), |fiz| fiz.mirrors.max_shift = 90.0);
    scene.moves.mirrors = BySide::default();
    for _ in 0..2 {
        scene.moves.mirrors[Side::Left].step(false, true, 1.0);
        scene.moves.mirrors[Side::Right].step(false, true, 0.25);
    }
    scene.state().cab.occupied = 1;
    assert_eq!(scene.motion("mirror1"), Motion::turn(0.0));
    assert_eq!(scene.motion("mirror2"), Motion::turn(45.0));
    scene.state().cab.occupied = -1;
    assert_eq!(scene.motion("mirror1"), Motion::turn(90.0));
    // with no model the first two are at the front
    scene = Scene::new(&models, None, |fiz| fiz.mirrors.max_shift = 90.0);
    scene.moves.mirrors[Side::Left].step(false, true, 1.0);
    scene.state().cab.occupied = 1;
    assert_eq!(scene.motion("mirror1"), Motion::turn(90.0));
}

#[test]
fn a_wiper_eases_at_its_ends_and_the_blade_stays_upright() {
    let mut models = models();
    let wiper = |number: usize| Wiper {
        arm: Some(format!("arm{number}")),
        second_arm: None,
        blade: Some(format!("blade{number}")),
    };
    models.wipers = vec![wiper(0), wiper(1)];
    let mut scene = Scene::new(&models, None, |fiz| fiz.wipers.angle = 60.0);
    assert_eq!(scene.parts.wipers, 2);
    scene.state().cab.wipers.fit(2);
    assert_eq!(scene.motion("arm0"), Motion::turn(0.0));
    assert_eq!(eased(60.0, 0.5), 30.0);
    assert_eq!(eased(60.0, 0.25), 9.375);
    // the ones of the other side turn the other way, their blades back
    let position = scene.rig.state(scene.id).cab.wipers.position(1);
    assert_eq!(scene.motion("blade1"), Motion::turn(eased(60.0, position)));
}

#[test]
fn buffers_go_in_unless_an_adapter_is_between_them() {
    let model = flat(&["buffer_left01", "buffer_right01", "buffer_left02"]);
    let mut scene = Scene::new(&models(), Some(&model), |_| {});
    assert_eq!(
        scene.names(),
        ["buffer_left01", "buffer_right01", "buffer_left02"]
    );
    assert_eq!(scene.motion("buffer_left01"), Motion::None);
    scene.state().couplers[End::Front].deflection = -0.1;
    assert_eq!(scene.motion("buffer_right01"), Motion::Translate(Vec3::X * -0.05));
    assert_eq!(scene.motion("buffer_left02"), Motion::None);
    // no further than they go
    scene.state().couplers[End::Front].deflection = -1.0;
    assert_eq!(
        scene.motion("buffer_right01"),
        Motion::Translate(Vec3::X * -0.105)
    );
    // pulled apart they stay where they are
    scene.state().couplers[End::Front].deflection = 0.1;
    assert_eq!(scene.motion("buffer_right01"), Motion::None);
    scene.state().couplers[End::Front].deflection = -0.1;
    scene.state().couplers[End::Front].adapter = Some(rsz_physics::couplers::state::Adapter {
        kind: rsz_dynamics::coupler::CouplerType::Screw,
        length: 0.085,
        height: 0.95,
    });
    assert_eq!(scene.motion("buffer_right01"), Motion::None);
}

#[test]
fn bogies_turn_only_when_there_are_two() {
    let one = Scene::new(&models(), Some(&flat(&["bogie1"])), |_| {});
    assert!(one.names().is_empty());
    let mut two = Scene::new(&models(), Some(&flat(&["bogie1", "boogie02"])), |_| {});
    two.moves.bogies = ByEnd([2.0, -3.0]);
    let turned = |z| Motion::RotateXyz {
        degrees: Vec3::new(0.0, 0.0, z),
        offset: Vec3::ZERO,
    };
    assert_eq!(
        (two.motion("bogie1"), two.motion("boogie02")),
        (turned(2.0), turned(-3.0))
    );
}

#[test]
fn wheels_turn_as_their_size_does_and_pendulums_with_the_crank() {
    let mut models = models();
    models.wheels = Some("wheel".into());
    models.animations.wheels = 3;
    models.wheel_kinds = vec![WheelKind::Leading, WheelKind::Driving, WheelKind::Driving];
    models.pendulums = Some("rod".into());
    models.animations.levers = 1;
    models.pendulum_amplitude = 10.0;
    let mut scene = Scene::new(
        &models,
        Some(&flat(&["wheel1", "wheel2", "rod1", "rod2"])),
        |_| {},
    );
    assert_eq!(scene.names(), ["wheel1", "wheel2", "rod1", "rod2"]);
    scene.moves.wheels = WheelAngles {
        leading: 20.0,
        driving: 40.0,
        trailing: 60.0,
    };
    let turned = |degrees| Motion::Rotate {
        axis: Vec3::X,
        degrees,
    };
    assert_eq!(
        (scene.motion("wheel1"), scene.motion("wheel2")),
        (turned(20.0), turned(40.0))
    );
    scene.state().traction.crank_angle = 0.0;
    assert_eq!(scene.motion("rod1"), turned(10.0));
    scene.state().traction.crank_angle = std::f64::consts::PI;
    assert_eq!(scene.motion("rod2"), turned(-10.0));
}

#[test]
fn a_lever_the_model_does_not_have_is_told() {
    let mut models = models();
    let lever = |name: &str| SlottedLever {
        name: name.into(),
        axle: 1,
        crank: [0.1, 0.0],
        pin: [0.0, 1.0],
    };
    models.slotted_levers = vec![lever("lever"), lever("none")];
    let scene = Scene::new(&models, Some(&flat(&["lever"])), |_| {});
    assert_eq!(scene.names(), ["lever"]);
    assert_eq!(scene.parts.missing, ["none"]);
}

fn electric(fiz: &mut FizDef) {
    fiz.power.engine.details = SourceDetails::CurrentCollector(CurrentCollector {
        count: 2,
        min_height: 0.5,
        max_height: 2.0,
        ..CurrentCollector::default()
    });
}

#[test]
fn a_pantograph_moves_its_arms_or_shows_a_clip() {
    let mut models = models();
    models.animations.pantographs = 2;
    models.pantographs = Pantographs {
        lower_arms: [Some("lower".into()), None],
        upper_arms: [Some("upper".into()), None],
        shoes: Some("shoe".into()),
        ..Pantographs::default()
    };
    let mut scene = Scene::new(&models, None, electric);
    assert_eq!(
        scene.names()[..6],
        ["lower1", "upper1", "shoe1", "lower2", "upper2", "shoe2"]
    );
    assert_eq!(scene.moves.pantographs.len(), 2);
    let folded = scene.motion("upper2");
    scene.moves.pantographs[1].wire = 1.5;
    let measures = scene.parts.pantographs[1].clone();
    scene.moves.pantographs[1].reach_wire(&measures);
    assert_ne!(scene.motion("upper2"), folded);
    assert_eq!(scene.motion("upper1"), folded);
    assert_eq!(scene.parts.clips(&scene.moves).count(), 0);
    models.pantographs.clips = Some("pant".into());
    let mut scene = Scene::new(&models, None, electric);
    assert_eq!(scene.motion("upper1"), Motion::None);
    scene.moves.pantographs[1].wire = 1.25;
    let measures = scene.parts.pantographs[1].clone();
    scene.moves.pantographs[1].reach_wire(&measures);
    let clips: Vec<_> = scene.parts.clips(&scene.moves).collect();
    assert_eq!(
        clips.iter().map(|clip| clip.0).collect::<Vec<_>>(),
        ["pant1", "pant2"]
    );
    assert_eq!(clips[0].1, 0.0);
    assert!((clips[1].1 - 0.5).abs() < 0.01, "{clips:?}");
    // the second clip isn't in the model: that pantograph keeps its arms
    scene.parts.keep_clips(|name| name == "pant1");
    assert_eq!(scene.parts.clips(&scene.moves).count(), 1);
    assert_eq!(scene.motion("upper1"), Motion::None);
    assert_ne!(scene.motion("upper2"), Motion::None);
}

#[test]
fn a_definition_which_asks_for_too_many_parts_gets_a_limit() {
    let mut models = models();
    models.wheels = Some("wheel".into());
    models.animations.wheels = i32::MAX;
    models.doors = Some("door".into());
    models.animations.doors = -5;
    let scene = Scene::new(&models, None, |_| {});
    // and the buffers and bogies, which have fixed names
    assert_eq!(scene.parts.all().len(), 256 + 6);
}

#[test]
fn the_rods_of_a_steam_engine_stay_on_the_pins_of_its_wheels() {
    use rsz_vehicle_def::fiz::Steam;
    use rsz_vehicle_def::mmd::SteamRods;

    let mut models = models();
    models.steam_rods = SteamRods {
        pistons: Some("tlok".into()),
        connecting: Some("korbowod".into()),
        links: Some("jarzmo".into()),
        eccentric: Some("mimosrod".into()),
        coupling: Some("wiazar".into()),
    };
    let steam = |fiz: &mut FizDef| {
        fiz.engine.kind = rsz_vehicle_def::fiz::EngineKind::SteamEngine;
        fiz.body.power = 1600.0;
        fiz.steam = Some(Box::new(Steam::default()));
    };
    let mut scene = Scene::new(&models, None, steam);
    let definition = scene.rig.vehicle_mut(scene.id).definition().clone();
    let rest = rod_places(&definition, 0.0).expect("it has the figures of its engine");
    let gear = &definition
        .steam
        .as_ref()
        .expect("they are there")
        .parameters()
        .valve_gear;
    // in the frame of the vehicle with the driving axle in its middle, as it stands in the model
    let at = |ahead: f64, up: f64| Vec3::new(0.0, up as f32, ahead as f32);
    for degrees in (0..360).step_by(15) {
        scene.state().traction.crank_angle = f64::from(degrees).to_radians();
        let wheel = Mat4::from_rotation_x((degrees as f32).to_radians());
        for (number, rest, crank) in [(2, &rest[0], 0.0), (1, &rest[1], -90.0_f64)] {
            let mut put = |name: &str, place: Vec3| {
                scene
                    .motion(&format!("{name}{number}"))
                    .apply(Mat4::from_translation(place))
            };
            let near = |one: Vec3, other: Vec3, what: &str| {
                assert!(
                    one.distance(other) < 2e-3,
                    "{what} {number} at {degrees}: {one} {other}"
                );
            };
            let pin = at(rest.crank_pin[0], rest.crank_pin[1]);
            let now = wheel.transform_point3(pin);
            let crosshead = at(rest.crosshead, 0.0);
            let rod = put("tlok", crosshead) * put("korbowod", Vec3::ZERO);
            near(rod.transform_point3(pin - crosshead), now, "the connecting rod");
            near(
                put("wiazar", pin).transform_point3(Vec3::ZERO),
                now,
                "the coupling rod",
            );

            // the pin of the return crank, and the foot of the link the eccentric rod goes to from there
            let back = (crank - gear.return_crank_angle).to_radians();
            let pin = at(gear.return_crank * back.cos(), -gear.return_crank * back.sin());
            let (up, ahead) = rest.eccentric_rod.sin_cos();
            let foot = pin + at(gear.eccentric_rod * ahead, gear.eccentric_rod * up);
            let pivot = at(gear.link_x, gear.link_y);
            let rod = put("jarzmo", pivot) * put("mimosrod", foot - pivot);
            near(
                rod.transform_point3(pin - foot),
                wheel.transform_point3(pin),
                "the eccentric rod",
            );
        }
    }

    // without the figures of its engine nobody knows how they move
    let scene = Scene::new(&models, None, |_| {});
    assert!(!scene.names().contains(&"tlok1"));
}

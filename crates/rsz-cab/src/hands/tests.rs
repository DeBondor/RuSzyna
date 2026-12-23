// SPDX-License-Identifier: MPL-2.0

use rsz_vehicle_def::cab::CabPlace;

use super::*;
use crate::bench::{Bench, add, locomotive};
use crate::kit::CabKit;
use crate::parts::CabParts;

#[test]
fn a_click_on_a_submodel_works_its_control() {
    let bench = Bench::new();
    let clicked = bench.cab.clicked("Przelacznik_Battery").unwrap();
    assert_eq!(clicked.control, Control::BatterySwitch);
    assert_eq!(clicked.left, Some(Command::BatteryToggle));
    let controller = bench.cab.clicked("nastawnik_glowny").unwrap();
    // dragged: the input gives the position with the command
    assert_eq!(
        (controller.left, controller.right),
        (Some(Command::MasterControllerSet), None)
    );
    assert_eq!(bench.cab.clicked("fotel"), None);
    // a needle is a control nobody can move
    let needle = bench.cab.clicked("wsk_predkosc").unwrap();
    assert_eq!(
        (needle.control, needle.left, needle.right),
        (Control::Tachometer, None, None)
    );
}

#[test]
fn the_head_stays_in_the_room() {
    let bench = Bench::new();
    let inside = Vec3::new(0.0, 3.0, 6.0);
    assert!(bench.cab.is_inside(inside));
    assert_eq!(bench.cab.clamp_inside(inside), inside);
    let out = Vec3::new(5.0, 9.0, -3.0);
    assert!(!bench.cab.is_inside(out));
    let back = bench.cab.clamp_inside(out);
    assert!(bench.cab.is_inside(back));
    assert!((back - Vec3::new(1.35, 3.25, 5.2)).length() < 1e-5, "{back}");
    // the corners the wrong way round, as some files have them: it doesn't jump between them
    let bench = Bench::changed(|_, mmd| mmd.cabs.front.as_mut().unwrap().room.reverse());
    let place = bench.cab.clamp_inside(inside);
    assert_eq!(bench.cab.clamp_inside(place), place);
}

#[test]
fn sounds_come_from_where_their_controls_are() {
    let mut def = locomotive();
    let sound = SoundDef {
        offset: None,
        ..SoundDef::default()
    };
    def.mmd
        .cab_sounds
        .insert(rsz_vehicle_def::cab::CabSound::Reverser, sound.clone());
    def.mmd
        .cab_sounds
        .insert(rsz_vehicle_def::cab::CabSound::Fade, sound.clone());
    let placed = SoundDef {
        offset: Some([1.0, 2.0, 3.0]),
        ..sound
    };
    def.mmd
        .cab_sounds
        .insert(rsz_vehicle_def::cab::CabSound::Buzzer, placed);
    let mut lever = rsz_model::Submodel::new("kierunek", rsz_model::Kind::Group);
    lever.transform = rsz_core::glam::Mat4::from_translation(Vec3::new(-0.4, 2.5, 6.4));
    let mut model = rsz_model::Model::default();
    model.add(None, lever);
    let parts = CabParts::of_models([&model], None);
    let kit = CabKit::new(&def.mmd, |_, _| parts.clone());
    let definition = rsz_physics::VehicleDefinition::new("tek4", def.fiz).unwrap();
    let bench = Bench::of(&[definition], kit, rsz_vehicle_def::fiz::Couplings(3));
    let place = |sound| bench.cab.sound(SoundSource::Cab(sound)).map(|found| found.place);
    use rsz_vehicle_def::cab::CabSound as S;
    assert!((place(S::Reverser).unwrap() - Vec3::new(-0.4, 2.5, 6.4)).length() < 1e-4);
    assert_eq!(place(S::Fade), Some(bench.cab.middle()));
    assert_eq!(place(S::Buzzer), Some(Vec3::new(1.0, 2.0, 3.0)));
    assert_eq!(place(S::SlipAlarm), None);
}

#[test]
fn the_levers_are_told_to_the_input() {
    let bench = Bench::changed(|fiz, mmd| {
        fiz.control.coupled = true;
        add(mmd, Control::Universal(4), None);
    });
    let state = bench.cab.input_state(&bench.rig.fleet);
    assert!(state.coupled_controllers);
    assert_eq!(state.universals.len(), 30);
    // the handle of the train brake starts cut off or running, somewhere on its way
    assert!((0.0..=1.0).contains(&state.train_brake));
    assert_eq!(bench.cab.place(), CabPlace::Front);
}

#[test]
fn every_command_of_the_table_of_clicks_does_something() {
    for control in Control::all() {
        for command in commands_of(control).into_iter().flatten() {
            let is_ours = crate::is_handled(command);
            assert!(is_ours, "{control:?} gives {command:?}, which no cab knows");
        }
    }
}

// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn an_instance_tells_its_vehicle_and_its_model() {
    let of = vehicle_of;
    let vehicle = |number: u64| ids::VEHICLE | 7 << 10 | number;
    assert_eq!(of(vehicle(0)), Some((VehicleId(7), VehicleModel::Main)));
    assert_eq!(of(vehicle(4)), Some((VehicleId(7), VehicleModel::Cab(1))));
    assert_eq!(
        of(vehicle(257)),
        Some((VehicleId(7), VehicleModel::Attachment(1)))
    );
    assert_eq!(of(ids::OBJECT | 5), None);
    assert_eq!(of(ids::SWITCH | 5), None);
}

#[test]
fn only_textures_of_scripts_are_asked_of_the_displays() {
    let asked = is_drawn;
    assert!(asked("make:scripts/board?a=1") && asked("display/3"));
    assert!(!asked("textures/a.dds") && !asked("dynamic/pkp/make.png"));
}

#[test]
fn a_submodel_has_one_screen_and_the_own_cab_goes_first() {
    let screen = |cab, target: &str, script: &str| ScreenDef {
        screen: Screen {
            language: Language::Lua,
            script: script.to_owned(),
            target: target.to_owned(),
            interval: None,
            parameters: Vec::new(),
        },
        cab,
    };
    let (front, rear) = (CabPlace::Front, CabPlace::Rear);
    let screens = [
        screen(front, "left", "front left"),
        screen(front, "none", "front unseen"),
        screen(rear, "LEFT", "rear left"),
        screen(rear, "right", "rear right, covered"),
        screen(rear, "right", "rear right"),
        screen(rear, "none", "rear unseen"),
    ];
    let seen = |screens, place| -> Vec<&str> {
        let seen = super::seen_screens(screens, place);
        seen.map(|screen| &*screen.script).collect()
    };
    assert_eq!(
        seen(&screens, front),
        ["front left", "front unseen", "rear right", "rear unseen"]
    );
    assert_eq!(
        seen(&screens[2..], rear),
        ["rear left", "rear right", "rear unseen"]
    );
    assert_eq!(seen(&[], front), Vec::<&str>::new());
}

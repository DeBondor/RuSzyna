// SPDX-License-Identifier: MPL-2.0

use super::*;

fn given() -> DeviceSource {
    DeviceSource::Given {
        pads: vec![
            invented_pad(0, "Made Pad One"),
            invented_pad(1, "Made Pad One"),
            invented_pad(2, "Lever"),
        ],
        ports: vec!["COM3".to_owned()],
    }
}

fn row<'v>(view: &'v DevicesView, device: Option<&str>, button: &str) -> &'v PadButtonRow {
    let pad = view
        .pads
        .iter()
        .find(|pad| pad.device.as_deref() == device)
        .unwrap();
    pad.buttons.iter().find(|row| row.button == button).unwrap()
}

#[test]
fn what_is_connected_is_shown_with_what_it_does() {
    let view = devices(&InputConfig::default(), &given(), Place::Driving);
    let names: Vec<_> = view
        .pads
        .iter()
        .map(|pad| (pad.device.as_deref(), pad.connected, pad.own))
        .collect();
    assert_eq!(
        names,
        [
            (Some("Made Pad One"), true, false),
            (Some("Lever"), true, false),
            (None, false, false)
        ]
    );
    let south = row(&view, Some("Lever"), "south");
    assert_eq!(south.action.as_ref().unwrap().action, "alerteracknowledge");
    assert!(!south.changed && row(&view, None, "left_bumper").shift);
    // the left stick has three meanings, two of them with a button held
    let layers = view.pads[0].axes.iter().filter(|row| row.axis == "left_y");
    assert_eq!(layers.clone().count(), 3);
    assert_eq!(layers.filter(|row| row.with.is_some()).count(), 2);
    assert!(view.actions.len() > 100 && view.notices.is_empty());
    assert_eq!((view.desk.ports.len(), view.head.port), (1, Some(4242)));
}

#[test]
fn a_change_is_for_one_device_and_survives_the_file() {
    let mut config = InputConfig::default();
    let wish = |device: Option<&str>, button: &str, action: Option<&str>| DeviceChange::Button {
        device: device.map(str::to_owned),
        button: button.to_owned(),
        action: action.map(str::to_owned),
        shift: false,
    };
    change(
        &mut config,
        Place::Driving,
        &wish(Some("Lever"), "south", Some("hornlowactivate")),
    )
    .unwrap();
    change(
        &mut config,
        Place::Driving,
        &wish(Some("lever"), "button20", Some("batterytoggle")),
    )
    .unwrap();
    change(&mut config, Place::Driving, &wish(Some("Lever"), "east", None)).unwrap();
    assert_eq!(config.pads.len(), 1);
    let (config, warnings) = InputConfig::from_toml(&config.to_toml());
    assert!(warnings.is_empty(), "{warnings:?}");
    let view = devices(&config, &given(), Place::Driving);
    let south = row(&view, Some("Lever"), "south");
    assert_eq!(
        (south.action.as_ref().unwrap().action.as_str(), south.changed),
        ("hornlowactivate", true)
    );
    assert_eq!(row(&view, Some("Lever"), "button20").name.en, "Button 21");
    assert_eq!(
        row(&view, Some("Made Pad One"), "south")
            .action
            .as_ref()
            .unwrap()
            .action,
        "alerteracknowledge"
    );
    let key = |config: &mut InputConfig, wish| change(config, Place::Driving, &wish).unwrap_err().message.key;
    let mut config = config;
    assert_eq!(key(&mut config, wish(None, "nose", None)), "devices.no_control");
    assert_eq!(
        key(&mut config, wish(None, "south", Some("fly"))),
        "keys.no_action"
    );
    // that is for a stick
    assert_eq!(
        key(&mut config, wish(None, "south", Some("viewturn"))),
        "devices.not_here"
    );
    let lever = Some("LEVER".to_owned());
    change(
        &mut config,
        Place::Driving,
        &DeviceChange::ResetPad { device: lever },
    )
    .unwrap();
    assert!(config.pads.is_empty());
}

#[test]
fn a_new_device_begins_with_what_counted_for_it() {
    let mut config = InputConfig::default();
    let axis = |device: Option<&str>, zone| DeviceChange::Axis {
        device: device.map(str::to_owned),
        axis: "left_y".to_owned(),
        inverted: Some(true),
        dead_zone: Some(zone),
    };
    change(&mut config, Place::Driving, &axis(None, 7.0)).unwrap();
    change(&mut config, Place::Driving, &axis(Some("Lever"), f64::NAN)).unwrap();
    let of = |name: &str| PadConfig::for_device(&config.pads, name).unwrap().axes[&PadAxis::LEFT_Y].clone();
    assert_eq!((of("Lever").dead_zone, of("Lever").inverted), (0.9, true));
    assert_eq!(of("another").dead_zone, 0.9);
    assert_eq!(config.pads.len(), 2);
}

#[test]
fn desks_heads_and_platforms() {
    let mut config = InputConfig::default();
    let desk = |port: Option<&str>, baud| DeviceChange::Desk {
        enabled: Some(true),
        port: port.map(str::to_owned),
        baud,
    };
    let mut apply = |wish: &DeviceChange| {
        change(&mut config, Place::Driving, wish).map_err(|failure| failure.message.key)
    };
    assert_eq!(apply(&desk(None, Some(7))).unwrap_err(), "devices.no_baud");
    assert_eq!(apply(&desk(None, None)).unwrap_err(), "devices.choose_port");
    apply(&desk(Some(" COM9 "), Some(9600))).unwrap();
    let motion = |address: &str, port| DeviceChange::Motion {
        enabled: Some(true),
        address: Some(address.to_owned()),
        port: Some(port),
    };
    assert_eq!(apply(&motion("", 0)).unwrap_err(), "devices.motion");
    apply(&motion("127.0.0.1", 5000)).unwrap();
    apply(&DeviceChange::Head {
        enabled: Some(true),
        port: Some(5005),
        window: None,
    })
    .unwrap();
    let view = devices(&config, &given(), Place::Walking);
    assert_eq!(
        (view.desk.port.as_str(), view.desk.baud, view.head.port),
        ("COM9", 9600, Some(5005))
    );
    assert!(view.motion.enabled && view.head.enabled);
    // the port of the desk isn't there
    assert_eq!(view.notices[0].message.key, "devices.no_port");
}

#[test]
fn the_button_which_was_pressed() {
    let rest = [invented_pad(4, "Lever")];
    let mut capture = PadCapture::new(&rest);
    assert_eq!(pressed(&mut capture, &rest), None);
    let mut held = rest.clone();
    held[0].buttons.insert(PadButton(17));
    let press = pressed(&mut capture, &held).unwrap();
    assert_eq!(
        (press.device.as_str(), press.button.as_deref()),
        ("Lever", Some("button17"))
    );
    let mut moved = rest.clone();
    moved[0].axes.insert(PadAxis::LEFT_X, 0.9);
    assert_eq!(
        pressed(&mut capture, &moved).unwrap().axis.as_deref(),
        Some("left_x")
    );
    assert_eq!(wait_for_press(&given(), &mut || false).unwrap(), None);
}

#[test]
fn every_control_has_a_name() {
    for number in 0..=255 {
        for message in [button_name(PadButton(number)), axis_name(PadAxis(number))] {
            assert!(
                !message.pl.is_empty() && !message.en.starts_with("pad."),
                "{message:?}"
            );
        }
    }
}

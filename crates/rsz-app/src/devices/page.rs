// SPDX-License-Identifier: MPL-2.0
//! The settings of the devices as a list of entries, each with its name, its kind and its value, for a page of settings.

use rsz_input::{BAUD_RATES, HeadSource, InputConfig, LockLamps, MasterLever, MotionProtocol};
use rsz_launcher_core::settings::{Choice, Setting, SettingKind};
use serde_json::{Value as Json, json};

use crate::text::{plain, say};

/// Settings which belong together, with the key of their name.
pub type Group = (&'static str, Vec<Setting>);

fn entry(id: &str, [name, help]: [&str; 2], kind: SettingKind, value: Json) -> Setting {
    Setting {
        id: id.to_owned(),
        name: say(name),
        help: say(help),
        kind,
        by_quality: false,
        advanced: false,
        usual: value.clone(),
        value,
    }
}

fn number(least: f64, most: f64, step: f64, whole: bool) -> SettingKind {
    SettingKind::Number {
        least,
        most,
        step,
        whole,
    }
}

fn choices(all: impl IntoIterator<Item = (String, rsz_launcher_core::text::Message)>) -> SettingKind {
    let choices = all.into_iter().map(|(value, name)| Choice { value, name });
    SettingKind::Choice {
        choices: choices.collect(),
    }
}

const PORT: (f64, f64) = (1024.0, 65535.0);

/// All settings of the devices. `ports` are the serial ports there are.
pub fn groups(config: &InputConfig, ports: &[String]) -> Vec<Group> {
    use SettingKind::Switch;
    let (desk, head, motion) = (&config.desk, &config.head, &config.motion);
    let port = || number(PORT.0, PORT.1, 1.0, true);

    let mut names: Vec<String> = ports.to_vec();
    if !names.contains(&desk.port) {
        // one which is unplugged now stays chosen
        names.insert(0, desk.port.clone());
    }
    let names = names.into_iter().map(|name| {
        let shown = if name.is_empty() {
            say("devices.no_port")
        } else {
            plain(name.clone())
        };
        (name, shown)
    });
    let rates = BAUD_RATES.map(|rate| (rate.to_string(), plain(rate.to_string())));
    let levers = [
        ("off", "devices.lever_off"),
        ("position", "devices.lever_position"),
        ("percent", "devices.lever_percent"),
    ];
    let lever = match desk.master {
        MasterLever::Off => "off",
        MasterLever::Position => "position",
        MasterLever::Percent => "percent",
    };
    let named = |all: &[(&str, &str)]| {
        let all = all.iter().map(|(value, key)| ((*value).to_owned(), say(key)));
        choices(all.collect::<Vec<_>>())
    };

    let mut heads = vec![
        entry(
            "devices.head.enabled",
            ["devices.head_enabled", "devices.head_enabled_help"],
            Switch,
            head.enabled.into(),
        ),
        entry(
            "devices.head.window",
            ["devices.head_window", "devices.head_window_help"],
            Switch,
            head.window.into(),
        ),
        entry(
            "devices.head.window_distance",
            ["devices.head_distance", "devices.head_distance_help"],
            number(0.3, 2.0, 0.05, false),
            head.window_distance.into(),
        ),
        entry(
            "devices.head.smoothing",
            ["devices.head_smoothing", "devices.head_smoothing_help"],
            number(0.0, 0.5, 0.01, false),
            head.smoothing.into(),
        ),
    ];
    if let HeadSource::OpenTrack {
        port: own,
        from_network,
    } = &head.source
    {
        heads.push(entry(
            "devices.head.port",
            ["devices.head_port", "devices.head_port_help"],
            port(),
            (*own).into(),
        ));
        heads.push(entry(
            "devices.head.from_network",
            ["devices.head_network", "devices.head_network_help"],
            Switch,
            (*from_network).into(),
        ));
    }

    vec![
        (
            "devices.mouse",
            vec![
                entry(
                    "devices.mouse.wheel_on_controls",
                    ["devices.wheel", "devices.wheel_help"],
                    Switch,
                    config.mouse.wheel_on_controls.into(),
                ),
                entry(
                    "devices.mouse.sensitivity",
                    ["devices.sensitivity", "devices.sensitivity_help"],
                    number(0.1, 5.0, 0.1, false),
                    config.mouse.sensitivity.into(),
                ),
                entry(
                    "devices.mouse.invert_y",
                    ["devices.invert", "devices.invert_help"],
                    Switch,
                    config.mouse.invert_y.into(),
                ),
            ],
        ),
        (
            "devices.desk",
            vec![
                entry(
                    "devices.desk.enabled",
                    ["devices.desk_enabled", "devices.desk_enabled_help"],
                    Switch,
                    desk.enabled.into(),
                ),
                entry(
                    "devices.desk.port",
                    ["devices.desk_port", "devices.desk_port_help"],
                    choices(names),
                    desk.port.clone().into(),
                ),
                entry(
                    "devices.desk.baud",
                    ["devices.desk_baud", "devices.desk_baud_help"],
                    choices(rates),
                    desk.baud.to_string().into(),
                ),
                entry(
                    "devices.desk.master",
                    ["devices.desk_master", "devices.desk_master_help"],
                    named(&levers),
                    lever.into(),
                ),
                entry(
                    "devices.card.enabled",
                    ["devices.card_enabled", "devices.card_enabled_help"],
                    Switch,
                    config.card.enabled.into(),
                ),
                entry(
                    "devices.keyboard.lock_lamps",
                    ["devices.lock_lamps", "devices.lock_lamps_help"],
                    named(&[
                        ("off", "devices.lock_lamps_off"),
                        ("resistors", "devices.lock_lamps_resistors"),
                        ("shp", "devices.lock_lamps_shp"),
                    ]),
                    config.lock_lamps.name().into(),
                ),
            ],
        ),
        ("devices.head", heads),
        (
            "devices.motion",
            vec![
                entry(
                    "devices.motion.enabled",
                    ["devices.motion_enabled", "devices.motion_enabled_help"],
                    Switch,
                    motion.enabled.into(),
                ),
                entry(
                    "devices.motion.protocol",
                    ["devices.motion_protocol", "devices.motion_protocol_help"],
                    choices([("udp".to_owned(), plain("UDP")), ("tcp".to_owned(), plain("TCP"))]),
                    match motion.protocol {
                        MotionProtocol::Udp => "udp".into(),
                        MotionProtocol::Tcp => "tcp".into(),
                    },
                ),
                entry(
                    "devices.motion.port",
                    ["devices.motion_port", "devices.motion_port_help"],
                    port(),
                    motion.port.into(),
                ),
                entry(
                    "devices.motion.gravity",
                    ["devices.motion_gravity", "devices.motion_gravity_help"],
                    Switch,
                    motion.gravity.into(),
                ),
            ],
        ),
        (
            "devices.programs",
            vec![
                entry(
                    "devices.programs.enabled",
                    ["devices.programs_enabled", "devices.programs_enabled_help"],
                    Switch,
                    config.programs.enabled.into(),
                ),
                entry(
                    "devices.programs.port",
                    ["devices.programs_port", "devices.programs_port_help"],
                    port(),
                    json!(config.programs.port),
                ),
            ],
        ),
    ]
}

/// Changes a setting by its id. False when there is no such one, or it takes no such value; nothing changed then.
pub fn set(config: &mut InputConfig, id: &str, value: &Json) -> bool {
    fn put<T>(to: &mut T, value: Option<T>) -> bool {
        let found = value.is_some();
        if let Some(value) = value {
            *to = value;
        }
        found
    }
    let switch = value.as_bool();
    let word = value.as_str();
    let within = |least: f64, most: f64| value.as_f64().filter(|number| (least..=most).contains(number));
    let port = within(PORT.0, PORT.1).map(|port| port.round() as u16);
    let head = &mut config.head;
    match id {
        "devices.mouse.wheel_on_controls" => put(&mut config.mouse.wheel_on_controls, switch),
        "devices.mouse.sensitivity" => put(&mut config.mouse.sensitivity, within(0.01, 100.0)),
        "devices.mouse.invert_y" => put(&mut config.mouse.invert_y, switch),
        "devices.desk.enabled" => put(&mut config.desk.enabled, switch),
        "devices.desk.port" => put(&mut config.desk.port, word.map(str::to_owned)),
        "devices.desk.baud" => {
            let rate = word.and_then(|word| word.parse().ok());
            put(
                &mut config.desk.baud,
                rate.filter(|rate| BAUD_RATES.contains(rate)),
            )
        }
        "devices.desk.master" => {
            let master = match word {
                Some("off") => Some(MasterLever::Off),
                Some("position") => Some(MasterLever::Position),
                Some("percent") => Some(MasterLever::Percent),
                _ => None,
            };
            put(&mut config.desk.master, master)
        }
        "devices.card.enabled" => put(&mut config.card.enabled, switch),
        "devices.keyboard.lock_lamps" => put(&mut config.lock_lamps, word.and_then(LockLamps::from_name)),
        "devices.head.enabled" => put(&mut head.enabled, switch),
        "devices.head.window" => put(&mut head.window, switch),
        "devices.head.window_distance" => put(&mut head.window_distance, within(0.1, 5.0)),
        "devices.head.smoothing" => put(&mut head.smoothing, within(0.0, 5.0)),
        "devices.head.port" | "devices.head.from_network" => {
            let HeadSource::OpenTrack {
                port: own,
                from_network,
            } = &mut head.source
            else {
                return false;
            };
            if id == "devices.head.port" {
                put(own, port)
            } else {
                put(from_network, switch)
            }
        }
        "devices.motion.enabled" => put(&mut config.motion.enabled, switch),
        "devices.motion.protocol" => {
            let protocol = match word {
                Some("udp") => Some(MotionProtocol::Udp),
                Some("tcp") => Some(MotionProtocol::Tcp),
                _ => None,
            };
            put(&mut config.motion.protocol, protocol)
        }
        "devices.motion.address" => put(&mut config.motion.address, word.map(str::to_owned)),
        "devices.motion.port" => put(&mut config.motion.port, port),
        "devices.motion.gravity" => put(&mut config.motion.gravity, switch),
        "devices.programs.enabled" => put(&mut config.programs.enabled, switch),
        "devices.programs.port" => put(&mut config.programs.port, port),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Another value than the one it has.
    fn other(setting: &Setting) -> Json {
        match &setting.kind {
            SettingKind::Switch => (!setting.value.as_bool().expect("yes or no")).into(),
            SettingKind::Number { least, most, .. } => {
                let value = setting.value.as_f64().expect("a number");
                (if value == *most { *least } else { *most }).into()
            }
            SettingKind::Text { .. } => "another".into(),
            SettingKind::Choice { choices } => {
                let mut values = choices.iter().map(|choice| Json::from(choice.value.clone()));
                values.find(|value| *value != setting.value).expect("another")
            }
        }
    }

    #[test]
    fn every_entry_can_be_changed_and_shows_it() {
        let ports = ["COM3".to_owned()];
        let start = InputConfig::default();
        for (_, settings) in groups(&start, &ports) {
            for setting in settings {
                let mut config = start.clone();
                let wanted = other(&setting);
                assert!(set(&mut config, &setting.id, &wanted), "{}", setting.id);
                let all = groups(&config, &ports);
                let now = all
                    .iter()
                    .flat_map(|(_, all)| all)
                    .find(|now| now.id == setting.id);
                let now = &now.expect("it is still there").value;
                let is_same = now == &wanted || now.as_f64().is_some() && now.as_f64() == wanted.as_f64();
                assert!(is_same, "{}: {now} for {wanted}", setting.id);
                // and it comes back from the file
                assert_eq!(
                    InputConfig::from_toml(&config.to_toml()).0,
                    config,
                    "{}",
                    setting.id
                );
                assert!(!set(&mut config, &setting.id, &json!([1])), "{}", setting.id);
            }
        }
        assert!(!set(&mut start.clone(), "devices.no.such", &true.into()));
    }
}

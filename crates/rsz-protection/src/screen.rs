// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/etcsstate.cpp
//! The state of the ETCS on board as the scripts of the cab screens read it: the `etcs_*` keys the installed screens draw
//! their DMI from.

use std::fmt::Write;

use crate::atp::Atp;
use crate::etcs::{ConditionState, EtcsConfig, EtcsLevel, GradientStep, SpeedStep, TextMessage};

/// A value of the dictionary of a screen.
#[derive(Clone, Debug, PartialEq)]
pub enum ScreenValue {
    /// Yes or no.
    Flag(bool),
    /// A whole number.
    Integer(i32),
    /// Any number.
    Number(f64),
    /// A word or a list written as a text.
    Text(String),
}

fn level_text(level: Option<EtcsLevel>) -> ScreenValue {
    ScreenValue::Text(level.map_or("?", EtcsLevel::name).to_owned())
}

/// Joins what `write` makes of each item.
fn joined<T>(items: &[T], write: impl Fn(&mut String, &T) -> std::fmt::Result) -> ScreenValue {
    let mut text = String::new();
    for item in items {
        write(&mut text, item).expect("writing into a string doesn't fail");
    }
    ScreenValue::Text(text)
}

/// The speeds of the planning: `<m from the head>:<km/h>;...`.
fn speeds_text(steps: &[SpeedStep]) -> ScreenValue {
    joined(steps, |text, step| {
        write!(text, "{:.0}:{:.0};", step.start, step.speed)
    })
}

fn gradients_text(steps: &[GradientStep]) -> ScreenValue {
    joined(steps, |text, step| {
        write!(text, "{:.0}:{:.1};", step.start, step.gradient)
    })
}

/// `<id>:<code>:<class>;...`, the class 0 auxiliary, 1 important, 2 to be acknowledged; the code without semicolons.
fn messages_text(messages: &[TextMessage]) -> ScreenValue {
    joined(messages, |text, message| {
        let class = if message.acknowledge {
            2
        } else {
            i32::from(message.important)
        };
        write!(text, "{}:{}:{class};", message.id, message.code.replace(';', ","))
    })
}

/// `<kind>:<m from the head>:<length m>:<value>:<phase>;...`, the kind and the phase as numbers.
fn conditions_text(states: &[ConditionState]) -> ScreenValue {
    joined(states, |text, state| {
        let condition = &state.condition;
        write!(
            text,
            "{}:{:.0}:{:.0}:{}:{};",
            condition.kind as i32, condition.start, condition.length, condition.value, state.phase as i32
        )
    })
}

fn levels_text(config: &EtcsConfig) -> ScreenValue {
    let mut text = String::from("0");
    for (fitted, name) in [
        (config.level1, ",1"),
        (config.level2, ",2"),
        (config.national_system, ",ntc"),
    ] {
        if fitted {
            text.push_str(name);
        }
    }
    ScreenValue::Text(text)
}

/// The keys and values of the ETCS for the screens of the cab. A vehicle without it has `etcs` alone, false. A figure there is
/// none of is -1.
pub fn etcs_screen_values(atp: &Atp) -> Vec<(&'static str, ScreenValue)> {
    use ScreenValue::{Flag, Integer, Number};

    let Some(etcs) = atp.etcs() else {
        return vec![("etcs", Flag(false))];
    };
    let display = etcs.display();
    let supervision = &display.supervision;
    let or_none = |value: Option<f64>| Number(value.unwrap_or(-1.0));
    vec![
        ("etcs", Flag(true)),
        ("etcs_powered", Flag(display.powered)),
        ("etcs_levels", levels_text(etcs.config())),
        ("etcs_mode", ScreenValue::Text(display.mode.name().to_owned())),
        ("etcs_level", level_text(display.level)),
        ("etcs_level_stored", level_text(display.stored_level)),
        ("etcs_start", Integer(display.start as i32)),
        (
            "etcs_ack",
            Integer(display.acknowledgement.map_or(0, |ack| ack as i32)),
        ),
        ("etcs_ack_level", level_text(display.acknowledged_level)),
        ("etcs_status", Integer(supervision.status as i32)),
        ("etcs_target_monitoring", Flag(supervision.target_monitoring)),
        ("etcs_monitoring", Integer(supervision.monitoring as i32)),
        ("etcs_v_permitted", Number(supervision.permitted)),
        ("etcs_v_warning", Number(supervision.warning_speed)),
        ("etcs_v_sbi", Number(supervision.sbi)),
        ("etcs_v_ebi", Number(supervision.ebi)),
        ("etcs_v_target", Number(supervision.target_speed)),
        ("etcs_d_target", or_none(supervision.target_distance)),
        ("etcs_v_release", Number(supervision.release_speed)),
        ("etcs_d_indication", or_none(supervision.indication_distance)),
        ("etcs_tti", or_none(supervision.time_to_indication)),
        ("etcs_planning", Flag(display.planning)),
        ("etcs_brake", Integer(display.brake as i32)),
        ("etcs_override", Flag(display.override_active)),
        ("etcs_radio", Integer(display.radio as i32)),
        ("etcs_rbc", Integer(display.radio_block_centre)),
        ("etcs_driver_id", Integer(display.driver_id)),
        ("etcs_trn", Integer(display.train_running_number)),
        (
            "etcs_td_brake_percentage",
            Number(display.train_data.brake_percentage),
        ),
        ("etcs_td_length", Number(display.train_data.length)),
        ("etcs_td_max_speed", Number(display.train_data.max_speed)),
        ("etcs_td_regime", Integer(display.brake_regime as i32)),
        ("etcs_td_category", Integer(display.train_data.category as i32)),
        ("etcs_td_valid", Flag(display.train_data_valid)),
        ("etcs_brake_test", Integer(display.brake_test as i32)),
        ("etcs_announced_level", level_text(display.announced_level)),
        ("etcs_announced_distance", or_none(display.announced_distance)),
        ("etcs_info_sound", Integer(display.information_sound)),
        ("etcs_speeds", speeds_text(&display.speeds)),
        ("etcs_gradients", gradients_text(&display.gradients)),
        ("etcs_messages", messages_text(&display.messages)),
        ("etcs_conditions", conditions_text(&display.conditions)),
        ("etcs_conditions_auto", Flag(display.conditions_automatic)),
        ("etcs_shp_active", Flag(atp.shp_active())),
        ("etcs_sr_speed", Number(display.staff_responsible_speed)),
        ("etcs_sr_distance", or_none(display.staff_responsible_distance)),
        ("etcs_lx", Flag(display.level_crossing_not_protected)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use ScreenValue::Number;

    use crate::atp::AtpConfig;
    use crate::etcs::{
        EtcsMessage, MovementAuthority, TrackCondition, TrackConditionKind, TrackText, TrainData,
    };

    #[test]
    fn a_vehicle_without_the_etcs_says_only_that() {
        assert_eq!(
            etcs_screen_values(&Atp::default()),
            [("etcs", ScreenValue::Flag(false))]
        );
    }

    #[test]
    fn the_values_in_the_words_of_the_screens() {
        let mut atp = Atp::new(AtpConfig {
            shp: true,
            etcs_level1: true,
            ..AtpConfig::default()
        });
        let train = TrainData {
            length: 300.0,
            brake_percentage: 100.0,
            max_speed: 160.0,
            ..TrainData::default()
        };
        atp.etcs_start_directly(EtcsLevel::Level1, train);
        let message = EtcsMessage {
            authority: Some(MovementAuthority {
                end_of_authority: 2000.4,
                ..MovementAuthority::default()
            }),
            speed_profile: vec![SpeedStep {
                start: 0.0,
                speed: 120.0,
            }],
            gradients: vec![GradientStep {
                start: 0.0,
                gradient: -5.25,
            }],
            conditions: vec![TrackCondition {
                kind: TrackConditionKind::TractionSystem,
                start: 812.6,
                length: 0.0,
                value: 3,
            }],
            text: TrackText {
                text: "Uwaga; roboty".into(),
                important: true,
                ..TrackText::default()
            },
            ..EtcsMessage::default()
        };
        assert!(atp.read(&crate::Telegram::etcs(message)));
        let values = etcs_screen_values(&atp);
        let text = |key| match values.iter().find(|(name, _)| *name == key) {
            Some((_, ScreenValue::Text(text))) => text.clone(),
            other => panic!("{key}: {other:?}"),
        };
        assert_eq!(text("etcs_levels"), "0,1,ntc");
        assert_eq!(text("etcs_mode"), "FS");
        assert_eq!(text("etcs_level"), "1");
        assert_eq!(text("etcs_announced_level"), "?");
        assert_eq!(text("etcs_speeds"), "0:120;2000:0;");
        assert_eq!(text("etcs_gradients"), "0:-5.2;");
        assert_eq!(text("etcs_conditions"), "11:813:0:3:0;");
        assert_eq!(text("etcs_messages"), "1:text:Uwaga, roboty:1;2:entering_fs:1;");
        assert!(values.contains(&("etcs_announced_distance", Number(-1.0))));
        assert!(values.contains(&("etcs_ack", ScreenValue::Integer(0))));
        assert_eq!(values.len(), 47);
    }
}

// SPDX-License-Identifier: MPL-2.0
//! Wipers for the vehicles whose files have none.
//!
//! Rain and snow lie on the glass of every cab, but few definitions name wipers. The others get two drives, one for each end, worked by the
//! same commands and the same physics as those of the content; what they move is found in the models by whoever draws them. It is done where a definition is read, not in the physics: that is compared
//! with the original. The server and everybody in a session read the same files, so all of them come to the same wipers.

use rsz_vehicle_def::VehicleDef;
use rsz_vehicle_def::cab::{CabDef, CabModel, CabPlace, Control, ControlDef, Gauge, Motion, Shows};
use rsz_vehicle_def::fiz::{WiperControl, WiperDrive, WiperScheme, Wipers};

/// The wipers of a vehicle without any in its definition: the first is of the front cab, the second of the rear one. The common switch counts
/// them from the end it is used at, so one row of the table serves both.
pub const OWN_WIPERS: usize = 2;

/// A position of the switch turns its knob by so many turns, as in the definitions which have one.
const TURN: f32 = -0.1;
/// The most knobs one switch turns: the left one and the right one.
const MOST_KNOBS: usize = 2;
/// The words a name of a knob begins with, without what isn't a letter or a digit.
const KNOBS: [&str; 3] = ["swwycie", "przelwycie", "wipersw"];

/// Whether the wipers of the vehicle are driven by us: its definition names no submodels of them.
pub fn has_own(def: &VehicleDef) -> bool {
    def.mmd.models.wipers.is_empty() && has_work(&def.fiz.wipers)
}

/// A position of the switch moves something.
fn has_work(wipers: &Wipers) -> bool {
    let reached = usize::try_from(wipers.positions).unwrap_or_default();
    wipers
        .schemes
        .iter()
        .take(reached)
        .any(|row| row.mask != 0 && row.stroke_time > 0.0)
}

/// Off, at intervals, slow, fast: the times are those of the wipers of the EP09. `mask`: the wipers of a cab.
pub(crate) fn usual(mask: u8, given: &Wipers) -> Wipers {
    let row = |mask, stroke_time, interval, out_back_delay| WiperScheme {
        mask,
        stroke_time,
        interval,
        out_back_delay,
    };
    Wipers {
        schemes: vec![
            row(0, 1.0, 0.0, 0.5),
            row(mask, 1.0, 5.0, 0.5),
            row(mask, 1.0, 0.0, 0.5),
            row(mask, 0.5, 0.0, 0.0),
        ],
        positions: 4,
        default_position: 0,
        drive: WiperDrive::Electric,
        control: WiperControl::Common,
        ..given.clone()
    }
}

fn is_cab(cab: &CabDef) -> bool {
    !cab.controls.is_empty() && cab.eyes().is_some()
}

/// Gives a vehicle with a cab what it lacks of its wipers: the wipers, what the positions of their switch do, and the knob which turns it, if the
/// model of a cab has one nobody uses. `read` gives the bytes of a model by the name the definition has for it.
pub fn complete(def: &mut VehicleDef, read: impl Fn(&str) -> Option<Vec<u8>>) {
    let cabs = &def.mmd.cabs;
    let count = [&cabs.front, &cabs.rear, &cabs.middle]
        .into_iter()
        .flatten()
        .filter(|cab| is_cab(cab))
        .count();
    if count == 0 {
        return;
    }
    if are_missing(def, &read) {
        // the definition speaks of parts the model hasn't got
        def.mmd.models.wipers.clear();
    }
    let cabs = &def.mmd.cabs;
    let given = def.mmd.models.wipers.len();
    if given == 0 {
        // where the switch has its positions, they stay
        if !has_work(&def.fiz.wipers) {
            def.fiz.wipers = usual(1, &Wipers::default());
        }
    } else if !has_work(&def.fiz.wipers) {
        // the model has them, and nothing says what the switch does
        let ends = if cabs.front.is_some() && cabs.rear.is_some() {
            2
        } else {
            1
        };
        let of_a_cab = given.div_ceil(ends).clamp(1, 8);
        def.fiz.wipers = usual(u8::MAX >> (8 - of_a_cab), &def.fiz.wipers);
    }
    let named = def.mmd.internal.cab_models.clone();
    let main = def.mmd.models.main.clone();
    for (place, named) in [
        (CabPlace::Front, named.front),
        (CabPlace::Middle, named.middle),
        (CabPlace::Rear, named.rear),
    ] {
        let cabs = &mut def.mmd.cabs;
        let cab = match place {
            CabPlace::Front => &mut cabs.front,
            CabPlace::Middle => &mut cabs.middle,
            CabPlace::Rear => &mut cabs.rear,
        };
        let Some(cab) = cab.as_mut().filter(|cab| is_cab(cab) && !has_switch(cab)) else {
            continue;
        };
        let model = match &cab.model {
            CabModel::File(name) => Some(name.clone()),
            CabModel::Vehicle => Some(main.clone()),
            CabModel::Unchanged => named,
        };
        let Some(bytes) = model.and_then(|name| read(&name)) else {
            continue;
        };
        let used = |name: &str| {
            cab.controls
                .iter()
                .any(|control| control.gauge.submodel.eq_ignore_ascii_case(name))
        };
        let knobs: Vec<String> = knobs_in(&bytes)
            .into_iter()
            .filter(|name| !used(name))
            .take(MOST_KNOBS)
            .collect();
        cab.controls.extend(
            knobs
                .into_iter()
                .enumerate()
                .map(|(number, submodel)| ControlDef {
                    shows: Shows::Control(Control::WipersSwitch),
                    gauge: Gauge {
                        submodel,
                        motion: Motion::Rotate,
                        scale: TURN,
                        friction: 0.1,
                        is_duplicate: number > 0,
                        ..Gauge::default()
                    },
                    cab: place,
                }),
        );
    }
}

/// The definition names wipers, and the model has none of these names. A text which includes other files may have them there.
fn are_missing(def: &VehicleDef, read: &impl Fn(&str) -> Option<Vec<u8>>) -> bool {
    let models = &def.mmd.models;
    let names = models
        .wipers
        .iter()
        .flat_map(|wiper| [&wiper.arm, &wiper.second_arm, &wiper.blade]);
    let names: Vec<&String> = names.flatten().collect();
    if names.is_empty() {
        return false;
    }
    let Some(bytes) = read(&models.main) else {
        return false;
    };
    let has = |word: &str| {
        let word = word.as_bytes();
        !word.is_empty()
            && bytes
                .windows(word.len())
                .any(|here| here.eq_ignore_ascii_case(word))
    };
    let is_whole = bytes.starts_with(b"E3D") || !has("include");
    is_whole && !names.into_iter().any(|name| has(name))
}

fn has_switch(cab: &CabDef) -> bool {
    let is_switch = |shows| {
        matches!(
            shows,
            Shows::Control(Control::WipersSwitch | Control::WiperSwitch(_))
        )
    };
    cab.controls.iter().any(|control| is_switch(control.shows))
}

/// The names of the knobs for the wipers in the file of a model, of any format: all of them keep the names of the submodels as plain text, and
/// to read the whole model for a name would take long. The marks around a knob have numbers, the knob itself hasn't.
fn knobs_in(bytes: &[u8]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let is_of_name = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.');
    let mut at = 0;
    while let Some(next) = bytes
        .get(at..)
        .and_then(|rest| rest.iter().position(|byte| matches!(byte, b'w' | b'W')))
    {
        let hit = at + next;
        at = hit + 1;
        let is_hit = ["wycie", "wipersw"].iter().any(|word| {
            bytes
                .get(hit..hit + word.len())
                .is_some_and(|here| here.eq_ignore_ascii_case(word.as_bytes()))
        });
        if !is_hit {
            continue;
        }
        let first = bytes[..hit]
            .iter()
            .rposition(|byte| !is_of_name(byte))
            .map_or(0, |before| before + 1);
        let last = bytes[hit..]
            .iter()
            .position(|byte| !is_of_name(byte))
            .map_or(bytes.len(), |after| hit + after);
        at = last.max(at);
        // the names of files are no names of submodels
        let is_path = first > 0 && matches!(bytes[first - 1], b'/' | b'\\');
        let Ok(name) = std::str::from_utf8(&bytes[first..last]) else {
            continue;
        };
        let bare: String = name
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        let is_knob = KNOBS.iter().any(|start| bare.starts_with(start))
            && !bare.ends_with(|end: char| end.is_ascii_digit());
        if is_knob
            && !is_path
            && name.len() < 64
            && !found.iter().any(|known| known.eq_ignore_ascii_case(name))
        {
            found.push(name.to_owned());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use rsz_vehicle_def::mmd::Wiper;

    use super::*;

    fn vehicle() -> VehicleDef {
        let mut def = VehicleDef::default();
        let cab = CabDef {
            sitting: Some([-0.6, 2.7, 6.0]),
            model: CabModel::File("cab".into()),
            controls: vec![ControlDef::default()],
            ..CabDef::default()
        };
        (def.mmd.cabs.front, def.mmd.cabs.rear) = (Some(cab.clone()), Some(cab));
        def
    }

    #[test]
    fn a_vehicle_without_wipers_gets_a_switch_and_its_knob() {
        let mut def = vehicle();
        assert!(!has_own(&def));
        complete(&mut def, |name| {
            (name == "cab")
                .then(|| b"NAM0\0lampa\0SW-Wycieraczka\0sw-wycieraczka04\0sw/wycieraczki.dds\0".to_vec())
        });
        assert!(has_own(&def));
        let wipers = &def.fiz.wipers;
        assert_eq!(
            (wipers.positions, wipers.default_position, wipers.schemes.len()),
            (4, 0, 4)
        );
        for cab in [&def.mmd.cabs.front, &def.mmd.cabs.rear] {
            let cab = cab.as_ref().expect("a cab");
            let knobs = cab.control(Control::WipersSwitch);
            assert_eq!(knobs.len(), 1);
            assert_eq!(knobs[0].submodel, "SW-Wycieraczka");
        }
        // twice is as good as once
        let once = def.clone();
        complete(&mut def, |_| Some(b"sw-wycieraczka".to_vec()));
        assert_eq!(def, once);
    }

    #[test]
    fn what_the_content_says_stays() {
        let mut def = vehicle();
        def.mmd.models.wipers = vec![Wiper::default(); 4];
        def.fiz.wipers = Wipers {
            angle: 75.0,
            ..Wipers::default()
        };
        let mut told = def.clone();
        complete(&mut def, |_| None);
        assert!(!has_own(&def));
        assert_eq!(
            (def.fiz.wipers.angle, def.fiz.wipers.schemes[3].mask),
            (75.0, 0b11)
        );
        // the parts it names aren't in the model
        let mut absent = told.clone();
        absent.mmd.models.wipers[0].blade = Some("wiper_1_p3".into());
        let mut there = absent.clone();
        complete(&mut absent, |_| Some(b"E3D0 body wheel01".to_vec()));
        assert!(has_own(&absent));
        complete(&mut there, |_| Some(b"E3D0 body Wiper_1_p3".to_vec()));
        assert!(!has_own(&there));
        told.fiz.wipers.schemes = vec![WiperScheme {
            mask: 3,
            stroke_time: 0.8,
            ..WiperScheme::default()
        }];
        told.fiz.wipers.positions = 1;
        let before = told.clone();
        complete(&mut told, |_| None);
        assert_eq!(told, before);
    }

    #[test]
    fn a_wagon_gets_none_and_garbage_does_no_harm() {
        let mut wagon = VehicleDef::default();
        complete(&mut wagon, |_| None);
        assert_eq!(wagon, VehicleDef::default());
        assert!(knobs_in(b"wycie").is_empty() && knobs_in(&[b'w'; 9]).is_empty());
        assert_eq!(knobs_in(b"\xffsw_wycieraczki"), ["sw_wycieraczki"]);
        assert!(knobs_in(b"lampy_wycier\0wycieraczki_a\0").is_empty());
    }
}

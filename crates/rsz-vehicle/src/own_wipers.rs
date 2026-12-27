// SPDX-License-Identifier: MPL-2.0
//! Wipers for the vehicles whose files have none.
//!
//! Rain and snow lie on the glass of every cab, but few definitions name wipers. The others get two drives, one for each end, worked by the
//! same commands and the same physics as those of the content; what they move is found in the models by whoever draws them, and nothing is
//! drawn where a model has no wipers. It is done where a definition is read, not in the physics: that is compared
//! with the original. The server and everybody in a session read the same files, so all of them come to the same wipers.

use rsz_vehicle_def::VehicleDef;
use rsz_vehicle_def::cab::{CabDef, CabModel, CabPlace, Control, ControlDef, Gauge, Motion, Shows};
use rsz_vehicle_def::fiz::{WiperControl, WiperDrive, WiperScheme, Wipers};

/// The wipers of a vehicle without any in its definition: the first is of the front cab, the second of the rear one. The common switch counts
/// them from the end it is used at, so one row of the table serves both.
pub const OWN_WIPERS: usize = 2;

/// What a knob of the wipers has around it: so many positions, and so far apart.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Plate {
    positions: usize,
    /// From one position to the next, in turns; less than 0 is to the right.
    step: f32,
    /// How the knob goes from one to the next.
    motion: Motion,
}

/// 0, 1, 2 and 3 with half of a right angle between them, as on most.
const USUAL: Plate = Plate {
    positions: 4,
    step: -0.125,
    motion: Motion::Knob,
};
/// 0 above and 1 on the right.
const ON_OR_OFF: Plate = Plate {
    positions: 2,
    step: -0.25,
    motion: Motion::Knob,
};
/// 0 to 4 with a third of a right angle between them.
const TO_FOUR: Plate = Plate {
    positions: 5,
    step: -1.0 / 12.0,
    motion: Motion::Knob,
};
/// 0 to 3 as near to each other. So do the valves turn which have nothing printed around them.
const NARROW: Plate = Plate {
    positions: 4,
    ..TO_FOUR
};
/// A rocker, which has an axis of its own.
const ROCKER: Plate = Plate {
    positions: 2,
    step: 0.08,
    motion: Motion::Rotate,
};
/// The plates which aren't the usual one, by what the path of the model of the cab begins with. Nothing in the files says how they are: it was
/// looked up in pictures of all of them.
const PLATES: [(&str, Plate); 16] = [
    ("pkp/303e_v1/303e-1xxx/", ON_OR_OFF),
    ("pkp/el16_v2/", ON_OR_OFF),
    ("pkp/303e_v1/303eb-", TO_FOUR),
    ("pkp/4e_v1/4e-zez-15xx/", TO_FOUR),
    ("pkp/elf_v1/", TO_FOUR),
    ("pkp/en57akl_v1/", TO_FOUR),
    ("pkp/en57akm_2013_v1/", TO_FOUR),
    ("pkp/en57al_v1/cab/cab_", TO_FOUR),
    ("pkp/en71aks_v1/", TO_FOUR),
    ("pkp/ep09_v1/", TO_FOUR),
    ("pkp/21xm_v1/", NARROW),
    ("pkp/et21_v2/", NARROW),
    ("pkp/sa134_v1/", NARROW),
    ("pkp/sp45_v1/", NARROW),
    ("pkp/su45_v2/", NARROW),
    ("pkp/wmb10_v1/", ROCKER),
];

/// What is around the knob in the model of a cab. `folder` is that of the vehicle, with or without the one all of them are in.
fn plate_of(folder: &str, model: &str) -> Plate {
    let clean = |path: &str| path.replace('\\', "/").trim_matches('/').to_lowercase();
    let path = format!("{}/{}", clean(folder), clean(model));
    let path = path.strip_prefix("dynamic/").unwrap_or(&path);
    let own = PLATES.iter().find(|(start, _)| path.starts_with(start));
    own.map_or(USUAL, |(_, plate)| *plate)
}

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

/// What a switch of so many positions does: off, now and then, slow and fast, or less of it. A motor turns a crank, so there is no wait at the
/// far end. `mask`: the wipers of a cab.
pub(crate) fn usual(mask: u8, positions: usize, given: &Wipers) -> Wipers {
    let row = |mask, stroke_time, interval| WiperScheme {
        mask,
        stroke_time,
        interval,
        out_back_delay: 0.0,
    };
    let (off, slow, fast) = (row(0, 1.0, 0.0), row(mask, 0.9, 0.0), row(mask, 0.55, 0.0));
    let after = |interval| row(mask, 0.9, interval);
    let schemes = match positions {
        ..=2 => vec![off, slow],
        3 => vec![off, slow, fast],
        4 => vec![off, after(5.0), slow, fast],
        _ => vec![off, after(8.0), after(3.0), slow, fast],
    };
    Wipers {
        positions: schemes.len() as i32,
        schemes,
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
/// model of a cab has one nobody uses. `folder` is that of the vehicle; `read` gives the bytes of a model by the name the definition has for it.
pub fn complete(def: &mut VehicleDef, folder: &str, read: impl Fn(&str) -> Option<Vec<u8>>) {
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
    let named = def.mmd.internal.cab_models.clone();
    let main = def.mmd.models.main.clone();
    let mut positions = None;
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
        let Some((bytes, plate)) = model.and_then(|name| Some((read(&name)?, plate_of(folder, &name))))
        else {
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
        if !knobs.is_empty() {
            positions.get_or_insert(plate.positions);
        }
        cab.controls.extend(
            knobs
                .into_iter()
                .enumerate()
                .map(|(number, submodel)| ControlDef {
                    shows: Shows::Control(Control::WipersSwitch),
                    gauge: Gauge {
                        submodel,
                        motion: plate.motion,
                        scale: plate.step,
                        friction: 0.1,
                        is_duplicate: number > 0,
                        ..Gauge::default()
                    },
                    cab: place,
                }),
        );
    }
    // where the switch has its positions, they stay
    if !has_work(&def.fiz.wipers) {
        // those the model has, and else one for each cab
        let given = def.mmd.models.wipers.len();
        let ends = [&def.mmd.cabs.front, &def.mmd.cabs.rear]
            .into_iter()
            .flatten()
            .count();
        let of_a_cab = given.div_ceil(ends.max(1)).clamp(1, 8);
        let mask = u8::MAX >> (8 - of_a_cab);
        def.fiz.wipers = usual(mask, positions.unwrap_or(USUAL.positions), &def.fiz.wipers);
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
        complete(&mut def, "pkp/test_v1", |name| {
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
        complete(&mut def, "pkp/test_v1", |_| Some(b"sw-wycieraczka".to_vec()));
        assert_eq!(def, once);
    }

    #[test]
    fn a_knob_goes_where_its_plate_has_the_numbers() {
        let turns = |folder: &str, model: &str| {
            let mut def = vehicle();
            for cab in [&mut def.mmd.cabs.front, &mut def.mmd.cabs.rear]
                .into_iter()
                .flatten()
            {
                cab.model = CabModel::File(model.into());
            }
            complete(&mut def, folder, |_| Some(b"sw-wyciera".to_vec()));
            let cab = def.mmd.cabs.front.as_ref().expect("a cab");
            let knob = cab.control(Control::WipersSwitch)[0];
            assert_eq!(def.fiz.wipers.schemes.len(), def.fiz.wipers.positions as usize);
            assert!(has_work(&def.fiz.wipers));
            (def.fiz.wipers.positions, knob.scale * 360.0, knob.motion)
        };
        assert_eq!(
            turns("pkp/4e_v1", "4e-zez/kabina_a.t3d"),
            (4, -45.0, Motion::Knob)
        );
        // 0 and 1 only, a quarter of a turn from each other
        let two = (2, -90.0, Motion::Knob);
        assert_eq!(turns("dynamic/PKP/303e_v1/", "303e-1xxx\\kabina_a.t3d"), two);
        assert_eq!(
            turns("pkp/en57al_v1", "cab/cab_kd_a.t3d"),
            (5, -30.0, Motion::Knob)
        );
        assert_eq!(
            turns("pkp/en57al_v1", "cab/kabina_a.t3d"),
            (4, -45.0, Motion::Knob)
        );
        assert_eq!(turns("pkp/wmb10_v1", "kabina_a.t3d").2, Motion::Rotate);
    }

    #[test]
    fn a_wiper_which_works_never_waits_at_the_far_end() {
        for positions in 1..8 {
            let wipers = usual(3, positions, &Wipers::default());
            assert_eq!(wipers.schemes[0].mask, 0);
            for row in &wipers.schemes[1..] {
                assert!(row.mask == 3 && row.out_back_delay == 0.0, "{row:?}");
                assert!((0.4..1.2).contains(&row.stroke_time), "{row:?}");
            }
            // the further, the more it does
            let pace = |row: &WiperScheme| 2.0 * row.stroke_time + row.interval;
            assert!(wipers.schemes[1..].is_sorted_by(|a, b| pace(a) > pace(b)));
        }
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
        complete(&mut def, "pkp/test_v1", |_| None);
        assert!(!has_own(&def));
        assert_eq!(
            (def.fiz.wipers.angle, def.fiz.wipers.schemes[3].mask),
            (75.0, 0b11)
        );
        // the parts it names aren't in the model
        let mut absent = told.clone();
        absent.mmd.models.wipers[0].blade = Some("wiper_1_p3".into());
        let mut there = absent.clone();
        complete(&mut absent, "", |_| Some(b"E3D0 body wheel01".to_vec()));
        assert!(has_own(&absent));
        complete(&mut there, "", |_| Some(b"E3D0 body Wiper_1_p3".to_vec()));
        assert!(!has_own(&there));
        told.fiz.wipers.schemes = vec![WiperScheme {
            mask: 3,
            stroke_time: 0.8,
            ..WiperScheme::default()
        }];
        told.fiz.wipers.positions = 1;
        let before = told.clone();
        complete(&mut told, "", |_| None);
        assert_eq!(told, before);
    }

    #[test]
    fn a_wagon_gets_none_and_garbage_does_no_harm() {
        let mut wagon = VehicleDef::default();
        complete(&mut wagon, "", |_| None);
        assert_eq!(wagon, VehicleDef::default());
        assert!(knobs_in(b"wycie").is_empty() && knobs_in(&[b'w'; 9]).is_empty());
        assert_eq!(knobs_in(b"\xffsw_wycieraczki"), ["sw_wycieraczki"]);
        assert!(knobs_in(b"lampy_wycier\0wycieraczki_a\0").is_empty());
    }
}

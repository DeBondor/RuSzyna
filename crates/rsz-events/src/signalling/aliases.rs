// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): signalling/signalcell.h, signalling/signalcell.cpp
//! The events of the templates by which sceneries and scripts speak to a signal (`<name>_s10`, `<name>_sz1`).

use serde::{Deserialize, Serialize};

use super::cell::{NO_LIMIT, SignalCell};
use super::indication::{Aspect, Expectation, Head, Indication, Intent, IntentKind, SignalKind};
use super::system::SignallingSystem;

/// What is asked of a signal.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SignalRequest {
    /// What it is to do.
    pub intent: Intent,
    /// The aspect asked for by its name. It is shown as it is while the next signal isn't known, or where the signals don't
    /// work out their aspects.
    pub aspect: Option<Aspect>,
    /// Of shunting: the speed, km/h.
    pub shunting_speed: Option<i32>,
    /// Put the lamps out (`_uszk`, `_ciemny`).
    pub dark: bool,
    /// The lamps lit while the aspect asked for is shown, where a fault lights others than those of the aspect (`_sz2`).
    /// Empty: those of the aspect.
    pub lights: Vec<i32>,
}

impl SignalRequest {
    /// Lights the indicator of the track of the other direction or puts it out. At stop and in the dark it waits for the signal to be
    /// cleared.
    pub(super) fn light_left_track(&mut self, is_lit: bool) {
        let stops = self.dark || self.intent.kind == IntentKind::Stop;
        self.intent.left_track = is_lit;
        if let Some(aspect) = &mut self.aspect {
            aspect.left_track = is_lit && !stops;
        }
    }
}

impl From<Intent> for SignalRequest {
    fn from(intent: Intent) -> Self {
        Self {
            intent,
            ..Self::default()
        }
    }
}

/// What the cell of the signal has to hold for an event to work, as in the conditions of the templates. Nothing: any value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CellCondition(pub [Option<f64>; 2]);

impl CellCondition {
    /// Whether the cell holds it.
    pub fn holds(&self, cell: Option<&SignalCell>) -> bool {
        let wanted = self.0.iter().enumerate();
        let mut wanted = wanted.filter_map(|(place, value)| Some((place, (*value)?)));
        wanted.all(|(place, value)| cell.is_some_and(|cell| cell.values.get(place) == Some(&value)))
    }
}

/// What an event of a template asks of a signal.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SignalAlias {
    /// What is asked.
    pub request: SignalRequest,
    /// The event only lights the indicator of the track of the other direction or puts it out (`w24`, `w24off`). The rest of
    /// what was asked stays, and the request here is empty.
    pub left_track: Option<bool>,
    /// When it works.
    pub condition: CellCondition,
}

/// The events of the signals and the aspects they ask for, with the speed of the shunting where they give one.
const MAIN: [(&str, &str, Option<i32>); 40] = [
    ("s1", "S1", None),
    ("s1a", "S1a", None),
    ("s2", "S2", None),
    ("s3", "S3", None),
    ("s4", "S4", None),
    ("s5", "S5", None),
    ("s5a", "S5", None),
    ("s6", "S6", None),
    ("s7", "S7", None),
    ("s8", "S8", None),
    ("s9", "S9", None),
    ("s10", "S10", None),
    ("s11", "S11", None),
    ("s12", "S12", None),
    ("s13", "S13", None),
    ("s10a", "S10a", None),
    ("s11a", "S11a", None),
    ("s12a", "S12a", None),
    ("s13a", "S13a", None),
    ("sbls2", "S2", None),
    ("sbls10", "S10", None),
    ("s4new", "S4", None),
    ("s4old", "S-odw2", None),
    ("sv40", "S-odw1", None),
    ("sr1", "Sr1", None),
    ("sr2", "Sr2", None),
    ("sr3", "Sr3", None),
    ("sz", "Sz", None),
    ("sz1", "Sz", None),
    ("sz2", "Sz", None),
    ("ms1", "Ms1", None),
    ("ms2", "Ms2", Some(25)),
    ("ms15", "Ms2", Some(15)),
    ("m40", "Ms2", Some(40)),
    ("m1", "M1", None),
    ("m2", "M2", Some(25)),
    ("z1", "Z1", None),
    ("z2", "Z2", Some(25)),
    ("osp1", "Osp1", None),
    ("osp2", "Osp2", None),
];

/// The aspect of a warning disc or a repeater. The templates call both by the aspect of the disc (`os1`), and the repeaters
/// by their own as well (`sp1`). A disc without the lamps of the aspect shows the next one which allows less: `os2` of a
/// disc of one orange lamp lights Os4.
fn disc_aspect(event: &str, system: &dyn SignallingSystem, head: &Head) -> Option<String> {
    let shown = |name: &String| system.can_show(name, head);
    if head.arms > 0 {
        let name = match event {
            "od1" | "od2" | "ot1" | "ot2" | "ot3" => event.replacen('o', "O", 1),
            _ => return None,
        };
        return Some(name).filter(shown);
    }
    let number = event.strip_prefix("os").or_else(|| event.strip_prefix("sp"))?;
    let prefix = if head.kind == SignalKind::Repeater {
        "Sp"
    } else {
        "Os"
    };
    if number == "4old" {
        return Some(format!("{prefix}-odw")).filter(shown);
    }
    // from the speed of the line to the stop
    const ORDER: [&str; 4] = ["2", "3", "4", "1"];
    let from = ORDER.iter().skip_while(|other| **other != number);
    from.map(|number| format!("{prefix}{number}")).find(shown)
}

/// The shaped shunting disc answers to the events of the one with lights, and a main signal to the end of the shunting by
/// its stop.
fn shunting_aspect(name: &'static str, head: &Head) -> &'static str {
    match (name, head.kind) {
        ("Ms1", SignalKind::Main) => "S1",
        ("Ms1", SignalKind::Shunting) if head.lamps.is_empty() => "M1",
        ("Ms2", SignalKind::Shunting) if head.lamps.is_empty() => "M2",
        _ => name,
    }
}

/// The last signal of the automatic block is spoken to as the warning disc of the entry signal as well.
fn block_event<'a>(event: &'a str, head: &Head) -> &'a str {
    if head.kind != SignalKind::Block || !head.last_automatic {
        return event;
    }
    match event {
        "os1" => "s5",
        "os2" => "s2",
        "os3" => "s3",
        "os4" => "s4",
        _ => event,
    }
}

/// The events of the automatic block work only from the aspect before, so that one which comes late changes nothing.
fn condition_of(event: &str, head: &Head) -> CellCondition {
    const LINE: Option<f64> = Some(NO_LIMIT);
    const STOP: Option<f64> = Some(0.0);
    let block = head.kind == SignalKind::Block;
    CellCondition(match event {
        "sbls2" => [LINE, STOP],
        "sbls10" => [Some(40.0), STOP],
        "s1" if block => [LINE, None],
        "s2" if block && head.four_aspect_block => [LINE, Some(100.0)],
        "s2" | "s3" if block => [LINE, STOP],
        "s5" if block => [STOP, Some(20.0)],
        "s5a" if block => [STOP, None],
        _ => [None, None],
    })
}

/// The events which stand for no aspect of their own, and those of the warning discs and the repeaters.
const OTHERS: [&str; 15] = [
    "uszk", "ciemny", "off", "w24", "w24off", "os1", "os2", "os3", "os4", "os4old", "sp1", "sp2", "sp3",
    "sp4", "sp4old",
];
/// Those of the shaped warning discs.
const SHAPED_DISTANT: [&str; 5] = ["od1", "od2", "ot1", "ot2", "ot3"];

/// The events a signal with the head answers to, as its template would have them.
pub fn aliases_of(system: &dyn SignallingSystem, head: &Head) -> Vec<&'static str> {
    let main = MAIN.iter().map(|alias| alias.0);
    let known = OTHERS.into_iter().chain(main).chain(SHAPED_DISTANT);
    known
        .filter(|event| SignalAlias::read(event, system, head).is_some())
        .collect()
}

/// The number of the event by which a signal tells its warning discs and repeaters what it shows (`_os1` to `_os4`, `_sp1` to `_sp4`). A
/// disc or a repeater passes on what it announces itself.
pub fn announcing_event(told: &Indication, kind: SignalKind) -> usize {
    let ahead = match kind {
        SignalKind::Distant | SignalKind::Repeater => told.ahead,
        _ => Expectation::of(told),
    };
    match ahead {
        Expectation::Proceed | Expectation::LineSpeed => 2,
        Expectation::Speed(speed) if speed >= 100 => 3,
        Expectation::Speed(_) => 4,
        _ => 1,
    }
}

impl SignalAlias {
    /// What the event of a template asks of a signal: its name without that of the signal and the underscore, in lower case
    /// (`s10`, `sz1`, `m40`, `uszk`). Nothing for one which isn't an aspect, or whose aspect the head can't show.
    pub fn read(event: &str, system: &dyn SignallingSystem, head: &Head) -> Option<Self> {
        let mut alias = Self::default();
        match event {
            "uszk" | "ciemny" => alias.request.dark = true,
            "off" if head.kind == SignalKind::Crossing => alias.request.dark = true,
            "w24" | "w24off" if !head.left_track_indicator => return None,
            "w24" | "w24off" => alias.left_track = Some(event == "w24"),
            _ => {
                alias.request = Self::aspect_request(event, system, head)?;
                alias.condition = condition_of(event, head);
            }
        }
        Some(alias)
    }

    fn aspect_request(event: &str, system: &dyn SignallingSystem, head: &Head) -> Option<SignalRequest> {
        let mut request = SignalRequest::default();
        let aspect = if matches!(head.kind, SignalKind::Distant | SignalKind::Repeater) {
            Aspect::named(&disc_aspect(event, system, head)?)
        } else {
            let known = block_event(event, head);
            let (_, name, speed) = MAIN.iter().find(|alias| alias.0 == known)?;
            request.shunting_speed = *speed;
            let mut name = shunting_aspect(name, head);
            // the templates of the old head with two green lamps call the lower speed they show S10
            if name == "S10" && !system.can_show(name, head) {
                name = "S-odw1";
            }
            if !system.can_show(name, head) {
                return None;
            }
            if event == "sz2" {
                // the fault is drawn for the head of five lamps only
                if head.lamps != "zpcpb" {
                    return None;
                }
                request.lights = vec![1, 1, 1, 2, 2];
            }
            Aspect::named(name)
        };
        request.intent = Intent::behind(&system.interpret(&aspect, head));
        request.aspect = Some(aspect);
        Some(request)
    }
}

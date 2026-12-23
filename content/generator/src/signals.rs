// SPDX-License-Identifier: MPL-2.0
//! The signals, the routes they are set for, the level crossing and the stops: everything which works by events.
//!
//! Every signal is a file included with its name and place. It has the memory cell `<name>_sem` with the command for the
//! driver, and an event for every aspect, `<name>_s1` for stop. The routes set the points first and the signal then, if
//! the section behind it is free. Exits are set by the player's keys or by a scenario, entries by the train itself.

use crate::line::{Line, RAIL};
use crate::math::{nums, v};
use crate::scene::{Scene, angle};
use crate::terrain::{CROSSING, Land};
use crate::tracks::{Mark, Section, TURNOUTS, offset};
use crate::trackside::{BOOM, BOOM_DOWN};

/// A kind of signal, which is also the name of its file and model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Main,
    Distant,
    Shunting,
}

impl Kind {
    /// The name of the model and of the file with the events.
    pub fn name(self) -> &'static str {
        match self {
            Self::Main => "semafor",
            Self::Distant => "tarcza",
            Self::Shunting => "manewrowa",
        }
    }
}

/// A signal beside a track.
#[derive(Clone, Copy, Debug)]
pub struct Signal {
    pub name: &'static str,
    /// What the track calls when a train comes.
    pub info: &'static str,
    pub kind: Kind,
    pub track: u8,
    pub s: f64,
    /// Whether it stands for trains towards station B.
    pub ahead: bool,
    /// The model of the plate with its letter.
    pub plate: &'static str,
}

/// The distance of a signal from the axis of its track.
const ASIDE: f64 = 2.5;

macro_rules! signal {
    ($name:literal, $kind:ident, $track:literal, $s:literal, $ahead:literal, $plate:literal) => {
        Signal {
            name: $name,
            info: concat!($name, "_info"),
            kind: Kind::$kind,
            track: $track,
            s: $s,
            ahead: $ahead,
            plate: $plate,
        }
    };
}

/// All signals.
pub const SIGNALS: [Signal; 13] = [
    // station A
    signal!("te_a_c1", Main, 1, 610.0, true, "tabliczka_c1"),
    signal!("te_a_c2", Main, 2, 610.0, true, "tabliczka_c2"),
    signal!("te_a_d", Main, 1, 800.0, false, "tabliczka_d"),
    signal!("te_a_tod", Distant, 1, 1350.0, false, ""),
    signal!("te_a_tm1", Shunting, 1, 190.0, false, ""),
    signal!("te_a_tm3", Shunting, 3, 290.0, false, ""),
    // station B
    signal!("te_b_toa", Distant, 1, 2500.0, true, ""),
    signal!("te_b_a", Main, 1, 2950.0, true, "tabliczka_a"),
    signal!("te_b_b1", Main, 1, 3190.0, false, "tabliczka_b1"),
    signal!("te_b_b2", Main, 12, 3190.0, false, "tabliczka_b2"),
    signal!("te_b_tm1", Shunting, 1, 3600.0, true, ""),
    signal!("te_b_tm2", Shunting, 12, 3510.0, true, ""),
    signal!("te_b_tm3", Shunting, 13, 3500.0, true, ""),
];

/// The names of the stations as the timetable and the stop points have them. The game compares them, so they are ASCII.
pub const STATION_A: &str = "Testowo";
pub const STATION_B: &str = "Probowice";

/// Where the front of a passenger train stops: the event, the track, the place, the direction and the station.
const STOPS: [(&str, u8, f64, bool, &str); 4] = [
    ("te_a_w4_1", 1, 480.0, true, STATION_A),
    ("te_a_w4_2", 1, 300.0, false, STATION_A),
    ("te_b_w4_1", 1, 3480.0, true, STATION_B),
    ("te_b_w4_2", 1, 3330.0, false, STATION_B),
];

/// The events which the trains set off or read, by the place on the track.
pub fn marks() -> Vec<Mark> {
    let signals = SIGNALS.iter().map(|s| Mark {
        track: s.track,
        s: s.s,
        ahead: s.ahead,
        event: s.info,
    });
    let stops = STOPS.iter().map(|(event, track, s, ahead, _)| Mark {
        track: *track,
        s: *s,
        ahead: *ahead,
        event,
    });
    // a train which has left one station asks for its way into the next
    let entries = [("te_b_wjazd", 1750.0, true), ("te_a_wjazd", 1700.0, false)]
        .into_iter()
        .map(|(event, s, ahead)| Mark {
            track: 1,
            s,
            ahead,
            event,
        });
    signals.chain(stops).chain(entries).collect()
}

/// The sections which know whether a train is in them.
pub const SECTIONS: [Section; 14] = [
    Section {
        track: 1,
        from: 0.0,
        to: 178.3,
        name: "te_a_iz1",
    },
    Section {
        track: 1,
        from: 178.3,
        to: 610.0,
        name: "te_a_it1",
    },
    Section {
        track: 2,
        from: 178.3,
        to: 610.0,
        name: "te_a_it2",
    },
    Section {
        track: 1,
        from: 610.0,
        to: 800.0,
        name: "te_a_iz2",
    },
    Section {
        track: 2,
        from: 610.0,
        to: 700.0,
        name: "te_a_iz2",
    },
    Section {
        track: 1,
        from: 800.0,
        to: 900.0,
        name: "te_szlak_1",
    },
    Section {
        track: 1,
        from: 900.0,
        to: 1572.0,
        name: "te_prz_1",
    },
    Section {
        track: 1,
        from: 1572.0,
        to: 2250.0,
        name: "te_prz_2",
    },
    Section {
        track: 1,
        from: 2250.0,
        to: 2950.0,
        name: "te_szlak_2",
    },
    Section {
        track: 1,
        from: 2950.0,
        to: 3190.0,
        name: "te_b_iz1",
    },
    Section {
        track: 12,
        from: 3100.0,
        to: 3190.0,
        name: "te_b_iz1",
    },
    Section {
        track: 1,
        from: 3190.0,
        to: 3600.0,
        name: "te_b_it1",
    },
    Section {
        track: 12,
        from: 3190.0,
        to: 3630.0,
        name: "te_b_it2",
    },
    Section {
        track: 1,
        from: 3600.0,
        to: 3900.0,
        name: "te_b_iz2",
    },
];

/// The section between the stations, which is made of others.
const OPEN_LINE: &str = "te_szlak";
const OPEN_LINE_PARTS: [&str; 4] = ["te_szlak_1", "te_prz_1", "te_prz_2", "te_szlak_2"];

/// The aspects of a kind of signal: the end of the name of the event, what it means, the lamps, the command and its values.
type Aspect = (&'static str, &'static str, &'static str, &'static str);

const MAIN: [Aspect; 6] = [
    ("s1", "stop", "0 0 1 0 0", "SetVelocity 0 0"),
    ("s2", "clear", "1 0 0 0 0", "SetVelocity -1 -1"),
    (
        "s5",
        "clear, the next one is at stop",
        "0 1 0 0 0",
        "SetVelocity -1 0",
    ),
    ("s10", "40 km/h, then clear", "1 0 0 1 0", "SetVelocity 40 -1"),
    (
        "s13",
        "40 km/h, the next one is at stop",
        "0 1 0 1 0",
        "SetVelocity 40 0",
    ),
    ("ms2", "shunting allowed", "0 0 0 0 1", "ShuntVelocity 40 0"),
];
const DISTANT: [Aspect; 3] = [
    ("od1", "the signal is at stop", "0 1", "SetVelocity -1 0"),
    ("od2", "the signal is clear", "1 0", "SetVelocity -1 -1"),
    ("od4", "40 km/h at the signal", "0 2", "SetVelocity -1 40"),
];
const SHUNTING: [Aspect; 2] = [
    ("ms1", "no shunting", "1 0", "ShuntVelocity 0 0"),
    ("ms2", "shunting allowed", "0 1", "ShuntVelocity 40 0"),
];

/// The file of a kind of signal, whose parameters are the name, the three coordinates and the angle.
pub fn template(kind: Kind) -> Scene {
    let (about, aspects): (&str, &[Aspect]) = match kind {
        Kind::Main => ("a main signal: name, x, y, z, angle", &MAIN),
        Kind::Distant => ("a distant signal: name, x, y, z, angle", &DISTANT),
        Kind::Shunting => ("a shunting signal: name, x, y, z, angle", &SHUNTING),
    };
    let mut out = Scene::new(about);
    let model = kind.name();
    out.models.insert(model.into());
    let rest = aspects[0];
    out.say(&format!(
        "node -1 0 (p1) model (p2) (p3) (p4) (p5) testowo/{model}.t3d none lights {} endmodel",
        rest.2
    ));
    out.say(&format!(
        "node -1 0 (p1)_sem memcell (p2) (p3) (p4) {} none endmemcell",
        rest.3
    ));
    out.say("event (p1)_info getvalues 0 (p1)_sem endevent");
    for (name, meaning, lamps, command) in aspects {
        out.note(meaning);
        out.say(&format!("event (p1)_{name}_l lights 0 (p1) {lamps} endevent"));
        out.say(&format!(
            "event (p1)_{name}_v updatevalues 0 (p1)_sem {command} endevent"
        ));
        out.say(&format!(
            "event (p1)_{name} multiple 0 none (p1)_{name}_l (p1)_{name}_v endevent"
        ));
    }
    out
}

/// The signals at their places, the points, the routes, the stops and the crossing.
pub fn write(line: &Line, scene: &mut Scene) {
    scene.note("signals");
    for s in &SIGNALS {
        let place = line.at(s.s);
        let side = if s.ahead { ASIDE } else { -ASIDE };
        let at = place.beside(offset(s.track) + side, crate::terrain::FORMATION);
        let turn = angle(&place) + if s.ahead { 0.0 } else { 180.0 };
        scene.say(&format!(
            "include testowo/{}.inc {} {} {} end",
            s.kind.name(),
            s.name,
            nums(at, 3),
            crate::math::num(turn.rem_euclid(360.0), 2)
        ));
        if !s.plate.is_empty() {
            scene.model("", s.plate, at, turn);
        }
    }

    scene.note("cells which the sections write their state to: the second number is 1 with a train inside");
    let mut names: Vec<&str> = SECTIONS.iter().map(|s| s.name).chain([OPEN_LINE]).collect();
    names.dedup();
    for name in names {
        let s = SECTIONS
            .iter()
            .find(|s| s.name == name)
            .map_or(1700.0, |s| s.from);
        let at = line.beside(s, 4.0, 1.0);
        scene.say(&format!(
            "node -1 0 {name} memcell {} none 0 0 none endmemcell",
            nums(at, 1)
        ));
    }

    scene.note("the points: _p for the straight track, _m for the other");
    for t in &TURNOUTS {
        scene.say(&format!("event {0}_p switch 0 {0} 0 endevent", t.name));
        scene.say(&format!("event {0}_m switch 0 {0} 1 endevent", t.name));
        let place = line.at(t.s);
        let turn = if t.facing { 0.0 } else { 180.0 };
        // the machine is on the side the other track does not leave to
        let left = (offset(t.to) - offset(t.from) > 0.0) == t.facing;
        let flip = if left { 0.0 } else { 180.0 };
        scene.beside("", "naped", &place, (offset(t.from), 0.0), turn + flip);
    }

    routes(scene);
    stops(line, scene);
}

/// A route: its name, the section which must be free, what it does then, and what it does otherwise.
struct Route {
    name: &'static str,
    section: &'static str,
    then: &'static str,
    other: &'static str,
}

const ROUTES: [Route; 8] = [
    // from station A to the line
    Route {
        name: "te_a_wyjazd1",
        section: OPEN_LINE,
        then: "te_a_zwr2_p te_a_c1_s5",
        other: "",
    },
    Route {
        name: "te_a_wyjazd2",
        section: OPEN_LINE,
        then: "te_a_zwr2_m te_a_c2_s13",
        other: "",
    },
    // from the line to track 1 of station A, or to track 2 if there is a train on it
    Route {
        name: "te_a_wjazd",
        section: "te_a_it1",
        then: "te_a_zwr2_p te_a_d_s5 te_a_tod_od2",
        other: "te_a_wjazd2",
    },
    Route {
        name: "te_a_wjazd2",
        section: "te_a_it2",
        then: "te_a_zwr2_m te_a_d_s13 te_a_tod_od4",
        other: "",
    },
    // the same at station B
    Route {
        name: "te_b_wyjazd1",
        section: OPEN_LINE,
        then: "te_b_zwr1_p te_b_b1_s5",
        other: "",
    },
    Route {
        name: "te_b_wyjazd2",
        section: OPEN_LINE,
        then: "te_b_zwr1_m te_b_b2_s13",
        other: "",
    },
    Route {
        name: "te_b_wjazd",
        section: "te_b_it1",
        then: "te_b_zwr1_p te_b_a_s5 te_b_toa_od2",
        other: "te_b_wjazd2",
    },
    Route {
        name: "te_b_wjazd2",
        section: "te_b_it2",
        then: "te_b_zwr1_m te_b_a_s13 te_b_toa_od4",
        other: "",
    },
];

fn routes(scene: &mut Scene) {
    scene.note("routes");
    for r in &ROUTES {
        let other = if r.other.is_empty() {
            String::new()
        } else {
            format!(" else {}", r.other)
        };
        scene.say(&format!(
            "event {} multiple 0 {} {}{other} condition memcompare * * 0 endevent",
            r.name, r.section, r.then
        ));
    }
    scene.note("a train behind a signal puts it back to stop");
    for (section, signals) in [
        ("te_a_iz2", "te_a_c1_s1 te_a_c2_s1 te_a_d_s1 te_a_tod_od1"),
        ("te_b_iz1", "te_b_b1_s1 te_b_b2_s1 te_b_a_s1 te_b_toa_od1"),
    ] {
        scene.say(&format!(
            "event {section}:busy multiple 0 none {signals} endevent"
        ));
    }
    scene.note("shunting: the signals are cleared together and go back after three minutes");
    for (name, signals) in [
        ("te_a_manewry", ["te_a_tm1", "te_a_tm3"]),
        ("te_b_manewry", ["te_b_tm2", "te_b_tm3"]),
    ] {
        let [a, b] = signals;
        scene.say(&format!(
            "event {name} multiple 0 none {a}_ms2 {b}_ms2 {name}_koniec endevent"
        ));
        scene.say(&format!(
            "event {name}_koniec multiple 180 none {a}_ms1 {b}_ms1 endevent"
        ));
    }
}

/// The keys which set the routes when the player is at a station.
const KEYS: [(&str, u8, f64, f64); 6] = [
    ("te_a_wyjazd1", 1, 450.0, 450.0),
    ("te_a_wyjazd2", 2, 450.0, 450.0),
    ("te_a_manewry", 3, 450.0, 450.0),
    ("te_b_wyjazd1", 1, 3400.0, 450.0),
    ("te_b_wyjazd2", 2, 3400.0, 450.0),
    ("te_b_manewry", 3, 3400.0, 450.0),
];

/// The switches which are set by hand: their name, the key, and where the player has to be.
const HAND_SWITCHES: [(&str, u8, f64); 4] = [
    ("te_a_zwr1", 4, 450.0),
    ("te_a_zwr3", 5, 450.0),
    ("te_b_zwr2", 4, 3400.0),
    ("te_b_zwr3", 5, 3400.0),
];

fn stops(line: &Line, scene: &mut Scene) {
    scene.note(
        "where passenger trains stop; the last number says on which side the platform is: 1 left, 2 right",
    );
    for (event, track, s, ahead, station) in STOPS {
        let place = line.at(s);
        let on_right = (station == STATION_A) == ahead;
        let side = if on_right { 2 } else { 1 };
        let at = place.beside(offset(track), RAIL);
        scene.say(&format!(
            "event {event} putvalues 0 none {} PassengerStopPoint:{station} 0 {side} endevent",
            nums(at, 2)
        ));
    }
    scene.note("keys: with a digit the player sets the routes of the station he is at");
    for (event, key, s, radius) in KEYS {
        scene.say(&format!(
            "node -1 0 {event}_klawisz eventlauncher {} {radius} {key} 0 {event} none end",
            nums(line.beside(s, 0.0, 0.0), 1)
        ));
    }
    scene.note(
        "the switches no route sets: 4 the far end of the loop, 5 the siding; with shift to the side track",
    );
    for (switch, key, s) in HAND_SWITCHES {
        scene.say(&format!(
            "node -1 0 {switch}_klawisz eventlauncher {} 450 {key} 0 {switch}_p {switch}_m end",
            nums(line.beside(s, 0.0, 0.0), 1)
        ));
    }
}

/// The isolated section made of others. It comes after the tracks.
pub fn areas() -> String {
    format!("area {OPEN_LINE} {} endarea\n", OPEN_LINE_PARTS.join(" "))
}

/// The barriers of the crossing with their lamps, bell and events.
pub fn crossing(line: &Line, land: &Land, scene: &mut Scene) {
    let place = line.at(CROSSING);
    scene.note("the barriers: one on each side of the track, on the right side of the road");
    let mut lights = [String::new(), String::new()];
    for (i, side) in [1.0, -1.0].into_iter().enumerate() {
        // a car on this side drives against `side`, its right hand is where the barrier stands
        let right = side * 4.6;
        let edge = -side * 3.15;
        let mut at = line.beside(CROSSING + edge, right, 0.0);
        at.y = land.road(right) - 0.05;
        let turn = angle(&place) + if side > 0.0 { 90.0 } else { -90.0 };
        let name = format!("te_prz_rogatka{}", i + 1);
        scene.model_with(&name, "rogatka", at, turn, "lights 0 0");
        for (k, state) in ["0 0", "2 2"].into_iter().enumerate() {
            let event = format!("te_prz_swiatla{}_{k}", i + 1);
            scene.say(&format!("event {event} lights 0 {name} {state} endevent"));
            lights[k] += &format!(" {event}");
        }
        for (event, delay, down) in [("dol", 7, BOOM_DOWN), ("gora", 1, 0.0)] {
            scene.say(&format!(
                "event te_prz_ramie{}_{event} animation {delay} {name} rotate {BOOM} 0 {down} 0 9 endevent",
                i + 1
            ));
        }
    }
    let mut box_at = line.beside(CROSSING - 7.0, 6.5, 0.0);
    box_at.y = land.height(CROSSING - 7.0, 6.5);
    scene.model("", "szafa", box_at, angle(&place));
    let bell = box_at + v(0.0, 2.0, 0.0);
    scene.say(&format!(
        "node 250 0 te_prz_dzwonek sound {} testowo/dzwonek_przejazdu endsound",
        nums(bell, 1)
    ));
    scene.say("event te_prz_dzwon_1 sound 0 te_prz_dzwonek -1 endevent");
    scene.say("event te_prz_dzwon_0 sound 16 te_prz_dzwonek 0 endevent");
    let at = line.beside(CROSSING, 5.0, 1.0);
    scene.note(
        "the state of the crossing; a train closes it from either side and opens it when it has passed",
    );
    scene.say(&format!(
        "node -1 0 te_prz_stan memcell {} otwarty 0 0 none endmemcell",
        nums(at, 1)
    ));
    scene.say("event te_prz_stan_z updatevalues 0 te_prz_stan zamkniety * * endevent");
    scene.say("event te_prz_stan_o updatevalues 0 te_prz_stan otwarty * * endevent");
    scene.say(&format!(
        "event te_prz_zamknij multiple 0 te_prz_stan te_prz_stan_z{} te_prz_dzwon_1 te_prz_dzwon_0 te_prz_ramie1_dol te_prz_ramie2_dol condition memcompare otwarty * * endevent",
        lights[1]
    ));
    scene.say(&format!(
        "event te_prz_otworz multiple 0 te_prz_stan te_prz_stan_o te_prz_ramie1_gora te_prz_ramie2_gora{} condition memcompare zamkniety * * endevent",
        lights[0]
    ));
    // the section on one side is entered while the train is still in the other: then it is leaving
    for (mine, other) in [("te_prz_1", "te_prz_2"), ("te_prz_2", "te_prz_1")] {
        scene.say(&format!(
            "event {mine}:busy multiple 0 {other} te_prz_zamknij condition memcompare * * 0 endevent"
        ));
        scene.say(&format!(
            "event {mine}:free multiple 0 none te_prz_otworz endevent"
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signals_stand_clear_of_the_tracks() {
        for s in &SIGNALS {
            let r = offset(s.track) + if s.ahead { ASIDE } else { -ASIDE };
            for track in [1, 2, 3, 12, 13] {
                let station_a = [2, 3].contains(&track);
                if track != 1 && (s.s < 2000.0) != station_a {
                    continue;
                }
                assert!((offset(track) - r).abs() > 2.4, "{} at track {track}", s.name);
            }
        }
    }

    #[test]
    fn sections_do_not_overlap() {
        for (i, a) in SECTIONS.iter().enumerate() {
            for b in &SECTIONS[i + 1..] {
                assert!(
                    a.track != b.track || a.to <= b.from || b.to <= a.from,
                    "{a:?} {b:?}"
                );
            }
        }
    }

    #[test]
    fn every_aspect_has_all_lamps() {
        for (aspects, lamps) in [(&MAIN[..], 5), (&DISTANT[..], 2), (&SHUNTING[..], 2)] {
            for a in aspects {
                assert_eq!(a.2.split(' ').count(), lamps, "{}", a.0);
                assert_eq!(a.3.split(' ').count(), 3, "{}", a.0);
            }
        }
    }

    #[test]
    fn trains_reach_the_barriers_late_enough() {
        // the lamps blink for 7 s and the boom comes down for 10 s
        let from = SECTIONS.iter().find(|s| s.name == "te_prz_1").unwrap().from;
        let time = (CROSSING - from) / (Line::limit(1000.0) / 3.6);
        assert!(time > 7.0 + BOOM_DOWN / 9.0 + 8.0, "{time}");
    }
}

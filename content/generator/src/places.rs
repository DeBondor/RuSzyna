// SPDX-License-Identifier: MPL-2.0
//! Where everything stands which is not a track, a wire or a signal.

use crate::buildings::{BACK, EDGE, MODULE, PLATFORM};
use crate::crane;
use crate::line::{LENGTH, Line};
use crate::math::{Dice, V3, cos, num, nums, sin};
use crate::models::{KILOMETRES, kilometre};
use crate::scene::{Scene, angle};
use crate::terrain::{CROSSING, FORMATION, Land};
use crate::tracks::{SIDING_END, Track, offset, road};

/// The platforms: from where to where, and the side of track 1.
pub const PLATFORM_A: (f64, f64) = (300.0, 480.0);
pub const PLATFORM_B: (f64, f64) = (3330.0, 3480.0);
/// The middle of the footbridge.
pub const BRIDGE_AT: f64 = 415.0;
/// The crane beside the siding of station A.
const CRANE_AT: f64 = 372.0;
/// The streets of the stations run beside the line, this far from it.
const STREET: f64 = 22.0;

/// Where the substation is.
pub fn substation(line: &Line) -> V3 {
    line.beside(720.0, 16.0, FORMATION)
}

/// A station seen from its platform: `ahead` runs along the line with the platform on the right hand.
struct Station<'a> {
    line: &'a Line,
    /// Where `ahead` is 0, and whether it runs towards station A.
    from: f64,
    back: bool,
}

impl Station<'_> {
    /// Places a model `ahead` along the platform and `right` from the axis of track 1.
    fn put(
        &self,
        scene: &mut Scene,
        model: &str,
        (ahead, right, up): (f64, f64, f64),
        turn: f64,
        more: &str,
    ) {
        let sign = if self.back { -1.0 } else { 1.0 };
        let place = self.line.at(self.from + sign * ahead);
        let turn = angle(&place) + turn + if self.back { 180.0 } else { 0.0 };
        scene.model_with("", model, place.beside(sign * right, up), turn, more);
    }
}

/// What a platform and its surroundings have, the same way at both stations. `ahead` counts from its first end.
fn platform(scene: &mut Scene, station: &Station, length: f64, building: (&str, f64), name: &str) {
    for i in 0..(length / MODULE).round() as usize {
        station.put(scene, "peron", (MODULE * i as f64, EDGE, 0.0), 0.0, "");
    }
    station.put(scene, "peron_koniec", (0.0, EDGE, 0.0), 0.0, "");
    station.put(scene, "peron_koniec_2", (length, BACK, 0.0), 180.0, "");
    let (model, at) = building;
    station.put(scene, model, (at, BACK, PLATFORM), -90.0, "");
    // everything else keeps away from the building and from the stairs of the bridge
    let busy = |ahead: f64| (ahead - at).abs() < 12.0 || (length > 160.0 && (96.0..122.0).contains(&ahead));
    let mut ahead = 7.0;
    while ahead < length {
        if !busy(ahead) {
            station.put(scene, "latarnia", (ahead, 6.6, PLATFORM), 0.0, "lights 3");
        }
        ahead += 19.0;
    }
    for ahead in [18.0, 74.0, 134.0] {
        station.put(scene, name, (ahead, 6.5, PLATFORM), -90.0, "");
    }
    for ahead in [12.0, 30.0, 80.0, 128.0, 142.0] {
        if !busy(ahead) && ahead < length {
            station.put(scene, "lawka", (ahead, 5.9, PLATFORM), -90.0, "");
            station.put(scene, "kosz", (ahead + 1.6, 6.2, PLATFORM), 0.0, "");
        }
    }
    station.put(scene, "wiata", (length - 30.0 + 2.0, 5.0, PLATFORM), -90.0, "");
    station.put(scene, "tablica_rozklad", (at + 14.0, 6.4, PLATFORM), -90.0, "");
    station.put(scene, "tablica_wyjscie", (at - 13.5, 6.4, PLATFORM), 0.0, "");
    station.put(scene, "tablica_peron", (at + 17.0, 6.4, PLATFORM), 0.0, "");
    station.put(scene, "w4", (length - 0.5, 2.4, PLATFORM), 0.0, "");
    station.put(scene, "w4", (0.5, 2.4, PLATFORM), 180.0, "");
}

/// The crane beside the siding and what sets it to work: it lifts by a clip of its model, and turns by a channel, set a little
/// farther ten times a second.
fn crane(line: &Line, scene: &mut Scene) {
    const STEPS: u32 = 30;
    scene.note("the crane: the sixth action of the scenery or a click lifts, the seventh or a click with shift turns it to the track and back");
    let place = line.at(CRANE_AT);
    scene.beside("te_zuraw", "zuraw", &place, (-13.7, FORMATION), 0.0);
    scene.say(&format!(
        "event te_zuraw_podnies animation 0 te_zuraw clip {} 1 endevent",
        crane::CLIP
    ));
    let mut turns = String::new();
    // there, and after a while back
    for step in 1..=STEPS * 2 {
        let there = f64::from(step.min(STEPS * 2 - step)) / f64::from(STEPS);
        let pause = if step > STEPS { 6.0 } else { 0.0 };
        scene.say(&format!(
            "event te_zuraw_obrot{step} animation {} te_zuraw channel {} {} endevent",
            num(f64::from(step) * 0.1 + pause, 1),
            crane::CHANNEL,
            num(there * crane::MOST_TURN, 1)
        ));
        turns += &format!(" te_zuraw_obrot{step}");
    }
    scene.say(&format!("event te_zuraw_obroc multiple 0 none{turns} endevent"));
    scene.say("event keyctrl06 multiple 0 none te_zuraw_podnies endevent");
    scene.say("event keyctrl07 multiple 0 none te_zuraw_obroc endevent");
    // it has the name of the model, so that a click on that finds it
    scene.say(&format!(
        "node -1 0 te_zuraw eventlauncher {} 5 none 0 te_zuraw_podnies te_zuraw_obroc end",
        nums(place.beside(-13.7, FORMATION), 1)
    ));
}

/// Station A.
pub fn station_a(line: &Line, land: &Land, scene: &mut Scene) {
    scene.note("the platform and what is on it");
    let (from, to) = PLATFORM_A;
    let station = Station {
        line,
        from,
        back: false,
    };
    platform(
        scene,
        &station,
        to - from,
        ("dworzec_testowo", 45.0),
        "nazwa_testowo",
    );
    scene.beside("", "kladka", &line.at(BRIDGE_AT), (0.0, 0.0), 0.0);
    scene.beside(
        "",
        "tablica_kladka",
        &line.at(BRIDGE_AT - 22.0),
        (3.9, PLATFORM),
        0.0,
    );
    scene.beside("", "tablica_zakaz", &line.at(296.0), (3.0, FORMATION), 0.0);
    scene.note("the goods side");
    scene.beside("", "magazyn", &line.at(340.0), (-13.7, FORMATION), 90.0);
    for s in [326.0, 356.0] {
        scene.beside("", "latarnia_ulica", &line.at(s), (-15.0, FORMATION), 180.0);
    }
    crane(line, scene);
    scene.note("the streets and the houses");
    let houses = [
        ("dom_2", 300.0, 31.0),
        ("dom_5", 340.0, 30.0),
        ("dom_1", 378.0, 31.0),
        ("dom_4", 412.0, 32.0),
        ("dom_3", 446.0, 30.5),
        ("dom_1", 300.0, -29.0),
        ("dom_3", 326.0, -30.0),
        ("dom_4", 356.0, -29.5),
        ("dom_2", 392.0, -30.0),
        ("dom_1", 424.0, -31.0),
        ("dom_2", 458.0, -30.0),
        ("dom_4", 494.0, -29.0),
    ];
    town(line, land, scene, &houses, (270.0, 520.0));
    for s in 0..60 {
        let s = 250.0 + 5.0 * f64::from(s);
        // people come through to the bridge
        if !(396.0..408.0).contains(&s) {
            scene.beside("", "siatka", &line.at(s), (-18.0, FORMATION), 90.0);
        }
    }
    let mut car = |model: &str, s: f64, r: f64, turn: f64| {
        scene.beside("", model, &line.at(s), (r, FORMATION + 0.02), turn);
    };
    car("auto_1", 366.0, 17.6, -90.0);
    car("auto_2", 369.0, 17.6, 90.0);
    car("auto_3", 375.0, 17.6, 90.0);
    car("auto_2", 404.0, -19.6, 0.0);
    scene.beside("", "podstacja", &line.at(720.0), (16.0, FORMATION), -90.0);
}

/// Station B.
pub fn station_b(line: &Line, land: &Land, scene: &mut Scene) {
    scene.note("the platform and what is on it");
    let (from, to) = PLATFORM_B;
    let station = Station {
        line,
        from: to,
        back: true,
    };
    platform(
        scene,
        &station,
        to - from,
        ("dworzec_probowice", 60.0),
        "nazwa_probowice",
    );
    scene.note("the goods side");
    scene.beside("", "magazyn", &line.at(3436.0), (13.7, FORMATION), -90.0);
    scene.beside("", "latarnia_ulica", &line.at(3424.0), (15.0, FORMATION), 0.0);
    scene.beside("", "latarnia_ulica", &line.at(3448.0), (15.0, FORMATION), 0.0);
    scene.note("the streets and the houses");
    let houses = [
        ("dom_4", 3350.0, -30.0),
        ("dom_2", 3384.0, -31.0),
        ("dom_1", 3418.0, -30.0),
        ("dom_3", 3448.0, -30.0),
        ("dom_1", 3380.0, 30.0),
        ("dom_4", 3460.0, 31.0),
    ];
    town(line, land, scene, &houses, (3320.0, 3500.0));
    let mut car = |model: &str, s: f64, r: f64, turn: f64| {
        scene.beside("", model, &line.at(s), (r, FORMATION + 0.02), turn);
    };
    car("auto_3", 3446.0, -17.6, 90.0);
    car("auto_1", 3449.0, -17.6, -90.0);
}

/// Houses with their fronts to the streets, and the lamps of these.
fn town(line: &Line, land: &Land, scene: &mut Scene, houses: &[(&str, f64, f64)], street: (f64, f64)) {
    for (model, s, r) in houses {
        let mut at = land.at(*s, *r);
        // a little over the ground, which is rarely level
        at.y += 0.05;
        let turn = if *r > 0.0 { -90.0 } else { 90.0 };
        scene.model("", model, at, angle(&line.at(*s)) + turn);
    }
    let mut s = street.0 + 15.0;
    while s < street.1 {
        for side in [-1.0, 1.0] {
            let at = land.at(s, side * (STREET + 4.0));
            let turn = if side > 0.0 { 0.0 } else { 180.0 };
            scene.model_with("", "latarnia_ulica", at, angle(&line.at(s)) + turn, "lights 3");
        }
        s += 45.0;
    }
}

/// Everything beside the open line.
pub fn open_line(line: &Line, land: &Land, scene: &mut Scene) {
    scene.note("the ends of the rails");
    scene.beside("", "koziol", &line.at(2.5), (0.0, 0.0), 180.0);
    scene.beside("", "koziol", &line.at(LENGTH - 2.5), (0.0, 0.0), 0.0);
    for (track, end) in SIDING_END {
        let (s, turn) = if track == 3 {
            (end - 2.5, 0.0)
        } else {
            (end + 2.5, 180.0)
        };
        scene.beside("", "koziol", &line.at(s), (offset(track), 0.0), turn);
    }
    scene.note("a post every 500 m");
    for i in 0..KILOMETRES.len() {
        let s = 500.0 * i as f64;
        // away from the second tracks
        let right = if s < 2000.0 { 3.4 } else { -3.4 };
        scene.beside("", &kilometre(i), &line.at(s + 1.0), (right, FORMATION), 0.0);
    }
    scene.note("the speeds: every board stands on the right hand of those whom it tells");
    for (s, ahead, behind) in [(800.0, 8, 6), (1700.0, 7, 8), (2050.0, 8, 7), (2950.0, 6, 8)] {
        for (speed, s, right, turn) in [(ahead, s, 3.0, 0.0), (behind, s - 4.0, -3.0, 180.0)] {
            scene.beside(
                "",
                &format!("predkosc_{speed}"),
                &line.at(s),
                (right, FORMATION),
                turn,
            );
        }
    }
    scene.note("the boards which count down to a distant signal");
    for (n, before) in [(1, 100.0), (2, 200.0), (3, 290.0)] {
        let model = format!("wskaznik_{n}");
        scene.beside("", &model, &line.at(2500.0 - before), (2.8, FORMATION), 0.0);
        if n < 3 {
            scene.beside(
                "",
                &model,
                &line.at(1350.0 + before - 10.0),
                (-2.8, FORMATION),
                180.0,
            );
        }
    }
    scene.note("the houses at the crossing");
    let heading = angle(&line.at(CROSSING));
    for (model, along, right) in [
        ("dom_1", -14.0, 38.0),
        ("dom_4", 13.0, 62.0),
        ("dom_3", -14.0, 88.0),
        ("dom_2", 14.0, -45.0),
        ("dom_1", -13.0, -74.0),
    ] {
        let at = land.at(CROSSING + along, right);
        // their fronts look at the road
        let turn = if along > 0.0 { 0.0 } else { 180.0 };
        scene.model("", model, at, heading + turn);
    }
    for (along, right, model) in [(-6.0, 22.0, "tablica_uwaga"), (6.0, -22.0, "tablica_uwaga")] {
        let turn = if right > 0.0 { 90.0 } else { -90.0 };
        scene.model("", model, land.at(CROSSING + along, right), heading + turn);
    }
    let shop = land.at(CROSSING + 11.0, 50.0);
    scene.model("", "tablica_sklep", shop, heading);
}

/// The roads.
pub fn roads(line: &Line, land: &Land) -> Vec<Track> {
    let mut out = Vec::new();
    let across: Vec<V3> = (0..=16)
        .map(|i| {
            let r = -200.0 + 25.0 * f64::from(i);
            let mut p = line.beside(CROSSING, r, 0.0);
            p.y = land.road(r);
            p
        })
        .collect();
    out.extend(road("te_droga_przejazd", &across, 5.5, 50.0, ["", ""]));
    for (name, right, from, to) in [
        ("te_ulica_a1", STREET, 270.0, 520.0),
        ("te_ulica_a2", -STREET, 270.0, 520.0),
        ("te_ulica_b1", -STREET, 3320.0, 3500.0),
    ] {
        let n = ((to - from) / 50.0_f64).round() as usize;
        let points: Vec<V3> = (0..=n)
            .map(|i| line.beside(from + (to - from) * i as f64 / n as f64, right, FORMATION + 0.05))
            .collect();
        out.extend(road(name, &points, 5.5, 30.0, ["", ""]));
    }
    out
}

/// Trees and bushes, in groups, where there is nothing else.
pub fn nature(land: &Land, scene: &mut Scene) {
    let mut dice = Dice::new(2026);
    let free = |s: f64, r: f64| {
        let (left, right) = Land::level(s);
        let room = if r < 0.0 { left } else { right };
        let near_road = (s - CROSSING).abs() < 24.0;
        let near_town = [(250.0, 540.0), (3300.0, 3520.0)]
            .iter()
            .any(|(a, b)| (*a..=*b).contains(&s) && r.abs() < 46.0);
        r.abs() > room + 5.0 && !near_road && !near_town
    };
    scene.note("woods");
    let kinds = ["lipa_1", "lipa_2", "brzoza_1", "brzoza_2", "swierk_1", "swierk_2"];
    for _ in 0..95 {
        let (s, side) = (
            dice.range(-30.0, LENGTH + 30.0),
            if dice.below(2) == 0 { -1.0 } else { 1.0 },
        );
        let r = side * (12.0 + dice.unit() * dice.unit() * 170.0);
        // a wood is mostly of one kind
        let kind = 2 * dice.below(3);
        for _ in 0..5 + dice.below(9) {
            let (a, d) = (dice.range(0.0, std::f64::consts::TAU), dice.unit().sqrt() * 26.0);
            let (s, r) = (s + d * cos(a), r + d * sin(a));
            let other = dice.below(6);
            let model = if dice.below(5) == 0 {
                kinds[other]
            } else {
                kinds[kind + other % 2]
            };
            let turn = dice.range(0.0, 60.0);
            if free(s, r) && (r > 0.0) == (side > 0.0) {
                scene.model("", model, land.at(s, r), turn);
            }
        }
    }
    scene.note("bushes along the line");
    for _ in 0..260 {
        let s = dice.range(780.0, 3000.0);
        let r = dice.range(6.5, 26.0) * if dice.below(2) == 0 { -1.0 } else { 1.0 };
        let turn = dice.range(0.0, 60.0);
        let on_portal = (s - 2080.0).abs() < 4.0 || (s - 2200.0).abs() < 4.0;
        if (s - CROSSING).abs() > 9.0 && !on_portal {
            scene.model("", "krzak", land.at(s, r), turn);
        }
    }
    scene.note("sounds");
    let mut names = Vec::new();
    for (i, (s, r, range, sound)) in [
        (380.0, 60.0, 250, "ptaki"),
        (390.0, 9.0, 60, "dworzec_gwar"),
        (1200.0, 40.0, 300, "ptaki"),
        (1610.0, -60.0, 250, "wies"),
        (1850.0, -40.0, 300, "swierszcze"),
        (2140.0, 0.0, 90, "tunel_krople"),
        (2700.0, 50.0, 300, "ptaki"),
        (3405.0, -9.0, 60, "dworzec_gwar"),
        (720.0, 18.0, 50, "transformator"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut at = land.at(s, r);
        at.y = if sound == "tunel_krople" {
            at.y - 8.0
        } else {
            at.y + 2.0
        };
        scene.say(&format!(
            "node {} 0 te_dzwiek_{i} sound {} testowo/{sound} endsound",
            num(f64::from(range), 0),
            nums(at, 1)
        ));
        names.push(format!("te_dzwiek_{i}"));
    }
    // an event with this word in its name runs by itself as the scenery starts
    scene.say(&format!(
        "event te_dzwieki_onstart sound 0 {} -1 endevent",
        names.join("|")
    ));
}

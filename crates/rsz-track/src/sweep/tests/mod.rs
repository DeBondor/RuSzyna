// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_sweep_characterisation.cpp, tests/unit/golden_text.h
//! The models laid along curves against what the original makes of them. The texts in `golden` are those of its unit tests, without
//! what only its editor has: the definition written back, the point nearest to another one and the length of the model.

mod copies;
mod line;

use std::fmt::Write as _;

use rsz_core::glam::DVec3;
use rsz_scenery::Stretch;

use self::line::{Line, platform_by};
use super::neighbours::turned;
use super::*;
use crate::tests::Layout;
use crate::words::Words;

const PI: f64 = std::f64::consts::PI;

/// The same word, or a number which differs in its last digits only. The original gives normals which are no numbers where the model
/// has none, this one gives such as point up.
fn same_word(kept: &str, now: &str) -> bool {
    let bare = |word: &str| word.trim_start_matches('(').to_owned();
    let (kept, now) = (bare(kept), bare(now));
    if kept == now || kept == "nan" {
        return true;
    }
    let (Ok(a), Ok(b)) = (kept.parse::<f64>(), now.parse::<f64>()) else {
        return false;
    };
    let whole = |word: &str| word.bytes().all(|byte| byte == b'-' || byte.is_ascii_digit());
    if whole(&kept) && whole(&now) {
        return a == b;
    }
    (a - b).abs() <= 2e-6 * 1.0_f64.max(a.abs()).max(b.abs())
}

fn check(name: &str, kept: &str, now: &str) {
    for (number, (kept, now)) in kept.lines().zip(now.lines()).enumerate() {
        let words = |line: &str| line.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
        let (a, b) = (words(kept), words(now));
        assert!(
            a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| same_word(a, b)),
            "{name}, line {}\nkept: {kept}\nnow:  {now}",
            number + 1
        );
    }
    assert_eq!(kept.lines().count(), now.lines().count(), "the lines of {name}");
}

fn text_of(vector: DVec3) -> String {
    format!("{} {} {}", vector.x, vector.y, vector.z)
}

fn definition_text(own: &SweepDefinition) -> String {
    let flag = u8::from;
    let mut text = format!(
        "model [{}] skin [{}] bend {} step {} range {} {} offset {} {}\n",
        own.model,
        own.skin.as_deref().unwrap_or("none"),
        flag(own.bend),
        own.step,
        own.from,
        own.to,
        own.lateral,
        own.height
    );
    let flags = [
        own.along_x,
        own.flip,
        own.mirror,
        own.tilt,
        own.face,
        own.widen,
        own.platform,
    ]
    .map(flag);
    let [along, flip, mirror, tilt, face, widen, platform] = flags;
    let _ = write!(
        text,
        "along_x {along} flip {flip} mirror {mirror} tilt {tilt} face {face} widen {widen} platform {platform} \
         anchors {} {} point {} scale {}\nparameters",
        own.side_anchor as u8,
        own.height_anchor as u8,
        text_of(own.point),
        text_of(own.scale)
    );
    for parameter in &own.parameters {
        let _ = write!(text, " [{parameter}]");
    }
    text.push('\n');
    for piece in &own.pieces {
        text.push_str("piece");
        for point in [piece.start, piece.control1, piece.control2, piece.end] {
            let _ = write!(text, " ({} )", text_of(point));
        }
        let [from, to] = piece.roll;
        let _ = writeln!(text, " rolls {from} {to} radius {}", piece.radius);
    }
    text
}

#[test]
fn definitions_are_read() {
    let mut text = String::new();
    for line in include_str!("golden/definition.txt").lines() {
        let Some(definition) = line.strip_prefix("definition ") else {
            continue;
        };
        // the reader of the scenery takes the words up to `endsweep`
        let own: Vec<String> = (definition.split_whitespace())
            .take_while(|word| *word != "endsweep")
            .map(str::to_owned)
            .collect();
        let mut words = Words::new(&own);
        let read = SweepDefinition::read(&mut words, DVec3::new(100.0, 0.0, -50.0));
        let _ = write!(text, "{line}\n{}", definition_text(&read));
        let sweep = Sweep::new(read, &Neighbours::default(), true);
        let _ = writeln!(text, "length {}", sweep.length());
        for problem in words.finish() {
            let _ = writeln!(text, "log Bad sweep: {problem} of \"of the test\" in file \"\"");
        }
    }
    check("definition", include_str!("golden/definition.txt"), &text);
}

/// The curve every few metres, a little beyond its ends as well.
fn curve_text(definition: &SweepDefinition, neighbours: &Neighbours, every: f64) -> String {
    let sweep = Sweep::new(definition.clone(), neighbours, true);
    let middle = sweep.frame_at(0.5 * sweep.length()).position;
    let [from, to] = sweep.range();
    let mut text = format!(
        "length {} location {} range {from} {to}\n",
        sweep.length(),
        text_of(middle)
    );
    let mut station = -6.3;
    while station < sweep.length() + 7.0 {
        let frame = sweep.frame_at(station);
        let Gauge { widening, cant } = frame.gauge;
        let _ = writeln!(
            text,
            "at {station} widening {} {} cant {} {} setback {} rise {} distance {}",
            widening[0],
            widening[1],
            cant[0],
            cant[1],
            sweep.setback(&frame.gauge),
            sweep.rise(&frame),
            sweep.distance_at(station)
        );
        station += every;
    }
    text
}

#[test]
fn the_frames_of_a_curve() {
    let mut text = String::new();
    let mut route = Line::new(DVec3::new(10.0, 5.0, -20.0), 0.3);
    let mut own = platform_by(&[
        route.climbing(20.0, 0.0, [0.0, 0.0], 0.01),
        route.canted(35.0, 250.0, [0.0, 4.0]),
        route.canted(15.0, -190.0, [4.0, -2.0]),
    ]);
    let none = Neighbours::default();
    for variant in 0..8 {
        own.widen = variant % 2 == 0;
        own.platform = variant % 4 > 1;
        own.tilt = variant > 5;
        own.lateral = if variant < 4 { 1.725 } else { -1.725 };
        own.height = if variant % 3 == 0 { 0.0 } else { 0.96 };
        let _ = write!(text, "variant {variant}\n{}", curve_text(&own, &none, 9.1));
        let sweep = Sweep::new(own.clone(), &none, true);
        let frame = sweep.frame_at(41.0);
        let _ = writeln!(
            text,
            "frame {} forward {} left {} up {} roll {}\nstation {}",
            text_of(frame.position),
            text_of(frame.forward),
            text_of(frame.left),
            text_of(frame.up),
            frame.roll,
            sweep.station_at(sweep.distance_at(33.3))
        );
    }
    let straight = Stretch {
        start: DVec3::new(4.0, 1.0, 5.0),
        end: DVec3::new(16.0, 2.0, 21.0),
        roll: [1.0, 3.0],
        ..Stretch::default()
    };
    for (name, pieces) in [("no control points\n", vec![straight]), ("no pieces\n", vec![])] {
        text += name;
        text += &curve_text(&platform_by(&pieces), &none, 4.7);
    }
    text += &curve_text(&SweepDefinition::default(), &none, 4.7);
    check("frames", include_str!("golden/frames.txt"), &text);
}

/// Tracks of one path each.
fn rails(paths: &[Stretch]) -> Neighbours {
    let mut all = Neighbours::default();
    for path in paths {
        all.add(true, false, vec![*path]);
    }
    all
}

#[test]
fn the_tracks_beyond_the_ends_lead_the_gauge_in() {
    let mut text = String::new();
    let mut start = Line::new(DVec3::new(120.0, 0.0, 130.0), 0.2);
    let own = start.go(30.0, 0.0);
    let state = platform_by(&[own]);
    let (at, heading) = (own.end, start.heading);
    let mut described = |name: &str, state: &SweepDefinition, tracks: &Neighbours| {
        let _ = write!(text, "==== {name}\n{}", curve_text(state, tracks, 4.7));
    };
    described("no region", &state, &rails(&[]));
    described("no tracks", &state, &rails(&[]));
    described("its own track", &state, &rails(&[own]));

    let mut beyond = Line::new(at, heading);
    let mut tracks = rails(&[
        turned(&own),
        beyond.go(8.0, 300.0),
        turned(&beyond.canted(9.0, 250.0, [0.0, 3.0])),
        beyond.canted(40.0, 190.0, [3.0, 3.0]),
        beyond.go(40.0, -150.0),
    ]);
    described("a curve in pieces after the end", &state, &tracks);
    let before = Line::new(own.start, heading + PI).canted(50.0, -200.0, [2.0, 5.0]);
    tracks.add(true, false, vec![before]);
    described("and one before the start", &state, &tracks);

    let straight = Line::new(at, heading).go(60.0, 0.0);
    let branch = Line::new(at, heading).go(30.0, -190.0);
    for (name, paths) in [("first", [straight, branch]), ("second", [branch, straight])] {
        let mut tracks = Neighbours::default();
        tracks.add(true, true, paths.to_vec());
        described(&format!("a switch, its straight path {name}"), &state, &tracks);
    }

    let curve = Line::new(at, heading).go(60.0, 200.0);
    let mut tracks = Neighbours::default();
    tracks.add(false, false, vec![curve]);
    described("a removed track and a road", &state, &tracks);
    for (aside, turn) in [(0.02, 0.0), (0.0, 0.6), (0.0, 3.0)] {
        let from = at + DVec3::Z * aside;
        tracks.add(true, false, vec![Line::new(from, heading + turn).go(60.0, 200.0)]);
    }
    described("tracks which don't go on from the end", &state, &tracks);
    tracks.add(true, false, vec![curve]);
    described("and one which does", &state, &tracks);

    let mut ring = Line::new(at, heading);
    let circle: Vec<Stretch> = (0..4).map(|_| ring.go(6.0, 12.0 / PI)).collect();
    described("a loop", &state, &rails(&circle));
    let mut ring = Line::new(at, heading);
    let circle: Vec<Stretch> = (0..4).map(|_| ring.go(15.0, 30.0 / PI)).collect();
    let tracks = [circle[0], turned(&circle[1]), circle[2], turned(&circle[3])];
    described("a ring of its own pieces", &platform_by(&circle), &rails(&tracks));

    let mut chain = Line::new(at, heading);
    let short: Vec<Stretch> = (0..20)
        .map(|index| chain.go(1.0, if index < 12 { 0.0 } else { 190.0 }))
        .collect();
    let name = "short tracks, more than are looked through";
    described(name, &state, &rails(&short));

    let mut edge = Line::new(DVec3::new(0.0, 0.0, 249_980.0), 0.0);
    let last = edge.go(30.0, 0.0);
    let tracks = rails(&[last, edge.go(30.0, 200.0)]);
    described("the end out of the region", &platform_by(&[last]), &tracks);
    check("beyond", include_str!("golden/beyond.txt"), &text);
}

#[test]
fn switches_beside_the_curve_widen_the_gauge() {
    let mut text = String::new();
    let zero = DVec3::new(40.0, 1.0, 60.0);
    let heading: f64 = 0.4;
    let mut described = |name: &str, pieces: &[Stretch], tracks: &Neighbours| {
        for (lateral, height) in [(1.725, 0.96), (-1.725, 0.96), (1.6, 0.1)] {
            let own = SweepDefinition {
                lateral,
                height,
                platform: height < 0.5,
                ..platform_by(pieces)
            };
            let curve = curve_text(&own, tracks, 6.1);
            let _ = write!(text, "==== {name} lateral {lateral} height {height}\n{curve}");
        }
    };
    // a switch which starts on the line, leads along it or against it, and its second path leaves to one side
    let laid = |station: f64, along: bool, radius: f64, aside: f64| {
        let forward = DVec3::new(heading.sin(), 0.0, heading.cos());
        let point = zero + forward * station + DVec3::new(-forward.z, 0.0, forward.x) * aside;
        let way = if along { heading } else { heading + PI };
        [0.0, radius]
            .map(|radius| Line::new(point, way).go(27.0, radius))
            .to_vec()
    };
    let straight = [Line::new(zero, heading).go(70.0, 0.0)];
    for along in [true, false] {
        for radius in [190.0, -190.0] {
            let mut tracks = Neighbours::default();
            let paths = laid(32.3, along, radius, 0.0);
            let end = paths[1].end;
            tracks.add(true, true, paths);
            let name = format!(
                "{}{}",
                if along { "along" } else { "against" },
                if radius > 0.0 {
                    " to the left"
                } else {
                    " to the right"
                }
            );
            described(&format!("a switch {name}"), &straight, &tracks);
            let way = heading + if along { 0.0 } else { PI } + 27.0 / radius;
            let mut branch = Line::new(end, way);
            tracks.add(true, false, vec![branch.canted(12.0, radius, [0.0, 3.0])]);
            let back = turned(&branch.canted(40.0, -radius, [3.0, 0.0]));
            tracks.add(true, false, vec![back]);
            described(
                &format!("a switch with a track beyond {name}"),
                &straight,
                &tracks,
            );
        }
    }
    let mut tracks = Neighbours::default();
    tracks.add(true, false, laid(32.3, true, 190.0, 0.0));
    tracks.add(true, true, vec![Line::new(zero, heading).go(27.0, 190.0)]);
    for (station, along, aside) in [
        (-20.0, true, 0.0),
        (95.0, false, 0.0),
        (-20.0, true, -20.0),
        (80.0, false, 20.0),
        (32.3, true, 0.8),
        (32.3, true, 0.2),
        (32.3, true, -0.2),
    ] {
        tracks.add(true, true, laid(station, along, 190.0, aside));
    }
    described("switches which don't count", &straight, &tracks);
    tracks.add(true, true, laid(32.3, true, 190.0, 0.03));
    described("and one a little aside", &straight, &tracks);

    let mut paths = laid(20.0, true, 190.0, 0.0);
    paths[0] = Line::new(paths[0].start, heading + 0.9).go(27.0, 0.0);
    let mut tracks = Neighbours::default();
    tracks.add(true, true, paths);
    described("a switch with a path across", &straight, &tracks);

    let mut route = Line::new(zero, heading);
    let pieces = [
        route.canted(120.0, 0.0, [0.0, 2.0]),
        route.canted(110.0, 600.0, [2.0, 5.0]),
        route.canted(60.0, 600.0, [5.0, 0.0]),
    ];
    let mut tracks = Neighbours::default();
    tracks.add(true, true, laid(40.0, true, 190.0, 0.0));
    tracks.add(true, true, laid(75.0, false, -300.0, 0.0));
    described("two switches by a long curve", &pieces, &tracks);
    check("switches", include_str!("golden/switches.txt"), &text);
}

#[test]
fn gaps_are_filled_with_the_tracks_which_join_the_pieces() {
    let mut text = String::new();
    let mut route = Line::new(DVec3::new(-30.0, 0.0, 15.0), -0.5);
    let first = route.go(20.0, 0.0);
    let gap1 = route.canted(15.0, 300.0, [0.0, 2.0]);
    let gap2 = route.canted(18.0, 300.0, [2.0, 1.0]);
    let second = route.go(25.0, 0.0);
    let between = route.go(12.0, -250.0);
    let third = route.go(10.0, 0.0);
    let mut described = |name: &str, tracks: &Neighbours, pieces: &[Stretch], [from, to]: [f64; 2]| {
        let mut own = SweepDefinition {
            widen: false,
            from,
            to,
            ..platform_by(pieces)
        };
        let changed = tracks.bridge(&mut own);
        let length = Sweep::new(own.clone(), tracks, true).length();
        let _ = write!(
            text,
            "==== {name} range {from} {to}\nchanged {} length {length}\n{}",
            u8::from(changed),
            definition_text(&own)
        );
        if changed {
            let _ = writeln!(
                text,
                "log Sweep \"{name}\": the gaps between its pieces filled with the paths which join them"
            );
        }
    };
    const ALL: [f64; 2] = [0.0, -1.0];
    let none = Neighbours::default();
    described("no gap", &none, &[first, gap1, gap2, second], ALL);
    described("no pieces", &none, &[], ALL);
    described("one piece", &none, &[first], ALL);
    described("no tracks", &none, &[first, second], ALL);

    let mut tracks = rails(&[first, gap1, turned(&gap2), second]);
    for range in [ALL, [5.0, 12.0], [5.0, 60.0], [54.0, 60.0]] {
        described("two tracks in the gap", &tracks, &[first, second], range);
    }
    let three = [first, second, third];
    described("the second gap stays", &tracks, &three, [54.0, 75.0]);
    tracks.add(true, false, vec![between]);
    described("two gaps", &tracks, &three, [54.0, 75.0]);
    let filled = [first, gap1, gap2, second, third];
    described("the first gap filled already", &tracks, &filled, [54.0, 85.0]);

    let two = [first, second];
    described("a removed track in the gap", &rails(&[gap2]), &two, ALL);

    let at = first.end;
    let mut tracks = Neighbours::default();
    tracks.add(true, true, vec![gap1, Line::new(at, -0.5).go(15.0, -190.0)]);
    tracks.add(true, false, vec![Line::new(at, 1.2).go(33.0, 0.0)]);
    tracks.add(true, false, vec![gap2]);
    described("a switch and a crossing in the gap", &tracks, &two, ALL);

    let mut tracks = Neighbours::default();
    tracks.add(true, false, vec![first, turned(&first)]);
    tracks.add(true, false, vec![gap1]);
    described("a dead end", &tracks, &two, ALL);

    let mut crumbs = Line::new(at, -0.5);
    let tracks = rails(&[0.009, 0.009, 8.0].map(|length| crumbs.go(length, 0.0)));
    let pieces = [first, crumbs.go(10.0, 0.0)];
    described("crumbs of tracks in the gap", &tracks, &pieces, ALL);

    let mut chain = Line::new(at, -0.5);
    let mut tracks = Neighbours::default();
    for count in 1..=21 {
        tracks.add(true, false, vec![chain.go(1.0, 0.0)]);
        if count > 18 {
            let pieces = [first, chain.clone().go(10.0, 0.0)];
            described(&format!("{count} tracks in the gap"), &tracks, &pieces, ALL);
        }
    }
    check("bridge", include_str!("golden/bridge.txt"), &text);
}

#[test]
fn a_scenery_gives_its_sweeps() {
    let mut layout = Layout::default();
    layout.plain("before", DVec3::ZERO, DVec3::new(0.0, 0.0, 20.0));
    layout.plain("between", DVec3::new(0.0, 0.0, 20.0), DVec3::new(0.0, 0.0, 30.0));
    let diagnostics = Diagnostics::default();
    assert!(Sweeps::read(&layout.entries, true, &diagnostics).is_empty());
    let text = "fence.t3d none offset 3 0 piece 0 0 0 0 0 0 0 0 0 0 0 0 20 0 0 piece 0 0 30 0 0 0 0 0 0 0 0 0 40 0 0";
    for name in ["one", "one"] {
        layout.item(Item::Other {
            kind: "sweep".into(),
            node: rsz_scenery::Node {
                name: Some(name.into()),
                ..Default::default()
            },
            place: Default::default(),
            words: text.split_whitespace().map(str::to_owned).collect(),
        });
    }
    let sweeps = Sweeps::read(&layout.entries, true, &diagnostics);
    assert_eq!((sweeps.all.len(), diagnostics.list().len()), (2, 1));
    // the gap is filled with the track
    assert_eq!(sweeps.all[0].what.definition().pieces.len(), 3);
    assert!((sweeps.all[0].what.length() - 40.0).abs() < 1e-9);
}

mod hostile {
    use proptest::prelude::*;

    use super::*;

    fn word() -> impl Strategy<Value = String> {
        prop_oneof![
            4 => any::<f32>().prop_map(|value| value.to_string()),
            4 => (-50..50).prop_map(|value: i32| value.to_string()),
            3 => prop::sample::select(vec![
                "piece", "mode", "repeat", "bend", "axis", "x", "parameters", "anchor", "near", "edge", "point", "scale", "step",
                "range", "offset", "tilt", "widen", "platform", "flip", "mirror", "1e300", "-1e300", "one.t3d", "none",
            ])
            .prop_map(str::to_owned),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn any_words_are_laid_without_harm(words in prop::collection::vec(word(), 0..60)) {
            let mut all: Vec<String> = ["one.t3d", "none"].map(str::to_owned).to_vec();
            all.extend(words);
            let definition = SweepDefinition::read(&mut Words::new(&all), DVec3::ZERO);
            let tracks = rails(&definition.pieces.clone());
            let sweep = Sweep::new(definition, &tracks, true);
            let model = copies::triangle();
            let at = Location::new("", 0);
            let find = |_: &str| Some(model.clone());
            for shape in sweep.shapes(&find, &rsz_text::NoFiles, ("", &at), &Diagnostics::default()) {
                for chunk in shape.chunks(250.0) {
                    prop_assert!(chunk.indices.iter().all(|index| (*index as usize) < chunk.vertices.len()));
                }
            }
        }
    }
}

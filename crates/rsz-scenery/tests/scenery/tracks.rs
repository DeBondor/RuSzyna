// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_track_uneven.cpp, tests/unit/test_track_buckle.cpp
//! Tracks of every kind with their options.

use rsz_core::glam::{DVec3, Vec3};
use rsz_scenery::{
    BedGrade, Buckle, Item, Side, Surroundings, Track, TrackKind, Uneven, UnevenPath, Way, WeldedRail,
};

use crate::{faulty, item, read_text, says};

const PATH: &str = "0 0 0 0 0 0 10 0 0 -10 0 0 30 0 0";
const BRANCH: &str = "0 0 0 1 0 0 10 -1 0 -10 2 0 30 2 300";

fn track_of(item: Item) -> Track {
    match item {
        Item::Track(track) => *track,
        other => panic!("{other:?}"),
    }
}

/// A track with one path.
fn track(kind: &str, options: &str) -> Track {
    track_of(item(&plain(kind, options)))
}

fn plain(kind: &str, options: &str) -> String {
    format!(
        "node -1 0 Track_1 track {kind} 30 1.435 0.25 25 20 0 flat vis Rail 4 Bed 0.2 0.5 1.1 {PATH} {options} endtrack"
    )
}

fn switch(options: &str) -> Track {
    let text = format!(
        "node -1 0 sw track switch 30 1.435 0.25 25 20 0 flat vis rail 4 bed 0.2 0.5 1.1 {PATH} {BRANCH} {options} endtrack"
    );
    track_of(item(&text))
}

#[test]
fn a_plain_track() {
    let track = track("normal", "");
    assert_eq!(track.node.name.as_deref(), Some("track_1"));
    assert_eq!(
        (track.kind, track.way, track.surroundings),
        (TrackKind::Plain, Way::Rail, Surroundings::Flat)
    );
    assert_eq!(
        (track.width, track.friction, track.joint_distance),
        (1.435, 0.25, 25.0)
    );
    assert_eq!((track.quality, track.damage, track.derails()), (20, 0, false));
    let look = track.look.as_ref().expect("it is visible");
    assert_eq!(
        (look.texture.as_deref(), look.side_texture.as_deref()),
        (Some("rail"), Some("bed"))
    );
    assert_eq!(
        (look.texture_length, look.height, look.width, look.slope),
        (4.0, 0.2, 0.5, 1.1)
    );
    let [path] = &track.paths[..] else { panic!() };
    assert!(path.pieces.is_empty());
    assert_eq!(
        (path.whole.start, path.whole.end),
        (DVec3::ZERO, DVec3::new(0.0, 0.0, 30.0))
    );
    assert_eq!(
        (path.whole.control1, path.whole.control2),
        (DVec3::new(0.0, 0.0, 10.0), DVec3::new(0.0, 0.0, -10.0))
    );
    assert_eq!((path.whole.roll, path.whole.radius), ([0.0; 2], 0.0));
    let nothing = Track {
        node: track.node.clone(),
        look: track.look.clone(),
        paths: track.paths.clone(),
        ..Track::default()
    };
    let given = Track {
        width: 1.435,
        friction: 0.25,
        joint_distance: 25.0,
        quality: 20,
        surroundings: Surroundings::Flat,
        ..nothing
    };
    assert_eq!(track, given);
}

#[test]
fn every_kind_of_a_track() {
    for (word, kind, way) in [
        ("normal", TrackKind::Plain, Way::Rail),
        ("table", TrackKind::Table, Way::Rail),
        ("turn", TrackKind::Table, Way::Rail),
        ("road", TrackKind::Plain, Way::Road),
        ("river", TrackKind::Plain, Way::Water),
    ] {
        let track = track(word, "");
        assert_eq!(
            (track.kind, track.way, track.paths.len()),
            (kind, way, 1),
            "{word}"
        );
        // the banks of a river go down
        let height = if way == Way::Water { -0.2 } else { 0.2 };
        assert_eq!(track.look.expect("it is visible").height, height);
    }
    let switch = switch("");
    assert_eq!(
        (switch.kind, switch.paths.len(), switch.joint_distance),
        (TrackKind::Switch, 2, 25.0)
    );
    assert_eq!(
        (switch.paths[1].whole.radius, switch.paths[1].whole.roll),
        (300.0, [1.0, 2.0])
    );
    let cross = format!("node -1 0 c track cross 30 6 0.7 0 0 0 flat unvis {PATH} {BRANCH} endtrack");
    let cross = track_of(item(&cross));
    assert_eq!(
        (cross.kind, cross.way, cross.paths.len(), cross.look),
        (TrackKind::Cross, Way::Road, 2, None)
    );

    let (item, _) = faulty(&format!(
        "node -1 0 c track tributary 30 6 0.7 0 0 0 flat unvis {PATH} {BRANCH} endtrack"
    ));
    assert_eq!((track_of(item).way), Way::Water);
    // one of an unknown kind is left out, and what comes after it is read
    let (scenery, faults) = read_text(&format!("{} {}", plain("monorail", ""), plain("normal", "")));
    assert_eq!(scenery.entries.len(), 2);
    assert!(
        says(&faults, "unknown kind of a track \"monorail\""),
        "{faults:?}"
    );
}

#[test]
fn surroundings() {
    for (word, expected) in [
        ("flat", Surroundings::Flat),
        ("mountains", Surroundings::Mountains),
        ("mountain", Surroundings::Mountains),
        ("canyon", Surroundings::Canyon),
        ("tunnel", Surroundings::Tunnel),
        ("bridge", Surroundings::Bridge),
        ("bank", Surroundings::Bank),
    ] {
        let text = format!("node -1 0 c track normal 30 6 0.7 0 0 0 {word} unvis {PATH} endtrack");
        assert_eq!(track_of(item(&text)).surroundings, expected);
    }
}

#[test]
fn tracks_are_only_moved() {
    let text = format!(
        "origin 100 5 10 scale 2 2 2 rotate 0 90 0 {} endscale endorigin",
        plain("normal", "")
    );
    let track = track_of(item(&text));
    let whole = track.paths[0].whole;
    assert_eq!(
        (whole.start, whole.end),
        (DVec3::new(100.0, 5.0, 10.0), DVec3::new(100.0, 5.0, 40.0))
    );
    assert_eq!(whole.control1, DVec3::new(0.0, 0.0, 10.0));
}

#[test]
fn events_and_sections() {
    let track = track(
        "normal",
        "event0 A event1 b1 event1 b2 event2 c eventall0 d eventall1 e eventall2 f isolated Sec1 isolated sec2",
    );
    let names = |names: &[rsz_scenery::Name]| names.iter().map(|name| name.to_string()).collect::<Vec<_>>();
    assert_eq!(
        track.events.driven.each_ref().map(|list| names(list)),
        [vec!["a"], vec!["b1", "b2"], vec!["c"]]
    );
    assert_eq!(
        track.events.any.each_ref().map(|list| names(list)),
        [vec!["d"], vec!["e"], vec!["f"]]
    );
    assert_eq!(names(&track.sections), ["sec1", "sec2"]);
    let named = plain("normal", "").replace("Track_1", "Track_1_@Sec9");
    let named = track_of(item(&named));
    assert_eq!(
        (named.node.name.as_deref(), names(&named.sections)),
        (Some("track_1_"), vec!["sec9".to_owned()])
    );
    // the last letter of the name stays
    let named = plain("normal", "").replace("Track_1", "Track1@Sec9");
    assert_eq!(track_of(item(&named)).node.name.as_deref(), Some("track1"));
    let nameless = track_of(item(&plain("normal", "").replace("Track_1", "@Sec9")));
    assert_eq!(
        (nameless.node.name, names(&nameless.sections)),
        (None, vec!["sec9".to_owned()])
    );
}

#[test]
fn the_simple_options() {
    let track = track(
        "normal",
        "velocity 60 overhead 40 angle1 1 angle2 2 fouling1 3 fouling2 4 vradius 5 railprofile S49 friction Cell \
         bufferstop1 friction;5;20 bufferstop2 none blend 1 5 blendrails 2 6 blendballast 3 -7 timbermodel Dir\\Timber none \
         sleepermodel 0.6 Dir\\Sleeper Skin 0.1 0.2 0.3 0.05",
    );
    assert_eq!((track.velocity, track.overhead), (Some(60.0), Some(40.0)));
    assert_eq!(
        (track.rail_profile.as_deref(), track.friction_cell.as_deref()),
        (Some("s49"), Some("cell"))
    );
    assert_eq!(
        track.buffer_stops,
        [Some("friction;5;20".into()), Some("none".into())]
    );
    assert_eq!(track.blend_rails, [Some(5.0), Some(6.0), None]);
    assert_eq!(track.blend_trackbed, [Some(5.0), None, Some(0.0)]);
    assert_eq!(track.timbers, Some(("Dir/Timber".into(), None)));
    let sleepers = track.sleepers.expect("it has sleepers");
    assert_eq!((sleepers.spacing, sleepers.trackbed_height), (0.6, 0.05));
    assert_eq!(
        (&*sleepers.model, sleepers.skin.as_deref()),
        ("Dir/Sleeper", Some("Skin"))
    );
    assert_eq!(sleepers.offset, Vec3::new(0.1, 0.2, 0.3));
    for (options, fault) in [
        ("blend 4 5", "a track has no end 4"),
        ("sleepermodel 0 a none 0 0 0 0", "sleepers can't be 0 m apart"),
        ("velocitystraight 50", "only for a switch"),
        ("gibberish", "unknown property of a track \"gibberish\""),
        ("pieces1 1000000", "can't have 1000000 parts"),
        (&format!("pieces2 1 {PATH}"), "the track has no path 2"),
    ] {
        let (_, faults) = faulty(&plain("normal", options));
        assert!(says(&faults, fault), "{options}: {faults:?}");
    }
}

#[test]
fn the_options_of_a_switch() {
    let track = switch("velocity -40 velocitystraight 100 trackbed Bed2 frogs movablenose blades 12.5 0.15");
    assert_eq!(track.velocity, Some(-40.0));
    assert_eq!(track.switch.straight_velocity, Some(100.0));
    assert_eq!(track.switch.trackbed.as_deref(), Some("bed2"));
    assert!(track.switch.frogs && track.switch.movable_nose);
    assert_eq!(track.switch.blades, Some([12.5, 0.15]));
    // the same words change nothing of a plain track
    let track = self::track("normal", "trackbed Bed2 frogs movablenose blades 12.5 0.15");
    assert_eq!(track.switch, rsz_scenery::SwitchOptions::default());
}

#[test]
fn a_path_in_pieces() {
    let track = switch(&format!("pieces1 2 {PATH} {BRANCH} pieces2 1 {BRANCH}"));
    assert_eq!((track.paths[0].pieces.len(), track.paths[1].pieces.len()), (2, 1));
    assert_eq!(track.paths[0].pieces[1], track.paths[1].whole);
}

#[test]
fn a_track_without_its_end() {
    let (item, faults) = faulty(&format!(
        "node -1 0 t track normal 30 1.435 0.25 25 20 0 flat unvis {PATH} velocity 40"
    ));
    assert_eq!(track_of(item).velocity, Some(40.0));
    assert!(says(&faults, "before the \"endtrack\""), "{faults:?}");
}

#[test]
fn unevenness_in_one_word() {
    let plain = |text| Uneven::from_attribute(text, false);
    let one = plain("18");
    assert_eq!((one.value, one.up), (18.0, None));
    let gaps = plain("18.5;;;25;6");
    assert_eq!(
        (gaps.value, gaps.up, gaps.side, gaps.cross, gaps.dip),
        (18.5, None, None, Some(25.0), Some(6.0))
    );
    let bounds = plain("500;-3;x");
    assert_eq!((bounds.value, bounds.up, bounds.side), (100.0, Some(0.0), None));

    let made = Uneven::from_attribute("18;;22;19", true);
    assert_eq!(
        made.path(false, 0),
        UnevenPath {
            up: 22.0,
            side: 19.0,
            cross: 0.0
        }
    );
    assert_eq!(made.path(false, 1).up, 22.0);
    let points = Uneven::from_attribute("14;35;16;17", true);
    assert_eq!(
        (points.path(false, 1).up, points.path(false, 1).side),
        (35.0, 35.0)
    );
    assert_eq!(
        (points.path(false, 0).up, points.path(false, 0).side),
        (16.0, 17.0)
    );
    // the value stands in for what is left out
    assert_eq!(
        plain("18;;30").path(true, 0),
        UnevenPath {
            up: 18.0,
            side: 30.0,
            cross: 18.0
        }
    );

    assert_eq!(track("normal", "uneven 18;;30").uneven, Some(plain("18;;30")));
    assert_eq!(
        switch("uneven 14;35").uneven,
        Some(Uneven::from_attribute("14;35", true))
    );
    assert_eq!(track("road", "uneven 18").uneven, None);
}

#[test]
fn buckles_in_one_word() {
    let buckle = Buckle::from_attribute("400;18;60").expect("it is bent");
    assert_eq!(
        (buckle.amplitude, buckle.length, buckle.centre, buckle.side),
        (400.0, Some(18.0), Some(60.0), None)
    );
    let left = Buckle::from_attribute("250;;;-1").expect("it is bent");
    assert_eq!(
        (left.amplitude, left.length, left.centre, left.side),
        (250.0, None, None, Some(Side::Left))
    );
    let wild = Buckle::from_attribute("5000;100;-5;3").expect("it is bent");
    assert_eq!(
        (wild.amplitude, wild.length, wild.centre, wild.side),
        (1000.0, Some(60.0), None, Some(Side::Right))
    );
    assert_eq!(
        Buckle::from_attribute("300;1").and_then(|buckle| buckle.length),
        Some(4.0)
    );
    assert_eq!(Buckle::from_attribute("0;18;60"), None);
    assert_eq!(Buckle::from_attribute("x"), None);
    assert_eq!(track("normal", "buckle 400;18;60").buckle, Some(buckle));
}

#[test]
fn welded_rail_in_one_word() {
    let rail = |neutral, grade, worked| WeldedRail {
        neutral,
        grade,
        worked,
    };
    assert_eq!(
        WeldedRail::from_attribute("20;2;1"),
        rail(20.0, BedGrade::Weak, true)
    );
    assert_eq!(
        WeldedRail::from_attribute("22"),
        rail(22.0, BedGrade::Average, false)
    );
    assert_eq!(
        WeldedRail::from_attribute("99;7"),
        rail(60.0, BedGrade::Weak, false)
    );
    assert_eq!(WeldedRail::from_attribute("26;1;0"), WeldedRail::default());
    assert_eq!(
        track("normal", "cwr 20;2;1").welded,
        Some(rail(20.0, BedGrade::Weak, true))
    );
}

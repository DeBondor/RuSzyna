// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_etcs_announcements.cpp, tests/unit/test_etcs_balise_write_characterisation.cpp, tests/unit/test_etcs_compliance.cpp
//! The data of the balise groups, read and written.

use proptest::prelude::*;

use super::*;

fn group(data: &[(&str, &str)]) -> TrackPoint {
    TrackPoint {
        system: AtpSystem::Etcs,
        data: data
            .iter()
            .map(|(key, value)| ((*key).into(), (*value).into()))
            .collect(),
        ..TrackPoint::default()
    }
}

fn read(point: &TrackPoint) -> BaliseContent {
    BaliseContent::read(point, [])
}

/// The content written into a new point, and read from there.
fn again(content: &BaliseContent) -> BaliseContent {
    let mut point = group(&[]);
    content.write(&mut point, "");
    read(&point)
}

fn value<'a>(point: &'a TrackPoint, key: &str) -> &'a str {
    point
        .data
        .iter()
        .find(|(known, _)| known == key)
        .map_or("", |(_, value)| value)
}

fn condition(kind: TrackConditionKind, start: f64, length: f64, value: i32) -> TrackCondition {
    TrackCondition {
        kind,
        start,
        length,
        value,
    }
}

fn full() -> BaliseContent {
    BaliseContent {
        authority: true,
        release_speed: 30.0,
        overlap: 120.0,
        level_order: Some(LevelOrder {
            level: EtcsLevel::Level2,
            distance: 450.0,
            rbc: 7,
            acknowledge: Some(150.0),
            alternatives: vec![EtcsLevel::Level1],
        }),
        conditions: vec![
            condition(TrackConditionKind::LowerPantograph, 100.0, 200.0, 0),
            condition(TrackConditionKind::CurrentLimit, 300.0, 0.0, 250),
        ],
        restrictions: [(500.0, 600.0, 40.0, 0), (700.0, 100.0, 60.0, 12)]
            .map(|(start, length, speed, id)| SpeedRestriction {
                start,
                length,
                speed,
                id,
            })
            .to_vec(),
        mode_areas: vec![ModeArea {
            mode: AreaMode::OnSight,
            start: 10.0,
            length: 300.0,
            speed: 40.0,
        }],
        revoked_restrictions: vec![9, 11],
        level_crossings: [
            (4, 20.0, true, 0.0, None),
            (5, 40.0, false, 20.0, None),
            (6, 60.0, false, 30.0, Some(200.0)),
        ]
        .map(|(id, start, protected, speed, stop_area)| LevelCrossing {
            id,
            start,
            length: 30.0,
            protected,
            speed,
            stop_area,
        })
        .to_vec(),
        text: TrackText {
            text: "text".into(),
            important: true,
            confirm: TextConfirm::ServiceBrake,
            length: Some(800.0),
        },
        shunting: Shunting::Signal,
        crossing_disc: true,
        crossing_place: Some([1900.0, 60.0]),
    }
}

/// The contents of the original's test: nothing, all of it, and parts.
fn contents() -> Vec<BaliseContent> {
    let mut level1 = full();
    level1.authority = false;
    level1.level_order = Some(LevelOrder {
        distance: 450.0,
        rbc: 7,
        ..LevelOrder::default()
    });
    level1.level_crossings.clear();
    level1.text = TrackText::default();
    level1.shunting = Shunting::Stop;
    level1.crossing_place = None;
    let alternative = BaliseContent {
        level_order: Some(LevelOrder {
            alternatives: vec![EtcsLevel::Level2],
            ..LevelOrder::default()
        }),
        crossing_disc: true,
        ..BaliseContent::default()
    };
    let texts = BaliseContent {
        text: TrackText {
            text: "plain".into(),
            ..TrackText::default()
        },
        conditions: vec![
            condition(TrackConditionKind::TractionSystem, 0.0, 0.0, 2),
            condition(TrackConditionKind::NonStoppingArea, 5.0, 50.0, 0),
        ],
        ..BaliseContent::default()
    };
    vec![BaliseContent::default(), full(), level1, alternative, texts]
}

fn written(content: &BaliseContent, variant: &str, signal: &str) -> String {
    let mut point = group(&[
        ("level", "1"),
        ("other", "kept"),
        ("level@v1", "2"),
        ("text@v2", "kept too"),
    ]);
    point.signal = (!signal.is_empty()).then(|| signal.to_owned());
    point.kind = "old".into();
    content.write(&mut point, variant);
    let entries: String = point
        .data
        .iter()
        .map(|(key, value)| format!("|{key}={value}"))
        .collect();
    point.kind + &entries
}

#[test]
fn a_full_content_is_written_as_a_group_and_as_a_variant() {
    let always = "signal|other=kept|level@v1=2|text@v2=kept too|release=30|overlap=120|level=2,1|distance=450|rbc=7|ack=150|\
        condition=lower_pantograph:100:200|condition=current_limit:300:0:250|tsr=40:500:600|tsr=60:700:100:12|tsrrevoke=9|\
        tsrrevoke=11|lxprotected=4|lx=5:40:30:20|lx=6:60:30:30:200|mode=os:10:300:40|text=text|textclass=1|textconfirm=2|\
        textlength=800|shunting=signal|crossing=disc:1900:60";
    assert_eq!(written(&full(), "", ""), always);
    assert_eq!(written(&full(), "", "S1"), always);
    assert_eq!(
        written(&full(), "v1", ""),
        "old|level=1|other=kept|text@v2=kept too|level@v1=2,1|distance@v1=450|rbc@v1=7|ack@v1=150|\
         condition@v1=lower_pantograph:100:200|condition@v1=current_limit:300:0:250|tsr@v1=40:500:600|tsr@v1=60:700:100:12|\
         tsrrevoke@v1=9|tsrrevoke@v1=11|lxprotected@v1=4|lx@v1=5:40:30:20|lx@v1=6:60:30:30:200|mode@v1=os:10:300:40|\
         text@v1=text|textclass@v1=1|textconfirm@v1=2|textlength@v1=800|shunting@v1=signal|crossing@v1=disc:1900:60"
    );
}

/// The hash is the one the original has for what it writes.
#[test]
fn contents_variants_and_signals_are_written_as_the_original_writes_them() {
    let mut text = String::new();
    for content in contents() {
        for variant in ["", "v1", "v2"] {
            for signal in ["", "S1"] {
                text += &written(&content, variant, signal);
            }
        }
    }
    assert_eq!(crate::buckle::name_hash(&text), 0x6d63_72c2_e2c0_9ba5);
}

#[test]
fn a_content_is_read_as_it_was_written() {
    for content in contents() {
        let read = again(&content);
        // a crossing which is protected has no place
        let mut expected = content.clone();
        for crossing in expected
            .level_crossings
            .iter_mut()
            .filter(|crossing| crossing.protected)
        {
            (crossing.start, crossing.length) = (0.0, 0.0);
        }
        // the release speed and the overlap only with the authority they are of
        if !content.authority {
            let default = BaliseContent::default();
            (expected.release_speed, expected.overlap) = (default.release_speed, default.overlap);
        }
        // the centre is written for level 2 only
        if let Some(order) = expected
            .level_order
            .as_mut()
            .filter(|order| !order.orders(EtcsLevel::Level2))
        {
            order.rbc = 1;
        }
        assert_eq!(read, expected);
    }
}

#[test]
fn the_kind_and_the_signal_tell_whether_there_is_an_authority() {
    let mut point = group(&[("nid_c", "51"), ("level", "1")]);
    full().write(&mut point, "");
    assert_eq!(point.kind, "signal");
    // the data of other keys stay, those of the ETCS are written anew
    assert_eq!([value(&point, "nid_c"), value(&point, "level")], ["51", "2,1"]);

    let mut bound = TrackPoint {
        signal: Some("a_12".into()),
        ..group(&[])
    };
    BaliseContent::default().write(&mut bound, "");
    assert_eq!(bound.kind, "info");
    assert!(!read(&bound).authority);
    bound.data.clear();
    assert!(read(&bound).authority);
    // as older sceneries have it
    let older = TrackPoint {
        kind: "level".into(),
        ..group(&[("level", "shp"), ("distance", "300")])
    };
    let content = read(&older);
    assert!(!content.authority);
    assert_eq!(
        content.level_order,
        Some(LevelOrder {
            level: EtcsLevel::Ntc,
            ..LevelOrder::default()
        })
    );
    assert_eq!(
        condition_named("lower_pantograph"),
        Some(TrackConditionKind::LowerPantograph)
    );
    assert_eq!(condition_named("teleport"), None);
}

#[test]
fn the_variants_of_a_switched_group() {
    let mut point = group(&[
        ("tsr", "80:100:200"),
        ("text", "always"),
        ("tsr@works", "40:500:300"),
        ("text@works", "Roboty"),
        ("level@works", "2"),
        ("distance@works", "300"),
        ("release@works", "30"),
        ("condition@neutral", "main_switch_off:600:60"),
    ]);
    assert_eq!(variants(&point), ["works", "neutral"]);
    for variant in ["", "closed"] {
        let always = BaliseContent::read(&point, [variant]);
        assert_eq!((always.restrictions.len(), &*always.text.text), (1, "always"));
        assert!(always.level_order.is_none() && always.conditions.is_empty());
    }
    // it adds its restriction, gives its text and its level; the authority stays as it is
    let works = BaliseContent::read(&point, ["works"]);
    assert_eq!((works.restrictions.len(), works.restrictions[1].speed), (2, 40.0));
    assert_eq!(works.text.text, "Roboty");
    assert_eq!(
        works.level_order.map(|order| order.level),
        Some(EtcsLevel::Level2)
    );
    assert_eq!(works.release_speed, values::RELEASE_SPEED);
    assert_eq!(BaliseContent::read(&point, ["neutral"]).conditions.len(), 1);

    let mut edited = BaliseContent::read_variant(&point, "works");
    assert_eq!(edited.restrictions.len(), 1);
    edited.restrictions.clear();
    edited.text.text = "Roboty torowe".into();
    edited.write(&mut point, "works");
    let works = BaliseContent::read(&point, ["works"]);
    assert_eq!(
        (works.restrictions.len(), &*works.text.text),
        (1, "Roboty torowe")
    );
    assert_eq!(read(&point).text.text, "always");
    remove_variant(&mut point, "works");
    assert_eq!(variants(&point), ["neutral"]);
    read(&point).write(&mut point, "");
    assert_eq!(variants(&point), ["neutral"]);
}

#[test]
fn the_variants_of_the_route() {
    assert_eq!(route_variant("T_2"), "route:t_2");
    assert_eq!(
        (route_variant_track("route:t_2"), route_variant_track("works")),
        (Some("t_2"), None)
    );
    let point = group(&[
        ("condition", "sound_horn:100:20"),
        ("condition@route:t_1", "platform:300:250:1"),
        ("condition@route:t_2", "platform:300:200:2"),
        ("condition@route:t_2", "platform:600:100:3"),
        ("text@works", "Roboty"),
    ]);
    let second = BaliseContent::read(&point, ["works", "route:t_2"]);
    assert_eq!(second.conditions.len(), 3);
    assert_eq!(
        (second.conditions[1].value, second.conditions[2].start),
        (2, 600.0)
    );
    assert_eq!(second.text.text, "Roboty");
    let first = BaliseContent::read(&point, ["route:t_1"]);
    assert_eq!((first.conditions.len(), first.conditions[1].length), (2, 250.0));
    assert_eq!(variants(&point), ["route:t_1", "route:t_2", "works"]);
}

#[test]
fn as_many_balises_as_the_content_asks_for() {
    let count = |data: &[(&str, &str)]| group_size(&group(data)).count;
    assert_eq!(count(&[("text", "Roboty")]), 1);
    assert_eq!(count(&[("tsr", "40:500:300")]), 2);
    assert!(group_size(&group(&[("tsr", "40:500:300")])).critical);
    let level = [("level", "1"), ("distance", "300"), ("ack", "150")];
    assert_eq!(count(&level), 2);
    assert_eq!(read(&group(&level)).level_order.unwrap().acknowledge, Some(150.0));
    let signal = TrackPoint {
        kind: "signal".into(),
        ..group(&[])
    };
    let size = group_size(&signal);
    assert_eq!((size.count, size.switchable), (2, true));
    // more than the telegrams of two balises hold
    assert_eq!(count(&[("text", &"x".repeat(250))]), 3);
}

#[test]
fn the_levels_of_an_order_in_their_priority() {
    let mut point = group(&[("level", "2,1,teleport,shp,1"), ("distance", "400"), ("rbc", "7")]);
    let content = read(&point);
    let order = content.level_order.clone().unwrap();
    assert_eq!(order.level, EtcsLevel::Level2);
    assert_eq!(order.alternatives, [EtcsLevel::Level1, EtcsLevel::Ntc]);
    assert!(order.orders(EtcsLevel::Ntc) && !order.orders(EtcsLevel::Level0));
    content.write(&mut point, "");
    assert_eq!([value(&point, "level"), value(&point, "rbc")], ["2,1,shp", "7"]);
    // a level 2 of lower priority calls its centre too
    let lower = BaliseContent {
        level_order: Some(LevelOrder {
            rbc: 4,
            alternatives: vec![EtcsLevel::Level2],
            ..LevelOrder::default()
        }),
        ..BaliseContent::default()
    };
    lower.write(&mut point, "");
    assert_eq!([value(&point, "level"), value(&point, "rbc")], ["1,2", "4"]);
}

#[test]
fn the_values_of_single_keys() {
    let content = read(&group(&[
        ("mode", "ls:100:5000"),
        ("tsr", "40:500:300:12"),
        ("tsrrevoke", "9"),
        ("text", "Roboty"),
        ("textclass", "1"),
        ("textconfirm", "2"),
        ("textlength", "800"),
    ]));
    assert_eq!(content.mode_areas[0].mode, AreaMode::LimitedSupervision);
    assert_eq!(content.mode_areas[0].speed, values::LIMITED_SUPERVISION_SPEED);
    assert_eq!(
        (content.restrictions[0].id, &content.revoked_restrictions[..]),
        (12, &[9][..])
    );
    assert_eq!(
        (content.text.confirm, content.text.length),
        (TextConfirm::ServiceBrake, Some(800.0))
    );
    assert_eq!(again(&content).mode_areas, content.mode_areas);
    // on sight without its speed
    assert_eq!(read(&group(&[("mode", "os:0:300")])).mode_areas[0].speed, 40.0);

    let crossings = read(&group(&[("lx", "4:700:15:20:80"), ("lxprotected", "5")])).level_crossings;
    assert_eq!(
        (crossings[0].id, crossings[0].speed, crossings[0].stop_area),
        (4, 20.0, Some(80.0))
    );
    assert!(crossings[1].protected && crossings[1].id == 5);

    let disc = |value| {
        let content = read(&group(&[("crossing", value)]));
        (content.crossing_disc, content.crossing_place)
    };
    assert_eq!(disc("disc"), (true, None));
    assert_eq!(disc("disc:1900:60"), (true, Some([1900.0, 60.0])));
    assert_eq!(disc("disc:1900"), (true, Some([1900.0, 10.0])));
    assert!(!disc("signal").0);
    assert_eq!(read(&group(&[("shunting", "stop")])).shunting, Shunting::Stop);
}

proptest! {
    #[test]
    fn garbage_is_read_and_written(data in prop::collection::vec(
        (prop::sample::select(KEYS.to_vec()), "[a-z0-9:,.@ -]{0,24}", "(@[a-z:]{0,6})?"), 0..12,
    )) {
        let point = TrackPoint {
            data: data.into_iter().map(|(key, value, variant)| (format!("{key}{variant}"), value)).collect(),
            ..group(&[])
        };
        let names: Vec<String> = variants(&point).into_iter().map(str::to_owned).collect();
        let content = BaliseContent::read(&point, names.iter().map(String::as_str));
        let mut written = point.clone();
        content.write(&mut written, "");
        prop_assert!((1..=8).contains(&group_size(&written).count));
    }
}

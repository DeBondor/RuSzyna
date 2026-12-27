// SPDX-License-Identifier: MPL-2.0

use rsz_discord::Config;

use super::*;

const NOW: u64 = 1_800_000_000;

fn config() -> Config {
    Config::read(
        r#"
        application = "123456789012345678"
        logo = "ruszyna"
        cover = "cover"
        [[buttons]]
        pl = "Strona"
        en = "Page"
        page = "https://example.org/"
        [vehicles]
        TEK4 = { picture = "tek4", page = "https://example.org/tek4" }
    "#,
    )
    .expect("no fault")
}

fn train() -> Train {
    Train {
        vehicle: "TEK4-007".into(),
        name: Some("Os 101".into()),
        way: Some("Testowo – Próbowice".into()),
        speed: 87.4,
        limit: Some(100.0),
        stop: Some(Stop {
            name: "Próbowice".into(),
            time: "10:10".into(),
            is_there: false,
            late: 3,
        }),
        mass: 96.2,
        journey: Some((-300.0, 900.0)),
    }
}

fn moment(doing: Doing) -> Moment {
    Moment {
        language: Language::Polish,
        scenery: "Pierwsza jazda".into(),
        doing,
        paused: false,
        company: None,
    }
}

fn seen(moment: &Moment) -> Activity {
    words::activity(moment, &config(), Some(NOW - 60), NOW)
}

fn lines(activity: &Activity) -> [String; 2] {
    [&activity.details, &activity.state].map(|line| line.clone().unwrap_or_default().text)
}

fn hosts() -> Company {
    Company {
        session: 7,
        players: 2,
        most: Some(8),
        way_in: Some("ABCD-EFGH-JKMN".into()),
        role: Role::Driver,
    }
}

#[test]
fn who_drives_is_seen_with_the_train_and_its_way() {
    let activity = seen(&moment(Doing::Drives(train())));
    assert_eq!(
        lines(&activity),
        ["Os 101 Testowo – Próbowice", "87 km/h · Próbowice 10:10, +3 min"]
    );
    let (large, small) = (activity.large.expect("one"), activity.small.expect("one"));
    assert_eq!(
        (&*large.name, &*large.text),
        ("tek4", "TEK4-007 · 96 t · Pierwsza jazda")
    );
    assert_eq!(large.link.as_deref(), Some("https://example.org/tek4"));
    assert_eq!(
        (&*small.name, &*small.text),
        ("ruszyna", "87 km/h · dozwolone 100 km/h")
    );
    assert_eq!((activity.began, activity.ends), (Some(NOW - 60), None));
    assert_eq!(activity.kind, rsz_discord::Kind::Playing);
    assert_eq!(activity.buttons[0].label, "Strona");
}

/// What our sign in the corner of a vehicle says.
fn rail(activity: &Activity) -> &str {
    let small = activity.small.as_ref().expect("a small picture");
    assert_eq!(small.name, "ruszyna");
    &small.text
}

#[test]
fn a_train_which_stands_says_where() {
    let mut there = train();
    there.speed = 0.2;
    there.stop = Some(Stop {
        name: "Testowo".into(),
        time: "10:05".into(),
        is_there: true,
        late: 0,
    });
    let activity = seen(&moment(Doing::Drives(there.clone())));
    assert_eq!(lines(&activity)[1], "Testowo, odjazd 10:05");
    assert_eq!(rail(&activity), "Na stacji");
    there.stop.as_mut().expect("one").is_there = false;
    let mut english = moment(Doing::Drives(there));
    english.language = Language::English;
    let activity = seen(&english);
    assert_eq!(lines(&activity)[1], "Standing · Testowo 10:05");
    assert_eq!(rail(&activity), "Standing");
    assert_eq!(activity.buttons[0].label, "Page");
}

#[test]
fn an_engine_without_a_timetable_is_named() {
    let bare = Train {
        vehicle: "SM42-100".into(),
        speed: -12.6,
        ..Train::default()
    };
    let activity = seen(&moment(Doing::Drives(bare)));
    assert_eq!(lines(&activity), ["SM42-100", "13 km/h"]);
    let large = activity.large.expect("one");
    // there is no picture of it, and its name isn't said twice
    assert_eq!((&*large.name, &*large.text), ("ruszyna", "Pierwsza jazda"));
    // the rail is the large one, so the small one says what it does
    let small = activity.small.expect("one");
    assert_eq!((&*small.name, &*small.text), ("drive", "13 km/h"));
}

#[test]
fn who_rides_along_has_a_bar_of_the_journey() {
    let activity = seen(&moment(Doing::Rides(train())));
    assert_eq!(activity.kind, rsz_discord::Kind::Watching);
    assert_eq!(
        (activity.began, activity.ends),
        (Some(NOW - 300), Some(NOW + 900))
    );
    assert_eq!(rail(&activity), "Jedzie jako pasażer");
    // one which is over, or hasn't begun, has none
    for journey in [
        Some((-900.0, -10.0)),
        Some((60.0, 900.0)),
        Some((-1.0, 90_000.0)),
        None,
    ] {
        let of = Train { journey, ..train() };
        let activity = seen(&moment(Doing::Rides(of)));
        assert_eq!(
            (activity.began, activity.ends),
            (Some(NOW - 60), None),
            "{journey:?}"
        );
    }
}

#[test]
fn friends_can_come_to_who_leads_a_session() {
    let mut one = moment(Doing::Drives(train()));
    one.company = Some(hosts());
    let activity = seen(&one);
    let party = activity.party.expect("one");
    assert_eq!((party.size, party.most), (2, 8));
    assert_eq!(activity.join.as_deref(), Some("ABCD-EFGH-JKMN"));
    // a guest has the same party, tells no way in, and says how many they are
    one.company = Some(Company {
        most: None,
        way_in: None,
        players: 3,
        role: Role::Shunter,
        ..hosts()
    });
    one.doing = Doing::Walks;
    let activity = seen(&one);
    assert_eq!(activity.party.clone().expect("one").id, party.id);
    assert_eq!(activity.join, None);
    assert_eq!(lines(&activity), ["Pierwsza jazda", "Manewrowy · razem: 3"]);
    assert_eq!(activity.small.expect("one").name, "shunter");
}

#[test]
fn a_pause_and_the_loading_are_told() {
    let mut one = moment(Doing::Drives(train()));
    one.paused = true;
    let activity = seen(&one);
    assert_eq!(lines(&activity)[1], "Pauza");
    assert_eq!(rail(&activity), "Pauza");
    let activity = seen(&moment(Doing::Loads));
    assert_eq!(lines(&activity), ["Pierwsza jazda", "Wczytuje scenerię"]);
}

/// Discord takes 128 letters in a line, and the names in sceneries know no measure.
#[test]
fn long_names_do_no_harm() {
    let long = "Bardzo długa nazwa stacji ".repeat(20);
    let mut one = train();
    (one.name, one.way, one.vehicle) = (Some(long.clone()), Some(long.clone()), long);
    let json = seen(&moment(Doing::Drives(one))).json(false);
    for text in [&json["details"], &json["assets"]["large_text"]] {
        assert!(text.as_str().expect("a text").chars().count() <= 128);
    }
}

#[test]
fn the_speed_alone_is_no_news() {
    let first = moment(Doing::Drives(train()));
    let mut second = first.clone();
    let Doing::Drives(train) = &mut second.doing else {
        unreachable!("it drives")
    };
    (train.speed, train.journey) = (91.0, Some((-301.0, 899.0)));
    assert_eq!(first.without_numbers(), second.without_numbers());
    let mut stands = second.clone();
    let Doing::Drives(train) = &mut stands.doing else {
        unreachable!("it drives")
    };
    train.speed = 0.0;
    assert_ne!(first.without_numbers(), stands.without_numbers());
}

#[test]
fn a_time_which_trembles_stays() {
    let before = Activity {
        ends: Some(1000),
        ..Activity::default()
    };
    let steady = |ends: u64| {
        let mut now = Activity {
            ends: Some(ends),
            ..Activity::default()
        };
        keep_steady(&mut now, &before);
        now.ends
    };
    assert_eq!(steady(1004), Some(1000));
    assert_eq!(steady(1100), Some(1100));
}

#[test]
fn without_a_number_of_an_application_nothing_is_told() {
    let mut status = Status::new(Presence::new(config()).expect("a number"));
    // nobody listens, and nothing is wanted of it
    status.allow(false, true);
    assert!(!status.is_on());
    status.tell(moment(Doing::Loads), Instant::now(), NOW);
    assert!(status.follow().is_empty());
}

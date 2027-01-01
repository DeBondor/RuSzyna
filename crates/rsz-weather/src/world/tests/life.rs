// SPDX-License-Identifier: MPL-2.0
//! A world as a whole: that machines agree, that a state can be sent, what the commands do.

use proptest::prelude::*;
use rsz_scenery::Atmosphere;

use super::*;
use crate::conditions::GroundWind;

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

fn winter(seed: u64) -> Setup {
    Setup {
        seed,
        date: Date {
            year: 2023,
            month: 1,
            day: 14,
        },
        seconds: 5.0 * 3600.0,
        choice: Choice::Climate,
        place: Some(Place {
            latitude: 49.3,
            longitude: 19.95,
        }),
        ..Setup::default()
    }
}

/// What a session may see in an hour, with the minute it comes in.
fn session() -> [(u32, Command); 7] {
    let preset = |kind, seconds| Command::Preset { kind, seconds };
    [
        (2, preset(Some(Kind::Blizzard), 300.0)),
        (
            15,
            Command::Text {
                text: "24012G20MPS 3000 -SN OVC010 M02/M03".to_owned(),
                seconds: 120.0,
            },
        ),
        (
            20,
            Command::Snow {
                depth: 0.3,
                drift: 0.5,
                fresh: 0.7,
                tracks: 1.0,
            },
        ),
        (25, Command::Overcast(1.4)),
        (30, Command::FogRange(700.0)),
        (40, preset(None, 60.0)),
        (50, Command::SnowSpeed(60.0)),
    ]
}

/// An hour of the session with the time given in portions of `portion` hundredths of a second.
fn hour(world: &mut World, portion: u32) {
    let mut commands = session().into_iter().peekable();
    for minute in 0..60 {
        while let Some((_, command)) = commands.next_if(|(at, _)| *at == minute) {
            world.apply(&command).unwrap();
        }
        for _ in 0..6000 / portion {
            world.advance(f64::from(portion) / 100.0);
        }
    }
}

#[test]
fn machines_with_the_same_seed_and_commands_have_the_same_weather() {
    let made = |seed, portion| {
        let mut world = world(&winter(seed));
        hour(&mut world, portion);
        world
    };
    // a server which counts in the steps of the physics, a client which draws 50 frames a second, one which hung for a while
    let (mut one, mut two, mut three) = (made(5, 1), made(5, 2), made(5, 6000));
    for world in [&mut one, &mut two, &mut three] {
        // the sums of the portions differ in the last bits, the steps done don't
        assert!(world.state.pending.abs() < 1e-6, "{}", world.state.pending);
        world.state.pending = 0.0;
    }
    assert_eq!(one.state.ticks, 36_000);
    assert_eq!(one.snapshot(), two.snapshot());
    assert_eq!(one.snapshot(), three.snapshot());
    assert_eq!(one.light(), three.light());
    assert_ne!(one.snapshot(), made(6, 6000).snapshot());
}

#[test]
fn a_state_sent_goes_on_as_the_one_it_was_taken_of() {
    let mut server = world(&winter(11));
    hour(&mut server, 10);
    // the largest state there is: a change between two weathers with all the layers of clouds
    let layers = "clouds cumulus 3 1000 2000 1 clouds stratus 5 300 600 1 clouds altocumulus 4 4000 4500 1 \
                  clouds cirrus 2 8000 9000 1 temperaturerange -9 -2 dewpoint -10";
    for (falling, seconds) in [("precipitation snow 0.4", 0.0), ("precipitation snow 0.9", 900.0)] {
        server
            .apply(&Command::Text {
                text: format!("noclouds {layers} {falling}"),
                seconds,
            })
            .unwrap();
        assert_eq!(server.target().clouds.len(), Conditions::MOST_LAYERS);
        server.advance(100.03);
    }

    let sent = postcard::to_allocvec(&server.snapshot()).unwrap();
    println!("a state has {} bytes", sent.len());
    assert!(sent.len() < 900, "{}", sent.len());
    // a client with another scenery, seed and time until now
    let mut client = world(&Setup {
        seed: 1,
        ..Setup::default()
    });
    client.restore(postcard::from_bytes(&sent).unwrap()).unwrap();
    assert_eq!(client.snapshot(), server.snapshot());
    assert_eq!((client.light(), client.dome()), (server.light(), server.dome()));
    for world in [&mut server, &mut client] {
        hour(world, 10);
    }
    assert_eq!(client.snapshot(), server.snapshot());
}

#[test]
fn the_pressure_goes_with_the_weather_and_into_its_state() {
    let mut world = world(&winter(3));
    assert_eq!(world.pressure(), None);
    let report = |world: &mut World, text: &str, seconds: f32| {
        let text = text.to_owned();
        world.apply(&Command::Text { text, seconds }).unwrap();
    };
    report(&mut world, "METAR EPKK 191200Z 27010KT 9999 M02/M04 Q0980", 0.0);
    assert_eq!(world.pressure(), Some(980.0));
    report(&mut world, "27010KT 9999 Q1000", 100.0);
    world.advance(50.0);
    let half = world.pressure().unwrap();
    assert!((half - 990.0).abs() < 0.1, "{half}");
    // who joins in the middle of the change goes on with it
    let sent = postcard::to_allocvec(&world.snapshot()).unwrap();
    let mut joined = World::new(&Setup::default(), Stations::builtin()).0;
    joined.restore(postcard::from_bytes(&sent).unwrap()).unwrap();
    for world in [&mut world, &mut joined] {
        world.advance(60.0);
        assert_eq!(world.pressure(), Some(1000.0));
    }
    assert_eq!(joined.snapshot(), world.snapshot());
    // a weather of the climate has none
    let preset = Command::Preset {
        kind: None,
        seconds: 0.0,
    };
    world.apply(&preset).unwrap();
    assert_eq!(world.pressure(), None);
}

#[test]
fn a_state_with_nonsense_is_refused() {
    let mut world = world(&winter(3));
    let good = world.snapshot();
    let bad = |spoil: fn(&mut State)| {
        let mut state = good.0.clone();
        spoil(&mut state);
        Snapshot(state)
    };
    let all = [
        bad(|s| s.temperature = f32::NAN),
        bad(|s| s.pending = 1e9),
        bad(|s| s.overcast = 3.0),
        bad(|s| s.snow.depth = -1.0),
        bad(|s| s.rails.state.water = f32::INFINITY),
        bad(|s| s.current.clouds = vec![CloudLayer::typical(Genus::Cirrus, 0.5, 8000.0); 100]),
        bad(|s| {
            s.change = Some(snapshot::Change {
                from: Conditions::default(),
                seconds: 0.0,
                done: 0.0,
            })
        }),
        bad(|s| s.observer.latitude = 1e9),
    ];
    for snapshot in all {
        assert_eq!(world.restore(snapshot), Err(UnsoundSnapshot));
        assert_eq!(world.snapshot(), good);
    }
    assert_eq!(world.restore(good.clone()), Ok(()));
}

#[test]
fn the_steps_of_the_ground_add_up() {
    // ten hours of snow: with the steps of a simulation and with steps of a minute
    let setup = Setup {
        section: words("precipitation snow 0.6 clouds nimbostratus 8 temperature -6"),
        ..winter(2)
    };
    let setup = Setup {
        choice: Choice::Scenery,
        ..setup
    };
    let (mut fine, mut coarse) = (world(&setup), world(&setup));
    fine.advance(36_000.0);
    for _ in 0..600 {
        coarse.step(60.0);
    }
    let (fine, coarse) = (fine.snow().depth, coarse.snow().depth);
    assert!(
        fine > 0.05 && (fine / coarse - 1.0).abs() < 0.05,
        "{fine} {coarse}"
    );
}

#[test]
fn a_time_which_is_none_does_nothing() {
    let mut world = world(&winter(1));
    let before = world.snapshot();
    for seconds in [0.0, -1.0, f64::NAN, f64::NEG_INFINITY] {
        world.advance(seconds);
    }
    world.step(f64::NAN);
    world.step(-5.0);
    assert_eq!(world.snapshot(), before);
}

#[test]
fn the_height_of_the_ground_is_an_entry_with_its_own_word() {
    let ground = |text: &str| {
        let setup = Setup {
            section: words(text),
            ground: 17.0,
            ..Setup::default()
        };
        World::new(&setup, Stations::builtin()).0.view().ground
    };
    assert_eq!(ground("elevation 123.5"), 123.5);
    // not a value of the entry before it, nor of the one after
    assert_eq!(ground("visibility 5000 elevation 40 transition 10"), 40.0);
    assert_eq!(ground("visibility 5000"), 17.0);
    assert_eq!(ground("elevation high"), 17.0);
    assert_eq!(ground("elevation"), 17.0);
}

#[test]
fn a_section_which_isnt_understood_says_which_word() {
    let setup = Setup {
        section: words("visibility 5000 sunshine clouds fluffy"),
        ..Setup::default()
    };
    let (world, faults) = World::new(&setup, Stations::builtin());
    assert_eq!(world.conditions().visibility, 5000.0);
    let told: Vec<String> = faults.iter().map(ToString::to_string).collect();
    assert_eq!(
        told,
        [
            "word 3: expected an entry of the weather, found \"sunshine\"",
            "word 5: expected a genus of clouds, found \"fluffy\"",
        ]
    );
}

#[test]
fn the_player_wins_over_the_scenery() {
    let section = words("visibility 5000 temperature 3");
    let scenery = Setup {
        section,
        ..Setup::default()
    };
    let manual = Setup {
        choice: Choice::Manual(words("temperature -8")),
        ..scenery.clone()
    };
    let manual = world(&manual);
    assert_eq!(
        (manual.temperature(), manual.conditions().visibility),
        (-8.0, 5000.0)
    );

    // a climate only where the place is known, a preset everywhere
    let climate = Setup {
        choice: Choice::Climate,
        ..scenery.clone()
    };
    assert_eq!(world(&climate).temperature(), 3.0);
    let placed = Setup {
        place: Some(Place {
            latitude: 52.2,
            longitude: 21.0,
        }),
        ..climate
    };
    assert!(world(&placed).conditions().temperature_max.is_some());
    let gale = world(&Setup {
        choice: Choice::Preset(Some(Kind::Gale)),
        ..scenery.clone()
    });
    assert!(
        gale.conditions().wind.speed > 10.0,
        "{:?}",
        gale.conditions().wind
    );
    // the live weather begins with the one of the scenery
    assert_eq!(
        world(&Setup {
            choice: Choice::Live,
            ..scenery
        })
        .temperature(),
        3.0
    );
}

#[test]
fn an_old_scenery_draws_its_fog_and_its_clouds() {
    let drawn = |seed, overcast| {
        let atmosphere = Some(Atmosphere {
            fog: [500.0, 2000.0],
            overcast,
        });
        let world = world(&Setup {
            seed,
            atmosphere,
            ..Setup::default()
        });
        (world.fog_range(), world.overcast())
    };
    let (mut fogs, mut clouds) = (Vec::new(), Vec::new());
    for seed in 0..50 {
        let (fog, overcast) = drawn(seed, Some(-1.5));
        assert!(
            (500.0..=2000.0).contains(&fog) && (0.0..=1.5).contains(&overcast),
            "{fog} {overcast}"
        );
        assert_eq!(drawn(seed, Some(-1.5)), (fog, overcast));
        fogs.push(fog);
        clouds.push(overcast);
    }
    let spread = |values: &[f32]| {
        values.iter().copied().fold(0.0, f32::max) - values.iter().copied().fold(9e9, f32::min)
    };
    assert!(spread(&fogs) > 1000.0 && spread(&clouds) > 1.0);
    assert_eq!(drawn(1, Some(0.4)).1, 0.4);
    // numbers from a file nobody checked
    let atmosphere = Some(Atmosphere {
        fog: [f64::NAN, -1e300],
        overcast: Some(f32::INFINITY),
    });
    let odd = world(&Setup {
        atmosphere,
        ..Setup::default()
    });
    assert!(odd.state.fog_range >= 10.0 && odd.overcast() <= 2.0);
}

#[test]
fn a_change_goes_smoothly_from_one_weather_to_the_other() {
    let mut world = world(&Setup {
        section: words("visibility 10000 cloudwind 270 4"),
        full: true,
        ..Setup::default()
    });
    let text = "visibility 2000 cloudwind 270 12 precipitation rain 0.8 clouds nimbostratus 8 temperature 9 dewpoint 8";
    assert_eq!(
        world.apply(&Command::Text {
            text: text.to_owned(),
            seconds: 600.0
        }),
        Ok(vec![])
    );
    let (mut before, mut left) = (world.conditions().visibility, world.change_left());
    assert_eq!((before, left), (10000.0, 600.0));
    for _ in 0..60 {
        world.advance(10.0);
        let visibility = world.conditions().visibility;
        assert!(
            visibility < before && before - visibility < 2000.0,
            "{before} {visibility}"
        );
        assert!(world.change_left() < left);
        (before, left) = (visibility, world.change_left());
    }
    assert_eq!(
        (world.change_left(), world.conditions()),
        (0.0, &world.target().clone())
    );
    assert_eq!(
        (world.falling(), world.sky_name()),
        (Falling::Rain, SkyName::Rain)
    );
}

#[test]
fn the_words_of_an_event_change_the_weather_like_the_old_cells_did() {
    let mut world = world(&Setup::default());
    world.apply(&Command::Overcast(0.0)).unwrap();
    assert_eq!(
        (world.sky_name(), world.conditions().clouds.len()),
        (SkyName::Clear, 2)
    );
    for (overcast, sky) in [
        (0.3, SkyName::Scattered),
        (0.8, SkyName::Broken),
        (1.0, SkyName::Overcast),
    ] {
        world.apply(&Command::Overcast(overcast)).unwrap();
        assert_eq!((world.sky_name(), world.falling()), (sky, Falling::Nothing));
    }
    world.apply(&Command::Overcast(1.5)).unwrap();
    assert_eq!((world.falling(), world.falling_intensity()), (Falling::Rain, 0.5));
    world.apply(&Command::Temperature(-5.0)).unwrap();
    assert_eq!(
        (world.falling(), world.sky_name().name()),
        (Falling::Snow, "snow")
    );
    let clear = world.conditions().visibility;
    world.apply(&Command::FogRange(300.0)).unwrap();
    assert!(world.conditions().visibility < clear);
    assert_eq!(world.fog_range(), 300.0);
    // more than there is
    world.apply(&Command::Overcast(7.0)).unwrap();
    assert_eq!(world.overcast(), 2.0);
}

#[test]
fn without_a_dew_point_the_air_alone_tells_snow_from_rain() {
    let falling = |temperature| {
        let mut world = world(&Setup {
            temperature,
            ..Setup::default()
        });
        world.apply(&Command::Overcast(1.5)).unwrap();
        world.falling()
    };
    assert!(falling(0.5).is_snow());
    assert!(!falling(1.5).is_snow());
}

#[test]
fn a_command_which_makes_no_sense_changes_nothing() {
    let mut world = world(&winter(4));
    let before = world.snapshot();
    let text = |text: String| Command::Text { text, seconds: 0.0 };
    let no_day = Date {
        year: 2023,
        month: 2,
        day: 30,
    };
    let bad = [
        (Command::Overcast(f32::NAN), CommandError::NoNumber),
        (Command::FogRange(f32::INFINITY), CommandError::NoNumber),
        (Command::Temperature(f32::NAN), CommandError::NoNumber),
        (
            Command::Snow {
                depth: 0.1,
                drift: 0.0,
                fresh: f32::NAN,
                tracks: 0.0,
            },
            CommandError::NoNumber,
        ),
        (Command::SnowSpeed(f32::NAN), CommandError::NoNumber),
        (
            Command::Railhead {
                part: RailPart::Ice,
                share: f32::INFINITY,
            },
            CommandError::NoNumber,
        ),
        (
            Command::Physics {
                leaves: f32::NAN,
                wire_ice: [true; 4],
            },
            CommandError::NoNumber,
        ),
        (
            Command::Clock {
                date: no_day,
                seconds: 0.0,
            },
            CommandError::NoSuchDay(no_day),
        ),
        (
            Command::Clock {
                date: Date { day: 1, ..no_day },
                seconds: f64::NAN,
            },
            CommandError::NoNumber,
        ),
        (text("a fine day".to_owned()), CommandError::NotUnderstood),
        (text("9".repeat(9000)), CommandError::TooLong(9000)),
    ];
    for (command, error) in bad {
        assert_eq!(world.apply(&command), Err(error), "{command:?}");
        assert_eq!(world.snapshot(), before);
    }
}

#[test]
fn the_snow_of_a_weather_is_laid_once() {
    let mut world = world(&Setup {
        section: words("snowcover 0.25 0.4 0.6 temperature -9"),
        ..Setup::default()
    });
    assert_eq!((world.snow().depth, world.snow().drift), (0.25, 0.4));
    let conditions = Conditions {
        temperature: Some(-9.0),
        ..Conditions::default()
    };
    world
        .apply(&Command::Weather {
            conditions,
            seconds: 0.0,
            keep_place: true,
        })
        .unwrap();
    assert_eq!(world.snow().depth, 0.25);
    world
        .apply(&Command::Snow {
            depth: 0.0,
            drift: 0.0,
            fresh: 0.0,
            tracks: 1.0,
        })
        .unwrap();
    assert_eq!(world.snow().depth, 0.0);
}

#[test]
fn a_clock_set_changes_the_light_and_the_season() {
    let mut world = world(&Setup::default());
    let told = world.told();
    assert_eq!(
        (told.hour, told.minute, told.season, told.year_day, told.day),
        (10, 30, Season::Summer, 172, true)
    );
    let day = world.light().level;
    world
        .apply(&Command::Clock {
            date: Date {
                year: 2023,
                month: 1,
                day: 21,
            },
            seconds: 23.0 * 3600.0,
        })
        .unwrap();
    let told = world.told();
    assert_eq!(
        (told.hour, told.season, told.year_day, told.day),
        (23, Season::Winter, 21, false)
    );
    assert!(world.light().level < 0.2 * day);
}

#[test]
fn what_is_told_reads_back_as_the_weather() {
    let mut world = world(&Setup {
        full: true,
        ..Setup::default()
    });
    world
        .apply(&Command::Text {
            text: "24012G20MPS 3000 -SN OVC010 M02/M03".to_owned(),
            seconds: 0.0,
        })
        .unwrap();
    let mut read = Conditions::default();
    assert!(
        metar::read(&world.told().report, true, &mut read),
        "{}",
        world.told().report
    );
    // the original writes whole knots
    let wind = read.wind;
    assert!(
        (wind.speed - 12.0).abs() < 0.3 && (wind.gust - 20.0).abs() < 0.3,
        "{wind:?}"
    );
    assert_eq!(wind.direction, 240.0);
    assert_eq!(
        (read.temperature, read.dew_point, read.visibility),
        (Some(-2.0), Some(-3.0), 3000.0)
    );
}

#[test]
fn a_vehicle_feels_the_weather_and_a_tunnel_keeps_it_out() {
    let mut world = world(&Setup {
        full: true,
        ..Setup::default()
    });
    world
        .apply(&Command::Text {
            text: "27010MPS 3000 +RA OVC010 08/07".to_owned(),
            seconds: 0.0,
        })
        .unwrap();
    world.advance(600.0);
    let around = world.around();
    assert!(
        around.rain > 0.5 && around.snow == 0.0 && around.air_density > 1.0,
        "{around:?}"
    );
    // from the west: against a train to the west, whose front looks along x
    let (along, across) = around.along_and_across(rsz_core::glam::DVec2::X);
    assert!(along < -5.0 && across < 2.0, "{along} {across}");
    assert_eq!(around.along_and_across(rsz_core::glam::DVec2::ZERO), (0.0, 0.0));
    let tunnel = around.in_tunnel();
    assert_eq!((tunnel.rain, tunnel.snow, tunnel.wind), (0.0, 0.0, Vec2::ZERO));
    assert_eq!(tunnel.on_snow(0.05).snow, 1.0);
    let settings = Settings {
        enabled: true,
        ..Settings::default()
    };
    assert!(world.railhead().water > 0.5);
    let wet = world.friction(&settings);
    assert!((0.5..0.95).contains(&wet), "{wet}");
    assert_eq!(
        world.friction(&Settings {
            enabled: false,
            ..settings
        }),
        0.85
    );
}

#[test]
fn the_view_moves_between_the_steps() {
    let mut world = world(&Setup {
        full: true,
        section: words("wind 270 10 0 cloudwind 270 20"),
        ..Setup::default()
    });
    world.advance(10.0);
    let before = (world.view().cloud_offset, world.view().time);
    world.advance(0.05);
    let after = (world.view().cloud_offset, world.view().time);
    // from the west to the east, which is less x
    let moved = before.0.x - after.0.x;
    assert!((moved - 1.0).abs() < 1e-3, "{moved}");
    assert!((after.1 - before.1 - 0.05).abs() < 1e-9);
}

fn any_number() -> impl Strategy<Value = f32> {
    prop_oneof![any::<f32>(), -100.0_f32..30_000.0, 0.0_f32..2.0]
}

fn any_text() -> impl Strategy<Value = String> {
    let word = prop_oneof![
        "[ -~]{0,8}",
        any_number().prop_map(|n| n.to_string()),
        prop::sample::select(vec![
            "metar",
            "visibility",
            "groundfog",
            "clouds",
            "cumulus",
            "precipitation",
            "snow",
            "wind",
            "cloudwind",
            "temperature",
            "temperaturerange",
            "dewpoint",
            "climate",
            "snowcover",
            "transition",
            "location",
            "seed",
        ])
        .prop_map(str::to_owned),
        prop::sample::select(vec![
            "27010G20MPS",
            "0400",
            "+TSRAGR",
            "OVC002CB",
            "M12/M15",
            "CAVOK",
            "FZFG"
        ])
        .prop_map(str::to_owned),
    ];
    proptest::collection::vec(word, 0..12).prop_map(|words| words.join(" "))
}

fn any_conditions() -> impl Strategy<Value = Conditions> {
    let layer = (
        (0..11_usize),
        [any_number(), any_number(), any_number(), any_number()],
    );
    let clouds = proptest::collection::vec(layer, 0..7);
    let numbers = proptest::collection::vec(any_number(), 19);
    (clouds, numbers, any::<bool>()).prop_map(|(clouds, numbers, described)| {
        let mut numbers = numbers.into_iter();
        let mut next = || numbers.next().unwrap();
        let layer = |(genus, [coverage, base, top, density]): (usize, [f32; 4])| CloudLayer {
            genus: Genus::ALL[genus],
            coverage,
            base,
            top,
            density,
        };
        let mut conditions = Conditions {
            clouds: clouds.into_iter().map(layer).collect(),
            visibility: next(),
            haze_height: next(),
            groundfog_thickness: next(),
            groundfog_visibility: next(),
            fog_noise: next(),
            precipitation_intensity: next(),
            cloud_wind_direction: next(),
            cloud_wind_speed: next(),
            temperature: Some(next()),
            temperature_min: Some(next()),
            temperature_max: Some(next()),
            dew_point: Some(next()),
            place: Some(Place {
                latitude: next(),
                longitude: next(),
            }),
            wind: GroundWind {
                described,
                direction: next(),
                speed: next(),
                gust: next(),
            },
            ..Conditions::default()
        };
        conditions.snow.depth = Some(next());
        conditions.snow.drift = next();
        conditions
    })
}

const RAIL_PARTS: [RailPart; 4] = [RailPart::Water, RailPart::Dirt, RailPart::Ice, RailPart::Leaves];

fn any_command() -> impl Strategy<Value = Command> {
    let kind = proptest::option::of(prop::sample::select(Kind::ALL.to_vec()));
    prop_oneof![
        (any_conditions(), any_number(), any::<bool>()).prop_map(|(conditions, seconds, keep_place)| {
            Command::Weather {
                conditions,
                seconds,
                keep_place,
            }
        }),
        (any_text(), any_number()).prop_map(|(text, seconds)| Command::Text { text, seconds }),
        (kind, any_number()).prop_map(|(kind, seconds)| Command::Preset { kind, seconds }),
        any_number().prop_map(Command::Overcast),
        any_number().prop_map(Command::FogRange),
        any_number().prop_map(Command::Temperature),
        [any_number(), any_number(), any_number(), any_number()].prop_map(|[depth, drift, fresh, tracks]| {
            Command::Snow {
                depth,
                drift,
                fresh,
                tracks,
            }
        }),
        any_number().prop_map(Command::SnowSpeed),
        (prop::sample::select(RAIL_PARTS.to_vec()), any_number())
            .prop_map(|(part, share)| Command::Railhead { part, share }),
        (any::<i32>(), any::<u8>(), any::<u8>(), any::<f64>()).prop_map(|(year, month, day, seconds)| {
            Command::Clock {
                date: Date { year, month, day },
                seconds,
            }
        }),
        (1583..=9999_i32, 1..=12_u8, 1..=28_u8, any::<f64>()).prop_map(|(year, month, day, seconds)| {
            Command::Clock {
                date: Date { year, month, day },
                seconds,
            }
        }),
        any::<bool>().prop_map(Command::Full),
        (any_number(), any::<[bool; 4]>())
            .prop_map(|(leaves, wire_ice)| Command::Physics { leaves, wire_ice }),
    ]
}

proptest! {
    #[test]
    fn whatever_is_commanded_leaves_a_weather(
        seed in any::<u64>(),
        section in any_text(),
        commands in proptest::collection::vec((any_command(), 0.0_f64..90.0), 1..12),
    ) {
        let setup = Setup { section: words(&section), ..winter(seed) };
        let mut world = world(&setup);
        prop_assert!(world.state.is_sound(), "{:?}", world.state);
        for (command, seconds) in commands {
            let _ = world.apply(&command);
            world.advance(seconds);
            world.step(seconds * 100.0);
            prop_assert!(world.state.is_sound(), "{command:?} {:?}", world.state);
            let view = world.view();
            prop_assert!(view.light.level.is_finite() && view.sun.direction.is_finite(), "{command:?}");
            prop_assert!(view.wind.is_finite() && view.gusts.is_finite() && view.dome.mean.is_finite());
            let settings = Settings { enabled: true, ..Settings::default() };
            prop_assert!((0.5..=1.0).contains(&world.friction(&settings)));
            let around = world.around();
            prop_assert!((0.0..=1.0).contains(&around.rain) && (0.0..=1.0).contains(&around.snow));
            let _ = world.told();
        }
    }

    #[test]
    fn any_bytes_are_no_trouble(bytes in proptest::collection::vec(any::<u8>(), 0..900)) {
        if let Ok(snapshot) = postcard::from_bytes::<Snapshot>(&bytes) {
            let mut world = world(&Setup::default());
            if world.restore(snapshot).is_ok() {
                world.advance(20.0);
                prop_assert!(world.state.is_sound());
            }
        }
    }
}

/// The sliders of the debug window (`widgets/weatherphysics.cpp`, `render_rails`): each sets its own part, and the weather goes on from there.
#[test]
fn each_thing_on_the_rails_is_set_by_itself() {
    let mut world = World::new(&Setup::default(), Stations::builtin()).0;
    let of = |world: &World| {
        let rail = world.railhead();
        [rail.water, rail.dirt, rail.ice, rail.leaves]
    };
    for (place, part) in RAIL_PARTS.into_iter().enumerate() {
        let mut wanted = of(&world);
        for (share, held) in [(0.625, 0.625), (-3.0, 0.0), (7.0, 1.0)] {
            world.apply(&Command::Railhead { part, share }).unwrap();
            wanted[place] = held;
            assert_eq!(of(&world), wanted, "{part:?} {share}");
        }
    }
    // a warm dry day takes the ice off again
    world
        .apply(&Command::Text {
            text: "27010KT CAVOK 25/05".to_owned(),
            seconds: 0.0,
        })
        .unwrap();
    world.advance(3600.0);
    assert!(of(&world)[2] < 0.9, "{:?}", of(&world));
}

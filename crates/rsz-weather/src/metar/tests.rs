// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_weather_characterisation.cpp, tests/unit/test_weather_to_metar_characterisation.cpp

use proptest::prelude::*;

use super::*;
use crate::conditions::{GroundWind, LyingSnow};
use crate::golden::{Mersenne, START, describe, fnv};

/// The groups of a report: the ones read, the ones passed over and the ones nobody can take.
pub(crate) const GROUPS: &str = "METAR SPECI AUTO COR NIL TEMPO BECMG RMK NOSIG TREND EPWA EPKK EP1A 191200Z 19120Z 191200X \
    27010KT 27010G25KT VRB03KT 18005MPS 18005G10MPS 09010KMH 36020G30KMH 123KT ABC10KT 27010GXXKT 27010G VRB 00000KT KT \
    27010MPS25 240V300 24A300 R27/0800 R/ R Q1013 A2992 Q10 A29921 CAVOK 9999 0800 0010 5000 0 00 12345 1500NW 1500SW \
    1500XY 1500 15000NE P6SM 10SM 1/2SM M1/4SM 1/0SM ABCSM SM 99999999999SM 1 2 3 12 123 1/4SM 3/4SM SKC CLR NSC NCD \
    FEW020 SCT040 BKN015 OVC008 FEW030CB SCT045TCU BKN100 OVC250 FEW060 BKN004 SCT0XX OVCXXX FEW OVC12 BKN070TCU \
    FEW080CB SCT015 BKN025 VV002 VV/// VV010 VV12 VV 15/10 M05/M07 M05/ 05/M02 20/ 123/10 // /10 00/00 M00/M01 9/7 \
    M10/M12 15/XX M/05 -RA +RA RA -DZ DZ +SN SN -SN SHRA TSRA +TSRA FZRA FZDZ VCSH VCTS BR HZ FG MIFG BCFG PRFG FU DU SA \
    VA -SG GR GS UP RASN SNRA XX RAXX R2 - + DRSN BLSN -SHSN FGBR";

pub(crate) fn groups() -> Vec<&'static str> {
    GROUPS.split_ascii_whitespace().collect()
}

/// The weather a text is read over: the default one, or now and then one of a described day.
pub(crate) fn start(drawn: &mut Mersenne) -> Conditions {
    let mut start = Conditions::default();
    if drawn.pick(3) == 0 {
        let layer = CloudLayer {
            genus: Genus::Stratus,
            coverage: 0.5,
            base: 400.0,
            top: 800.0,
            density: 1.0,
        };
        start.clouds.push(layer);
        (start.temperature, start.temperature_min) = (Some(12.0), Some(8.0));
        (start.temperature_max, start.dew_point) = (Some(16.0), Some(4.0));
        start.wind.direction = 123.0;
        start.visibility = 7000.0;
        start.seed = 5;
    }
    start
}

#[test]
fn six_thousand_reports_are_read_as_the_original_does() {
    let groups = groups();
    let mut drawn = Mersenne::new(20_261_219);
    let (mut hash, mut taken) = (START, 0);
    for round in 0..6000 {
        let mut report = String::new();
        for _ in 0..1 + drawn.pick(9) {
            if !report.is_empty() {
                report += if drawn.pick(12) == 0 { "_" } else { " " };
            }
            report += drawn.one(&groups);
        }
        let mut now = start(&mut drawn);
        let understood = read(&report, round % 2 == 1, &mut now);
        taken += i32::from(understood);
        hash = fnv(if understood { "taken " } else { "refused " }, hash);
        hash = fnv(&describe(&now), hash);
    }
    assert!((2001..5800).contains(&taken), "{taken}");
    assert_eq!(hash, 11_298_367_638_105_335_101);
}

/// Of MaSzyna #1367.
#[test]
fn hail_doesnt_make_a_storm_a_snowfall() {
    for (report, expected) in [
        ("24015KT 3000 +TSRAGR BKN030CB 24/18", Precipitation::Rain),
        ("24015KT 3000 TSGRRA BKN030CB 24/18", Precipitation::Rain),
        ("24015KT 3000 SHGS RA BKN030CB 12/08", Precipitation::Rain),
        // alone: by the temperature
        ("24015KT 3000 TSGR BKN030CB 24/18", Precipitation::Automatic),
        ("24015KT 3000 PL BKN030 M02/M03", Precipitation::Automatic),
        ("24015KT 3000 SNPL BKN030 M02/M03", Precipitation::Snow),
        ("24015KT 3000 GSSN BKN030 M02/M03", Precipitation::Snow),
    ] {
        let mut now = Conditions::default();
        assert!(read(report, true, &mut now), "{report}");
        assert!(now.precipitation_intensity > 0.0, "{report}");
        assert_eq!(now.precipitation, expected, "{report}");
    }
}

#[test]
fn falling_things_are_marked_by_their_strength() {
    let of = |intensity, temperature| {
        let weather = Conditions {
            precipitation: Precipitation::Automatic,
            precipitation_intensity: intensity,
            ..Conditions::default()
        };
        write(&weather, temperature)
    };
    assert_eq!(of(0.2, 5.0), "27010KT 9999 -RA NSC");
    assert_eq!(of(0.6, -5.0), "27010KT 9999 SN NSC");
    assert_eq!(of(0.9, 5.0), "27010KT 9999 +RA NSC");
}

fn mad() -> impl Strategy<Value = f32> {
    prop_oneof![
        any::<f32>(),
        Just(f32::NAN),
        Just(f32::MAX),
        Just(f32::MIN),
        -100.0..100.0_f32
    ]
}

proptest! {
    #[test]
    fn garbage_is_read_without_a_panic(text in "\\PC{0,80}", full: bool) {
        let mut weather = Conditions::default();
        let understood = read(&text, full, &mut weather);
        prop_assert!(understood || weather == Conditions::default());
        prop_assert!(weather.is_sound());
    }

    #[test]
    fn groups_in_any_order_leave_a_sound_weather(chosen in prop::collection::vec(0..200_usize, 0..20), full: bool) {
        let groups = groups();
        let report: Vec<&str> = chosen.iter().map(|i| groups[i % groups.len()]).collect();
        let mut weather = Conditions::default();
        read(&report.join(" "), full, &mut weather);
        prop_assert!(weather.is_sound());
    }

    #[test]
    fn any_numbers_can_be_written(numbers in prop::collection::vec(mad(), 12), air in mad()) {
        let weather = Conditions {
            clouds: vec![CloudLayer {
                genus: Genus::Stratus, coverage: numbers[0], base: numbers[1], top: numbers[2], density: 1.0,
            }],
            visibility: numbers[3],
            groundfog_thickness: numbers[4],
            groundfog_visibility: numbers[5],
            precipitation_intensity: numbers[6],
            wind: GroundWind { described: true, direction: numbers[7], speed: numbers[8], gust: numbers[9] },
            temperature: Some(numbers[10]),
            dew_point: Some(numbers[11]),
            snow: LyingSnow { depth: None, drift: 0.0, fresh: 0.0, tracks: 0.0 },
            ..Conditions::default()
        };
        write(&weather, air);
    }
}

fn drawn_layer(drawn: &mut Mersenne) -> CloudLayer {
    CloudLayer {
        coverage: drawn.one(&[0.0, 0.02, 0.03, 0.1, 0.25, 0.26, 0.5, 0.51, 0.9, 0.94, 0.95, 1.0]),
        base: drawn.one(&[0.0, 50.0, 300.0, 600.0, 1500.0, 3000.0, 30480.0, 400_000.0]),
        genus: drawn.one(&[
            Genus::Cumulus,
            Genus::ToweringCumulus,
            Genus::Cumulonimbus,
            Genus::Stratus,
            Genus::Altocumulus,
        ]),
        top: 0.0,
        density: 1.0,
    }
}

/// Weathers round the limits the writing decides by.
fn drawn_weather(drawn: &mut Mersenne) -> Conditions {
    use Precipitation::{Automatic, None, Rain, Snow};
    let mut weather = Conditions::default();
    weather.wind.described = drawn.pick(2) == 0;
    weather.wind.direction = drawn.one(&[0.0, 4.0, 5.0, 94.0, 270.0, 355.0, 357.0, 360.0]);
    weather.cloud_wind_direction = drawn.one(&[0.0, 90.0, 183.0, 359.0]);
    weather.wind.speed = drawn.one(&[0.0, 1.0, 5.0, 10.0, 30.0, 60.0, 100.0]);
    weather.cloud_wind_speed = drawn.one(&[0.0, 3.0, 8.0, 15.0, 90.0, 300.0]);
    weather.wind.gust = drawn.one(&[0.0, 2.0, 8.0, 12.0, 20.0, 60.0, 120.0]);
    weather.visibility = drawn.one(&[
        100.0, 499.0, 800.0, 4999.0, 5000.0, 7000.0, 9999.0, 10000.0, 20000.0,
    ]);
    weather.groundfog_thickness = drawn.one(&[0.0, 0.0, 10.0, 29.0, 30.0, 100.0]);
    weather.groundfog_visibility = drawn.one(&[50.0, 300.0, 999.0, 1000.0, 9000.0, 12000.0]);
    weather.precipitation = drawn.one(&[Automatic, None, Rain, Snow]);
    weather.precipitation_intensity = drawn.one(&[0.0, 0.1, 0.39, 0.4, 0.6, 0.8, 0.81, 1.0]);
    if drawn.pick(3) != 0 {
        weather.temperature = Some(drawn.one(&[-20.0, -5.4, -0.6, -0.2, 0.0, 0.4, 3.0, 12.5, 30.0]));
    }
    if drawn.pick(3) != 0 {
        weather.dew_point = Some(drawn.one(&[-22.0, -6.0, -0.6, 0.0, 2.0, 11.0, 14.0, 35.0]));
    }
    for _ in 0..drawn.pick(5) {
        weather.clouds.push(drawn_layer(drawn));
    }
    weather
}

#[test]
fn twenty_thousand_weathers_are_written_as_the_original_does() {
    let mut drawn = Mersenne::new(20_261_220);
    let (mut hash, mut seen) = (START, [0; 6]);
    for _ in 0..20_000 {
        let weather = drawn_weather(&mut drawn);
        let air = drawn.one(&[-15.0, -2.0, 0.0, 0.5, 1.5, 4.0, 12.0, 28.0]);
        let report = write(&weather, air);
        hash = fnv(&report, hash);
        for (count, group) in seen.iter_mut().zip(["FZRA", "RASN", "MIFG", " FG", "TCU", "/M"]) {
            *count += i32::from(report.contains(group));
        }
    }
    assert!(seen.iter().all(|count| *count > 100), "{seen:?}");
    assert_eq!(hash, 16_338_724_398_367_992_840);
}

#[test]
fn a_few_weathers_are_written_as_the_original_does() {
    let mut weather = Conditions::default();
    // the wind of the clouds slowed down, 8 m/s over 1.5 is 10 knots
    assert_eq!(write(&weather, 10.0), "27010KT 9999 NSC");
    weather.wind = GroundWind {
        described: true,
        direction: 123.0,
        speed: 5.0,
        gust: 12.0,
    };
    weather.visibility = 4000.0;
    weather.clouds.push(CloudLayer {
        genus: Genus::Cumulonimbus,
        coverage: 0.6,
        base: 900.0,
        top: 5000.0,
        density: 1.0,
    });
    (weather.temperature, weather.dew_point) = (Some(-2.0), Some(-3.0));
    assert_eq!(write(&weather, 10.0), "12010G23KT 4000 BR BKN030CB M02/M03");
    weather.precipitation_intensity = 0.9;
    weather.precipitation = Precipitation::Rain;
    weather.groundfog_thickness = 10.0;
    assert_eq!(write(&weather, 10.0), "12010G23KT 0300 +RA MIFG BKN030CB M02/M03");
}

#[test]
fn the_pressure_is_read() {
    let read_over = |report: &str, before: Option<f32>| {
        let mut weather = Conditions {
            pressure: before,
            ..Conditions::default()
        };
        read(report, true, &mut weather).then_some(weather.pressure)
    };
    assert_eq!(
        read_over("EPKK 191200Z 27010KT 9999 02/01 Q0987", None),
        Some(Some(987.0))
    );
    let inches = read_over("KDEN 191200Z 27010KT 10SM 02/01 A2992", None)
        .flatten()
        .unwrap();
    assert!((inches - 1013.2).abs() < 0.05, "{inches}");
    // what a report doesn't mention stays, and so it does when the number is a mistake
    assert_eq!(read_over("27010KT 9999", Some(1001.0)), Some(Some(1001.0)));
    assert_eq!(read_over("27010KT Q0000", Some(1001.0)), Some(Some(1001.0)));
    // the forecast isn't the weather of now
    assert_eq!(read_over("27010KT Q1002 BECMG Q0990", None), Some(Some(1002.0)));
    assert_eq!(read_over("Q1002", None), None);
}

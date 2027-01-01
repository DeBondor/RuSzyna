// SPDX-License-Identifier: MPL-2.0
use super::*;
use clap::Parser;
use proptest::prelude::*;

#[test]
fn default_toml_parses_and_validates() {
    let parsed = ServerConfig::from_toml(DEFAULT_CONFIG_TOML).expect("default TOML is valid");
    assert_eq!(parsed, ServerConfig::default());
    assert!(!parsed.session.collisions);
    assert!(!parsed.logging.player_addresses);
    assert!(parsed.control.enabled);
}

#[test]
fn first_start_creates_commented_toml() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested/server.toml");
    let (cfg, created) = ServerConfig::load_or_create(&path).unwrap();
    assert!(created);
    assert_eq!(cfg, ServerConfig::default());
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("# RuSzyna Dedicated Server configuration"));
    let (again, created_again) = ServerConfig::load_or_create(&path).unwrap();
    assert!(!created_again);
    assert_eq!(again, cfg);
}

#[test]
fn a_scenery_goes_by_regions_when_it_is_asked_for() {
    assert!(
        !ServerConfig::default().wish().unwrap().regions.on,
        "off by itself"
    );
    assert!(
        !ServerConfig::from_toml("[server]\nseed = 2")
            .unwrap()
            .wish()
            .unwrap()
            .regions
            .on
    );
    let wish = ServerConfig::from_toml("[server]\nregions = true")
        .unwrap()
        .wish()
        .unwrap();
    assert!(wish.regions.on && wish.regions.release && wish.regions.after > 0.0);
}

#[test]
fn hex_key_roundtrip_and_rejects_bad_input() {
    let raw = [0xab_u8; 32];
    let encoded = encode_hex_key(&raw);
    assert_eq!(encoded.len(), 64);
    assert_eq!(parse_hex_key(&encoded), Some(raw));
    assert_eq!(parse_hex_key(&encoded.to_uppercase()), Some(raw));
    assert_eq!(parse_hex_key("deadbeef"), None);
    assert_eq!(parse_hex_key(&"g".repeat(64)), None);
}

#[test]
fn time_and_date_parsers_validate_ranges() {
    assert_eq!(parse_hm("04:30"), Some((4, 30)));
    assert_eq!(parse_hm("24:00"), None);
    assert_eq!(parse_hm("12:60"), None);
    assert_eq!(parse_hms_seconds("01:02:03.5"), Some(3723.5));
    assert_eq!(parse_date("2026-06-21"), Date::new(2026, 6, 21));
    assert_eq!(parse_date("2026-02-30"), None);
}

#[test]
fn a_server_can_keep_a_large_scenery_by_regions() {
    let on = |text: &str| {
        let config = ServerConfig::from_toml(text).expect("it can be read");
        config.wish().expect("it makes sense").regions.on
    };
    assert!(!on("") && !on(DEFAULT_CONFIG_TOML));
    assert!(on("[server]\nregions = true"));
}

#[test]
fn a_misspelt_name_is_an_error() {
    let error = ServerConfig::from_toml("[session]\nmax_player = 3\n").unwrap_err();
    assert!(error.to_string().contains("max_player"), "{error}");
    assert!(ServerConfig::from_toml("[sesion]\n").is_err());
}

#[test]
fn what_makes_no_sense_or_is_unsafe_is_refused() {
    for text in [
        "[session]\npassword = \"\"",
        "[session]\nmax_players = 1",
        "[session]\nkept_for_seconds = nan",
        "[control]\ntoken = \"short\"",
        "[control]\ntoken = \"with a space in the middle\"",
        "[autosave]\nkeep = 0",
        "[logging]\nlevel = \"iroh=trace\"",
        "[restart]\ntimes = [\"25:00\"]",
        "[roles.by_key]\nabc = \"moderator\"",
    ] {
        assert!(ServerConfig::from_toml(text).is_err(), "{text}");
    }
}

#[test]
fn the_command_line_counts_over_the_file() {
    let mut config =
        ServerConfig::from_toml("[server]\nname = \"File\"\n[session]\nmax_players = 5\npassword = \"x\"")
            .unwrap();
    let key = "ab".repeat(32);
    let by_key = format!("roles.by_key={{ \"{key}\" = \"moderator\" }}");
    let cli = Cli::parse_from([
        "rsz-server",
        "--name",
        "Line",
        "--password",
        "",
        "--set",
        "session.max_crew=3",
        "--set",
        "server.date=2026-06-21",
        "--set",
        &by_key,
    ]);
    config.apply_cli(&cli).unwrap();
    config.validate().unwrap();
    assert_eq!(config.server.name, "Line");
    assert_eq!((config.session.max_players, config.session.max_crew), (5, 3));
    assert_eq!(config.session.password, None);
    assert_eq!(config.server.date.as_deref(), Some("2026-06-21"));
    assert_eq!(config.role_map()[&[0xab; 32]], Role::Moderator);

    for wrong in [
        "max_crew=3",
        "session.max_crew",
        "nothing.at_all=1",
        "session.max_crwe=3",
        "session.max_crew=many",
    ] {
        let mut config = ServerConfig::default();
        assert!(config.set(&[wrong.to_owned()]).is_err(), "{wrong}");
        assert_eq!(config, ServerConfig::default());
    }
}

proptest! {
    #[test]
    fn garbage_toml_never_panics(input in ".*") {
        let _ = ServerConfig::from_toml(&input);
        let _ = ServerConfig::default().set(std::slice::from_ref(&input));
        let _ = parse_hm(&input);
        let _ = parse_hms_seconds(&input);
        let _ = parse_date(&input);
        let _ = parse_hex_key(&input);
        let _ = parse_weather_choice(&input);
    }
}

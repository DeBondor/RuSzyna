// SPDX-License-Identifier: MPL-2.0

use std::fs;

use rsz_input::InputConfig;
use serde_json::json;

use super::keys::{KeyChange, Place, change, keys, load, save};
use super::*;
use crate::system::Hardware;

fn folder() -> (tempfile::TempDir, UserDir) {
    let folder = tempfile::tempdir().unwrap();
    let dir = UserDir::open(&folder.path().join("own"), &[]).unwrap();
    (folder, dir)
}

/// Every field is in the list, and everything in the list is a field, with all its texts.
#[test]
fn the_list_is_whole() {
    let values = Settings::default().values();
    let mut fields = Vec::new();
    for (section, content) in values.as_object().unwrap() {
        fields.extend(
            content
                .as_object()
                .unwrap()
                .keys()
                .map(|field| format!("{section}.{field}")),
        );
    }
    let mut listed: Vec<String> = info::SETTINGS
        .iter()
        .map(|setting| setting.id.to_owned())
        .collect();
    fields.sort();
    listed.sort();
    assert_eq!(fields, listed);
    for section in sections(&Settings::default()) {
        assert!(!section.name.pl.starts_with("setting."), "{}", section.name.key);
        for setting in section.settings {
            let mut texts = vec![setting.name, setting.help];
            if let SettingKind::Choice { choices } = setting.kind {
                // each choice is one the settings take
                for choice in &choices {
                    let mut settings = Settings::default();
                    settings.set(&setting.id, &json!(choice.value)).unwrap();
                    assert_eq!(settings.get(&setting.id), Some(json!(choice.value)));
                }
                texts.extend(choices.into_iter().map(|choice| choice.name));
            }
            for text in texts {
                assert!(
                    !text.pl.starts_with("setting.") && !text.en.starts_with("setting."),
                    "no text for {}",
                    text.key
                );
            }
            assert!(is_valid(&setting.id, &setting.usual), "{}", setting.id);
        }
    }
}

/// The other way round: no text is left over for a setting which is gone.
#[test]
fn no_text_is_left_over() {
    let used: Vec<String> = sections(&Settings::default())
        .into_iter()
        .flat_map(|section| {
            let mut keys = vec![section.name.key];
            for setting in section.settings {
                keys.extend([setting.name.key, setting.help.key]);
                if let SettingKind::Choice { choices } = setting.kind {
                    keys.extend(choices.into_iter().map(|choice| choice.name.key));
                }
            }
            keys
        })
        .collect();
    for text in crate::text::all().filter(|text| text.key.starts_with("setting.")) {
        assert!(used.contains(&text.key), "{} is for nothing", text.key);
    }
}

#[test]
fn only_what_differs_is_written_and_read_again() {
    let (_folder, dir) = folder();
    assert_eq!(Settings::load(&dir).unwrap(), (Settings::default(), vec![]));
    let mut settings = Settings::default();
    assert_eq!(settings.to_toml(), "");
    settings.set("graphics.quality", &json!("low")).unwrap();
    settings.set("graphics.reflections", &json!(true)).unwrap();
    settings.set("graphics.width", &json!(1920.0)).unwrap();
    settings.set("sound.master", &json!(3)).unwrap();
    settings.set("sound.radio", &json!(0.35)).unwrap();
    assert_eq!(
        settings.to_toml(),
        "[graphics]\nquality = \"low\"\nwidth = 1920\nreflections = true\n\n[sound]\nradio = 0.35\n"
    );
    settings.save(&dir).unwrap();
    assert_eq!(Settings::load(&dir).unwrap(), (settings.clone(), vec![]));
    settings.reset(Some("graphics.reflections")).unwrap();
    assert_eq!(settings.graphics.reflections, None);
    settings.reset(None).unwrap();
    assert_eq!(settings, Settings::default());
}

/// The game takes its own by these words.
#[test]
fn the_modes_of_the_sound_are_those_of_the_mixer() {
    let own: Vec<&str> = SoundOutput::ALL.iter().map(|mode| mode.word()).collect();
    let mixer: Vec<&str> = rsz_audio::OutputMode::ALL
        .iter()
        .map(|mode| mode.name())
        .collect();
    assert_eq!(own, mixer);
    for mode in SoundOutput::ALL {
        assert_eq!(serde_json::to_value(mode).unwrap(), json!(mode.word()));
        let mut settings = Settings::default();
        settings.set("sound.output", &json!(mode.word())).unwrap();
        assert_eq!(settings.sound.output, mode);
        assert_eq!(Settings::read(&settings.to_toml()).unwrap(), (settings, vec![]));
    }
    let radius = Settings::default().sound.head_radius / 1000.0;
    assert!((radius - f64::from(rsz_audio::AudioOptions::default().head_radius)).abs() < 1e-6);
    assert_eq!(
        Settings::default().sound.voices,
        rsz_audio::AudioOptions::default().max_voices
    );
}

#[test]
fn each_kind_of_effects_has_a_level_of_its_own() {
    let mut settings = Settings::default();
    assert_eq!(settings.graphics.nature, None);
    settings.set("graphics.nature", &json!("low")).unwrap();
    settings.set("graphics.shadows", &json!("ultra")).unwrap();
    assert_eq!(settings.graphics.nature, Some(Quality::Low));
    assert_eq!(
        settings.to_toml(),
        "[graphics]\nshadows = \"ultra\"\nnature = \"low\"\n"
    );
    assert!(settings.set("graphics.nature", &json!("best")).is_err());
    settings.set("graphics.nature", &json!(null)).unwrap();
    assert_eq!(settings.graphics.nature, None);
}

#[test]
fn a_wrong_entry_spoils_nothing_else() {
    let text = "[graphics]\nquality = \"best\"\nvsync = false\nfield_of_view = 500\n[sound]\nmaster = \"loud\"\n[new]\nx = 1\n";
    let (settings, notices) = Settings::read(text).unwrap();
    assert!(!settings.graphics.vsync);
    assert_eq!(
        (settings.graphics.field_of_view, settings.sound.master),
        (75.0, 1.0)
    );
    let keys: Vec<_> = notices.iter().map(|notice| notice.message.key.as_str()).collect();
    assert_eq!(keys, ["settings.wrong", "settings.wrong"]);

    let mut settings = Settings::default();
    for (id, value) in [
        ("a.b", json!(1)),
        ("graphics", json!({})),
        ("graphics.vsync", json!(null)),
        ("sound.master", json!("x")),
    ] {
        assert!(settings.set(id, &value).is_err(), "{id}");
    }
    assert_eq!(settings, Settings::default());

    // a file which isn't TOML is put aside
    let (folder, dir) = folder();
    dir.write("settings.toml", b"[[[").unwrap();
    let (settings, notices) = Settings::load(&dir).unwrap();
    assert_eq!(
        (settings, notices[0].message.key.as_str()),
        (Settings::default(), "error.broken_file")
    );
    assert_eq!(
        fs::read(folder.path().join("own/settings.toml.damaged")).unwrap(),
        b"[[["
    );
}

#[test]
fn looking_for_a_setting() {
    let settings = Settings::default();
    let found = |text: &str| -> Vec<String> {
        search(&settings, text)
            .into_iter()
            .map(|setting| setting.id)
            .collect()
    };
    assert!(
        found("glosnosc radia").contains(&"sound.radio".to_owned()),
        "{:?}",
        found("glosnosc radia")
    );
    assert!(found("VSYNC").contains(&"graphics.vsync".to_owned()));
    assert!(found("shadow").contains(&"graphics.shadow_distance".to_owned()));
    assert!(found("").is_empty() && found("qwertyuiop").is_empty());
}

#[test]
fn named_sets_of_rules() {
    let mut settings = Settings::default();
    assert_eq!(realism(&settings), Realism::Usual);
    for set in [Realism::Easy, Realism::Full, Realism::Usual] {
        set_realism(&mut settings, set);
        assert_eq!(realism(&settings), set);
    }
    settings.set("realism.friction", &json!(0.6)).unwrap();
    assert_eq!(realism(&settings), Realism::Own);
    set_realism(&mut settings, Realism::Own);
    assert_eq!(settings.realism.friction, 0.6);
}

#[test]
fn a_quality_for_every_computer() {
    let with = |kind, memory: Option<u64>| {
        let card = crate::system::Card {
            kind,
            memory: memory.map(|gib| gib << 30),
            ..Default::default()
        };
        suggested_quality(&Hardware {
            cards: vec![card],
            ..Default::default()
        })
        .0
    };
    use crate::system::CardKind::{Discrete, Integrated, Software, Unknown};
    assert_eq!(with(Discrete, Some(12)), Quality::Ultra);
    assert_eq!(with(Discrete, Some(8)), Quality::High);
    assert_eq!(with(Discrete, Some(4)), Quality::Medium);
    assert_eq!(with(Unknown, Some(1)), Quality::Low);
    assert_eq!(
        (with(Integrated, Some(16)), with(Software, None)),
        (Quality::Low, Quality::Low)
    );
    assert_eq!(suggested_quality(&Hardware::default()).0, Quality::Medium);
}

#[test]
fn the_ini_of_the_original() {
    let folder = tempfile::tempdir().unwrap();
    let ini = "width 800\nfullscreen no\t// a comment\nVSYNC no\nfieldofview 90\nmultisampling 2\nfriction 0.8 ;\n\
        sound.volume 1.5\nsound.volume.radio 0.6\nsound.outputmode 5.1\nlivetraction yes\nloadtraction no\ncouplerphysics all\nlang cz\n\
        mousescale 3 -0.5\nvsync yes\nfriction\n// lang pl\n";
    fs::write(folder.path().join("eu07.ini"), ini).unwrap();
    fs::write(
        folder.path().join("eu07_input-keyboard.ini"),
        "batterytoggle ctrl b // the battery\n",
    )
    .unwrap();
    let (mut settings, mut input) = (Settings::default(), InputConfig::default());
    let imported = import(folder.path(), &mut settings, &mut input).unwrap();
    let graphics = &settings.graphics;
    assert_eq!(
        (graphics.window, graphics.width, graphics.vsync),
        (WindowMode::Windowed, 800, true)
    );
    assert_eq!(
        (graphics.field_of_view, graphics.anti_aliasing),
        (75.0, Some(AntiAliasing::Samples4))
    );
    assert_eq!((settings.sound.master, settings.sound.radio), (1.0, 0.6));
    assert_eq!(settings.sound.output, SoundOutput::Surround51);
    // the last line counts even when nothing stands in it
    assert_eq!(settings.realism.friction, 1.0);
    assert!(!settings.realism.wire_power && settings.realism.couplers_break && settings.realism.crash_damage);
    assert_eq!((input.mouse.sensitivity, input.mouse.invert_y), (2.0, true));
    assert_eq!(imported.files, ["eu07.ini", "eu07_input-keyboard.ini"]);
    assert_eq!(
        imported.notices.len(),
        2,
        "a language which isn't there, and friction without a number: {:?}",
        imported.notices
    );
    assert!(
        imported.settings.contains(&"graphics.width".to_owned())
            && !imported.settings.contains(&"graphics.vsync".to_owned())
    );
    let rows = keys(&input, Place::Driving, "batterytoggle").rows;
    assert_eq!(rows[0].keys[0].chord, "ctrl+b");
    assert!(rows[0].changed);

    let gone = import(&folder.path().join("no"), &mut settings, &mut input).unwrap_err();
    assert_eq!(gone.message.key, "settings.no_ini");
}

#[test]
fn cab_shake_setting_and_ini_import() {
    let mut settings = Settings::default();
    assert_eq!(settings.general.cab_shake, 1.0);
    assert!(
        search(&settings, "shaking")
            .iter()
            .any(|s| s.id == "general.cab_shake")
    );
    assert!(
        search(&settings, "bujanie")
            .iter()
            .any(|s| s.id == "general.cab_shake")
    );
    settings.set("general.cab_shake", &json!(0.0)).unwrap();
    assert_eq!(settings.general.cab_shake, 0.0);
    assert_eq!(
        Settings::read(&settings.to_toml()).unwrap(),
        (settings.clone(), vec![])
    );

    let folder = tempfile::tempdir().unwrap();
    for (line, expected) in [
        ("shakefactor 0 0 0\n", 0.0),
        ("shakefactor 0.5 0.5 0.5\n", 0.5),
        ("shakefactor 1.5 2.0 3.0\n", 1.0),
        ("shakefactor 0.25\n", 0.25),
    ] {
        fs::write(folder.path().join("eu07.ini"), line).unwrap();
        let (mut imported, mut input) = (Settings::default(), InputConfig::default());
        import(folder.path(), &mut imported, &mut input).unwrap();
        assert!((imported.general.cab_shake - expected).abs() < 1e-9, "{line}");
    }
}

#[test]
fn the_logic_by_regions_is_off_until_it_is_asked_for() {
    let usual = Settings::default();
    assert!(!usual.general.regions && usual.general.regions_release);
    for word in ["very long lines", "regionami"] {
        let found = search(&usual, word);
        assert!(
            found.iter().any(|setting| setting.id == "general.regions"),
            "{word}"
        );
    }
    let folder = tempfile::tempdir().unwrap();
    let ini = "world.regions yes\nworld.regions.release no\n";
    fs::write(folder.path().join("eu07.ini"), ini).unwrap();
    let (mut imported, mut input) = (Settings::default(), InputConfig::default());
    import(folder.path(), &mut imported, &mut input).unwrap();
    assert!(imported.general.regions && !imported.general.regions_release);
    assert_eq!(Settings::read(&imported.to_toml()).unwrap(), (imported, vec![]));
}

#[test]
fn keys_are_changed_and_kept() {
    let (_folder, dir) = folder();
    let (mut config, _) = load(&dir).unwrap();
    let all = keys(&config, Place::Driving, "");
    assert!(all.rows.len() > 300 && all.layouts.len() == 2 && all.rows.iter().all(|row| !row.changed));
    let horn = all
        .rows
        .iter()
        .find(|row| row.action == "hornlowactivate")
        .unwrap()
        .keys[0]
        .chord
        .clone();
    let add = |take| KeyChange::Add {
        action: "batterytoggle".to_owned(),
        chord: horn.clone(),
        take,
    };
    assert_eq!(
        change(&mut config, Place::Driving, &add(false))
            .unwrap_err()
            .message
            .key,
        "keys.taken"
    );
    change(&mut config, Place::Driving, &add(true)).unwrap();
    save(&dir, &config).unwrap();
    let (again, notices) = load(&dir).unwrap();
    assert_eq!((again, notices), (config.clone(), vec![]));
    let row = |config: &InputConfig, action: &str| {
        keys(config, Place::Driving, "")
            .rows
            .into_iter()
            .find(|row| row.action == action)
            .unwrap()
    };
    assert!(row(&config, "hornlowactivate").keys.is_empty() && row(&config, "batterytoggle").changed);
    let remove = KeyChange::Remove {
        action: "batterytoggle".to_owned(),
        chord: horn,
    };
    change(&mut config, Place::Driving, &remove).unwrap();
    for action in ["batterytoggle", "hornlowactivate"] {
        change(
            &mut config,
            Place::Driving,
            &KeyChange::Reset {
                action: action.to_owned(),
            },
        )
        .unwrap();
    }
    assert_eq!(config, InputConfig::default());
    change(
        &mut config,
        Place::Driving,
        &KeyChange::Layout {
            layout: "laptop".to_owned(),
        },
    )
    .unwrap();
    assert_eq!(keys(&config, Place::Driving, "").layout, "laptop");
    let wrong = KeyChange::Add {
        action: "nothing".to_owned(),
        chord: "a".to_owned(),
        take: true,
    };
    assert_eq!(
        change(&mut config, Place::Walking, &wrong)
            .unwrap_err()
            .message
            .key,
        "keys.no_action"
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_ini_of_the_real_one() {
    let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    let (mut settings, mut input) = (Settings::default(), InputConfig::default());
    let imported = import(root.as_ref(), &mut settings, &mut input).unwrap();
    println!(
        "{} settings, files {:?}\n{}",
        imported.settings.len(),
        imported.files,
        settings.to_toml()
    );
    for notice in &imported.notices {
        println!("{}", notice.message);
    }
    assert!(!imported.files.is_empty());
}

proptest::proptest! {
    #[test]
    fn garbage_does_no_harm(text in ".{0,200}", bytes in proptest::collection::vec(0_u8.., 0..200)) {
        let _ = Settings::read(&text);
        let _ = Settings::read(&format!("[graphics]\nquality = {text}"));
        let _ = search(&Settings::default(), &text);
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("eu07.ini"), &bytes).unwrap();
        import(folder.path(), &mut Settings::default(), &mut InputConfig::default()).unwrap();
        read_ini(&bytes);
    }

    #[test]
    fn whatever_is_set_can_be_read_again(place in 0..info::SETTINGS.len(), number in -1e9..1e9_f64, yes in proptest::bool::ANY) {
        let id = info::SETTINGS[place].id;
        let mut settings = Settings::default();
        for value in [json!(number), json!(yes), json!(number as i64)] {
            if settings.set(id, &value).is_ok() {
                proptest::prop_assert_eq!(Settings::read(&settings.to_toml()).unwrap(), (settings.clone(), vec![]));
            }
        }
    }
}

#[test]
fn the_trees_of_the_original() {
    let folder = tempfile::tempdir().unwrap();
    let import_of = |ini: &str| {
        fs::write(folder.path().join("eu07.ini"), ini).unwrap();
        let (mut settings, mut input) = (Settings::default(), InputConfig::default());
        import(folder.path(), &mut settings, &mut input).unwrap();
        settings.graphics
    };
    let graphics = import_of(
        "treegenx.classic yes\ntreegenx.season Autumn\ntreegenx.share 0.4\ntreegenx.wind no\n\
         treegenx.translucency yes\ntreegenx.detail yes\ntreegenx.shadowlod yes\ntreegenx.lodfade yes\n",
    );
    assert_eq!(
        (graphics.tree_season, graphics.tree_leaves),
        (TreeSeason::Autumn, 0.4)
    );
    assert!(graphics.trees_for_flat && graphics.tree_translucency && graphics.tree_detail);
    assert!(graphics.tree_simple_shadows && graphics.tree_fade && !graphics.tree_wind);
    assert_eq!(import_of("treegenx.season soon\n").tree_season, TreeSeason::Auto);
    assert!(!graphics.far_terrain && !graphics.globe);
    let far = import_of("gfx.terrain.far yes\n");
    assert!(far.far_terrain && !far.globe);
    let round = import_of("world.planet yes\ngfx.terrain.far no\n");
    assert!(round.globe && !round.far_terrain);
    assert!(graphics.winter_textures && !import_of("seasons.wintertextures no\n").winter_textures);
    assert_eq!(
        import_of("vsync yes\n").tree_leaves,
        Graphics::default().tree_leaves
    );
}

#[test]
fn phone_settings_and_ini_import() {
    let mut settings = Settings::default();
    assert!(!settings.general.phone_view);
    assert_eq!(settings.general.phone_port, 7424);
    assert!(
        search(&settings, "phone")
            .iter()
            .any(|s| s.id == "general.phone_view")
    );
    assert!(
        search(&settings, "telefon")
            .iter()
            .any(|s| s.id == "general.phone_port")
    );
    settings.set("general.phone_view", &json!(true)).unwrap();
    settings.set("general.phone_port", &json!(8080)).unwrap();
    assert_eq!(
        Settings::read(&settings.to_toml()).unwrap(),
        (settings.clone(), vec![])
    );

    let folder = tempfile::tempdir().unwrap();
    for (line, expected) in [
        ("remotetimetable.port 8080\n", 8080),
        ("remotetimetable.port 0\n", 7424),
        ("remotetimetable.port -5\n", 7424),
        ("remotetimetable.port 70000\n", 7424),
    ] {
        fs::write(folder.path().join("eu07.ini"), line).unwrap();
        let (mut imported, mut input) = (Settings::default(), InputConfig::default());
        import(folder.path(), &mut imported, &mut input).unwrap();
        assert_eq!(imported.general.phone_port, expected, "{line}");
        assert!(!imported.general.phone_view);
    }
}

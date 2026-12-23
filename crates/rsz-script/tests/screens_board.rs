// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_script_screen_host.cpp
//! Many screens at once, on their threads.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_pyhost::Values;
use rsz_script::Level;
use rsz_script::screen::{
    FolderFiles, ScreenId, ScreenKind, ScreenLanguage, ScreenRequest, ScreenState, ScriptScreens, Settings,
};

const PAINT: &str = "return { render = function(state)
    eu07.command('cmdtest', state.speed, 7)
    return eu07.image(2, 2, { state.speed, state.touches and #state.touches or 99, 0 })
end }";

struct Game {
    root: tempfile::TempDir,
    screens: ScriptScreens,
}

impl Game {
    fn new(scripts: &[(&str, &str)], change: impl FnOnce(&mut Settings)) -> Self {
        let root = tempfile::tempdir().unwrap();
        for (name, code) in scripts {
            std::fs::write(root.path().join(name), code).unwrap();
        }
        let mut settings = Settings::new(Arc::new(FolderFiles::new(root.path())));
        change(&mut settings);
        let screens = ScriptScreens::new(settings);
        Self { root, screens }
    }

    fn add(&self, script: &str, key: &str) -> ScreenId {
        self.screens.add(request(script, key)).unwrap()
    }

    fn draw(&self, id: ScreenId, speed: f64) {
        self.screens.submit(id, speed_of(speed), Vec::new());
    }
}

fn request(script: &str, key: &str) -> ScreenRequest {
    ScreenRequest {
        kind: ScreenKind::Cab,
        script: script.to_owned(),
        parameters: Values::default(),
        key: key.to_owned(),
        frames: 0,
    }
}

fn speed_of(speed: f64) -> Values {
    let mut values = Values::default();
    values.set("speed", speed);
    values
}

fn wait<T>(mut ask: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(there) = ask() {
            return there;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "it never came");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_screen_is_drawn_and_shared_by_its_key() {
    let game = Game::new(&[("paint.lua", PAINT)], |_| {});
    let id = game.add("paint.lua", "cab");
    assert_eq!(game.add("paint.lua", "cab"), id);
    assert_eq!(game.screens.state(id), Some(ScreenState::Waiting));
    game.screens.submit(id, speed_of(5.0), vec![[0.5, 0.5]; 3]);
    let pictures = wait(|| Some(game.screens.take_pictures()).filter(|pictures| !pictures.is_empty()));
    assert_eq!(pictures[0].0, id);
    let picture = &pictures[0].1;
    assert_eq!(
        (picture.width, picture.height, &picture.pixels[..4]),
        (2, 2, &[5, 3, 0, 255][..])
    );
    assert_eq!(game.screens.picture(id).as_ref(), Some(picture));
    assert!(game.screens.take_pictures().is_empty(), "each is given once");
    let commands = game.screens.take_commands();
    assert_eq!(
        (commands.len(), commands[0].screen, commands[0].parameters),
        (1, id, [5, 7])
    );
    assert_eq!(game.screens.state(id), Some(ScreenState::Live));
    assert_eq!(game.screens.take_log()[0].line.text, "ready");
    // both who asked for it have to let it go
    game.screens.remove(id);
    assert!(game.screens.state(id).is_some());
    game.screens.remove(id);
    assert_eq!(game.screens.state(id), None);
    game.screens.remove(id);
    game.draw(id, 1.0);
    assert_ne!(game.add("paint.lua", "cab"), id);
}

#[test]
fn a_screen_is_due_after_its_frames() {
    let game = Game::new(&[("paint.lua", PAINT)], |settings| settings.cab_frames = 3);
    let id = game.add("paint.lua", "x");
    let external = ScreenRequest {
        kind: ScreenKind::External,
        frames: 40,
        ..request("paint.lua", "sign")
    };
    let sign = game.screens.add(external).unwrap();
    let mut due = [0, 0];
    for _ in 0..120 {
        due[0] += i32::from(game.screens.is_due(id));
        due[1] += i32::from(game.screens.is_due(sign));
        assert!(!game.screens.is_due(id));
        game.screens.next_frame();
    }
    assert_eq!(due, [40, 3]);
}

#[test]
fn a_screen_which_fails_is_off_and_the_others_go_on() {
    let scripts = [
        ("paint.lua", PAINT),
        ("spin.lua", "return { render = function() while true do end end }"),
        ("broken.lua", "x = = 1"),
    ];
    let game = Game::new(&scripts, |settings| {
        settings.workers = 1;
        settings.limits.call.instructions = 5_000_000;
    });
    let bad = ["spin.lua", "broken.lua", "missing.lua"].map(|script| game.add(script, script));
    let good = game.add("paint.lua", "good");
    for id in bad {
        game.draw(id, 1.0);
    }
    game.draw(good, 2.0);
    wait(|| game.screens.picture(good));
    for id in bad {
        assert!(matches!(game.screens.state(id), Some(ScreenState::Off(_))));
        assert!(!game.screens.is_due(id));
        assert_eq!(game.screens.picture(id), None);
    }
    let log = game.screens.take_log();
    let faults: Vec<_> = log
        .iter()
        .filter(|line| line.line.level == Level::Error)
        .collect();
    assert_eq!(faults.len(), 3);
    assert_eq!(faults[0].script, "spin.lua");
    assert_eq!(
        faults[0].line.text,
        "render stopped: instruction limit exceeded; the screen is switched off"
    );
}

#[test]
fn only_what_is_switched_on_and_inside_of_the_game_is_added() {
    let game = Game::new(&[("paint.lua", PAINT)], |settings| settings.wasm = false);
    assert!(game.screens.runs(ScreenLanguage::Lua) && !game.screens.runs(ScreenLanguage::Wasm));
    for script in [
        "x.wasm",
        "x.py",
        "x",
        "../paint.lua",
        "/paint.lua",
        "c:/paint.lua",
        ".lua",
    ] {
        assert_eq!(game.screens.add(request(script, script)), None, "{script}");
    }
    assert!(game.screens.add(request("PAINT.LUA", "")).is_some());
}

#[test]
fn parameters_cover_the_state_and_the_last_steps_are_left_to_who_wants_them() {
    let posted =
        "return { render = function(state) return eu07.image(2, 1, { state.id, 0, 0 }):led_post(false) end }";
    for leaves_post in [false, true] {
        let game = Game::new(&[("posted.lua", posted)], |settings| {
            settings.leaves_post = leaves_post
        });
        let request = ScreenRequest {
            parameters: Values::of_parameters(&[("id".to_owned(), "40".to_owned())]),
            ..request("posted.lua", "x")
        };
        let id = game.screens.add(request).unwrap();
        let mut values = Values::default();
        values.set("id", 3);
        game.screens.submit(id, values, Vec::new());
        let picture = wait(|| game.screens.picture(id));
        assert_eq!(
            (picture.width, picture.final_size()),
            (if leaves_post { 2 } else { 6 }, (6, 4))
        );
        let finished = (*picture).clone().finished().unwrap();
        assert_eq!(finished.pixels[(6 + 1) * 4], 40);
    }
}

#[test]
fn orders_come_faster_than_they_are_done() {
    let game = Game::new(&[("paint.lua", PAINT)], |settings| settings.workers = 4);
    let ids: Vec<_> = (0..32)
        .map(|n| game.add("paint.lua", &format!("busy{n}")))
        .collect();
    for round in 0..3000 {
        for &id in &ids {
            game.draw(id, f64::from(round % 200));
        }
        if round % 100 == 0 {
            game.screens.take_pictures();
            game.screens.take_commands();
            game.screens.next_frame();
        }
    }
    // the last order of each is done in the end
    for &id in &ids {
        wait(|| {
            game.screens
                .picture(id)
                .filter(|picture| picture.pixels[0] == 199)
        });
        assert_eq!(game.screens.state(id), Some(ScreenState::Live));
    }
}

#[test]
fn the_end_does_not_wait_for_a_script() {
    let game = Game::new(&[("spin.lua", "while true do end")], |settings| {
        settings.limits.call.instructions = u64::MAX;
        settings.limits.call.time = Duration::from_secs(60);
    });
    let id = game.add("spin.lua", "x");
    game.draw(id, 0.0);
    std::thread::sleep(Duration::from_millis(100));
    let start = Instant::now();
    drop(game.screens);
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(game.root.path().exists());
}

#[test]
fn the_files_come_from_the_game_and_its_add_ons() {
    use rsz_vfs::{Layer, LayerSource, Vfs};
    let folders = ["game", "addon"].map(|_| tempfile::tempdir().unwrap());
    let put = |index: usize, path: &str, text: &str| {
        let path = folders[index].path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    put(
        0,
        "scripts/Sign.lua",
        "return { render = function() print(eu07.read_file('data/a.txt')) end }",
    );
    put(0, "scripts/data/a.txt", "of the game");
    put(1, "scripts/data/a.txt", "of the add-on");
    let layers = vec![
        Arc::new(Layer::scan(LayerSource::installation(folders[0].path())).unwrap()),
        Arc::new(Layer::scan(LayerSource::addon("addon", folders[1].path())).unwrap()),
    ];
    let screens = ScriptScreens::new(Settings::new(Arc::new(Vfs::new(layers).unwrap())));
    let id = screens.add(request("scripts/sign.lua", "sign")).unwrap();
    screens.submit(id, Values::default(), Vec::new());
    wait(|| (screens.state(id) == Some(ScreenState::Live)).then_some(()));
    let log: Vec<_> = screens
        .take_log()
        .into_iter()
        .map(|line| line.line.text)
        .collect();
    assert_eq!(log, ["ready", "of the add-on"]);
}

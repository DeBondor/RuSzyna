// SPDX-License-Identifier: MPL-2.0
//! Screens drawn by the interpreter of the installation, with scripts of our own.

mod common;

use std::sync::Arc;

use common::{Files, Game, folder, installation, settings};
use rsz_pyhost::{Cause, Darkness, HostState, KeptFiles, Picture, ScreenState, Screens, Values};
use rsz_vfs::UserDir;

fn pixel(picture: &Picture, x: usize, y: usize) -> [u8; 4] {
    let pixels = picture.to_vec();
    pixels[(y * picture.width() as usize + x) * 4..][..4]
        .try_into()
        .unwrap()
}

fn values(pairs: &[(&str, f64)]) -> Values {
    let mut values = Values::default();
    for &(name, value) in pairs {
        values.set(name, value);
    }
    values
}

const COLOURS: &str = r#"
class colours(abstractscreenrenderer):
	def _render(self, state):
		image = Image.new(state["mode"], (3, 2), (10, 20, 30))
		image.putpixel((2, 0), (200, int(state["velocity"]), 0))
		return image
"#;

#[test]
fn a_picture_has_its_top_row_first_and_is_opaque_when_it_has_no_transparency() {
    let Some(installation) = installation() else {
        return;
    };
    let mut game = Game::new(
        settings(installation),
        Files::new(&[("scripts/colours.py", COLOURS)]),
    );
    let id = game.add_with("scripts/colours", "", &[("mode", "RGB")]);
    for velocity in [40, 90] {
        let picture = game
            .draw(id, values(&[("velocity", f64::from(velocity))]))
            .unwrap();
        assert_eq!((picture.width(), picture.height()), (3, 2));
        assert_eq!(pixel(&picture, 2, 0), [200, velocity, 0, 255]);
        assert_eq!(pixel(&picture, 2, 1), [10, 20, 30, 255]);
        assert_eq!(pixel(&picture, 0, 0), [10, 20, 30, 255]);
    }
    let other = game.add_with("scripts/colours", "", &[("mode", "RGBA")]);
    let picture = game.draw(other, values(&[("velocity", 1.0)])).unwrap();
    // the picture says it itself: a colour of three parts is opaque in Pillow too
    assert_eq!(pixel(&picture, 0, 1), [10, 20, 30, 255]);
    assert!(
        matches!(&game.screens.status()[0].state, HostState::Running { python, .. } if python.starts_with("3."))
    );
}

const KINDS: &str = r#"
class kinds(abstractscreenrenderer):
	def __init__(self, lookup_path):
		self.lookup_path = lookup_path
		self.count = 0

	def _render(self, state):
		self.count += 1
		wanted = {"f": float, "i": int, "b": bool, "s": str, "touches": list}
		for name, kind in wanted.items():
			assert type(state[name]) is kind, (name, state[name])
		assert state["s"] == "Łódź", state["s"]
		print(self.lookup_path, self.count, state["touches"], state["tex"])
		return Image.new("RGB", (1, 1))

	def _getCommands(self):
		return ["lightsset;1;2"] if self.count == 1 else []
"#;

#[test]
fn a_script_gets_its_values_touches_and_folder_and_gives_commands() {
    let Some(installation) = installation() else {
        return;
    };
    let mut game = Game::new(
        settings(installation),
        Files::new(&[("dynamic/a/kinds.py", KINDS)]),
    );
    let mut state = Values::default();
    state.set("f", 1.5);
    state.set("i", 3);
    state.set("b", true);
    state.set("s", "Łódź");
    let id = game.add_with("dynamic/a/kinds", "one", &[("tex", "x")]);
    game.screens.touch(id, [0.25, 0.5]);
    game.draw(id, state.clone()).unwrap();
    game.draw(id, state.clone()).unwrap();
    // another screen of the same vehicle has the same renderer, one of another vehicle has not
    let (same, other) = (
        game.add_with("dynamic/a/kinds", "one", &[("tex", "y")]),
        game.add_with("dynamic/a/kinds", "two", &[("tex", "z")]),
    );
    game.draw(same, state.clone()).unwrap();
    game.draw(other, state).unwrap();
    let lines: Vec<_> = game.log.iter().map(|line| line.text.as_str()).collect();
    let expected = [
        "dynamic/a/ 1 [(0.25, 0.5)] x",
        "dynamic/a/ 2 [] x",
        "dynamic/a/ 3 [] y",
        "dynamic/a/ 1 [] z",
    ];
    assert_eq!(lines, expected);
    let commands = game.screens.take_commands();
    assert_eq!(commands.len(), 2);
    assert_eq!(
        (
            commands[0].screen,
            commands[0].name.as_str(),
            commands[0].parameters
        ),
        (id, "lightsset", [1, 2])
    );
}

const HELPER: &str = "
from PIL import Image

def twice(x):
	return 2 * x
";
const MODULES: &str = r#"
import datetime, json, math, random, zlib
from scripts import helper
from scripts.helper import twice
import copy, sys

helping = helper.twice(21)

class modules(abstractscreenrenderer):
	def _render(self, state):
		assert ceil(1.5) == 2 and "sys" in globals()
		print(helping, twice(1), other_name if "other_name" in dir(__builtins__) else shared_name)
		return Image.new("RGB", (1, 1))
"#;
const FIRST: &str = "
shared_name = 'left by the first'

class first(abstractscreenrenderer):
	pass
";

#[test]
fn modules_of_the_game_and_names_of_the_screens_before_are_found() {
    let Some(installation) = installation() else {
        return;
    };
    let files = [
        ("scripts/helper.py", HELPER),
        ("scripts/modules.py", MODULES),
        ("python/local/first.py", FIRST),
    ];
    let mut game = Game::new(settings(installation), Files::new(&files));
    // found in python/local, as in the original; it draws nothing of its own, which is shown
    let first = game.add("dynamic/x/first");
    let picture = game.draw(first, Values::default()).unwrap();
    assert_eq!((picture.width(), picture.height()), (1, 1));
    assert_eq!(game.say("scripts/modules"), "42 2 left by the first");
}

const FONTS_AND_CHANCE: &str = r#"
import os, random, secrets, uuid

class chance(abstractscreenrenderer):
	def _render(self, state):
		print(len(os.urandom(100000)), os.urandom(16) != os.urandom(16), len(secrets.token_hex(8)))
		print(0 <= secrets.randbelow(5) < 5, random.SystemRandom().random() < 1, uuid.uuid4() != uuid.uuid4())
		for name in ("C:/Windows/Fonts/OfThe.ttf", "ofthe", "none.ttf", "list.ini"):
			try:
				print(name, ImageFont.truetype(name, 20).getname()[0] != "")
			except OSError as error:
				print(name, error)
		return Image.new("RGB", (1, 1))
"#;

#[test]
fn a_screen_has_chance_and_the_fonts_of_the_system() {
    let Some(installation) = installation() else {
        return;
    };
    let shipped = std::fs::read_dir(installation.join("fonts")).unwrap();
    let is_font = |path: &std::path::PathBuf| path.extension().is_some_and(|ending| ending == "ttf");
    let font = shipped
        .map(|file| file.unwrap().path())
        .find(is_font)
        .expect("a font");
    let place = tempfile::tempdir_in(folder()).unwrap();
    std::fs::copy(font, place.path().join("ofthe.ttf")).unwrap();
    std::fs::write(place.path().join("list.ini"), "secret").unwrap();
    let settings = rsz_pyhost::Settings {
        fonts: vec![place.path().to_owned()],
        ..settings(installation)
    };
    let mut game = Game::new(settings, Files::new(&[("scripts/chance.py", FONTS_AND_CHANCE)]));
    let said = game.say("scripts/chance");
    let expected = [
        "100000 True 16",
        "True True True",
        "C:/Windows/Fonts/OfThe.ttf True",
        "ofthe True",
        "none.ttf cannot open resource",
        "list.ini cannot open resource",
    ];
    assert_eq!(said.lines().collect::<Vec<_>>(), expected);
}

const WRITER: &str = r#"
import os

class writer(abstractscreenrenderer):
	def __init__(self, lookup_path):
		self.path = lookup_path + "/kilometry/" + "x_przebieg.txt"

	def _render(self, state):
		try:
			with open(self.path, "r", encoding="utf-8") as file:
				distance = float(file.read())
		except FileNotFoundError:
			distance = 0
		distance += state["velocity"]
		with open(self.path, "w", encoding="utf-8") as file:
			file.write(str(distance))
		book = os.path.join(os.environ["APPDATA"], "MaSzyna", "book.txt")
		os.makedirs(os.path.dirname(book), exist_ok=True)
		with open(book + ".tmp.txt", "a") as file:
			file.write("ł")
		os.replace(book + ".tmp.txt", book)
		print(distance, os.path.isfile(book), sorted(os.listdir(os.path.dirname(self.path))))
		for name in ("scripts/writer.py", "eu07.ini", "../x.txt", "C:/x.txt"):
			try:
				with open(name, "w") as file:
					file.write("x")
				again = open(name).read() if name.startswith("scripts") else ""
				print("wrote", name, again == "x")
			except OSError as error:
				print(type(error).__name__, name)
		return Image.new("RGB", (1, 1))
"#;

#[test]
fn what_a_script_writes_goes_to_the_folder_of_the_player_and_comes_back() {
    let Some(installation) = installation() else {
        return;
    };
    let place = tempfile::tempdir_in(folder()).unwrap();
    for (game, expected) in [(1, ["5.0", "10.0"]), (2, ["15.0", "20.0"])] {
        let kept = KeptFiles::in_folder(UserDir::open(place.path(), &[]).unwrap());
        let files = Files::new(&[("scripts/writer.py", WRITER)]);
        let mut game = Game {
            screens: Screens::new(settings(installation.clone()), Arc::new(files), kept),
            log: game_log(game),
        };
        let id = game.add("scripts/writer");
        for expected in expected {
            game.log.clear();
            game.draw(id, values(&[("velocity", 5.0)])).unwrap();
            let lines: Vec<_> = game.log.iter().map(|line| line.text.as_str()).collect();
            assert_eq!(
                lines[0],
                format!("{expected} True ['x_przebieg.txt']"),
                "{lines:?}"
            );
            // the file is refused by the game, which says so; the script itself is still that of the game
            assert!(lines.contains(&"wrote scripts/writer.py False"), "{lines:?}");
            assert!(
                lines.contains(&"'eu07.ini' isn't kept: a screen must not write there"),
                "{lines:?}"
            );
        }
    }
    assert_eq!(
        std::fs::read(place.path().join("scripts/kilometry/x_przebieg.txt")).unwrap(),
        b"20.0"
    );
    assert!(place.path().join("player/maszyna/book.txt").is_file());
}

fn game_log(_: i32) -> Vec<rsz_pyhost::LogLine> {
    Vec::new()
}

const FAULTS: &str = r#"
class faults(abstractscreenrenderer):
	def _render(self, state):
		return [
			lambda: state["missing"],
			lambda: None,
			lambda: Image.new("RGB", (5000, 1)),
			lambda: Image.new("RGB", (4, 0)),
			lambda: sys.exit(3),
			lambda: Image.new("L", (2, 2), 7),
		][int(state["velocity"])]()
"#;

#[test]
fn a_fault_of_a_script_is_told_with_its_line_and_the_next_picture_comes() {
    let Some(installation) = installation() else {
        return;
    };
    let mut game = Game::new(
        settings(installation),
        Files::new(&[("scripts/faults.py", FAULTS)]),
    );
    let id = game.add("scripts/faults");
    let expected = [
        "KeyError: 'missing'; scripts/faults.py:5 in <lambda>; scripts/faults.py:4 in _render",
        "AttributeError: 'NoneType' object has no attribute 'size'",
        "there is no room for a picture of 5000 x 1",
        "it gave 0 bytes for 4 x 0 pixels",
        "SystemExit: 3; scripts/faults.py:9 in <lambda>; scripts/faults.py:4 in _render",
    ];
    for (number, expected) in expected.iter().enumerate() {
        let Err(ScreenState::Failing(reason)) = game.draw(id, values(&[("velocity", number as f64)])) else {
            panic!("{number}: {:?}", game.screens.state(id));
        };
        assert_eq!(&reason, expected);
    }
    let picture = game.draw(id, values(&[("velocity", 5.0)])).unwrap();
    assert_eq!(pixel(&picture, 1, 1), [7, 7, 7, 255]);

    for (script, text, expected) in [
        (
            "scripts/none",
            "",
            "FileNotFoundError: there is no script scripts/none.py",
        ),
        (
            "scripts/syntax",
            "class syntax(\n",
            "SyntaxError: '(' was never closed (scripts/syntax.py:1)",
        ),
        (
            "scripts/other",
            "class another: pass",
            "NameError: the script defines no class other",
        ),
    ] {
        let mut files = Files::new(&[(&*format!("{script}.py"), text)]);
        files.0.retain(|_, text| !text.is_empty());
        let mut game = Game::new(game_settings(), files);
        let id = game.add(script);
        let dark = ScreenState::Dark(Darkness {
            cause: Cause::Script,
            detail: expected.to_owned(),
        });
        assert_eq!(game.draw(id, Values::default()).unwrap_err(), dark);
        assert!(
            game.log
                .iter()
                .any(|line| line.fault && line.text == expected && line.script == script)
        );
    }
}

fn game_settings() -> rsz_pyhost::Settings {
    settings(installation().unwrap())
}

const OLD_KIND: &str = r#"
class old_kind:
	"""A screen which inherits nothing and gives bytes, the bottom row first."""
	def __init__(self, folder):
		pass
	def manul_set_format(self, format):
		self.format = format
	def render(self, state):
		return bytes([1, 2, 3, 4, 5, 6, 7, 8])
	def get_width(self):
		return 1
	def get_height(self):
		return 2
	def getCommands(self):
		return ()
"#;

#[test]
fn a_screen_which_makes_its_bytes_itself_is_turned_the_right_way_up() {
    let Some(installation) = installation() else {
        return;
    };
    let mut game = Game::new(
        settings(installation),
        Files::new(&[("scripts/old_kind.py", OLD_KIND)]),
    );
    let id = game.add("scripts/old_kind");
    assert_eq!(
        game.draw(id, Values::default()).unwrap().to_vec(),
        [5, 6, 7, 8, 1, 2, 3, 4]
    );
}

/// The same picture as the native one, made in the plainest way: every diode is asked by all the pixels near it.
const SLOW: &str = r#"
from PIL import Image

calls = 0

def render_post(img, bloom=True):
	global calls
	calls += 1
	width, height = img.size
	src = img.convert("RGB").load()
	out = Image.new("RGB", (width * 2 + 2, height * 2 + 2))
	dst = out.load()
	for y in range(height):
		for x in range(width):
			for dy in (0, 1):
				for dx in (0, 1):
					dst[x * 2 + 1 + dx, y * 2 + 1 + dy] = src[x, y]
	CHANGE
	return out
"#;
const POSTED: &str = r#"
from scripts import led

class posted(abstractscreenrenderer):
	def _render(self, state):
		image = Image.new("RGB", (4, 3), (0, 0, 0))
		image.putpixel((1, 1), (250, 160, 0))
		before = led.calls
		image = led.render_post(image, False)
		print(led.render_post.__module__, led.calls - before)
		return image
"#;

#[test]
fn a_render_post_which_draws_otherwise_stays() {
    let Some(installation) = installation() else {
        return;
    };
    let slow = SLOW.replace("CHANGE", "dst[0, 0] = (1, 2, 3)");
    let mut game = Game::new(
        settings(installation),
        Files::new(&[("scripts/led.py", &slow), ("scripts/posted.py", POSTED)]),
    );
    let said = game.say("scripts/posted");
    assert!(
        said.contains("scripts.led.render_post draws in its own way and stays as it is"),
        "{said}"
    );
    assert!(said.contains("scripts.led 1"), "{said}");
}

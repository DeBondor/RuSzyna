// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_script_screen_host.cpp
//! The screens in WebAssembly: every function a module can call, what stops it, and modules which are none.

use std::sync::Arc;

use rsz_pyhost::Values;
use rsz_script::screen::{
    Command, Drawn, FolderFiles, Picture, PostStep, ScreenError, ScreenKind, ScreenLimits, ScreenProgram,
};
use rsz_script::{LogLine, StopReason};

/// Every function there is to import.
const IMPORTS: &str = r#"
    (import "eu07" "value_type" (func $value_type (param i32 i32) (result i32)))
    (import "eu07" "get_float" (func $get_float (param i32 i32) (result f64)))
    (import "eu07" "get_int" (func $get_int (param i32 i32) (result i32)))
    (import "eu07" "get_bool" (func $get_bool (param i32 i32) (result i32)))
    (import "eu07" "get_string" (func $get_string (param i32 i32 i32 i32) (result i32)))
    (import "eu07" "get_vec2_count" (func $get_vec2_count (param i32 i32) (result i32)))
    (import "eu07" "get_vec2" (func $get_vec2 (param i32 i32 i32 i32) (result i32)))
    (import "eu07" "command" (func $command (param i32 i32 i32 i32)))
    (import "eu07" "log" (func $log (param i32 i32)))
    (import "eu07" "time" (func $time (result f64)))
    (import "eu07" "led_post" (func $led_post (param i32 i32 i32 i32 i32) (result i32)))
    (import "eu07" "resize_lanczos" (func $resize_lanczos (param i32 i32 i32 i32 i32 i32) (result i32)))
    (import "eu07" "file_read" (func $file_read (param i32 i32 i32 i32) (result i32)))"#;

/// A module with all of the imports, a memory of two pages, the texts "speed", "cmdtest", "name" and "touches" in it at 0, 16, 32 and
/// 48, "data/x.txt" at 64 and "../x.txt" at 80, whose picture of one pixel at 1024 is what `body` leaves there.
fn module(body: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module {IMPORTS}
        (memory (export "memory") 2)
        (data (i32.const 0) "speed") (data (i32.const 16) "cmdtest") (data (i32.const 32) "name")
        (data (i32.const 48) "touches") (data (i32.const 64) "data/x.txt") (data (i32.const 80) "../x.txt")
        (func (export "screen_width") (result i32) i32.const 1)
        (func (export "screen_height") (result i32) i32.const 1)
        (func (export "screen_render") (result i32) (local $i i32) {body}))"#
    ))
    .unwrap()
}

struct Game {
    root: tempfile::TempDir,
    kind: ScreenKind,
    limits: ScreenLimits,
    log: Vec<LogLine>,
}

impl Game {
    fn new() -> Self {
        Self {
            root: tempfile::tempdir().unwrap(),
            kind: ScreenKind::Cab,
            limits: ScreenLimits::default(),
            log: Vec::new(),
        }
    }

    fn load(&mut self, module: &[u8]) -> Result<ScreenProgram, ScreenError> {
        std::fs::write(self.root.path().join("screen.wasm"), module).unwrap();
        let files = Arc::new(FolderFiles::new(self.root.path()));
        let off = Arc::default();
        ScreenProgram::load(
            files,
            "screen.wasm",
            self.kind,
            self.limits,
            0.0,
            off,
            &mut self.log,
        )
    }

    fn draw(&mut self, module: &[u8]) -> Result<Drawn, ScreenError> {
        let mut values = Values::default();
        values.set("speed", 5.75);
        values.set("whole", 3_000_000_000_i64);
        values.set("name", "żółw");
        values.set("touches", vec![[0.5, 0.25], [1.0, -2.0]]);
        self.load(module)?.render(&values, 7.5, &mut self.log)
    }

    /// The four bytes `body` leaves at 1024, as a number.
    fn number(&mut self, body: &str) -> i32 {
        let picture = self
            .draw(&module(&format!("{body} i32.const 1024")))
            .unwrap()
            .picture
            .unwrap();
        i32::from_le_bytes(picture.pixels.try_into().unwrap())
    }

    fn stored(&mut self, value: &str) -> i32 {
        self.number(&format!("(i32.store (i32.const 1024) {value})"))
    }
}

const SPEED: &str = "(i32.const 0) (i32.const 5)";
const NAME: &str = "(i32.const 32) (i32.const 4)";
const TOUCHES: &str = "(i32.const 48) (i32.const 7)";
/// "whole" isn't in the memory: five letters written there first.
const NOTHING: &str = "(i32.const 1) (i32.const 3)";

#[test]
fn a_module_reads_its_values() {
    let mut game = Game::new();
    for (value, expected) in [
        (format!("(call $value_type {SPEED})"), 1),
        (format!("(call $value_type {NAME})"), 4),
        (format!("(call $value_type {TOUCHES})"), 5),
        (format!("(call $value_type {NOTHING})"), 0),
        (format!("(call $get_int {SPEED})"), 5),
        (format!("(call $get_bool {SPEED})"), 1),
        (format!("(call $get_int {NAME})"), 0),
        (
            format!("(i32.trunc_f64_s (f64.mul (call $get_float {SPEED}) (f64.const 100)))"),
            575,
        ),
        (format!("(i32.trunc_f64_s (call $get_float {NOTHING}))"), 0),
        // the whole length in bytes, though nothing is copied
        (
            format!("(call $get_string {NAME} (i32.const 0) (i32.const 0))"),
            7,
        ),
        (
            format!("(call $get_string {SPEED} (i32.const 0) (i32.const 0))"),
            -1,
        ),
        (format!("(call $get_vec2_count {TOUCHES})"), 2),
        (format!("(call $get_vec2_count {SPEED})"), 0),
        (
            format!("(call $get_vec2 {TOUCHES} (i32.const 2) (i32.const 1024))"),
            0,
        ),
        (
            format!("(call $get_vec2 {TOUCHES} (i32.const -1) (i32.const 1024))"),
            0,
        ),
        (
            "(i32.trunc_f64_s (f64.mul (call $time) (f64.const 10)))".to_owned(),
            75,
        ),
    ] {
        assert_eq!(game.stored(&value), expected, "{value}");
    }
    // the first three bytes of the text, and what was there before after them
    let cut = format!(
        "(i32.store (i32.const 1024) (i32.const -1))
         (drop (call $get_string {NAME} (i32.const 1024) (i32.const 3)))"
    );
    assert_eq!(game.number(&cut).to_le_bytes(), [0xc5, 0xbc, 0xc3, 0xff]);
    let point = format!("(drop (call $get_vec2 {TOUCHES} (i32.const 1) (i32.const 1020)))");
    assert_eq!(f32::from_bits(game.number(&point) as u32), -2.0);
}

#[test]
fn a_whole_number_which_does_not_fit_ends_at_the_limit() {
    let mut game = Game::new();
    let mut screen = game
        .load(&module(&format!(
            "(i32.store (i32.const 1024) (call $get_int {SPEED})) i32.const 1024"
        )))
        .unwrap();
    for (value, expected) in [
        (rsz_pyhost::Value::Integer(3_000_000_000), i32::MAX),
        (rsz_pyhost::Value::Float(-1e30), i32::MIN),
        (rsz_pyhost::Value::Float(f64::NAN), 0),
        (rsz_pyhost::Value::Bool(true), 1),
    ] {
        let mut values = Values::default();
        values.set("speed", value);
        let picture = screen
            .render(&values, 0.0, &mut game.log)
            .unwrap()
            .picture
            .unwrap();
        assert_eq!(picture.pixels, expected.to_le_bytes());
    }
}

#[test]
fn a_module_gives_commands_and_writes_to_the_log() {
    let mut game = Game::new();
    let body = "(call $command (i32.const 16) (i32.const 7) (i32.const -4) (i32.const 7))
        (call $log (i32.const 0) (i32.const 5)) i32.const 0";
    let drawn = game.draw(&module(body)).unwrap();
    let command = Command {
        name: "cmdtest".to_owned(),
        parameters: [-4, 7],
    };
    // 0: the picture stays
    assert_eq!((drawn.picture, drawn.commands), (None, vec![command]));
    assert_eq!(game.log[0].text, "speed");
    let flood = "(loop $again
            (call $command (i32.const 16) (i32.const 7) (local.get $i) (i32.const 0))
            (call $log (i32.const 0) (i32.const 65536))
            (br_if $again (i32.lt_s (local.tee $i (i32.add (local.get $i) (i32.const 1))) (i32.const 1000))))
        i32.const 0";
    game.log.clear();
    let drawn = game.draw(&module(flood)).unwrap();
    assert_eq!(drawn.commands.len(), 64);
    assert_eq!(drawn.commands[63].parameters, [63, 0]);
    assert_eq!(game.log.len(), 32 + 2);
    assert!(game.log.iter().all(|line| line.text.len() < 1100));
    game.kind = ScreenKind::External;
    assert_eq!(game.draw(&module(body)).unwrap().commands, []);
}

#[test]
fn a_module_has_the_filters_and_the_files_of_its_folder() {
    let mut game = Game::new();
    std::fs::create_dir(game.root.path().join("data")).unwrap();
    std::fs::write(game.root.path().join("data/x.txt"), [7, 8, 9, 10, 11]).unwrap();
    std::fs::write(game.root.path().join("x.txt"), "outside").unwrap();
    let read = |path: &str, capacity: &str| {
        format!("(call $file_read {path} (i32.const 1024) (i32.const {capacity}))")
    };
    let inside = "(i32.const 64) (i32.const 10)";
    assert_eq!(
        game.number(&format!("(drop {})", read(inside, "4")))
            .to_le_bytes(),
        [7, 8, 9, 10]
    );
    assert_eq!(game.stored(&read(inside, "4")), 5);
    assert_eq!(game.stored(&read("(i32.const 80) (i32.const 8)", "4")), -1);

    // an image of 2 x 1 at 2000 made one of diodes at 1000: its third pixel in the second row
    let led =
        "(i32.store (i32.const 2000) (i32.const 0x00c800c8)) (i32.store (i32.const 2004) (i32.const -1))
        (drop (call $led_post (i32.const 2000) (i32.const 2) (i32.const 1) (i32.const 1000) (i32.const 0)))
        (i32.store (i32.const 1024) (i32.load (i32.const 1028)))";
    assert_eq!(game.number(led).to_le_bytes(), [200, 0, 200, 255]);
    let source = [200, 0, 200, 0, 255, 255, 255, 255];
    let expected = PostStep::Resize { width: 3, height: 2 }
        .apply(&source, 2, 1)
        .unwrap();
    // over the source itself
    let resize = "(i32.store (i32.const 1016) (i32.const 0x00c800c8)) (i32.store (i32.const 1020) (i32.const -1))
        (drop (call $resize_lanczos (i32.const 1016) (i32.const 2) (i32.const 1) (i32.const 1016) (i32.const 3) (i32.const 2)))";
    assert_eq!(game.number(resize).to_le_bytes(), expected[8..12]);
    for refused in [
        "(call $led_post (i32.const 0) (i32.const 0) (i32.const 1) (i32.const 0) (i32.const 1))",
        "(call $led_post (i32.const 0) (i32.const 4097) (i32.const 1) (i32.const 0) (i32.const 1))",
        "(call $resize_lanczos (i32.const 0) (i32.const 1) (i32.const 1) (i32.const 0) (i32.const -1) (i32.const 1))",
    ] {
        assert_eq!(game.stored(refused), 0, "{refused}");
    }
}

#[test]
fn what_lies_outside_of_the_memory_ends_the_screen() {
    let mut game = Game::new();
    for call in [
        "(drop (call $value_type (i32.const 131070) (i32.const 5)))",
        "(drop (call $value_type (i32.const -1) (i32.const -1)))",
        "(call $log (i32.const 0) (i32.const -1))",
        "(drop (call $get_string (i32.const 32) (i32.const 4) (i32.const 131070) (i32.const 100)))",
        "(drop (call $get_vec2 (i32.const 48) (i32.const 7) (i32.const 0) (i32.const 131068)))",
        "(drop (call $led_post (i32.const 0) (i32.const 4096) (i32.const 4096) (i32.const 0) (i32.const 1)))",
        "(drop (call $resize_lanczos (i32.const 0) (i32.const 1) (i32.const 1) (i32.const 131000) (i32.const 100) (i32.const 1)))",
    ] {
        let error = game.draw(&module(&format!("{call} i32.const 0"))).unwrap_err();
        assert!(
            matches!(&error, ScreenError::Failed { part: "screen_render", text } if text.contains("out of bounds")),
            "{call}: {error}"
        );
    }
    let error = game.draw(&module("i32.const 131070")).unwrap_err().to_string();
    assert_eq!(error, "the picture lies outside of the memory of the module");
}

#[test]
fn a_module_is_stopped_at_its_limits() {
    let mut game = Game::new();
    game.limits.call.instructions = 5_000_000;
    let loops = |body: &str| format!("(loop $again {body} (br $again)) unreachable");
    for body in [
        loops(""),
        loops("(call $log (i32.const 0) (i32.const 131072))"),
        loops("(drop (call $file_read (i32.const 0) (i32.const 5) (i32.const 0) (i32.const 0)))"),
        loops(
            "(drop (call $led_post (i32.const 0) (i32.const 64) (i32.const 64) (i32.const 32768) (i32.const 1)))",
        ),
        loops("(drop (memory.grow (i32.const 1)))"),
        loops("(memory.fill (i32.const 0) (i32.const 0) (i32.const 131072))"),
    ] {
        assert_eq!(
            game.draw(&module(&body)).unwrap_err(),
            ScreenError::Stopped {
                part: "screen_render",
                reason: StopReason::Instructions
            },
            "{body}"
        );
    }
    let deep = r#"(module (memory (export "memory") 1)
        (func $deep (result i32) (i32.add (call $deep) (i32.const 1)))
        (export "screen_render" (func $deep)) (export "screen_width" (func $deep)) (export "screen_height" (func $deep)))"#;
    assert!(
        game.draw(&wat::parse_str(deep).unwrap())
            .unwrap_err()
            .to_string()
            .contains("stack")
    );
    // 128 MiB, of which it has two pages
    let grown =
        "(drop (memory.grow (i32.const 2045))) (i32.store (i32.const 1024) (memory.grow (i32.const 2)))";
    game.limits.call.instructions = 200_000_000;
    assert_eq!(game.number(grown), -1);
    let spins = r#"(module (func $s (loop $l (br $l))) (start $s))"#;
    let error = game.load(&wat::parse_str(spins).unwrap()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "the start of the module stopped: instruction limit exceeded"
    );
}

#[test]
fn the_setup_of_a_module() {
    let mut game = Game::new();
    let with = |init: &str, size: i32| {
        wat::parse_str(format!(
            r#"(module (memory (export "memory") 1) (global $n (mut i32) (i32.const 0)) {init}
            (func (export "screen_width") (result i32) i32.const {size})
            (func (export "screen_height") (result i32) i32.const 1)
            (func (export "screen_render") (result i32)
                (i32.store (i32.const 8) (global.get $n)) (global.set $n (i32.add (global.get $n) (i32.const 1))) i32.const 8))"#
        ))
        .unwrap()
    };
    let init = r#"(func (export "screen_init") (result i32) (global.set $n (i32.const 40)) i32.const 0)"#;
    let mut screen = game.load(&with(init, 1)).unwrap();
    for expected in [40, 41] {
        let picture = screen
            .render(&Values::default(), 0.0, &mut game.log)
            .unwrap()
            .picture;
        let pixels = vec![expected, 0, 0, 0];
        assert_eq!(
            picture,
            Some(Picture {
                width: 1,
                height: 1,
                pixels,
                steps: vec![]
            })
        );
    }
    let mut error = |module: &[u8]| game.draw(module).unwrap_err().to_string();
    assert_eq!(
        error(&with(
            r#"(func (export "screen_init") (result i32) i32.const 3)"#,
            1
        )),
        "screen_init gave 3"
    );
    assert!(error(&with(r#"(func (export "screen_init") (param i32))"#, 1)).contains("take nothing"));
    assert!(error(&with("", 0)).contains("a picture of 0 x 1"));
    assert!(error(&with("", 4097)).contains("a picture of 4097 x 1"));
}

#[test]
fn what_is_no_screen_is_not_run() {
    let mut game = Game::new();
    let mut error = |module: &[u8]| game.load(module).map(|_| ()).unwrap_err().to_string();
    assert!(error(b"").contains("not a module"));
    assert!(error(b"\0asm\x01\0\0\0garbage").contains("not a module"));
    let text = |text: &str| wat::parse_str(text).unwrap();
    assert!(error(&text("(module)")).contains("has to export"));
    assert!(
        error(&text(
            r#"(module (import "wasi_snapshot_preview1" "fd_write" (func)))"#
        ))
        .contains("fd_write")
    );
    assert!(error(&text(r#"(module (import "eu07" "time" (func)))"#)).contains("time"));
    assert!(error(&text(r#"(module (import "eu07" "open_file" (func)))"#)).contains("open_file"));
    // 4 GiB of memory from the start
    assert!(error(&text(r#"(module (memory 65536))"#)).contains("memory"));
    let mut large = module("i32.const 0");
    // a section of its own, larger than any file a screen reads
    large.extend([0, 0x81, 0x80, 0x80, 0x08, 0]);
    large.resize(large.len() + (16 << 20), 0);
    assert_eq!(error(&large), ScreenError::Unreadable.to_string());
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(300))]

    #[test]
    fn garbage_is_no_harm(changes in proptest::collection::vec((0.0..1.0_f64, 0..=255_u8), 1..6), cut in 0.5..1.2_f64) {
        let mut game = Game::new();
        game.limits.call.instructions = 1_000_000;
        let mut module = module(
            "(drop (call $led_post (i32.const 0) (i32.const 2) (i32.const 2) (i32.const 2000) (i32.const 1)))
             (loop $again (call $command (i32.const 16) (i32.const 7) (local.get $i) (i32.const 0))
                (br_if $again (i32.lt_s (local.tee $i (i32.add (local.get $i) (i32.const 1))) (i32.const 10))))
             i32.const 1024",
        );
        for (place, byte) in changes {
            let place = (place * module.len() as f64) as usize;
            module[place] = byte;
        }
        module.truncate((module.len() as f64 * cut) as usize);
        let _ = game.draw(&module);
    }
}

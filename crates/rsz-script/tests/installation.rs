// SPDX-License-Identifier: MPL-2.0
//! The fonts of the LED screens in Python, read and drawn by a screen in Lua, on a real installation.
//!
//! `cargo test --release -p rsz-script --test installation -- --ignored --nocapture`

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_pyhost::Values;
use rsz_script::screen::{FolderFiles, ScreenFiles, ScreenKind, ScreenLimits, ScreenProgram};
use rsz_vfs::{Layer, LayerSource, Vfs};

/// The installation, with a script of ours in it which isn't there.
struct WithScript(Vfs);

const SCRIPT: &str = "
return { render = function(state)
    local ok, font = pcall(eu07.font, state.font)
    if not ok then print('unread: ' .. font) return nil end
    local text = 'Kraków Główny 12:34'
    local image = eu07.image(math.min(math.max(font:text_width(text), 1), 1000), math.min(font:height(), 200))
    image:draw_text(font, 0, 0, text, { 255, 120, 0 })
    return image:led_post()
end }";

impl ScreenFiles for WithScript {
    fn read(&self, path: &str, limit: u64) -> Option<Vec<u8>> {
        if path == "ours.lua" {
            Some(SCRIPT.as_bytes().to_vec())
        } else {
            ScreenFiles::read(&self.0, path, limit)
        }
    }
}

/// The names of the files with `.png` and `.txt` beside each other.
fn pairs(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            pairs(&path, found);
        } else if path
            .extension()
            .is_some_and(|end| end.eq_ignore_ascii_case("png"))
            && path.with_extension("txt").is_file()
        {
            found.push(path.with_extension(""));
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_fonts_of_the_led_screens_are_read_and_drawn() {
    let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let vfs = Vfs::new(vec![Arc::new(
        Layer::scan(LayerSource::installation(&root)).unwrap(),
    )])
    .unwrap();
    let mut fonts = Vec::new();
    pairs(&root.join("scripts"), &mut fonts);
    assert!(!fonts.is_empty());
    let files = Arc::new(WithScript(vfs));
    let mut log = Vec::new();
    let mut screen = ScreenProgram::load(
        files,
        "ours.lua",
        ScreenKind::External,
        ScreenLimits::default(),
        0.0,
        Arc::default(),
        &mut log,
    )
    .unwrap();
    let (mut drawn, mut lit, mut longest) = (0, 0, Duration::ZERO);
    for font in &fonts {
        let path = font
            .strip_prefix(&root)
            .unwrap()
            .to_str()
            .unwrap()
            .replace('\\', "/");
        let mut values = Values::default();
        values.set("font", path.as_str());
        let start = Instant::now();
        let picture = screen.render(&values, 0.0, &mut log).unwrap().picture;
        let picture = picture.and_then(|picture| picture.finished());
        longest = longest.max(start.elapsed());
        if let Some(picture) = picture {
            drawn += 1;
            lit += usize::from(
                picture
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[0] > 100),
            );
        }
    }
    println!(
        "{} pairs of .png and .txt, {drawn} are fonts, {lit} show the text, the slowest took {longest:?}",
        fonts.len()
    );
    for line in &log {
        println!("{}", line.text);
    }
    assert!(drawn > 0 && lit == drawn);
}

/// A sign of 128 x 16 diodes with a line which moves, over and over.
#[test]
#[ignore = "a measurement"]
fn how_long_a_picture_takes() {
    let folder = tempfile::tempdir().unwrap();
    let lua = "return { render = function(state)
        local image = eu07.image(128, 16)
        for x = 0, 127 do image:set(x, (x + state.n) % 16, { 255, 120, 0 }) end
        return image:led_post()
    end }";
    std::fs::write(folder.path().join("a.lua"), lua).unwrap();
    let wasm = r#"(module (import "eu07" "get_int" (func $n (param i32 i32) (result i32)))
        (import "eu07" "led_post" (func $led (param i32 i32 i32 i32 i32) (result i32)))
        (memory (export "memory") 3) (data (i32.const 0) "n")
        (func (export "screen_width") (result i32) i32.const 258)
        (func (export "screen_height") (result i32) i32.const 34)
        (func (export "screen_render") (result i32) (local $i i32) (local $n i32)
            (local.set $n (call $n (i32.const 0) (i32.const 1)))
            (loop $again
                (i32.store (i32.add (i32.const 1024) (i32.mul (local.get $i) (i32.const 4)))
                    (select (i32.const 0xff0078ff) (i32.const 0xff000000)
                        (i32.eq (i32.rem_u (i32.add (local.get $i) (local.get $n)) (i32.const 129)) (i32.const 0))))
                (br_if $again (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (i32.const 2048))))
            (drop (call $led (i32.const 1024) (i32.const 128) (i32.const 16) (i32.const 16384) (i32.const 1)))
            i32.const 16384))"#;
    std::fs::write(folder.path().join("a.wasm"), wat::parse_str(wasm).unwrap()).unwrap();
    for script in ["a.lua", "a.wasm"] {
        let files = Arc::new(FolderFiles::new(folder.path()));
        let (limits, off) = (ScreenLimits::default(), Arc::default());
        let start = Instant::now();
        let mut screen = ScreenProgram::load(
            files,
            script,
            ScreenKind::External,
            limits,
            0.0,
            off,
            &mut Vec::new(),
        )
        .unwrap();
        let loaded = start.elapsed();
        // as many values as a cab has
        let mut values = Values::default();
        for number in 0..1000 {
            values.set(format!("value_{number}"), number);
        }
        let start = Instant::now();
        for n in 0..500 {
            values.set("n", n);
            let picture = screen
                .render(&values, 0.0, &mut Vec::new())
                .unwrap()
                .picture
                .unwrap();
            assert_eq!(picture.finished().unwrap().width, 258);
        }
        println!(
            "{script}: loaded in {loaded:?}, a picture in {:?}",
            start.elapsed() / 500
        );
    }
}

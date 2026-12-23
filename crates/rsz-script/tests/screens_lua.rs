// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_script_screen_host.cpp
//! The screens in Lua: every function they have, what they can't do, and what stops them.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rsz_pyhost::Values;
use rsz_script::lua::Budget;
use rsz_script::screen::{
    Command, Drawn, FolderFiles, Picture, PostStep, ScreenError, ScreenKind, ScreenLimits, ScreenProgram,
};
use rsz_script::{LogLine, StopReason};

/// A game with one screen, in a folder of its own which is gone in the end.
struct Game {
    root: tempfile::TempDir,
    limits: ScreenLimits,
    kind: ScreenKind,
    log: Vec<LogLine>,
}

impl Game {
    fn new() -> Self {
        Self {
            root: tempfile::tempdir().unwrap(),
            limits: ScreenLimits::default(),
            kind: ScreenKind::Cab,
            log: Vec::new(),
        }
    }

    fn put(&self, path: &str, contents: impl AsRef<[u8]>) {
        let path = self.root.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    fn load(&mut self, code: &str) -> Result<ScreenProgram, ScreenError> {
        self.put("dynamic/loco/screen.lua", code);
        let files = Arc::new(FolderFiles::new(self.root.path()));
        let off = Arc::default();
        ScreenProgram::load(
            files,
            "dynamic/loco/screen.lua",
            self.kind,
            self.limits,
            1.5,
            off,
            &mut self.log,
        )
    }

    /// The first picture of a script.
    fn draw(&mut self, code: &str) -> Result<Drawn, ScreenError> {
        let mut screen = self.load(code)?;
        let mut values = Values::default();
        values.set("speed", 5.0);
        screen.render(&values, 2.5, &mut self.log)
    }

    /// What the last line of the log says after `render` ran the code, or the error.
    fn value(&mut self, code: &str) -> String {
        match self.draw(&format!(
            "return {{ render = function(state) print((function() {code}\nend)()) end }}"
        )) {
            Ok(_) => self.log.last().map_or(String::new(), |line| line.text.clone()),
            Err(error) => format!("error: {error}"),
        }
    }
}

fn png(width: u32, height: u32, dark: &[(u32, u32)]) -> Vec<u8> {
    let mut image = image::RgbaImage::from_pixel(width, height, image::Rgba([255; 4]));
    for &(x, y) in dark {
        image.put_pixel(x, y, image::Rgba([0, 255, 255, 255]));
    }
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// "a" two columns wide and lit in its upper row, a column between, "b" one wide and lit in both.
fn put_font(game: &Game) {
    game.put(
        "dynamic/loco/font/test.png",
        png(4, 2, &[(0, 0), (1, 0), (3, 0), (3, 1)]),
    );
    game.put("dynamic/loco/font/test.txt", "// a comment line\r\na2\r\nb1\r\n");
}

fn red(picture: &Picture, x: usize, y: usize) -> u8 {
    picture.pixels[(y * picture.width + x) * 4]
}

#[test]
fn a_screen_draws_from_its_values_and_gives_commands() {
    let mut game = Game::new();
    let drawn = game
        .draw(
            "local screen = {}
             function screen.render(state)
                eu07.command('cmdtest', state.speed, 7)
                eu07.command('other', '3.9')
                return eu07.image(2, 1, { state.speed, 0, 300 })
             end
             return screen",
        )
        .unwrap();
    let picture = drawn.picture.unwrap();
    assert_eq!((picture.width, picture.height), (2, 1));
    assert_eq!(picture.pixels, [5, 0, 255, 255, 5, 0, 255, 255]);
    let command = |name: &str, parameters| Command {
        name: name.to_owned(),
        parameters,
    };
    assert_eq!(
        drawn.commands,
        [command("cmdtest", [5, 7]), command("other", [3, 0])]
    );
}

#[test]
fn a_script_is_told_every_kind_of_value() {
    let mut game = Game::new();
    let mut screen = game
        .load(
            "return { render = function(state)
                local names = {}
                for name, value in pairs(state) do
                    if type(value) == 'table' then
                        value = value[2][1] .. '/' .. value[2][2] .. '/' .. #value
                    end
                    names[#names + 1] = name .. '=' .. tostring(value) .. ':' .. type(value)
                end
                table.sort(names)
                print(table.concat(names, ' '))
            end }",
        )
        .unwrap();
    let mut values = Values::of_parameters(&[("cab".to_owned(), "x".to_owned())]);
    values.set("cab", 1);
    values.set("speed", 41.5);
    values.set("battery", true);
    values.set("name", "żółw");
    values.set("touches", vec![[0.0, 0.0], [0.5, 0.25]]);
    screen.render(&values, 0.0, &mut game.log).unwrap();
    assert_eq!(
        game.log.last().unwrap().text,
        "battery=true:boolean cab=x:string name=żółw:string speed=41.5:number touches=0.5/0.25/2:string"
    );
}

#[test]
fn the_top_row_comes_first_and_nil_keeps_the_picture() {
    let mut game = Game::new();
    let mut screen = game
        .load(
            "local drawn = false
             return { render = function()
                if drawn then return nil end
                drawn = true
                local image = eu07.image(1, 2)
                image:set(0, 0, { 255, 0, 0 })
                image:set(0, 1, { 0, 255, 0 })
                return image
             end }",
        )
        .unwrap();
    let mut render = || {
        screen
            .render(&Values::default(), 0.0, &mut Vec::new())
            .unwrap()
            .picture
    };
    assert_eq!(render().unwrap().pixels, [255, 0, 0, 255, 0, 255, 0, 255]);
    assert_eq!(render(), None);
}

#[test]
fn every_function_which_draws() {
    let mut game = Game::new();
    put_font(&game);
    game.put("dynamic/loco/spot.png", png(2, 2, &[(0, 0), (1, 1)]));
    let setup = "local i = eu07.image(8, 4, { 1, 2, 3 })
        local font, spot = eu07.font('font/test'), eu07.sprite('spot')
        local function row(y) local t = {} for x = 0, i:width() - 1 do t[#t + 1] = (i:get(x, y)) end return table.concat(t, ',') end ";
    for (code, expected) in [
        ("return i:width() .. 'x' .. i:height()", "8x4"),
        ("return i:get(7, 3)", "1 2 3"),
        ("return i:get(8, 3)", "0 0 0"),
        ("i:fill({ 9, 8, 7 }) return i:get(0, 0)", "9 8 7"),
        (
            "i:set(2, 1, { 4, 5, 6 }) i:set(-1, 99, { 4, 5, 6 }) return i:get(2, 1)",
            "4 5 6",
        ),
        (
            "i:fill_rect(-1, 1, 3, 1, { 9, 9, 9 }) return row(0) .. ' ' .. row(1)",
            "1,1,1,1,1,1,1,1 9,9,1,1,1,1,1,1",
        ),
        (
            "local x = i:draw_text(font, 0, 0, 'ab', { 9, 0, 0 }) return x .. ' ' .. row(0) .. ' ' .. row(1)",
            "5 9,9,1,9,1,1,1,1 1,1,1,9,1,1,1,1",
        ),
        (
            "local x = i:draw_text(font, 0, 0, 'ab', { 9, 0, 0 }, 2) return x .. ' ' .. row(0)",
            "7 9,9,1,1,9,1,1,1",
        ),
        (
            "local x = i:draw_text_right(font, 8, 0, 'ab', { 9, 0, 0 }) return x .. ' ' .. row(0)",
            "8 1,1,1,9,9,1,9,1",
        ),
        (
            "local x = i:draw_text_centered(font, 4, 0, 'ab', { 9, 0, 0 }) return x .. ' ' .. row(0)",
            "7 1,1,9,9,1,9,1,1",
        ),
        (
            "return font:height() .. ' ' .. font:text_width('ab') .. ' ' .. font:text_width('ab', 3) .. ' ' .. font:text_width('')",
            "2 5 9 0",
        ),
        (
            "i:draw_sprite(spot, 6, 0, { 9, 0, 0 }) return row(0) .. ' ' .. row(1)",
            "1,1,1,1,1,1,9,1 1,1,1,1,1,1,1,9",
        ),
        ("return spot:width() .. spot:height()", "22"),
        (
            "i:draw_image(eu07.image(2, 2, { 9, 9, 9 }), 7, 3) return row(2) .. ' ' .. row(3)",
            "1,1,1,1,1,1,1,1 1,1,1,1,1,1,1,9",
        ),
        (
            "i:set(0, 0, { 9, 9, 9 }) i:draw_image(i, 1, 0) return row(0)",
            "9,9,1,1,1,1,1,1",
        ),
        (
            "local c = i:copy() c:fill({ 0, 0, 0 }) return i:get(0, 0)",
            "1 2 3",
        ),
        (
            "local p = i:led_post(false) return p:width() .. 'x' .. p:height() .. ' ' .. i:width()",
            "18x10 8",
        ),
        (
            "local p = i:resize(3, 5) return p:width() .. 'x' .. p:height() .. ' ' .. p:get(1, 1)",
            "3x5 1",
        ),
        (
            "i:fill({ 200, 200, 200 }) local p = i:led_post(false) return (p:get(0, 0)) .. ' ' .. (p:get(1, 1)) .. ' ' .. (p:get(2, 2))",
            "0 200 140",
        ),
        (
            "return type(i) .. type(font) .. type(spot)",
            "userdatauserdatauserdata",
        ),
        (
            "return tostring(getmetatable(i)) .. tostring(getmetatable(font)) .. tostring(i.nothing)",
            "falsefalsenil",
        ),
        ("return tostring(i):sub(1, 10)", "userdata: "),
    ] {
        assert_eq!(game.value(&format!("{setup}{code}")), expected, "{code}");
    }
}

#[test]
fn wrong_arguments_name_what_was_expected() {
    let mut game = Game::new();
    put_font(&game);
    let setup = "local i, font = eu07.image(2, 2), eu07.font('font/test') ";
    for (code, expected) in [
        (
            "eu07.image(0, 2)",
            "bad argument #1 to 'image' (between 1 and 4096)",
        ),
        (
            "eu07.image(2, 4097)",
            "bad argument #2 to 'image' (between 1 and 4096)",
        ),
        (
            "eu07.image('x', 2)",
            "bad argument #1 to 'image' (number expected, got string)",
        ),
        (
            "eu07.image(2, 2, 'red')",
            "bad argument #3 to 'image' (table expected, got string)",
        ),
        (
            "i:fill({ 1, 2 })",
            "bad argument #2 to 'fill' (a colour is { r, g, b })",
        ),
        (
            "i:fill()",
            "bad argument #2 to 'fill' (table expected, got no value)",
        ),
        (
            "i.fill({}, { 1, 2, 3 })",
            "bad argument #1 to 'fill' (eu07.image expected, got table)",
        ),
        (
            "i.width(font)",
            "bad argument #1 to 'width' (eu07.image expected, got userdata)",
        ),
        (
            "i:draw_text(i, 0, 0, '', { 0, 0, 0 })",
            "bad argument #2 to 'draw_text' (eu07.font expected, got userdata)",
        ),
        (
            "i:draw_text(font, 0, 0, nil, { 0, 0, 0 })",
            "bad argument #5 to 'draw_text' (string expected, got nil)",
        ),
        (
            "i:draw_sprite(font, 0, 0, { 0, 0, 0 })",
            "bad argument #2 to 'draw_sprite' (eu07.sprite expected, got userdata)",
        ),
        (
            "eu07.image(2048, 1):led_post()",
            "bad argument #1 to 'led_post' (too large)",
        ),
        (
            "i:resize(1, 5000)",
            "bad argument #3 to 'resize' (between 1 and 4096)",
        ),
        (
            "eu07.font('none')",
            "font \"none\" not found below the script's folder",
        ),
        (
            "eu07.sprite('none')",
            "sprite \"none\" not found below the script's folder",
        ),
        (
            "eu07.include('none.lua')",
            "script \"none.lua\" not found below the script's folder",
        ),
        (
            "eu07.command()",
            "bad argument #1 to 'command' (string expected, got no value)",
        ),
        (
            "eu07.command('x', {})",
            "bad argument #2 to 'command' (number expected, got table)",
        ),
    ] {
        assert_eq!(
            game.value(&format!("{setup}{code}")),
            format!("error: render failed: dynamic/loco/screen.lua:1: {expected}"),
            "{code}"
        );
        let caught = game.value(&format!("{setup}return pcall(function() {code} end)"));
        assert!(caught.ends_with(expected), "{caught}");
    }
}

#[test]
fn the_last_steps_are_noted_and_done_once_the_image_is_used() {
    let mut game = Game::new();
    let picture = game
        .draw(
            "return { render = function()
                local image = eu07.image(2, 1, { 255, 0, 0 })
                image:set(1, 0, { 0, 255, 0 })
                return image:led_post(false):resize(4, 3)
            end }",
        )
        .unwrap()
        .picture
        .unwrap();
    assert_eq!(
        (picture.width, picture.height, picture.final_size()),
        (2, 1, (4, 3))
    );
    let steps = [
        PostStep::Led { bloom: false },
        PostStep::Resize { width: 4, height: 3 },
    ];
    assert_eq!(picture.steps, steps);
    // read by the script it is the same
    let read = game
        .draw(
            "return { render = function()
                local image = eu07.image(2, 1, { 255, 0, 0 })
                image:set(1, 0, { 0, 255, 0 })
                image = image:led_post(false):resize(4, 3)
                image:get(0, 0)
                return image
            end }",
        )
        .unwrap()
        .picture;
    assert_eq!(read, picture.finished());
    let many = game.value(
        "local i = eu07.image(4, 4)
         for n = 1, 40 do i = i:resize(4 + n % 3, 4) end
         return i:width() .. 'x' .. i:height()",
    );
    assert_eq!(many, "5x4");
}

#[test]
fn scripts_files_and_time() {
    let mut game = Game::new();
    put_font(&game);
    game.put(
        "dynamic/loco/lib/helper.lua",
        "return { text = 'ab', power = 2 ^ 3 }, 2",
    );
    game.put("dynamic/loco/lib/bad.lua", "x = = 1");
    game.put("dynamic/loco/lib/compiled.lua", "\x1bLJ\x02");
    game.put("dynamic/loco/data/inside.txt", "inside");
    game.put("dynamic/outside.txt", "outside");
    for (code, expected) in [
        (
            "return eu07.include('lib/helper.lua').text .. select('#', eu07.include('lib/helper.lua'))",
            "ab1",
        ),
        ("return eu07.include('lib/helper.lua').power", "8"),
        (
            "return select(2, pcall(eu07.include, 'lib/bad.lua'))",
            "dynamic/loco/lib/bad.lua:1: unexpected symbol near '='",
        ),
        (
            "return select(2, pcall(eu07.include, 'lib/compiled.lua'))",
            "dynamic/loco/lib/compiled.lua: precompiled scripts aren't loaded",
        ),
        (
            "return eu07.read_file('data/inside.txt') .. eu07.read_file('DATA\\\\Inside.TXT')",
            "insideinside",
        ),
        (
            "return tostring(eu07.read_file('data')) .. tostring(eu07.read_file('nothing'))",
            "nilnil",
        ),
        (
            "return tostring(eu07.read_file('../outside.txt') or eu07.read_file('/etc/hosts') or eu07.read_file('c:/windows/win.ini'))",
            "nil",
        ),
        ("return eu07.time()", "2.5"),
        ("eu07.log('a', 1, nil, true)", ""),
        ("return 'x', 2", "x 2"),
    ] {
        assert_eq!(game.value(code), expected, "{code}");
    }
    assert!(game.log.iter().any(|line| line.text == "a 1 nil true"));
}

#[test]
fn init_runs_once_and_what_it_leaves_stays() {
    let mut game = Game::new();
    let mut screen = game
        .load(
            "local count = 0
             return {
                init = function() count = 10 eu07.command('early') end,
                render = function() count = count + 1 print(count) end,
             }",
        )
        .unwrap();
    for _ in 0..2 {
        let drawn = screen.render(&Values::default(), 0.0, &mut game.log).unwrap();
        // commands are taken only while a picture is drawn
        assert_eq!(drawn, Drawn::default());
    }
    assert_eq!(
        game.log.iter().map(|line| line.text.as_str()).collect::<Vec<_>>(),
        ["11", "12"]
    );
}

#[test]
fn a_script_has_nothing_else() {
    let mut game = Game::new();
    let globals = "local names = {} for name in pairs(_G) do names[#names + 1] = name end table.sort(names)
        return table.concat(names, ' ')";
    assert_eq!(
        game.value(globals),
        "_G _VERSION assert bit collectgarbage coroutine error eu07 gcinfo getfenv getmetatable ipairs math next pairs \
         pcall print rawequal rawget rawset select setfenv setmetatable string table tonumber tostring type unpack xpcall"
    );
    assert_eq!(
        game.value("return tostring(string.dump) .. tostring(os) .. tostring(io)"),
        "nilnilnil"
    );
    let names = "local names = {} for name in pairs(eu07) do names[#names + 1] = name end table.sort(names)
        return table.concat(names, ' ')";
    assert_eq!(
        game.value(names),
        "command font image include log read_file sprite time"
    );
}

#[test]
fn a_script_which_is_none() {
    let mut game = Game::new();
    let mut error = |code: &str| game.load(code).map(|_| ()).unwrap_err().to_string();
    let no_render = "the script has to return a table with a render function";
    assert_eq!(error("return 5"), no_render);
    assert_eq!(error("return {}"), no_render);
    assert_eq!(error("return { render = 1 }"), no_render);
    assert!(error("x = = 1").contains("unexpected symbol"));
    assert!(error("\x1bLJ\x02\x00 not a script").contains("precompiled"));
    assert_eq!(
        error("error('boom')"),
        "the script failed: dynamic/loco/screen.lua:1: boom"
    );
    assert_eq!(
        error("return { render = print, init = function() error('boom') end }"),
        "init failed: dynamic/loco/screen.lua:1: boom"
    );
    let missing = ScreenProgram::load(
        Arc::new(FolderFiles::new(Path::new("."))),
        "nothing.lua",
        ScreenKind::Cab,
        ScreenLimits::default(),
        0.0,
        Arc::default(),
        &mut Vec::new(),
    );
    assert_eq!(missing.unwrap_err(), ScreenError::Unreadable);
    assert_eq!(
        game.draw("return { render = function() return 5 end }")
            .unwrap_err()
            .to_string(),
        "render has to return an image or nil"
    );
}

#[test]
fn the_table_of_a_script_is_read_with_care() {
    let mut game = Game::new();
    let failing = game.load("return setmetatable({}, { __index = function() error('x') end })");
    assert_eq!(
        failing.unwrap_err().to_string(),
        "reading render and init failed: dynamic/loco/screen.lua:1: x"
    );
    let looping = game.load("return setmetatable({}, { __index = function() while true do end end })");
    assert_eq!(
        looping.unwrap_err(),
        ScreenError::Stopped {
            part: "reading render and init",
            reason: StopReason::Instructions
        }
    );
    let inherited =
        "return setmetatable({}, { __index = { render = function() return eu07.image(1, 1) end } })";
    assert!(game.draw(inherited).unwrap().picture.is_some());
    let later = "local started = false
        return setmetatable({}, { __index = function(_, key)
            if key == 'init' then return function() started = true end end
            if started then error('render is gone') end
            return function() end
        end })";
    assert!(
        game.draw(later)
            .unwrap_err()
            .to_string()
            .contains("render is gone")
    );
}

#[test]
fn a_script_which_goes_on_for_ever_is_stopped_whatever_it_catches() {
    let mut game = Game::new();
    game.limits.call.instructions = 3_000_000;
    let spin = "local function spin() while true do end end ";
    for body in [
        "while true do end",
        "while true do pcall(spin) end",
        "while true do pcall(function() while true do pcall(spin) end end) end",
        "while true do xpcall(spin, spin) end",
        "while true do coroutine.resume(coroutine.create(spin)) end",
        "coroutine.wrap(function() while true do pcall(spin) end end)()",
        "local i = eu07.image(4096, 4096) while true do i:fill({ 0, 0, 0 }) end",
        "local i = eu07.image(2000, 2000) while true do i:led_post():get(0, 0) end",
        "local i = eu07.image(1, 1) while true do i:resize(4096, 4096):get(0, 0) end",
        "while true do eu07.read_file('x') end",
        "return setmetatable({}, { __index = 1 }) < function() end",
    ] {
        let start = Instant::now();
        let error = game
            .draw(&format!("{spin} return {{ render = function() {body} end }}"))
            .unwrap_err();
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{body}: {:?}",
            start.elapsed()
        );
        if !body.starts_with("return") {
            assert_eq!(
                error,
                ScreenError::Stopped {
                    part: "render",
                    reason: StopReason::Instructions
                },
                "{body}"
            );
        }
    }
    let load = game.load("while true do end").unwrap_err();
    assert_eq!(load.to_string(), "the script stopped: instruction limit exceeded");
}

#[test]
fn a_screen_nobody_wants_any_more_is_stopped() {
    let game = Game::new();
    game.put("s.lua", "while true do end");
    let off = Arc::new(AtomicBool::new(false));
    let stop = off.clone();
    let budget = Budget {
        instructions: u64::MAX,
        time: Duration::from_secs(60),
    };
    let worker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        stop.store(true, Ordering::Relaxed);
    });
    let files = Arc::new(FolderFiles::new(game.root.path()));
    let limits = ScreenLimits {
        call: budget,
        ..game.limits
    };
    let error =
        ScreenProgram::load(files, "s.lua", ScreenKind::Cab, limits, 0.0, off, &mut Vec::new()).unwrap_err();
    worker.join().unwrap();
    assert_eq!(error.to_string(), "the script stopped: called off");
}

#[test]
fn the_images_of_a_screen_are_held_to_its_memory() {
    let mut game = Game::new();
    game.limits.memory = 16 << 20;
    // 4 MB each
    let kept = game.value(
        "local kept = {}
         local ok, problem = pcall(function() for i = 1, 100 do kept[i] = eu07.image(1024, 1024) end end)
         return #kept .. ' ' .. problem",
    );
    assert!(
        kept.starts_with("3 ") && kept.ends_with("memory limit exceeded (16 MB)"),
        "{kept}"
    );
    // those it let go don't count, neither between the pictures
    let mut screen = game
        .load("return { render = function() for i = 1, 20 do last = eu07.image(1024, 1024) end return last end }")
        .unwrap();
    for _ in 0..10 {
        assert!(
            screen
                .render(&Values::default(), 0.0, &mut game.log)
                .unwrap()
                .picture
                .is_some()
        );
    }
    // what an image will be counts from the start
    let large =
        game.value("return select(2, pcall(function() return eu07.image(1, 1):resize(4096, 4096) end))");
    assert!(large.ends_with("memory limit exceeded (16 MB)"), "{large}");
}

#[test]
fn a_screen_which_holds_too_much_is_switched_off() {
    let mut game = Game::new();
    game.limits.memory = 16 << 20;
    let growing =
        "local kept = {} for i = 1, 1e7 do kept[i] = ('x'):rep(1000) .. i end return { render = print }";
    let doubling =
        "local s = ('x'):rep(1024 * 1024) for i = 1, 11 do s = s .. s end return { render = print }";
    for code in [growing, doubling] {
        let error = game.load(code).unwrap_err().to_string();
        assert!(
            error.contains("not enough memory") || error.contains("memory limit exceeded"),
            "{error}"
        );
    }
    let once = "local a = ('x'):rep(1024 * 1024) for i = 1, 2 do a = a .. a end
        local ok, problem = pcall(function() return #(a .. a .. a .. a .. a .. a .. a .. a .. a .. a) end)
        return #a .. tostring(ok) .. problem";
    assert_eq!(game.value(once), "4194304falsenot enough memory");
}

#[test]
fn commands_and_lines_of_a_call_are_counted() {
    let mut game = Game::new();
    let flood = "return { render = function()
        eu07.command('cmdtest' .. ('q'):rep(100), 1, 0)
        for i = 0, 999 do eu07.command('cmdtest', i) end
        for i = 1, 100 do eu07.log(('ż'):rep(5000)) end
    end }";
    let drawn = game.draw(flood).unwrap();
    assert_eq!(drawn.commands.len(), 64);
    assert_eq!(drawn.commands[63].parameters, [63, 0]);
    let lines: Vec<_> = game
        .log
        .iter()
        .filter(|line| line.text.starts_with('ż'))
        .collect();
    assert_eq!(lines.len(), 32);
    assert!(lines[0].text.len() < 1024 + 40 && lines[0].text.ends_with("[cut at 1024 of 10000 bytes]"));
    assert_eq!(
        game.log.len(),
        34,
        "one line for the commands and one for the lines"
    );
    game.kind = ScreenKind::External;
    game.log.clear();
    assert_eq!(game.draw(flood).unwrap().commands, []);
    assert!(game.log[0].text.contains("only taken from screens in a cab"));
}

#[test]
fn a_png_larger_than_an_image_is_not_read() {
    let mut game = Game::new();
    game.put("dynamic/loco/large.png", png(5000, 1, &[]));
    game.put("dynamic/loco/large.txt", "//\na1\n");
    game.put("dynamic/loco/small.png", png(2, 2, &[]));
    game.put("dynamic/loco/broken.png", &png(2, 2, &[])[..40]);
    let result = game.value(
        "return tostring(pcall(eu07.sprite, 'large')) .. tostring(pcall(eu07.font, 'large'))
            .. tostring(pcall(eu07.sprite, 'small')) .. tostring(pcall(eu07.sprite, 'broken'))",
    );
    assert_eq!(result, "falsefalsetruefalse");
}

#[test]
fn a_coroutine_yields_through_protected_calls() {
    let mut game = Game::new();
    let code = "local resume = coroutine.wrap(function()
            local here = coroutine.running()
            local ok, value = xpcall(function()
                coroutine.yield(coroutine.running() == here and coroutine.status(here))
                return 2
            end, print)
            coroutine.yield(ok and value)
            local caught, handled = xpcall(function()
                pcall(function() coroutine.yield(3) end)
                error('boom')
            end, function(e) return 'handled: ' .. e end)
            coroutine.yield(not caught and handled:find('handled: .*boom') ~= nil)
            return pcall(function(...) return select('#', ...), ... end, 1, nil, nil)
        end)
        return resume(), resume(), resume(), resume(), resume()";
    assert_eq!(game.value(code), "running 2 3 true true 3 1 nil nil");
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(200))]

    #[test]
    fn garbage_is_no_harm(calls in proptest::collection::vec((
        proptest::sample::select(vec![
            "eu07.image", "eu07.font", "eu07.sprite", "eu07.include", "eu07.read_file", "eu07.time", "eu07.command", "eu07.log",
            "i.width", "i.height", "i.fill", "i.set", "i.get", "i.fill_rect", "i.draw_text", "i.draw_text_right",
            "i.draw_text_centered", "i.draw_sprite", "i.draw_image", "i.led_post", "i.resize", "i.copy", "f.height",
            "f.text_width", "s.width", "s.height",
        ]),
        proptest::collection::vec(proptest::sample::select(vec![
            "i", "f", "s", "0", "-1", "3", "1e300", "0/0", "1/0", "nil", "true", "{}", "{ 1, 2, 3 }", "'font/test'", "'ab\\255'",
            "('x'):rep(100)", "print", "2^31", "i:led_post()",
        ]), 0..7),
    ), 1..12)) {
        let mut game = Game::new();
        put_font(&game);
        game.put("dynamic/loco/spot.png", png(2, 2, &[(0, 0)]));
        game.limits.call.instructions = 20_000_000;
        let mut code = "local i, f, s = eu07.image(4, 3), eu07.font('font/test'), eu07.sprite('spot')\n".to_owned();
        for (function, arguments) in calls {
            code += &format!("pcall(function() local r = {function}({}) if type(r) == 'userdata' and r.copy then i = r end end)\n", arguments.join(", "));
        }
        let drawn = game.draw(&format!("return {{ render = function() {code} return i end }}"));
        match drawn {
            Ok(drawn) => {
                let picture = drawn.picture.unwrap().finished().unwrap();
                proptest::prop_assert_eq!(picture.pixels.len(), picture.width * picture.height * 4);
                red(&picture, 0, 0);
            }
            Err(error) => proptest::prop_assert!(matches!(error, ScreenError::Stopped { .. }), "{}", error),
        }
    }
}

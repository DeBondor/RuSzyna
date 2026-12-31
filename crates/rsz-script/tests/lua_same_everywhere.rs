// SPDX-License-Identifier: MPL-2.0
//! What the scripts of a scenery compute is the same on every machine and in every run, and they can be saved and brought back.

mod common;

use std::time::{Duration, Instant};

use common::{Scene, assert_has};
use rsz_core::VehicleId;
use rsz_script::lua::Budget;
use rsz_script::{
    Folders, HandlerCall, Limits, RestoreError, SaveError, SceneryScripts, ScriptError, SimulationTime,
};

#[test]
fn numbers_do_not_depend_on_the_system() {
    let mut scene = Scene::new();
    // the bits of a number: 17 digits tell them all apart
    let exact = |expression: &str| format!("return ('%.17g'):format({expression})");
    for (expression, expected) in [
        ("1.1 ^ 10", rsz_core::math::pow(1.1, 10.0)),
        ("math.pow(1.1, 10)", rsz_core::math::pow(1.1, 10.0)),
        ("2 ^ -0.3", rsz_core::math::pow(2.0, -0.3)),
        ("0.1 ^ 2", 0.1 * 0.1),
        ("2 ^ 0.5", 2.0_f64.sqrt()),
        ("-2 ^ 2", -4.0),
        ("'2' ^ '3'", 8.0),
        ("math.sin(1.3)", rsz_core::math::sin(1.3)),
        ("math.exp('1.7')", rsz_core::math::exp(1.7)),
        ("math.atan2(1, -3)", rsz_core::math::atan2(1.0, -3.0)),
        ("math.log(10)", rsz_core::math::ln(10.0)),
        ("math.log10(7)", rsz_core::math::log10(7.0)),
    ] {
        let value = scene.value(&exact(expression));
        assert_eq!(
            value.parse::<f64>().unwrap().to_bits(),
            expected.to_bits(),
            "{expression}: {value}"
        );
    }
    for (code, expected) in [
        (
            "return 0/0, -(0/0), 1/0, -1/0, 1e20, 1e-7, 0.1, 1e15, -0.5",
            "nan nan inf -inf 1e+20 1e-07 0.1 1e+15 -0.5",
        ),
        (
            "return 123456789012, 0xffffffffff, 2^53",
            "123456789012 1.0995116277750e+12 9.007199254741e+15",
        ),
        (
            "return ('%5.1f|%e|%g|%s|%s'):format(0.25, 1e100, 1e-5, nil, true)",
            "  0.2|1.000000e+100|1e-05|nil|true",
        ),
        (
            "return tonumber('0x10'), tonumber('1e2'), tonumber('x'), tonumber('ff', 16), tonumber('8', 8), tonumber(' 5 ')",
            "16 100 nil 255 nil 5",
        ),
        (
            "return tonumber('inf'), tonumber('nan'), tonumber({}), tonumber(nil)",
            "inf nan nil nil",
        ),
        (
            "return '\\x41\\z
              B\\u{17c}'",
            "ABż",
        ),
        (
            "return select(2, pcall(function() local x return x ^ 2 end))",
            "test.lua:1: attempt to perform arithmetic on a nil value",
        ),
        (
            "return setmetatable({}, { __pow = function(_, y) return y + 1 end }) ^ 4",
            "5",
        ),
        (
            "return select(2, pcall(function() return setmetatable({}, { __pow = function() error('own') end }) ^ 4 end))",
            "test.lua:1: own",
        ),
    ] {
        let expected = expected.replace("1.0995116277750e+12", "1099511627775");
        assert_eq!(scene.value(code), expected, "{code}");
    }
}

#[test]
fn nothing_shows_an_address() {
    let mut scene = Scene::new();
    let code = "local a, b = {}, print
        local c = coroutine.create(print)
        local e = eu07.events.track_find('tor1')
        return tostring(a), tostring(b), tostring(c), tostring(e), tostring(a), tostring(setmetatable({}, { __tostring = function() return 'own' end }))";
    assert_eq!(
        scene.value(code),
        "table: 0x00000001 function: 0x00000002 thread: 0x00000003 userdata: 0x00000004 table: 0x00000001 own"
    );
    // the order of the handles in a table is a matter of what they are, not of where they lie
    let order = "local ev, seen, names = eu07.events, {}, {}
        for _, name in ipairs({ 'tor2', 'tor1' }) do seen[ev.track_find(name)] = name end
        for _, name in ipairs({ 'out', 'km' }) do seen[ev.memcell_find(name)] = name end
        for _, name in pairs(seen) do names[#names + 1] = name end
        return table.concat(names, ' ')";
    let first = scene.value(order);
    for _ in 0..5 {
        assert_eq!(Scene::new().value(order), first);
    }
}

#[test]
fn the_clock_is_that_of_the_simulation() {
    let mut scene = Scene::new();
    scene.yard.time = SimulationTime {
        seconds: 12.25,
        // 23 December 2026, 9:00:05
        date: 1_798_016_405,
    };
    for (code, expected) in [
        (
            "return os.clock(), os.time(), os.date()",
            "12.25 1798016405 Wed Dec 23 09:00:05 2026",
        ),
        (
            "return os.date('%H:%M', 0), os.date('!%Y-%m-%d')",
            "00:00 2026-12-23",
        ),
        (
            "local t = os.date('*t') return t.year, t.month, t.day, t.hour, t.min, t.sec, t.wday, t.yday, t.isdst",
            "2026 12 23 9 0 5 4 357 false",
        ),
        (
            "return os.time({ year = 2026, month = 12, day = 23, hour = 9, min = 0, sec = 5 })",
            "1798016405",
        ),
        (
            "return os.time(os.date('*t', 12345)), os.time({ year = 2026, month = 14, day = 0 })",
            "12345 1801396800",
        ),
        ("return os.difftime(10, 4.5), os.difftime(3)", "5.5 3"),
    ] {
        assert_eq!(scene.value(code), expected, "{code}");
    }
    for (code, expected) in [
        ("os.time({ year = 2026 })", "field 'month' missing in date table"),
        (
            "os.time(5)",
            "bad argument #1 to 'time' (table expected, got number)",
        ),
        (
            "os.time({ year = 1e30, month = 1, day = 1 })",
            "field 'year' is out of range in date table",
        ),
        ("os.date('%Q')", "os.date: unknown conversion '%Q'"),
        (
            "os.date('%c', 'x')",
            "bad argument #2 to 'date' (number expected, got string)",
        ),
        (
            "os.difftime()",
            "bad argument #1 to 'difftime' (number expected, got no value)",
        ),
    ] {
        assert_has(&scene.value(code), expected);
    }
}

/// A script which keeps what can't be written down: variables functions share, a coroutine in the middle of its work, tables
/// of handles, and what a file had.
const KEEPER: &str = "local ev = eu07.events
    local count, last = 0, {}
    local function step() count = count + 1 return count end
    local steps = coroutine.wrap(function(first)
        local sum = first
        while true do sum = sum + (coroutine.yield(sum) or 0) end
    end)
    steps(100)
    saved = eu07.read_data_file('state.txt') or 'none'
    eu07.write_file('state.txt', 'written ' .. saved)
    ev.event_create('tick', 1, 0, function(event, vehicle)
        step()
        if vehicle then last[vehicle] = count end
        local cell = ev.memcell_read_n('km')
        if ev.random(0, 1) < 0.5 then ev.memcell_update_n('out', { str = cell.str .. count, num1 = steps(count) }) end
        if count == 7 then while true do end end
        if count % 10 == 0 then
            ev.event_create('late' .. count, 0, 0, function() print('late', step()) end)
            ev.event_dispatch_n('late' .. count)
        end
        print(count, steps(1), last[vehicle], cell.num1, math.random(1000), saved, tostring(last), os.clock())
        error('told')
    end)
    ev.event_create('other', 1, 0, function() step() end)";

fn tick(scene: &mut Scene, number: u32) -> (Vec<String>, Result<(), ScriptError>) {
    let events = &scene.yard.events;
    let name = if number.is_multiple_of(3) { "other" } else { "tick" };
    let index = events.iter().position(|(known, _)| known == name).unwrap();
    let call = HandlerCall {
        handler: events[index].1.as_ref().unwrap().handler,
        by: rsz_script::Cause::Event(rsz_core::EventId(index as u32)),
        activator: (!number.is_multiple_of(4)).then_some(VehicleId(number % 5)),
    };
    scene.yard.cells[0].1.value1 = f64::from(number % 6);
    scene.yard.time.seconds = f64::from(number) * 0.5;
    let result = scene.scripts.call_handler(call, &mut scene.yard);
    (scene.log().into_iter().map(|line| line.text).collect(), result)
}

fn small(change: impl FnOnce(&mut Limits)) -> Limits {
    let mut limits = Limits::default();
    limits.event.instructions = 1_000_000;
    change(&mut limits);
    limits
}

#[test]
fn saved_scripts_go_on_as_if_nothing_had_been() {
    let data = tempfile::tempdir().unwrap();
    let folders = Folders {
        scenery: None,
        data: Some(data.path().to_owned()),
    };
    let mut scene = Scene::with(folders.clone(), small(|_| {}));
    scene.run(KEEPER).unwrap();
    // a script which fails, and one which is none
    assert!(scene.run("kept = 5 error('x')").is_err());
    assert!(scene.run("x = = 1").is_err());
    let mut stopped = 0;
    for number in 1..60 {
        stopped += u32::from(matches!(
            tick(&mut scene, number).1,
            Err(ScriptError::Stopped { .. })
        ));
    }
    // since then `tick` does nothing, so another one
    assert_eq!(stopped, 1);
    scene
        .run(&KEEPER.replace("'tick'", "'tock'").replace("count == 7", "false"))
        .unwrap();
    let saved = scene.scripts.save().unwrap();
    // the file has changed meanwhile, and nothing is written again
    std::fs::write(data.path().join("state.txt"), "changed").unwrap();
    let back = SceneryScripts::restore(folders, small(|_| {}), &saved).unwrap();
    assert_eq!(std::fs::read(data.path().join("state.txt")).unwrap(), b"changed");
    // the same place in the same world
    let mut other = Scene::new();
    other.scripts = back;
    other.yard.events = scene.yard.events.clone();
    other.yard.cells = scene.yard.cells.clone();
    let rename = |scene: &mut Scene| {
        for (name, _) in &mut scene.yard.events {
            *name = match name.as_str() {
                "tick" => "gone".to_owned(),
                "tock" => "tick".to_owned(),
                _ => continue,
            };
        }
    };
    rename(&mut scene);
    rename(&mut other);
    let mut lines = 0;
    for number in 60..120 {
        let one = tick(&mut scene, number);
        assert_eq!(tick(&mut other, number), one);
        lines += one.0.len();
    }
    assert!(lines > 30);
    assert_eq!(scene.value("return kept, saved"), "5 written none");
    assert_eq!(other.value("return kept, saved"), "5 written none");
    assert_eq!(other.yard.cells, scene.yard.cells);
    // and it can be saved again
    let again = other.scripts.save().unwrap();
    assert_eq!(again, scene.scripts.save().unwrap());
    assert!(SceneryScripts::restore(Folders::default(), small(|_| {}), &again).is_ok());
}

#[test]
fn a_call_stopped_by_the_clock_is_stopped_at_the_same_place_again() {
    let limits = small(|limits| {
        limits.load = Budget {
            instructions: u64::MAX,
            time: Duration::from_millis(30),
        }
    });
    let mut scene = Scene::with(Folders::default(), limits);
    let error = scene
        .run("count = 0 while true do count = count + 1 end")
        .unwrap_err();
    assert_has(&error.to_string(), "time limit exceeded");
    let count = scene.value("return count");
    let saved = scene.scripts.save().unwrap();
    let mut other = Scene::new();
    other.scripts = SceneryScripts::restore(Folders::default(), limits, &saved).unwrap();
    assert_eq!(other.value("return count"), count);
    assert_ne!(count, "0");
}

#[test]
fn what_repeats_takes_little_and_what_is_too_much_is_told() {
    let mut scene = Scene::with(Folders::default(), small(|limits| limits.journal = 4096));
    scene
        .run("eu07.events.event_create('tick', 1, 0, function() eu07.events.memcell_read_n('km') end)")
        .unwrap();
    let call = HandlerCall {
        handler: scene.yard.events[1].1.as_ref().unwrap().handler,
        by: rsz_script::Cause::Event(rsz_core::EventId(1)),
        activator: None,
    };
    scene.scripts.call_handler(call, &mut scene.yard).unwrap();
    let before = scene.scripts.journal_size();
    for _ in 0..100 {
        scene.scripts.call_handler(call, &mut scene.yard).unwrap();
    }
    assert_eq!(scene.scripts.journal_size() - before, 400);
    assert!(scene.scripts.save().is_ok());
    for number in 0..1000 {
        scene.yard.cells[0].1.value1 = f64::from(number);
        scene.scripts.call_handler(call, &mut scene.yard).unwrap();
    }
    assert_eq!(scene.scripts.save(), Err(SaveError::TooLong(4096)));
    assert_eq!(scene.scripts.journal_size(), 0);
}

#[test]
fn a_saved_state_which_is_none() {
    let mut scene = Scene::new();
    scene
        .run("x = eu07.events.random(0, 1) y = eu07.events.track_isoccupied_n('tor1')")
        .unwrap();
    let saved = scene.scripts.save().unwrap();
    let restore = |saved: &[u8]| {
        SceneryScripts::restore(Folders::default(), Limits::default(), saved)
            .map(|_| ())
            .unwrap_err()
    };
    assert_eq!(restore(b""), RestoreError::Broken);
    assert_eq!(restore(&[9]), RestoreError::OtherVersion(9));
    assert_eq!(restore(&saved[..saved.len() - 1]), RestoreError::Broken);
    // the last byte counts the events the scripts made
    let mut other = saved.clone();
    *other.last_mut().unwrap() += 1;
    assert_eq!(restore(&other), RestoreError::Diverged);
    // a saved state which keeps the game busy for ever
    let mut slow = Scene::with(
        Folders::default(),
        small(|limits| limits.load.instructions = u64::MAX),
    );
    slow.run("for i = 1, 3e8 do end").unwrap();
    let limits = small(|limits| {
        limits.load.instructions = u64::MAX;
        limits.restore = Duration::from_millis(50);
    });
    let start = Instant::now();
    let error = SceneryScripts::restore(Folders::default(), limits, &slow.scripts.save().unwrap()).err();
    assert_eq!(error, Some(RestoreError::TooSlow));
    assert!(start.elapsed() < Duration::from_secs(5));
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(150))]

    #[test]
    fn a_broken_saved_state_is_no_harm(changes in proptest::collection::vec((0.0..1.0_f64, 0..=255_u8), 1..5)) {
        let mut scene = Scene::new();
        scene.run(KEEPER).unwrap();
        for number in 1..6 {
            let _ = tick(&mut scene, number);
        }
        let mut saved = scene.scripts.save().unwrap();
        for (place, byte) in changes {
            let place = (place * saved.len() as f64) as usize;
            saved[place] = byte;
        }
        let limits = small(|limits| limits.restore = Duration::from_millis(300));
        if let Ok(scripts) = SceneryScripts::restore(Folders::default(), limits, &saved) {
            let mut other = Scene::new();
            other.scripts = scripts;
            let _ = other.value("return 1");
        }
    }
}

/// `cargo test --release -p rsz-script --test lua_same_everywhere -- --ignored --nocapture`
#[test]
#[ignore = "a measurement"]
fn how_long_an_hour_takes_to_come_back() {
    let mut scene = Scene::new();
    scene
        .run(&KEEPER.replace("count == 7", "false").replace("error('told')", ""))
        .unwrap();
    // ten events in every second of an hour, whose answers differ
    let start = Instant::now();
    for number in 1..36_000 {
        let _ = tick(&mut scene, number);
    }
    let ran = start.elapsed();
    let start = Instant::now();
    let saved = scene.scripts.save().unwrap();
    let wrote = start.elapsed();
    let start = Instant::now();
    SceneryScripts::restore(Folders::default(), Limits::default(), &saved).unwrap();
    println!(
        "36000 events: ran {ran:?}, saved {} bytes in {wrote:?}, restored in {:?}",
        saved.len(),
        start.elapsed()
    );
}

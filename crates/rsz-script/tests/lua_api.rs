// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_lua_sandbox.cpp
//! What a scenery script can do through `eu07`.

mod common;

use common::{Scene, assert_has, cell};
use rsz_core::VehicleId;
use rsz_script::{Folders, Limits, ScriptError};

#[test]
fn an_event_is_made_and_its_function_called_with_handles() {
    let mut scene = Scene::new();
    scene
        .run(
            "local ev = eu07.events
             made = ev.event_create('start', 5, 2, function(event, vehicle)
                ev.writelog(ev.event_getname(event) .. ' by ' .. tostring(ev.dynobj_getname(vehicle)))
                same = event == made
             end)
             ev.event_dispatch(made, nil, 1.5)",
        )
        .unwrap();
    let (call, delay) = scene.yard.queue[0];
    assert_eq!(delay, 6.5);
    let made = scene.yard.events[1].1.clone().unwrap();
    assert_eq!(
        (made.name.as_str(), made.delay, made.random_delay),
        ("start", 5.0, 2.0)
    );
    scene.scripts.call_handler(call, &mut scene.yard).unwrap();
    let with_vehicle = rsz_script::HandlerCall {
        activator: Some(VehicleId(3)),
        ..call
    };
    scene.scripts.call_handler(with_vehicle, &mut scene.yard).unwrap();
    let log: Vec<_> = scene.log().into_iter().map(|line| line.text).collect();
    assert_eq!(log, ["start by nil", "start by wagon 3"]);
    assert_eq!(scene.value("return same"), "true");
}

#[test]
fn an_event_without_a_delay_runs_before_the_script_goes_on() {
    let mut scene = Scene::new();
    scene
        .run(
            "local ev, order = eu07.events, {}
             ev.event_create('inner', 0, 0, function() order[#order + 1] = 'inner' end)
             local outer = ev.event_create('outer', 0, 0, function()
                order[#order + 1] = 'outer'
                ev.event_dispatch_n('inner', nil, 0)
                order[#order + 1] = 'after'
             end)
             ev.event_dispatch(outer)
             ev.event_create('x_onstart', 0, 0, function() order[#order + 1] = 'onstart' end)
             print(table.concat(order, ' '))",
        )
        .unwrap();
    assert_eq!(scene.log()[0].text, "outer inner after onstart");
}

#[test]
fn a_function_which_fails_is_reported_and_the_rest_goes_on() {
    let mut scene = Scene::new();
    scene
        .run(
            "local ev = eu07.events
             ev.event_create('bad', 0, 0, function() local x = nil; x.y = 1 end)
             ev.event_create('none', 0, 0)
             ev.event_dispatch_n('bad')
             ev.event_dispatch_n('none')
             print('here')
             ev.event_dispatch(ev.event_create('late', 1, 0, function() error('boom') end))",
        )
        .unwrap();
    let log = scene.log();
    assert_eq!(
        log[0].text,
        "event bad: test.lua:2: attempt to index local 'x' (a nil value)"
    );
    assert_has(&log[1].text, "event none: attempt to call a nil value");
    assert_eq!(log[2].text, "here");
    // a failure isn't a reason not to be called again
    for _ in 0..2 {
        let call = scene.yard.queue[0].0;
        let failed = ScriptError::Failed("event late: test.lua:7: boom".into());
        assert_eq!(scene.scripts.call_handler(call, &mut scene.yard), Err(failed));
    }
}

#[test]
fn an_event_which_the_scenery_refuses_is_nil() {
    let mut scene = Scene::new();
    assert_eq!(
        scene.value("return eu07.events.event_create('semafor_s1', 0, 0, print)"),
        "nil"
    );
}

#[test]
fn events_are_found_and_called() {
    let mut scene = Scene::new();
    let code = "local ev = eu07.events
        ev.event_dispatch(ev.event_find('semafor_s1'), nil, 3)
        ev.event_dispatch_n('semafor_s1', nil, 4)
        ev.event_dispatch_n('nothing', nil, 4)
        ev.event_dispatch(nil)
        return tostring(ev.event_exists('semafor_s1')) .. tostring(ev.event_exists('x')) .. tostring(ev.event_find('x'))";
    scene.run(&format!("result = (function() {code} end)()")).unwrap();
    assert_eq!(scene.errors(), ["missing event: nothing", "missing event: x"]);
    assert_eq!(scene.value("return result"), "truefalsenil");
    let called: Vec<_> = scene
        .yard
        .called
        .iter()
        .map(|(name, _, delay)| (name.as_str(), *delay))
        .collect();
    assert_eq!(called, [("semafor_s1", 3.0), ("semafor_s1", 4.0)]);
}

#[test]
fn tracks_and_circuits() {
    let mut scene = Scene::new();
    for (code, expected) in [
        ("return ev.track_isoccupied(ev.track_find('tor1'))", "true"),
        ("return ev.track_isoccupied_n('tor2')", "false"),
        ("return ev.track_isoccupied(nil)", "nil"),
        ("return ev.track_isoccupied_n('tor3')", "nil"),
        ("return ev.isolated_isoccupied(ev.isolated_find('it1'))", "true"),
        ("return ev.isolated_isoccupied_n('it2')", "false"),
        ("return ev.isolated_getlength('it1')", "312.5"),
        ("return ev.isolated_getlength('it2')", "nil"),
        ("return ev.isolated_getlength('unknown')", "nil"),
        // made when asked for, as the tracks in it may be loaded later
        (
            "return ev.isolated_isoccupied(ev.isolated_find('later'))",
            "false",
        ),
    ] {
        assert_eq!(
            scene.value(&format!("local ev = eu07.events {code}")),
            expected,
            "{code}"
        );
    }
    assert_eq!(scene.yard.circuits.len(), 3);
    scene.run("eu07.events.track_find('tor3')").unwrap();
    assert_eq!(scene.errors(), ["missing track: tor3"]);
}

#[test]
fn memory_cells() {
    let mut scene = Scene::new();
    let shown = "local c = CELL return tostring(c.str) .. ' ' .. c.num1 .. ' ' .. c.num2";
    let mut show = |cell: &str| scene.value(&shown.replace("CELL", cell));
    assert_eq!(
        show("eu07.events.memcell_read(eu07.events.memcell_find('km'))"),
        "SetVelocity 40 -1.5"
    );
    assert_eq!(show("eu07.events.memcell_read_n('km')"), "SetVelocity 40 -1.5");
    assert_eq!(show("eu07.events.memcell_read_n('gone')"), "nil 0 0");
    assert_eq!(show("eu07.events.memcell_read(nil)"), "nil 0 0");

    let mut write = |code: &str| {
        scene.run(&format!("local ev = eu07.events {code}")).unwrap();
        scene.yard.cells[1].1.clone()
    };
    let found = write("ev.memcell_update(ev.memcell_find('out'), { str = 'a', num1 = 1, num2 = '2.5' })");
    assert_eq!(found, cell("a", 1.0, 2.5));
    // what is missing is empty or 0; a number is a text too
    assert_eq!(
        write("ev.memcell_update_n('out', { str = 12 })"),
        cell("12", 0.0, 0.0)
    );
    assert_eq!(
        write("ev.memcell_update_n('out', { num2 = 3, str = true })"),
        cell("", 0.0, 3.0)
    );
    // the metatable of the script's is used, and may reach the simulation itself
    let code = "ev.memcell_update_n('out', setmetatable({}, { __index = function(_, key)
        return key == 'num1' and ev.memcell_read_n('km').num1 or nil end }))";
    assert_eq!(write(code), cell("", 40.0, 0.0));
}

#[test]
fn vehicles() {
    let mut scene = Scene::new();
    scene
        .run(
            "local ev = eu07.events
             ev.event_dispatch(ev.event_create('v', 1, 0, function(_, vehicle)
                ev.writelog(ev.train_getname(vehicle))
                ev.writelog(tostring(ev.dynobj_getnextisolated(vehicle, 0)) .. ev.dynobj_getnextisolated(vehicle, 1))
                ev.dynobj_putvalues(vehicle, { str = 'Wait_for_orders', num1 = 1 })
                ev.dynobj_putvalues(nil, { str = 'lost' })
                ev.spawn_trainset('trainset x 0 0 0 endtrainset')
                ev.dynobj_getnextisolated(vehicle, 2)
             end))",
        )
        .unwrap();
    scene.yard.queue[0].0.activator = Some(VehicleId(7));
    let error = scene.run_queue().remove(0).unwrap_err().to_string();
    assert_has(
        &error,
        "bad argument #2 to 'dynobj_getnextisolated' (0 (front) or 1 (rear) expected)",
    );
    let log: Vec<_> = scene.log().into_iter().map(|line| line.text).collect();
    assert_eq!(log, ["tlk 5310", "nilit2"]);
    assert_eq!(
        scene.yard.commands,
        [(VehicleId(7), cell("Wait_for_orders", 1.0, 0.0))]
    );
    assert_eq!(scene.yard.trainsets, ["trainset x 0 0 0 endtrainset"]);
}

#[test]
fn a_handle_is_one_for_an_object_and_good_for_its_kind_only() {
    let mut scene = Scene::new();
    scene
        .run("ev = eu07.events cell = ev.memcell_find('km') track = ev.track_find('tor1')")
        .unwrap();
    for (code, expected) in [
        ("return type(cell)", "userdata"),
        ("return rawequal(cell, ev.memcell_find('km'))", "true"),
        ("return ({ [cell] = 'here' })[ev.memcell_find('km')]", "here"),
        // both have the number 0
        ("return rawequal(cell, track)", "false"),
        ("return getmetatable(cell)", "false"),
        ("return (pcall(ev.memcell_read, track))", "false"),
        (
            "cell = nil collectgarbage() cell = ev.memcell_find('km') return ev.memcell_read(cell).num1",
            "40",
        ),
    ] {
        assert_eq!(scene.value(code), expected, "{code}");
    }
    for (code, expected) in [
        (
            "ev.memcell_read(track)",
            "bad argument #1 to 'memcell_read' (eu07.memcell expected, got userdata)",
        ),
        (
            "ev.track_isoccupied(cell)",
            "bad argument #1 to 'track_isoccupied' (eu07.track expected",
        ),
        ("ev.memcell_update(1, {})", "(eu07.memcell expected, got number)"),
        (
            "ev.memcell_update(cell, 1)",
            "bad argument #2 to 'memcell_update' (table expected, got number)",
        ),
        (
            "ev.event_dispatch(nil, cell)",
            "bad argument #2 to 'event_dispatch' (eu07.vehicle expected",
        ),
        (
            "ev.event_find()",
            "bad argument #1 to 'event_find' (string expected, got no value)",
        ),
        (
            "ev.event_find({})",
            "bad argument #1 to 'event_find' (string expected, got table)",
        ),
        (
            "ev.event_create('x', 0/0)",
            "bad argument #2 to 'event_create' (finite number expected)",
        ),
        ("ev.event_find(('x'):rep(70000))", "longer than 65536 bytes"),
        ("setmetatable(cell, {})", "table expected, got userdata"),
        ("return cell.x", "attempt to index"),
        ("cell.x = 1", "attempt to index"),
    ] {
        let error = scene.run(&format!("\n{code}\n")).unwrap_err().to_string();
        assert_has(&error, expected);
        // at the line of the script
        assert!(error.starts_with("test.lua:2: "), "{error}");
    }
}

#[test]
fn random_numbers_follow_from_the_seed_of_the_session() {
    let code = "local r = {} for i = 1, 5 do r[i] = eu07.events.random(3, -3) r[i + 5] = math.random(6) end
        return table.concat(r, ' ')";
    let first = Scene::new().value(code);
    assert_eq!(Scene::new().value(code), first);
    let numbers: Vec<f64> = first.split(' ').map(|number| number.parse().unwrap()).collect();
    assert!(numbers[..5].iter().all(|n| (-3.0..3.0).contains(n)), "{first}");
    assert!(
        numbers[5..]
            .iter()
            .all(|n| (1.0..=6.0).contains(n) && n.fract() == 0.0),
        "{first}"
    );
    let mut other = common::Scene::new();
    other.scripts = rsz_script::SceneryScripts::new(Folders::default(), Limits::default(), 6).unwrap();
    assert_ne!(other.value(code), first);
}

#[test]
fn the_log_takes_what_scripts_write_up_to_a_limit() {
    let mut scene = Scene::new();
    scene
        .run("eu07.events.writelog('a') eu07.events.writeerrorlog('b') print(1, nil, 'c')")
        .unwrap();
    let log: Vec<_> = scene
        .log()
        .into_iter()
        .map(|line| (line.level, line.text))
        .collect();
    use rsz_script::Level::{Error, Info};
    assert_eq!(
        log,
        [(Info, "a".into()), (Error, "b".into()), (Info, "1 nil c".into())]
    );
    scene
        .run("for i = 1, 1000 do print(('ż'):rep(4000)) end")
        .unwrap();
    let log = scene.log();
    assert_eq!(log.len(), rsz_script::lua::MAX_LOG_LINES + 1);
    assert_eq!(log[0].text.len(), rsz_script::lua::MAX_LOG_LINE);
    assert_has(&log.last().unwrap().text, "are dropped");
}

#[test]
fn files_of_the_scenery_are_read_and_its_data_written() {
    let root = tempfile::tempdir().unwrap();
    let scenery = root.path().join("scenery");
    std::fs::create_dir_all(scenery.join("scripts")).unwrap();
    std::fs::write(root.path().join("outside.txt"), "secret").unwrap();
    std::fs::write(scenery.join("settings.txt"), "speed=40").unwrap();
    std::fs::write(scenery.join("scripts/good.lua"), "\u{feff}ran = (ran or 0) + 1").unwrap();
    std::fs::write(
        scenery.join("fails.lua"),
        "ran = 10\nlocal x = nil\nx.field = 1\nran = 20",
    )
    .unwrap();
    // "tor_żwir" in Windows-1250
    let old = b"#!lua\neu07.events.track_find('tor_\xbfwir') eu07.events.writelog('line')";
    std::fs::write(scenery.join("old.lua"), old).unwrap();
    let folders = Folders {
        scenery: Some(scenery),
        data: Some(root.path().join("data")),
    };
    let mut scene = Scene::with(folders, Limits::default());

    for path in ["scripts/good.lua", "Scripts\\Good.lua"] {
        scene.scripts.run_file(path, &mut scene.yard).unwrap();
    }
    assert_eq!(scene.value("return ran"), "2");
    let error = scene
        .scripts
        .run_file("fails.lua", &mut scene.yard)
        .unwrap_err()
        .to_string();
    assert_has(&error, "fails.lua:3: attempt to index local 'x'");
    // it stopped at the error
    assert_eq!(scene.value("return ran"), "10");
    for path in ["../outside.txt", "missing.lua", "scripts", ""] {
        let error = scene.scripts.run_file(path, &mut scene.yard);
        assert_eq!(error, Err(ScriptError::Unreadable(path.into())));
    }
    scene.scripts.run_file("old.lua", &mut scene.yard).unwrap();
    assert_eq!(scene.log()[0].text, "missing track: tor_żwir");

    for (code, expected) in [
        ("return eu07.read_file('settings.txt')", "speed=40"),
        ("return eu07.read_file('../outside.txt')", "nil"),
        ("return eu07.read_data_file('state.txt')", "nil"),
        ("return eu07.write_file('state.txt', 'runs=' .. 1)", "true"),
        ("return eu07.read_data_file('state.txt')", "runs=1"),
        ("return eu07.read_file('state.txt')", "nil"),
        ("return eu07.read_data_file('../scenery/settings.txt')", "nil"),
        (
            "eu07.write_file('number.txt', 42) return eu07.read_data_file('number.txt')",
            "42",
        ),
        (
            "eu07.write_file('b', '\\0\\255\\r\\n') return #eu07.read_data_file('b')",
            "4",
        ),
        (
            "local ok, why = eu07.write_file('../outside.txt', 'x') return tostring(ok) .. ' ' .. why",
            "nil ../outside.txt: not a path to write to (a relative path of portable names, at most 200 bytes and 8 \
             folders deep, without '..')",
        ),
        (
            "return select(2, eu07.write_file('big', ('x'):rep(1024 * 1024) .. 'x'))",
            "big: larger than 1048576 bytes",
        ),
    ] {
        assert_eq!(scene.value(code), expected, "{code}");
    }
    assert_has(
        &scene.value("eu07.write_file('x.txt')"),
        "bad argument #2 to 'write_file'",
    );
    let mut without = Scene::new();
    assert_eq!(without.value("return eu07.read_file('settings.txt')"), "nil");
    assert_has(
        &without.value("return select(2, eu07.write_file('a', 'x'))"),
        "no folder to write to",
    );
}

#[test]
fn a_script_or_the_scripts_can_move_to_another_thread() {
    fn can_move<T: Send>(_: &T) {}
    can_move(&Scene::new().scripts);
}

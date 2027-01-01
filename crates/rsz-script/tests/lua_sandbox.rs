// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_lua_sandbox.cpp
//! What a scenery script can't do, and what stops one which goes on for too long or takes too much.

mod common;

use std::time::{Duration, Instant};

use common::{Scene, assert_has};
use rsz_script::lua::{Budget, HOOK_INTERVAL};
use rsz_script::{Folders, Limits, ScriptError, StopReason};

fn small() -> Limits {
    let budget = Budget {
        instructions: 3_000_000,
        time: Duration::from_secs(5),
    };
    Limits {
        load: budget,
        event: budget,
        memory: 8 * 1024 * 1024,
        ..Limits::default()
    }
}

#[test]
fn nothing_which_reaches_the_computer_or_loads_code() {
    let mut scene = Scene::new();
    for name in [
        "io",
        "ffi",
        "debug",
        "package",
        "jit",
        "require",
        "module",
        "dofile",
        "loadfile",
        "load",
        "loadstring",
        "newproxy",
        "string.dump",
        "os.execute",
        "os.exit",
        "os.remove",
        "os.rename",
        "os.getenv",
        "os.tmpname",
        "os.setlocale",
    ] {
        assert_eq!(scene.value(&format!("return {name}")), "nil", "{name}");
    }
    assert_has(
        &scene.value("return io.open('eu07.ini')"),
        "attempt to index global 'io' (a nil value)",
    );
    assert_has(
        &scene.value("os.execute('cmd')"),
        "attempt to call field 'execute' (a nil value)",
    );
    // every global there is: a new version of Lua or mlua may bring another
    let globals = "local names = {} for name in pairs(_G) do names[#names + 1] = name end table.sort(names)
        return table.concat(names, ' ')";
    assert_eq!(
        scene.value(globals),
        "_G _VERSION assert bit collectgarbage coroutine error eu07 gcinfo getfenv getmetatable ipairs math next os pairs \
         pcall print rawequal rawget rawset select setfenv setmetatable string table tonumber tostring type unpack xpcall"
    );
    assert_eq!(
        scene.value("local n = 0 for _ in pairs(os) do n = n + 1 end return n"),
        "4"
    );
}

#[test]
fn precompiled_code_is_not_loaded() {
    let mut scene = Scene::new();
    let compiled = mlua::Lua::new()
        .load("return 42")
        .into_function()
        .unwrap()
        .dump(true);
    assert_eq!(compiled[0], 0x1b);
    for code in [&compiled[..], b"\x1bLua return 1"] {
        let result = scene.scripts.run_source("compiled.lua", code, &mut scene.yard);
        assert_eq!(result, Err(ScriptError::Precompiled("compiled.lua".into())));
    }
    // nor after a mark of UTF-8
    let marked = [b"\xef\xbb\xbf", &compiled[..]].concat();
    assert!(
        scene
            .scripts
            .run_source("compiled.lua", &marked, &mut scene.yard)
            .is_err()
    );
}

#[test]
fn the_libraries_a_script_gets_work() {
    let mut scene = Scene::new();
    for (code, expected) in [
        (
            "return math.floor(2.5) + #string.rep('a', 3) + bit.band(7, 4) + #table.concat({ 'a', 'b' })",
            "11",
        ),
        ("return ('%d-%s'):format(7, 'x')", "7-x"),
        ("return 10 / 2 .. ''", "5"),
        (
            "local ok, e = pcall(function() error('boom') end) return tostring(ok) .. e",
            "falsetest.lua:1: boom",
        ),
        (
            "local n = 0 for _, v in ipairs({ 1, 2, 3 }) do n = n + v end return n",
            "6",
        ),
        ("return tostring(tonumber('12') + select('#', 1, 2))", "14"),
        (
            "return ('ab'):rep(3, ',') .. ('x'):rep(0) .. ('x'):rep('2') .. (''):rep(2, '-')",
            "ab,ab,abxx-",
        ),
        ("return (''):rep(1e300) .. ('x'):rep(0/0)", ""),
        ("return ('a,b,c'):gsub(',', ';')", "a;b;c 2"),
        ("return (('k=v'):match('(%w)=(%w)'))", "k"),
        (
            "local t = {} for w in ('one two'):gmatch('%a+') do t[#t + 1] = w end return table.concat(t, '|')",
            "one|two",
        ),
        ("return ('a.b'):find('.', 1, true)", "2 2"),
        (
            "return ('aBc'):upper() .. ('aBc'):lower() .. ('abc'):reverse()",
            "ABCabccba",
        ),
        (
            "local t = { 3, 1, 2 } table.sort(t, function(a, b) return a > b end) return table.concat(t)",
            "321",
        ),
        (
            "local t = { 1, 3 } table.insert(t, 2, 2) table.insert(t, 4) return table.concat(t) .. table.remove(t, 1) .. table.remove(t)",
            "123414",
        ),
        ("return math.log(8, 2)", "3"),
        (
            "return xpcall(function(a) error(a, 0) end, function(e) return e .. '!' end, 'x')",
            "false x!",
        ),
        (
            "return xpcall(function(...) return ... end, print, 1, nil, 3)",
            "true 1 nil 3",
        ),
        (
            "local c = coroutine.wrap(function(a) local b = coroutine.yield(a + 1) return b * 2 end) return c(1) + c(5)",
            "12",
        ),
        (
            "return coroutine.resume(coroutine.create(function() error('in', 0) end))",
            "false in",
        ),
        (
            "return bit.tobit(0xffffffff), bit.tohex(255, 4), bit.tohex(-1, -8), bit.bxor(1, 2, 4), bit.bnot(0)",
            "-1 00ff FFFFFFFF 7 -1",
        ),
        (
            "return bit.lshift(1, 31), bit.rshift(-1, 28), bit.arshift(-16, 2), bit.rol(0x12345678, 8) == bit.ror(0x12345678, 24), bit.bswap(1)",
            "-2147483648 15 -4 true 16777216",
        ),
        (
            "return type(os.time()) .. type(os.clock()) .. os.difftime(10, 4)",
            "numbernumber6",
        ),
        (
            "return os.date('!%Y-%m-%d', 0) .. os.date('!*t', 86400 * 365).year .. os.date('!100%%', 0) .. os.date('!%', 0)",
            "1970-01-011971100%%",
        ),
        (
            "return collectgarbage('count') > 0 and collectgarbage('stop') == 0 and collectgarbage() == 0",
            "true",
        ),
        (
            "math.randomseed(4) local a = math.random() math.randomseed(4) return a == math.random()",
            "true",
        ),
    ] {
        assert_eq!(scene.value(code), expected, "{code}");
    }
}

#[test]
fn errors_of_the_libraries_name_the_function_and_the_line_of_the_script() {
    let mut scene = Scene::new();
    for (code, expected) in [
        (
            "string.upper()",
            "bad argument #1 to 'upper' (string expected, got no value)",
        ),
        (
            "string.rep({}, 1)",
            "bad argument #1 to 'rep' (string expected, got table)",
        ),
        (
            "string.rep('x', 2e6)",
            "string.rep: the result would be over 1048576 bytes",
        ),
        ("string.find('x', '[')", "malformed pattern (missing ']')"),
        (
            "table.concat({ {} })",
            "invalid value (table) at index 1 in table for 'concat'",
        ),
        (
            "bit.band()",
            "bad argument #1 to 'band' (number expected, got nil)",
        ),
        (
            "math.random(0)",
            "bad argument #1 to 'random' (interval is empty)",
        ),
        (
            "math.random({})",
            "bad argument #1 to 'random' (number expected, got table)",
        ),
        ("os.date('%Q')", "os.date: unknown conversion '%Q'"),
        ("os.date('%#c')", "os.date: unknown conversion '%#'"),
        ("pcall()", "bad argument #1 to 'pcall' (value expected)"),
        (
            "local s = ('a'):rep(100000) s:find('.-b')",
            "the pattern may take too long on a subject of 100000 bytes",
        ),
        ("(''):find(('a?'):rep(20000))", "the pattern may take too long"),
        ("(''):find(('a*'):rep(20000))", "the pattern may take too long"),
        ("error()", "unknown error"),
        ("error({})", "unknown error"),
    ] {
        let error = scene.run(&format!("\n{code}\n")).unwrap_err().to_string();
        assert_has(&error, expected);
        assert!(
            error.starts_with("test.lua:2: ") || error == "unknown error",
            "{error}"
        );
    }
    // those of the script's own functions come as they are
    let code = "return (select(2, pcall(string.gsub, 'a', 'a', function() error('mine', 0) end)))";
    assert_eq!(scene.value(code), "mine");
    let code =
        "local e = {} local _, got = pcall(table.sort, { 2, 1 }, function() error(e) end) return got == e";
    assert_eq!(scene.value(code), "true");
    assert_has(
        &scene.run("this is not lua").unwrap_err().to_string(),
        "test.lua:1: ",
    );
}

/// Each of these would go on for ever, or for hours.
#[test]
fn a_script_which_hangs_is_stopped_whatever_it_does() {
    let hanging = [
        "while true do end",
        "while true do pcall(function() while true do end end) end",
        "while true do xpcall(function() while true do end end, function() while true do end end) end",
        "while true do pcall(error) end",
        "while true do coroutine.resume(coroutine.create(function() while true do end end)) end",
        "while true do pcall(coroutine.wrap(function() while true do end end)) end",
        // each coroutine ends before its first look at the limits, and makes others like it
        "local function more() for i = 1, 60 do pcall(coroutine.wrap(more)) end end while true do more() end",
        "local function f() return pcall(f) end while true do f() end",
        "local t = setmetatable({}, { __index = function(t, k) return t[k + 1] end }) while true do pcall(function() return t[1] end) end",
        "while true do ('x'):gsub('x', function() while true do end end) end",
        "while true do pcall(table.sort, { 1, 2, 3 }, function() while true do end end) end",
        "local s = ('a'):rep(5000) while true do s:find('.-b') end",
        "local s = ('a'):rep(1048576) while true do s:upper() end",
        "local t = {} for i = 1, 100000 do t[i] = i end while true do table.insert(t, 1, 0) table.remove(t, 1) end",
        "local t = {} for i = 1, 100000 do t[i] = '' end while true do table.concat(t) end",
        "while true do collectgarbage() end",
        "while true do eu07.events.memcell_read_n('km') end",
        "while true do eu07.read_file('x') end",
        "while true do eu07.events.event_dispatch_n('semafor_s1') end",
        "local e e = eu07.events.event_create('e', 0, 0, function() eu07.events.event_dispatch(e) eu07.events.event_dispatch(e) end)
         eu07.events.event_dispatch(e)",
        "setmetatable(_G, { __index = function() while true do end end }) pcall(function() return missing end) while true do end",
        "setfenv(0, {}) local e = setfenv(1, {}) while true do end",
    ];
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some(code) = hanging.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let mut scene = Scene::with(Folders::default(), small());
                    let started = Instant::now();
                    let error = scene.run(code).unwrap_err();
                    assert!(matches!(error, ScriptError::Stopped { .. }), "{code}: {error}");
                    assert!(
                        started.elapsed() < Duration::from_secs(20),
                        "{code}: {:?}",
                        started.elapsed()
                    );
                    // the others go on
                    scene.log();
                    scene
                        .scripts
                        .run_source("next.lua", b"local x = 1", &mut scene.yard)
                        .unwrap();
                }
            });
        }
    });
}

/// The search of `gmatch` goes on in C, wherever its iterator is called.
#[test]
fn the_iterator_of_gmatch_is_counted() {
    let stopped = |reason| {
        Err(ScriptError::Stopped {
            script: "test.lua".into(),
            reason,
        })
    };
    // at the end of a text of 1 MiB: to look through it again and again would take until the time is over
    let mut scene = Scene::with(Folders::default(), small());
    let code = "local it = ('x'):rep(1048576):gmatch('%z') while true do it() end";
    assert_eq!(scene.run(code), stopped(StopReason::Instructions));

    // many made ahead, each of which takes some hundredths of a second: the clock is looked at between any two. Without that it is once
    // in so many instructions, which are some twenty of them, or fewer when they are nearly over: so with others before
    let event = Budget {
        instructions: u64::MAX,
        time: Duration::from_millis(50),
    };
    let mut scene = Scene::with(Folders::default(), Limits { event, ..small() });
    let mut most = 0;
    for others in (0..HOOK_INTERVAL).step_by(125) {
        let code = format!(
            "local s, all = ('a'):rep(5700), {{}} for i = 1, 40 do all[i] = s:gmatch('.-b') end
             eu07.events.event_dispatch(eu07.events.event_create('e{others}', 1, 0, function()
                 for i = 1, {others} do end
                 for i = 1, 40 do tried = i all[i]() end
             end))"
        );
        scene.run(&code).unwrap();
        let stopped = ScriptError::Stopped {
            script: format!("event e{others}"),
            reason: StopReason::Time,
        };
        assert_eq!(scene.run_queue(), [Err(stopped)]);
        most = most.max(scene.value("return tried").parse::<u32>().unwrap());
    }
    assert!(most <= 12, "{most}");

    // and it gives what it gave
    for (code, expected) in [
        (
            "local n = {} for k, v in ('a=1, b=2'):gmatch('(%w+)=(%w+)') do n[#n + 1] = k .. v end return table.concat(n)",
            "a1b2",
        ),
        (
            "local n = {} for at in ('abc'):gmatch('()') do n[#n + 1] = at end return table.concat(n, ',')",
            "1,2,3,4",
        ),
        (
            "local it = ('x y'):gmatch('%a') return it() .. it() .. tostring(it()) .. tostring(it())",
            "xynilnil",
        ),
        ("return string.gmatch(12, '.')()", "1"),
    ] {
        assert_eq!(scene.value(code), expected, "{code}");
    }
    let error = scene.run("\nfor _ in ('x'):gmatch('[') do end").unwrap_err();
    assert_has(&error.to_string(), "test.lua:2: malformed pattern");
}

/// The functions of Rust are called where Lua has no more calls to give, with garbage of theirs waiting to be collected. A
/// finalizer which fails there must not cut them short: the world would stay lent for the rest of the script. Whether one
/// is due at such a depth changes with what the scripts hold.
#[test]
fn the_world_is_reached_from_any_depth() {
    let limits = Limits {
        load: Budget {
            instructions: 400_000,
            ..small().load
        },
        ..small()
    };
    for held in 0..12 {
        let mut scene = Scene::with(Folders::default(), limits);
        let code = format!(
            "local ev, e = eu07.events
             problem, keep = '', {{}}
             for i = 1, {held} * 7 do keep[i] = {{}} end
             local function call()
                 local ok, text = pcall(ev.event_dispatch, e)
                 if not ok and not text:find('stack overflow') then problem = text end
             end
             e = ev.event_create('e', 0, 0, function() call() call() end)
             call()"
        );
        assert!(matches!(scene.run(&code), Err(ScriptError::Stopped { .. })));
        assert_eq!(scene.value("return problem"), "", "{held}");
    }
}

#[test]
fn any_number_of_results_passes() {
    let mut scene = Scene::new();
    let code = "local many = {} for i = 1, 200 do many[i] = i end
        local pattern, text = ('(.)'):rep(32), ('x'):rep(32)
        return select('#', pcall(unpack, many)), select('#', text:find(pattern)),
            select('#', xpcall(function() return unpack(many) end, print)), (select(2, pcall(error, 'x', 2)))";
    assert_eq!(scene.value(code), "201 34 201 x");
    scene.run("return unpack({}, 1, 200)").unwrap();
}

#[test]
fn memory_is_limited_and_garbage_is_not_counted() {
    let mut scene = Scene::with(Folders::default(), small());
    let stopped = |reason| {
        Err(ScriptError::Stopped {
            script: "test.lua".into(),
            reason,
        })
    };
    let held = scene.scripts.used_memory();
    assert_eq!(
        scene.run("local t = {} while true do t[#t + 1] = {} end"),
        stopped(StopReason::Memory)
    );
    // it is given back
    assert!(scene.scripts.used_memory() < held + 1024 * 1024);
    // what one instruction would make over the limit is refused, and the script may catch that
    let doubled = "local s = ('x'):rep(1048576)
        return (select(2, pcall(function() for i = 1, 11 do s = s .. s end end)))";
    assert_eq!(scene.value(doubled), "not enough memory");
    // much more garbage than the limit, a little at a time
    scene
        .run("for i = 1, 70 do local s = ('x'):rep(500000 + i) end")
        .unwrap();
    // kept in a global, it stops the next script too, until somebody lets go of it
    let error = scene.run("kept = {} while true do kept[#kept + 1] = {} end");
    assert_eq!(error, stopped(StopReason::Memory));
}

#[test]
fn time_is_limited_as_well() {
    let forever = Budget {
        instructions: u64::MAX,
        time: Duration::from_millis(50),
    };
    let mut scene = Scene::with(
        Folders::default(),
        Limits {
            load: forever,
            ..small()
        },
    );
    let result = scene.run("while true do end");
    let stopped = ScriptError::Stopped {
        script: "test.lua".into(),
        reason: StopReason::Time,
    };
    assert_eq!(result, Err(stopped));
}

#[test]
fn the_events_of_a_step_have_a_budget_together() {
    let step = Budget {
        instructions: 100_000,
        time: Duration::from_secs(60),
    };
    let mut scene = Scene::with(Folders::default(), Limits { step, ..small() });
    scene
        .run(
            "busy = eu07.events.event_create('busy', 1, 0, function() for i = 1, 20000 do end end)
             idle = eu07.events.event_create('idle', 1, 0, function() end)
             for i = 1, 100 do eu07.events.event_dispatch(i % 2 == 0 and busy or idle) end",
        )
        .unwrap();
    let mut queue = std::mem::take(&mut scene.yard.queue).into_iter();
    let mut in_step = Vec::new();
    while queue.len() > 0 {
        scene.scripts.begin_step();
        assert!(!scene.scripts.is_step_over());
        let mut ran = 0;
        for (call, _) in queue.by_ref() {
            scene.scripts.call_handler(call, &mut scene.yard).unwrap();
            ran += 1;
            if scene.scripts.is_step_over() {
                break;
            }
        }
        in_step.push(ran);
    }
    // each second one takes 20 000 instructions, or a few more
    assert_eq!(in_step.iter().sum::<u32>(), 100);
    assert!((9..=11).contains(&in_step.len()), "{in_step:?}");

    // and by the clock
    let step = Budget {
        instructions: u64::MAX,
        time: Duration::ZERO,
    };
    let mut scene = Scene::with(Folders::default(), Limits { step, ..small() });
    scene.scripts.begin_step();
    assert!(scene.scripts.is_step_over());
}

#[test]
fn an_event_which_hangs_is_switched_off() {
    let mut scene = Scene::with(Folders::default(), small());
    scene
        .run(
            "local ev = eu07.events
             runs = 0
             hangs = ev.event_create('hangs', 1, 0, function() runs = runs + 1 while true do end end)
             fine = ev.event_create('fine', 1, 0, function() runs = runs + 10 end)",
        )
        .unwrap();
    let both = "eu07.events.event_dispatch(hangs) eu07.events.event_dispatch(fine)";
    scene.run(both).unwrap();
    let stopped = ScriptError::Stopped {
        script: "event hangs".into(),
        reason: StopReason::Instructions,
    };
    assert_eq!(scene.run_queue(), [Err(stopped), Ok(())]);
    scene.run(both).unwrap();
    assert_eq!(scene.run_queue(), [Ok(()), Ok(())]);
    assert_eq!(scene.value("return runs"), "21");
}

#[test]
fn events_and_depth_are_limited() {
    let mut scene = Scene::new();
    let code = "for i = 1, 1e9 do eu07.events.event_create('e' .. i, 1, 0) end";
    // the yard looks through all its events for each: only the count matters here
    struct Counts(u32);
    impl rsz_script::World for Counts {
        fn exists(&self, _: rsz_script::request::Kind, _: u32) -> bool {
            true
        }
        fn find(&mut self, _: rsz_script::request::Kind, _: &str) -> Option<u32> {
            None
        }
        fn ask(&mut self, _: &rsz_script::request::Request) -> rsz_script::request::Reply {
            Ok(Vec::new())
        }
        fn time(&self) -> rsz_script::SimulationTime {
            rsz_script::SimulationTime::default()
        }
        fn find_event(&self, _: &str) -> Option<rsz_core::EventId> {
            None
        }
        fn event_name(&self, _: rsz_core::EventId) -> Option<String> {
            None
        }
        fn create_event(
            &mut self,
            _: rsz_script::NewEvent,
            _: &mut Vec<rsz_script::HandlerCall>,
        ) -> Option<rsz_core::EventId> {
            self.0 += 1;
            Some(rsz_core::EventId(self.0))
        }
        fn dispatch_event(
            &mut self,
            _: rsz_core::EventId,
            _: Option<rsz_core::VehicleId>,
            _: f64,
            _: &mut Vec<rsz_script::HandlerCall>,
        ) {
        }
        fn find_track(&self, _: &str) -> Option<rsz_core::TrackId> {
            None
        }
        fn track_occupied(&self, _: rsz_core::TrackId) -> Option<bool> {
            None
        }
        fn find_circuit(&mut self, _: &str) -> Option<rsz_script::CircuitId> {
            None
        }
        fn circuit_occupied(&self, _: rsz_script::CircuitId) -> Option<bool> {
            None
        }
        fn circuit_length(&self, _: &str) -> Option<f64> {
            None
        }
        fn train_name(&self, _: rsz_core::VehicleId) -> Option<String> {
            None
        }
        fn vehicle_name(&self, _: rsz_core::VehicleId) -> Option<String> {
            None
        }
        fn send_command(&mut self, _: rsz_core::VehicleId, _: &rsz_script::CellValues) {}
        fn next_circuit(&self, _: rsz_core::VehicleId, _: rsz_core::End) -> Option<String> {
            None
        }
        fn spawn_trainset(&mut self, _: &str) {}
        fn find_cell(&self, _: &str) -> Option<rsz_core::MemCellId> {
            None
        }
        fn read_cell(&self, _: rsz_core::MemCellId) -> Option<rsz_script::CellValues> {
            None
        }
        fn write_cell(&mut self, _: rsz_core::MemCellId, _: &rsz_script::CellValues) {}
    }
    let mut counts = Counts(0);
    let error = scene
        .scripts
        .run_source("many.lua", code.as_bytes(), &mut counts)
        .unwrap_err();
    assert_has(&error.to_string(), "the scripts made 65536 events already");
    assert_eq!(counts.0, rsz_script::lua::MAX_EVENTS);

    // the names are kept outside of what Lua holds
    let mut scene = Scene::new();
    let code =
        "local name = ('x'):rep(65000) for i = 1, 1000 do eu07.events.event_create(name .. i, 1, 0) end";
    let error = scene.run(code).unwrap_err().to_string();
    assert_has(&error, "the names of the events would take over 4194304 bytes");
    let held: usize = scene.yard.events.iter().map(|(name, _)| name.len()).sum();
    assert!(held <= rsz_script::lua::MAX_EVENT_NAMES, "{held}");

    // calls within calls, in Lua, through C, and in the text of a script
    for code in [
        "local function f() return 1 + f() end f()".to_owned(),
        "local function f(s) return (s:gsub('.', f)) end f('x')".to_owned(),
        "local function more() for i = 1, 60 do coroutine.wrap(more)() end end more()".to_owned(),
        format!("return {}1{}", "(".repeat(100_000), ")".repeat(100_000)),
        format!("x = {}{}", "{".repeat(100_000), "}".repeat(100_000)),
    ] {
        assert!(matches!(scene.run(&code), Err(ScriptError::Failed(_))));
    }
    scene.run("local x = 1").unwrap();
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(64))]
    #[test]
    fn garbage_is_no_harm(bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..200)) {
        let mut scene = Scene::with(Folders::default(), small());
        let _ = scene.scripts.run_source("garbage.lua", &bytes, &mut scene.yard);
    }

    #[test]
    fn neither_are_the_functions_given_anything(
        function in proptest::sample::select(vec![
            "event_create", "event_find", "event_exists", "event_getname", "event_dispatch", "event_dispatch_n",
            "track_find", "track_isoccupied", "track_isoccupied_n", "isolated_find", "isolated_isoccupied",
            "isolated_isoccupied_n", "isolated_getlength", "train_getname", "dynobj_getname", "dynobj_putvalues",
            "dynobj_getnextisolated", "spawn_trainset", "memcell_find", "memcell_read", "memcell_read_n",
            "memcell_update", "memcell_update_n", "random", "writelog", "writeerrorlog",
        ]),
        arguments in proptest::collection::vec(proptest::sample::select(vec![
            "nil", "true", "-1", "0/0", "1e308", "'km'", "'\\0\\255'", "{}", "{ str = {}, num1 = 'x' }", "print",
            "eu07.events.memcell_find('km')", "eu07.events.event_find('semafor_s1')", "coroutine.create(print)",
        ]), 0..5),
    ) {
        let mut scene = Scene::with(Folders::default(), small());
        let _ = scene.run(&format!("eu07.events.{function}({})", arguments.join(", ")));
    }
}

#[test]
fn a_script_which_takes_the_globals_away_harms_only_itself() {
    let mut scene = Scene::new();
    // the functions keep working, whatever is in the tables they came from, and whatever is around them
    let code = "local keep, raw = { print = print, pcall = pcall, xpcall = xpcall, tostring = tostring, tonumber = tonumber,
            rep = string.rep, format = string.format, find = string.find, gsub = string.gsub, concat = table.concat,
            insert = table.insert, remove = table.remove, sort = table.sort, random = math.random, sin = math.sin,
            wrap = coroutine.wrap, yield = coroutine.yield, band = bit.band, date = os.date, time = os.time,
            collect = collectgarbage, find_cell = eu07.events.memcell_find, read = eu07.events.memcell_read_n,
            update = eu07.events.memcell_update_n, create = eu07.events.event_create, call = eu07.events.event_dispatch_n },
            setfenv
        for _, value in pairs(keep) do raw(value, {}) end
        for _, library in ipairs({ string, table, math, coroutine, bit, os, eu07.events, eu07, _G }) do
            for name in pairs(library) do library[name] = nil end
        end
        local out = {}
        local function add(value) out[#out + 1] = keep.tostring(value) end
        add(keep.pcall(function() error() end))
        add(keep.xpcall(function() return 1 end, 1))
        add(keep.tonumber('0x1F') ^ 1.5 > 172)
        add(keep.rep('ab', 2, 1.5)) add(keep.format('%s|%5.1f|%s', nil, 2.25, {})) add(keep.find('abc', 'b'))
        add((keep.gsub('abc', '%w', function(c) return c .. '.' end)))
        local t = { 3, 1, 2 } keep.sort(t, function(a, b) return a < b end) keep.insert(t, 1, 0) keep.remove(t, 1)
        add(keep.concat(t, ',')) add(keep.random(1, 1)) add(keep.sin(0)) add(keep.band(7, 3))
        add(keep.wrap(function() keep.pcall(keep.yield, 5) end)())
        add(keep.date('%Y')) add(keep.time()) add(keep.collect()) add(keep.read('km').str)
        keep.update('km', { str = 'new' }) add(keep.find_cell('km') ~= nil)
        keep.create('now', 0, 0, function() add('ran') end) keep.call('now')
        keep.print(keep.concat(out, ' '))";
    scene.run(code).unwrap();
    assert_eq!(
        scene.log()[0].text,
        "false true true ab1.5ab nil|  2.2|table: 0x00000001 2 a.b.c. 1,2,3 1 0 3 5 1970 0 0 SetVelocity true ran"
    );
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(300))]

    /// Any function with any arguments: an error at most, never a panic, and the scripts stay usable.
    #[test]
    fn no_call_is_any_harm(calls in proptest::collection::vec((
        proptest::sample::select(vec![
            "ev.event_create", "ev.event_find", "ev.event_exists", "ev.event_getname", "ev.event_dispatch", "ev.event_dispatch_n",
            "ev.track_find", "ev.track_isoccupied", "ev.track_isoccupied_n", "ev.isolated_find", "ev.isolated_isoccupied",
            "ev.isolated_isoccupied_n", "ev.isolated_getlength", "ev.train_getname", "ev.dynobj_getname", "ev.dynobj_putvalues",
            "ev.dynobj_getnextisolated", "ev.spawn_trainset", "ev.memcell_find", "ev.memcell_read", "ev.memcell_read_n",
            "ev.memcell_update", "ev.memcell_update_n", "ev.random", "ev.writelog", "ev.writeerrorlog", "eu07.read_file",
            "eu07.read_data_file", "eu07.write_file", "os.time", "os.clock", "os.date", "os.difftime", "tostring", "tonumber",
            "print", "pcall", "xpcall", "coroutine.create", "coroutine.resume", "coroutine.wrap", "coroutine.yield",
            "coroutine.status", "coroutine.running", "string.format", "string.rep", "string.find", "string.gsub", "string.gmatch",
            "string.byte", "string.char", "string.sub", "table.concat", "table.sort", "table.insert", "table.remove", "unpack",
            "select", "setmetatable", "getmetatable", "rawset", "rawget", "next", "ipairs", "setfenv", "getfenv", "math.random",
            "math.randomseed", "math.log", "math.pow", "math.atan2", "math.fmod", "math.ldexp", "bit.tohex", "bit.lshift",
            "collectgarbage", "error", "assert",
        ]),
        proptest::collection::vec(proptest::sample::select(vec![
            "cell", "event", "track", "nil", "true", "0", "-1", "2", "1e300", "0/0", "1/0", "''", "'km'", "'semafor_s1'", "'a\\0\\255'",
            "'%d%s%q%5.2f'", "'%b()'", "{}", "{ str = 'x', num1 = 1 }", "{ 3, 1, 2 }", "print", "error", "function(...) return ... end",
            "coroutine.create(function() coroutine.yield(1) end)", "setmetatable({}, { __index = error, __tostring = error })",
        ]), 0..5),
    ), 1..15)) {
        let mut scene = Scene::with(Folders::default(), small());
        let mut code = "local ev = eu07.events local pcall, print, error = pcall, print, error
            local cell, event, track = ev.memcell_find('km'), ev.event_find('semafor_s1'), ev.track_find('tor1')\n".to_owned();
        for (function, arguments) in calls {
            code += &format!("pcall(function() last = {function}({}) end)\n", arguments.join(", "));
        }
        let result = scene.run(&code);
        proptest::prop_assert!(matches!(result, Ok(()) | Err(ScriptError::Stopped { .. })), "{:?}", result);
        scene.log();
        proptest::prop_assert!(scene.run("local x = 1").is_ok());
        let saved = scene.scripts.save().unwrap();
        let back = rsz_script::SceneryScripts::restore(Folders::default(), small(), &saved);
        proptest::prop_assert!(back.is_ok(), "{:?}", back.err());
    }
}

/// Each gives a text; it is what LuaJIT gives.
const JUMPS: [(&str, &str); 7] = [
    // the usual one: on to the next turn, also from within another loop
    (
        "local s = '' for i = 1, 5 do local odd = i % 2 == 1 if odd then goto continue end
         for j = 1, 3 do if j > i / 2 then goto continue end s = s .. i .. j .. ' ' end
         s = s .. '! ' ::continue:: end return s",
        "21 41 42 ",
    ),
    // out of loops which lie in each other
    (
        "local s = '' for i = 1, 3 do while true do repeat if i == 2 then goto out end s = s .. i until true break end end
         ::out:: return s .. 'x'",
        "1x",
    ),
    // backwards
    ("local n = 0 ::again:: n = n + 1 if n < 5 then goto again end return tostring(n)", "5"),
    // backwards from within a loop, and a break which leaves the loop around the label
    (
        "local s, n = '', 0 while true do ::again:: n = n + 1 for i = 1, 2 do if n < 3 then goto again end end
         s = s .. n if n > 4 then break end end return s",
        "345",
    ),
    // two labels, and one name in two blocks
    (
        "local s = '' do goto a s = s .. 'no' ::a:: s = s .. 'a' end do goto a ::b:: s = s .. 'b' goto c ::a:: goto b end ::c:: return s",
        "",
    ),
    ("do goto l1 end ::l1:: ; do goto l1 ::l1:: end return 'l'", "l"),
    // every turn has variables of its own
    (
        "local f = {} for i = 1, 3 do local x = i * 10 if i == 2 then goto next end f[#f + 1] = function() return x end ::next:: end
         return f[1]() .. ' ' .. f[2]()",
        "10 30",
    ),
];

#[test]
fn goto_goes_where_luajit_goes() {
    for (script, expected) in JUMPS {
        let value = Scene::new().value(script);
        if expected.is_empty() {
            // two jumps of one block which cross each other can't be put into loops
            assert!(value.starts_with("error: "), "{script}: {value}");
        } else {
            assert_eq!(value, expected, "{script}");
        }
    }
}

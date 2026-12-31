// SPDX-License-Identifier: MPL-2.0
//! The functions which ask the simulation: what they ask for, what they refuse, and the launchers with their functions. What the simulation does
//! about it is tested in `rsz-sim`, with the examples of `docs/SCENERY-LUA.md`.

mod common;

use common::{Scene, assert_has, cell};
use rsz_core::glam::DVec3;
use rsz_core::{InstanceId, MemCellId, TrackId, VehicleId};
use rsz_script::request::{
    CellCheck, Kind, Launcher, Playing, Request, SomeValues, Told, Trigger, Watch, When,
};
use rsz_script::{Cause, Folders, HandlerCall, HandlerId, LauncherId, Limits, SceneryScripts};

/// What the code asked the simulation for.
fn asked(code: &str) -> Vec<Request> {
    let mut scene = Scene::new();
    scene.run(code).expect(code);
    scene.yard.asked
}

/// Its launcher goes off.
fn go_off(scene: &mut Scene, launcher: u32, by: Option<VehicleId>) {
    let call = HandlerCall {
        handler: HandlerId(launcher),
        by: Cause::Launcher(LauncherId(launcher)),
        activator: by,
    };
    scene
        .scripts
        .call_handler(call, &mut scene.yard)
        .expect("it works");
}

#[test]
fn an_object_goes_by_its_name_or_its_handle() {
    // the models and vehicles of the yard have their numbers for their names
    let show = |model, visible| Request::Show(Kind::Model, model, visible);
    let code = "eu07.model.show('no 3', false)
        eu07.model.show(eu07.model.find('no 4'), true)";
    assert_eq!(asked(code), [show(3, false), show(4, true)]);
    assert_eq!(
        asked("eu07.track.set_limit('tor2', 50)"),
        [Request::TrackSetLimit(TrackId(1), 50.0)]
    );

    let mut scene = Scene::new();
    for (code, problem) in [
        ("eu07.model.show('gate', true)", "there is no model \"gate\""),
        ("eu07.model.show(eu07.track.find('tor1'), true)", "model"),
        ("eu07.model.show(nil, true)", "model"),
        ("eu07.model.show('no 3', 1)", "boolean"),
        ("eu07.track.set_limit('tor1', 0/0)", "finite"),
        ("eu07.model.skin('no 1', 5)", "1 to 4"),
        ("eu07.track.set_friction(0)", "more than 0"),
        ("eu07.sound.radio('no 1', 0)", "channel"),
        (
            "eu07.line.disconnector('a', 'shut')",
            "\"closed\", \"open\" or \"earthed\"",
        ),
        (
            "eu07.driver.seat('no 1', 'middle')",
            "\"front\", \"rear\" or \"none\"",
        ),
        ("eu07.model.set_lights('no 1', 3)", "table"),
        ("eu07.cell.set('km', { value1 = 'x' })", "'value1'"),
        ("eu07.exists('tor1')", "handle"),
    ] {
        let error = scene.run(code).expect_err(code).to_string();
        assert_has(&error, problem);
        // the line of the script, which may catch it
        assert_has(&error, "test.lua:1:");
        assert_eq!(
            scene.value(&format!("return (pcall(function() {code} end))")),
            "false"
        );
    }
    assert!(scene.yard.asked.is_empty(), "{:?}", scene.yard.asked);
}

#[test]
fn cells_keep_what_is_not_given() {
    let some = |text: Option<&str>, values| SomeValues {
        text: text.map(str::to_owned),
        values,
    };
    let km = MemCellId(0);
    assert_eq!(
        asked(
            "eu07.cell.set('km', { value2 = 3 })
             eu07.cell.add('km', { text = 'a', value1 = 1 })
             eu07.cell.copy('km', 'out')
             eu07.cell.copy('km', 'out', { text = true, value2 = true })"
        ),
        [
            Request::CellUpdate(km, some(None, [None, Some(3.0)])),
            Request::CellAdd(km, some(Some("a"), [Some(1.0), None])),
            Request::CellUpdate(MemCellId(1), some(Some("SetVelocity"), [Some(40.0), Some(-1.5)])),
            Request::CellUpdate(MemCellId(1), some(Some("SetVelocity"), [None, Some(-1.5)])),
        ]
    );
}

#[test]
fn what_is_left_out_has_a_usual_value() {
    let gate = InstanceId(3);
    let order = |text: &str, values: [f64; 2], place| {
        Request::Order(VehicleId(1), cell(text, values[0], values[1]), place)
    };
    assert_eq!(
        asked(
            "eu07.model.turn('no 3', 'Arm', 0, 90, 0)
             eu07.model.play('no 3', 'Open')
             eu07.sound.play('no 3')
             eu07.driver.order('no 1', 'Shunt')
             eu07.driver.order('no 1', 'SetVelocity', 40, 0, 1, 2, 3)"
        ),
        [
            Request::ModelTurn(gate, "arm".into(), [0.0, 90.0, 0.0, 0.0]),
            // the names of the clips are those of the file
            Request::ModelPlay(gate, "Open".into(), 1.0),
            Request::Sound(rsz_script::world::SoundId(3), Playing::Once),
            order("Shunt", [0.0, 0.0], None),
            order("SetVelocity", [40.0, 0.0], Some(DVec3::new(1.0, 2.0, 3.0))),
        ]
    );
}

#[test]
fn a_launcher_is_described_by_a_table() {
    let launchers = |code: &str| {
        let mut scene = Scene::new();
        scene.run(code).expect(code);
        let made = scene.yard.launchers.into_iter();
        made.map(|(watch, _)| match watch {
            Watch::Launcher(launcher) => launcher,
            watch => panic!("{watch:?}"),
        })
        .collect::<Vec<_>>()
    };
    let plain = Launcher {
        place: None,
        trigger: None,
        when: When::Never,
        check: None,
        by_train: false,
    };
    assert_eq!(
        launchers(
            "local function f() end
             eu07.launch.add({ key = 'K' }, f)
             eu07.launch.add({ x = 1, y = 2, z = 3, radius = 50, radio = 3, by_train = true }, f)
             eu07.launch.add({ every = 5, cell = 'km', text = 'go', value2 = 1 }, f)
             eu07.launch.at(7, 30, f)"
        ),
        [
            Launcher {
                trigger: Some(Trigger::Key('K')),
                ..plain.clone()
            },
            Launcher {
                place: Some((DVec3::new(1.0, 2.0, 3.0), 50.0)),
                trigger: Some(Trigger::Radio(3)),
                by_train: true,
                ..plain.clone()
            },
            Launcher {
                when: When::Every(5.0),
                check: Some(CellCheck {
                    cell: MemCellId(0),
                    equals: SomeValues {
                        text: Some("go".into()),
                        values: [None, Some(1.0)],
                    },
                }),
                ..plain.clone()
            },
            Launcher {
                when: When::At { hour: 7, minute: 30 },
                ..plain
            },
        ]
    );
    let mut scene = Scene::new();
    for (table, problem) in [
        ("{}", "nothing sets it off"),
        ("{ once = true, every = 2 }", "one of"),
        ("{ key = 'ab' }", "one character"),
        ("{ key = 'a', radio = 1 }", "either 'key'"),
        ("{ radio = 2 }", "1 or 3"),
        ("{ once = true, x = 1, y = 2, z = 3 }", "'radius'"),
        ("{ every = 0 }", "more than 0"),
        ("{ once = true, cell = 'nothing' }", "no memory cell"),
        ("{ hour = 25 }", "bad argument #1"),
    ] {
        let code = format!("eu07.launch.add({table}, function() end)");
        assert_has(&scene.run(&code).expect_err(table).to_string(), problem);
    }
    let error = scene
        .run("eu07.launch.every(1)")
        .expect_err("no function")
        .to_string();
    assert_has(&error, "function expected");
    assert!(scene.yard.launchers.is_empty());
}

#[test]
fn a_launcher_calls_its_function_until_it_is_stopped() {
    let mut scene = Scene::new();
    scene
        .run(
            "again = eu07.launch.every(1, function(launcher, vehicle)
                print(launcher == again, vehicle and eu07.events.dynobj_getname(vehicle))
             end)
             once = eu07.launch.after(2, function() print('once') end)",
        )
        .expect("it works");
    let [again, once] = [0, 1].map(|index: usize| scene.yard.launchers[index].1);
    assert_ne!(again, once);
    go_off(&mut scene, again, None);
    go_off(&mut scene, again, Some(VehicleId(3)));
    go_off(&mut scene, once, None);

    let text: Vec<_> = scene.log().into_iter().map(|line| line.text).collect();
    assert_eq!(text, ["true nil", "true wagon 3", "once"]);

    // the same goes on out of a saved state
    let saved = scene.scripts.save().expect("it can be saved");
    let scripts = SceneryScripts::restore(Folders::default(), Limits::default(), &saved);
    scene.scripts = scripts.expect("and brought back");
    go_off(&mut scene, again, None);
    let text: Vec<_> = scene.log().into_iter().map(|line| line.text).collect();
    assert_eq!(text, ["true nil"]);

    assert_eq!(
        scene.value("eu07.launch.stop(again) return eu07.exists(again)"),
        "false"
    );
    assert!(scene.yard.asked.contains(&Request::StopWatch(LauncherId(again))));
}

#[test]
fn what_the_simulation_refuses_is_an_error_of_the_script() {
    let mut scene = Scene::new();
    scene.yard.replies = vec![
        Err("the vehicle is gone".into()),
        Ok(vec![Told::table([("rain", 0.5.into()), ("kind", "rain".into())])]),
        Ok(vec![
            Told::List(vec![1.0.into(), Told::Object(Kind::Track, 1)]),
            Told::Nil,
        ]),
    ];
    let error = scene
        .run("\neu07.vehicle.type('no 1')")
        .expect_err("it is gone")
        .to_string();
    assert_has(&error, "test.lua:2: the vehicle is gone");
    assert_eq!(
        scene.value("local now = eu07.weather.now() return now.kind .. now.rain"),
        "rain0.5"
    );
    let code = "local list, more = eu07.vehicle.all()
        return tostring(list[1] == 1 and list[2] == eu07.track.find('tor2') and more == nil)";
    assert_eq!(scene.value(code), "true");
}

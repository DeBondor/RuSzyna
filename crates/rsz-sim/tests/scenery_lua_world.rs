// SPDX-License-Identifier: MPL-2.0
//! The scripts of a scenery with the rest of the simulation: the events and the launchers of the scenery, things which are gone, a saved drive,
//! and a session, on the small station of `docs/SCENERY-LUA.md`.

mod common;
#[cfg(feature = "net")]
#[path = "common/play.rs"]
mod play;
#[path = "common/yard.rs"]
mod station;

use common::{run, speed, vehicle};
use rsz_core::glam::DVec3;
use rsz_core::{InstanceId, PlayerId};
use rsz_sim::{Action, Rules, Saved, Simulation};
use station::{told, yard};

fn start(name: &str, more: &str, script: &str) -> Simulation {
    let rules = Rules {
        threads: Some(1),
        ..Rules::default()
    };
    Simulation::new(&yard(name, more, &[script]), rules)
}

/// Goes on for so long. What the scripts printed; they made no error.
fn lines(simulation: &mut Simulation, seconds: f64) -> Vec<String> {
    run(simulation, seconds);
    let (lines, errors) = told(simulation);
    assert_eq!(errors, [""; 0]);
    lines
}

fn model(simulation: &Simulation, name: &str) -> InstanceId {
    simulation.events().program().model(name).expect("it is there")
}

/// The first lamps of the signal, as far as they were changed.
fn lamps(simulation: &Simulation) -> [Option<f32>; 2] {
    let state = simulation.objects().get(model(simulation, "signal1"));
    state.map_or([None; 2], |state| [state.lights[0], state.lights[1]])
}

#[test]
fn events_of_the_scenery_and_of_scripts_set_each_other_off() {
    let more = "event both multiple 0 none lamp_green second endevent
        event later multiple 1.5 none second endevent
        node -1 0 clock eventlauncher 0 0 0 -1 none 1000 both end";
    let script = "local ev = eu07.events
        for _, name in ipairs{'second'} do
            ev.event_create(name, 0, 0, function(event, vehicle)
                print(eu07.name(event), vehicle and eu07.name(vehicle), eu07.clock.now() > 1)
            end)
        end
        ev.event_create('start', 1, 0, function(_, vehicle)
            -- of a script, by way of one of the scenery, for the same vehicle
            ev.event_dispatch_n('later', vehicle, 0.5)
            print('sent')
        end)
        ev.event_dispatch_n('start', eu07.vehicle.find('WAGON'))";
    let mut simulation = start("both", more, script);
    let printed = lines(&mut simulation, 0.9);
    assert_eq!(printed, ["second nil false"], "by the launcher of the scenery");
    assert_eq!(lamps(&simulation), [Some(0.0), Some(1.0)]);
    // 1 s of its own, 0.5 s given and 1.5 s of the scenery's event
    assert_eq!(lines(&mut simulation, 0.6), ["sent"]);
    assert_eq!(lines(&mut simulation, 1.3), [""; 0]);
    assert_eq!(lines(&mut simulation, 0.5), ["second wagon true"]);
}

#[test]
fn events_the_simulation_names_itself() {
    let script =
        "for _, name in ipairs{'circuit2:busy', 'circuit1:free', 'track1:event2', 'gate1.arm:done'} do
            eu07.events.event_create(name, 0, 0, function(event, vehicle)
                print(eu07.name(event), vehicle and eu07.name(vehicle))
            end)
        end
        eu07.model.turn('gate1', 'arm', 0, 30, 0, 60)";
    let mut simulation = start("named", "", script);
    let mut printed = lines(&mut simulation, 12.0);
    printed.sort_unstable();
    // the event of the track is called for each vehicle with a driver
    let expected = [
        "circuit1:free wagon",
        "circuit2:busy engine",
        "gate1.arm:done nil",
        "track1:event2 engine",
    ];
    assert_eq!(printed, expected);
}

#[test]
fn an_event_no_script_makes_is_told() {
    let more = "event morning multiple 0 none lamp_green ring_twice endevent";
    let mut simulation = start("missing", more, "print('nothing')");
    let (_, errors) = told(&mut simulation);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with("no script made the event: ") && errors[0].contains("ring_twice"),
        "{errors:?}"
    );
}

#[test]
fn a_player_sets_launchers_off() {
    let script = "eu07.launch.clicked('gate1', function(_, vehicle) print('clicked', vehicle) end)
        eu07.launch.add({ key = 'k', x = 0, y = 0, z = 500, radius = 100 }, function() print('key') end)
        eu07.launch.add({ key = 'K' }, function() print('with shift') end)
        eu07.launch.add({ once = true, x = -6, y = 0, z = 498, radius = 5 }, function() print('here') end)";
    let mut simulation = start("player", "", script);
    assert_eq!(lines(&mut simulation, 0.5), [""; 0]);
    let me = simulation.enter_alone("Player", DVec3::new(-6.0, 0.0, 498.0), 0.0);
    assert_eq!(lines(&mut simulation, 0.5), ["here"]);
    let gate = model(&simulation, "gate1");
    let act = |simulation: &mut Simulation, action: Action| {
        assert_eq!(simulation.act(me, &action), Ok(()));
    };
    act(
        &mut simulation,
        Action::Click {
            model: gate,
            shift: false,
        },
    );
    assert_eq!(lines(&mut simulation, 0.1), ["clicked nil"]);
    // a small letter goes with shift too
    for (shift, expected) in [(false, &["key"][..]), (true, &["key", "with shift"])] {
        let keys = vec![b'K'];
        act(&mut simulation, Action::Keys { keys, shift });
        let mut printed = lines(&mut simulation, 0.1);
        // a key held goes off in every step, as in the original
        printed.sort_unstable();
        printed.dedup();
        assert_eq!(printed, expected);
        act(
            &mut simulation,
            Action::Keys {
                keys: Vec::new(),
                shift: false,
            },
        );
        lines(&mut simulation, 0.1);
    }
}

#[test]
fn what_is_gone_is_an_error_a_script_can_catch() {
    let script = "eu07.events.spawn_trainset([[trainset none track1 100 0
            node -1 0 SECOND dynamic made none wagon 0 nobody 0 0 enddynamic
            endtrainset]])
        local wagon
        eu07.launch.after(0.5, function()
            wagon = eu07.vehicle.find('SECOND')
            print(eu07.exists(wagon), eu07.vehicle.speed(wagon))
            eu07.launch.after(1.2, function(_, vehicle) print('still called', eu07.exists(vehicle)) end, wagon)
        end)
        eu07.launch.after(1.5, function()
            print(eu07.exists(wagon), eu07.vehicle.find('SECOND'), (pcall(eu07.name, wagon)), (pcall(eu07.position, wagon)))
            local wrong, v = 0, eu07.vehicle
            for _, f in ipairs{v.type, v.length, v.engine, v.speed, v.cabs, v.track, v.load, v.destination} do
                local ok, problem = pcall(f, wagon)
                if not ok and type(problem) == 'string' and problem:find('gone') then wrong = wrong + 1 end
            end
            print(wrong)
            -- the others say nothing of it, and none fails
            for _, f in ipairs{v.power, v.direction, v.driver, v.train, eu07.driver.train, eu07.driver.departure} do
                pcall(f, wagon)
            end
            for _, name in ipairs{'dynobj_getname', 'train_getname', 'dynobj_getvelocity', 'dynobj_getcabs'} do
                pcall(eu07.events[name], wagon)
            end
            pcall(eu07.driver.order, wagon, 'SetVelocity', 0, 0)
            pcall(eu07.driver.seat, wagon, 'front')
            pcall(eu07.cell.send, 'cell1', wagon)
            print(pcall(eu07.vehicle.type, 'SECOND'))
            eu07.vehicle.type(wagon)
        end)";
    let mut simulation = start("gone", "", script);
    assert_eq!(lines(&mut simulation, 1.0), ["true 0"]);
    let wagon = vehicle(&simulation, "SECOND");
    simulation.enter_alone("Player", DVec3::new(-6.0, 0.0, 450.0), 0.0);
    assert_eq!(simulation.act(PlayerId(0), &Action::Remove(wagon)), Ok(()));
    run(&mut simulation, 1.0);
    let (printed, errors) = told(&mut simulation);
    assert_eq!(printed.len(), 4, "{printed:?} {errors:?}");
    assert_eq!(printed[..2], ["false nil false false", "8"], "{printed:?}");
    assert!(printed[2].starts_with("false ") && printed[2].contains("there is no vehicle \"SECOND\""));
    // the last line of the function wasn't caught: it is told, and the scripts go on
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("the vehicle is gone"), "{errors:?}");
    assert!(printed[3].starts_with("still called"), "{printed:?}");
}

/// A script with something of everything on its way.
const BUSY: &str = "eu07.events.event_create('track1:event2', 0, 0, function(_, v) print('left', eu07.name(v)) end)
    local count = 0
    eu07.launch.every(1, function() count = count + 1; print('tick', count, eu07.random(0, 1)) end)
    eu07.launch.after(5, function(_, v) print('after', eu07.name(v)) end, 'WAGON')
    eu07.launch.enter('track2', function(_, v) print('enter', eu07.name(v)) end)
    eu07.launch.freed('circuit1', function() print('freed') end)
    eu07.launch.changed('cell2', function() print('changed', eu07.cell.get('cell2').value1) end)
    eu07.launch.add({ every = 2, cell = 'cell2', value1 = 3 }, function() print('three') end)
    eu07.launch.add({ hour = 10, minute = 0 }, function() print('ten') end)
    eu07.launch.ran('lamp_green', function() print('green') end)
    local slow = eu07.events.event_create('slow', 4, 1, function() print('slow'); eu07.cell.add('cell2', { value1 = 3 }) end)
    eu07.events.event_dispatch(slow)
    eu07.events.event_dispatch_n('lamp_green', nil, 4.5)
    eu07.events.event_create('gate1.arm:done', 0, 0, function() print('open', eu07.model.part('gate1', 'arm').angle_y) end)
    eu07.model.turn('gate1', 'arm', 0, 90, 0, 15)
    eu07.model.shift('gate1', 'lock', 0, 1, 0, 0.1)
    eu07.track.set_limit('track2', 40)
    eu07.weather.set('temperature 5 precipitation rain 0.8', 6)
    local wait = coroutine.wrap(function() for i = 1, 100 do print('part', i); coroutine.yield() end end)
    eu07.launch.every(1.5, function() wait() end)";

#[test]
fn a_saved_drive_goes_on_in_the_middle_of_everything() {
    let mut simulation = start("saved", "", BUSY);
    let before = lines(&mut simulation, 3.1);
    assert!(before.iter().any(|line| line == "part 2"), "{before:?}");
    let bytes = simulation.save().and_then(|saved| saved.to_bytes());
    let saved = Saved::from_bytes(&bytes.expect("it can be saved")).expect("and read");
    let mut again = Simulation::restore(simulation.content(), &saved).expect("and gone on from");
    let differences = saved.differences(&again.save().expect("and saved again"));
    assert_eq!(differences, [""; 0]);

    let going_on = lines(&mut simulation, 8.0);
    assert_eq!(lines(&mut again, 8.0), going_on);
    for text in [
        "after wagon",
        "freed",
        "changed 3",
        "three",
        "green",
        "slow",
        "open 90",
        "enter wagon",
        "tick 10 ",
    ] {
        assert!(
            going_on.iter().any(|line| line.starts_with(text)),
            "{text}: {going_on:?}"
        );
    }
    let [one, other] = [&simulation, &again].map(|simulation| {
        let gate = simulation.objects().get(model(simulation, "gate1"));
        let mut parts = gate.expect("it moved").parts.clone();
        parts.sort_by(|a, b| a.submodel.cmp(&b.submodel));
        (parts, simulation.sky().world().temperature())
    });
    assert_eq!(one, other);
}

#[test]
fn a_timetable_of_a_script_makes_the_train_go() {
    // the train waits for its departure, then goes to the next station at the speed it was given
    let text = include_str!("fixtures/script/run.txt");
    let script = format!(
        "eu07.launch.after(1, function()
            print(eu07.driver.timetable('ENGINE', [[{text}]], 30))
            local problem = select(2, eu07.driver.timetable('ENGINE', 'nonsense'))
            print(problem:find('^the timetable can\\'t be read') ~= nil)
            print(select(2, eu07.driver.timetable('ENGINE', [[{text}]], 0, 2000)))
        end)
        eu07.launch.after(2, function()
            local train = eu07.driver.train('ENGINE')
            print(train.name, eu07.events.train_getname(eu07.vehicle.find('ENGINE')), train.stations_left)
        end)"
    );
    let mut simulation = start("timetable", "", &script);
    let printed = lines(&mut simulation, 3.0);
    assert_eq!(printed[..3], ["true", "true", "bad shift"]);
    assert!(printed[3].starts_with("101 101 "), "{printed:?}");
    let engine = vehicle(&simulation, "ENGINE");
    assert_eq!(
        simulation.driver(engine).expect("it has one").service.run.name(),
        "101"
    );
    assert!(speed(&simulation, engine) < 45.0);
}

#[cfg(feature = "net")]
mod session {
    use rsz_net::virtual_net::LineQuality;

    use super::*;
    use crate::play::{Play, is_playing};

    #[test]
    fn a_guest_runs_no_script_and_sees_what_they_do() {
        let script = "local n = 0
            eu07.launch.every(0.5, function()
                n = n + 1
                -- both machines have this folder: a guest who ran the script would count in it as well
                eu07.write_file('ticks.txt', tostring((tonumber(eu07.read_data_file('ticks.txt') or 0)) + 1))
                eu07.cell.set('cell2', { value1 = n })
                if n == 20 then
                    eu07.model.set_lights('signal1', { 0, 1 })
                    eu07.model.turn('gate1', 'arm', 0, 90, 0, 45)
                    eu07.track.throw('points1', 1)
                    eu07.track.set_limit('track2', 35)
                    eu07.weather.set_overcast(1)
                    eu07.screen.message('hello')
                end
            end)";
        let content = yard("session", "", &[script]);
        let folder = content.script_data.clone().expect("it was wished for");
        let mut play = Play::with(content, &station::wish(), &[]);
        let index = play.join(LineQuality::GOOD);
        assert!(play.run_until(20.0, is_playing(index)));
        play.run(12.0);
        let points = play.simulation.network().find("points1").expect("it is there");
        let track = play.simulation.network().find("track2").expect("it is there");
        let cell = play
            .simulation
            .events()
            .program()
            .cell("cell2")
            .expect("it is there");
        let seen = |simulation: &Simulation| {
            let gate = simulation.objects().get(model(simulation, "gate1"));
            let arm = gate.and_then(|gate| Some(gate.parts.first()?.angles.y));
            (
                lamps(simulation),
                arm,
                simulation.network().state(points).set,
                simulation.network().velocity(track),
            )
        };
        assert_eq!(
            seen(&play.simulation),
            ([Some(0.0), Some(1.0)], Some(90.0), 1, 35.0)
        );
        assert_eq!(seen(play.of(index)), seen(&play.simulation));
        let count = |simulation: &Simulation| simulation.events().cell(cell).expect("it is there").values[0];
        assert!((count(play.of(index)) - count(&play.simulation)).abs() <= 2.0);
        assert!(count(play.of(index)) > 20.0);
        // each run of the function counted once: only one machine ran it
        let ticks = std::fs::read_to_string(folder.join("ticks.txt")).expect("the script wrote it");
        assert_eq!(ticks.parse::<f64>().ok(), Some(count(&play.simulation)));
    }

    #[test]
    fn a_script_reaches_the_train_of_a_guest() {
        let text = include_str!("fixtures/script/run.txt");
        let script = format!(
            "eu07.launch.changed('cell2', function()
                eu07.cell.set('cell1', {{ text = tostring(eu07.driver.timetable('ENGINE', [[{text}]], 30)) }})
            end)"
        );
        let content = yard(
            "reach",
            "event go updatevalues 0 cell2 go 1 0 endevent",
            &[&script],
        );
        let mut play = Play::with(content, &station::wish(), &[]);
        let index = play.join(LineQuality::GOOD);
        assert!(play.run_until(20.0, is_playing(index)));
        let engine = vehicle(&play.simulation, "ENGINE");
        play.take(index, engine, 1);
        let name = |simulation: &Simulation| {
            let driver = simulation.driver(engine).expect("it has one");
            driver.service.run.name().to_owned()
        };
        assert_ne!(name(play.of(index)), "101");
        let event = play
            .simulation
            .events()
            .program()
            .event("go")
            .expect("it is there");
        play.simulation
            .act(PlayerId(0), &Action::Event(event))
            .expect("it may");
        play.run(3.0);
        let events = play.simulation.events();
        let cell = events.program().cell("cell1").expect("it is there");
        assert_eq!(&*events.cell(cell).expect("it is there").text, "true");
        assert_eq!(
            name(play.of(index)),
            "101",
            "the machine which moves the train has it"
        );
    }
}

#[test]
fn a_script_finds_the_pole_of_a_power_line_as_a_model() {
    let pole = "node -1 0 Lamp9 powerpole 4 0 7 90 family spun code E10/2 lights 1 endpowerpole";
    let script = "eu07.launch.every(1, function()
        local lamp = eu07.model.find('lamp9')
        print(eu07.name(lamp), eu07.position(lamp))
        print(unpack(eu07.model.lights(lamp), 1, 2))
        eu07.model.set_lights(lamp, { 0 })
        print(unpack(eu07.model.lights(lamp), 1, 2))
    end)";
    let mut simulation = start("pole", pole, script);
    let told = lines(&mut simulation, 1.5);
    assert_eq!(told[..3], ["lamp9 4 0 7", "1 1", "0 1"]);
}

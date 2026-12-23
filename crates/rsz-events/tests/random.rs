// SPDX-License-Identifier: MPL-2.0
//! Sceneries and calls nobody would think of: nothing may panic or hang, and a state goes on as its run.

use std::sync::Arc;

use proptest::prelude::*;
use rsz_core::glam::DVec3;
use rsz_core::{EventId, InstanceId, MemCellId, TrackId, VehicleId};
use rsz_events::{
    Contents, Effect, Events, Linker, Moment, Observer, Options, Passage, Standing, State, TrainPlace, World,
};
use rsz_scenery::Scenery;
use rsz_text::{Diagnostics, MemoryFiles};

/// Vehicles come and go with the calls, and their answers follow from their numbers.
#[derive(Default)]
struct Chaos {
    effects: Vec<Effect>,
    on_tracks: [u32; 3],
}

impl World for Chaos {
    fn vehicles_on(&self, track: TrackId) -> Vec<VehicleId> {
        let count = self.on_tracks.get(track.index()).copied().unwrap_or(0);
        (0..count).map(VehicleId).collect()
    }
    fn has_driver(&self, vehicle: VehicleId) -> bool {
        vehicle.0.is_multiple_of(2)
    }
    fn driver_in_charge(&self, vehicle: VehicleId) -> Option<VehicleId> {
        (vehicle.0 < 3).then_some(VehicleId(0))
    }
    fn seconds_until_departure(&self, _: VehicleId, hour: i32, minute: f64) -> f64 {
        f64::from(hour) * 60.0 - minute
    }
    fn apply(&mut self, effect: Effect) {
        self.effects.push(effect);
    }
}

const NAMES: [&str; 12] = [
    "a",
    "b",
    "c",
    "none_x",
    "onstart_y",
    "cell",
    "cell:sent",
    "m.arm:done",
    "t:event1",
    "s:busy",
    "s:free",
    "other",
];

fn name() -> impl Strategy<Value = &'static str> {
    prop::sample::select(&NAMES[..])
}

fn number() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => (-3i32..12).prop_map(|number| number.to_string()),
        2 => (0u32..80).prop_map(|tenths| format!("{}", f64::from(tenths) / 10.0)),
        1 => prop::sample::select(vec!["1e300", "-1e300", "nan", "inf", "*", "word"]).prop_map(str::to_owned),
    ]
}

fn targets() -> impl Strategy<Value = String> {
    let target = prop::sample::select(vec![
        "cell",
        "other",
        "t",
        "u",
        "m",
        "bell",
        "power",
        "none",
        "nothing",
        "s",
        "__simulation.time",
    ]);
    prop::collection::vec(target, 1..3).prop_map(|targets| targets.join("|"))
}

fn action() -> impl Strategy<Value = String> {
    let kind = prop::sample::select(vec![
        "updatevalues",
        "addvalues",
        "copyvalues",
        "getvalues",
        "putvalues",
        "whois",
        "logvalues",
        "multiple",
        "multiple",
        "multiple",
        "switch",
        "trackvel",
        "trackbuckle",
        "disconnector",
        "sound",
        "texture",
        "animation",
        "lights",
        "voltage",
        "visible",
        "friction",
        "message",
    ]);
    let word = prop_oneof![
        3 => name().prop_map(str::to_owned),
        3 => number(),
        2 => prop::sample::select(vec![
            "else", "condition", "memcompare", "memcompareex", "any", "none", "trackfree", "trackoccupied",
            "probability", "0.5", "randomdelay", "departuredelay", "rotate", "translate", "arm", "SetVelocity",
            "Crew:", "Load=x", "Timetable:x", "open", "==", "<=",
        ])
        .prop_map(str::to_owned),
    ];
    (kind, number(), targets(), prop::collection::vec(word, 0..9))
        .prop_map(|(kind, delay, targets, words)| format!("{kind} {delay} {targets} {}", words.join(" ")))
}

fn event() -> impl Strategy<Value = String> {
    (name(), action()).prop_map(|(name, action)| format!("event {name} {action} endevent\n"))
}

fn launcher() -> impl Strategy<Value = String> {
    let key = prop::sample::select(vec!["none", "k", "75", "radio_call1"]);
    let end = prop::sample::select(vec!["end", "traintriggered end", "condition cell x 1 * end"]);
    (number(), number(), key, number(), name(), name(), end).prop_map(
        |(x, radius, key, time, one, two, end)| {
            format!("node -1 0 m eventlauncher {x} 0 0 {radius} {key} {time} {one} {two} {end}\n")
        },
    )
}

const TOWN: &str = "node -1 0 cell memcell 0 0 0 Timetable:x 1 2 t endmemcell
    node -1 0 other memcell 0 0 0 SetVelocity 40 0 none endmemcell
    node -1 0 t track normal 10 1 1 1 0 0 flat unvis 0 0 0 0 0 0 0 0 0 0 0 0 10 0 0 0 0
        event0 a eventall1 b isolated s endtrack
    node -1 0 u track normal 10 1 1 1 0 0 flat unvis 0 0 0 0 0 0 0 0 0 0 0 0 10 0 0 0 0 endtrack
    node -1 0 m model 1 0 0 0 m.t3d none endmodel
    node 300 0 bell sound 1 2 3 bell.ogg endsound
    node -1 0 power tractionpowersource 0 0 0 3000 0 0 0 0 0 0 end
    isolated q u endisolated area r s q endarea area s r endarea\n";

#[derive(Clone, Debug)]
enum Call {
    Launch(u32, Option<u32>),
    Named(&'static str),
    Axles(u32, i32),
    Track(u32, bool, Option<f64>),
    Take(u32),
    Announce(&'static str),
    Click(u32, bool),
    Radio(i32),
    Vehicles(usize, u32),
    Wait(f64),
}

fn call() -> impl Strategy<Value = Call> {
    let time = prop_oneof![5 => 0.0..3.0, 1 => Just(5000.0)];
    prop_oneof![
        (0u32..14, prop::option::of(0u32..5)).prop_map(|(event, by)| Call::Launch(event, by)),
        name().prop_map(Call::Named),
        (0u32..4, prop_oneof![-4..5i32, Just(i32::MAX), Just(i32::MIN)])
            .prop_map(|(track, axles)| Call::Axles(track, axles)),
        (0u32..4, any::<bool>(), prop::option::of(-2.0..2.0))
            .prop_map(|(track, driven, most)| Call::Track(track, driven, most)),
        (0u32..9).prop_map(Call::Take),
        name().prop_map(Call::Announce),
        (0u32..3, any::<bool>()).prop_map(|(model, shift)| Call::Click(model, shift)),
        (-4i32..1).prop_map(Call::Radio),
        (0usize..3, 0u32..4).prop_map(|(track, count)| Call::Vehicles(track, count)),
        time.prop_map(Call::Wait),
    ]
}

fn perform(events: &mut Events, world: &mut Chaos, call: &Call) {
    match *call {
        Call::Launch(event, by) => {
            events.launch(world, EventId(event), by.map(VehicleId));
        }
        Call::Named(name) => {
            events.launch_named(world, name, Some(VehicleId(1)));
        }
        Call::Axles(track, axles) => events.count_axles(world, TrackId(track), axles, VehicleId(2)),
        Call::Track(track, driven, most) => {
            for passage in Passage::ALL {
                events.launch_of_track(world, TrackId(track), passage, driven, VehicleId(1), most);
            }
        }
        Call::Take(cell) => {
            events.take_command(world, MemCellId(cell));
        }
        Call::Announce(name) => events.announce(world, name, &Contents::new(name, [1.0, 2.0]), None),
        Call::Click(model, shift) => events.click(world, InstanceId(model), shift),
        Call::Radio(message) => events.radio(world, message, DVec3::ZERO),
        Call::Vehicles(track, count) => world.on_tracks[track] = count,
        Call::Wait(dt) => {
            let now = events.state().moment().now + dt;
            let moment = Moment {
                now,
                dt,
                hour: now as i32 % 24,
                minute: 15,
                second: 1.0,
            };
            events.begin_step(world, moment);
            let observer = Observer {
                position: DVec3::new(dt, 0.0, 0.0),
                train: Some(TrainPlace {
                    head: DVec3::ZERO,
                    velocity: 20.0,
                }),
                keys: vec![75],
                shift: dt > 1.0,
            };
            events.finish_step(world, &[observer]);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    #[test]
    fn any_scenery_runs_and_its_state_goes_on(
        parts in prop::collection::vec(prop_oneof![5 => event(), 1 => launcher()], 0..14),
        joined in any::<bool>(),
        before in prop::collection::vec(call(), 0..40),
        after in prop::collection::vec(call(), 0..40),
    ) {
        let mut files = MemoryFiles::default();
        files.insert("scenery/x.scn", TOWN.to_owned() + &parts.concat());
        let diagnostics = Diagnostics::default();
        let scenery = Scenery::read(&files, "x.scn", &Default::default(), &diagnostics).unwrap();
        let options = Options { join_repeated_names: joined, ..Options::default() };
        let program = Linker::link(&scenery.entries, &options, &|_, submodel| submodel == "arm");
        program.report(&diagnostics);
        let program = Arc::new(program);

        let (mut events, mut world) = (Events::new(Arc::clone(&program), 3), Chaos::default());
        for call in &before {
            perform(&mut events, &mut world, call);
        }
        let bytes = postcard::to_allocvec(events.state()).unwrap();
        let state: State = postcard::from_bytes(&bytes).unwrap();
        let mut copy = Events::from_state(program, state).unwrap();
        let mut other = Chaos { on_tracks: world.on_tracks, ..Chaos::default() };
        world.effects.clear();
        for call in &after {
            perform(&mut events, &mut world, call);
            perform(&mut copy, &mut other, call);
        }
        // as text: a value which isn't a number isn't equal to itself
        prop_assert_eq!(format!("{:?}", events.state()), format!("{:?}", copy.state()));
        prop_assert_eq!(format!("{:?}", &world.effects), format!("{:?}", &other.effects));
        let mut standing = Standing::default();
        for effect in &world.effects {
            standing.record(effect);
        }
        prop_assert!(standing.effects().count() <= world.effects.len());
        for event in 0..program_events(&events) {
            events.sign(EventId(event));
        }
    }

    #[test]
    fn a_state_of_random_bytes_is_refused_or_runs(bytes in prop::collection::vec(any::<u8>(), 0..200)) {
        let mut files = MemoryFiles::default();
        files.insert("scenery/x.scn", TOWN);
        let scenery = Scenery::read(&files, "x.scn", &Default::default(), &Diagnostics::default()).unwrap();
        let program = Arc::new(Linker::link(&scenery.entries, &Options::default(), &|_, _| true));
        if let Ok(state) = postcard::from_bytes::<State>(&bytes) {
            let _ = Events::from_state(program, state);
        }
    }
}

fn program_events(events: &Events) -> u32 {
    events.program().event_count() as u32
}

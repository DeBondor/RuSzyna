// SPDX-License-Identifier: MPL-2.0
//! What each kind of event does when it runs.

use rsz_core::glam::DVec3;
use rsz_core::{InstanceId, TrackId};
use rsz_scenery::{Buckle, DisconnectorState};

use super::*;
use crate::ids::{PowerSourceId, SoundId};
use crate::testing::{Yard, start, step};
use crate::world::{SceneNode, TrainFacts, VehicleFacts};

const TRAIN: VehicleId = VehicleId(7);
const DRIVER: VehicleId = VehicleId(1);

/// Two of everything an event can act on.
const TOWN: &str = "node -1 0 c memcell 1 0 0 text 3 4 none endmemcell
    node -1 0 d memcell 2 0 0 other 5 6 t endmemcell
    node -1 0 t track normal 10 1 1 1 0 0 flat unvis 0 0 0 0 0 0 0 0 0 0 0 0 10 0 0 0 0 endtrack
    node -1 0 u track normal 10 1 1 1 0 0 flat unvis 0 0 0 0 0 0 0 0 0 0 0 0 10 0 0 0 0 endtrack
    node -1 0 m model 1 2 3 0 m.t3d none endmodel
    node -1 0 n model 1 2 3 0 n.t3d none endmodel
    node 300 0 bell sound 1 2 3 bell.ogg endsound
    node 300 0 horn sound 1 2 3 horn.ogg endsound
    node -1 0 power tractionpowersource 0 0 0 3000 0 0 0 0 0 0 end
    event child_a message 0 none a endevent
    event child_b message 0 none b endevent
    event child_c message 0 none c endevent ";

/// Runs one event, set off by the train, in a world made ready for it.
fn run_in(world: &mut Yard, event: &str) -> Events {
    let mut events = start(&format!("{TOWN} event e {event} endevent"));
    assert_eq!(events.program().faults(), [], "{event}");
    assert!(events.launch_named(world, "e", Some(TRAIN)));
    step(&mut events, world, 1.0);
    events
}

/// What it does to the world.
fn effects(event: &str) -> Vec<Effect> {
    let mut world = Yard::default();
    run_in(&mut world, event);
    world.effects
}

fn contents(events: &Events, cell: &str) -> (String, [f64; 2]) {
    let cell = events.program().cell(cell).expect("it is there");
    let cell = events.cell(cell).expect("it is there");
    (cell.text.to_string(), cell.values)
}

fn of(text: &str, first: f64, second: f64) -> (String, [f64; 2]) {
    (text.to_owned(), [first, second])
}

#[test]
fn values_go_into_cells() {
    for (event, c, d) in [
        (
            "updatevalues 0 c|d New 7 *",
            of("New", 7.0, 4.0),
            of("New", 7.0, 6.0),
        ),
        (
            "updatevalues 0 c * * *",
            of("text", 3.0, 4.0),
            of("other", 5.0, 6.0),
        ),
        (
            "addvalues 0 c|d More -1 10",
            of("textMore", 2.0, 14.0),
            of("otherMore", 4.0, 16.0),
        ),
        ("copyvalues 0 c d", of("other", 5.0, 6.0), of("other", 5.0, 6.0)),
        ("copyvalues 0 c d 1", of("other", 3.0, 4.0), of("other", 5.0, 6.0)),
        ("copyvalues 0 c d 6", of("text", 5.0, 6.0), of("other", 5.0, 6.0)),
    ] {
        let events = run_in(&mut Yard::default(), event);
        assert_eq!(
            (contents(&events, "c"), contents(&events, "d")),
            (c, d),
            "{event}"
        );
    }
}

#[test]
fn drivers_on_the_track_of_a_cell_get_what_is_written_into_it() {
    let mut world = Yard::default();
    world
        .vehicles
        .insert(TrackId(0), vec![VehicleId(3), VehicleId(4), VehicleId(5)]);
    world.drivers = vec![VehicleId(5), VehicleId(3)];
    run_in(&mut world, "updatevalues 0 c|d SetVelocity 40 0");
    let to = |vehicle| Effect::DriverCommand {
        vehicle,
        command: Contents::new("SetVelocity", [40.0, 0.0]),
        position: DVec3::new(2.0, 0.0, 0.0),
    };
    assert_eq!(world.effects, [to(VehicleId(3)), to(VehicleId(5))]);
}

#[test]
fn a_driver_who_sets_off_a_reading_event_gets_the_cell() {
    let mut world = Yard::default();
    run_in(&mut world, "getvalues 0 c");
    assert_eq!(world.effects, []);
    world.drivers = vec![TRAIN];
    run_in(&mut world, "getvalues 0 c");
    let expected = Effect::DriverCommand {
        vehicle: TRAIN,
        command: Contents::new("text", [3.0, 4.0]),
        position: DVec3::new(1.0, 0.0, 0.0),
    };
    assert_eq!(world.effects, [expected]);
}

#[test]
fn a_command_goes_to_the_driver_or_to_the_vehicle() {
    let position = DVec3::new(5.0, 6.0, 7.0);
    let mut world = Yard::default();
    let mut put = |text: &str| {
        run_in(&mut world, &format!("putvalues 0 none 5 6 7 {text} 1 none"));
        let effect = world.effects.pop().expect("it does something");
        // the next time there is a driver in charge, and then one in the very vehicle
        if world.in_charge.is_empty() {
            world.in_charge.insert(TRAIN, DRIVER);
        } else {
            world.drivers.push(TRAIN);
        }
        effect
    };
    let command = |text: &str| Contents::new(text, [1.0, 0.0]);
    let to_driver = |text: &str, vehicle| Effect::DriverCommand {
        vehicle,
        command: command(text),
        position,
    };
    let to_vehicle = |text: &str| Effect::VehicleCommand {
        vehicle: TRAIN,
        command: command(text),
        position,
    };
    assert_eq!(put("Pantograph"), to_vehicle("Pantograph"));
    assert_eq!(put("Pantograph"), to_driver("Pantograph", DRIVER));
    assert_eq!(put("Pantograph"), to_driver("Pantograph", TRAIN));
    let mut world = Yard::default();
    world.in_charge.insert(TRAIN, DRIVER);
    for text in ["Load=Coal", "UnLoad=Coal"] {
        run_in(&mut world, &format!("putvalues 0 none 5 6 7 {text} 1 none"));
        assert_eq!(world.effects.pop(), Some(to_vehicle(text)));
    }
}

#[test]
fn a_crew_is_asked_for_by_nobody_as_well() {
    let mut events = start(
        "event e putvalues 0 none 0 0 0 Crew:EN57-1 1 0 endevent event f putvalues 0 none 0 0 0 x 1 0 endevent",
    );
    let mut world = Yard::default();
    events.launch_named(&mut world, "e", None);
    events.launch_named(&mut world, "f", None);
    step(&mut events, &mut world, 1.0);
    let request = crew::Request {
        vehicle: Some("en57-1".into()),
        place: Some(crew::Place::Front),
        flags: 0,
    };
    let expected = Effect::Crew {
        request,
        activator: None,
    };
    // any other command needs a vehicle
    assert_eq!(world.effects, [expected]);
}

#[test]
fn questions_by_the_mask() {
    use Question::*;
    for (mask, question) in [
        (0, Train),
        (8, Destination),
        (16, Load),
        (24, VehicleType),
        (32, VehicleName),
        (40, NextStation),
        (48, StationAfterNext),
        (56, NextStation),
        (64, Train),
        (64 + 48, StationAfterNext),
        (128 + 8, Destination),
    ] {
        for parts in 0..8 {
            assert_eq!(Question::from_mask(mask + parts), question, "{mask} + {parts}");
        }
    }
}

fn facts() -> (VehicleFacts, TrainFacts) {
    let vehicle = VehicleFacts {
        name: "SM42-1".into(),
        kind: "sm42".into(),
        load: "coal".into(),
        load_amount: 20.0,
        load_limit: 60.0,
        destination: "Harbour".into(),
        direction: -1,
        power: 590.0,
    };
    let train = TrainFacts {
        name: "TKM123".into(),
        stations_left: 4,
        stops_next: true,
        next_station: "Mill".into(),
        station_after_next: "Harbour".into(),
        stops_after_next: false,
        brake_release: 0.5,
        obstacle: 120.0,
    };
    (vehicle, train)
}

#[test]
fn a_vehicle_tells_of_itself_and_its_train() {
    let (facts, train) = facts();
    let mut world = Yard {
        facts,
        train: Some(train),
        ..Yard::default()
    };
    let mut ask = |mask: u32, driven: bool| {
        world.in_charge.clear();
        if driven {
            world.in_charge.insert(TRAIN, DRIVER);
        }
        contents(&run_in(&mut world, &format!("whois 0 c {mask}")), "c")
    };
    assert_eq!(ask(7, true), of("TKM123", 4.0, 1.0));
    assert_eq!(ask(15, true), of("Harbour", -1.0, 590.0));
    assert_eq!(ask(23, true), of("coal", 20.0, 60.0));
    assert_eq!(ask(31, true), of("sm42", 0.5, 120.0));
    assert_eq!(ask(39, true), of("SM42-1", 0.0, 0.0));
    assert_eq!(ask(47, true), of("Mill", 0.0, 1.0));
    assert_eq!(ask(55, true), of("Harbour", 0.0, 0.0));
    // a part of the answer
    assert_eq!(ask(1, true), of("TKM123", 3.0, 4.0));
    assert_eq!(ask(14, true), of("text", -1.0, 590.0));
    // with nobody in charge there is no train to ask
    assert_eq!(ask(7, false), of("text", 3.0, 4.0));
    assert_eq!(ask(31, false), of("sm42", -1.0, -1.0));
    assert_eq!(ask(47, false), of("none", 0.0, 0.0));
    assert_eq!(ask(55, false), of("none", 0.0, 0.0));
    let mut events = start(&format!("{TOWN} event e whois 0 c 39 endevent"));
    events.launch_named(&mut world, "e", None);
    step(&mut events, &mut world, 1.0);
    assert_eq!(contents(&events, "c"), of("text", 3.0, 4.0));
}

/// The texts of the messages of the events a `multiple` set off.
fn messages(world: &mut Yard, event: &str) -> String {
    let mut events = run_in(world, event);
    step(&mut events, world, 2.0);
    let message = |effect: Effect| match effect {
        Effect::Message(text) => Some(text),
        _ => None,
    };
    world.effects.drain(..).filter_map(message).collect()
}

#[test]
fn a_multiple_sets_off_one_branch_or_the_other() {
    let mut world = Yard::default();
    for (condition, holds) in [
        ("", true),
        ("condition memcompare text 3 4", true),
        ("condition memcompare text * 5", false),
        ("condition memcompare te* 3 *", true),
        ("condition memcompareex all == text >= 3 < 4", false),
        ("condition memcompareex any == text >= 3 < 4", true),
        ("condition memcompareex none != text > 3 < 4", true),
        ("condition probability 1", true),
        ("condition probability 0", false),
    ] {
        let event = format!("multiple 0 c child_a child_b else child_c {condition}");
        let expected = if holds { "ab" } else { "c" };
        assert_eq!(messages(&mut world, &event), expected, "{condition}");
    }
    // what stands between two "else" words never runs, and what stands outside of them only when the condition holds
    for (condition, set_off) in [
        ("condition memcompare text * *", "ac"),
        ("condition memcompare other * *", ""),
    ] {
        let event = format!("multiple 0 c child_a else child_b else child_c {condition}");
        assert_eq!(messages(&mut world, &event), set_off, "{condition}");
    }
    let both = "multiple 0 c|d child_a else child_c condition memcompare text * *";
    assert_eq!(messages(&mut world, both), "c");
}

#[test]
fn tracks_taken_or_free() {
    let ask = |vehicles: &[u32], word: &str| {
        let mut world = Yard::default();
        for track in vehicles {
            world.vehicles.insert(TrackId(*track), vec![TRAIN]);
        }
        messages(
            &mut world,
            &format!("multiple 0 t|u child_a else child_b condition {word}"),
        )
    };
    assert_eq!(ask(&[], "trackfree"), "a");
    assert_eq!(ask(&[0], "trackfree"), "b");
    assert_eq!(ask(&[0, 1], "trackfree"), "b");
    assert_eq!(ask(&[], "trackoccupied"), "b");
    assert_eq!(ask(&[1], "trackoccupied"), "b");
    assert_eq!(ask(&[0, 1], "trackoccupied"), "a");
}

#[test]
fn a_chance_is_as_likely_as_it_says() {
    let mut events = start(&format!(
        "{TOWN} event e updatevalues 0 c x * * condition probability 0.25 endevent"
    ));
    let mut world = Yard::default();
    for index in 1..=2000 {
        events.launch_named(&mut world, "e", None);
        step(&mut events, &mut world, f64::from(index));
    }
    assert!((400..600).contains(&world.cells.len()), "{}", world.cells.len());
}

#[test]
fn tracks_and_switches() {
    let switch = |track, state, speed, lag| Effect::Switch {
        track: TrackId(track),
        state,
        speed,
        lag,
    };
    assert_eq!(
        effects("switch 0 t|u 1"),
        [switch(0, 1, None, None), switch(1, 1, None, None)]
    );
    assert_eq!(
        effects("switch 0 t 0 2.5 0.5"),
        [switch(0, 0, Some(2.5), Some(0.5))]
    );
    let velocity = Effect::TrackVelocity {
        track: TrackId(1),
        velocity: 40.0,
    };
    assert_eq!(effects("trackvel 0 u 40"), [velocity]);
    let buckle = Effect::TrackBuckle {
        track: TrackId(0),
        buckle: Buckle {
            amplitude: 20.0,
            length: Some(12.0),
            centre: None,
            side: None,
        },
    };
    assert_eq!(effects("trackbuckle 0 t 20 12"), [buckle]);
    let disconnector = Effect::Disconnector {
        name: "od1".into(),
        state: DisconnectorState::Open,
    };
    assert_eq!(effects("disconnector 0 od1 open"), [disconnector]);
    assert_eq!(effects("friction 0 none 0.7"), [Effect::Friction(0.7)]);
}

#[test]
fn sounds() {
    let sound = |sound, play| Effect::Sound {
        sound: SoundId(sound),
        play,
    };
    assert_eq!(
        effects("sound 0 bell|horn 1"),
        [sound(0, Play::Once), sound(1, Play::Once)]
    );
    assert_eq!(effects("sound 0 horn 0"), [sound(1, Play::Stop)]);
    assert_eq!(effects("sound 0 bell -1"), [sound(0, Play::Loop)]);
    assert_eq!(effects("sound 0 bell 1 3"), [sound(0, Play::Radio(3))]);
    assert_eq!(effects("sound 0 bell 2"), []);
}

#[test]
fn models() {
    let mut set = [None; 8];
    set[..3].copy_from_slice(&[Some(1.0), None, Some(2.0)]);
    let lights = |model| Effect::Lights {
        model: InstanceId(model),
        lights: set,
    };
    assert_eq!(effects("lights 0 m|n 1 -1 2"), [lights(0), lights(1)]);
    let hidden = |node| Effect::Visible { node, visible: false };
    assert_eq!(
        effects("visible 0 n|t 0"),
        [
            hidden(SceneNode::Model(InstanceId(1))),
            hidden(SceneNode::Track(TrackId(0)))
        ]
    );
    let voltage = Effect::Voltage {
        source: PowerSourceId(0),
        voltage: 1500.0,
    };
    assert_eq!(effects("voltage 0 power 1500"), [voltage]);
    let animate = Effect::Animate {
        model: InstanceId(0),
        animation: Animation::Channel {
            name: "Door".into(),
            value: 0.5,
        },
    };
    assert_eq!(effects("animation 0 m channel Door 0.5"), [animate]);
}

#[test]
fn the_name_of_a_skin_takes_the_values_of_a_cell() {
    let skin = |text: &str| Effect::Skin {
        model: InstanceId(0),
        slot: 2,
        skin: text.into(),
    };
    // the reader of the sceneries keeps a parameter in brackets as it is in an event of the scenery itself
    assert_eq!(effects("texture 0 m 2 board none"), [skin("board")]);
    assert_eq!(effects("texture 0 m 2 board c"), [skin("board")]);
    assert_eq!(substitute("a_(p1)_(p2).(p3)", &["x", "1", "2"]), "a_x_1.2");
    assert_eq!(substitute("(p4)(p0)(p)", &["x"]), "nonenonenone");
    assert_eq!(substitute("a(p1", &["x"]), "a(p1");
    assert_eq!(substitute("(p1)", &["(p1)"]), "(p1)");
}

#[test]
fn cells_go_to_the_log() {
    let names = |event: &str| {
        let mut world = Yard::default();
        run_in(&mut world, event);
        let names = world.cells.into_iter().map(|(name, _)| name);
        names.collect::<Vec<String>>()
    };
    assert_eq!(names("logvalues 0 d|c"), ["d", "c"]);
    assert_eq!(names("logvalues 0 none").len(), 6);
}

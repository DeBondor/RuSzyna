// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_event_names.cpp
//! Names in the events and what they turn into.

use rsz_core::{EventId, InstanceId, TrackId};

use super::*;
use crate::program::{Act, Passage};
use crate::testing::link as link_with;
use crate::world::{Effect, SceneNode};

const TRACK: &str = "normal 10 1 1 1 0 0 flat unvis 0 0 0 0 0 0 0 0 0 0 0 0 10 0 0 0 0";

fn link(text: &str) -> Program {
    link_with(text, Options::default())
}

fn cell(name: &str) -> String {
    format!("node -1 0 {name} memcell 0 0 0 - 0 0 none endmemcell ")
}

fn track(name: &str, more: &str) -> String {
    format!("node -1 0 {name} track {TRACK} {more} endtrack ")
}

/// Whether an event runs, by its name and its place among those of the name.
fn runs(program: &Program, name: &str) -> Vec<bool> {
    let events = program.events.iter().filter(|event| &*event.name == name);
    events.map(|event| !event.ignored && !event.passive).collect()
}

fn problems(program: &Program) -> Vec<String> {
    program.faults().iter().map(ToString::to_string).collect()
}

#[test]
fn the_first_event_of_a_repeated_name_leaves_the_running_to_the_others() {
    let text = cell("c")
        + "event a updatevalues 0 c one * * endevent
           event b updatevalues 0 c two * * endevent
           event a updatevalues 0 c three * * endevent
           event a updatevalues 0 c four * * endevent";
    let program = link(&text);
    assert_eq!(runs(&program, "a"), [false, true, true]);
    assert_eq!(runs(&program, "b"), [true]);
    let first = program.event("a").unwrap();
    let second = program.next_of_name(first).unwrap();
    assert_eq!((first, second), (EventId(0), EventId(2)));
    assert_eq!(program.next_of_name(second), Some(EventId(3)));
    assert_eq!(program.next_of_name(EventId(3)), None);
    let told = "the event \"a\" has the name of an event before it";
    assert_eq!(problems(&program), [told, told]);

    let joined = Options {
        join_repeated_names: true,
        ..Options::default()
    };
    let program = link_with(&text, joined);
    assert_eq!(runs(&program, "a"), [true, true, true]);
    assert_eq!(program.faults(), []);
}

#[test]
fn a_scenery_may_ask_to_join_the_events_of_one_name() {
    let event = "event a updatevalues 0 c x * * endevent ";
    let joins = "config fieldofview 45 JoinDuplicatedEvents yes endconfig ";
    let stops = "config joinduplicatedevents no endconfig ";
    let look = |text: &str| {
        let program = link(&(cell("c") + text));
        (runs(&program, "a"), program.faults().len())
    };
    assert_eq!(look(&format!("{joins}{event}{event}")), (vec![true, true], 0));
    // only from there on, and the last one which came to the others decides about the first
    assert_eq!(
        look(&format!("{event}{event}{joins}{event}")),
        (vec![true, true, true], 1)
    );
    assert_eq!(
        look(&format!("{joins}{event}{event}{stops}{event}")),
        (vec![false, true, true], 1)
    );
    assert_eq!(look(&format!("{event}{joins}{event}")), (vec![true, true], 0));
    // the original knows only these words for a yes
    for (word, faults) in [("true", 0), ("1", 0), ("Yes", 1), ("", 1)] {
        let text = format!("config joinduplicatedevents {word} endconfig {event}{event}");
        assert_eq!(look(&text).1, faults, "{word}");
    }
}

#[test]
fn a_scenery_may_ask_not_to_take_events_by_the_names_of_tracks() {
    let text = cell("c") + &track("t", "") + "event t:event1 updatevalues 0 c x * * endevent ";
    let events = |text: &str| {
        let program = link(text);
        program.tracks[0].driven[1].len()
    };
    assert_eq!(events(&text), 1);
    // wherever it is written, for the tracks look for their events at the end
    assert_eq!(events(&(text.clone() + "config hiddenevents 0 endconfig")), 0);
    assert_eq!(
        events(&(text + "config hiddenevents 0 hiddenevents 1 endconfig")),
        1
    );
}

#[test]
fn a_multiple_which_leads_its_name_runs_with_its_comparison_off() {
    let text = cell("c")
        + "event other updatevalues 0 c x * * endevent
           event a multiple 0 c other condition memcompare x 1 1 endevent
           event a multiple 0 c other condition memcompare y 1 1 endevent";
    let program = link(&text);
    assert_eq!(runs(&program, "a"), [true, true]);
    let compares: Vec<bool> = (program.events.iter())
        .filter_map(|event| match &event.act {
            Act::Multiple { test, .. } => Some(!test.comparison.is_empty()),
            _ => None,
        })
        .collect();
    assert_eq!(compares, [false, true]);
}

#[test]
fn of_some_names_only_the_first_event_is_kept() {
    let repeated = |name: &str| {
        let event = format!("event {name} updatevalues 0 c x * * endevent ");
        runs(&link(&(cell("c") + &event + &event)), name)
    };
    for name in [
        "#setradiochannel2",
        "w5_lineinfo:",
        "przejazd_warning",
        "sem_a_shp",
    ] {
        assert_eq!(repeated(name), [true], "{name}");
    }
    for name in ["set#radio", "sem_a_shp_on", "lineinfo", "warning"] {
        assert_eq!(repeated(name), [false, true], "{name}");
    }
}

#[test]
fn a_command_which_follows_another_of_its_name_goes_into_the_queue() {
    let sign = "event a putvalues 0 none 1 2 3 SetVelocity 40 0 endevent ";
    let program = link(&format!(
        "{sign}{sign}event b putvalues 0 none 1 2 3 word 40 0 endevent"
    ));
    assert_eq!(
        [0, 1, 2].map(|id| program.is_passive(EventId(id))),
        [true, false, false]
    );
}

#[test]
fn a_target_which_is_missing_turns_its_event_off() {
    let model = "node -1 0 m model 1 2 3 0 m.t3d none endmodel ";
    let base = cell("c") + model + &track("t", "");
    for (event, wanted, name) in [
        ("updatevalues 0 c|nothing x * *", "memory cell", "nothing"),
        ("copyvalues 0 c nothing", "memory cell", "nothing"),
        ("copyvalues 0 c", "memory cell", "none"),
        ("getvalues 0 nothing", "memory cell", "nothing"),
        ("whois 0 nothing", "memory cell", "nothing"),
        ("switch 0 c 1", "track", "c"),
        ("trackvel 0 c 40", "track", "c"),
        ("sound 0 m 1", "sound", "m"),
        ("lights 0 t 1", "model", "t"),
        ("voltage 0 m 3000", "power source", "m"),
        ("visible 0 nothing 1", "node", "nothing"),
        ("texture 0 t 1 skin none", "model", "t"),
        ("animation 0 m rotate missing 0 0 1 1", "submodel", "missing"),
    ] {
        let program = link(&format!("{base}event e {event} endevent"));
        assert_eq!(runs(&program, "e"), [false], "{event}");
        assert_eq!(
            problems(&program),
            [format!("the event \"e\" can't find the {wanted} \"{name}\"")],
            "{event}"
        );
        assert!(program.faults()[0].at.to_string().contains("test.scn"));
    }
    for event in [
        "updatevalues 0 none x * *",
        "visible 0 m|t 1",
        "animation 0 m rotate arm 0 0 1 1",
        "disconnector 0 nothing open",
        "lights 0 m 1",
        "message 0 none hello",
    ] {
        let program = link(&format!("{base}event e {event} endevent"));
        assert_eq!(
            (runs(&program, "e"), problems(&program)),
            (vec![true], vec![]),
            "{event}"
        );
    }
}

#[test]
fn the_name_none_begins_an_event_which_never_runs_but_a_multiple_does() {
    let program = link(
        &(cell("c")
            + "event none_a updatevalues 0 c x * * endevent
               event none_b multiple 0 c none_a condition memcompare x * * endevent"),
    );
    assert_eq!(runs(&program, "none_a"), [false]);
    assert_eq!(runs(&program, "none_b"), [true]);
    let Act::Multiple { children, test, .. } = &program.events[1].act else {
        panic!("it is a multiple");
    };
    // a child of such a name is left out as well
    assert!(children.is_empty() && test.comparison.is_empty());
}

#[test]
fn a_multiple_does_without_what_is_missing() {
    let base = cell("c") + &track("t", "") + "event x message 0 none x endevent ";
    let of = |event: &str| {
        let program = link(&format!("{base}event m multiple 0 {event} endevent"));
        let Act::Multiple { children, test, .. } = &program.events[1].act else {
            panic!("it is a multiple");
        };
        let said = problems(&program);
        (children.len(), test.clone(), said)
    };
    let (children, _, said) = of("none x y else x");
    assert_eq!(children, 2);
    assert_eq!(said, ["the event \"m\" can't find the event \"y\""]);
    // a comparison with one cell missing is off for all of them
    let (_, test, said) = of("c|nothing x condition memcompare a * *");
    assert!(test.comparison.is_empty() && test.cells.len() == 1);
    assert_eq!(said.len(), 2);
    // a target which isn't a track turns the test of the tracks off
    let (_, test, said) = of("t|c x condition trackfree");
    assert!(!test.free && test.tracks.len() == 1);
    assert_eq!(
        said,
        ["the event \"m\" tests \"c\", which isn't a track, so the test passes every time"]
    );
    let (_, test, said) = of("t x condition trackoccupied");
    assert!(test.occupied && said.is_empty());
    let (_, _, said) = of("none x condition trackfree");
    assert!(said[0].contains("no track to test"));
}

#[test]
fn an_event_which_reads_a_signal_is_read_ahead() {
    let with = |text: &str| {
        let program = link(&format!(
            "node -1 0 c memcell 0 0 0 {text} 40 0 none endmemcell event e getvalues 0 c endevent"
        ));
        program.is_passive(EventId(0))
    };
    for (text, passive) in [
        ("SetVelocity", true),
        ("ShuntVelocity", true),
        ("SetProximityVelocity", true),
        ("OutsideStation", false),
        ("Timetable:x", false),
        ("setvelocity", false),
    ] {
        assert_eq!(with(text), passive, "{text}");
    }
}

#[test]
fn a_track_sets_off_the_events_it_names_and_those_named_after_it() {
    let events = "event a message 0 none a endevent
        event t:event1 message 0 none b endevent
        event t:eventall0 message 0 none c endevent ";
    let text = track("t", "event1 a event1 nothing eventall2 a") + &track("u", "") + events;
    let program = link(&text);
    let of = |which, driven| program.track_events(TrackId(0), which, driven).to_vec();
    assert_eq!(of(Passage::ByStart, true), [EventId(0), EventId(1)]);
    assert_eq!(of(Passage::Standing, false), [EventId(2)]);
    assert_eq!(of(Passage::ByEnd, false), [EventId(0)]);
    assert_eq!(of(Passage::ByEnd, true), []);
    assert!(program.has_track_events(TrackId(0)) && !program.has_track_events(TrackId(1)));
    assert_eq!(program.track_events(TrackId(9), Passage::ByEnd, true), []);
    let options = Options {
        events_by_track_name: false,
        ..Options::default()
    };
    let program = link_with(&text, options);
    assert_eq!(
        program.track_events(TrackId(0), Passage::ByStart, true),
        [EventId(0)]
    );
}

#[test]
fn an_area_is_never_inside_of_itself() {
    let program = link(
        &(track("t", "isolated a")
            + "isolated a t nothing endisolated
               area b a endarea area c b endarea area a c endarea area d d endarea"),
    );
    let parent = |name: &str| {
        let parent = program.sections[program.section(name).unwrap().index()].parent?;
        Some(program.section_name(parent)?.to_string())
    };
    assert_eq!(parent("a").as_deref(), Some("b"));
    assert_eq!(parent("b").as_deref(), Some("c"));
    assert_eq!((parent("c"), parent("d")), (None, None));
    let said = problems(&program);
    assert_eq!(said.len(), 3, "{said:?}");
    assert_eq!(said[0], "the section \"a\" can't find the track \"nothing\"");
    // every section has a cell of its name
    assert!(
        ["a", "b", "c", "d"]
            .iter()
            .all(|name| program.cell(name).is_some())
    );
}

#[test]
fn the_same_cell_twice_is_the_last_one() {
    let program = link(&(cell("c") + &cell("c")));
    let last = program.cell_count() as u32 - 1;
    assert_eq!(program.cell("c"), Some(MemCellId(last)));
    assert_eq!(program.cell_count(), BUILT_IN.len() + 2);
    assert_eq!(program.cell("__simulation.time"), Some(MemCellId(1)));
}

#[test]
fn blades_with_a_lag_are_put_in_place_before_the_start() {
    let program = link(
        &(track("t", "")
            + "event a switch 0 t 0 2.5 0.01 endevent
               event b switch 0 t 1 2.5 0.01 endevent
               event c switch 0 t 0 2.5 endevent
               event d trackvel 0 t 40 endevent
               event e trackvel 0 t 60 endevent"),
    );
    let set = Effect::Switch {
        track: TrackId(0),
        state: 0,
        speed: Some(2.5),
        lag: Some(0.01),
    };
    assert_eq!(program.setup(), [set]);
    assert_eq!(program.changing_velocity(), [TrackId(0)]);
}

#[test]
fn a_node_to_hide_is_a_model_then_a_track_then_a_wire() {
    let text = track("x", "")
        + &track("y", "")
        + "node -1 0 x model 0 0 0 0 m.t3d none endmodel event e visible 0 x|y 0 endevent";
    let Act::Visible(nodes, visible) = &link(&text).events[0].act.clone() else {
        panic!("it hides");
    };
    assert_eq!(
        (&nodes[..], *visible),
        (
            &[SceneNode::Model(InstanceId(0)), SceneNode::Track(TrackId(1))][..],
            false
        )
    );
}

#[test]
fn launchers_have_their_time_moved_and_their_names_resolved() {
    let options = Options {
        minutes_later: 90,
        ..Options::default()
    };
    let text = "event e message 0 none x endevent
        node -1 0 a eventlauncher 0 0 0 -1 none 2345 e end
        node -1 0 b eventlauncher 0 0 0 20 none -10000 e nothing condition nowhere x 1 * end
        node -1 0 c eventlauncher 900000 0 0 20 none -5 e end";
    let program = link_with(text, options);
    let timing = |index: usize| program.launchers[index].timing;
    assert_eq!(timing(0), Timing::At { hour: 1, minute: 15 });
    assert_eq!(timing(1), Timing::Once);
    assert_eq!(program.launchers[1].condition, None);
    assert_eq!(program.launchers[1].radius, 400.0);
    assert_eq!(
        problems(&program),
        [
            "the event launcher \"b\" can't find the memory cell \"nowhere\"",
            "the event launcher \"b\" can't find the event \"nothing\"",
            "the event launcher \"c\" is outside of the world",
        ]
    );
}

#[test]
fn a_program_is_told_from_another_one() {
    let one = link(&(cell("c") + "event e updatevalues 0 c x * * endevent"));
    let same = link(&(cell("c") + "event e updatevalues 0 c x * * endevent"));
    let other = link(&(cell("c") + "event e updatevalues 1 c x * * endevent"));
    assert_eq!(one.fingerprint(), same.fingerprint());
    assert_ne!(one.fingerprint(), other.fingerprint());
}

#[test]
fn the_children_of_a_multiple_can_be_listed() {
    let program = link(
        "event a message 0 none a endevent
         event b message 0 none b endevent
         event m multiple 0 none b else a missing endevent",
    );
    let children = |name: &str| -> Vec<_> {
        let event = program.event(name).unwrap();
        let children = program.children(event);
        children.map(|child| (child.event, child.otherwise)).collect()
    };
    assert_eq!(children("m"), [(EventId(1), false), (EventId(0), true)]);
    assert_eq!(children("a"), []);
    assert_eq!(program.children(EventId(99)).count(), 0);
}

#[test]
fn an_event_tells_which_switches_it_throws() {
    let program = link(
        &(track("t", "")
            + &track("u", "")
            + "event a switch 0 t 1 endevent
               event b switch 0 u 1 endevent
               event speed trackvel 0 t 40 endevent
               event route multiple 0 none a b a endevent
               event round multiple 0 none round route endevent"),
    );
    let thrown = |name: &str| program.thrown_by(program.event(name).unwrap());
    assert_eq!(thrown("a"), [TrackId(0)]);
    assert_eq!(thrown("route"), [TrackId(0), TrackId(1)]);
    assert_eq!(
        thrown("round"),
        [TrackId(0), TrackId(1)],
        "one which sets itself off ends as well"
    );
    assert_eq!(thrown("speed"), []);
    assert_eq!(program.thrown_by(EventId(99)), []);
}

#[test]
fn a_level_crossing_without_a_cell_gets_one() {
    let program = link(
        &(cell("given")
            + "event close updatevalues 0 gate:block * 1 * endevent
               origin 100 0 0
               node -1 0 Gate crossing 1 2 3 warning 900 endcrossing
               node -1 0 other crossing 5 6 7 memcell Given endcrossing
               node -1 0 third crossing 5 6 7 memcell Made endcrossing
               node -1 0 none crossing 5 6 7 endcrossing
               node -1 0 fourth crossing 5 6 7 endcrossing
               endorigin "
            + &cell("fourth:block")),
    );
    assert_eq!(problems(&program), [""; 0]);
    let place = |name: &str| {
        let cell = program.cell(name).unwrap();
        (program.cell_position(cell).unwrap(), program.is_made(cell))
    };
    assert_eq!(place("gate:block"), (DVec3::new(101.0, 2.0, 3.0), true));
    assert_eq!(place("made"), (DVec3::new(105.0, 6.0, 7.0), true));
    assert_eq!(place("given"), (DVec3::ZERO, false));
    assert_eq!(place("fourth:block"), (DVec3::ZERO, false));
    assert_eq!(program.cell("other:block"), None);
    assert_eq!(program.cell_count(), BUILT_IN.len() + 4);
    assert!(program.is_made(program.cell(BUILT_IN[0]).unwrap()));
}

#[test]
fn events_reach_the_poles_of_power_lines_as_they_do_models() {
    let pole = |name: &str, more: &str| {
        format!("node -1 0 {name} powerpole 1 2 3 90 family spun code E10/2 {more} endpowerpole ")
    };
    let model = |name: &str| format!("node -1 0 {name} model 0 0 0 0 a.t3d none endmodel ");
    let program = link(
        &("origin 100 0 0 ".to_owned()
            + &pole("Lamp", "lights 1")
            + "endorigin "
            + &model("both")
            + &pole("none", "")
            + &pole("both", "")
            + &pole("later", "")
            + &pole("lamp", "lights 0")
            + &model("later")
            + "event off lights 0 lamp|both|later 0 1 endevent
               event gone visible 0 lamp 0 endevent
               event turn animation 0 lamp rotate arm 0 90 0 10 endevent"),
    );
    assert_eq!(problems(&program), [""; 0]);
    // after the two models, in their order
    let numbers: Vec<u32> = program.poles().map(|(id, _)| id.0).collect();
    assert_eq!(numbers, [2, 3, 4, 5, 6]);
    let (place, lamp) = program.pole(InstanceId(2)).unwrap();
    assert_eq!(place, 0);
    assert_eq!((lamp.position, lamp.lights), (DVec3::new(101.0, 2.0, 3.0), 1.0));
    assert_eq!(program.pole(InstanceId(3)).unwrap().1.lights, 3.0, "on at dusk");
    assert_eq!(program.pole(InstanceId(1)), None, "a model");
    assert_eq!(program.pole(InstanceId(7)), None);
    let act = |name: &str| &program.events[program.event(name).unwrap().index()].act;
    let Act::Lights(models, lights) = act("off") else {
        panic!("it is of the lights")
    };
    // the first of two poles; the pole after the model; the model after the pole
    assert_eq!(models, &[InstanceId(2), InstanceId(4), InstanceId(1)]);
    assert_eq!(lights[..3], [Some(0.0), Some(1.0), None]);
    for (name, id) in [("lamp", 2), ("both", 4), ("later", 1)] {
        assert_eq!(program.model(name), Some(InstanceId(id)), "{name} for a script");
    }
    assert_eq!(program.hidden_models().collect::<Vec<_>>(), [InstanceId(2)]);
}

// SPDX-License-Identifier: MPL-2.0
//! Clicks on a model of a scenery from a camera far from the player, on the small made-up station of `rsz-sim`.

#[path = "../../rsz-sim/tests/common/yard.rs"]
mod station;

use rsz_app::camera::click;
use rsz_app::world::Act;
use rsz_core::PlayerId;
use rsz_core::glam::DVec3;
use rsz_sim::{FRAME, Rules, Simulation};

/// As the world does it with [`Act::Do`].
fn carry_out(simulation: &mut Simulation, me: PlayerId, act: Act) {
    let Act::Do { action, afar } = act else {
        panic!("a click is an action: {act:?}");
    };
    let done = if afar {
        simulation.act_from_afar(me, &action)
    } else {
        simulation.act(me, &action)
    };
    assert_eq!(done, Ok(()));
}

#[test]
fn a_click_from_afar_sets_off_the_first_event_and_with_shift_the_second() {
    let more = "node -1 0 gate1 eventlauncher -6 0 500 5 none 0 first second end";
    let script = "for _, name in ipairs{'first', 'second'} do
            eu07.events.event_create(name, 0, 0, function(event) print(eu07.name(event)) end)
        end";
    let rules = Rules {
        threads: Some(1),
        ..Rules::default()
    };
    let content = station::yard("far-clicks", more, &[script]);
    let mut simulation = Simulation::new(&content, rules);
    let me = simulation.enter_alone("Player", DVec3::new(-6.0, 0.0, 10.0), 0.0);
    let gate = simulation.events().program().model("gate1").expect("it is there");
    for (shift, expected) in [(false, "first"), (true, "second")] {
        carry_out(&mut simulation, me, click::on_model(gate, shift, true));
        for _ in 0..(0.2 / FRAME) as u32 {
            simulation.step();
        }
        let (lines, errors) = station::told(&mut simulation);
        assert_eq!((lines, errors), (vec![expected.to_owned()], Vec::new()));
    }
}

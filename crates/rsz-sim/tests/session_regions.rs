// SPDX-License-Identifier: MPL-2.0
//! A session on a long line whose logic is gone where nobody is.
#![cfg(feature = "net")]

mod common;
#[path = "common/long_line.rs"]
mod long_line;
#[path = "common/play.rs"]
mod play;

use common::vehicle;
use play::{Play, is_playing, push};
use rsz_core::TrackId;
use rsz_net::roles::Role;
use rsz_net::virtual_net::LineQuality;
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::regions::Settings;
use rsz_sim::{Action, Simulation};

fn released(simulation: &Simulation) -> usize {
    simulation.regions().map_or(0, |count| count.released)
}

/// A guest works a switch 20 km from everybody, and the coach goes past it and back: where the host has it, second by second.
fn play(regions: Settings) -> Vec<f64> {
    let wish = Wish {
        scenery: long_line::SCENERY.into(),
        ground: GroundDetail::None,
        vehicle_models: false,
        regions,
        ..Wish::default()
    };
    let (_folder, files) = long_line::files();
    let content = Content::load(files, &wish, &Watch::new()).expect("it can be read");
    let mut play = Play::with(content, &wish, &[]);
    let index = play.join(LineQuality::BAD);
    assert!(play.run_until(20.0, is_playing(index)));
    play.net.host.set_role(play.player(index), Role::Dispatcher);
    play.run(8.0);
    if regions.on {
        // both machines have let go of what is far from both players
        assert!(released(&play.simulation) > 1 && released(play.of(index)) > 1);
    }
    let switch: TrackId = play.simulation.network().find("daleki").expect("it is there");
    let set = |simulation: &Simulation| simulation.network().state(switch).set & 1;
    assert_eq!((set(&play.simulation), set(play.of(index))), (0, 0));
    let turn = Action::Switch {
        track: switch,
        path: 1,
    };
    let session = &mut play.net.clients[index].session;
    assert_eq!(play.clients[index].order(session, &turn), Ok(()));
    let is_turned = |play: &Play| set(&play.simulation) == 1 && set(play.of(index)) == 1;
    assert!(
        play.run_until(5.0, is_turned),
        "the switch isn't the same for all"
    );

    let coach = vehicle(&play.simulation, "wagon");
    let mut way = Vec::new();
    for speed in [200.0, 200.0, -200.0, -200.0] {
        for _ in 0..50 {
            push(&mut play.simulation, coach, speed);
            play.run(1.0);
            let places = play.places(coach);
            // the guest sees it a moment later
            assert!(places[0].distance(places[1]) < 120.0, "{places:?}");
            way.push(places[0].z);
        }
    }
    let farthest = way.iter().copied().fold(0.0, f64::max);
    assert!(farthest > 16_000.0, "it came {farthest} m far");
    if regions.on {
        let count = play.simulation.regions().expect("it goes by regions");
        assert!(count.came_back > 1 && count.let_go > 1, "{count:?}");
    }
    // who comes later has the switch as it was turned, wherever it is
    let later = play.join(LineQuality::GOOD);
    assert!(play.run_until(20.0, is_playing(later)));
    assert_eq!(set(play.of(later)), 1);
    way
}

#[test]
fn a_session_is_the_same_by_regions() {
    let by_regions = Settings {
        on: true,
        after: 5.0,
        ..Settings::default()
    };
    let (whole, parted) = std::thread::scope(|scope| {
        let whole = scope.spawn(|| play(Settings::default()));
        let parted = play(by_regions);
        (whole.join().expect("it was played"), parted)
    });
    assert_eq!(whole, parted);
}

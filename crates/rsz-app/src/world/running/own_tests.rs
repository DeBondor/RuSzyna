// SPDX-License-Identifier: MPL-2.0
//! What the player chose for themselves ([`Own`]) gets to the running world.

use rsz_launcher_core::settings::{PhysicsLog, Settings};

use super::seen_tests::Trial;
use super::*;
use crate::content::files::{mount, own_world};

#[test]
fn what_the_player_chose_reaches_the_desk_and_the_log() {
    let folder = tempfile::tempdir().expect("a folder");
    let files = mount(&own_world().expect("our own world"), None, None, false).expect("its files");
    let mut trial = Trial::begin(&files, "testowo_jazda.scn", "TEK4-007", 1).expect("it can be driven");
    trial.sits.expect("there is a desk");
    trial.world.data = Some(UserDir::open(folder.path(), &[]).expect("a folder of the player"));

    let mut settings = Settings::default();
    let keys = |trial: &Trial| {
        let desk = trial
            .world
            .simulation
            .desks()
            .get(trial.id)
            .expect("somebody is there");
        [desk.cab.settings.brake_speed, desk.cab.settings.brake_step]
    };
    trial.world.take_own(crate::settings::own(&settings));
    assert_eq!(keys(&trial), [3.0, 1.0], "those of the original without a choice");
    let logged = |trial: &Trial| trial.world.simulation.rules().drivers.physics_log;
    assert_eq!(logged(&trial), rsz_ai::PhysicsLog::Off);

    (settings.interface.brake_speed, settings.interface.brake_step) = (1.5, 0.5);
    settings.general.physics_log = PhysicsLog::All;
    trial.world.take_own(crate::settings::own(&settings));
    trial.go(1.0);
    assert_eq!(keys(&trial), [1.5, 0.5]);
    assert_eq!(logged(&trial), rsz_ai::PhysicsLog::All);
    let logs = std::fs::read_dir(folder.path().join("physicslog")).expect("the folder of the logs");
    assert!(logs.count() > 0, "something is written down");

    settings.general.physics_log = PhysicsLog::Off;
    trial.world.take_own(crate::settings::own(&settings));
    assert_eq!(logged(&trial), rsz_ai::PhysicsLog::Off);
}

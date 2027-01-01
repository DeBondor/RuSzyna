// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/Globals.cpp in the settings of the difficulty, which hold from the moment they are changed
//! Other rules for a simulation which runs. The original asks its settings in every step, so all of them hold from the next one on, but
//! those which only have a say as the scenery is made.

use rsz_physics::settings::CouplerModel;

use super::Simulation;
use crate::rules::Rules;

impl Simulation {
    /// Goes by other rules from the next frame on. Nothing is made anew, and no vehicle leaves its place.
    ///
    /// Decided once, as the simulation is made, are: the buffer stops, whether the world is curved, what the loads weigh, whether road
    /// vehicles meet at junctions, the threads, and whether others share the simulation. These stay, whatever `rules` say, and so does
    /// the log of the physics, which has [`Simulation::log_physics`]. [`Simulation::rules`] tells what came of it.
    pub fn set_rules(&mut self, mut rules: Rules) {
        let before = &self.rules;
        rules.physics.buffer_stops = before.physics.buffer_stops;
        rules.physics.curved_world = before.physics.curved_world;
        rules
            .physics
            .load_weights
            .clone_from(&before.physics.load_weights);
        rules.vehicles.road_junctions = before.vehicles.road_junctions;
        rules.vehicles.networked = before.vehicles.networked;
        rules.vehicles.coarse_roads &= !before.vehicles.networked;
        rules.vehicles.replicas_collide = before.vehicles.replicas_collide;
        rules.drivers.physics_log = before.drivers.physics_log;
        rules.threads = before.threads;
        if !rules.vehicles.friction.is_finite() {
            rules.vehicles.friction = before.vehicles.friction;
        }

        let vehicles = &mut self.rail.vehicles;
        let mut settings = rules.vehicles;
        // an event may have made the rails slippery since: that holds until somebody chooses another friction
        settings.friction = if rules.vehicles.friction == before.vehicles.friction {
            vehicles.settings().friction
        } else {
            rules.vehicles.friction * self.content.friction
        };
        settings.replicas_collide = vehicles.settings().replicas_collide;
        vehicles.set_settings(settings);

        let ids = vehicles.ids();
        let fleet = vehicles.fleet_mut();
        let physics = fleet.settings_mut();
        let derails_otherwise = physics.derailment != rules.physics.derailment;
        *physics = rsz_physics::Settings {
            air_temperature: physics.air_temperature,
            load_weights: std::mem::take(&mut physics.load_weights),
            ..rules.physics.clone()
        };
        for id in ids {
            if rules.physics.couplers != CouplerModel::Marked {
                fleet.set_coupler_physics(id, false);
            }
            if derails_otherwise && let Some(body) = fleet.vehicle_mut(id) {
                // what the criteria held over is of a stretch long left behind, for nobody watched since
                body.state.derailment.monitor.reset();
            }
        }
        self.rail.driver_settings = rules.drivers;
        self.wildlife.allow(rules.animals);
        self.desks.set_debug(rules.physics.debug);
        self.rules = rules;
    }
}

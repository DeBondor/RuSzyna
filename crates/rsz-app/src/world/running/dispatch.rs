// SPDX-License-Identifier: MPL-2.0
//! What of the routes of a dispatcher and of the obstacles of an instructor the running world tells and shows.

use std::sync::Arc;

use rsz_core::VehicleId;
use rsz_sim::signals::RouteNews;
use rsz_sim::{Right, Simulation};

use super::RunningWorld;
use crate::text::{say, say_with};
use crate::world::News;
use crate::world::scene::ObstacleScene;

impl RunningWorld {
    /// Something became of a route. Who works the signals hears of it while they look at the map; that one broke they hear anyway. A
    /// scenery may set routes too, and nobody who drives wants to read of each.
    pub(super) fn tell_route(&mut self, number: u32, news: RouteNews) {
        let is_theirs = self.simulation.has_right(self.me, Right::Signals);
        if !is_theirs || (news != RouteNews::Broken && !self.reporter.shows_map()) {
            return;
        }
        let key = match news {
            RouteNews::Locked => "route.locked",
            RouteNews::Cleared => "route.cleared",
            RouteNews::Entered => "route.entered",
            RouteNews::Over => "route.over",
            RouteNews::Broken => "route.broken",
        };
        let word = say_with(key, &[("number", &number.to_string())]);
        self.news.push(News::Say(word));
    }

    /// A train ran into an obstacle.
    pub(super) fn tell_hit(&mut self, obstacle: u32, vehicle: VehicleId) {
        let mut all = self.simulation.dispatch().obstacles().iter();
        let name = all
            .find(|known| known.number == obstacle)
            .map(|known| &*known.name);
        let train = self.simulation.vehicles().vehicle(vehicle);
        let train = train.map(|vehicle| vehicle.name().to_uppercase());
        self.news.push(News::Say(match (name, train) {
            (Some(name), Some(train)) => say_with("obstacle.hit", &[("name", name), ("vehicle", &train)]),
            _ => say("obstacle.hit_unknown"),
        }));
    }

    /// Looks for the models of obstacles which were put down. As long as there is none it is only seen that there is none.
    pub(super) fn follow_obstacles(&mut self) {
        let now = self.simulation.dispatch().obstacles();
        let known = self.obstacles.iter().map(|obstacle| obstacle.number);
        if now.iter().map(|obstacle| obstacle.number).eq(known) {
            return;
        }
        self.obstacles = placed(&self.simulation, &self.content.files, &self.obstacles);
    }
}

/// The obstacles with their models. Those of `before` keep what was found for them.
fn placed(simulation: &Simulation, files: &rsz_vfs::Vfs, before: &[ObstacleScene]) -> Arc<[ObstacleScene]> {
    let place = |obstacle: &rsz_sim::signals::Obstacle| {
        if let Some(known) = before.iter().find(|known| known.number == obstacle.number) {
            return known.clone();
        }
        let place = obstacle.place(files).filter(|place| place.path.is_some());
        if place.is_none() {
            tracing::warn!("the obstacle {} has no model: {}", obstacle.name, obstacle.model);
        }
        ObstacleScene {
            number: obstacle.number,
            place: place.map(Arc::new),
        }
    };
    simulation.dispatch().obstacles().iter().map(place).collect()
}

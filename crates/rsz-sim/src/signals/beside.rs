// SPDX-License-Identifier: MPL-2.0
//! The routes and the obstacles on the machines which play along: the one which leads tells what changes of them.

use serde::{Deserialize, Serialize};

use super::routes::{Dispatch, RouteNews, SetRoute};
use super::tools::Obstacle;
use crate::happening::Happening;
use crate::sim::Simulation;

/// What the machine which leads tells of the routes and the obstacles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DispatchNews {
    /// Nothing known before counts any more: all of it follows.
    Anew,
    /// A route is new, or is so now.
    Route(SetRoute),
    /// A route is gone.
    RouteGone(u32),
    /// An obstacle is new, or is so now.
    Obstacle(Obstacle),
    /// An obstacle is gone.
    ObstacleGone(u32),
    /// Something became of a route.
    Told(u32, RouteNews),
}

impl Dispatch {
    /// What has to be told of it to who knows an earlier state.
    pub(crate) fn changes_since(&self, earlier: &Self) -> Vec<DispatchNews> {
        let mut news = Vec::new();
        for route in &earlier.routes {
            if !self.routes.iter().any(|own| own.number == route.number) {
                news.push(DispatchNews::RouteGone(route.number));
            }
        }
        for obstacle in &earlier.obstacles {
            if !self.obstacles.iter().any(|own| own.number == obstacle.number) {
                news.push(DispatchNews::ObstacleGone(obstacle.number));
            }
        }
        let routes = self.routes.iter().filter(|route| !earlier.routes.contains(route));
        news.extend(routes.cloned().map(DispatchNews::Route));
        let obstacles = self.obstacles.iter();
        let obstacles = obstacles.filter(|obstacle| !earlier.obstacles.contains(obstacle));
        news.extend(obstacles.cloned().map(DispatchNews::Obstacle));
        news
    }
}

/// Puts something into a list by its number, over what has the same one.
fn put<T>(all: &mut Vec<T>, new: T, number: impl Fn(&T) -> u32) {
    match all.iter_mut().find(|known| number(known) == number(&new)) {
        Some(known) => *known = new,
        None => all.push(new),
    }
}

impl Simulation {
    /// Follows the machine which leads.
    pub(crate) fn hear_dispatch(&mut self, news: DispatchNews) {
        let mut now = self.dispatch.clone();
        match news {
            DispatchNews::Anew => now = Dispatch::default(),
            DispatchNews::Route(route) => {
                now.given = now.given.max(route.number);
                put(&mut now.routes, route, |route| route.number);
            }
            DispatchNews::RouteGone(number) => now.routes.retain(|route| route.number != number),
            DispatchNews::Obstacle(obstacle) => {
                now.given = now.given.max(obstacle.number);
                put(&mut now.obstacles, obstacle, |obstacle| obstacle.number);
            }
            DispatchNews::ObstacleGone(number) => now.obstacles.retain(|known| known.number != number),
            DispatchNews::Told(number, news) => {
                self.rail.out.push(Happening::Route { number, news });
                return;
            }
        }
        match now.sound(&self.rail.network, &self.content.program) {
            Some(now) => self.dispatch = now,
            None => tracing::warn!("a route or an obstacle of the host makes no sense"),
        }
    }
}

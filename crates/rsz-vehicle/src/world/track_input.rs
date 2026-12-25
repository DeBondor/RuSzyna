// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/update.cpp (computeTrackShape, updateTrackParameters), vehicle/dynamic/weather.cpp (snow_on_track, rails_on_track, weather_around)
//! What the physics of a vehicle has to know of the track and the weather around it.

use std::f64::consts::{PI, TAU};

use rsz_core::glam::DVec2;
use rsz_core::{TrackId, VehicleId, math};
use rsz_dynamics::derailment::TrackDamage;
use rsz_dynamics::weather::{self, Railhead};
use rsz_physics::input::{TrackShape, TrackSurface, Weather};
use rsz_scenery::{Surroundings as Around, Way};
use rsz_track::{Follower, Network};

use super::vehicle::SnowUnder;
use super::{Settings, Surroundings, VehicleWorld, WeatherAround, WorldVehicle};
use crate::snow_wake::{self, Conditions};

/// Slower than this a vehicle leaves the snow and the dirt on the rails \[m/s\].
const MOVING: f64 = 0.05;
/// How far around an axle the snow it runs into is looked for \[m\].
const SNOW_AHEAD: f64 = 1.5;
/// Around a place on a track the wheels and the ploughs count for it so far \[m\].
const SLACK: f64 = 1.0;
/// So much snow on the track flies around the running gear as in a snowfall \[m\].
const FULL_SNOW: f64 = 0.05;

/// The kinds of vehicles which may use a track, as the bits of the original.
fn category(way: Way) -> u8 {
    match way {
        Way::Rail => 1,
        Way::Road => 2,
        Way::Water => 4,
    }
}

fn is_tunnel(network: &Network, track: Option<TrackId>) -> bool {
    track
        .and_then(|track| network.track(track))
        .is_some_and(|track| track.surroundings == Around::Tunnel)
}

/// The axles which are on tracks of trains, as the track, the path and the distance. The roads keep their snow as they are.
fn on_rails(axles: &[Follower; 2], network: &Network) -> impl Iterator<Item = (TrackId, u8, f64)> {
    axles.iter().filter_map(|axle| {
        let track = axle.track()?;
        (network.track(track)?.way == Way::Rail).then(|| (track, axle.path(), axle.distance()))
    })
}

/// The radius of the curve a vehicle is on, by how its axles are turned against each other, positive or negative by its side
/// \[m\]. 0: straight.
fn radius(front_heading: f64, rear_heading: f64, bogie_distance: f64) -> f64 {
    let mut turned = front_heading - rear_heading;
    if turned == 0.0 || turned.abs() > 15000.0 {
        return 0.0;
    }
    if turned > PI {
        turned -= TAU;
    } else if turned < -PI {
        turned += TAU;
    }
    if turned == 0.0 {
        0.0
    } else {
        -0.5 * bogie_distance / math::sin(turned * 0.5)
    }
}

impl WorldVehicle {
    /// The shape of the track under it (`computeTrackShape`).
    pub(super) fn track_shape(&self, network: &Network) -> TrackShape {
        let [front, rear] = self.axles();
        let wheels = &self.stock.definition.fiz.wheels;
        let bend = 0.5 * (front.uneven_bend(network) + rear.uneven_bend(network));
        TrackShape {
            radius: radius(
                f64::from(front.placement().heading),
                f64::from(rear.placement().heading),
                wheels.bogie_distance,
            ),
            length: 1.0,
            slope: -self.state.frame.front.y,
            superelevation: (f64::from(rear.placement().roll) + f64::from(front.placement().roll)) * 0.5,
            uneven_curvature: bend.dot(self.state.frame.left),
            uneven_cross: self.uneven_underway(network).cross,
            buckle_curvature: 0.5
                * (front.buckle_curvature(network, wheels.bogie_axle_distance)
                    + rear.buckle_curvature(network, wheels.bogie_axle_distance)),
        }
    }

    /// How uneven the track it is counted on is as a whole, away from its ends where it comes to the next one
    /// (`uneven_underway`).
    pub(super) fn uneven_underway(&self, network: &Network) -> rsz_track::Amounts {
        self.track().map_or_else(Default::default, |track| {
            let path = network.state(track).set & 1;
            let length = network
                .track(track)
                .map_or(0.0, |track| track.path(path).length());
            network.uneven_at(track, path, 0.5 * length)
        })
    }

    /// The friction the track has dry, and as it is now (`rails_on_track`).
    fn friction(
        &self,
        track: TrackId,
        settings: (&Settings, &weather::Settings),
        around: &Surroundings<'_>,
    ) -> (f64, f64) {
        let (settings, physics) = settings;
        let network = &*around.network;
        let own = network.friction(track, |cell| (around.cells)(cell));
        // in single precision, as the original has both
        let dry = f64::from(own * settings.friction);
        let rail = network.track(track).is_some_and(|track| track.way == Way::Rail);
        if !physics.enabled || !physics.adhesion || !rail {
            return (
                dry,
                weather::plain_friction(own, settings.friction, around.weather.friction),
            );
        }
        let factor = on_rails(self.axles(), network)
            .map(|(track, _, distance)| {
                // a tunnel keeps its rails dry and clean
                let open = !is_tunnel(network, Some(track));
                let snow = if open && settings.snow {
                    network.snow_at(track, distance, SLACK, &around.weather.snowfall)
                } else {
                    0.0
                };
                let rails = if open {
                    around.weather.rails
                } else {
                    Railhead::default()
                };
                weather::adhesion_factor(physics, &rails, snow, network.since_wheels(track, distance))
            })
            // the worse of the two: the leading axle, on the rail no wheels went over lately
            .fold(1.0, f64::min);
        (dry, dry * factor)
    }

    /// The weather it goes through (`weather_around`), with so much snow on the track \[m\].
    fn weather(&self, enabled: bool, around: &WeatherAround, snow: f64, network: &Network) -> Weather {
        let mut weather = Weather {
            rain: 0.0,
            snow: 0.0,
            temperature: around.temperature,
            wind_along: 0.0,
            wind_across: 0.0,
            air_density: weather::air_density(around.temperature),
        };
        // in a tunnel no rain, no snow and no wind
        if !enabled || is_tunnel(network, self.track()) {
            return weather;
        }
        let falling = around.falling.clamp(0.0, 1.0);
        let lying = (snow / FULL_SNOW).clamp(0.0, 1.0);
        (weather.rain, weather.snow) = if around.snowing {
            (0.0, falling)
        } else {
            (falling, 0.0)
        };
        // the snow around the running gear: falling, blown along the ground, thrown up from the track
        weather.snow = weather.snow.max(around.blowing).max(lying);
        let front = self.state.frame.front;
        let front = DVec2::new(front.x, front.z);
        let length = front.length();
        if length > 1e-3 {
            let front = front / length;
            let air = DVec2::new(around.wind.x, around.wind.z);
            weather.wind_along = air.dot(front);
            weather.wind_across = (air.x * front.y - air.y * front.x).abs();
        }
        weather
    }
}

impl VehicleWorld {
    /// Gives the physics of a vehicle the track under it and the weather around it, and takes the snow off that track
    /// (`updateTrackParameters`). In the order of the vehicles: those behind find the track cleared.
    pub(super) fn take_track(&mut self, id: VehicleId, around: &mut Surroundings<'_>) {
        let Some(velocity) = self.fleet.vehicle(id).map(|body| body.state.body.velocity) else {
            return;
        };
        let settings = self.settings;
        let physics = self.fleet.settings().weather;
        let Some(vehicle) = self.vehicle(id) else { return };
        let Some(track) = vehicle.track() else { return };
        let Some(source) = around.network.track(track) else {
            return;
        };
        let moving = velocity.abs() > MOVING;
        let shape = vehicle.track_shape(around.network);
        let (friction_dry, friction) = vehicle.friction(track, (&settings, &physics), around);
        let (width, way, quality) = (f64::from(source.width), source.way, source.quality);

        // the rails are read before the snow is pushed off them, as the axles meet them
        let axles: Vec<_> = on_rails(vehicle.axles(), around.network).collect();
        let snowfall = around.weather.snowfall;
        if moving && physics.enabled && physics.adhesion && way == Way::Rail {
            for &(track, path, distance) in &axles {
                around.network.wheels_over(track, path, distance);
            }
        }
        let mut damage = TrackDamage(around.network.state(track).damage);
        // a derailer runs the vehicle off the rails as its leading axle gets onto it, not only once the trailing one does
        if vehicle.track_without_rails(around.network).is_some() {
            damage.0 |= TrackDamage::NO_RAIL.0;
        }
        let (mut snow, mut under) = (0.0_f64, SnowUnder::default());
        if settings.snow {
            for &(track, path, distance) in &axles {
                // to either side, without the slack of the passage: behind the axle it's cleared, before it not yet
                for beside in [distance + SNOW_AHEAD, distance - SNOW_AHEAD] {
                    under.ahead = under
                        .ahead
                        .max(around.network.snow_at(track, beside, 0.0, &snowfall));
                }
                snow = snow.max(around.network.snow_at(track, distance, SLACK, &snowfall));
                if moving {
                    around.network.clear_snow(track, path, distance, &snowfall);
                }
            }
            // the vehicles behind the first one go over the track it cleared, and still lift the snow beside it. None lies
            // beside a track in a tunnel
            let beside = if is_tunnel(around.network, Some(track)) {
                0.0
            } else {
                snowfall.depth
            };
            under.lifted = snow_wake::lifted(under.ahead, beside);
            under.thrown = snow_wake::strength(&Conditions {
                speed: velocity,
                snow: under.lifted,
                loose: around.weather.loose,
                wetness: around.weather.wetness,
            });
        } else if moving && settings.clears(&snowfall) {
            // it holds nobody back, and is seen all the same
            for &(track, path, distance) in &axles {
                around.network.clear_snow(track, path, distance, &snowfall);
            }
        }
        let surface = TrackSurface {
            id: Some(track),
            width,
            friction,
            friction_dry,
            category: category(way),
            quality,
            damage,
            max_speed: around.network.velocity(track),
            snow,
            snow_density: if snow > 0.0 {
                around.weather.snow_density
            } else {
                0.0
            },
        };
        let weather = vehicle.weather(physics.enabled, &around.weather, snow, around.network);
        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        vehicle.state.snow = under;
        let input = &mut vehicle.state.input;
        (input.shape, input.track, input.weather) = (shape, surface, weather);
        let input = *input;
        self.fleet.set_input(id, input);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::near;

    #[test]
    fn a_curve_has_the_radius_by_the_turn_between_the_axles() {
        assert_eq!(radius(0.5, 0.5, 10.0), 0.0);
        // 10 m of an arc of 100 m: the chord is a bit shorter than the arc
        assert!(near(radius(0.1, 0.0, 10.0), -100.041_67));
        assert!(near(radius(0.0, 0.1, 10.0), 100.041_67));
        // around the turn from pi to -pi
        assert!(near(radius(PI - 0.05, -PI + 0.05, 10.0), 100.041_67));
        assert!(near(radius(-PI + 0.05, PI - 0.05, 10.0), -100.041_67));
    }
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/locallights.cpp (gather_cab_lights, gather_compartments, add_compartment), rendering/common/skyocclusion.cpp (vehicle_light_level)
//! The light of cabs and compartments, the cab light goes from wall to wall in, and how dark it is where the vehicles are.

use rsz_core::Frame;
use rsz_core::glam::{DVec3, Vec3};
use rsz_render::frame::{Lamp, LampShape, Shade};
use rsz_render::lamps::{CabSpace, LightMeter};
use rsz_scenery::Surroundings;

use super::Round;
use super::known::Room;
use crate::world::scene::{VehicleModel, VehicleScene};

/// The lamps of vehicles nearer than this light, metres.
const REACH: f64 = 300.0;
/// Strength of the lamp of a cab, and of that of a compartment.
const CAB: f32 = 1.5;
const COMPARTMENT: f32 = 1.0;
/// The light of the fire of a steam locomotive through its door wide open: its colour, linear, with its strength, and its reach, metres.
/// That of a black body of some 1300 K is so red.
const FIRE: Vec3 = Vec3::new(3.0, 0.9, 0.12);
const FIRE_REACH: f32 = 8.0;
/// Light under this isn't worth it, and none goes farther than this, metres.
const LEAST: f32 = 0.01;
const FARTHEST: f32 = 60.0;
/// Between these brightnesses of the scene the lamps of compartments fade in.
const DUSK: f32 = 0.325;
const DAY: f32 = 1.0;
/// A room longer than this isn't one where light goes from wall to wall, metres.
const ROOM: f32 = 9.0;
/// So long is a cab in a model which holds those of both ends, metres.
const CAB_DEPTH: f32 = 4.0;
/// Vehicles asked about the light at their places, the nearest ones.
const ASKED: usize = 32;
/// The share of sun and sky in a tunnel and in a canyon (`fShade`), for cards which don't work it out.
const TUNNEL: Shade = Shade { sun: 0.2, sky: 0.2 };
const CANYON: Shade = Shade { sun: 0.65, sky: 0.65 };

/// The light of lamps and its absence.
#[derive(Debug, Default)]
pub struct Lights {
    meter: LightMeter,
    /// The vehicles asked about last, in the order of the answers.
    asked: Vec<rsz_core::VehicleId>,
    lamps: Vec<Lamp>,
    cab: Option<CabSpace>,
    /// How bright it is around the detailed cab the player sits in.
    daylight: Option<f32>,
    shade: Shade,
}

/// The colour of a lamp of a vehicle, linear.
fn linear(colour: [f32; 3]) -> Vec3 {
    Vec3::from(colour).max(Vec3::ZERO).powf(2.2)
}

fn smoothstep(from: f32, to: f32, value: f32) -> f32 {
    let share = ((value - from) / (to - from)).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// The distance light of a colour falls under what is worth it at.
fn range_of(colour: Vec3) -> f32 {
    (colour.max_element() / LEAST).sqrt().min(FARTHEST)
}

/// The lamp of a room at the middle of its box, in the frame of the vehicle, with its colour and its reach. It goes out of the windows a
/// little; no shadows keep it in, so it doesn't reach far.
fn of_compartment(room: &Room, colour: Vec3) -> Option<(Vec3, f32)> {
    if room.has_lights || room.half.max_element() <= 0.0 || colour.max_element() <= LEAST {
        return None;
    }
    let farthest = range_of(colour).min(15.0);
    let range = (room.half.length() * 1.5).clamp(farthest.min(2.0), farthest);
    Some((room.centre, range))
}

/// The lamp under the ceiling of a cab: its place in the frame of the vehicle and its reach.
fn of_cab(room: &Room) -> (Vec3, f32) {
    let up = (room.half.y - 0.25).max(0.0);
    (
        room.centre + Vec3::Y * up,
        (room.half.length() * 1.25).clamp(2.5, 8.0),
    )
}

/// The cab at an end of a model which holds those of both ends: 1 the front one, 2 the rear one.
fn end_of(room: Room, cab: u8) -> Room {
    if room.half.z * 2.0 <= ROOM || cab == 0 {
        return room;
    }
    let sign = if cab == 2 { -1.0 } else { 1.0 };
    let half = Vec3::new(room.half.x, room.half.y, CAB_DEPTH * 0.5);
    Room {
        centre: room.centre + Vec3::Z * sign * (room.half.z - half.z),
        half,
        ..room
    }
}

impl Lights {
    /// How much of the light of the sky and the sun gets to a vehicle, 0 to 1.
    pub fn level(&self, vehicle: &VehicleScene) -> f32 {
        let place = self.asked.iter().position(|id| *id == vehicle.id);
        let level = place.map_or(1.0, |place| self.meter.light(place).whole());
        if vehicle.works.in_tunnel {
            level.min(TUNNEL.sun)
        } else {
            level
        }
    }

    /// How much of the sky a vehicle sees, 0 to 1.
    pub fn sky(&self, vehicle: &VehicleScene) -> f32 {
        let place = self.asked.iter().position(|id| *id == vehicle.id);
        place.map_or(1.0, |place| self.meter.light(place).sky)
    }

    /// Goes on to a scene.
    pub(super) fn update(&mut self, round: &Round<'_>) {
        self.ask(round);
        self.lamps.clear();
        self.cab = None;
        self.daylight = None;
        for vehicle in &round.scene.vehicles {
            let away = vehicle.motion.pose.position.distance(round.eye);
            if away > REACH + vehicle.kind.length() * 0.5 {
                continue;
            }
            self.light_vehicle(round, vehicle);
        }
        self.shade = if round.finds_dark_places {
            Shade::default()
        } else {
            shade_at(round)
        };
    }

    fn ask(&mut self, round: &Round<'_>) {
        let mut near: Vec<(f64, &VehicleScene)> = round
            .scene
            .vehicles
            .iter()
            .map(|vehicle| (vehicle.motion.pose.position.distance_squared(round.eye), vehicle))
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.truncate(ASKED);
        // the answers go by the places in the list, so the list stays in one order while the same vehicles are near
        near.sort_by_key(|(_, vehicle)| vehicle.id);
        self.asked = near.iter().map(|(_, vehicle)| vehicle.id).collect();
        let places: Vec<DVec3> = near
            .iter()
            // at the height of the windows
            .map(|(_, vehicle)| vehicle.motion.pose.to_parent(DVec3::Y * 1.5))
            .collect();
        self.meter.ask(&places);
    }

    fn light_vehicle(&mut self, round: &Round<'_>, vehicle: &VehicleScene) {
        let riding = round.scene.player.map(|player| player.frame) == Some(Frame::Vehicle(vehicle.id));
        let pose = vehicle.motion.pose;
        let light = round.luminance * self.level(vehicle);
        let colour = linear(vehicle.kind.def.mmd.internal.interior_light);
        let mut add = |place: Vec3, colour: Vec3, range: f32, shadows: bool| {
            self.lamps.push(Lamp {
                position: pose.to_parent(place.as_dvec3()),
                colour,
                radius: 0.05,
                range,
                shape: LampShape::Point,
                shadows,
                beam: 0.0,
            });
        };
        let room_of = |which| {
            let model = round.trains.model_of(vehicle, which)?;
            round.known.get(&model)?.whole
        };
        if let Some(fire) = vehicle.works.fire.filter(|fire| fire.light > 0.0) {
            // in the model with the best of the cabs first; lost in the daylight as the lamp of a cab
            let models = vehicle.kind.models.iter().map(|(which, _)| *which);
            let cabs = models
                .clone()
                .filter(|which| matches!(which, VehicleModel::Cab(_)));
            let place = cabs
                .chain([VehicleModel::Interior, VehicleModel::Main])
                .find_map(|which| round.known.get(&round.trains.model_of(vehicle, which)?)?.fire);
            let strength = fire.light * (1.25 - light).clamp(0.0, 1.0);
            if let Some(place) = place.filter(|_| strength > LEAST) {
                add(place, FIRE * strength, FIRE_REACH, riding);
            }
        }
        // the detailed cab in which the player sits, or the one they look at from near
        let mut own_cab = None;
        if riding && let Some((which, number)) = round.trains.cab_at(vehicle, round.eye) {
            self.daylight = Some(light);
            let level = vehicle
                .works
                .cabs
                .get(usize::from(number))
                .copied()
                .unwrap_or(0.0);
            if let Some(room) = room_of(which).map(|room| end_of(room, number)) {
                own_cab = Some(number);
                self.cab = Some(CabSpace {
                    transform: pose.matrix(),
                    low: room.centre - room.half,
                    high: room.centre + room.half,
                });
                // lost in the daylight; a cab with light points of its own is lit by those
                let level = level * (1.25 - light).clamp(0.0, 1.0);
                if level > 0.0 && !room.has_lights {
                    let (place, range) = of_cab(&room);
                    add(place, colour * (level * CAB), range, true);
                }
            }
        }
        if riding
            && self.cab.is_none()
            && let Some(room) = room_of(VehicleModel::Interior).filter(|room| room.half.z * 2.0 < ROOM)
        {
            self.cab = Some(CabSpace {
                transform: pose.matrix(),
                low: room.centre - room.half,
                high: room.centre + room.half,
            });
        }
        let dark = 1.0 - smoothstep(DUSK, DAY, light);
        let Some(interior) = round.trains.model_of(vehicle, VehicleModel::Interior) else {
            return;
        };
        let Some(known) = round.known.get(&interior).filter(|_| dark > 0.0) else {
            return;
        };
        for section in vehicle
            .works
            .sections
            .iter()
            .filter(|section| section.level > 0.0)
        {
            let Some(room) = known.rooms.get(&section.submodel.to_lowercase()) else {
                continue;
            };
            let is_own = section.is_cab
                && own_cab.is_some_and(|cab| section.submodel.ends_with(char::from(b'0' + cab.min(9))));
            if is_own {
                continue;
            }
            let colour = colour * (section.level * COMPARTMENT * dark);
            if let Some((place, range)) = of_compartment(room, colour) {
                add(place, colour, range, false);
            }
        }
    }

    /// How bright it is around the detailed cab the player sits in, for the eye and the lights of its desk.
    pub fn daylight(&self) -> Option<f32> {
        self.daylight
    }

    /// The lamps of rooms.
    pub fn lamps(&self) -> &[Lamp] {
        &self.lamps
    }

    /// The cab the player is in.
    pub fn cab(&self) -> Option<CabSpace> {
        self.cab
    }

    /// What asks the renderer for the light at places.
    pub fn meter(&self) -> &LightMeter {
        &self.meter
    }

    /// What takes the light of the sky away around the camera, where the renderer doesn't find it out by itself.
    pub fn shade(&self) -> Shade {
        self.shade
    }
}

/// By the word of the nearest track, as the original has it without its dark places.
fn shade_at(round: &Round<'_>) -> Shade {
    let network = &round.content.network;
    let spot = network.nearest(round.eye, 9.0, |track| {
        matches!(track.surroundings, Surroundings::Tunnel | Surroundings::Canyon)
    });
    let track = spot.and_then(|spot| network.track(spot.track));
    match track.map(|track| track.surroundings) {
        Some(Surroundings::Tunnel) => TUNNEL,
        Some(Surroundings::Canyon) => CANYON,
        _ => Shade::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM_OF_TWO: Room = Room {
        centre: Vec3::new(0.0, 2.5, 4.0),
        half: Vec3::new(1.4, 1.1, 1.0),
        has_lights: false,
    };

    // of test_local_lights_characterisation.cpp: a compartment lights as far as its size, a faint one less far
    #[test]
    fn a_compartment_lights_little_more_than_itself() {
        let (place, range) = of_compartment(&ROOM_OF_TWO, Vec3::splat(0.7)).expect("a lamp");
        assert_eq!(place, ROOM_OF_TWO.centre);
        assert!((range - ROOM_OF_TWO.half.length() * 1.5).abs() < 1e-6);
        let (_, faint) = of_compartment(&ROOM_OF_TWO, Vec3::splat(0.02)).expect("a lamp");
        assert!((faint - 2.0_f32.sqrt()).abs() < 1e-6);
        assert!(of_compartment(&ROOM_OF_TWO, Vec3::splat(0.009)).is_none());
        let lit = Room {
            has_lights: true,
            ..ROOM_OF_TWO
        };
        assert!(of_compartment(&lit, Vec3::ONE).is_none(), "its own lamps do it");
    }

    #[test]
    fn the_lamp_of_a_cab_hangs_under_its_ceiling() {
        let (place, range) = of_cab(&ROOM_OF_TWO);
        assert!((place.y - (2.5 + 1.1 - 0.25)).abs() < 1e-6);
        assert!((range - 2.5526).abs() < 0.01, "{range}");
    }

    #[test]
    fn of_two_cabs_in_a_model_one_is_taken() {
        let both = Room {
            centre: Vec3::new(0.0, 2.0, 0.0),
            half: Vec3::new(1.5, 1.2, 8.0),
            ..ROOM_OF_TWO
        };
        let rear = end_of(both, 2);
        assert_eq!(
            (rear.centre.z - rear.half.z, rear.centre.z + rear.half.z),
            (-8.0, -4.0)
        );
        assert_eq!(end_of(ROOM_OF_TWO, 1), ROOM_OF_TWO);
    }

    #[test]
    fn lamps_come_up_at_dusk() {
        assert_eq!(smoothstep(DUSK, DAY, 0.2), 0.0);
        assert_eq!(smoothstep(DUSK, DAY, 1.2), 1.0);
        assert!((linear([0.9, 0.5, 0.0]).x - 0.793).abs() < 0.01);
    }
}

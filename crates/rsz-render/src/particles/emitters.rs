// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/particles.cpp, vehicle/snowwake.cpp
//! Where particles come from: the sources the application tells of, and the trains which whirl up what lies on their way.

use glam::{DVec3, Vec3};

use super::arc_settings::ArcSettings;
use super::arcing::ElectricArc;
use super::template::EmitterTemplate;

/// A source of particles as it is in a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Emitter<'a> {
    /// The same in all frames the source is in, and no other's.
    pub id: u64,
    /// What comes out of it.
    pub template: &'a EmitterTemplate,
    /// In the world. The particles of a frame are spread along the way since the last one.
    pub position: DVec3,
    /// Particles in a second: that of the template, more when an engine works hard, 0 when it stands.
    pub rate: f32,
    /// What the opacity is multiplied by. A thinner particle is gone sooner.
    pub opacity: f32,
    /// What the speed they come out with is multiplied by.
    pub speed: f32,
    /// Where they come out to, in the world. The template tells the angles from it.
    pub axis: Vec3,
    /// Added to the velocity of each, metres per second in the world: the share of the speed of a vehicle they keep.
    pub carried: Vec3,
    /// Speed of the vehicle the source is on, metres per second: the draught stops its smoke from rising. `None`: it stands on the
    /// ground, like a chimney.
    pub vehicle_speed: Option<f32>,
    /// In place of the colour of the template: the smoke of coal is black or grey by its fire.
    pub colour: Option<Vec3>,
    /// Height of the ground in the world, on which leaves lie down and sparks jump.
    pub ground: Option<f64>,
    /// It has been going for long: when it is first seen, its smoke is in the air already. For chimneys.
    pub burning: bool,
}

impl<'a> Emitter<'a> {
    /// A source on the ground, which gives what its template says.
    pub fn new(id: u64, template: &'a EmitterTemplate, position: DVec3) -> Self {
        Self {
            id,
            template,
            position,
            rate: template.spawn_rate,
            opacity: 1.0,
            speed: 1.0,
            axis: Vec3::Y,
            carried: Vec3::ZERO,
            vehicle_speed: None,
            colour: None,
            ground: None,
            burning: false,
        }
    }

    fn is_sound(&self) -> bool {
        self.position.is_finite()
            && self.carried.is_finite()
            && self.axis.is_finite()
            && self.rate > 0.0
            && self.rate.is_finite()
            && self.opacity > 0.0
            && self.opacity.is_finite()
            && self.speed.is_finite()
            && self.colour.is_none_or(Vec3::is_finite)
            && self.ground.is_none_or(f64::is_finite)
    }
}

/// A vehicle which goes by: it pushes the air with all that floats in it, and whirls up what lies on the track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Passing {
    /// Of the vehicle, the same in all frames.
    pub id: u64,
    /// Its middle at the heads of the rails, in the world.
    pub middle: DVec3,
    /// The way its front points.
    pub front: Vec3,
    /// Its speed towards its front, metres per second.
    pub speed: f32,
    /// Its length, width and height, metres.
    pub size: Vec3,
    /// Powdery snow it throws up, 0 to 1: `strength` of the snow wake of `rsz-vehicle`.
    pub snow: f32,
    /// Leaves lying on the track, 0 to 1.
    pub leaves: f32,
    /// How dry and dusty the track is, 0 to 1.
    pub dust: f32,
    /// Water on the track, 0 to 1.
    pub water: f32,
}

impl Passing {
    /// A vehicle on a clean track.
    pub fn new(id: u64, middle: DVec3, front: Vec3, speed: f32, size: Vec3) -> Self {
        Self {
            id,
            middle,
            front,
            speed,
            size,
            snow: 0.0,
            leaves: 0.0,
            dust: 0.0,
            water: 0.0,
        }
    }

    pub(crate) fn is_sound(&self) -> bool {
        self.middle.is_finite()
            && self.front.is_finite()
            && self.front.length_squared() > 1e-6
            && self.speed.is_finite()
            && self.size.is_finite()
    }
}

/// A source as the simulation of the particles takes it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Wish<'a> {
    pub emitter: Emitter<'a>,
    /// Which of the sources of the same thing it is: 0 for those of the application.
    pub part: u8,
    /// The births are spread along this way, half of it to either side, and thrown out across it.
    pub span: Vec3,
    /// How far beside the middle of the span they are born, metres.
    pub beside: [f32; 2],
    /// It is an arc of this strength: its sparks fly to all sides.
    pub arc: Option<(f32, &'a ArcSettings)>,
}

fn smoothstep(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The share of the speed of the vehicle the powder gets: the air it drags along carries the cloud after it.
fn carried_share(speed: f32) -> f32 {
    0.6 * smoothstep(3.5, 22.0, speed)
}

/// More of it is thrown up the faster the vehicle goes.
fn rate_scale(speed: f32) -> f32 {
    (speed / 8.0).clamp(0.5, 4.0)
}

/// And farther.
fn velocity_scale(speed: f32) -> f32 {
    0.6 + 0.1 * speed.min(40.0)
}

/// Particles of the wake are the detail next to the camera: all up to the first distance, none from the second on, metres.
fn detail(distance: f32, reach: f32) -> f32 {
    1.0 - smoothstep(0.4 * reach, reach, distance)
}

/// All sources of a frame which work and are not too far away. `reach` is how far from the camera trains whirl things up, metres.
pub(crate) fn wishes<'a>(
    emitters: &[Emitter<'a>],
    passing: &[Passing],
    (arcs, arcing): (&[ElectricArc], &'a ArcSettings),
    camera: DVec3,
    reach: f32,
    wishes: &mut Vec<Wish<'a>>,
) {
    let plain = |emitter| Wish {
        emitter,
        part: 0,
        span: Vec3::ZERO,
        beside: [0.0; 2],
        arc: None,
    };
    wishes.extend(
        emitters
            .iter()
            .filter(|emitter| emitter.is_sound())
            .copied()
            .map(plain),
    );
    for arc in arcs.iter().filter(|arc| arc.is_sound()) {
        let strength = arc.strength.min(1.0);
        wishes.push(Wish {
            arc: Some((strength, arcing)),
            part: 1,
            ..plain(Emitter {
                rate: arc
                    .sparks
                    .unwrap_or(arcing.sparks_rate[0] + arcing.sparks_rate[1] * strength)
                    .clamp(0.0, 1e5),
                carried: arc.velocity,
                ..Emitter::new(arc.id, &EmitterTemplate::WHEEL_SPARKS, arc.position)
            })
        });
    }
    for vehicle in passing.iter().filter(|vehicle| vehicle.is_sound()) {
        let speed = vehicle.speed.abs();
        let distance = (vehicle.middle - camera).length() as f32 - 0.5 * vehicle.size.x;
        // the clouds of snow and dust are seen from farther than their grains
        let (near, far) = (detail(distance, reach), detail(distance, 3.0 * reach));
        if far <= 0.0 || speed < 2.5 {
            continue;
        }
        let front = vehicle.front.normalize();
        let velocity = front * vehicle.speed;
        let length = (vehicle.size.x - 1.0).clamp(1.0, 200.0);
        let half = 0.5 * vehicle.size.y.clamp(1.0, 5.0);
        let share = |value: f32| {
            if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        // hardly anything at a walking pace, all of it from 60 to 90 km/h on
        let wind = smoothstep(5.0, 22.0, speed);
        let by_length = length / 20.0;
        let (snow, leaves) = (share(vehicle.snow), share(vehicle.leaves));
        let (dust, water) = (share(vehicle.dust) * wind, share(vehicle.water) * wind);
        let all: [(&EmitterTemplate, f32, f32, f32, f32); 5] = [
            // template, rate, opacity, speed, share of the speed of the vehicle
            (
                &EmitterTemplate::SNOW_POWDER,
                near * snow * rate_scale(speed),
                snow,
                velocity_scale(speed),
                carried_share(speed),
            ),
            (
                &EmitterTemplate::SNOW_CLOUD,
                far * snow * by_length,
                snow,
                1.0,
                carried_share(speed) * 0.7,
            ),
            (
                &EmitterTemplate::LEAVES,
                near * leaves * wind * by_length * 2.0,
                1.0,
                0.6 + 0.8 * wind,
                0.35 * wind,
            ),
            (
                &EmitterTemplate::TRACK_DUST,
                far * dust * by_length,
                dust,
                1.0,
                0.45 * wind,
            ),
            (
                &EmitterTemplate::SPRAY,
                near * water * by_length * 2.0,
                water,
                1.0,
                0.5 * wind,
            ),
        ];
        for (part, (template, rate, opacity, speed, carried)) in (2..).zip(all) {
            if rate <= 0.0 {
                continue;
            }
            let ground = vehicle.middle.y - 0.2;
            wishes.push(Wish {
                part,
                span: front * length,
                beside: [0.5 * half, half + 0.1],
                ..plain(Emitter {
                    rate: rate * template.spawn_rate,
                    opacity,
                    speed,
                    carried: velocity * carried,
                    vehicle_speed: Some(vehicle.speed.abs()),
                    ground: Some(ground),
                    ..Emitter::new(vehicle.id, template, vehicle.middle + DVec3::Y * 0.15)
                })
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whirled(vehicle: Passing, camera: DVec3) -> Vec<(u8, f32)> {
        let mut all = Vec::new();
        wishes(
            &[],
            &[vehicle],
            (&[], &ArcSettings::USUAL),
            camera,
            110.0,
            &mut all,
        );
        all.iter().map(|wish| (wish.part, wish.emitter.rate)).collect()
    }

    fn train(speed: f32) -> Passing {
        Passing {
            snow: 1.0,
            leaves: 1.0,
            ..Passing::new(1, DVec3::ZERO, Vec3::Z, speed, Vec3::new(21.0, 3.0, 4.0))
        }
    }

    #[test]
    fn a_train_whirls_up_what_lies_there_the_more_the_faster() {
        let near = DVec3::new(10.0, 2.0, 0.0);
        assert!(whirled(train(0.0), near).is_empty(), "standing");
        let slow = whirled(train(10.0), near);
        let fast = whirled(train(-35.0), near);
        assert_eq!(slow.iter().map(|it| it.0).collect::<Vec<_>>(), [2, 3, 4]);
        assert!(slow.iter().zip(&fast).all(|(slow, fast)| fast.1 >= slow.1));
        assert!((fast[0].1 - 90.0 * 4.0).abs() < 1e-3, "{fast:?}");
        let clean = Passing {
            snow: 0.0,
            leaves: f32::NAN,
            ..train(30.0)
        };
        assert!(whirled(clean, near).is_empty());
    }

    #[test]
    fn only_the_cloud_is_seen_from_afar() {
        let of = |far: f64| whirled(train(30.0), DVec3::new(far, 0.0, 0.0));
        assert_eq!(of(200.0).iter().map(|it| it.0).collect::<Vec<_>>(), [3]);
        assert!(of(2000.0).is_empty());
        assert_eq!(detail(10.0, 110.0), 1.0);
        assert_eq!(detail(111.0, 110.0), 0.0);
    }

    #[test]
    fn the_numbers_of_the_snow_wake_are_those_of_the_original() {
        assert_eq!(carried_share(3.0), 0.0);
        assert!(carried_share(11.0) > 0.0);
        assert!((carried_share(30.0) - 0.6).abs() < 1e-6);
        assert!(rate_scale(30.0) > rate_scale(5.0) && velocity_scale(30.0) > velocity_scale(5.0));
    }

    #[test]
    fn broken_sources_are_left_out() {
        let template = EmitterTemplate::STEAM;
        let good = Emitter::new(1, &template, DVec3::ZERO);
        let bad = [
            Emitter {
                position: DVec3::NAN,
                ..good
            },
            Emitter {
                rate: f32::INFINITY,
                ..good
            },
            Emitter { rate: 0.0, ..good },
            Emitter {
                opacity: f32::NAN,
                ..good
            },
            Emitter {
                carried: Vec3::NAN,
                ..good
            },
        ];
        let mut all = Vec::new();
        wishes(&bad, &[], (&[], &ArcSettings::USUAL), DVec3::ZERO, 1.0, &mut all);
        assert!(all.is_empty());
        wishes(
            &[good],
            &[],
            (&[], &ArcSettings::USUAL),
            DVec3::ZERO,
            1.0,
            &mut all,
        );
        assert_eq!(all.len(), 1);
    }
}

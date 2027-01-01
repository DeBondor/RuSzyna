// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/particles.cpp, rendering/common/gpuparticles.cpp,
// shaders/vk14/particles_smoke_simulate.comp, world/catenary_arcing.cpp
//! The births of the particles: how many each source gives in a frame, and what each starts with. All that happens to them later is
//! worked out by the card (`shaders/particles/simulate.wgsl`).

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Quat, Vec3};
use rsz_core::Rng;

use super::emitters::Wish;
use super::places::{Demand, Places, share_out};
use super::template::{EmitterTemplate, LONGEST, Shape};

/// A particle as the card keeps it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct ParticleData {
    /// From the origin of the store, metres.
    pub place: [f32; 3],
    pub rotation: f32,
    pub velocity: [f32; 3],
    pub size: f32,
    pub opacity: f32,
    /// Seconds. Below zero: born in this frame, so long ago.
    pub age: f32,
    /// Seconds from its birth to its end.
    pub life: f32,
    /// How its velocity upwards changes, a share of it in a second. For smoke of the old kind.
    pub damping: f32,
    /// The least velocity upwards of smoke of the old kind; height of the ground for leaves and sparks.
    pub floor: f32,
    /// What the opacity is multiplied by when it is drawn: there are fewer or more puffs than the description says.
    pub strength: f32,
    /// The root of its colour, four bytes.
    pub colour: u32,
    pub style: u32,
}

/// A particle and the place it goes to.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct BirthData {
    pub particle: ParticleData,
    pub place: u32,
    pub nothing: [u32; 3],
}

/// What is the same for all particles of a description after their birth.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct StyleData {
    /// In a second, the least, the most, for a metre of the way.
    pub size: [f32; 4],
    /// In a second, the least, the most, seconds to show up.
    pub opacity: [f32; 4],
    /// Terminal velocity, drag, 1 if it has them, kind: 0 a puff, 1 a leaf, 2 a spark.
    pub motion: [f32; 4],
    /// Brightness, how much passing trains push it, 1 for the sparks of an arc, nothing.
    pub more: [f32; 4],
}

impl StyleData {
    pub fn of(template: &EmitterTemplate) -> Self {
        let (size, opacity) = (&template.size_change, &template.opacity_change);
        let (kind, pushed) = match template.shape {
            Shape::Puff => (0.0, 3.0),
            Shape::Leaf => (1.0, 5.0),
            Shape::Spark => (2.0, 1.0),
        };
        Self {
            size: [size.step, size.min, size.max.min(1e6), template.spread],
            opacity: [opacity.step, opacity.min, opacity.max.min(1e6), template.fade_in],
            motion: [
                template.terminal_velocity.unwrap_or(0.0),
                template.drag,
                f32::from(u8::from(template.terminal_velocity.is_some())),
                kind,
            ],
            more: [template.brightness, pushed, 0.0, 0.0],
        }
    }
}

/// Descriptions in use at a time.
pub(crate) const STYLES: usize = 128;

/// The air the particles float in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Air {
    /// Metres per second.
    pub wind: Vec3,
    /// Degrees Celsius.
    pub temperature: f32,
    /// Cover of clouds, 0 to 2.
    pub overcast: f32,
}

impl Air {
    /// How the velocity upwards of old smoke changes in a second, and the least it gets to: cold and damp air stop it sooner.
    fn dispersion(&self, vehicle_speed: Option<f32>) -> (f32, f32) {
        match vehicle_speed {
            Some(speed) => (
                0.025 * (self.temperature - 90.0).min(0.0)
                    - 0.05 * (speed.abs() * 3.6).powf(0.4) * self.overcast,
                -1e6,
            ),
            None => (
                0.005 * (self.temperature - 10.0).min(0.0) - 0.05 * self.overcast,
                0.25 * (2.0 - self.overcast),
            ),
        }
    }
}

/// From where the particles are looked at.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sight {
    pub camera: DVec3,
    /// Half of the height of the picture 1 m ahead, metres, and its width against its height.
    pub half: f32,
    pub aspect: f32,
    /// Its height, pixels.
    pub height: f32,
}

/// The most of everything.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Budget {
    pub puffs: u32,
    pub sparks: u32,
    pub layers: f32,
    pub density: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Source {
    /// The part of a particle which is not born yet.
    pending: f32,
    position: Option<DVec3>,
    seen: f64,
}

/// The origin moves by whole steps when the camera gets this far from it, metres.
const STEP: f64 = 256.0;
const REACH: f64 = 1024.0;
/// A camera which has gone farther than this in a frame is somewhere else: what floated around it is of no use any more.
const ELSEWHERE: f64 = 5000.0;
/// Births of a source in a frame.
const MOST_BIRTHS: f32 = 256.0;

/// The particles as the processor knows them.
#[derive(Debug)]
pub(crate) struct Stock {
    pub places: Places,
    /// Of the last step.
    pub births: Vec<BirthData>,
    /// Added to all places of the store in the last step, as its origin moved.
    pub shift: Vec3,
    /// The store has to be emptied before the last step.
    pub emptied: bool,
    pub styles: Vec<StyleData>,
    /// Until when each style is needed.
    until: Vec<f64>,
    pub origin: DVec3,
    placed: bool,
    sources: HashMap<(u64, u8), Source>,
    dice: Rng,
    now: f64,
}

impl Stock {
    pub fn new(places: u32) -> Self {
        Self {
            places: Places::new(places),
            births: Vec::new(),
            shift: Vec3::ZERO,
            emptied: true,
            styles: Vec::new(),
            until: Vec::new(),
            origin: DVec3::ZERO,
            placed: false,
            sources: HashMap::new(),
            dice: Rng::named(1907, "particles"),
            now: 0.0,
        }
    }

    /// Goes on by `dt` seconds, 0 in a pause: the births and the place of the origin.
    pub fn step(&mut self, wishes: &[Wish<'_>], sight: &Sight, air: &Air, budget: &Budget, dt: f32) {
        self.now += f64::from(dt);
        self.births.clear();
        self.follow(sight.camera);
        self.places.free(self.now);
        let shares = shares(wishes, sight, budget);
        for (wish, share) in wishes.iter().zip(shares) {
            self.bear(wish, share, air, budget, dt);
        }
        let now = self.now;
        self.sources.retain(|_, source| now - source.seen < 10.0);
    }

    /// Keeps the origin of the store near the camera.
    fn follow(&mut self, camera: DVec3) {
        let snapped = (camera / STEP).floor() * STEP;
        self.shift = Vec3::ZERO;
        self.emptied = false;
        if !self.placed || (camera - self.origin).length() > ELSEWHERE {
            self.emptied = true;
            self.places.clear();
            self.sources.clear();
            self.origin = snapped;
            self.placed = true;
        } else if (camera - self.origin).length() > REACH {
            self.shift = (self.origin - snapped).as_vec3();
            self.origin = snapped;
        }
    }

    /// The number of the style, which stays until `end`.
    fn style(&mut self, style: StyleData, end: f64) -> Option<u32> {
        let known = self.styles.iter().position(|other| *other == style);
        let index = match known {
            Some(index) => index,
            None if self.styles.len() < STYLES => {
                self.styles.push(style);
                self.until.push(0.0);
                self.styles.len() - 1
            }
            None => {
                let index = self.until.iter().position(|until| *until < self.now)?;
                self.styles[index] = style;
                self.until[index] = 0.0;
                index
            }
        };
        self.until[index] = self.until[index].max(end);
        Some(index as u32)
    }

    fn bear(&mut self, wish: &Wish<'_>, share: f32, air: &Air, budget: &Budget, dt: f32) {
        let emitter = &wish.emitter;
        let key = (emitter.id, wish.part);
        let known = self.sources.get(&key).copied();
        let mut source = known.unwrap_or_default();
        source.seen = self.now;
        let here = emitter.position;
        // one put elsewhere leaves no trail
        let before = source
            .position
            .filter(|last| (here - *last).length() < f64::from(dt) * 150.0 + 0.5)
            .unwrap_or(here);
        source.position = Some(here);
        let rate = emitter.rate * share;
        source.pending = (source.pending + rate * dt).min(MOST_BIRTHS);
        let count = source.pending.floor();
        source.pending -= count;
        self.sources.insert(key, source);
        if share <= 0.0 {
            return;
        }
        let mut look = StyleData::of(emitter.template);
        if let Some((_, arcing)) = wish.arc {
            // the drag against the gravity
            let drag = arcing.sparks_drag.max(0.01);
            (look.motion[0], look.motion[1]) = (-9.81 / drag, drag);
            look.more[2] = 1.0;
        }
        let Some(style) = self.style(look, self.now + f64::from(LONGEST) + 1.0) else {
            return;
        };
        let mut start = Start {
            wish,
            style,
            strength: if emitter.template.shape == Shape::Puff {
                (1.0 / share).min(4.0)
            } else {
                1.0
            },
            damping: 0.0,
            floor: 0.0,
        };
        (start.damping, start.floor) = air.dispersion(emitter.vehicle_speed);
        if emitter.template.shape != Shape::Puff {
            start.floor = emitter
                .ground
                .map_or(-1e6, |ground| (ground - self.origin.y) as f32);
        }
        if known.is_none() && emitter.burning && dt > 0.0 {
            self.bear_plume(&start, rate, air, budget);
        }
        for order in 0..count as u32 {
            // the births are spread over the frame: where the source was then, and the time since
            let part = (order as f32 + 0.5) / count;
            let mut particle = start.particle(&mut self.dice);
            let place = before.lerp(here, f64::from(part)) - self.origin;
            particle.place = (Vec3::from(particle.place) + place.as_vec3()).to_array();
            particle.age = -(dt * (1.0 - part)).max(1e-6);
            self.put(particle, 0.0, budget, emitter.template.shape);
        }
    }

    /// The particles a source has given for a long time already.
    fn bear_plume(&mut self, start: &Start<'_>, rate: f32, air: &Air, budget: &Budget) {
        const PACE: f32 = 0.25;
        let template = start.wish.emitter.template;
        let (life, style) = (
            template.life(template.opacity[1] * start.wish.emitter.opacity),
            StyleData::of(template),
        );
        let here = (start.wish.emitter.position - self.origin).as_vec3();
        for order in 0..(rate * life).min(2000.0) as u32 {
            let age = (order as f32 + 0.5) / rate;
            let mut particle = start.particle(&mut self.dice);
            particle.place = (Vec3::from(particle.place) + here).to_array();
            if age >= particle.life {
                continue;
            }
            let steps = (age / PACE).ceil();
            for _ in 0..steps as u32 {
                advance(&mut particle, &style, air.wind, age / steps);
            }
            if particle.opacity > 0.0 {
                self.put(particle, particle.age, budget, template.shape);
            }
        }
    }

    fn put(&mut self, particle: ParticleData, age: f32, budget: &Budget, shape: Shape) {
        let spark = shape == Shape::Spark;
        let full = if spark {
            self.places.sparks() >= budget.sparks as usize
        } else {
            self.places.living() - self.places.sparks() >= budget.puffs as usize
        };
        let left = particle.life - age.max(0.0);
        if full || left <= 0.0 {
            return;
        }
        if let Some(place) = self.places.take(self.now + f64::from(left), spark) {
            self.births.push(BirthData {
                particle,
                place,
                nothing: [0; 3],
            });
        }
    }
}

/// Which share of its particles each source gets.
fn shares(wishes: &[Wish<'_>], sight: &Sight, budget: &Budget) -> Vec<f32> {
    let demand = |wish: &Wish<'_>| {
        let (emitter, template) = (&wish.emitter, wish.emitter.template);
        let life = 0.5
            * (template.life(template.opacity[0] * emitter.opacity)
                + template.life(template.opacity[1] * emitter.opacity));
        let distance = ((emitter.position - sight.camera).length() as f32).max(0.5);
        let square = template.mean_square();
        let height = 2.0 * sight.half * distance;
        Demand {
            living: emitter.rate * life,
            pixels: square.sqrt() / height * sight.height,
            cover: (square / (height * height * sight.aspect)).min(1.0),
        }
    };
    let is_spark = |wish: &Wish<'_>| wish.emitter.template.shape == Shape::Spark;
    let of = |sparks: bool| {
        let demands: Vec<_> = wishes
            .iter()
            .map(|wish| {
                if is_spark(wish) != sparks {
                    return Demand::default();
                }
                let demand = demand(wish);
                if sparks {
                    // a spark is never thinner than a pixel, and fills nothing
                    Demand {
                        pixels: (2e4 * demand.pixels).min(100.0),
                        cover: 0.0,
                        ..demand
                    }
                } else {
                    demand
                }
            })
            .collect();
        // a little is left for the frames in which more are born than usual
        if sparks {
            share_out(&demands, 1.0, budget.sparks as f32 * 0.9, budget.layers)
        } else {
            share_out(&demands, budget.density, budget.puffs as f32 * 0.9, budget.layers)
        }
    };
    let (puffs, sparks) = (of(false), of(true));
    puffs.iter().zip(sparks).map(|(a, b)| a + b).collect()
}

/// What all particles of a source start with in a frame.
struct Start<'a> {
    wish: &'a Wish<'a>,
    style: u32,
    strength: f32,
    damping: f32,
    floor: f32,
}

impl Start<'_> {
    /// A new particle, its place from that of its source.
    fn particle(&self, dice: &mut Rng) -> ParticleData {
        let mut draw = |[low, high]: [f32; 2]| low + (high - low) * dice.unit() as f32;
        let (wish, emitter) = (self.wish, &self.wish.emitter);
        let template = emitter.template;
        let polar = draw(template.inclination).to_radians();
        let around = draw([0.0, 1.0]);
        let azimuth = (around * 2.0 - 1.0) * std::f32::consts::PI;
        let mut way = Vec3::new(
            -polar.sin() * azimuth.sin(),
            polar.cos(),
            polar.sin() * azimuth.cos(),
        );
        let mut place = Vec3::ZERO;
        if let Some(along) = Vec3::new(wish.span.x, 0.0, wish.span.z).try_normalize() {
            // out from under the vehicle to either side, up to 35 degrees off, and not along the track
            let side = if around < 0.5 { -1.0 } else { 1.0 };
            let across = Vec3::new(-along.z, 0.0, along.x) * side;
            let yaw = (((around * 2.0).fract() * 2.0 - 1.0) * 35.0).to_radians();
            let heading = Quat::from_rotation_y(yaw) * across;
            way = heading * polar.sin() + Vec3::Y * polar.cos();
            place = wish.span * draw([-0.5, 0.5]) + across * draw(wish.beside);
        } else if let Some(axis) = emitter.axis.try_normalize()
            && axis != Vec3::Y
        {
            way = Quat::from_rotation_arc(Vec3::Y, axis) * way;
        }
        let mut velocity = way * (draw(template.velocity) * emitter.speed) + emitter.carried;
        let mut opacity = draw(template.opacity) * emitter.opacity;
        let mut life = template.life(opacity);
        if let Some((strength, arcing)) = wish.arc {
            // drops of molten copper: with the vehicle, and to all sides, a little more upwards
            let spray = (arcing.sparks_spray[0] + arcing.sparks_spray[1] * strength).max(0.0);
            velocity = emitter.carried * draw(arcing.sparks_carry)
                + Vec3::new(
                    draw([-spray, spray]),
                    draw([-0.3 * spray, 0.8 * spray]),
                    draw([-spray, spray]),
                );
            place = Vec3::new(draw([-0.05, 0.05]), draw([-0.02, 0.02]), draw([-0.05, 0.05]));
            let [least, most, more] = arcing.sparks_life;
            life = draw([least, (most + more * strength).max(least)]).clamp(0.01, 30.0);
            opacity = draw([0.7, 1.0]);
        }
        let mut colour = emitter
            .colour
            .unwrap_or(template.colour)
            .clamp(Vec3::ZERO, Vec3::ONE);
        if template.shape == Shape::Leaf {
            // from yellow over red to brown
            let (hue, light) = (draw([0.0, 1.0]), draw([0.5, 1.15]));
            colour = (colour * Vec3::new(1.0, 0.55 + 0.9 * hue, 0.8) * light).min(Vec3::ONE);
        }
        let bytes = (colour.powf(0.5) * 255.0).round();
        ParticleData {
            place: place.to_array(),
            rotation: draw([0.0, std::f32::consts::TAU]),
            velocity: velocity.to_array(),
            size: draw(template.size),
            opacity,
            age: 0.0,
            life,
            damping: self.damping,
            floor: self.floor,
            strength: self.strength,
            colour: u32::from_le_bytes([bytes.x as u8, bytes.y as u8, bytes.z as u8, 255]),
            style: self.style,
        }
    }
}

/// What the card does with a puff in still or evenly blowing air, for those which are older than the first frame they are in.
/// The same as `advance` in `simulate.wgsl` but for trains.
pub(crate) fn advance(particle: &mut ParticleData, style: &StyleData, wind: Vec3, dt: f32) {
    let [step, least, most, _] = style.opacity;
    particle.opacity = (particle.opacity + step * dt).clamp(least, most);
    let mut velocity = Vec3::from(particle.velocity);
    let [step, least, most, spread] = style.size;
    particle.size = (particle.size + step * dt).clamp(least, most);
    particle.size = (particle.size + spread * velocity.length() * dt).min(most);
    let [terminal, drag, settles, _] = style.motion;
    if settles > 0.5 {
        velocity += (Vec3::Y * terminal - velocity) * (1.0 - (-drag * dt).exp());
    } else {
        velocity.y += particle.damping * velocity.y * dt;
        velocity.y = velocity.y.max(particle.floor);
    }
    let drift = wind * (DRIFT * particle.age.max(0.0)).min(1.0);
    particle.place = (Vec3::from(particle.place) + (velocity + drift) * dt).to_array();
    particle.velocity = velocity.to_array();
    particle.age = particle.age.max(0.0) + dt;
}

/// The share of the wind a particle takes up in a second. The original lets it grow without an end, so that old steam overtakes the
/// wind.
pub(crate) const DRIFT: f32 = 0.1;

#[cfg(test)]
mod tests {
    use super::super::arc_settings::ArcSettings;
    use super::super::emitters::Emitter;
    use super::*;

    const AIR: Air = Air {
        wind: Vec3::ZERO,
        temperature: 15.0,
        overcast: 0.0,
    };
    const BUDGET: Budget = Budget {
        puffs: 1000,
        sparks: 100,
        layers: 20.0,
        density: 1.0,
    };

    fn sight(distance: f64) -> Sight {
        Sight {
            camera: DVec3::new(50_000.0 + distance, 2.0, -20_000.0),
            half: 0.4,
            aspect: 1.8,
            height: 1080.0,
        }
    }

    fn wish<'a>(template: &'a EmitterTemplate) -> Wish<'a> {
        Wish {
            emitter: Emitter::new(1, template, DVec3::new(50_000.0, 2.0, -20_000.0)),
            part: 0,
            span: Vec3::ZERO,
            beside: [0.0; 2],
            arc: None,
        }
    }

    #[test]
    fn the_layout_is_that_of_the_shader() {
        assert_eq!(
            (
                size_of::<ParticleData>(),
                size_of::<BirthData>(),
                size_of::<StyleData>()
            ),
            (64, 80, 64)
        );
        assert!(STYLES * size_of::<StyleData>() <= 16384);
    }

    #[test]
    fn a_source_gives_what_its_description_says() {
        let template = EmitterTemplate {
            colour: Vec3::new(0.25, 1.0, 0.0),
            ..EmitterTemplate::STEAM
        };
        let mut stock = Stock::new(1100);
        let mut born = Vec::new();
        for _ in 0..200 {
            stock.step(&[wish(&template)], &sight(20.0), &AIR, &BUDGET, 0.01);
            born.extend(stock.births.iter().copied());
        }
        // 45 a second for 2 s
        assert!((89..=91).contains(&born.len()), "{}", born.len());
        assert_eq!(stock.places.living(), born.len());
        for BirthData { particle, .. } in &born {
            assert!((0.5..=0.9).contains(&particle.size) && (0.35..=0.6).contains(&particle.opacity));
            let velocity = Vec3::from(particle.velocity);
            assert!((2.99..=6.01).contains(&velocity.length()), "{velocity}");
            assert!(velocity.y / velocity.length() > 15.1_f32.to_radians().cos());
            assert!(particle.age < 0.0 && particle.age >= -0.01);
            assert_eq!(particle.colour, u32::from_le_bytes([128, 255, 0, 255]));
        }
        // when it is switched off all are gone after their life
        for _ in 0..80 {
            stock.step(&[], &sight(20.0), &AIR, &BUDGET, 0.05);
        }
        assert_eq!((stock.places.living(), stock.places.top()), (0, 0));
    }

    #[test]
    fn the_smoke_of_a_moving_engine_is_a_trail() {
        let template = EmitterTemplate {
            velocity: [0.0; 2],
            spawn_rate: 1000.0,
            ..EmitterTemplate::STEAM
        };
        let mut stock = Stock::new(1100);
        let mut wish = wish(&template);
        stock.step(&[wish], &sight(20.0), &AIR, &BUDGET, 0.02);
        wish.emitter.position.x += 1.0;
        let start = (wish.emitter.position - stock.origin).x as f32;
        stock.step(&[wish], &sight(20.0), &AIR, &BUDGET, 0.02);
        let along: Vec<f32> = stock
            .births
            .iter()
            .map(|birth| start - birth.particle.place[0])
            .collect();
        assert!(along.len() > 2, "{along:?}");
        assert!(along.windows(2).all(|pair| pair[1] < pair[0]) && along[0] > 0.8);
        // one which is put elsewhere isn't
        wish.emitter.position.x += 300.0;
        stock.step(&[wish], &sight(20.0), &AIR, &BUDGET, 0.02);
        let place = (wish.emitter.position - stock.origin).x as f32;
        assert!(stock.births.iter().all(|birth| birth.particle.place[0] == place));
    }

    #[test]
    fn a_thousand_chimneys_keep_the_budget() {
        let template = EmitterTemplate {
            opacity_change: super::super::template::Change {
                step: -0.02,
                min: 0.0,
                max: 1.0,
            },
            ..EmitterTemplate::STEAM
        };
        let mut wishes: Vec<_> = (0..1000)
            .map(|index| {
                let mut wish = wish(&template);
                wish.emitter.id = index;
                wish.emitter.position.x -= index as f64 * 3.0;
                wish.emitter.burning = index % 2 == 0;
                wish
            })
            .collect();
        for index in 0..50 {
            wishes.push(Wish {
                arc: Some((1.0, &ArcSettings::USUAL)),
                part: 1,
                ..wish(&EmitterTemplate::WHEEL_SPARKS)
            });
            wishes[1000 + index].emitter.id = index as u64;
            wishes[1000 + index].emitter.rate = 400.0;
        }
        let mut stock = Stock::new(1100);
        let mut most = (0, 0);
        for _ in 0..300 {
            stock.step(&wishes, &sight(20.0), &AIR, &BUDGET, 0.05);
            let sparks = stock.places.sparks();
            most = (most.0.max(stock.places.living() - sparks), most.1.max(sparks));
            assert!(stock.births.iter().all(|birth| birth.place < 1100));
        }
        assert!(most.0 <= 1000 && most.1 <= 100, "{most:?}");
        assert!(most.0 > 600 && most.1 > 50, "{most:?}");
    }

    #[test]
    fn a_chimney_has_its_plume_when_it_is_first_seen() {
        let template = EmitterTemplate::parse(
            "tower",
            "spawn_rate: 4 initializer: { min_velocity: 2 max_velocity: 4 min_size: 3 max_size: 5 min_opacity: 0.2
            max_opacity: 0.6 } size_change: { step: 1.5 min: 1 max: 40 } opacity_change: { step: -0.02 min: 0 max: 1 }",
            &rsz_text::Diagnostics::default(),
        );
        let mut wish = wish(&template);
        wish.emitter.burning = true;
        let mut stock = Stock::new(1100);
        let windy = Air {
            wind: Vec3::X * 5.0,
            ..AIR
        };
        stock.step(&[wish], &sight(300.0), &windy, &BUDGET, 0.02);
        let births = &stock.births;
        // 4 a second for 10 to 30 s
        assert!((60..=95).contains(&births.len()), "{}", births.len());
        let start = (wish.emitter.position - stock.origin).as_vec3();
        let highest = births
            .iter()
            .map(|birth| birth.particle.place[1] - start.y)
            .fold(0.0, f32::max);
        let farthest = births
            .iter()
            .map(|birth| birth.particle.place[0] - start.x)
            .fold(0.0, f32::max);
        // in warm air nothing slows it down; it never goes faster than the wind
        assert!((60.0..125.0).contains(&highest), "{highest}");
        assert!((40.0..150.0).contains(&farthest), "{farthest}");
        stock.step(&[wish], &sight(300.0), &windy, &BUDGET, 0.02);
        assert!(stock.births.len() <= 1);
    }

    #[test]
    fn the_origin_follows_the_camera() {
        let mut stock = Stock::new(16);
        stock.step(&[], &sight(0.0), &AIR, &BUDGET, 0.0);
        assert!(stock.emptied);
        let first = stock.origin;
        stock.step(&[], &sight(900.0), &AIR, &BUDGET, 0.0);
        assert!(!stock.emptied && stock.shift == Vec3::ZERO);
        stock.step(&[], &sight(1500.0), &AIR, &BUDGET, 0.0);
        assert_eq!(stock.shift.as_dvec3(), first - stock.origin);
        assert!(stock.shift.x < -1000.0);
        stock.step(&[], &sight(90_000.0), &AIR, &BUDGET, 0.0);
        assert!(stock.emptied);
    }

    #[test]
    fn smoke_slows_down_in_cold_and_damp_air() {
        let (warm, _) = AIR.dispersion(None);
        let cold = Air {
            temperature: -10.0,
            overcast: 1.0,
            ..AIR
        };
        assert_eq!(warm, 0.0);
        let (standing, least) = cold.dispersion(None);
        assert!((standing + 0.15).abs() < 1e-6 && (least - 0.25).abs() < 1e-6);
        assert!(cold.dispersion(Some(30.0)).0 < cold.dispersion(Some(1.0)).0);
    }

    #[test]
    fn styles_are_shared_and_make_room() {
        let mut stock = Stock::new(16);
        let style = |size: f32| StyleData {
            size: [size; 4],
            ..StyleData::default()
        };
        assert_eq!(stock.style(style(1.0), 5.0), Some(0));
        assert_eq!(stock.style(style(1.0), 6.0), Some(0));
        for index in 1..STYLES {
            assert_eq!(stock.style(style(1.0 + index as f32), 100.0), Some(index as u32));
        }
        assert_eq!(stock.style(style(-1.0), 5.0), None);
        stock.now = 7.0;
        assert_eq!(stock.style(style(-1.0), 5.0), Some(0));
    }
}

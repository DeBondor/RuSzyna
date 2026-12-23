// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/fieldinsects.cpp, shaders/vk14/insects.vert
//! Butterflies over the grass on warm, bright days, in clusters of a few of a kind, and swarms of flies, also when it is cooler and
//! at dusk, most of them over water. None in the winter, in rain or snow, nor at night.

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::math;
use serde::{Deserialize, Serialize};

use super::{CLOCK, Draw, cyclic, mix, unit, winged};
use crate::input::{Falling, Season, Sky};
use crate::motion::{lerp, smoothstep};
use crate::stance::{Instance, Kind, Species, Stance};

/// So many clusters of butterflies within the reach when all about is grass, however far it is.
const CLUSTERS_IN_REACH: f64 = 40.0;
/// A swarm of flies over every so many square metres of grass, and of water.
const SWARM_AREA: f64 = 400.0;
const WATER_SWARM_AREA: f64 = 80.0;
/// Flies are seen to so many metres only.
const FLY_REACH: f64 = 20.0;
/// A point of the ground in every so many square metres is looked at.
const POINT_AREA: f64 = 40.0;
/// The most swarms of a point of water.
const WATER_SWARMS: f64 = 3.0;
/// The square metres of grass a tuft stands for.
const TUFT_AREA: f64 = 6.0;
/// Steeper ground has no insects: the least height of its normal.
const LEVEL: f64 = 0.8;
/// They fly about their places, so those a little farther still come in sight, metres.
const AROUND: f64 = 4.0;
/// The places are looked for anew when the camera has moved so many metres, or after so many frames.
const SEARCH_STEP: f64 = 2.0;
const SEARCH_FRAMES: u32 = 60;
const BUTTERFLIES: u32 = 6;
const FLIES: u32 = 8;
/// The most tufts looked at.
const MOST_TUFTS: usize = 1024;

/// How many insects there are over the grass.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MeadowSettings {
    /// 1: as many as usual, 0 .. 3.
    pub density: f64,
    /// They are drawn so many metres from the camera, 10 .. 100.
    pub range: f64,
    /// The most clusters and swarms at a time, up to 1000; the nearest ones are kept.
    pub places: usize,
    /// The most insects at a time, up to 8000.
    pub insects: usize,
    /// The most points of the ground asked for in a frame.
    pub questions: usize,
}

impl Default for MeadowSettings {
    fn default() -> Self {
        Self {
            density: 1.0,
            range: 100.0,
            places: 128,
            insects: 500,
            questions: 48,
        }
    }
}

/// What covers the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cover {
    /// Nothing for an insect.
    Bare,
    /// Grass, 0 none .. 1 dense.
    Grass(f32),
    Water,
}

/// The ground at a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Soil {
    /// Metres, in the world.
    pub height: f64,
    /// Of length 1, upwards.
    pub normal: DVec3,
    pub cover: Cover,
}

/// A model of a clump of grass or reeds in the scenery.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuft {
    /// Its foot.
    pub position: DVec3,
    /// Reeds stand by water: flies over them as over water.
    pub reeds: bool,
}

/// How many insects there are now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Abundance {
    /// Clusters of butterflies over a square metre of grass.
    pub butterflies: f64,
    /// Swarms of flies over a square metre of grass.
    pub swarms: f64,
    /// Swarms of flies over a square metre of water.
    pub water: f64,
}

impl Abundance {
    /// Those of the season, the hour and the weather.
    pub fn of(sky: &Sky, density: f64, range: f64) -> Self {
        let season = match sky.season {
            Season::Winter => return Self::default(),
            Season::Summer => 1.0,
            Season::Spring => 0.7,
            Season::Autumn => 0.5,
        };
        if !(density > 0.0 && range > 0.0) || sky.falling != Falling::Nothing {
            return Self::default();
        }
        // at night `sun` may be the height of the moon: the light tells them apart
        let day = smoothstep(0.0, 8.0, sky.sun) * smoothstep(0.12, 0.3, sky.light);
        let dusk = smoothstep(-4.0, 4.0, sky.sun) * smoothstep(0.05, 0.2, sky.light);
        // fewer under a heavy sky
        let clear = 1.0 - 0.4 * smoothstep(0.7, 1.0, sky.overcast);
        let butterflies = day * clear * season * smoothstep(9.0, 15.0, sky.temperature);
        let flies = dusk * smoothstep(6.0, 12.0, sky.temperature) * (0.5 + 0.5 * season);
        Self {
            butterflies: density * butterflies * CLUSTERS_IN_REACH / (std::f64::consts::PI * range * range),
            swarms: density * flies / SWARM_AREA,
            water: density * flies / WATER_SWARM_AREA,
        }
    }

    /// Whether there are any.
    pub fn any(&self) -> bool {
        self.butterflies > 0.0 || self.swarms > 0.0 || self.water > 0.0
    }
}

/// A square of the ground with a point in it.
#[derive(Clone, Copy, Debug)]
struct Cell {
    key: [i64; 2],
    state: Known,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Known {
    /// Not asked for yet.
    Unasked,
    /// There was no answer: asked again later.
    Unanswered,
    Bare,
    Point(Point),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Point {
    position: DVec3,
    normal: DVec3,
    number: u32,
    /// The share of a usual point there is: less where the grass is sparse, or for a tuft.
    share: f64,
    water: bool,
    /// Butterflies fly over reeds as over grass.
    grass: bool,
}

/// A place insects fly about now.
#[derive(Clone, Copy, Debug)]
struct Home {
    point: Point,
    /// The square of its distance in the plan, metres.
    away: f64,
    butterflies: bool,
    swarms: u32,
}

/// The insects over the grass and the water near the camera.
#[derive(Clone, Debug)]
pub struct Meadow {
    settings: MeadowSettings,
    /// So many cells to a side of the square of them around the camera.
    side: i64,
    cells: Vec<Cell>,
    /// Those the insects of now fly about, the nearest first.
    homes: Vec<Home>,
    abundance: Abundance,
    camera: DVec3,
    searched_from: Option<DVec3>,
    frames: u32,
    middle: Option<[i64; 2]>,
    unasked: bool,
}

impl Meadow {
    pub fn new(settings: MeadowSettings) -> Self {
        let within = |value: f64, low: f64, high: f64| {
            if value.is_finite() {
                value.clamp(low, high)
            } else {
                low
            }
        };
        let settings = MeadowSettings {
            density: within(settings.density, 0.0, 3.0),
            range: within(settings.range, 10.0, 100.0),
            places: settings.places.min(1000),
            insects: settings.insects.min(8000),
            questions: settings.questions.max(1),
        };
        let side = 2 * ((settings.range + AROUND) / POINT_AREA.sqrt()).ceil() as i64 + 1;
        let wanted = settings.density > 0.0 && settings.places > 0 && settings.insects > 0;
        let count = if wanted { (side * side) as usize } else { 0 };
        let cell = Cell {
            key: [i64::MAX; 2],
            state: Known::Unasked,
        };
        Self {
            settings,
            side,
            cells: vec![cell; count],
            homes: Vec::with_capacity(if wanted { count + MOST_TUFTS } else { 0 }),
            abundance: Abundance::default(),
            camera: DVec3::ZERO,
            searched_from: None,
            frames: 0,
            middle: None,
            unasked: true,
        }
    }

    /// Forgets the ground: another scenery, or the ground has changed.
    pub fn forget(&mut self) {
        for cell in &mut self.cells {
            cell.state = Known::Unasked;
        }
        self.homes.clear();
        self.searched_from = None;
        self.middle = None;
        self.unasked = true;
    }

    /// A frame. `soil` tells the ground at `x` and `z` and is asked a few times in a frame at most, each point once; `None` where it
    /// isn't known yet. `tufts` are the models of grass and reeds near the camera, 1024 at most.
    pub fn update(
        &mut self,
        camera: DVec3,
        sky: &Sky,
        soil: &dyn Fn(f64, f64) -> Option<Soil>,
        tufts: &[Tuft],
    ) {
        self.abundance = Abundance::of(sky, self.settings.density, self.settings.range);
        if self.cells.is_empty() || !camera.is_finite() || !self.abundance.any() {
            self.homes.clear();
            self.searched_from = None;
            return;
        }
        self.camera = camera;
        self.ask(camera, soil);
        self.frames += 1;
        let moved = self
            .searched_from
            .is_none_or(|from| from.distance(camera) > SEARCH_STEP);
        if moved || self.unasked || self.frames >= SEARCH_FRAMES {
            self.search(camera, tufts);
        }
    }

    /// Asks for the points which came near, a few of them.
    fn ask(&mut self, camera: DVec3, soil: &dyn Fn(f64, f64) -> Option<Soil>) {
        let size = POINT_AREA.sqrt();
        let middle = [camera.x, camera.z].map(|value| (value / size).floor() as i64);
        let again = self.frames + 1 >= SEARCH_FRAMES;
        if again {
            // what wasn't known may be by now
            for cell in &mut self.cells {
                if cell.state == Known::Unanswered {
                    cell.state = Known::Unasked;
                    self.unasked = true;
                }
            }
        }
        if self.middle == Some(middle) && !self.unasked {
            return;
        }
        self.middle = Some(middle);
        self.unasked = false;
        let mut room = self.settings.questions;
        let half = self.side / 2;
        for row in middle[1] - half..=middle[1] + half {
            for column in middle[0] - half..=middle[0] + half {
                let key = [column, row];
                let slot = row.rem_euclid(self.side) * self.side + column.rem_euclid(self.side);
                let cell = &mut self.cells[slot as usize];
                if cell.key != key {
                    *cell = Cell {
                        key,
                        state: Known::Unasked,
                    };
                }
                if cell.state != Known::Unasked {
                    continue;
                }
                if room == 0 {
                    self.unasked = true;
                    return;
                }
                room -= 1;
                cell.state = point_of(key, size, soil);
            }
        }
    }

    /// Picks the places the insects of now fly about.
    fn search(&mut self, camera: DVec3, tufts: &[Tuft]) {
        self.searched_from = Some(camera);
        self.frames = 0;
        self.homes.clear();
        let nearby = self.settings.range + AROUND;
        let abundance = self.abundance;
        let points = self.cells.iter().filter_map(|cell| match cell.state {
            Known::Point(point) => Some(point),
            _ => None,
        });
        let tufts = tufts.iter().take(MOST_TUFTS).filter_map(point_of_tuft);
        let homes = points.chain(tufts).filter_map(|point| {
            let apart = point.position - camera;
            let away = apart.x * apart.x + apart.z * apart.z;
            if away > nearby * nearby || apart.y.abs() > nearby {
                return None;
            }
            home(&point, away, &abundance)
        });
        self.homes.extend(homes);
        self.homes.sort_unstable_by(|a, b| a.away.total_cmp(&b.away));
        self.homes.truncate(self.settings.places);
    }

    /// How many clusters and swarms are near, and what there is of them now.
    pub fn places(&self) -> (usize, Abundance) {
        (self.homes.len(), self.abundance)
    }

    /// Adds the insects as they are at the time `time`, seconds.
    pub fn show(&self, time: f64, out: &mut Vec<Instance>) {
        let time = time.rem_euclid(CLOCK);
        let most = out.len() + self.settings.insects;
        for home in &self.homes {
            if home.butterflies {
                cluster(home, self.camera, self.settings.range, time, most, out);
            }
            for swarm in 0..home.swarms {
                flies(
                    home,
                    swarm,
                    self.camera,
                    self.settings.range.min(FLY_REACH),
                    time,
                    most,
                    out,
                );
            }
            if out.len() >= most {
                return;
            }
        }
    }
}

/// The point of a cell: always the same one.
fn point_of(key: [i64; 2], size: f64, soil: &dyn Fn(f64, f64) -> Option<Soil>) -> Known {
    let number =
        mix((key[0] as u32).wrapping_mul(0x9E37_79B9) ^ mix((key[1] as u32).wrapping_mul(0x85EB_CA6B)));
    let mut draw = Draw(number);
    let x = (key[0] as f64 + draw.unit()) * size;
    let z = (key[1] as f64 + draw.unit()) * size;
    let Some(soil) = soil(x, z) else {
        return Known::Unanswered;
    };
    let (share, water) = match soil.cover {
        Cover::Bare => return Known::Bare,
        Cover::Grass(density) => (f64::from(density).clamp(0.0, 1.0), false),
        Cover::Water => (1.0, true),
    };
    if !soil.height.is_finite() || !(soil.normal.y >= LEVEL) || !(share > 0.0) {
        return Known::Bare;
    }
    Known::Point(Point {
        position: DVec3::new(x, soil.height, z),
        normal: soil.normal,
        number: draw.0,
        share,
        water,
        grass: !water,
    })
}

fn point_of_tuft(tuft: &Tuft) -> Option<Point> {
    let position = tuft.position;
    if !position.is_finite() {
        return None;
    }
    // a number of its place, to the centimetre
    let [x, y, z] = position
        .to_array()
        .map(|value| (value * 100.0).floor() as i64 as u32);
    let number = mix(
        x.wrapping_mul(0x9E37_79B9) ^ mix(y.wrapping_mul(0x85EB_CA6B) ^ mix(z.wrapping_add(0x27D4_EB2F)))
    );
    Some(Point {
        position,
        normal: DVec3::Y,
        number,
        share: TUFT_AREA / POINT_AREA,
        water: tuft.reeds,
        grass: true,
    })
}

/// What flies about a point now, if anything does.
fn home(point: &Point, away: f64, abundance: &Abundance) -> Option<Home> {
    let area = POINT_AREA * point.share;
    let pick = |salt| unit(mix(point.number ^ salt));
    let butterflies = point.grass && pick(0x5BD1_E995) < abundance.butterflies * area;
    let flyable = away <= (FLY_REACH + AROUND) * (FLY_REACH + AROUND);
    let pick = pick(0x27D4_EB2F);
    let swarms = if !flyable {
        0
    } else if point.water {
        let most = if point.grass { 1.0 } else { WATER_SWARMS };
        // of so many swarms the part of one is rounded at random
        (abundance.water * area + 1.0 - pick).floor().clamp(0.0, most) as u32
    } else {
        u32::from(pick < abundance.swarms * area)
    };
    (butterflies || swarms > 0).then_some(Home {
        point: *point,
        away,
        butterflies,
        swarms,
    })
}

impl Point {
    fn draw(&self, index: u32, salt: u32) -> Draw {
        let place = mix((self.number >> 8).wrapping_mul(0x85EB_CA6B).wrapping_add(salt));
        Draw(mix(index.wrapping_mul(0x9E37_79B9) ^ place))
    }

    /// The middle of a cluster or a swarm, a little about the point.
    fn middle(&self, draw: &mut Draw) -> DVec2 {
        let (x, z) = (draw.range(-2.0, 2.0), draw.range(-2.0, 2.0));
        DVec2::new(self.position.x + x, self.position.z + z)
    }

    /// The height of the ground near the point.
    fn ground(&self, at: DVec2) -> f64 {
        let (dx, dz) = (at.x - self.position.x, at.y - self.position.z);
        self.position.y - (self.normal.x * dx + self.normal.z * dz) / self.normal.y.max(0.5)
    }
}

/// How far a point of the plan is from the camera.
fn distance(camera: DVec3, at: DVec2) -> f64 {
    at.distance(DVec2::new(camera.x, camera.z))
}

/// A kind of butterflies, the common ones the likelier.
fn species(pick: f64) -> Species {
    const SHARES: [(f64, Species); 11] = [
        (0.16, Species::Peacock),
        (0.34, Species::BrimstoneMale),
        (0.44, Species::RedAdmiral),
        (0.51, Species::OldWorldSwallowtail),
        (0.54, Species::ScarceSwallowtail),
        (0.70, Species::SmallTortoiseshell),
        (0.74, Species::PurpleEmperor),
        (0.79, Species::LargeBlue),
        (0.83, Species::Camberwell),
        (0.84, Species::Apollo),
        (0.92, Species::Comma),
    ];
    SHARES
        .iter()
        .find(|(share, _)| pick < *share)
        .map_or(Species::ScarceCopper, |(_, species)| *species)
}

fn size_of(species: Species) -> f64 {
    match species {
        Species::OldWorldSwallowtail | Species::ScarceSwallowtail => 1.2,
        Species::PurpleEmperor | Species::Camberwell | Species::Apollo => 1.1,
        Species::RedAdmiral => 1.08,
        Species::LargeBlue | Species::ScarceCopper => 0.75,
        _ => 1.0,
    }
}

/// A few butterflies of a kind, each flying about a place of its own near the others.
fn cluster(home: &Home, camera: DVec3, reach: f64, time: f64, most: usize, out: &mut Vec<Instance>) {
    let point = &home.point;
    let mut draw = point.draw(0, 0xB529_7A4D);
    let middle = point.middle(&mut draw);
    let distance = distance(camera, middle);
    if distance > reach {
        return;
    }
    let members = 3 + ((draw.unit() * 4.0) as u32).min(BUTTERFLIES - 3);
    let of_cluster = species(draw.unit());
    let spread = draw.range(1.5, 3.0);
    for member in 0..members {
        if out.len() >= most {
            return;
        }
        let mut draw = Draw(mix(draw.0 ^ (member + 1).wrapping_mul(0x27D4_EB2F)));
        let species = if of_cluster == Species::BrimstoneMale && draw.unit() >= 0.6 {
            Species::BrimstoneFemale
        } else {
            of_cluster
        };
        let around = draw.angle();
        let off = spread * draw.unit().sqrt();
        let centre = middle + DVec2::new(math::cos(around), math::sin(around)) * off;
        let half_span = draw.range(0.06, 0.07) * size_of(species);
        // the flight: two circles of their own sizes and speeds, the height rising and falling
        let (r1, r2) = (draw.range(0.6, 1.8), draw.range(0.2, 0.7));
        let w1 = cyclic(draw.range(0.15, 0.35) * draw.way());
        let speed = draw.range(0.5, 1.3);
        let (w2, w3) = (cyclic(speed), cyclic(cyclic(speed) * 1.3));
        let (p1, p2) = (draw.angle(), draw.angle());
        let wh = cyclic(draw.range(0.25, 0.6));
        let ph = draw.angle();
        let flap = cyclic(std::f64::consts::TAU * draw.range(7.0, 11.0));
        let (flap_phase, glide_phase) = (draw.angle(), draw.angle());
        let (a1, a2, a3) = (w1 * time + p1, w2 * time + p2, w3 * time + p2);
        let place = centre
            + DVec2::new(
                r1 * math::cos(a1) + r2 * math::cos(a2),
                r1 * math::sin(a1) + r2 * math::sin(a3),
            );
        let velocity = DVec2::new(
            -r1 * w1 * math::sin(a1) - r2 * w2 * math::sin(a2),
            r1 * w1 * math::cos(a1) + r2 * w3 * math::cos(a3),
        );
        let rising = wh * time + ph;
        let height = 0.9 + 1.2 * (0.5 + 0.5 * math::sin(rising));
        let climb = 0.45 * wh * math::cos(rising);
        // the wings beat, now and then a glide with them held up a little; the body bobs with the beats
        let glide = smoothstep(0.55, 0.85, math::sin(cyclic(0.7) * time + glide_phase));
        let beat = 0.5 + 0.5 * math::sin(flap * time + flap_phase);
        let angle = lerp(lerp(-20.0, 80.0, beat), 12.0, glide).to_radians();
        let y = point.ground(place) + height + 0.02 * (beat - 0.5) * (1.0 - glide);
        // smaller near the end of the reach, then gone
        let scale = half_span * (1.0 - smoothstep(reach * 0.85, reach, distance));
        out.push(winged(
            Kind::Butterfly(species),
            DVec3::new(place.x, y, place.y),
            DVec3::new(velocity.x, climb * 0.3, velocity.y),
            angle,
            scale,
        ));
    }
}

/// Some flies dancing about a place, lower over water.
fn flies(
    home: &Home,
    swarm: u32,
    camera: DVec3,
    reach: f64,
    time: f64,
    most: usize,
    out: &mut Vec<Instance>,
) {
    let point = &home.point;
    let mut draw = point.draw(swarm, 0x68E3_1DA4);
    let centre = point.middle(&mut draw);
    let distance = distance(camera, centre);
    if distance > reach {
        return;
    }
    const FEWEST: u32 = 5;
    let members = FEWEST + ((draw.unit() * f64::from(FLIES - FEWEST + 1)) as u32).min(FLIES - FEWEST);
    let height = if point.water {
        draw.range(0.4, 1.3)
    } else {
        draw.range(1.1, 2.2)
    };
    let drift = draw.angle();
    let place = centre
        + DVec2::new(
            math::sin(cyclic(0.3) * time + drift),
            math::cos(cyclic(0.23) * time + drift),
        ) * 0.4;
    let middle = DVec3::new(place.x, point.ground(place) + height, place.y);
    let scale = 0.02 * (1.0 - smoothstep(reach * 0.8, reach, distance));
    for member in 0..members {
        if out.len() >= most {
            return;
        }
        let mut own = Draw(mix(draw.0 ^ member.wrapping_mul(0x27D4_EB2F)));
        let radius = own.range(0.15, 0.5);
        let [sx, sy, sz] =
            [(2.5, 6.0), (2.0, 5.0), (3.0, 7.0)].map(|(low, high)| cyclic(own.range(low, high)));
        let [px, py, pz] = [(); 3].map(|()| own.angle());
        let around = DVec3::new(
            math::sin(sx * time + px),
            0.6 * math::sin(sy * time + py),
            math::cos(sz * time + pz),
        ) * radius;
        // a dart now and then
        let dart = DVec3::new(
            math::sin(cyclic(17.0) * time + py),
            math::sin(cyclic(13.0) * time + pz),
            math::sin(cyclic(19.0) * time + px),
        ) * 0.08;
        let velocity = DVec3::new(
            sx * math::cos(sx * time + px),
            0.0,
            -sz * math::sin(sz * time + pz),
        );
        let position = middle + around + dart;
        let fly = winged(Kind::Fly, position, velocity, 0.6, scale);
        debug_assert!(matches!(fly.stance, Stance::Wings(_)));
        out.push(fly);
    }
}

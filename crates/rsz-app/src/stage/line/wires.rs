// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Traction.cpp (wire_color), world/tractionsway.h,
// shaders/vk14/traction.frag (the colour of the ice)
//! Wires: those over the tracks, of the older kind and by types, and those of power lines. Far away they are lines which stand still in the
//! scenery. Near the camera they are put into every frame, so that the wind sways them and the ice makes them thicker, and what is within
//! reach of the hand is round.

use std::sync::Arc;

use rsz_core::WireId;
use rsz_core::glam::{DMat4, DQuat, DVec3, Vec3, Vec4};
use rsz_dynamics::weather::{Settings as WeatherPhysics, sway_profile, wire_sway};
use rsz_render::frame::{Instance, Wire, WireCasts};
use rsz_render::material::{Features, MaterialDesc};
use rsz_render::mesh::MeshVertex;
use rsz_render::{ModelId, PreparedModel, Resources};
use rsz_scenery::{Traction, WireMaterial};
use rsz_sim::objects::Shown;
use rsz_track::catenary::solid::Material;
use rsz_track::mesh::wire_lines;

use crate::content::Content;
use crate::stage::ids;
use crate::stage::land::Lines;
use crate::world::scene::WeatherScene;

/// The lines which stand still begin at this distance from the camera, metres. The others go a little farther.
pub const STILL_FROM: f32 = 90.0;
const NEAR: f64 = 110.0;
/// Pieces nearer than this are round, metres: farther away a wire is less than a pixel wide.
const ROUND: f64 = 15.0;
/// Pieces longer than this are cut where they sway, metres.
const PIECE: f64 = 8.0;
/// The wires around are looked for again when the camera went so far, metres.
const STEP: f64 = 10.0;
/// How many sides a round wire has.
const SIDES: usize = 8;
/// The original multiplies the colours of wires by the light before it takes them for sRGB, which makes them this much darker.
const SHADE: f32 = 0.55;

/// Which wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StrandId {
    /// A span of the older kind, by its place in [`Content::wires`].
    Span(u32),
    /// A span of a line by types, by its number there.
    Typed(u32),
    /// A span of a power line: the line and the number of the span.
    Power(u32, u32),
}

impl StrandId {
    /// Whether it is seen: as the scenery says, or as an event has said since. Events know only those of the older kind.
    pub fn is_seen(self, content: &Content, shown: &Shown) -> bool {
        match self {
            Self::Span(number) => {
                let own = || {
                    content
                        .wires
                        .get(number as usize)
                        .is_some_and(|span| span.visible)
                };
                shown.wires.get(&WireId(number)).copied().unwrap_or_else(own)
            }
            Self::Typed(_) | Self::Power(..) => true,
        }
    }
}

/// A straight piece of a wire.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    /// Its ends, in the world.
    pub ends: [DVec3; 2],
    /// Its thickness, metres.
    pub thickness: f32,
    /// Its colour as authored, sRGB.
    pub colour: Vec3,
}

/// All wires between two supports.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Strand {
    /// Its pieces.
    pub pieces: Vec<Piece>,
    /// The supports.
    pub run: [DVec3; 2],
}

/// The colour of a wire by its metal and its age, as authored; `wire_color` of the original.
pub fn wire_colour(material: WireMaterial, damage: i32) -> Vec3 {
    let old = damage & 1 != 0;
    let mut colour = match (material, old) {
        (WireMaterial::None, _) => Vec3::ZERO,
        (WireMaterial::Copper, true) => Vec3::new(0.0, 0.325_49, 0.288_235),
        (WireMaterial::Copper, false) => Vec3::new(0.350_98, 0.225_49, 0.1),
        (WireMaterial::Aluminium, true) => Vec3::splat(0.1),
        (WireMaterial::Aluminium, false) => Vec3::splat(0.25),
    };
    if !old && damage & 4 != 0 {
        colour = Vec3::new(0.06, 0.055, 0.05);
    } else if !old && damage & 2 != 0 {
        colour *= 0.75;
    }
    colour
}

fn old_span(span: &Traction) -> Strand {
    let origin = span.contact[0];
    if !origin.is_finite() {
        return Strand::default();
    }
    // the number says how far off the original still draws the line, mostly 2; a contact wire has 12 mm
    let thickness = if span.wire_thickness.is_finite() {
        0.006 * span.wire_thickness.clamp(1.0, 3.0)
    } else {
        0.012
    };
    let colour = wire_colour(span.material, span.damage);
    let piece = |ends: [Vec3; 2]| Piece {
        ends: ends.map(|end| origin + end.as_dvec3()),
        thickness,
        colour,
    };
    Strand {
        pieces: wire_lines(span, origin).into_iter().map(piece).collect(),
        run: span.contact,
    }
}

impl Strand {
    /// The wires of a span.
    pub fn of(content: &Content, id: StrandId) -> Self {
        let made = |lines: Vec<rsz_track::catenary::WireLine>, origin: DVec3, run: [DVec3; 2]| Strand {
            pieces: lines
                .into_iter()
                .map(|line| Piece {
                    ends: line.ends.map(|end| origin + end.as_dvec3()),
                    thickness: line.radius * 2.0,
                    colour: line.material.look().color.into(),
                })
                .collect(),
            run,
        };
        let found = match id {
            StrandId::Span(number) => content.wires.get(number as usize).map(old_span),
            StrandId::Typed(number) => content.structures.line.as_ref().and_then(|line| {
                let span = line.catenary.spans.get(number as usize)?;
                let run = span.traction.contact;
                let lines = line.catenary.span_lines(number as usize, &line.shape, run[0]);
                Some(made(lines, run[0], run))
            }),
            StrandId::Power(line, span) => {
                let (power, line, span) = (&content.structures.power, line as usize, span as usize);
                content.structures.stress(line, span).and_then(|stress| {
                    let points = &power.lines.get(line)?.what.points;
                    let run = [points.get(span)?.at, points.get(span + 1)?.at];
                    Some(made(power.span_lines(line, span, stress, run[0]), run[0], run))
                })
            }
        };
        found.unwrap_or_default()
    }

    /// As lines which stand still.
    pub fn lines(&self, out: &mut Vec<Wire>) {
        out.extend(self.pieces.iter().map(|piece| Wire {
            from: piece.ends[0],
            to: piece.ends[1],
            thickness: piece.thickness,
            colour: linear(piece.colour),
            nearest: STILL_FROM,
            casts: WireCasts::Nothing,
        }));
    }

    fn distance(&self, eye: DVec3) -> f64 {
        distance_to(self.run, eye)
    }
}

/// How far a place is from a line between two others.
pub fn distance_to(ends: [DVec3; 2], place: DVec3) -> f64 {
    let run = ends[1] - ends[0];
    let along = (place - ends[0]).dot(run) / run.length_squared().max(1e-9);
    (ends[0] + run * along.clamp(0.0, 1.0)).distance(place)
}

/// The colour of a wire as it is seen, sRGB. The colours of the original are strong, for they were chosen for lines less than a pixel
/// wide in a dark picture; the copper of a real wire has a skin of soot over it.
fn seen(colour: Vec3) -> Vec3 {
    colour.lerp(Vec3::splat(colour.element_sum() / 3.0), 0.5) * SHADE
}

/// The same as the card takes it.
fn linear(colour: Vec3) -> Vec3 {
    seen(colour).powf(2.2)
}

/// The colour of a wire with the ice on it; `ice` is that of each kind, metres.
fn iced(colour: Vec3, ice: [f32; 4]) -> Vec3 {
    // clear glaze, hard rime, soft rime, wet snow
    const COLOURS: [Vec3; 4] = [
        Vec3::new(0.50, 0.56, 0.62),
        Vec3::new(0.80, 0.83, 0.86),
        Vec3::new(0.90, 0.92, 0.95),
        Vec3::new(0.74, 0.76, 0.78),
    ];
    let all: f32 = ice.iter().sum();
    if all <= 0.0 {
        return colour;
    }
    let mixed: Vec3 = COLOURS.iter().zip(ice).map(|(colour, ice)| *colour * ice).sum();
    let share = ((all * 1000.0 - 0.3) / 5.7).clamp(0.0, 1.0);
    colour.lerp(mixed / all, share * share * (3.0 - 2.0 * share))
}

/// A round wire of 1 m along `z`, of 1 m to each side.
fn round(material: rsz_render::MaterialId) -> PreparedModel {
    let corner = |number: usize| {
        let angle = std::f32::consts::TAU * (number / 2 % SIDES) as f32 / SIDES as f32;
        let side = Vec3::new(angle.cos(), angle.sin(), 0.0);
        MeshVertex {
            position: side + Vec3::Z * (number % 2) as f32,
            normal: side,
            uv: Default::default(),
        }
    };
    let vertices: Vec<_> = (0..SIDES * 2).map(corner).collect();
    let mut indices = Vec::new();
    for side in 0..SIDES as u32 {
        let (a, b) = (side * 2, (side * 2 + 2) % (SIDES as u32 * 2));
        indices.extend([a, b, a + 1, b, b + 1, a + 1]);
    }
    let mut model = PreparedModel::default();
    model.add_mesh(&vertices, &indices, material);
    model
}

/// A piece of a strand which is cut where it sways.
#[derive(Clone, Copy, Debug)]
struct Cut {
    /// It has so many parts, and a point more.
    parts: usize,
    thickness: f32,
    /// Its colour as authored, sRGB.
    colour: Vec3,
    /// The same with the ice on it, as the card takes it.
    shown: Vec3,
}

/// A strand with all that is the same in every picture.
#[derive(Debug)]
struct Swaying {
    id: StrandId,
    strand: Strand,
    /// Its length, metres, not counting what it climbs.
    length: f64,
    /// The way across it.
    across: DVec3,
    /// Where the parts of its pieces meet when it hangs still, each with the share of the sway it gets.
    points: Vec<(DVec3, f64)>,
    cuts: Vec<Cut>,
}

impl Swaying {
    fn new(id: StrandId, strand: Strand) -> Self {
        let level = (strand.run[1] - strand.run[0]).with_y(0.0);
        let length = level.length();
        let share = |place: DVec3| {
            let along = (place - strand.run[0]).dot(level) / (length * length).max(1e-6);
            sway_profile(along)
        };
        let (mut points, mut cuts) = (Vec::new(), Vec::new());
        for piece in &strand.pieces {
            let run = piece.ends[1] - piece.ends[0];
            let parts = (run.length() / PIECE).ceil().clamp(1.0, 40.0) as usize;
            let places = (0..=parts).map(|part| piece.ends[0] + run * (part as f64 / parts as f64));
            points.extend(places.map(|place| (place, share(place))));
            cuts.push(Cut {
                parts,
                thickness: piece.thickness,
                colour: piece.colour,
                shown: linear(piece.colour),
            });
        }
        Self {
            across: DVec3::new(-level.z, 0.0, level.x) / length.max(1e-6),
            id,
            strand,
            length,
            points,
            cuts,
        }
    }

    fn cover(&mut self, ice: [f32; 4]) {
        for cut in &mut self.cuts {
            cut.shown = linear(iced(cut.colour, ice));
        }
    }
}

/// The wires near the camera.
#[derive(Default)]
pub struct Wires {
    strands: Vec<Swaying>,
    looked_from: Option<DVec3>,
    /// The ice their colours were worked out with.
    ice: [f32; 4],
    /// Which of them events have hidden or shown.
    shown: Arc<Shown>,
    lines: Vec<Wire>,
    /// A round one for each colour.
    round: Vec<([u8; 3], ModelId)>,
}

impl Wires {
    /// The lines of the last [`Wires::update`].
    pub fn lines(&self) -> &[Wire] {
        &self.lines
    }

    /// Takes over what events have hidden or shown.
    pub fn show(&mut self, shown: &Arc<Shown>) {
        self.shown = Arc::clone(shown);
        self.looked_from = None;
    }

    fn look(&mut self, content: &Content, lines: &Lines, eye: DVec3) {
        if self
            .looked_from
            .is_some_and(|last| last.distance_squared(eye) < STEP * STEP)
        {
            return;
        }
        self.looked_from = Some(eye);
        let mut old = std::mem::take(&mut self.strands);
        let near = lines.wires_near(eye, NEAR + 2.0 * STEP);
        for id in near {
            if !id.is_seen(content, &self.shown) {
                continue;
            }
            let known = old.iter().position(|known| known.id == id);
            let strand = match known {
                Some(place) => old.swap_remove(place),
                None => {
                    let mut strand = Swaying::new(id, Strand::of(content, id));
                    strand.cover(self.ice);
                    strand
                }
            };
            if strand.strand.distance(eye) < NEAR + STEP {
                self.strands.push(strand);
            }
        }
    }

    /// Puts the wires near the camera into the frame: the round ones into `instances`, the others into [`Wires::lines`].
    pub fn update(
        &mut self,
        content: &Content,
        lines: &Lines,
        resources: &mut Resources,
        weather: &WeatherScene,
        eye: DVec3,
        instances: &mut Vec<Instance>,
    ) {
        self.look(content, lines, eye);
        if self.ice != weather.wire_ice {
            self.ice = weather.wire_ice;
            self.strands.iter_mut().for_each(|strand| strand.cover(self.ice));
        }
        self.lines.clear();
        let physics = WeatherPhysics::default();
        let ice: f32 = weather.wire_ice.iter().sum();
        for (number, strand) in self.strands.iter().enumerate() {
            let Swaying { length, across, .. } = *strand;
            let run = strand.strand.run;
            // the gust which bends the grass under it goes through the span; the vehicles feel the wind without it, as in the original
            let wind = weather.wind_at(run[0].midpoint(run[1]));
            let wind = DVec3::new(wind.x.into(), 0.0, wind.y.into()).dot(across);
            let sway = if length > 1.0 {
                wire_sway(&physics, length, wind, ice.into(), 1.0)
            } else {
                0.0
            };
            let moved = |(place, share): (DVec3, f64)| place + across * (sway * share);
            let mut place = 0_u64;
            let mut points = strand.points.iter().copied();
            for cut in &strand.cuts {
                let thickness = cut.thickness + 2.0 * ice;
                let mut points = points.by_ref().take(cut.parts + 1).map(moved);
                let Some(mut from) = points.next() else { break };
                for to in points {
                    place += 1;
                    let round = is_round([from, to], eye);
                    self.lines.push(Wire {
                        from,
                        to,
                        thickness,
                        colour: cut.shown,
                        nearest: 0.0,
                        // the model of a round one is thinner than a texel, and its shadow would be full of gaps
                        casts: if round {
                            WireCasts::ShadowAlone
                        } else {
                            WireCasts::Shadow
                        },
                    });
                    if round {
                        let way = to - from;
                        let turn = DQuat::from_rotation_arc(DVec3::Z, way.normalize_or(DVec3::Z));
                        let half = f64::from(thickness) * 0.5;
                        let shape = DVec3::new(half, half, way.length());
                        let model = round_of(&mut self.round, resources, iced(cut.colour, weather.wire_ice));
                        let id = ids::WIRE | (number as u64) << 16 | place & 0xffff;
                        instances.push(Instance {
                            shadows: false,
                            ..Instance::new(
                                id,
                                model,
                                DMat4::from_scale_rotation_translation(shape, turn, from),
                            )
                        });
                    }
                    from = to;
                }
            }
        }
    }
}

/// Whether a part of a wire is so near that one sees it is round.
fn is_round(ends: [DVec3; 2], eye: DVec3) -> bool {
    // most are so far away that no line between their ends could come near, which costs less to find
    let far = |axis: usize| {
        let (one, other) = (ends[0][axis] - eye[axis], ends[1][axis] - eye[axis]);
        one.min(other) > ROUND || one.max(other) < -ROUND
    };
    !far(0) && !far(2) && distance_to(ends, eye) < ROUND
}

/// The round wire of a colour, each made once.
fn round_of(known: &mut Vec<([u8; 3], ModelId)>, resources: &mut Resources, colour: Vec3) -> ModelId {
    // ice grows slowly: some steps are enough
    let key = colour.to_array().map(|part| (part.clamp(0.0, 1.0) * 63.0) as u8);
    if let Some((_, id)) = known.iter().find(|(own, _)| *own == key) {
        return *id;
    }
    let colour = seen(colour);
    let material = resources.material(MaterialDesc {
        features: Features::COLOURED,
        colour: Some(Vec4::new(colour.x, colour.y, colour.z, 1.0)),
        specular: Some(0.3),
        glossiness: 12.0,
        ..MaterialDesc::default()
    });
    let id = resources.model(&format!("made/wire/{key:?}"));
    resources.supply_model(id, round(material));
    // nobody else has it, and it is made only once
    resources.keep_model(id);
    known.push((key, id));
    id
}

/// The material of what the lines and the poles are made of. `dusty`: dust and snow lie on it, by the heights of [`dust`](super::dust).
pub fn of_solid(resources: &mut Resources, solid: Material, dusty: bool) -> rsz_render::MaterialId {
    let look = solid.look();
    let dust = if dusty {
        Features::LINE_PART
    } else {
        Features::NONE
    };
    let [r, g, b] = look.color;
    resources.material(MaterialDesc {
        features: Features::COLOURED | dust,
        colour: Some(Vec4::new(r, g, b, 1.0)),
        specular: Some(0.2 + 0.6 * look.metalness),
        // it reflects the sky as something rough does, not as a mirror
        reflection: look.reflection * look.gloss * 0.5,
        glossiness: 4.0 + 60.0 * look.gloss,
        ..MaterialDesc::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wires_by_metal_and_age() {
        let copper = |damage| wire_colour(WireMaterial::Copper, damage);
        assert!(copper(0).x > copper(0).y, "new copper is red");
        assert!(copper(1).y > copper(1).x, "old copper is green");
        assert!((copper(2).x - copper(0).x * 0.75).abs() < 1e-6);
        assert!(copper(4).max_element() < 0.07);
    }

    #[test]
    fn ice_covers_the_colour_of_a_wire() {
        let copper = wire_colour(WireMaterial::Copper, 1);
        assert_eq!(iced(copper, [0.0; 4]), copper);
        let rime = iced(copper, [0.0, 0.008, 0.0, 0.0]);
        assert!((rime - Vec3::new(0.80, 0.83, 0.86)).length() < 1e-5);
        let thin = iced(copper, [0.002, 0.0, 0.0, 0.0]);
        assert!(thin.x > copper.x && thin.x < 0.5);
    }

    #[test]
    fn how_far_a_wire_is() {
        let ends = [DVec3::ZERO, DVec3::new(0.0, 0.0, 60.0)];
        assert_eq!(distance_to(ends, DVec3::new(3.0, 0.0, 30.0)), 3.0);
        assert_eq!(distance_to(ends, DVec3::new(0.0, 4.0, -3.0)), 5.0);
    }

    #[test]
    fn only_wires_near_the_eye_are_round() {
        let ends = [DVec3::new(-20.0, 5.0, 1.0), DVec3::new(30.0, 6.0, -2.0)];
        for x in -60..=60 {
            for z in -40..=40 {
                let eye = DVec3::new(f64::from(x), 1.7, f64::from(z));
                assert_eq!(is_round(ends, eye), distance_to(ends, eye) < ROUND, "{eye}");
            }
        }
    }

    #[test]
    fn a_strand_is_cut_where_it_sways() {
        let ends = [DVec3::ZERO, DVec3::new(0.0, 0.0, 60.0)];
        let strand = Strand {
            pieces: vec![Piece {
                ends,
                thickness: 0.012,
                colour: Vec3::splat(0.5),
            }],
            run: ends,
        };
        let mut swaying = Swaying::new(StrandId::Span(0), strand);
        assert_eq!((swaying.length, swaying.across), (60.0, DVec3::NEG_X));
        assert_eq!((swaying.cuts[0].parts, swaying.points.len()), (8, 9));
        assert_eq!(swaying.points[0], (ends[0], 0.0));
        assert_eq!(swaying.points[4], (DVec3::new(0.0, 0.0, 30.0), 1.0));
        assert_eq!(swaying.points[8], (ends[1], 0.0));
        assert_eq!(swaying.cuts[0].shown, linear(Vec3::splat(0.5)));
        let ice = [0.0, 0.008, 0.0, 0.0];
        swaying.cover(ice);
        assert_eq!(swaying.cuts[0].shown, linear(iced(Vec3::splat(0.5), ice)));
    }
}

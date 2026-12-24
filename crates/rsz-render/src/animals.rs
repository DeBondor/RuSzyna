// SPDX-License-Identifier: MPL-2.0
//! Animals beside the line, birds and insects: what `rsz-wildlife` gives, as instances.
//!
//! The figures are computed in code there. Here each of their movements is worked out once, picture by picture, into textures in the
//! layout of the shader `vat` ([`Features::VERTEX_ANIMATION`]), so any number of animals is drawn at once, each in its own moment, smoothly
//! between the pictures. Where an installation has models of its own for a movement, they take the place of the figures
//! ([`Animals::use_model`]).

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

use glam::{DMat4, DVec3, Vec3};
use rsz_wildlife::figure::{Mesh, clips_of, shape};
use rsz_wildlife::{Clip, Instance as Animal, Kind, LOOKS, Stance};

use crate::frame::{Instance, Moment};
use crate::ids::ModelId;
use crate::material::{Features, MaterialDesc, Role};
use crate::mesh::PreparedModel;
use crate::resources::Resources;
use crate::textures::PreparedTexture;

/// A movement of a kind; `None`: its wings alone.
type Movement = (Kind, Option<Clip>);

/// Pictures a second. Between them the corners go straight, which is right for legs, and for wings it takes more.
const RATE: f64 = 15.0;
const RATE_OF_WINGS: f64 = 60.0;
/// Positions of the wings of an insect, and from where to where they go, radians.
const WINGS: usize = 9;
const WING_RANGE: [f32; 2] = [-0.44, 1.4];
/// Texels of a row.
const ROW: usize = 2048;
const MOST_ROWS: usize = 8192;
/// The time of the shaders comes round after so many seconds.
const CLOCK: f64 = 4096.0;

/// Pictures of a movement: how many for each variant, and the variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pictures {
    each: usize,
    variants: usize,
}

fn rate_of(clip: Clip) -> f64 {
    match clip {
        Clip::SparrowBounding | Clip::SparrowBeating | Clip::RavenBeating | Clip::RavenGliding => {
            RATE_OF_WINGS
        }
        _ => RATE,
    }
}

fn pictures(movement: Movement) -> Pictures {
    let Some(clip) = movement.1 else {
        return Pictures {
            each: WINGS,
            variants: 1,
        };
    };
    let frames = (clip.length() * rate_of(clip)).round() as usize;
    Pictures {
        // one that repeats goes from its last picture to its first
        each: (frames + usize::from(!clip.repeats())).max(1),
        variants: match clip {
            Clip::DeerStartled | Clip::BoarStartled => 16,
            Clip::DeerFlight | Clip::BoarStart => LOOKS.len(),
            _ => 1,
        },
    }
}

/// A movement as it goes to the card.
struct Baked {
    movement: Movement,
    model: PreparedModel,
    textures: [PreparedTexture; 3],
}

fn stance(movement: Movement, variant: usize, picture: usize) -> Stance {
    match movement.1 {
        Some(clip) => Stance::Clip {
            clip,
            variant: variant as u8,
            seconds: (picture as f64 / rate_of(clip)).min(clip.length()) as f32,
        },
        None => {
            let share = picture as f32 / (WINGS - 1) as f32;
            Stance::Wings(WING_RANGE[0] + (WING_RANGE[1] - WING_RANGE[0]) * share)
        }
    }
}

/// Works a movement out. `None` when it is too large for the textures.
fn bake(movement: Movement) -> Option<Baked> {
    let Pictures { each, variants } = pictures(movement);
    let mut mesh = Mesh::default();
    let mut places: Vec<Vec3> = Vec::new();
    let mut normals: Vec<Vec3> = Vec::new();
    for variant in 0..variants {
        for picture in 0..each {
            shape(movement.0, stance(movement, variant, picture), &mut mesh);
            places.extend(mesh.vertices.iter().map(|corner| Vec3::from(corner.position)));
            normals.extend(mesh.vertices.iter().map(|corner| Vec3::from(corner.normal)));
        }
    }
    let corners = mesh.vertices.len();
    let count = each * variants;
    let rows = places.len().div_ceil(ROW) + 2;
    if places.len() != corners * count || corners == 0 || corners > 30_000 || rows > MOST_ROWS {
        return None;
    }
    shape(movement.0, stance(movement, 0, 0), &mut mesh);
    let mut model = PreparedModel::default();
    model.add_figure(&mesh);
    // whole millimetres, so that the numbers of the header are exact
    let thousandths = |value: f32| (value * 1000.0).floor();
    let low = places.iter().copied().fold(Vec3::INFINITY, Vec3::min);
    let high = places.iter().copied().fold(Vec3::NEG_INFINITY, Vec3::max);
    let low = low.to_array().map(thousandths);
    let extent = [0, 1, 2].map(|axis| thousandths(high[axis]) + 1.0 - low[axis]);
    let mut texels = [0, 1, 2].map(|_| vec![[0_u8, 0, 0, 255]; ROW * rows]);
    for (index, (place, normal)) in places.iter().zip(&normals).enumerate() {
        let at = ROW + index;
        for axis in 0..3 {
            let share = (place[axis] * 1000.0 - low[axis]) / extent[axis];
            let number = (share.clamp(0.0, 1.0) * 65535.0).round() as u16;
            texels[0][at][axis] = (number >> 8) as u8;
            texels[1][at][axis] = number as u8;
            texels[2][at][axis] = ((normal[axis] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    let two = |number: usize| [(number >> 8) as u8, number as u8];
    let lower = low.map(|value| two((value + 32768.0).clamp(0.0, 65535.0) as usize));
    let sizes = extent.map(|value| two(value.clamp(1.0, 65535.0) as usize));
    let rate = movement.1.map_or(0.0, rate_of) * 100.0;
    let pairs = [
        [[86, 65], [84, 1]],
        [lower[0], lower[1]],
        [lower[2], sizes[0]],
        [sizes[1], sizes[2]],
        [two(corners), two(count)],
        [two(1), two(rate as usize)],
        // the pictures follow each other without gaps
        [two(variants), [1, 0]],
    ];
    for (texel, [a, b]) in texels[0].iter_mut().zip(pairs) {
        *texel = [a[0], a[1], b[0], b[1]];
    }
    let [a, b, c] = texels.map(|texels| {
        let bytes: Vec<u8> = texels.into_flattened();
        PreparedTexture::of_rgba(ROW as u32, rows as u32, bytes)
    });
    Some(Baked {
        movement,
        model,
        textures: [a?, b?, c?],
    })
}

/// Which clip and moment of the pictures an animal is in at the time of the frame.
fn moment(movement: Movement, animal: &Animal, time: f64) -> Moment {
    let Pictures { each, variants } = pictures(movement);
    let (variant, picture) = match (animal.stance, movement.1) {
        (Stance::Clip { variant, seconds, .. }, Some(clip)) => {
            let seconds = if seconds.is_finite() {
                f64::from(seconds)
            } else {
                0.0
            };
            let at = seconds * rate_of(clip);
            let at = if clip.repeats() {
                at.rem_euclid(each as f64)
            } else {
                at.clamp(0.0, each as f64 - 1.001)
            };
            // the shader adds the time, so that it knows where the corners were a moment ago
            let clock = time.rem_euclid(CLOCK) * rate_of(clip);
            (usize::from(variant).min(variants - 1), at - clock)
        }
        (Stance::Wings(angle), _) => {
            let share = (angle - WING_RANGE[0]) / (WING_RANGE[1] - WING_RANGE[0]);
            let share = if share.is_finite() {
                share.clamp(0.0, 1.0)
            } else {
                0.5
            };
            (0, f64::from(share) * (WINGS as f64 - 1.001))
        }
        _ => (0, 0.0),
    };
    Moment {
        clip: (variant as f32 + 0.5) / variants as f32,
        phase: (picture / each as f64).rem_euclid(1.0) as f32,
    }
}

/// The models of all animals.
#[derive(Debug)]
pub struct Animals {
    models: HashMap<Movement, Option<ModelId>>,
    /// Models of an installation, by the movement they have.
    given: Vec<(Clip, ModelId)>,
    made: Receiver<Baked>,
    maker: Sender<Baked>,
    /// The first of the numbers its instances get.
    first_id: u64,
}

impl std::fmt::Debug for Baked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Baked").field("movement", &self.movement).finish()
    }
}

impl Animals {
    /// Without any yet. Their instances get the numbers from `first_id` on, which nobody else may use.
    pub fn new(first_id: u64) -> Self {
        let (maker, made) = channel();
        Self {
            models: HashMap::new(),
            given: Vec::new(),
            made,
            maker,
            first_id,
        }
    }

    /// Takes a model of an installation for a movement: that of [`Clip::baked`], with its materials with the shader `vat` as their files have
    /// them.
    pub fn use_model(&mut self, clip: Clip, model: ModelId) {
        self.given.retain(|(other, _)| *other != clip);
        self.given.push((clip, model));
    }

    /// Begins to make all movements of a kind ready, on another thread. Without it that happens when the first one is shown, which is then
    /// seen a moment later.
    pub fn expect(&mut self, kind: Kind) {
        let clips = clips_of(kind);
        if clips.is_empty() {
            self.begin((kind, None));
        }
        for clip in clips {
            self.begin((kind, Some(*clip)));
        }
    }

    fn begin(&mut self, movement: Movement) {
        if self.models.contains_key(&movement) {
            return;
        }
        self.models.insert(movement, None);
        let to = self.maker.clone();
        let started = std::thread::Builder::new()
            .name("rsz-animals".into())
            .spawn(move || {
                if let Some(baked) = bake(movement) {
                    // nobody may want it any more
                    let _ = to.send(baked);
                }
            });
        if let Err(error) = started {
            tracing::warn!(%error, "no thread for the figures of the animals, they are not seen");
        }
    }

    /// Adds the instances of the animals. `time` is [`Frame::time`](crate::Frame::time).
    pub fn show(
        &mut self,
        resources: &mut Resources,
        time: f64,
        animals: &[Animal],
        out: &mut Vec<Instance>,
    ) {
        while let Ok(baked) = self.made.try_recv() {
            let name = format!("rsz-animal {:?}", baked.movement);
            let mut desc = MaterialDesc {
                features: Features::MATTE
                    | Features::COLOURED
                    | Features::CORNER_COLOURS
                    | Features::VERTEX_ANIMATION,
                // with the time, each at its own moment
                special: glam::Vec4::new(1.0, 1.0, 0.0, 0.0),
                ..MaterialDesc::default()
            };
            let roles = [Role::Normal, Role::Gloss, Role::Detail];
            for (role, texture) in roles.into_iter().zip(baked.textures) {
                let id = resources.texture(&format!("{name} {role:?}"), role);
                resources.supply_texture(id, texture);
                desc = desc.with(role, id);
            }
            let mut model = baked.model;
            model.cover(resources.material(desc));
            let id = resources.model(&name);
            resources.supply_model(id, model);
            self.models.insert(baked.movement, Some(id));
        }
        for (index, animal) in animals.iter().enumerate() {
            if !animal.position.is_finite() {
                continue;
            }
            let id = self.first_id + index as u64;
            let clip = match animal.stance {
                Stance::Clip { clip, .. } => Some(clip),
                Stance::Wings(_) => None,
            };
            let given = clip.and_then(|clip| self.given.iter().find(|(other, _)| *other == clip));
            if let Some((_, model)) = given
                && let Some(turn) = animal.baked_turn(time.rem_euclid(CLOCK))
            {
                // those tell their shader the moment by the last digits of their turn, so nothing else may turn them
                let transform = DMat4::from_translation(animal.position)
                    * DMat4::from_rotation_y(f64::from(turn).to_radians())
                    * DMat4::from_scale(DVec3::splat(f64::from(animal.scale)));
                out.push(Instance::new(id, *model, transform));
                continue;
            }
            let movement = (animal.kind, clip);
            self.begin(movement);
            if let Some(Some(model)) = self.models.get(&movement) {
                out.push(Instance {
                    moment: Some(moment(movement, animal, time)),
                    ..Instance::new(id, *model, animal.matrix(DVec3::ZERO))
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [Kind; 7] = [
        Kind::Deer,
        Kind::Boar,
        Kind::Sparrow,
        Kind::Raven,
        Kind::Butterfly(rsz_wildlife::Species::Peacock),
        Kind::Fly,
        Kind::Moth(1),
    ];

    #[test]
    fn every_movement_fits_the_textures() {
        let mut bytes = 0;
        for kind in KINDS {
            let clips = clips_of(kind);
            let all: Vec<Option<Clip>> = if clips.is_empty() {
                vec![None]
            } else {
                clips.iter().copied().map(Some).collect()
            };
            for clip in all {
                let baked = bake((kind, clip)).unwrap_or_else(|| panic!("{kind:?} {clip:?}"));
                assert!(baked.model.triangles() > 10);
                let Pictures { each, variants } = pictures((kind, clip));
                let corners = baked.model.triangles() * 3;
                bytes += (each * variants * corners * 12) as u64;
            }
        }
        println!("{} MB for all animals", bytes >> 20);
        assert!(bytes < 160 << 20, "{bytes}");
    }

    #[test]
    fn the_moment_is_that_of_the_animal() {
        let deer = |clip, variant, seconds| Animal {
            kind: Kind::Deer,
            position: DVec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
            stance: Stance::Clip {
                clip,
                variant,
                seconds,
            },
        };
        for (clip, variant, seconds, time) in [
            (Clip::DeerGrazing, 0, 7.5_f32, 1234.5),
            (Clip::DeerGrazing, 0, 31.0, 10_000.25),
            (Clip::DeerFlight, 4, 2.0, 17.0),
            (Clip::DeerFlight, 2, 1000.0, 17.0),
        ] {
            let movement = (Kind::Deer, Some(clip));
            let found = moment(movement, &deer(clip, variant, seconds), time);
            let Pictures { each, variants } = pictures(movement);
            assert_eq!((found.clip * variants as f32) as usize, usize::from(variant));
            // as the shader goes on from there
            let clock = time.rem_euclid(CLOCK) * rate_of(clip);
            let picture = (f64::from(found.phase) * each as f64 + clock).rem_euclid(each as f64);
            let seconds = f64::from(seconds);
            let wanted = if clip.repeats() {
                (seconds * rate_of(clip)).rem_euclid(each as f64)
            } else {
                (seconds * rate_of(clip)).min(each as f64 - 1.0)
            };
            assert!((picture - wanted).abs() < 0.02, "{clip:?}: {picture} {wanted}");
        }
    }
}

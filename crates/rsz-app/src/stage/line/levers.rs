// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp (disconnector_target, catenary_disconnector_animate)
//! The blades of the disconnectors of the overhead line. Each is drawn by itself, for it goes over when the disconnector is switched: by
//! an event, by a script, or by somebody who clicks it.

use std::sync::Arc;

use rsz_core::glam::{DMat3, DMat4, DQuat, DVec3};
use rsz_launcher_core::text::Message;
use rsz_render::frame::Instance;
use rsz_render::mesh::MeshVertex;
use rsz_render::{ModelId, PreparedModel, Resources};
use rsz_sim::Simulation;
use rsz_sim::objects::has_earthing;
use rsz_track::catenary::solid::{Builder, Material, Shape, Substance, Wear};
use rsz_track::catenary::{Catenary, Detail, Switch};

use crate::stage::ids;
use crate::stage::line::wires::of_solid;
use crate::stage::pick::into_box;
use crate::text::{say, say_with};

/// Seconds a blade takes for its whole way.
const TRAVEL: f64 = 1.5;
/// Blades farther away than that aren't drawn, metres.
const SEEN: f64 = 400.0;
/// The clamps are so high over the foot of the insulators, metres.
const CLAMPS: f64 = 0.38;

/// A blade: where it turns, and its ways from there.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Blade {
    /// The place of its disconnector in the catenary.
    number: usize,
    /// The suspension on whose pole it is.
    suspension: usize,
    hinge: DVec3,
    /// To its end when it is closed, open and earthed.
    ends: [DVec3; 3],
    /// It has an earthing contact: open is only half of its way.
    earthing: bool,
    /// How far it is on its way: 0 closed, 1 at the other end.
    shown: f64,
    target: f64,
}

impl Blade {
    /// That of a disconnector, where the fixtures of its pole have it.
    fn new(line: &Catenary, number: usize) -> Option<Self> {
        let (file, item) = line.disconnectors.get(number)?;
        if item.card.is_empty() {
            return None;
        }
        let on = if item.on.is_empty() {
            &item.from[1]
        } else {
            &item.on
        };
        let is_it =
            |held: &rsz_track::catenary::scene::Held| held.file == *file && held.entry.head.name == *on;
        let suspension = line.suspensions.iter().position(is_it)?;
        let entry = &line.suspensions[suspension].entry;
        let (pole, at) = entry.pole.as_ref().zip(entry.at)?;
        let track = (at - pole.at).with_y(0.0).normalize_or(DVec3::Z);
        let along = DVec3::Y.cross(track);
        let side = if item.other_side { -along } else { along };
        let height = if item.height >= 0.0 {
            item.height
        } else {
            line.supports.pole(&pole.kind).top + 0.45
        };
        let base = pole.at + DVec3::Y * (entry.pole_lift + height - 0.35);
        let mut blade = Self {
            number,
            suspension,
            hinge: base - side * 0.3 + DVec3::Y * CLAMPS,
            ends: [
                side * 0.6,
                DVec3::Y * 0.55 - side * 0.2,
                -track * 0.45 - DVec3::Y * 0.2,
            ],
            earthing: has_earthing(&item.card),
            shown: 0.0,
            target: 0.0,
        };
        blade.target = blade.place_of(item.state);
        blade.shown = blade.target;
        Some(blade)
    }

    /// How far on its way it is in a state.
    fn place_of(&self, state: Switch) -> f64 {
        match state {
            Switch::Closed => 0.0,
            Switch::Open if self.earthing => 0.5,
            Switch::Open | Switch::Earthed => 1.0,
        }
    }

    /// From its hinge to its end, as it is now.
    fn end(&self) -> DVec3 {
        let (from, to, share) = match (self.earthing, self.shown) {
            (false, shown) => (self.ends[0], self.ends[1], shown),
            (true, shown) if shown <= 0.5 => (self.ends[0], self.ends[1], shown * 2.0),
            (true, shown) => (self.ends[1], self.ends[2], shown * 2.0 - 1.0),
        };
        let turn = DQuat::from_rotation_arc(from.normalize_or(DVec3::X), to.normalize_or(DVec3::X));
        let length = from.length() + (to.length() - from.length()) * share;
        DQuat::IDENTITY.slerp(turn, share) * from.normalize_or(DVec3::X) * length
    }

    /// From a bar of 1 m along `z` to the world.
    fn transform(&self) -> DMat4 {
        let end = self.end();
        let way = end.normalize_or(DVec3::Z);
        let across = way.any_orthonormal_vector();
        let turn = DMat3::from_cols(across, way.cross(across), end);
        DMat4::from_mat3_translation(turn, self.hinge)
    }

    /// Goes on to its target. Whether it is there.
    fn step(&mut self, dt: f64) -> bool {
        let step = dt / TRAVEL;
        self.shown += (self.target - self.shown).clamp(-step, step);
        (self.target - self.shown).abs() < 1e-6
    }
}

/// All blades.
#[derive(Default)]
pub struct Levers {
    all: Vec<Blade>,
    /// Those near the camera.
    near: Vec<usize>,
    /// The states they go to.
    states: Option<Arc<[Switch]>>,
    moving: bool,
    model: Option<ModelId>,
}

impl Levers {
    /// Those of a line.
    pub fn new(line: Option<&Catenary>) -> Self {
        let blades =
            line.map(|line| (0..line.disconnectors.len()).filter_map(|number| Blade::new(line, number)));
        Self {
            all: blades.into_iter().flatten().collect(),
            ..Self::default()
        }
    }

    /// The camera has moved: which of them are drawn now.
    pub fn look_around(&mut self, eye: DVec3) {
        let near = self.all.iter().enumerate();
        self.near.clear();
        self.near.extend(
            near.filter(|(_, blade)| blade.hinge.distance(eye) < SEEN)
                .map(|(index, _)| index),
        );
    }

    /// Lets them go on and puts them into the picture.
    pub fn update(
        &mut self,
        states: Option<&Arc<[Switch]>>,
        dt: f64,
        resources: &mut Resources,
        instances: &mut Vec<Instance>,
    ) {
        if self.all.is_empty() {
            return;
        }
        if let Some(now) = states
            && self.states.as_ref().is_none_or(|known| !Arc::ptr_eq(known, now))
        {
            // as they stood when the game began, or was gone on with, they stand at once
            let at_once = self.states.replace(Arc::clone(now)).is_none();
            self.follow(now, at_once);
        }
        if self.moving {
            self.moving = self
                .all
                .iter_mut()
                .map(|blade| blade.step(dt))
                .fold(false, |moving, there| moving | !there);
        }
        if self.near.is_empty() {
            return;
        }
        let model = *self.model.get_or_insert_with(|| bar(resources));
        instances.extend(self.near.iter().map(|index| {
            let blade = &self.all[*index];
            Instance::new(ids::LEVER | blade.number as u64, model, blade.transform())
        }));
    }

    fn follow(&mut self, states: &[Switch], at_once: bool) {
        for blade in &mut self.all {
            if let Some(state) = states.get(blade.number) {
                blade.target = blade.place_of(*state);
                if at_once {
                    blade.shown = blade.target;
                }
                self.moving |= blade.shown != blade.target;
            }
        }
    }

    /// The disconnector a ray meets, and how far away.
    pub fn hit(&self, eye: DVec3, way: DVec3) -> Option<(f64, usize)> {
        let hits = self.all.iter().filter_map(|blade| {
            let side = blade.ends[0].normalize_or(DVec3::X);
            let frame = DMat3::from_cols(side, DVec3::Y, side.cross(DVec3::Y)).transpose();
            // the beam with its insulators and the blade, from the one end to the other
            let low = DVec3::new(-0.25, -CLAMPS - 0.05, -0.5);
            let high = DVec3::new(0.85, 0.6, 0.5);
            let distance = into_box(frame * (eye - blade.hinge), frame * way, low, high)?;
            Some((distance, blade.number))
        });
        hits.min_by(|(one, _), (other, _)| one.total_cmp(other))
    }
}

/// Brings the states of the disconnectors to those of the simulation. Nothing is made as long as none is another.
pub fn follow(known: &mut Option<Arc<[Switch]>>, simulation: &Simulation) {
    let (Some(line), Some(supply)) = (&simulation.content().line, simulation.supply()) else {
        return;
    };
    let count = line.disconnectors.len();
    let now = || (0..count).map(|index| supply.switch_state(index).unwrap_or(Switch::Closed));
    if known
        .as_ref()
        .is_none_or(|known| !now().eq(known.iter().copied()))
    {
        *known = Some(now().collect());
    }
}

/// The name of a disconnector and what there is to say of it: how it stands, and how after a click.
pub fn describe(simulation: &Simulation, index: usize) -> Option<(Message, Vec<Message>)> {
    let lever = simulation.disconnector(index)?;
    let now = match lever.state {
        Switch::Closed => "look.disconnector_closed",
        Switch::Open => "look.disconnector_open",
        Switch::Earthed => "look.disconnector_earthed",
    };
    let next = match lever.next {
        Switch::Closed => "look.disconnector_to_closed",
        Switch::Open => "look.disconnector_to_open",
        Switch::Earthed => "look.disconnector_to_earthed",
    };
    let name = say_with("look.disconnector", &[("name", lever.name), ("card", lever.card)]);
    Some((name, vec![say(now), say(next)]))
}

/// A bar of 1 m along `z`, as the blades are made of.
fn bar(resources: &mut Resources) -> ModelId {
    let material = Material::Wire(Substance::Copper, Wear::Worn);
    let mut builder = Builder::new(DVec3::ZERO);
    builder.bar(material, DVec3::ZERO, DVec3::Z, 0.03);
    let mut model = PreparedModel::default();
    for shape in builder.finish() {
        let corner = |vertex: &rsz_track::mesh::Vertex| MeshVertex {
            position: vertex.position,
            normal: vertex.normal,
            uv: vertex.uv,
        };
        let corners: Vec<_> = shape.vertices.iter().map(corner).collect();
        model.add_mesh(
            &corners,
            &shape.indices,
            of_solid(resources, shape.material, false),
        );
    }
    let id = resources.model("blade of a disconnector");
    resources.supply_model(id, model);
    resources.keep_model(id);
    id
}

/// What stands on the pole of a suspension beside its bracket, without the blades of the disconnectors: those are what is elsewhere when
/// the disconnectors are open.
pub fn fixtures(line: &Catenary, suspension: usize, origin: DVec3, detail: Detail) -> Vec<Shape> {
    let shapes = |state: Switch| line.fixtures(suspension, &|_| state, origin, detail);
    let mut closed = shapes(Switch::Closed);
    let has_blade = (0..line.disconnectors.len())
        .filter_map(|number| Blade::new(line, number))
        .any(|blade| blade.suspension == suspension);
    if !has_blade {
        return closed;
    }
    for (shape, open) in closed.iter_mut().zip(shapes(Switch::Open)) {
        if shape.vertices.len() != open.vertices.len() {
            continue;
        }
        let moves = |corner: u32| {
            let [one, other] = [&shape.vertices, &open.vertices].map(|all| all[corner as usize].position);
            one.distance(other) > 1e-4
        };
        let triangles = shape.indices.as_chunks::<3>().0.iter();
        let kept: Vec<u32> = triangles
            .filter(|triangle| !triangle.iter().all(|corner| moves(*corner)))
            .flatten()
            .copied()
            .collect();
        shape.indices = kept;
    }
    closed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blade(earthing: bool) -> Blade {
        Blade {
            number: 0,
            suspension: 0,
            hinge: DVec3::new(10.0, 8.0, 0.0),
            ends: [
                DVec3::X * 0.6,
                DVec3::new(-0.2, 0.55, 0.0),
                DVec3::new(0.0, -0.2, -0.45),
            ],
            earthing,
            shown: 0.0,
            target: 0.0,
        }
    }

    fn levers(blade: Blade) -> Levers {
        Levers {
            all: vec![blade],
            ..Levers::default()
        }
    }

    #[test]
    fn a_blade_goes_over_in_a_second_and_a_half() {
        let mut levers = levers(blade(false));
        levers.follow(&[Switch::Open], false);
        assert!(levers.moving);
        let blade = &mut levers.all[0];
        let mut steps = 0;
        while !blade.step(0.05) {
            steps += 1;
            assert!(steps < 100);
            let end = blade.end();
            assert!(
                (0.55..0.61).contains(&end.length()),
                "it turns, and isn't drawn in: {end}"
            );
        }
        assert!((29..=31).contains(&(steps + 1)), "{steps}");
        assert!(blade.end().distance(blade.ends[1]) < 1e-5);
        // half of the way to open is enough for one which could go on to earth
        let mut with_earth = self::blade(true);
        with_earth.target = with_earth.place_of(Switch::Open);
        assert!(!with_earth.step(0.7) && with_earth.step(0.06));
        assert!(with_earth.end().distance(with_earth.ends[1]) < 1e-5);
        with_earth.target = with_earth.place_of(Switch::Earthed);
        assert!(with_earth.step(0.76));
        assert!(with_earth.end().distance(with_earth.ends[2]) < 1e-5);
    }

    #[test]
    fn it_stands_at_once_as_the_game_begins() {
        let mut levers = levers(blade(false));
        levers.follow(&[Switch::Open], true);
        assert!(!levers.moving);
        let transform = levers.all[0].transform();
        let end = transform.transform_point3(DVec3::Z);
        assert!(end.distance(DVec3::new(9.8, 8.55, 0.0)) < 1e-9);
        assert!(transform.determinant() > 0.0, "it isn't turned inside out");
    }

    #[test]
    fn a_ray_meets_a_disconnector() {
        let levers = levers(blade(false));
        let eye = DVec3::new(10.3, 8.0, -300.0);
        let (distance, number) = levers.hit(eye, DVec3::Z).expect("it is there");
        assert!((distance - 299.5).abs() < 1e-6 && number == 0);
        assert!(levers.hit(eye + DVec3::X * 2.0, DVec3::Z).is_none());
        assert!(levers.hit(eye, DVec3::NEG_Z).is_none());
    }
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/Model3d.cpp
//! Finding one's way in the tree of the submodels.

use std::collections::HashMap;

use rsz_core::glam::{Mat4, Vec3};

use crate::bounds::Aabb;
use crate::model::{Kind, Model, SubmodelId};

/// Branches which are no farther apart than this are one thing, m.
const SAME_PLACE: f32 = 0.25;

impl Model {
    /// The first submodel of that name, in any case, in the order the original looks: the submodels which hang on the same
    /// one come before what hangs on them, and of the latter the last come first. An empty name finds none.
    pub fn find(&self, name: &str) -> Option<SubmodelId> {
        let mut found = self.find_all(name);
        found.next()
    }

    /// All submodels of that name, in the same order.
    pub fn find_all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = SubmodelId> + 'a {
        let same = move |id: &SubmodelId| !name.is_empty() && self[*id].name.eq_ignore_ascii_case(name);
        SearchOrder {
            model: self,
            list: &self.roots,
            waiting: Vec::new(),
        }
        .filter(same)
    }

    /// The submodel and all below it, in the order they are drawn in.
    pub fn branch(&self, top: SubmodelId) -> impl Iterator<Item = SubmodelId> + '_ {
        let mut waiting = vec![top];
        std::iter::from_fn(move || {
            let id = waiting.pop()?;
            waiting.extend(self[id].children.iter().rev());
            Some(id)
        })
    }

    /// The letters a text display ([`Kind::Text`]) shows for a text, in the order they are drawn in: the submodels which hang
    /// on it, each named by its letter. As in the original the first character of the text isn't shown, and a letter the
    /// display lacks is left out.
    pub fn letters(&self, display: SubmodelId, text: &str) -> Vec<SubmodelId> {
        let letters: HashMap<char, SubmodelId> = self[display]
            .children
            .iter()
            .filter_map(|&id| Some((self[id].name.chars().next()?, id)))
            .collect();
        text.chars()
            .skip(1)
            .filter_map(|letter| letters.get(&letter).copied())
            .collect()
    }

    /// The distances at which some submodel begins or stops being drawn, squared, in order. Between two of them the model
    /// looks the same.
    pub fn distance_bounds(&self) -> Vec<f32> {
        let mut bounds: Vec<f32> = self
            .submodels
            .iter()
            .flat_map(|submodel| {
                let near = Some(submodel.min_distance_squared).filter(|&distance| distance > 0.0);
                let far = Some(submodel.max_distance_squared).filter(|&distance| distance < f32::MAX);
                [near, far]
            })
            .flatten()
            .collect();
        bounds.sort_by(f32::total_cmp);
        bounds.dedup();
        bounds
    }

    /// The names of the places smoke comes from, and where they are in the model.
    pub fn smoke_sources(&self) -> Vec<(&str, Vec3)> {
        let transforms = self.rest_transforms();
        self.iter()
            .filter(|(_, submodel)| submodel.is_smoke_source())
            .map(|(id, submodel)| (submodel.name.as_str(), place(&transforms[id.index()])))
            .collect()
    }

    /// Which submodels take the same variant of their textures (see [`TextureBinding`](crate::TextureBinding)), by the
    /// places of the submodels in the table. What hangs on a root is one thing with all below it; two such things at the same
    /// place are levels of detail of one, so they share a group too.
    pub fn variant_groups(&self) -> Vec<u32> {
        let transforms = self.rest_transforms();
        let mut groups = vec![0; self.len()];
        let mut places = Places::default();
        for &root in &self.roots {
            groups[root.index()] = places.group(self.branch_place(root, &transforms));
            for &branch in &self[root].children {
                let group = places.group(self.branch_place(branch, &transforms));
                for id in self.branch(branch) {
                    groups[id.index()] = group;
                }
            }
        }
        groups
    }

    /// Where a branch is: at its origin, or in its middle if that is the origin of the model as well, for in many models the
    /// transforms are worked into the vertices.
    fn branch_place(&self, top: SubmodelId, transforms: &[Mat4]) -> Vec3 {
        let origin = place(&transforms[top.index()]);
        if origin.length_squared() > SAME_PLACE * SAME_PLACE {
            return origin;
        }
        let points = self.branch(top).flat_map(|id| {
            let transform = transforms[id.index()];
            let points = self.points(id);
            points.map(move |point| transform.transform_point3(point))
        });
        Aabb::around(points).map_or(origin, |bounds| bounds.centre())
    }

    /// The points a submodel is made of, in its own frame.
    pub(crate) fn points(&self, id: SubmodelId) -> impl Iterator<Item = Vec3> + '_ {
        let (vertices, stars, light) = match &self[id].kind {
            Kind::Mesh(geometry) => (geometry.vertices(), &[][..], None),
            Kind::Stars(stars) => (&[][..], stars.as_slice(), None),
            Kind::Light(_) => (&[][..], &[][..], Some(Vec3::ZERO)),
            Kind::Group | Kind::Text => (&[][..], &[][..], None),
        };
        vertices
            .iter()
            .map(|vertex| vertex.position)
            .chain(stars.iter().map(|star| star.position))
            .chain(light)
    }

    /// Gives the levels of detail of a part of the overhead line their distances: the roots named `<part>_LOD<digit>` which
    /// have none of their own change at 20, 40, 100, 300 and 400 m, and the last level a part has is seen up to 500 m, or 400 m
    /// for a small model. Models which aren't in a folder `siec_trakcyjna` are left alone.
    pub fn assign_level_distances(&mut self, path: &str) {
        self.assign_level_distances_with(path, false);
    }

    /// The same, where `far_supports` (`gfx.catenary.far_supports` of the original, off by default, #1050) makes the
    /// supports, which are the models in the folders of poles, gantries, half gantries and beams, change twice as far away
    /// and be seen up to 2000 m.
    pub fn assign_level_distances_with(&mut self, path: &str, far_supports: bool) {
        const LIMITS: [f32; 6] = [0.0, 20.0, 40.0, 100.0, 300.0, 400.0];
        const FARTHEST: f32 = 15_000.0;
        const SUPPORTS: [&str; 4] = ["slupy", "bramki", "polbramki", "dzwigary"];
        let path = path.to_ascii_lowercase().replace('\\', "/");
        if !path.contains("siec_trakcyjna/") {
            return;
        }
        let support = far_supports
            && SUPPORTS
                .iter()
                .any(|folder| path.contains(&format!("siec_trakcyjna/{folder}/")));
        let scale: f32 = if support { 2.0 } else { 1.0 };
        let radius = self.original_radius();
        let vanish: f32 = if support {
            2000.0
        } else if radius > 0.0 && radius < 0.5 {
            400.0
        } else {
            500.0
        };
        let levels: Vec<(SubmodelId, String, usize)> = self
            .roots
            .iter()
            .filter_map(|&id| {
                let root = &self[id];
                let (part, level) = level_of(&root.name)?;
                let default = root.min_distance_squared == 0.0
                    && root.max_distance_squared >= FARTHEST * FARTHEST * 0.99;
                default.then(|| (id, part.to_owned(), level))
            })
            .collect();
        let mut last: HashMap<&str, usize> = HashMap::new();
        for (_, part, level) in &levels {
            let last = last.entry(part).or_default();
            *last = (*last).max(*level);
        }
        for (id, part, level) in &levels {
            let near = LIMITS[(*level).min(LIMITS.len() - 1)] * scale;
            let far = if last.get(part.as_str()) == Some(level) {
                vanish.max(near + 100.0)
            } else {
                LIMITS.get(level + 1).map_or(FARTHEST, |limit| limit * scale)
            };
            let root = &mut self.submodels[id.index()];
            root.min_distance_squared = near * near;
            root.max_distance_squared = far * far;
        }
    }

    /// The radius of the model as the original works it out: from the middle of each submodel, not turned with it, so that
    /// it is mostly too large. The size of a "small model" above is measured by it.
    fn original_radius(&self) -> f32 {
        let transforms = self.rest_transforms();
        let radius = |(id, _)| {
            let transform = transforms[SubmodelId::index(id)];
            let factor = 1.0 / self.points(id).count() as f32;
            let middle: Vec3 = self
                .points(id)
                .map(|point| transform.transform_point3(point) * factor)
                .sum();
            self.points(id)
                .map(|point| (middle + point).length_squared())
                .fold(0.0, f32::max)
        };
        self.iter().map(radius).fold(0.0, f32::max).sqrt()
    }
}

/// The part and the level of detail a name says: `wire_LOD2` is level 2 of `wire`.
fn level_of(name: &str) -> Option<(&str, usize)> {
    let (part, mark) = name.split_at_checked(name.len().checked_sub(5)?)?;
    let digit = mark.as_bytes()[4];
    let marked = mark.is_ascii() && mark[..4].eq_ignore_ascii_case("_lod") && digit.is_ascii_digit();
    (marked && !part.is_empty()).then(|| (part, usize::from(digit - b'0')))
}

fn place(transform: &Mat4) -> Vec3 {
    transform.w_axis.truncate()
}

/// The groups of the places so far, by the cells of a grid they are in.
#[derive(Default)]
struct Places {
    count: u32,
    cells: HashMap<[i64; 3], Vec<(u32, Vec3)>>,
}

impl Places {
    /// The first group whose place is near enough, or a new one.
    fn group(&mut self, at: Vec3) -> u32 {
        let at = if at.is_finite() { at } else { Vec3::ZERO };
        let cell = at
            .to_array()
            .map(|value| f64::from(value / SAME_PLACE).floor() as i64);
        let near = (0..27).filter_map(|side: i64| {
            let offset = [side % 3 - 1, side / 3 % 3 - 1, side / 9 - 1];
            let cell = std::array::from_fn(|axis| cell[axis].saturating_add(offset[axis]));
            self.cells
                .get(&cell)?
                .iter()
                .find(|(_, place)| place.distance_squared(at) < SAME_PLACE * SAME_PLACE)
                .map(|&(group, _)| group)
        });
        if let Some(group) = near.min() {
            return group;
        }
        let group = self.count;
        self.count += 1;
        self.cells.entry(cell).or_default().push((group, at));
        group
    }
}

/// Goes through a model the way [`Model::find`] says.
struct SearchOrder<'m> {
    model: &'m Model,
    list: &'m [SubmodelId],
    waiting: Vec<&'m [SubmodelId]>,
}

impl Iterator for SearchOrder<'_> {
    type Item = SubmodelId;

    fn next(&mut self) -> Option<SubmodelId> {
        while self.list.is_empty() {
            self.list = self.waiting.pop()?;
        }
        let (&id, rest) = self.list.split_first()?;
        self.list = rest;
        let children = &self.model[id].children;
        if !children.is_empty() {
            self.waiting.push(children);
        }
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Geometry, Vertex};
    use crate::model::Submodel;

    fn group(name: &str) -> Submodel {
        Submodel::new(name, Kind::Group)
    }

    fn mesh(name: &str, points: [[f32; 3]; 3]) -> Submodel {
        let vertices = points.map(|point| Vertex {
            position: point.into(),
            ..Vertex::default()
        });
        Submodel::new(name, Kind::Mesh(Geometry::new(vertices.to_vec(), None).unwrap()))
    }

    #[test]
    fn search_goes_as_in_the_original() {
        let mut model = Model::default();
        let a = model.add(None, group("a"));
        let a1 = model.add(Some(a), group("x"));
        let a11 = model.add(Some(a1), group("deep"));
        let a2 = model.add(Some(a), group("Door"));
        let b = model.add(None, group("b"));
        let b1 = model.add(Some(b), group("x"));
        let c = model.add(None, group("DOOR"));
        let order = SearchOrder {
            model: &model,
            list: model.roots(),
            waiting: Vec::new(),
        };
        assert_eq!(order.collect::<Vec<_>>(), [a, b, c, b1, a1, a2, a11]);
        assert_eq!(model.find("X"), Some(b1), "that of the last root");
        assert_eq!(model.find_all("door").collect::<Vec<_>>(), [c, a2]);
        assert_eq!((model.find(""), model.find("y")), (None, None));
        assert_eq!(model.branch(a).collect::<Vec<_>>(), [a, a1, a11, a2]);
    }

    #[test]
    fn display_shows_what_letters_it_has() {
        let mut model = Model::default();
        let display = model.add(None, Submodel::new("display", Kind::Text));
        let mut letter = |name| model.add(Some(display), group(name));
        let (k, l, o) = (letter("K"), letter("Łl"), letter("o"));
        assert_eq!(model.letters(display, "*Koło Łok"), [k, o, o, l, o]);
        assert!(model.letters(display, "").is_empty());
    }

    #[test]
    fn levels_of_the_overhead_line_get_their_distances() {
        let large = [[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [0.0, 5.0, 0.0]];
        let mut model = Model::default();
        for name in [
            "wire_LOD0",
            "wire_lod1",
            "wire_LOD2",
            "clamp_LOD1",
            "bolt_LOD7",
            "other",
            "_LOD1",
        ] {
            model.add(None, mesh(name, large));
        }
        let mut own = mesh("own_LOD0", large);
        own.max_distance_squared = 9.0;
        model.add(None, own);
        let untouched = model.clone();
        model.assign_level_distances("models/bud/wire");
        assert_eq!(model, untouched);
        model.assign_level_distances("models\\Siec_Trakcyjna\\wire");
        let ranges: Vec<(f32, f32)> = model
            .iter()
            .map(|(_, s)| (s.min_distance_squared.sqrt(), s.max_distance_squared.sqrt()))
            .collect();
        let default = (0.0, 15_000.0);
        assert_eq!(
            ranges,
            [
                (0.0, 20.0),
                (20.0, 40.0),
                (40.0, 500.0),
                (20.0, 500.0),
                (400.0, 500.0),
                default,
                default,
                (0.0, 3.0)
            ]
        );
        assert_eq!(model.distance_bounds()[..3], [9.0, 400.0, 1600.0]);

        let mut small = Model::default();
        small.add(
            None,
            mesh("bolt_LOD0", large.map(|point| point.map(|x| x * 0.05))),
        );
        small.assign_level_distances("siec_trakcyjna/bolt");
        assert_eq!(small.submodels[0].max_distance_squared, 160_000.0);
    }

    /// `gfx.catenary.far_supports` of the original.
    #[test]
    fn supports_change_twice_as_far() {
        let corners = [[0.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.0, 0.1, 0.0]];
        let mut model = Model::default();
        for name in ["pole_LOD0", "pole_LOD1", "pole_LOD2", "plate_LOD7"] {
            model.add(None, mesh(name, corners));
        }
        let ranges = |path: &str, far: bool| {
            let mut model = model.clone();
            model.assign_level_distances_with(path, far);
            let range = |s: &Submodel| [s.min_distance_squared, s.max_distance_squared].map(f32::sqrt);
            model.iter().map(|(_, s)| range(s)).collect::<Vec<_>>()
        };
        let near = [[0.0, 20.0], [20.0, 40.0], [40.0, 400.0], [400.0, 500.0]];
        let far = [[0.0, 40.0], [40.0, 80.0], [80.0, 2000.0], [800.0, 2000.0]];
        for folder in ["slupy", "bramki", "polbramki", "dzwigary"] {
            let path = format!("Models\\siec_trakcyjna/{folder}/x");
            assert_eq!(ranges(&path, true), far, "{folder}");
            assert_eq!(ranges(&path, false), near, "{folder}");
        }
        assert_eq!(ranges("siec_trakcyjna/osprzet/x", true), near);
        assert_eq!(ranges("bud/slupy/x", true), [[0.0, 15_000.0]; 4]);
    }

    #[test]
    fn things_at_one_place_share_a_variant() {
        let at = |x: f32| [[x - 1.0, 0.0, 0.0], [x + 1.0, 0.0, 0.0], [x, 0.0, 1.0]];
        let mut model = Model::default();
        let load = model.add(None, group("load"));
        let first = model.add(Some(load), mesh("box", at(5.0)));
        let lid = model.add(Some(first), mesh("lid", at(5.0)));
        let second = model.add(Some(load), mesh("box", at(9.0)));
        // a level of detail of the first one, a little off
        let far = model.add(Some(load), mesh("box_far", at(5.2)));
        let mut placed = group("placed");
        placed.transform = Mat4::from_translation(Vec3::new(9.1, 0.0, 0.5));
        let placed = model.add(Some(load), placed);
        let groups = model.variant_groups();
        let of = |id: SubmodelId| groups[id.index()];
        assert_eq!(
            [load, first, lid, second, far, placed].map(of),
            [0, 1, 1, 2, 1, 2]
        );
    }

    #[test]
    fn smoke_sources_are_placed_in_the_model() {
        let mut model = Model::default();
        let mut body = group("body");
        body.transform = Mat4::from_translation(Vec3::Y);
        let body = model.add(None, body);
        let mut chimney = group("smokesource_1");
        chimney.transform = Mat4::from_translation(Vec3::Z);
        model.add(Some(body), chimney);
        assert_eq!(
            model.smoke_sources(),
            [("smokesource_1", Vec3::new(0.0, 1.0, 1.0))]
        );
    }
}

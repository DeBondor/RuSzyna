// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): the finding of the glasses in rendering/common/windscreenwater.cpp in
// what it does, written anew
//! The panes of glass of a cab.
//!
//! The original keeps the water in the coordinates of the texture of a glass, so it needs materials made for that. Most cabs have none: their
//! glass is one plain texture, laid on every pane alike. So the triangles of the glass are put together here into panes, each with a frame of its
//! own in metres, and the water lies in those. What a texture says is only needed for the field of the wipers, when there is one.

use std::hash::{DefaultHasher, Hash, Hasher};

use glam::{Mat4, Vec2, Vec3};
use rsz_model::{Model, Passes, Skin, Submodel, SubmodelId, Surface};

use crate::ids::TextureId;

/// The most panes of a cab. The shaders have the same number.
pub const MOST_PANES: usize = 16;
/// Triangles belong to a pane while they are turned by less than this from the middle of it: cosine of 40 degrees.
const TURNED: f32 = 0.766;
/// Corners closer than this are one, metres.
const JOINED: f32 = 0.004;
/// Smaller panes are the glass of a gauge, square metres.
const SMALLEST: f32 = 0.03;
/// Triangles taken from a model, far more than a glass has.
const MOST_TRIANGLES: usize = 50_000;

/// A triangle of a pane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PaneTriangle {
    /// Its corners from the lower left corner of the pane, metres: to the right and up as seen from outside.
    pub corners: [Vec2; 3],
    /// Their places in the texture.
    pub uv: [Vec2; 3],
}

/// A pane of glass in the frame of the model of the cab.
#[derive(Clone, Debug, PartialEq)]
pub struct Pane {
    /// Its middle, metres.
    pub centre: Vec3,
    /// Along it to the right, seen from outside.
    pub right: Vec3,
    /// Along it, upwards.
    pub up: Vec3,
    /// Away from the cab.
    pub out: Vec3,
    /// Half of its width and height, metres.
    pub half: Vec2,
    /// How far a bent pane goes away from its plane, metres.
    pub bent: f32,
    /// Its area, square metres.
    pub area: f32,
    /// The picture which tells when each wiper is where: a channel for each of up to four, 0 where it doesn't go, else how far along its way it is.
    pub mask: Option<TextureId>,
    pub(crate) triangles: Vec<PaneTriangle>,
}

/// The panes of glass of a cab, the ones with wipers and the largest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panes {
    list: Vec<Pane>,
    /// Differs between cabs.
    pub(crate) stamp: u64,
}

/// What is known of the glass of a submodel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Glass {
    /// The field of the wipers, `texture_wipermask` of the material.
    pub mask: Option<TextureId>,
}

struct Triangle {
    corners: [Vec3; 3],
    uv: [Vec2; 3],
    /// Out of the cab.
    normal: Vec3,
    area: f32,
    mask: Option<TextureId>,
    taken: bool,
}

/// Whether a submodel is a pane of glass by what it is made of: drawn with the translucent things, its name or that of its material being
/// a word for glass. For cabs without materials made for windscreens.
pub fn is_glass(submodel: &Submodel) -> bool {
    const WORDS: [&str; 8] = [
        "szyb",
        "szkl",
        "glass",
        "window",
        "okno",
        "okna",
        "windshield",
        "windscreen",
    ];
    // of headlights, gauges and screens
    const NOT: [&str; 7] = [
        "reflektor",
        "zegar",
        "manometr",
        "gauge",
        "lamp",
        "monitor",
        "ekran",
    ];
    let has = |name: &str, words: &[&str]| {
        let name = name.to_ascii_lowercase();
        words.iter().any(|word| name.contains(word))
    };
    let material = match &submodel.surface {
        Surface::Material(name) => {
            let name = name.replace('\\', "/");
            name.rsplit('/').next().unwrap_or_default().to_owned()
        }
        _ => String::new(),
    };
    (has(&submodel.name, &WORDS) || has(&material, &WORDS))
        && !has(&submodel.name, &NOT)
        && !has(&material, &NOT)
}

/// Gives the panes of glass of the body of a vehicle which are covered with a replaceable skin a material of their own, since the skin covers the
/// painted walls too, and those don't get wet like glass. Returns the skins and the names of the new materials: each is that of its skin made
/// [`with_weather`](crate::material::MaterialDesc::with_weather). For the vehicle whose cab it is, before it is made ready to be drawn.
pub fn split_glass(model: &mut Model) -> Vec<(Skin, String)> {
    let glass: Vec<(SubmodelId, Skin)> = model
        .iter()
        .filter(|(_, submodel)| is_glass(submodel))
        .filter_map(|(id, submodel)| match submodel.surface {
            Surface::Skin(skin) => Some((id, skin)),
            _ => None,
        })
        .collect();
    let mut names = Vec::new();
    for (id, skin) in glass {
        let name = format!("glass of skin {}", skin.index() + 1);
        model[id].surface = Surface::Material(name.clone());
        model[id].passes = Passes::Translucent;
        if !names.contains(&(skin, name.clone())) {
            names.push((skin, name));
        }
    }
    names
}

impl Panes {
    /// Finds the panes in the model of a cab at rest. `glass` tells which submodels are glass and what is known of it: those whose
    /// material has [`Features::WIPED`](crate::material::Features::WIPED), and [`is_glass`] for the rest.
    pub fn find(model: &Model, glass: impl Fn(SubmodelId, &Submodel) -> Option<Glass>) -> Self {
        let transforms = model.rest_transforms();
        Self::posed(model, &transforms, glass)
    }

    /// The same with the transforms of [`Model::pose`]: for windows which are open.
    pub fn posed(
        model: &Model,
        pose: &[Mat4],
        glass: impl Fn(SubmodelId, &Submodel) -> Option<Glass>,
    ) -> Self {
        // the middle of the cab, for all glass is around it
        let Some(bounds) = model.bounds() else {
            return Self::default();
        };
        let inside = bounds.centre();
        let mut triangles = Vec::new();
        for part in model.parts_posed(pose, |submodel| submodel.visible && submodel.drawn_at(0.0)) {
            let Some(found) = glass(part.id, part.submodel) else {
                continue;
            };
            let vertices = part.geometry.vertices();
            for corners in part.geometry.indices().as_chunks::<3>().0 {
                let corner = |at: usize| vertices.get(corners[at] as usize);
                let (Some(a), Some(b), Some(c)) = (corner(0), corner(1), corner(2)) else {
                    continue;
                };
                let place = [a, b, c].map(|vertex| part.transform.transform_point3(vertex.position));
                push(&mut triangles, place, [a.uv, b.uv, c.uv], inside, found.mask);
            }
        }
        Self::of_triangles(triangles)
    }

    /// Panes out of triangles, with the places of their corners in the texture. `inside` is a place in the cab.
    pub fn of_mesh(
        corners: impl IntoIterator<Item = ([Vec3; 3], [Vec2; 3])>,
        inside: Vec3,
        mask: Option<TextureId>,
    ) -> Self {
        let mut triangles = Vec::new();
        for (place, uv) in corners {
            push(&mut triangles, place, uv, inside, mask);
        }
        Self::of_triangles(triangles)
    }

    fn of_triangles(mut triangles: Vec<Triangle>) -> Self {
        // which triangles share a corner
        let cell = |corner: Vec3| (corner / JOINED).round().as_ivec3();
        let mut around: std::collections::HashMap<glam::IVec3, Vec<u32>> = std::collections::HashMap::new();
        for (index, triangle) in triangles.iter().enumerate() {
            for corner in triangle.corners {
                around.entry(cell(corner)).or_default().push(index as u32);
            }
        }
        let mut list: Vec<Pane> = Vec::new();
        for first in 0..triangles.len() {
            if triangles[first].taken {
                continue;
            }
            triangles[first].taken = true;
            let mut members = vec![first];
            let mut sum = triangles[first].normal * triangles[first].area;
            let mut next = 0;
            while let Some(&index) = members.get(next) {
                next += 1;
                for corner in triangles[index].corners {
                    for &other in around.get(&cell(corner)).into_iter().flatten() {
                        let other = other as usize;
                        let mean = sum.normalize_or_zero();
                        let candidate = &triangles[other];
                        if candidate.taken
                            || candidate.mask != triangles[first].mask
                            || candidate.normal.dot(mean) < TURNED
                        {
                            continue;
                        }
                        sum += candidate.normal * candidate.area;
                        triangles[other].taken = true;
                        members.push(other);
                    }
                }
            }
            let members: Vec<&Triangle> = members.iter().map(|&index| &triangles[index]).collect();
            if let Some(pane) = pane_of(&members, sum) {
                list.push(pane);
            }
        }
        // glass has two sides, and often a second pane right behind the first: the water lies on the outer one
        list.sort_by(|a, b| b.area.total_cmp(&a.area));
        let mut kept: Vec<Pane> = Vec::new();
        for pane in list {
            let double = kept.iter_mut().find(|other| {
                let way = pane.centre - other.centre;
                other.out.dot(pane.out) > 0.95
                    && way.dot(other.out).abs() < 0.08 + other.bent
                    && way.dot(other.right).abs() < other.half.x * 0.5
                    && way.dot(other.up).abs() < other.half.y * 0.5
            });
            match double {
                Some(other) if pane.mask.is_some() && other.mask.is_none() => *other = pane,
                Some(_) => {}
                None => kept.push(pane),
            }
        }
        kept.sort_by(|a, b| {
            let first = b.mask.is_some().cmp(&a.mask.is_some());
            first.then(b.area.total_cmp(&a.area))
        });
        kept.truncate(MOST_PANES);
        let mut hasher = DefaultHasher::new();
        for pane in &kept {
            let numbers = [pane.centre, pane.right, pane.up, pane.half.extend(pane.area)];
            for number in numbers.iter().flat_map(|vector| vector.to_array()) {
                number.to_bits().hash(&mut hasher);
            }
            pane.mask.hash(&mut hasher);
        }
        Self {
            stamp: hasher.finish(),
            list: kept,
        }
    }

    /// They, the ones with wipers and the largest first.
    pub fn list(&self) -> &[Pane] {
        &self.list
    }

    /// Whether there is no glass.
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

fn push(
    triangles: &mut Vec<Triangle>,
    corners: [Vec3; 3],
    uv: [Vec2; 3],
    inside: Vec3,
    mask: Option<TextureId>,
) {
    let across = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
    let area = across.length() * 0.5;
    if !area.is_finite() || area < 1e-8 || triangles.len() >= MOST_TRIANGLES {
        return;
    }
    let middle = (corners[0] + corners[1] + corners[2]) / 3.0;
    let normal = across / (2.0 * area);
    triangles.push(Triangle {
        corners,
        uv,
        normal: if normal.dot(middle - inside) >= 0.0 {
            normal
        } else {
            -normal
        },
        area,
        mask,
        taken: false,
    });
}

fn pane_of(members: &[&Triangle], sum: Vec3) -> Option<Pane> {
    let area: f32 = members.iter().map(|triangle| triangle.area).sum();
    if area < SMALLEST {
        return None;
    }
    let out = sum.try_normalize()?;
    // a window doesn't look at the ground: that is the glass over a desk or a screen
    if out.y < -0.3 {
        return None;
    }
    let upwards = if out.y.abs() > 0.97 { Vec3::Z } else { Vec3::Y };
    let up = (upwards - out * upwards.dot(out)).try_normalize()?;
    let right = up.cross(out);
    let corners = || members.iter().flat_map(|triangle| triangle.corners);
    let flat = |corner: Vec3| Vec2::new(corner.dot(right), corner.dot(up));
    let low = corners().map(flat).fold(Vec2::INFINITY, Vec2::min);
    let high = corners().map(flat).fold(Vec2::NEG_INFINITY, Vec2::max);
    let depths = || corners().map(|corner| corner.dot(out));
    let (near, far) = (
        depths().fold(f32::INFINITY, f32::min),
        depths().fold(f32::NEG_INFINITY, f32::max),
    );
    let half = (high - low) * 0.5;
    if half.min_element() < 0.02 || half.max_element() > 10.0 {
        return None;
    }
    let middle = (low + high) * 0.5;
    Some(Pane {
        centre: right * middle.x + up * middle.y + out * (near + far) * 0.5,
        right,
        up,
        out,
        half,
        bent: (far - near) * 0.5,
        area,
        mask: members.first().and_then(|triangle| triangle.mask),
        triangles: members
            .iter()
            .map(|triangle| PaneTriangle {
                corners: triangle.corners.map(|corner| flat(corner) - low),
                uv: triangle.uv,
            })
            .collect(),
    })
}

/// Where each pane lies in the pictures.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Atlas {
    /// Texels.
    pub size: [u32; 2],
    /// Texels of a metre.
    pub scale: f32,
    /// The lower left corner of each pane, texels.
    pub corners: Vec<[u32; 2]>,
}

/// Texels left free around a pane.
const GAP: u32 = 8;

impl Atlas {
    /// Puts the panes into pictures of at most `most` texels, `scale` texels a metre or fewer.
    pub fn new(panes: &[Pane], most: [u32; 2], scale: f32) -> Self {
        let mut scale = scale;
        for _ in 0..60 {
            if let Some((height, corners)) = shelves(panes, most, scale) {
                return Self {
                    // a map with fewer texels lies over it, a fourth as wide
                    size: [most[0], height.next_multiple_of(64).min(most[1])],
                    scale,
                    corners,
                };
            }
            scale *= 0.93;
        }
        Self {
            size: [most[0], 64],
            scale,
            corners: vec![[0, 0]; panes.len()],
        }
    }
}

/// Rows of panes, the highest first. `None` when they don't fit.
fn shelves(panes: &[Pane], most: [u32; 2], scale: f32) -> Option<(u32, Vec<[u32; 2]>)> {
    let size = |pane: &Pane| {
        let size = (pane.half * 2.0 * scale).ceil().as_uvec2() + 2 * GAP;
        // whole texels of the coarser map
        [size.x.next_multiple_of(4), size.y.next_multiple_of(4)]
    };
    let mut order: Vec<usize> = (0..panes.len()).collect();
    order.sort_by_key(|&index| std::cmp::Reverse(size(&panes[index])[1]));
    let mut corners = vec![[0, 0]; panes.len()];
    let (mut x, mut y, mut row) = (0, 0, 0);
    for index in order {
        let [width, height] = size(&panes[index]);
        if width > most[0] {
            return None;
        }
        if x + width > most[0] {
            (x, y, row) = (0, y + row, 0);
        }
        if y + height > most[1] {
            return None;
        }
        corners[index] = [x + GAP, y + GAP];
        x += width;
        row = row.max(height);
    }
    Some((y + row, corners))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Two triangles from the lower left corner, with their texture over all of it.
    fn quad(corner: Vec3, right: Vec3, up: Vec3) -> [([Vec3; 3], [Vec2; 3]); 2] {
        let (a, b, c, d) = (corner, corner + right, corner + right + up, corner + up);
        [
            ([a, b, c], [Vec2::ZERO, Vec2::X, Vec2::ONE]),
            ([a, c, d], [Vec2::ZERO, Vec2::ONE, Vec2::Y]),
        ]
    }

    /// The front of a cab: two panes which lean back, side by side, and a window on each side.
    fn cab() -> Vec<([Vec3; 3], [Vec2; 3])> {
        let lean = Vec3::new(0.0, 0.8, -0.3);
        let mut all = Vec::new();
        all.extend(quad(Vec3::new(-1.1, 1.8, 2.0), Vec3::X, lean));
        all.extend(quad(Vec3::new(0.1, 1.8, 2.0), Vec3::X, lean));
        all.extend(quad(Vec3::new(1.4, 1.8, 0.0), Vec3::Z * 0.7, Vec3::Y * 0.7));
        all.extend(quad(Vec3::new(-1.4, 1.8, 0.0), Vec3::Z * 0.7, Vec3::Y * 0.7));
        all
    }

    #[test]
    fn panes_are_told_apart_and_face_outwards() {
        let inside = Vec3::new(0.0, 2.0, 0.5);
        let panes = Panes::of_mesh(cab(), inside, None);
        assert_eq!(panes.list().len(), 4);
        for pane in panes.list() {
            assert!(pane.out.dot(pane.centre - inside) > 0.0);
            assert!(pane.up.y > 0.9, "{pane:?}");
            assert!((pane.right.cross(pane.up) - pane.out).length() < 1e-5);
            assert!(pane.bent < 1e-4);
        }
        let front = &panes.list()[0];
        assert!(
            (front.half - Vec2::new(0.5, 0.427)).abs().max_element() < 0.01,
            "{front:?}"
        );
        assert!(front.out.z > 0.9);
    }

    #[test]
    fn the_second_side_of_a_glass_is_no_pane() {
        let inside = Vec3::new(0.0, 2.0, 0.5);
        let mut double = cab();
        double.extend(cab().into_iter().map(|(corners, uv)| {
            // turned round and a little farther in
            let corners = corners.map(|corner| corner + (inside - corner) * 0.02);
            ([corners[0], corners[2], corners[1]], uv)
        }));
        assert_eq!(Panes::of_mesh(double, inside, None).list().len(), 4);
    }

    #[test]
    fn a_bent_windscreen_is_one_pane() {
        let ring = |angle: f32| Vec3::new(2.0 * angle.sin(), 0.0, 2.0 * angle.cos());
        let mut all = Vec::new();
        for step in -5..5 {
            let (a, b) = (step as f32 * 0.1, (step + 1) as f32 * 0.1);
            all.extend(quad(ring(a) + Vec3::Y, ring(b) - ring(a), Vec3::Y));
        }
        let panes = Panes::of_mesh(all, Vec3::Y * 1.5, None);
        assert_eq!(panes.list().len(), 1);
        let pane = &panes.list()[0];
        assert!(
            (pane.bent - (2.0 - 2.0 * 0.5_f32.cos()) * 0.5).abs() < 0.01,
            "{}",
            pane.bent
        );
        assert_eq!(pane.triangles.len(), 20);
    }

    #[test]
    fn panes_do_not_overlap_in_the_pictures() {
        let panes = Panes::of_mesh(cab(), Vec3::new(0.0, 2.0, 0.5), None);
        for (most, scale) in [
            ([2048, 2048], 1000.0),
            ([1024, 1024], 1000.0),
            ([256, 256], 1000.0),
        ] {
            let atlas = Atlas::new(panes.list(), most, scale);
            assert!(atlas.size[1] <= most[1] && atlas.scale <= scale);
            let boxes: Vec<_> = atlas
                .corners
                .iter()
                .zip(panes.list())
                .map(|(&[x, y], pane)| {
                    let size = pane.half * 2.0 * atlas.scale;
                    (x as f32, y as f32, x as f32 + size.x, y as f32 + size.y)
                })
                .collect();
            for (index, a) in boxes.iter().enumerate() {
                assert!(a.2 <= atlas.size[0] as f32 && a.3 <= atlas.size[1] as f32);
                for b in &boxes[..index] {
                    assert!(
                        a.2 <= b.0 || b.2 <= a.0 || a.3 <= b.1 || b.3 <= a.1,
                        "{a:?} {b:?}"
                    );
                }
            }
        }
        assert!(Atlas::new(panes.list(), [2048, 2048], 1000.0).scale > 999.0);
    }

    #[test]
    fn glass_is_known_by_its_name() {
        let mut submodel = Submodel::new("szyba_przod", rsz_model::Kind::Group);
        assert!(is_glass(&submodel));
        submodel.name = "wall".into();
        assert!(!is_glass(&submodel));
        submodel.surface = Surface::Material("cab\\glass front".into());
        assert!(is_glass(&submodel));
        submodel.name = "manometr_szybka".into();
        assert!(!is_glass(&submodel));
    }

    #[test]
    fn the_glass_of_a_body_gets_a_material_of_its_own() {
        let skin = Skin::numbered(1).expect("the first");
        let mut model = Model::default();
        for name in ["pudlo", "okna_typ1", "Szyba"] {
            let mut part = Submodel::new(name, rsz_model::Kind::Group);
            part.surface = Surface::Skin(skin);
            model.add(None, part);
        }
        assert_eq!(split_glass(&mut model), [(skin, "glass of skin 1".to_owned())]);
        let surfaces: Vec<String> = model.iter().map(|(_, part)| part.surface.to_string()).collect();
        assert_eq!(surfaces, ["-1", "glass of skin 1", "glass of skin 1"]);
        assert!(split_glass(&mut model).is_empty(), "there is nothing left to do");
    }

    proptest! {
        #[test]
        fn any_triangles_make_sound_panes(corners in prop::collection::vec(prop::array::uniform3(-1e3_f32..1e3), 0..60), broken in 0_usize..60) {
            let mut corners: Vec<Vec3> = corners.into_iter().map(Vec3::from_array).collect();
            if let Some(corner) = corners.get_mut(broken) {
                *corner = Vec3::splat(f32::NAN);
            }
            let triangles = corners.as_chunks::<3>().0.iter().map(|&corners| (corners, [Vec2::ZERO; 3]));
            let panes = Panes::of_mesh(triangles, Vec3::ZERO, None);
            for pane in panes.list() {
                prop_assert!(pane.centre.is_finite() && pane.half.is_finite() && pane.out.is_normalized());
            }
            let atlas = Atlas::new(panes.list(), [512, 512], 500.0);
            prop_assert!(atlas.scale > 0.0);
        }
    }
}

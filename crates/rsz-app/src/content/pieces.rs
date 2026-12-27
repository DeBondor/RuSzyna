// SPDX-License-Identifier: MPL-2.0
//! Meshes taken apart: what hangs together in one, and some of its triangles as a mesh of their own.

use std::collections::HashMap;

use rsz_core::glam::Vec3;
use rsz_model::Geometry;

fn root(parents: &mut [u32], mut of: u32) -> u32 {
    while parents[of as usize] != of {
        parents[of as usize] = parents[parents[of as usize] as usize];
        of = parents[of as usize];
    }
    of
}

/// The triangles of a mesh by what hangs together, their numbers in order. `places` are its corners; those nearer to each other than `joined`
/// are one.
pub fn connected(places: &[Vec3], indices: &[u32], joined: f32) -> Vec<Vec<u32>> {
    let mut known: HashMap<[i32; 3], u32> = HashMap::new();
    let mut parents: Vec<u32> = Vec::new();
    let corners: Vec<u32> = places
        .iter()
        .map(|place| {
            let key = (*place / joined).round().as_ivec3().to_array();
            *known.entry(key).or_insert_with(|| {
                parents.push(parents.len() as u32);
                parents.len() as u32 - 1
            })
        })
        .collect();
    let (triangles, _) = indices.as_chunks::<3>();
    let of_places = |triangle: &[u32; 3]| {
        let [a, b, c] = triangle.map(|corner| corners.get(corner as usize).copied());
        Some([a?, b?, c?])
    };
    for [a, b, c] in triangles.iter().filter_map(of_places) {
        let a = root(&mut parents, a);
        for other in [b, c] {
            let other = root(&mut parents, other);
            parents[other as usize] = a;
        }
    }
    let mut groups: HashMap<u32, Vec<u32>> = HashMap::new();
    for (triangle, number) in triangles.iter().zip(0..) {
        if let Some([corner, ..]) = of_places(triangle) {
            groups.entry(root(&mut parents, corner)).or_default().push(number);
        }
    }
    let mut groups: Vec<_> = groups.into_values().collect();
    groups.sort_by_key(|triangles| triangles[0]);
    groups
}

/// Some triangles of a mesh, with the corners they need. Nothing if there are none.
pub fn some_of(geometry: &Geometry, triangles: &[u32]) -> Option<Geometry> {
    let (all, _) = geometry.indices().as_chunks::<3>();
    let mut numbers: HashMap<u32, u32> = HashMap::new();
    let (mut vertices, mut indices, mut user_data) = (Vec::new(), Vec::new(), Vec::new());
    for corner in triangles
        .iter()
        .filter_map(|triangle| all.get(*triangle as usize))
        .flatten()
    {
        let number = *numbers.entry(*corner).or_insert_with(|| {
            vertices.push(geometry.vertices()[*corner as usize]);
            user_data.extend(geometry.user_data().get(*corner as usize));
            vertices.len() as u32 - 1
        });
        indices.push(number);
    }
    if indices.is_empty() {
        return None;
    }
    let own = Geometry::new(vertices, Some(indices))?;
    if user_data.is_empty() {
        Some(own)
    } else {
        own.with_user_data(user_data)
    }
}

#[cfg(test)]
mod tests {
    use rsz_model::Vertex;

    use super::*;

    #[test]
    fn what_touches_is_one_piece() {
        let square = |x: f32| {
            [
                [0.0, 0.0],
                [1.0, 0.0],
                [1.0, 1.0],
                [0.0, 0.0],
                [1.0, 1.0],
                [0.0, 1.0],
            ]
            .map(|[aside, up]| Vec3::new(x + aside, up, 0.0))
        };
        // the third begins where the first ends
        let places: Vec<Vec3> = [0.0, 5.0, 1.0].into_iter().flat_map(square).collect();
        let indices: Vec<u32> = (0..18).collect();
        assert_eq!(
            connected(&places, &indices, 0.001),
            [vec![0, 1, 4, 5], vec![2, 3]]
        );
        // numbers of corners which aren't there are no triangles
        assert_eq!(connected(&places[..6], &indices, 0.001), [vec![0, 1]]);

        let vertex = |position: &Vec3| Vertex {
            position: *position,
            ..Vertex::default()
        };
        let mesh = Geometry::new(places.iter().map(vertex).collect(), None).expect("whole triangles");
        let own = some_of(&mesh, &[2, 3]).expect("two of them");
        assert_eq!(own.indices().len(), 6);
        assert!(own.vertices().iter().all(|vertex| vertex.position.x >= 5.0));
        assert!(some_of(&mesh, &[]).is_none());
    }
}

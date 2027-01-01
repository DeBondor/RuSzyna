// SPDX-License-Identifier: MPL-2.0
//! What the player looks at or points at: the nearest thing on a ray from the camera.

use rsz_core::glam::{DVec3, Vec3};
use rsz_core::{InstanceId, Pose};
use rsz_model::SubmodelId;
use rsz_scenery::Name;

use crate::stage::Stage;
use crate::world::Thing;
use crate::world::scene::{Scene, VehicleScene};

/// Things farther away than this aren't told of, metres.
const REACH: f64 = 120.0;
/// Controls of a cab are named within this distance, metres.
const ARM: f64 = 3.0;
/// A track is meant when the ray meets the ground this near to it, metres.
const TRACK: f64 = 1.6;
/// Models larger than this are ground and buildings one looks past, metres.
const LARGEST: f32 = 60.0;

/// Something found.
#[derive(Clone, Debug, PartialEq)]
pub struct Picked {
    /// What.
    pub thing: Thing,
    /// How far away, metres.
    pub distance: f64,
    /// Where the ray meets it.
    pub point: DVec3,
}

/// Where a ray enters a box around the origin of its own frame, as a distance along it. 0 from inside of it.
pub fn into_box(origin: DVec3, way: DVec3, low: DVec3, high: DVec3) -> Option<f64> {
    let (mut from, mut to) = (0.0_f64, f64::INFINITY);
    for axis in 0..3 {
        if way[axis].abs() < 1e-12 {
            if origin[axis] < low[axis] || origin[axis] > high[axis] {
                return None;
            }
            continue;
        }
        let a = (low[axis] - origin[axis]) / way[axis];
        let b = (high[axis] - origin[axis]) / way[axis];
        from = from.max(a.min(b));
        to = to.min(a.max(b));
    }
    (from <= to).then_some(from)
}

fn in_frame(pose: &Pose, eye: DVec3, way: DVec3, low: DVec3, high: DVec3) -> Option<f64> {
    into_box(pose.to_local(eye), pose.rotation.inverse() * way, low, high)
}

impl Stage {
    /// What a ray from `eye` meets first. `inside` is the vehicle the camera is in, which is looked past.
    pub fn pick(
        &self,
        scene: &Scene,
        eye: DVec3,
        way: DVec3,
        inside: Option<rsz_core::VehicleId>,
    ) -> Option<Picked> {
        let way = way.try_normalize()?;
        let vehicle = inside.and_then(|id| scene.vehicle(id));
        let cab = vehicle.and_then(|vehicle| Some((vehicle, self.control_at(vehicle, eye, way)?)));
        // through the windows one sees what is outside, through the desk one doesn't
        let reach = cab.as_ref().map_or(REACH, |(_, (distance, _))| *distance);
        let mut best: Option<(f64, Thing)> = None;
        let mut offer = |distance: f64, thing: Thing| {
            if distance <= reach && best.as_ref().is_none_or(|(nearest, _)| distance < *nearest) {
                best = Some((distance, thing));
            }
        };
        for vehicle in scene.vehicles.iter().filter(|vehicle| Some(vehicle.id) != inside) {
            let (width, height) = vehicle.kind.cross();
            let half = DVec3::new(width * 0.5, 0.0, vehicle.kind.length() * 0.5);
            let top = DVec3::new(0.0, height, 0.0);
            if let Some(distance) = in_frame(&vehicle.motion.pose, eye, way, -half, half + top) {
                offer(distance, Thing::Vehicle(vehicle.id));
            }
        }
        if let Some((vehicle, (distance, Some(control)))) = cab.filter(|(_, (distance, _))| *distance < ARM) {
            offer(distance, Thing::Control(vehicle.id, control));
        }
        for person in &scene.people {
            let Some(frame) = scene.pose(person.state.frame) else {
                continue;
            };
            let feet = Pose {
                position: frame.to_parent(person.state.position),
                rotation: frame.rotation,
            };
            let half = DVec3::new(0.3, 0.0, 0.3);
            let top = DVec3::new(0.0, person.state.height, 0.0);
            if let Some(distance) = in_frame(&feet, eye, way, -half, half + top) {
                offer(distance, Thing::Person(person.id));
            }
        }
        for number in self.objects.near(eye, REACH + 30.0) {
            let Some(place) = self.content.places.models.get(number) else {
                continue;
            };
            let known = place.path.as_deref().and_then(|path| self.objects.model(path));
            let Some(bounds) = known.and_then(|id| self.infos.get(&id)?.bounds) else {
                continue;
            };
            if bounds.size().max_element() > LARGEST || bounds.size() == Vec3::ZERO {
                continue;
            }
            // a scaled model has a scaled ray
            let back = place.transform.inverse();
            let (origin, own) = (back.transform_point3(eye), back.transform_vector3(way));
            let (low, high) = (bounds.min.as_dvec3() - 0.05, bounds.max.as_dvec3() + 0.05);
            // one stands inside of the box of a tree or a gate more often than one means it
            if let Some(distance) = into_box(origin, own, low, high).filter(|distance| *distance > 0.0) {
                offer(distance, Thing::Model(InstanceId::from(number)));
            }
        }
        if let Some((distance, disconnector)) = self.levers.hit(eye, way) {
            offer(distance, Thing::Disconnector(disconnector));
        }
        if let Some((distance, track)) = self.track_under(eye, way) {
            offer(distance, Thing::Track(track));
        }
        best.map(|(distance, thing)| Picked {
            thing,
            distance,
            point: eye + way * distance,
        })
    }

    /// Visits the cab control meshes, current poses and submodel visibility predicate for `vehicle`.
    pub(crate) fn for_each_cab_controls(
        &self,
        vehicle: &VehicleScene,
        mut visit: impl FnMut(
            &crate::stage::controls::Controls,
            Option<&[rsz_core::glam::Mat4]>,
            &dyn Fn(u32) -> bool,
        ),
    ) {
        for (model, pose, states) in self.trains.cabs(vehicle) {
            let (Some(controls), Some(info)) = (self.cabs.get(&model), self.infos.get(&model)) else {
                continue;
            };
            let of_itself: Vec<(bool, Option<usize>)> = info
                .tree
                .iter()
                .map(|(id, submodel)| {
                    let state = states.iter().find(|state| state.submodel as usize == id.index());
                    let is_shown = state.and_then(|state| state.visible).unwrap_or(submodel.visible);
                    (is_shown, submodel.parent().map(SubmodelId::index))
                })
                .collect();
            // what hangs on a hidden one isn't seen either
            let is_shown = |submodel: u32| {
                let mut above = Some(submodel as usize);
                while let Some(&(is_shown, parent)) = above.and_then(|at| of_itself.get(at)) {
                    if !is_shown {
                        return false;
                    }
                    above = parent;
                }
                true
            };
            visit(controls, pose, &is_shown);
        }
    }

    /// The control in a cab of a vehicle which a ray from within meets first, or no name for a wall or the desk.
    fn control_at(&self, vehicle: &VehicleScene, eye: DVec3, way: DVec3) -> Option<(f64, Option<Name>)> {
        let pose = &vehicle.motion.pose;
        let origin = pose.to_local(eye).as_vec3();
        let own = (pose.rotation.inverse() * way).as_vec3();
        let mut best: Option<(f32, Option<Name>)> = None;
        for (model, pose, states) in self.trains.cabs(vehicle) {
            let (Some(controls), Some(info)) = (self.cabs.get(&model), self.infos.get(&model)) else {
                continue;
            };
            let is_shown = |id: SubmodelId| {
                let state = states.iter().find(|state| state.submodel as usize == id.index());
                let usual = info.tree.get(id).is_none_or(|submodel| submodel.visible);
                state.and_then(|state| state.visible).unwrap_or(usual)
            };
            if let Some(hit) = controls.hit(pose, is_shown, origin, own)
                && best.as_ref().is_none_or(|(nearest, _)| hit.0 < *nearest)
            {
                best = Some(hit);
            }
        }
        best.map(|(distance, name)| (f64::from(distance), name))
    }

    /// The corners of the box around a control of a cab as it stands now, in the world. `control` is its name from [`Stage::pick`].
    pub fn control_box(&self, vehicle: &VehicleScene, control: &str) -> Option<[DVec3; 8]> {
        let found = self.trains.cabs(vehicle).find_map(|(model, pose, states)| {
            let (controls, info) = (self.cabs.get(&model)?, self.infos.get(&model)?);
            let is_shown = |id: SubmodelId| {
                let state = states.iter().find(|state| state.submodel as usize == id.index());
                let usual = info.tree.get(id).is_none_or(|submodel| submodel.visible);
                state.and_then(|state| state.visible).unwrap_or(usual)
            };
            controls.around(pose, is_shown, control)
        });
        let ends = found?;
        Some(std::array::from_fn(|corner| {
            let end = |axis: usize| ends[corner >> axis & 1][axis];
            let point = Vec3::new(end(0), end(1), end(2));
            vehicle.motion.pose.to_parent(point.as_dvec3())
        }))
    }

    /// The track a ray meets the ground at.
    fn track_under(&self, eye: DVec3, way: DVec3) -> Option<(f64, rsz_core::TrackId)> {
        if way.y > -0.01 {
            return None;
        }
        // along the ray until it is under the floor, then half way back a few times
        let below = |distance: f64| {
            let point = eye + way * distance;
            self.floor_height(point + DVec3::Y * 0.5)
                .is_some_and(|height| height > point.y)
        };
        let mut far = 0.5;
        while !below(far) {
            far += 0.5;
            if far > REACH {
                return None;
            }
        }
        let mut near = far - 0.5;
        for _ in 0..6 {
            let middle = (near + far) * 0.5;
            if below(middle) {
                far = middle;
            } else {
                near = middle;
            }
        }
        let point = eye + way * far;
        let spot = self.content.network.nearest(point, TRACK, |track| {
            track.look.is_some() && track.way == rsz_scenery::Way::Rail
        })?;
        Some((far, spot.track))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ray_meets_a_box_or_goes_by() {
        let (low, high) = (DVec3::splat(-1.0), DVec3::splat(1.0));
        let from = |x: f64, y: f64| into_box(DVec3::new(x, y, -5.0), DVec3::Z, low, high);
        assert_eq!(from(0.0, 0.5), Some(4.0));
        assert_eq!(from(0.0, 1.5), None);
        assert_eq!(into_box(DVec3::ZERO, DVec3::X, low, high), Some(0.0));
        assert_eq!(into_box(DVec3::new(0.0, 0.0, 5.0), DVec3::Z, low, high), None);
    }

    #[test]
    fn a_turned_vehicle_is_met_where_it_is() {
        let pose = Pose {
            position: DVec3::new(100.0, 0.0, 0.0),
            rotation: rsz_core::glam::DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2),
        };
        let half = DVec3::new(1.5, 0.0, 10.0);
        let hit = in_frame(
            &pose,
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::X,
            -half,
            half + DVec3::Y * 4.0,
        );
        assert!((hit.expect("its end") - 90.0).abs() < 1e-9);
    }
}

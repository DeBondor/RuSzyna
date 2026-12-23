// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/pantographarms.cpp, vehicle/pantographclip.h, vehicle/pantographclip.cpp, vehicle/dynamic/animations.cpp (pantographs), vehicle/dynamic/mmd.cpp (pantographs), vehicle/dynamic/update.cpp (updatePantographMotion, updatePantograph)
//! A pantograph: its measures, taken from the model where it has them, and its arms, raised by the air towards the wire.
//!
//! The lower arm turns; the upper one and the height of the strip follow. Some models show the pantograph by an animation clip
//! instead: the arms still move the strip, the clip only shows it.

use std::f64::consts::PI;

use rsz_core::glam::{DVec3, Mat4, Vec3};
use rsz_core::math;
use rsz_model::{Model, Motion, SubmodelId};
use rsz_vehicle_def::fiz::PantographKind;
use rsz_vehicle_def::mmd::PantographFactors;
use serde::{Deserialize, Serialize};

use crate::num::lerp;

/// The angle of the lower arm folded, where the model doesn't tell \[rad\].
const REST_ANGLE: f64 = 2.854_728_551_568_926_8 * PI / 180.0;
/// The strip within this of the wire touches it \[m\].
pub const TOUCHING: f64 = 0.01;
/// The strip within this of its rest is folded \[m\].
const FOLDED: f64 = 0.001;
/// The width of a horn of the strip \[m\].
pub const HORN: f64 = 0.381;
/// How high a strip goes with no wire over it where the power doesn't come from the wires \[m\].
pub const HEIGHT_WITHOUT_WIRE: f64 = 1.4;
/// How high a strip has to be to take current without a wire where the power doesn't come from the wires \[m\].
pub const HEIGHT_FOR_POWER: f64 = 1.2;

/// What of the pantograph never changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Measures {
    /// The axis of the lower arm in the vehicle: to the left, up and to the front \[m\].
    pub place: DVec3,
    /// The length of the lower arm \[m\].
    lower: f64,
    /// The length of the upper arm \[m\].
    upper: f64,
    /// How far along the vehicle the strip is from the axis of the lower arm \[m\].
    shift: f64,
    /// The height of the strip over its own axis \[m\].
    strip: f64,
    /// Half the width of the working part of the strip \[m\].
    pub half_width: f64,
    /// The angles of the lower and of the upper arm folded \[rad\].
    rest: [f64; 2],
    /// How much more or less than the others the second lower arm, the second upper arm and the strip turn in the model.
    ratios: [f32; 3],
    /// The clip of the model which shows it in place of its arms.
    pub clip: Option<Clip>,
}

/// The clip of a model which shows a pantograph, linear from folded to raised.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    /// In the model.
    pub name: String,
    /// The heights of the strip over the base at the start and at the end of the clip \[m\] (`MinH`, `MaxH`).
    pub heights: [f64; 2],
}

/// The submodels of a pantograph: the lower arms, the upper arms and the strip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Elements {
    pub lower: [Option<SubmodelId>; 2],
    pub upper: [Option<SubmodelId>; 2],
    pub shoe: Option<SubmodelId>,
}

impl Measures {
    /// Of a kind of pantographs, before the model is measured.
    pub fn of(kind: PantographKind) -> Self {
        let (lower, upper, shift, strip, half_width, ratios) = match kind {
            PantographKind::Akp4e => (1.22, 1.755, 0.535, 0.07, 0.635, [1.0; 3]),
            PantographKind::Wbl85 => (1.98374, 2.14199, 0.142, 0.09353, 0.4969, [1.2, 1.0, 1.0]),
            PantographKind::Ec160 => (1.98374, 2.14199, 0.142, 0.09353, 0.4969, [0.85, 1.0, 1.0]),
            PantographKind::Dsa => (1.98374, 2.14199, 0.142, 0.09353, 0.4969, [1.025, 1.0, 1.0]),
        };
        let mut measures = Self {
            place: DVec3::ZERO,
            lower,
            upper,
            shift,
            strip,
            half_width,
            rest: [REST_ANGLE, 0.0],
            ratios,
            clip: None,
        };
        measures.rest[1] = measures.upper_angle(REST_ANGLE);
        measures
    }

    /// Takes what a model tells: the axis and the lengths of the arms from the first lower arm down. The original measures
    /// the children of the arm in the frame of their parents, though some models of pantographs make little sense that way.
    pub fn measure(&mut self, model: &Model, elements: &Elements) {
        let transforms = model.rest_transforms();
        let of = |id: SubmodelId| transforms.get(id.index()).copied().unwrap_or(Mat4::IDENTITY);
        // a missing arm leaves the height of the strip to the figures of the definition
        let Some(arm) = elements.lower[0] else {
            self.strip = 0.0;
            self.measure_second(model, elements, &of);
            return;
        };
        let axis = of(arm).w_axis;
        (self.place.x, self.place.y) = (f64::from(axis.x), f64::from(axis.y));
        if let Some(upper) = first_child(model, arm) {
            let (up, along) = reach(&model[upper].transform);
            self.shift = -up;
            self.lower = math::hypot(up, along);
            self.rest[0] = math::atan2(along, up);
            if let Some(shoe) = first_child(model, upper) {
                let (up, along) = reach(&model[shoe].transform);
                self.shift += up;
                self.upper = math::hypot(up, along);
                self.rest[1] = math::atan2(along, up);
                let whole = of(shoe);
                // scaled too far off, it can't be measured
                if (whole.determinant() - 1.0).abs() < 0.001 {
                    let highest = model[shoe]
                        .geometry()
                        .map_or(0.0, |geometry| geometry.highest(&whole));
                    self.strip = f64::from(highest) - f64::from(whole.w_axis.y);
                    self.place.z = f64::from(whole.w_axis.z);
                } else {
                    self.strip = 0.0;
                }
            }
        }
        self.measure_second(model, elements, &of);
    }

    /// The place of the axis from the second lower arm, where the first one didn't tell.
    fn measure_second(&mut self, model: &Model, elements: &Elements, of: &dyn Fn(SubmodelId) -> Mat4) {
        let Some(arm) = elements.lower[1].filter(|_| self.place.y == 0.0) else {
            return;
        };
        let mut own = model[arm].transform;
        // the height of the strip, so far
        own.w_axis.y += 0.054;
        let whole = model[arm].parent().map_or(Mat4::IDENTITY, of) * own;
        (self.place.x, self.place.y) = (f64::from(whole.w_axis.x), f64::from(whole.w_axis.y));
    }

    /// Takes the figures of the definition (`pantfactors:`) for what the model didn't tell, for the pantograph of a number
    /// from 0. The contact width is that of the current collector, the height that of the vehicle \[m\].
    pub fn complete(
        &mut self,
        factors: &PantographFactors,
        index: usize,
        contact_width: f64,
        vehicle_height: f64,
    ) {
        if self.strip == 0.0 {
            self.place.z = factors.places[index & 1];
            self.strip = factors.shoe_heights[index & 1];
        }
        if self.place.y == 0.0 {
            // the place isn't known: on top of a box of the size of the vehicle
            self.place.y = vehicle_height - self.strip - self.rest_height();
        }
        self.half_width = 0.5 * contact_width;
    }

    /// The upper arm which holds the strip over the place for it.
    fn upper_angle(&self, lower: f64) -> f64 {
        math::acos((self.lower * math::cos(lower) + self.shift) / self.upper)
    }

    fn height(&self, lower: f64, upper: f64) -> f64 {
        self.lower * math::sin(lower) + self.upper * math::sin(upper) + self.strip
    }

    /// The height of the strip over the base with the arms folded \[m\].
    pub fn rest_height(&self) -> f64 {
        self.height(self.rest[0], self.rest[1])
    }

    /// How high the strip goes with no wire over it \[m\], if it does.
    pub fn height_without_wire(&self, live_wires: bool) -> Option<f64> {
        let clip = self.clip.as_ref().map(|clip| clip.heights[1]);
        clip.or((!live_wires).then_some(HEIGHT_WITHOUT_WIRE))
    }

    /// The arms folded.
    pub fn folded(&self) -> Arms {
        let height = self.rest_height();
        Arms {
            lower: self.rest[0],
            upper: self.rest[1],
            height,
            wire: height,
            touched: false,
        }
    }
}

fn first_child(model: &Model, parent: SubmodelId) -> Option<SubmodelId> {
    model.get(parent)?.children().first().copied()
}

/// How far the axis of a submodel is from that of its parent: up and along the vehicle, without the direction \[m\].
fn reach(transform: &Mat4) -> (f64, f64) {
    let axis = transform.w_axis;
    (f64::from(axis.y.abs()), f64::from(axis.z.abs()))
}

/// How the arms stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Arms {
    /// The angle of the lower arm \[rad\].
    lower: f64,
    /// The angle of the upper arm \[rad\].
    upper: f64,
    /// Of the strip over the base \[m\]; below 0 for a broken pantograph.
    pub height: f64,
    /// Of the wire over the base, where the strip goes to \[m\].
    pub wire: f64,
    /// The strip touched the wire since the pantograph was folded, for its clip.
    touched: bool,
}

/// What moves the arms in a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drive {
    /// The pantograph is to be up.
    pub active: bool,
    /// The pressure which raises the arms \[bar\]; none when it is too low, or there is no voltage for the valves.
    pub pressure: Option<f64>,
}

impl Arms {
    /// How far the strip is below the wire \[m\].
    pub fn gap(&self) -> f64 {
        self.wire - self.height
    }

    /// The strip is at the wire, or over it.
    pub fn at_wire(&self) -> bool {
        self.gap() < TOUCHING
    }

    /// Broken by a wire which came in under the strip.
    pub fn is_broken(&self) -> bool {
        self.height < 0.0
    }

    /// Breaks the pantograph.
    pub fn break_down(&mut self) {
        self.height = -1.0;
    }

    /// Turns the lower arm, and the upper one and the strip with it, unless the arms would go past the most they open.
    fn set_lower(&mut self, measures: &Measures, angle: f64) {
        if angle + self.upper < PI {
            self.lower = angle;
            self.upper = measures.upper_angle(angle);
            self.height = measures.height(angle, self.upper);
        }
    }

    /// A step \[s\]. Without air, or a pantograph which is to be down, it goes down; a broken one falls.
    pub fn step(&mut self, measures: &Measures, drive: Drive, dt: f64) {
        self.move_arms(measures, drive, dt);
        self.note_touch(measures);
    }

    fn move_arms(&mut self, measures: &Measures, drive: Drive, dt: f64) {
        let rest = measures.rest[0];
        if self.is_broken() {
            // a little faster than one which goes down
            if self.lower > rest {
                self.lower -= 0.2 * dt;
            }
            self.lower = self.lower.max(rest);
            // the upper one has to move faster
            self.upper = (self.upper + 0.5 * dt).min(PI);
            return;
        }
        let speed = drive
            .pressure
            .map_or(0.0, |pressure| (0.015 * pressure * dt).max(0.0));
        let gap = self.gap();
        let mut angle = self.lower;
        if speed > 0.0 && drive.active {
            if gap > 0.001 {
                // 0.55 is about the derivative of the angle by the height: no jump past the wire
                angle += if speed > 0.55 * gap { 0.55 * gap } else { speed };
            } else if gap < -0.001 {
                angle += 0.4 * gap;
            }
        } else {
            if angle > rest {
                angle -= 0.15 * dt;
            }
            if angle < rest {
                angle = rest;
            }
        }
        if angle != self.lower {
            self.set_lower(measures, angle);
        }
    }

    /// Moves the arms till the strip touches the wire, or as far as they open: after the vehicle was moved without its
    /// pantographs, which kept touching the wire all the time.
    pub fn reach_wire(&mut self, measures: &Measures) {
        self.close_gap(measures);
        self.note_touch(measures);
    }

    fn close_gap(&mut self, measures: &Measures) {
        for _ in 0..50 {
            let gap = self.gap();
            if gap.is_nan() || gap.abs() <= 0.001 {
                return;
            }
            let angle = self.lower + if gap > 0.0 { 0.55 } else { 0.4 } * gap;
            if angle + self.upper >= PI {
                return;
            }
            self.set_lower(measures, angle);
        }
    }

    /// The turns of the first and the second lower arm, the first and the second upper arm and the strip.
    pub fn motions(&self, measures: &Measures) -> [Motion; 5] {
        let degrees = |now: f64, rest: f64| {
            let degrees = (now - rest).to_degrees() as f32;
            // a model without its upper arm gives none
            if degrees.is_finite() { degrees } else { 0.0 }
        };
        let lower = degrees(self.lower, measures.rest[0]);
        let shoe = degrees(self.upper, measures.rest[1]);
        let upper = lower + shoe;
        let turn = |axis: f32, degrees: f32| Motion::Rotate {
            axis: Vec3::X * axis,
            degrees,
        };
        let [second_lower, second_upper, strip] = measures.ratios;
        [
            turn(-1.0, lower),
            turn(1.0, lower * second_lower),
            turn(1.0, upper),
            turn(-1.0, upper * second_upper),
            turn(-1.0, shoe * strip),
        ]
    }

    /// The share of its clip a model shows the pantograph at, from 0 to 1. On its way up to the wire it eases in and out, as
    /// the clip itself is linear; once it touched the wire it follows its height over the whole clip, till it is folded.
    pub fn clip_share(&self, measures: &Measures) -> Option<f32> {
        let clip = measures.clip.as_ref()?;
        let mut touched = self.touched;
        Some(share_of(
            clip.heights,
            &mut touched,
            self.height,
            self.wire,
            measures.rest_height(),
        ))
    }

    fn note_touch(&mut self, measures: &Measures) {
        note_touch(&mut self.touched, self.height, self.wire, measures.rest_height());
    }
}

/// Whether the strip has touched the wire since it was last folded. Arms of a model without all of its submodels give no height.
fn note_touch(touched: &mut bool, height: f64, wire: f64, rest: f64) {
    if !(height.is_finite() && wire.is_finite() && rest.is_finite()) || height <= rest + FOLDED {
        *touched = false;
    } else if wire - height < TOUCHING {
        *touched = true;
    }
}

fn share_of(heights: [f64; 2], touched: &mut bool, height: f64, wire: f64, rest: f64) -> f32 {
    note_touch(touched, height, wire, rest);
    if !(height.is_finite() && wire.is_finite() && rest.is_finite()) {
        return 0.0;
    }
    let [low, high] = heights;
    let share = |height: f64| ((height - low) / (high - low)).clamp(0.0, 1.0);
    let span = wire - rest;
    if *touched || span <= TOUCHING {
        return share(height) as f32;
    }
    // the strip meets the wire where the clip has it
    let progress = ((height - rest) / span).clamp(0.0, 1.0);
    lerp(
        share(rest),
        share(wire),
        progress * progress * (3.0 - 2.0 * progress),
    ) as f32
}

#[cfg(test)]
mod tests {
    use rsz_model::{Kind, Submodel};

    use super::*;
    use crate::num::{near, near_eps};

    const UP: Drive = Drive {
        active: true,
        pressure: Some(4.0),
    };

    #[test]
    fn a_pantograph_goes_up_to_the_wire_follows_it_and_comes_down() {
        let measures = Measures::of(PantographKind::Akp4e);
        let mut arms = measures.folded();
        assert!(near(arms.height, measures.rest_height()) && arms.at_wire());
        arms.wire = 1.8;
        let mut time = 0.0;
        while !arms.at_wire() {
            let before = arms.height;
            arms.step(&measures, UP, 0.01);
            assert!(arms.height > before && arms.height < 1.801);
            time += 0.01;
        }
        // about a tenth of a radian for each second and a half
        assert!((5.0..15.0).contains(&time), "{time}");
        for _ in 0..100 {
            arms.step(&measures, UP, 0.01);
        }
        assert!(arms.gap().abs() <= 0.0011);
        // the wire comes down
        arms.wire = 1.7;
        for _ in 0..100 {
            arms.step(&measures, UP, 0.01);
        }
        assert!(arms.gap().abs() <= 0.0011);
        // without air it goes down, whatever it is told
        for _ in 0..1000 {
            arms.step(&measures, Drive { pressure: None, ..UP }, 0.01);
        }
        assert!(near(arms.height, measures.rest_height()));
    }

    #[test]
    fn a_pantograph_moved_by_the_trick_is_where_the_air_brings_it() {
        let measures = Measures::of(PantographKind::Dsa);
        let mut arms = measures.folded();
        arms.wire = 2.0;
        arms.reach_wire(&measures);
        assert!(arms.gap().abs() <= 0.001);
        // touching a wire 1.31 m over it, and one higher or lower where the train goes by its forces again: within what counts
        // as touching
        for wire in [1.31, 1.375, 1.2] {
            arms.wire = wire;
            arms.reach_wire(&measures);
            assert!((arms.height - wire).abs() <= 0.001 && arms.at_wire());
        }
        // a wire it can't reach: the arms open no farther than they can
        arms.wire = 10.0;
        arms.reach_wire(&measures);
        assert!(arms.height < 10.0 && arms.height.is_finite() && arms.lower + arms.upper < PI);
    }

    #[test]
    fn a_broken_pantograph_folds_down_with_its_upper_arm_open() {
        let measures = Measures::of(PantographKind::Akp4e);
        let mut arms = measures.folded();
        arms.wire = 1.8;
        arms.reach_wire(&measures);
        arms.break_down();
        for _ in 0..1000 {
            arms.step(&measures, UP, 0.01);
        }
        assert!(arms.is_broken() && arms.lower == measures.rest[0] && arms.upper == PI);
        assert!(matches!(
            arms.motions(&measures)[0],
            Motion::Rotate { degrees: 0.0, .. }
        ));
    }

    /// A vehicle 4 m high with a pantograph 5 m to its front: a lower arm of 1.3 m folded back, an upper one of 1.7 m.
    fn model() -> (Model, Elements) {
        let mut model = Model::default();
        let mut add = |parent, name: &str, at: Vec3| {
            let mut submodel = Submodel::new(name, Kind::Group);
            submodel.transform = Mat4::from_translation(at);
            model.add(parent, submodel)
        };
        let body = add(None, "body", Vec3::Y);
        let lower = add(Some(body), "rd1", Vec3::new(0.1, 3.0, 4.4));
        let upper = add(Some(lower), "rg1", Vec3::new(0.0, 0.5, -1.2));
        let shoe = add(Some(upper), "sl1", Vec3::new(0.0, 0.8, 1.5));
        let second = add(Some(body), "rd2", Vec3::new(0.2, 2.9, 4.4));
        (
            model,
            Elements {
                lower: [Some(lower), Some(second)],
                upper: [Some(upper), None],
                shoe: Some(shoe),
            },
        )
    }

    #[test]
    fn the_measures_come_from_the_model_and_the_rest_from_the_definition() {
        let (model, elements) = model();
        let mut measures = Measures::of(PantographKind::Akp4e);
        measures.measure(&model, &elements);
        assert!(near_eps(measures.place.x, 0.1, 1e-6) && near_eps(measures.place.y, 4.0, 1e-6));
        assert!(near_eps(measures.place.z, 4.7, 1e-6), "{measures:?}");
        assert!(near_eps(measures.lower, 1.3, 1e-6) && near_eps(measures.upper, 1.7, 1e-6));
        assert!(near_eps(measures.shift, 0.3, 1e-6));
        // the strip has no geometry of its own: the height of its axis, taken off
        assert!(near_eps(measures.strip, -5.3, 1e-6));
        // with the strip scaled the definition tells its height and its place
        let mut scaled = model.clone();
        let mut huge = Submodel::new("sl", Kind::Group);
        huge.transform = Mat4::from_scale(Vec3::splat(2.0));
        let lower = scaled.add(None, Submodel::new("rd", Kind::Group));
        let upper = scaled.add(Some(lower), Submodel::new("rg", Kind::Group));
        scaled.add(Some(upper), huge);
        let mut measures = Measures::of(PantographKind::Akp4e);
        measures.measure(
            &scaled,
            &Elements {
                lower: [Some(lower), elements.lower[1]],
                ..Elements::default()
            },
        );
        let factors = PantographFactors {
            places: [4.5, -4.5],
            shoe_heights: [0.1, 0.2],
        };
        // the first arm is at the height 0, so the second one tells the place, with the height of the strip added
        assert!(near_eps(measures.place.y, 3.954, 1e-6) && near_eps(measures.place.x, 0.2, 1e-6));
        measures.complete(&factors, 1, 1.6, 4.2);
        assert_eq!(
            (measures.place.z, measures.strip, measures.half_width),
            (-4.5, 0.2, 0.8)
        );
        // without a model it stands on top of the box of the vehicle
        let mut bare = Measures::of(PantographKind::Akp4e);
        bare.measure(&model, &Elements::default());
        bare.complete(&factors, 0, 1.6, 4.2);
        assert!(near(bare.place.y, 4.2 - 0.1 - bare.rest_height()));
    }

    #[test]
    fn a_model_without_the_upper_arm_shows_it_folded() {
        let (model, elements) = model();
        let mut measures = Measures::of(PantographKind::Akp4e);
        let only = elements.shoe;
        measures.measure(
            &model,
            &Elements {
                lower: [only, None],
                ..Elements::default()
            },
        );
        measures.upper = 0.0;
        let mut arms = measures.folded();
        arms.step(&measures, UP, 0.01);
        let turns = arms.motions(&measures);
        assert!(
            turns
                .iter()
                .all(|motion| matches!(motion, Motion::Rotate { degrees, .. } if degrees.is_finite()))
        );
    }

    /// Of a clip from 0.38 to 2.4 m, folded with the strip at 0.38.
    struct Shown(bool);

    impl Shown {
        fn at(&mut self, height: f64, wire: f64) -> f64 {
            f64::from(share_of([0.38, 2.4], &mut self.0, height, wire, 0.38))
        }
    }

    #[test]
    fn a_clip_is_eased_on_the_way_up_and_follows_the_strip_after_it_touched_the_wire() {
        let mut clip = Shown(false);
        assert_eq!(clip.at(0.38, 0.38), 0.0);
        assert!(near_eps(clip.at(2.4, 2.4), 1.0, 1e-6));
        let mut clip = Shown(false);
        let at_wire = (1.4 - 0.38) / (2.4 - 0.38);
        // a quarter of the way: less than the linear share, the start eased
        let quarter = clip.at(0.38 + 0.25 * (1.4 - 0.38), 1.4);
        assert!(quarter < 0.25 * at_wire && quarter > 0.0);
        assert!(near_eps(
            clip.at(0.38 + 0.5 * (1.4 - 0.38), 1.4),
            0.5 * at_wire,
            1e-6
        ));
        assert!(near_eps(clip.at(1.4, 1.4), at_wire, 1e-6));
        // the wire goes up and the strip follows it: linear, no ease, and on the way down too
        for (height, wire) in [(1.6, 1.9), (0.9, 0.9), (0.5, 1.4)] {
            assert!(near_eps(
                clip.at(height, wire),
                (height - 0.38) / (2.4 - 0.38),
                1e-6
            ));
        }
        // folded again, the next raise eases again
        assert_eq!(clip.at(0.38, 1.4), 0.0);
        assert!(near_eps(clip.at(0.38 + 0.25 * (1.4 - 0.38), 1.4), quarter, 1e-6));
    }

    #[test]
    fn a_clip_is_kept_within_its_ends_and_folded_when_the_arms_give_no_height() {
        let mut clip = Shown(false);
        assert_eq!(clip.at(2.6, 2.6), 1.0);
        // a broken pantograph
        assert_eq!(clip.at(-1.0, 1.4), 0.0);
        clip.at(1.4, 1.4);
        assert_eq!(clip.at(f64::NAN, 1.4), 0.0);
        assert!(!clip.0);
        assert_eq!(clip.at(0.9, f64::NAN), 0.0);
        let mut measures = Measures::of(PantographKind::Akp4e);
        assert_eq!(measures.height_without_wire(true), None);
        assert_eq!(measures.height_without_wire(false), Some(1.4));
        measures.clip = Some(Clip {
            name: "pant1".into(),
            heights: [0.38, 2.4],
        });
        assert_eq!(measures.height_without_wire(true), Some(2.4));
        assert_eq!(
            measures.folded().clip_share(&measures).map(|share| share < 0.2),
            Some(true)
        );
    }
}

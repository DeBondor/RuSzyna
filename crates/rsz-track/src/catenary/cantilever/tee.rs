// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_cantilever.cpp
//! The steps of brackets which aren't a triangle of tubes: the strut over a platform held by a stay, and the tee sections of the old
//! catalogue.

use std::f64::consts::PI;

use rsz_core::math::{acos, atan2, cos, sin};

use super::build::{Builder, Done, text_of};
use super::catalog::Part;
use super::fit::marks_of;
use super::plane::Flat;
use super::steps::Word;

/// A strut over a platform in one of its positions.
#[derive(Clone, Copy, Debug, Default)]
struct Pose {
    origin: Flat,
    direction: Flat,
    pivot: Flat,
}

/// The best one yet.
#[derive(Clone, Copy, Debug)]
struct Choice {
    score: f64,
    pose: Pose,
    drop: f64,
    station: f64,
    hole: usize,
}

/// What is the same for all its positions.
struct Frame {
    mount: Flat,
    stay_mount: Flat,
    messenger: Flat,
    /// From the loop of the strut to the eye of the stay, and its angle over the tube.
    lug: (f64, f64),
    /// The axis of the plate under the tube.
    pivot_side: f64,
    /// From the axis of the plate to the messenger.
    column: f64,
}

impl Frame {
    fn pose(&self, drop: f64, station: f64, stay: f64) -> Option<Pose> {
        let origin = Flat::new(self.mount.y, self.mount.z - drop);
        let between = self.stay_mount - origin;
        let distance = between.length();
        let (radius, over) = self.lug;
        if distance > radius + stay || distance < (radius - stay).abs() {
            return None;
        }
        let along = (radius * radius - stay * stay + distance * distance) / (2.0 * distance);
        let across = (radius * radius - along * along).max(0.0).sqrt();
        let axis = between.unit();
        let normal = Flat::new(-axis.z, axis.y);
        let first = origin + axis * along + normal * across;
        let second = origin + axis * along - normal * across;
        // the eye is on the side of the track
        let lug = if first.y < second.y { first } else { second };
        let angle = (lug - origin).unit().angle() + over;
        let direction = Flat::new(cos(angle), sin(angle));
        if direction.y > -0.05 || direction.z < 0.0 {
            return None;
        }
        let pivot = origin + direction * station - direction.normal() * self.pivot_side;
        Some(Pose {
            origin,
            direction,
            pivot,
        })
    }

    /// How much longer than its column the way to the messenger is.
    fn excess(&self, drop: f64, station: f64, stay: f64) -> f64 {
        let pose = self.pose(drop, station, stay);
        pose.map_or(1e9, |pose| (pose.pivot - self.messenger).length() - self.column)
    }

    fn zero(&self, mut low: f64, mut high: f64, mut at_low: f64, station: f64, stay: f64) -> f64 {
        for _ in 0..50 {
            let middle = 0.5 * (low + high);
            let there = self.excess(middle, station, stay);
            if (there <= 0.0) == (at_low <= 0.0) {
                (low, at_low) = (middle, there);
            } else {
                high = middle;
            }
        }
        low
    }

    fn consider(&self, drop: f64, station: f64, stay: f64, hole: usize, best: &mut Option<Choice>) {
        let Some(pose) = self.pose(drop, station, stay) else {
            return;
        };
        let hanging = (self.messenger - pose.pivot).unit();
        let tilt = atan2(hanging.y, -hanging.z).abs();
        let score = drop.abs() + 0.2 * tilt;
        if hanging.z < 0.0 && best.is_none_or(|best| score < best.score) {
            *best = Some(Choice {
                score,
                pose,
                drop,
                station,
                hole,
            });
        }
    }

    fn search(&self, station: f64, stay: f64, hole: usize, best: &mut Option<Choice>) {
        let mut previous = -1.0;
        let mut before = self.excess(previous, station, stay);
        let mut drop = -1.0 + 0.02;
        while drop <= 2.5 {
            let now = self.excess(drop, station, stay);
            if before < 1e8 && now < 1e8 && (before <= 0.0) != (now <= 0.0) {
                self.consider(
                    self.zero(previous, drop, before, station, stay),
                    station,
                    stay,
                    hole,
                    best,
                );
            }
            (previous, before) = (drop, now);
            drop += 0.02;
        }
    }
}

/// An angle from -pi to pi.
fn normalized(mut angle: f64) -> f64 {
    while angle > PI {
        angle -= 2.0 * PI;
    }
    while angle < -PI {
        angle += 2.0 * PI;
    }
    angle
}

/// Where the upper bar of a tee may be joined, with the number of the hole.
fn joints_of(bar: &Part) -> Vec<(f64, Flat)> {
    let eye = bar.points.get("eye").map(|at| (0.0, Flat::from(*at)));
    let holes = (1..20).map_while(|hole| {
        bar.points
            .get(&format!("hole_{hole}"))
            .map(|at| (f64::from(hole), Flat::from(*at)))
    });
    let mut joints: Vec<_> = eye.into_iter().chain(holes).collect();
    if joints.is_empty() {
        joints.push((0.0, Flat::new(-bar.length, 0.0)));
    }
    joints
}

impl Builder<'_> {
    /// The strut over a platform: how far its mount goes down so that the column from it just reaches the messenger.
    pub(super) fn platform(&mut self, w: &[Word]) -> Done {
        let (mount, stay_mount, messenger) = (self.point(&w[0])?, self.point(&w[1])?, self.point(&w[2])?);
        let (strut, end) = (self.part("strut")?, self.part("stay_end")?);
        let lug = self.point_of(strut, "eye")?;
        let (along, side) = (-lug.y, lug.z);
        let hanger_mount = self.part("hanger_mount")?;
        let pivot_side = -self.point_of(hanger_mount, "eye")?.z;
        let (plate, hanger) = (self.part("plate")?, self.part("hanger")?);
        let clamp = self.part("messenger_clamp")?;
        let insulator = self.part("hanger_insulator")?.length;
        let column = (self.point_of(plate, "pivot")?.z - self.point_of(plate, "eye")?.z) + insulator
            - self.point_of(hanger, "eye")?.z
            + clamp.hook[1];
        let marks = marks_of(strut, "hole");
        if marks.len() < 2 {
            return self.fail(&format!(
                "part \"{}\" has no pairs of \"hole_N\" points",
                strut.name
            ));
        }
        let frame = Frame {
            mount,
            stay_mount,
            messenger,
            lug: ((along * along + side * side).sqrt(), atan2(side, along)),
            pivot_side,
            column,
        };
        let length = self.value("stay.length")?;
        let mut best = None;
        for pair in marks.windows(2) {
            for (hole, more) in end.holes.iter().enumerate() {
                frame.search(0.5 * (pair[0] + pair[1]), length + more, hole, &mut best);
            }
        }
        let Some(best) = best else {
            return self.fail(&format!(
                "no position of the platform strut \"{}\" lets the stay and the hanging column reach the messenger",
                strut.name
            ));
        };
        let pose = best.pose;
        let hanging = (messenger - pose.pivot).unit();
        self.make_line("strut", pose.origin, pose.direction);
        self.set_station("strut", "top", best.station);
        self.set_station("strut", "lug", along);
        self.set_point("strut_pin", pose.origin);
        let pin = pose.origin + pose.direction * along + pose.direction.normal() * side;
        self.set_point("stay_pin", pin);
        self.set_point("plate_pivot", pose.pivot);
        self.make_line("column", pose.pivot, hanging);
        self.set_value("strut.drop".to_owned(), best.drop);
        self.set_value("stay_end.hole".to_owned(), best.hole as f64);
        self.set_value(
            "column.tilt".to_owned(),
            atan2(hanging.y, -hanging.z) * 180.0 / PI,
        );
        Ok(())
    }

    /// The saddle of the messenger outside of where it may slide.
    fn check_slide(&mut self, slide: f64, length: f64, on: &str) {
        if slide < -1e-3 {
            self.warn(&format!(
                "the messenger is {} m short of the saddle slide on the {on}",
                text_of(-slide)
            ));
        }
        if slide > length + 1e-3 {
            let over = text_of(slide - length);
            self.warn(&format!(
                "the messenger is {over} m beyond the saddle slide on the {on}"
            ));
        }
    }

    /// The named points of a part which stands turned.
    fn name_points(&mut self, role: &str, part: &Part, zero: Flat, base: Flat, tilt: f64) {
        for (name, at) in &part.points {
            let at = zero + (base + Flat::from(*at)).turned(tilt);
            self.set_point(&format!("{role}.{name}"), at);
        }
    }

    /// A bracket of a tee section: the strut with its insulator turns as one body about its mount until the level bar over it fits.
    pub(super) fn tee(&mut self, w: &[Word]) -> Done {
        let (mount, upper, rope) = (self.point(&w[0])?, self.point(&w[1])?, self.point(&w[2])?);
        let strut = self.part("strut")?;
        let slide_min = self.point_of(strut, "slide_min")?;
        let slide_max = self.point_of(strut, "slide_max")?;
        let flat_min = self.point_of(strut, "slide_horizontal_min")?;
        let flat_max = self.point_of(strut, "slide_horizontal_max")?;
        let eye = self.point_of(strut, "eye")?;
        let saddle = self.part("messenger_clamp")?;
        let rope_z = self.point_of(saddle, "rope")?.z;
        let leg = (slide_max - slide_min).unit();
        let insulator = self.part("strut_insulator")?.length;
        let top_insulator = self.part("stay_insulator")?.length;
        let base = leg * insulator;
        let body = base + eye;
        let bar = self.part("stay")?;
        let reach = body.length();
        let alpha = body.angle();
        let mut best: Option<(f64, f64, Flat)> = None;
        for (hole, joint) in joints_of(bar) {
            let need = upper.y - (top_insulator - joint.y) - mount.y;
            if need.abs() > reach {
                continue;
            }
            let turn = acos(need / reach);
            let (first, second) = (normalized(turn - alpha), normalized(-turn - alpha));
            let candidate = if first.abs() < second.abs() { first } else { second };
            if best.is_none_or(|(tilt, _, _)| candidate.abs() < tilt.abs()) {
                best = Some((candidate, hole, joint));
            }
        }
        let Some((tilt, hole, joint)) = best else {
            return self.fail(&format!(
                "the strut \"{}\" can't reach the top bar \"{}\" from its mount",
                strut.name, bar.name
            ));
        };
        self.set_value("stay.joint".to_owned(), hole);
        if tilt.abs() > 5.0 * PI / 180.0 {
            let by = text_of(tilt * 180.0 / PI);
            self.warn(&format!(
                "the strut \"{}\" is tilted by {by} degrees to meet the top bar",
                strut.name
            ));
        }
        let along = Flat::TO_TRACK.turned(tilt);
        let offset = (base + flat_min).turned(tilt) + Flat::new(0.0, rope_z).turned(tilt);
        if along.y.abs() < 1e-6 {
            return self.fail(&format!("the strut \"{}\" stands vertical", strut.name));
        }
        let slide = (rope.y - mount.y - offset.y) / along.y;
        let pin = Flat::new(mount.y, rope.z - offset.z - along.z * slide);
        self.check_slide(
            slide,
            (flat_max - flat_min).length(),
            &format!("strut \"{}\"", strut.name),
        );
        let lug = pin + body.turned(tilt);
        let stay = Flat::new(upper.y, lug.z - joint.z);
        let bar_line = (Flat::new(lug.y, stay.z) - stay).unit();
        self.set_point("strut_pin", pin);
        self.set_point("strut_start", pin + base.turned(tilt));
        self.set_point("stay_pin", stay);
        self.set_point("stay_start", stay + bar_line * top_insulator);
        self.set_point("strut_eye", lug);
        self.set_point("saddle", pin + (base + flat_min).turned(tilt) + along * slide);
        self.name_points("strut", strut, pin, base, tilt);
        self.make_line("strut_insulator", pin, leg.turned(tilt));
        self.make_line("tee", pin + base.turned(tilt), along);
        self.make_line("stay", stay, bar_line);
        self.make_line("leg", pin + (base + slide_min).turned(tilt), leg.turned(tilt));
        self.set_station("leg", "end", (slide_max - slide_min).length());
        self.tee_values(mount.z - pin.z, stay.z - upper.z, tilt, slide);
        Ok(())
    }

    fn tee_values(&mut self, drop: f64, shift: f64, tilt: f64, slide: f64) {
        self.set_value("strut.drop".to_owned(), drop);
        self.set_value("stay_mount.shift".to_owned(), shift);
        self.set_value("strut.tilt".to_owned(), tilt * 180.0 / PI);
        self.set_value("messenger_clamp.slide".to_owned(), slide);
    }

    /// The same with the saddle on the upper bar: the bar is as high as the messenger wants, the strut turns to its eye.
    pub(super) fn tee_bar(&mut self, w: &[Word]) -> Done {
        let (mount, upper, rope) = (self.point(&w[0])?, self.point(&w[1])?, self.point(&w[2])?);
        let (strut, bar) = (self.part("strut")?, self.part("stay")?);
        let joint = self.point_of(strut, &w[3].text)?;
        let of = |name: &str| strut.points.get(name).map(|at| Flat::from(*at));
        let leg = of("slide_min").zip(of("slide_max"));
        let axis = leg.map_or(joint, |(from, to)| to - from).unit();
        let bar_eye = self.point_of(bar, "eye")?;
        let flat_min = self.point_of(bar, "slide_horizontal_min")?;
        let flat_max = self.point_of(bar, "slide_horizontal_max")?;
        let saddle = self.part("messenger_clamp")?;
        let rope_z = self.point_of(saddle, "rope")?.z;
        let insulator = self.part("strut_insulator")?.length;
        let top_insulator = self.part("stay_insulator")?.length;
        let bar_z = rope.z - rope_z - flat_min.z;
        let stay = Flat::new(upper.y, bar_z);
        let bar_zero = Flat::new(upper.y - top_insulator, bar_z);
        let eye = bar_zero + bar_eye;
        let base = axis * insulator;
        let body = base + joint;
        let reach = body.length();
        let dy = eye.y - mount.y;
        if dy.abs() > reach {
            return self.fail(&format!(
                "the strut \"{}\" can't reach the eye of the top bar \"{}\"",
                strut.name, bar.name
            ));
        }
        let angle = acos(dy / reach);
        let turn = angle - body.angle();
        let tilt = turn - (turn / (2.0 * PI)).round_ties_even() * 2.0 * PI;
        let pin = Flat::new(mount.y, eye.z - reach * sin(angle));
        let slide = bar_zero.y + flat_min.y - rope.y;
        self.check_slide(
            slide,
            (flat_max - flat_min).length(),
            &format!("bar \"{}\"", bar.name),
        );
        self.set_point("strut_pin", pin);
        self.set_point("strut_start", pin + base.turned(tilt));
        self.set_point("stay_pin", stay);
        self.set_point("stay_start", bar_zero);
        self.set_point("saddle", Flat::new(rope.y, bar_z + flat_min.z));
        self.name_points("strut", strut, pin, base, tilt);
        self.name_points("stay", bar, bar_zero, Flat::default(), 0.0);
        self.make_line("strut_insulator", pin, axis.turned(tilt));
        self.make_line("tee", pin + base.turned(tilt), Flat::TO_TRACK.turned(tilt));
        self.make_line("stay", stay, Flat::TO_TRACK);
        if let Some((from, to)) = leg {
            self.make_line(
                "leg",
                pin + (base + from).turned(tilt),
                (to - from).unit().turned(tilt),
            );
            self.set_station("leg", "end", (to - from).length());
        }
        self.tee_values(mount.z - pin.z, bar_z - upper.z, tilt, slide);
        Ok(())
    }
}

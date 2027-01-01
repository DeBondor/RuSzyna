// SPDX-License-Identifier: MPL-2.0
//! The shapes of brackets and of the devices which tension the wires.
//!
//! The original puts its brackets together of models of parts, by a table of the parts and a small language of how they join. Here
//! they are made in code after the same principle: the strut goes from the lower mount to the clamp under the messenger, the stay
//! holds it from the upper mount, and a steady tube carries the arms which hold the contact wires aside.

use rsz_core::glam::{DQuat, DVec3};

use super::entry::{Condition, Wreck};
use super::look::Detail;
use super::poles::guys;
use super::scene::{Catenary, Held, Moored, chance};
use super::solid::{Builder, Material, Shape, Substance, Wear};
use super::support::{HINGE, Kind, PoleShape};
use super::tension::{Device, FIXED_PULLEY, TO_LEVER};

/// The length of an insulator of a bracket, metres, and its radius.
const INSULATOR: [f64; 2] = [0.33, 0.06];
/// The radii of the tubes of the strut, of the stay and steady tubes, and of an arm.
const TUBES: [f64; 3] = [0.03, 0.021, 0.0135];
/// The steady tube over the contact wire, metres.
const STEADY: f64 = 0.26;
/// How far an arm reaches from the wire it holds, metres.
const ARM: f64 = 0.85;
/// The strut under the messenger, metres.
const UNDER: f64 = 0.09;
/// The least height a mount is put at over the foot of a pole.
const LOWEST: f64 = 0.5;
/// The radius of a pulley.
const PULLEY: f64 = 0.16;

/// Where a bracket is held and what it holds, before it is turned on its hinges.
struct Frame {
    /// The upright of the hinges in plan, at the rail head.
    hinge: DVec3,
    /// The way from the pole to the wires, level.
    out: DVec3,
    /// Along the track.
    along: DVec3,
    /// The contact wires and the messenger.
    wire: DVec3,
    rope: DVec3,
    /// The heights of the eyes of the stay and of the strut.
    mounts: [f64; 2],
    /// Turns the finished bracket.
    turn: DQuat,
    /// From the pole to the hinges along the track, where a console spreads several brackets, metres.
    aside: f64,
}

impl Catenary {
    fn frame(&self, held: &Held) -> Option<Frame> {
        let entry = &held.entry;
        let (wire, rope) = (entry.at?, entry.rope?);
        let mast = entry.pole.as_ref().map(|pole| pole.at).or(entry.attach)?;
        let out = (wire - mast).with_y(0.0).try_normalize()?;
        let card = self.supports.card(entry.card, entry.execution);
        let raised = (rope.y - wire.y).max(0.3);
        let [stay, strut] = card.map_or([raised + 0.2, -0.1], |card| card.mounts);
        let mut mounts = [
            wire.y + stay + entry.stay_shift,
            wire.y + strut + entry.strut_shift,
        ];
        if let Some(pole) = &entry.pole {
            let size = self.supports.pole(&pole.kind);
            if size.shape == PoleShape::Drop {
                // under the beam of a portal: the mounts are between it and the lower end of the drop
                mounts[0] = mounts[0].min(mast.y - 0.05);
                mounts[1] = mounts[1].min(mounts[0] - 0.5);
            } else {
                let highest = mast.y + entry.pole_lift + size.mount_max;
                if !entry.above_pole {
                    mounts[0] = mounts[0].min(highest);
                }
                mounts[1] = mounts[1].clamp(mast.y + LOWEST, mounts[0].max(mast.y + LOWEST));
            }
        }
        let along = DVec3::Y.cross(out);
        Some(Frame {
            hinge: self.hinge(entry)?,
            out,
            along,
            aside: entry.spread.map_or(0.0, |spread| (spread - mast).dot(along)),
            wire,
            rope,
            mounts,
            turn: DQuat::from_rotation_y(held.turn),
        })
    }

    /// The shapes of the bracket of a suspension against an origin. Nothing where only the pole stands.
    pub fn bracket(&self, index: usize, origin: DVec3, detail: Detail) -> Vec<Shape> {
        let held = &self.suspensions[index];
        let of_chain = held.chain.map(|(chain, _)| self.chains[chain].entry.condition);
        let condition = held.entry.condition.or(of_chain).unwrap_or_default();
        let Some(frame) = self.frame(held) else {
            return Vec::new();
        };
        // where thieves have been, some brackets are gone and the others lack their arms
        let luck = chance(&held.entry.head.name, frame.wire);
        let looted = condition == Condition::Looted;
        if matches!(condition, Condition::PolesOnly | Condition::Bare) || (looted && luck < 0.35) {
            return Vec::new();
        }
        let mut builder = Builder::new(DVec3::ZERO);
        let line = held
            .chain
            .and_then(|(chain, _)| self.line_type(&self.chains[chain].entry));
        let wear = held
            .chain
            .map_or(Wear::New, |(chain, _)| Wear::of(self.chains[chain].entry.state));
        let wires = line.map_or(1, |line| line.contacts);
        let spacing = line.map_or(0.0, |line| line.contact_spacing);
        let aged = matches!(wear, Wear::Black | Wear::Tarnished) && held.entry.insulators.is_empty();
        let skin = if aged {
            Material::Porcelain
        } else {
            Material::Silicone
        };
        let armless = looted || matches!(condition, Condition::Construction | Condition::MessengerOnly);
        let maker = Maker {
            frame: &frame,
            skin,
            steel: Material::steel_rope(&held.entry.skin),
            detail,
        };
        match Kind::of(held.entry.card) {
            Kind::PullOff => maker.pull_off(&mut builder),
            Kind::Hinged if held.rope_only && held.chain.is_none() => {
                maker.carry(&mut builder);
            }
            Kind::Hinged => {
                let carried = maker.carry(&mut builder);
                // the tens of a card: 1 and 3 pull the wires to the pole, 2 and 4 away from it
                let away = matches!(held.entry.card / 10 % 10, 2 | 4);
                let arms = if armless { 0 } else { wires };
                maker.steady(&mut builder, carried, away, arms, spacing, wear);
            }
        }
        let mut fixed = Builder::new(origin);
        for height in frame.mounts.into_iter().filter(|_| held.entry.pole.is_some()) {
            maker.mount(&mut fixed, frame.hinge.with_y(height));
        }
        // the rest is made in place, and then turned about the hinges
        let place = |at: DVec3| frame.hinge + frame.turn * (at - frame.hinge) - origin;
        let turn = frame.turn.as_quat();
        let mut shapes = builder.finish();
        for vertex in shapes.iter_mut().flat_map(|shape| &mut shape.vertices) {
            vertex.position = place(vertex.position.as_dvec3() + frame.hinge).as_vec3();
            vertex.normal = turn * vertex.normal;
        }
        fixed.add(shapes);
        fixed.finish()
    }
}

struct Maker<'a> {
    frame: &'a Frame,
    skin: Material,
    /// The steel ropes of it.
    steel: Material,
    detail: Detail,
}

impl Maker<'_> {
    /// Against the hinge, so that single precision will do.
    fn at(&self, place: DVec3) -> DVec3 {
        place - self.frame.hinge
    }

    fn insulator(&self, builder: &mut Builder, from: DVec3, way: DVec3) -> DVec3 {
        let to = from + way * INSULATOR[0];
        let sheds = if self.detail == Detail::Near { 6 } else { 3 };
        if self.detail == Detail::Far {
            builder.tube(self.skin, from, to, 0.7 * INSULATOR[1], 4);
        } else {
            let sides = self.detail.sides(10, 6, 4);
            builder.insulator(self.skin, from, to, INSULATOR[1], sheds, sides);
        }
        to
    }

    /// The mount on the pole an eye belongs to.
    fn mount(&self, builder: &mut Builder, eye: DVec3) {
        let aside = self.frame.aside;
        let face = eye - self.frame.out * HINGE;
        if aside.abs() > 0.05 {
            // the console goes past the pole to the bracket on its other side
            let half = self.frame.along * (aside + aside.signum() * 0.08);
            let middle = face - self.frame.along * aside - self.frame.out * 0.04;
            builder.bar(Material::Galvanised, middle - half * 0.3, middle + half, 0.07);
        }
        if self.detail == Detail::Far {
            return;
        }
        builder.bar(Material::Galvanised, face, eye, 0.045);
        let plate = [self.frame.along * 0.11, DVec3::Y * 0.07, self.frame.out * 0.008];
        builder.block(Material::Galvanised, face, plate);
        builder.tube(
            Material::Galvanised,
            eye - DVec3::Y * 0.06,
            eye + DVec3::Y * 0.06,
            0.018,
            6,
        );
    }

    /// The strut and the stay with the clamp of the messenger. Gives the line of the strut.
    fn carry(&self, builder: &mut Builder) -> [DVec3; 2] {
        let frame = self.frame;
        let sides = self.detail.sides(10, 6, 3);
        let [stay, strut] = frame
            .mounts
            .map(|height| frame.hinge.with_y(height))
            .map(|eye| self.at(eye));
        let rope = self.at(frame.rope);
        let head = rope - DVec3::Y * UNDER;
        let way = (head - strut).normalize_or(frame.out);
        let end = head + way * 0.12;
        let from = self.insulator(builder, strut, way);
        builder.tube(Material::Galvanised, from, end, TUBES[0], sides);
        // the stay meets the strut a hand before the clamp
        let pin = head - way * 0.15 + DVec3::Y * 0.05;
        let pull = (pin - stay).normalize_or(frame.out);
        let from = self.insulator(builder, stay, pull);
        builder.tube(Material::Galvanised, from, pin, TUBES[1], sides);
        if self.detail != Detail::Far {
            builder.bar(Material::Galvanised, head - way * 0.15, pin, 0.03);
            builder.bar(Material::Galvanised, head, rope, 0.035);
            let clamp = [frame.along * 0.09, DVec3::Y * 0.02, frame.out * 0.022];
            builder.block(Material::Fitting(Substance::Copper, Wear::Worn), rope, clamp);
        }
        [strut, end]
    }

    /// The steady tube on the strut, and an arm for each contact wire.
    fn steady(
        &self,
        builder: &mut Builder,
        strut: [DVec3; 2],
        away: bool,
        wires: usize,
        spacing: f64,
        wear: Wear,
    ) {
        let frame = self.frame;
        let sides = self.detail.sides(8, 5, 3);
        let wire = self.at(frame.wire);
        let height = wire.y + STEADY;
        // where the strut is as high as the tube
        let rise = strut[1].y - strut[0].y;
        let t = if rise > 0.1 {
            (height - strut[0].y) / rise
        } else {
            0.3
        };
        let root = strut[0].lerp(strut[1], t.clamp(0.12, 0.8));
        let reach = if away { ARM + 0.25 } else { 0.17 };
        let end = (wire + frame.out * reach).with_y(height);
        builder.tube(Material::Galvanised, root, end, TUBES[1], sides);
        let head = strut[1] + DVec3::Y * UNDER;
        // the dropper which carries the free end of the tube
        let hung = (wire + frame.out * if away { 0.5 * reach } else { 0.05 }).with_y(height);
        builder.tube(Material::Wire(Substance::Copper, wear), head, hung, 0.003, 3);
        // an arm holds its wire from the side it pulls to: wires which are pulled to the pole have it on that side
        let sign = if away { 1.0 } else { -1.0 };
        for index in 0..wires {
            let place = if wires > 1 {
                spacing.max(0.04) * (index as f64 - 0.5)
            } else {
                0.0
            };
            // the clamps of two arms are one after the other along the track
            let shift = frame.along
                * if wires > 1 {
                    0.13 * (2.0 * index as f64 - 1.0)
                } else {
                    0.0
                };
            let clamp = wire + frame.out * place + shift;
            let hook = (wire + frame.out * (sign * ARM)).with_y(height - 0.06) + shift;
            let bend = clamp.lerp(hook, 0.25) + DVec3::Y * 0.10;
            builder.rope(
                Material::Galvanised,
                &[hook, bend, clamp + DVec3::Y * 0.02],
                TUBES[2],
                sides,
            );
            if self.detail == Detail::Near {
                builder.bar(Material::Galvanised, hook.with_y(height), hook, 0.03);
                let block = [frame.along * 0.04, DVec3::Y * 0.02, frame.out * 0.012];
                builder.block(
                    Material::Fitting(Substance::Copper, wear),
                    clamp + DVec3::Y * 0.015,
                    block,
                );
            }
        }
    }

    /// A rope with an insulator which pulls the wires aside.
    fn pull_off(&self, builder: &mut Builder) {
        let frame = self.frame;
        for (target, height) in [(frame.wire, frame.mounts[1]), (frame.rope, frame.mounts[0])] {
            let eye = self.at(frame.hinge.with_y(height));
            let target = self.at(target);
            let way = (target - eye).normalize_or(frame.out);
            let from = self.insulator(builder, eye, way);
            builder.tube(self.steel, from, target, 0.005, self.detail.sides(5, 3, 3));
        }
    }
}

impl Catenary {
    /// The shapes of the device of an anchor against an origin, as it stands at a temperature. Its own pole is an instance.
    pub fn device_shape(&self, index: usize, origin: DVec3, detail: Detail) -> Vec<Shape> {
        let anchor = &self.anchors[index];
        let Some(device) = anchor.device else {
            return Vec::new();
        };
        let mut builder = Builder::new(origin);
        if anchor.own_pole {
            guys(
                &mut builder,
                device.foot,
                &anchor.entry.guys,
                &anchor.entry.skin,
                detail,
            );
        }
        let wreck = self.wreck(anchor);
        if wreck != Some(Wreck::Gone) {
            let maker = Tensioner {
                device: &device,
                detail,
                wreck,
                skin: self.anchor_skin(anchor),
                steel: Material::steel_rope(&anchor.entry.skin),
                contacts: self.contacts(anchor),
            };
            maker.build(&mut builder, anchor);
        }
        builder.finish()
    }

    fn contacts(&self, anchor: &Moored) -> [f64; 2] {
        let line = anchor
            .chain
            .and_then(|(chain, _)| self.line_type(&self.chains[chain].entry));
        let count = line.map_or(2, |line| line.contacts);
        let spacing = line.map_or(0.0, |line| line.contact_spacing);
        [count as f64, spacing.max(0.04)]
    }

    fn anchor_skin(&self, anchor: &Moored) -> [Material; 2] {
        let state = anchor
            .chain
            .map_or(0, |(chain, _)| self.chains[chain].entry.state);
        let old = |old: bool| {
            if old {
                Material::Porcelain
            } else {
                Material::Silicone
            }
        };
        match anchor.entry.insulators.as_str() {
            "new" => [old(false); 2],
            "old" => [old(true); 2],
            "messenger" => [old(true), old(false)],
            "contact" => [old(false), old(true)],
            _ => [old(Wear::of(state) == Wear::Tarnished); 2],
        }
    }
}

struct Tensioner<'a> {
    device: &'a Device,
    detail: Detail,
    wreck: Option<Wreck>,
    skin: [Material; 2],
    /// The ropes over the pulleys.
    steel: Material,
    /// How many contact wires there are, and the distance between them.
    contacts: [f64; 2],
}

impl Tensioner<'_> {
    fn build(&self, builder: &mut Builder, anchor: &Moored) {
        let device = self.device;
        let tension = &device.tension;
        let sides = self.detail.sides(8, 5, 3);
        let holes = device.holes();
        for (which, hole) in holes.into_iter().enumerate() {
            if !device.holds[which] {
                continue;
            }
            if tension.fixed {
                self.mount(builder, hole.y - device.foot.y);
            }
            let end = if which == 0 {
                device.ends.messenger
            } else {
                device.ends.contact
            };
            self.chain(builder, hole, end, which);
        }
        if tension.fixed || self.wreck == Some(Wreck::Looted) {
            return;
        }
        let height = tension.height;
        self.mount(builder, height);
        let fixed = device.at(FIXED_PULLEY, height);
        let moving = device.at(tension.pulley, height);
        builder.bar(Material::Galvanised, device.at(0.0, height), fixed, 0.05);
        let lever = device.at(tension.pulley + TO_LEVER, height);
        builder.bar(Material::Galvanised, moving, lever, 0.045);
        if device.holds == [true; 2] {
            builder.bar(Material::Galvanised, holes[0], holes[1], 0.06);
        }
        let axle = DVec3::Y.cross(device.toward);
        for wheel in [fixed, moving] {
            let ends = [wheel - axle * 0.04, wheel + axle * 0.04];
            let rim = self.detail.sides(18, 10, 6);
            builder.frustum(Material::Galvanised, ends, [PULLEY; 2], rim, [true; 2]);
        }
        // the strands between the pulleys, and the free end down to the rod of the weights
        let strands = if self.detail == Detail::Far { 1 } else { 2 };
        for strand in 0..strands {
            let aside = axle * (0.022 * (2.0 * f64::from(strand) - 1.0));
            for up in [PULLEY, -PULLEY] {
                let up = DVec3::Y * up;
                builder.tube(self.steel, fixed + up + aside, moving + up + aside, 0.006, 3);
            }
        }
        let cut = self.wreck == Some(Wreck::Cut);
        let building = self.wreck == Some(Wreck::Construction);
        if building {
            return;
        }
        let drop = fixed - device.toward * PULLEY;
        let bottom = if cut {
            anchor.entry.ground
        } else {
            tension.weights_at
        };
        let at = |height: f64| drop.with_y(device.foot.y + height);
        let top = bottom + tension.stack;
        if !cut {
            builder.tube(self.steel, drop, at(top + 0.3), 0.006, 4);
        }
        builder.tube(Material::Galvanised, at(bottom), at(top + 0.35), 0.016, sides);
        self.weights(builder, anchor, bottom, at);
        // the tube the weights slide along
        let guide = -device.toward * 0.2;
        let ends = [at(0.8) + guide, at(5.3) + guide];
        builder.tube(Material::Galvanised, ends[0], ends[1], 0.024, sides);
        for height in [1.0, 5.1] {
            let face = device.at(0.0, height);
            builder.bar(Material::Galvanised, at(height) + guide, face, 0.03);
        }
    }

    fn weights(&self, builder: &mut Builder, anchor: &Moored, bottom: f64, at: impl Fn(f64) -> DVec3) {
        let tension = &self.device.tension;
        let yellow = |colour: &str| ["zolty", "zolty_pedzel", "1", "3"].contains(&colour);
        let all = yellow(&anchor.entry.colours[0]);
        let top = match anchor.entry.colours[1].as_str() {
            "" => all,
            colour => yellow(colour),
        };
        let count = tension.weights.min(200);
        let each = tension.stack / f64::from(count.max(1));
        let round = self.detail.sides(16, 10, 6);
        if self.detail != Detail::Near {
            let ends = [at(bottom), at(bottom + tension.stack)];
            builder.frustum(Material::Weight(all), ends, [0.16; 2], round, [true; 2]);
            return;
        }
        for weight in 0..count {
            let low = bottom + each * f64::from(weight);
            let ends = [at(low), at(low + 0.88 * each)];
            let colour = if weight + 1 == count { top } else { all };
            builder.frustum(Material::Weight(colour), ends, [0.16; 2], round, [true; 2]);
        }
    }

    fn mount(&self, builder: &mut Builder, height: f64) {
        if self.detail == Detail::Far {
            return;
        }
        let toward = self.device.toward;
        let side = DVec3::Y.cross(toward);
        for place in [0.0, -2.0 * self.device.face] {
            let plate = [side * 0.15, DVec3::Y * 0.05, toward * 0.01];
            builder.block(Material::Galvanised, self.device.at(place, height), plate);
        }
    }

    /// Links, an insulator, a turnbuckle and the clamps, from a hole to the end of a wire.
    fn chain(&self, builder: &mut Builder, from: DVec3, to: DVec3, which: usize) {
        let length = from.distance(to);
        if length < 0.1 || self.wreck == Some(Wreck::Looted) {
            return;
        }
        let way = (to - from) / length;
        let sides = self.detail.sides(8, 5, 3);
        let place = |t: f64| from + way * (t * length);
        builder.bar(Material::Galvanised, from, place(0.08), 0.02);
        let sheds = if self.detail == Detail::Near { 9 } else { 4 };
        if self.detail == Detail::Far {
            builder.tube(self.skin[which], place(0.08), place(0.5), 0.045, 4);
        } else {
            builder.insulator(
                self.skin[which],
                place(0.08),
                place(0.5),
                0.06,
                sheds,
                self.detail.sides(10, 6, 4),
            );
        }
        let split = which == 1 && self.contacts[0] > 1.0;
        let end = place(if split { 0.88 } else { 1.0 });
        builder.tube(Material::Galvanised, place(0.5), end, 0.014, sides);
        if self.detail == Detail::Near {
            builder.tube(Material::Galvanised, place(0.58), place(0.76), 0.024, sides);
        }
        if split {
            // the equaliser: a bar across with a clamp for each contact wire
            let side =
                DVec3::Y.cross(way.with_y(0.0).normalize_or(self.device.toward)) * (0.5 * self.contacts[1]);
            builder.bar(Material::Galvanised, end - side * 1.4, end + side * 1.4, 0.025);
            for sign in [-1.0, 1.0] {
                builder.tube(
                    Material::Galvanised,
                    end + side * sign,
                    to + side * sign,
                    0.011,
                    sides,
                );
            }
        }
    }
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_tensioner.cpp
//! A device with weights: the pulleys, the lever or two in series, and the chains to the wires.

use std::f64::consts::FRAC_PI_4;

use rsz_core::glam::DVec3;
use rsz_core::math::{atan2, cos, sin};

use super::catalog::{
    Brackets, DeviceCard, Devices, Holds, Hole, Lever, Pulley, Safety, Series, Setting, Table, Weight,
};
use super::chain::{
    Structure, place_back, place_chain, place_front, placed, placed_along, turn_half, turn_to, unit,
};
use super::fixed::{BEHIND, aim, spread, up_from};
use super::{Hinge, Input, Tensioned};

/// More weights than this nobody hangs on a rod.
const MOST_WEIGHTS: usize = 400;
/// How much of their length the arms which catch the pulley reach once nothing pulls.
const STRAIGHT: f64 = 0.9999;

/// A lever in its place.
#[derive(Clone, Copy)]
struct Arm {
    /// The hole of its axis, where this is, and its ways along the pull and along itself.
    axis: Hole,
    at: DVec3,
    across: DVec3,
    upward: DVec3,
    /// -1: upside down.
    sign: f64,
    /// The holes of the messenger and of what is below.
    holes: [Hole; 2],
}

impl Arm {
    /// One whose hole of the messenger is under the other one is upside down.
    fn new([messenger, below, axis]: [Hole; 3]) -> Self {
        let sign = if messenger[0] < below[0] { -1.0 } else { 1.0 };
        let holes = [messenger, below];
        Self {
            axis,
            at: DVec3::ZERO,
            across: DVec3::X,
            upward: DVec3::Z,
            sign,
            holes,
        }
    }

    fn pull(&mut self, at: DVec3, way: DVec3) {
        (self.at, self.across, self.upward) = (at, way, DVec3::new(-way.z, 0.0, way.x));
    }

    fn point(&self, hole: Hole) -> DVec3 {
        self.at
            + self.across * (hole[1] - self.axis[1])
            + self.upward * (self.sign * (hole[0] - self.axis[0]))
    }

    /// The part of the tension at the hole of the messenger.
    fn share(&self) -> f64 {
        let [messenger, below] = self.holes.map(|hole| (hole[0] - self.axis[0]).abs());
        if messenger + below > 1e-9 {
            below / (messenger + below)
        } else {
            0.5
        }
    }

    fn place(&self, role: &str, part: &str, out: &mut Tensioned) {
        let mut placed = placed(role, part, self.point([0.0; 2]));
        turn_to(
            &mut placed,
            -self.across,
            DVec3::new(0.0, -self.sign, 0.0),
            self.upward * self.sign,
        );
        out.parts.push(placed);
    }
}

/// A device being put together.
pub(super) struct Work<'a> {
    pub(super) device: &'a DeviceCard,
    pub(super) setting: &'a Setting,
    pub(super) input: &'a Input,
    pub(super) structure: Structure,
    pub(super) pulley: &'a Pulley,
    /// Pulleys in a row, and the small one.
    pub(super) series: Option<(&'a Series, &'a Pulley)>,
    pub(super) brackets: Option<&'a Brackets>,
    table: &'a Table,
    /// The lever and the second one.
    lever: Option<&'a Lever>,
    second: Option<(&'a Lever, Arm)>,
    arm: Arm,
    /// The rod and its length.
    pub(super) rod: (&'a str, f64),
    pub(super) b: f64,
    pub(super) s: f64,
    pub(super) height: f64,
    pub(super) stack: Vec<&'a Weight>,
    mass: f64,
    /// The parts of the tension: of the messenger, of the second one, and of the contact wires.
    shares: [f64; 3],
    /// The axes of the pulleys: the fixed one and the small one before it, the moving one of the lever and the outermost one.
    pub(super) fixed: [DVec3; 2],
    pub(super) moving: [DVec3; 2],
    /// From an axis to the middle of the rope: on the large pulley and on the small one.
    pub(super) radii: [f64; 2],
    /// The ways the levers are pulled.
    pulls: [DVec3; 2],
}

fn holes(lever: &Lever, names: &[String; 3]) -> Result<[Hole; 3], String> {
    match names.each_ref().map(|name| lever.holes.get(name).copied()) {
        [Some(messenger), Some(contact), Some(axis)] => Ok([messenger, contact, axis]),
        _ => Err(format!("lever {} has no hole {}", lever.name, names.join("/"))),
    }
}

/// The resultant in the plane of the device. None when it is steeper than 45 degrees.
fn flat_pull(way: DVec3) -> Option<DVec3> {
    let flat = DVec3::new(way.x, 0.0, way.z);
    (flat.length() >= 1e-9 && flat.x >= flat.z.abs()).then(|| unit(flat))
}

/// Puts it together. None with a warning when something isn't in the catalogue.
pub(super) fn solve(
    devices: &Devices,
    device: &DeviceCard,
    setting: &Setting,
    input: &Input,
    out: &mut Tensioned,
) -> Option<()> {
    let mut work = match Work::new(devices, device, setting, input) {
        Ok(work) => work,
        Err(why) => {
            out.warnings.push(why);
            return None;
        }
    };
    work.read_table(out);
    work.weigh(out);
    if work.mass > 0.0
        && out.tension < out.nominal_tension
        && input.stiffness.iter().any(|stiffness| *stiffness > 0.0)
    {
        work.shorten(out);
    }
    work.rest(out);
    work.mount(out);
    if input.slack {
        work.hang_straight();
    }
    (out.b, out.s, out.height) = (work.b, work.s, work.height);
    work.axles(out);
    work.pulleys(out);
    work.aim_levers(out);
    work.holder(out);
    work.safety(out);
    work.levers(out);
    work.messengers(out);
    if device.only != Holds::Messenger {
        work.contacts(out);
    }
    work.hang(out);
    Some(())
}

impl<'a> Work<'a> {
    fn new(
        devices: &'a Devices,
        device: &'a DeviceCard,
        setting: &'a Setting,
        input: &'a Input,
    ) -> Result<Self, String> {
        let pulley = |name: &str| devices.pulley(name).ok_or_else(|| format!("no pulley {name}"));
        let table = devices
            .table(&device.table)
            .ok_or_else(|| format!("no table {}", device.table))?;
        let large = pulley(&device.pulley)?;
        let alone = device.only != Holds::All;
        // without a lever all its holes are where the holder ends
        let (mut lever, mut second, mut arm) = (None, None, Arm::new([[0.0; 2]; 3]));
        if !alone {
            let find = |name: &str| devices.lever(name).ok_or_else(|| format!("no lever {name}"));
            let first = find(&device.lever)?;
            arm = Arm::new(holes(first, &setting.holes)?);
            lever = Some(first);
            if !setting.second[2].is_empty() {
                let other = if device.lever2.is_empty() {
                    &device.lever
                } else {
                    &device.lever2
                };
                let other = find(other)?;
                second = Some((other, Arm::new(holes(other, &setting.second)?)));
                if device.chains.cascade.is_empty() || device.chains.messenger2.is_empty() {
                    let name = &device.name;
                    return Err(format!(
                        "device {name} has no cascade/messenger2 chain for the second lever"
                    ));
                }
            }
        }
        let mut stack = Vec::new();
        for (name, count) in &setting.stack {
            let weight = devices.weight(name).ok_or_else(|| format!("no weight {name}"))?;
            let room = MOST_WEIGHTS.saturating_sub(stack.len());
            stack.extend(std::iter::repeat_n(weight, room.min(*count as usize)));
        }
        let series = device
            .series
            .as_ref()
            .map(|series| Ok::<_, String>((series, pulley(&series.pulley)?)));
        let series = series.transpose()?;
        let rod = if setting.rod.is_empty() {
            &device.rod
        } else {
            &setting.rod
        };
        let share = match device.only {
            Holds::All => arm.share(),
            Holds::Messenger => 1.0,
            Holds::Contact => 0.0,
        };
        let below = second
            .as_ref()
            .map_or(0.0, |(_, arm)| (1.0 - share) * arm.share());
        let brackets = if input.pole.is_empty() {
            None
        } else {
            device.brackets_for(&input.pole)
        };
        Ok(Self {
            device,
            setting,
            input,
            structure: Structure::new(input.turn),
            pulley: large,
            series,
            brackets,
            table,
            lever,
            second,
            arm,
            rod: (rod, devices.lengths.get(rod).copied().unwrap_or(table.rod)),
            b: 0.0,
            s: 0.0,
            height: 0.0,
            stack,
            mass: 0.0,
            shares: [share, below, 1.0 - share - below],
            fixed: [DVec3::ZERO; 2],
            moving: [DVec3::ZERO; 2],
            radii: [0.0; 2],
            pulls: [DVec3::X; 2],
        })
    }

    /// Where it is by the table. What the wires have stretched for good brings the pulley nearer to the pole, and the weights down four
    /// times as far; a longer rod ends lower on the same rope.
    fn read_table(&mut self, out: &mut Tensioned) {
        let input = self.input;
        let ([b, s], inside) = self.table.look_up(input.temperature, input.distance);
        if !inside {
            let name = &self.table.name;
            out.warnings.push(format!(
                "temperature or distance outside table {name}, taken from its edge"
            ));
        }
        self.b = b - input.elongation;
        self.height = if input.height > 0.0 {
            input.height
        } else {
            self.table.height
        } + input.shift;
        self.s =
            s - 4.0 * input.elongation - (self.rod.1 - self.table.rod) + (self.height - self.table.height);
    }

    /// The weights which hang, without those which are gone from the top.
    fn weigh(&mut self, out: &mut Tensioned) {
        let mass = |stack: &[&Weight]| stack.iter().map(|weight| weight.mass).sum::<f64>();
        let full = mass(&self.stack);
        self.stack
            .truncate(self.stack.len().saturating_sub(self.input.missing as usize));
        self.mass = mass(&self.stack);
        out.weights = self.stack.len();
        out.stack_height = self.stack.iter().map(|weight| weight.height).sum();
        out.tension = 4.0 * self.mass * self.input.gravity;
        out.nominal_tension = 4.0 * full * self.input.gravity;
    }

    /// With less tension than in the table the line is shorter: by its elastic stretch, and as its messenger hangs lower. The droppers
    /// hold the contact wires under the messenger, so both carry what hangs lower: with f0 = w a^2 / 8 Hm0 the messenger hangs by
    /// f0 (Hm0 + Hc) / (Hm + Hc) and the contact wires by f0 (Hm0 - Hm) / (Hm + Hc), which is 8 f^2 / 3 a more length for each span.
    fn shorten(&mut self, out: &mut Tensioned) {
        let input = self.input;
        let length = input.distance.max(0.0);
        let lost = out.nominal_tension - out.tension;
        let [first, second, wires] = self.shares;
        let full = out.nominal_tension * (first + second);
        let (messenger, contact) = (out.tension * (first + second), out.tension * wires);
        let mut sags = [0.0; 2];
        if input.load > 0.0 && input.span > 0.0 && full > 0.0 && messenger + contact > 0.0 {
            let sag = input.load * input.span * input.span / (8.0 * full);
            let upper = sag * (full + contact) / (messenger + contact);
            let lower = sag * (full - messenger) / (messenger + contact);
            let each = length / input.span * 8.0 / (3.0 * input.span);
            sags = [each * (upper * upper - sag * sag), each * lower * lower];
        }
        let shift = |part: f64, stiffness: f64, sag: f64| {
            let elastic = if stiffness > 0.0 {
                part * lost * length / stiffness
            } else {
                0.0
            };
            part * (elastic + sag)
        };
        // of two messengers in series each has half of the stiffness
        let own = input.stiffness[0] * if self.second.is_some() { 0.5 } else { 1.0 };
        out.shortening = shift(first, own, sags[0])
            + if self.second.is_some() {
                shift(second, own, sags[0])
            } else {
                0.0
            }
            + shift(wires, input.stiffness[1], sags[1]);
        self.b += out.shortening;
        self.s += 4.0 * out.shortening;
    }

    /// The weights don't go lower than the ground, and on a tube not lower than where their ring comes to its end: then the rope holds
    /// the pulley away from the pole, and nothing pulls the line.
    fn rest(&mut self, out: &mut Tensioned) {
        let (input, device) = (self.input, self.device);
        let guide = device.guide.as_ref().zip(device.ring.as_ref());
        let guide = guide.filter(|_| !input.old_guide && self.brackets.is_some());
        out.lowest = guide.map_or(input.ground, |(guide, ring)| {
            let ring = if ring.at < 0.0 {
                out.stack_height
            } else {
                ring.at.min(out.stack_height)
            };
            input.ground.max(guide.bottom - ring)
        });
        if self.s < out.lowest {
            self.b += (out.lowest - self.s) / 4.0;
            self.s = out.lowest;
            (out.grounded, out.tension) = (true, 0.0);
            let on = if out.lowest > input.ground {
                "bottom of the guide"
            } else {
                "ground"
            };
            out.warnings.push(format!(
                "the weights rest on the {on}: the network has no tension from the device"
            ));
        }
    }

    pub(super) fn front(&self, role: &str, part: &str, at: DVec3, upside: bool, out: &mut Tensioned) {
        place_front(role, part, at, upside, out);
    }

    pub(super) fn back(&self, role: &str, part: &str, at: DVec3, upside: bool, out: &mut Tensioned) {
        if let Some(brackets) = self.brackets {
            place_back(
                (&format!("{role}.back"), part),
                at,
                upside,
                brackets.bolt,
                self.input,
                out,
            );
        }
    }

    /// The fixed pulley on its two brackets. The device goes from its joint to the wires.
    fn mount(&mut self, out: &mut Tensioned) {
        let [top, bottom, rise] = self.device.pivot;
        let joint = self.height - rise;
        if let Some(brackets) = self.brackets {
            let drop = brackets.hole[1];
            for (role, upside, z) in [
                ("bracket_top", false, joint + top + drop),
                ("bracket_bottom", true, joint - bottom - drop),
            ] {
                let at = DVec3::Z * z;
                self.front(role, &brackets.top[0], at, upside, out);
                self.back(role, &brackets.top[1], at, upside, out);
            }
            self.structure.turn(&mut out.parts);
        }
        let hole = self.brackets.map_or(0.0, |brackets| brackets.hole[0]);
        let pivot = self.structure.at(DVec3::new(hole, 0.0, joint));
        out.hinges.push(Hinge {
            group: "*".to_owned(),
            at: pivot,
        });
        self.fixed[0] =
            place_chain(&self.device.chains.mount, "mount", pivot, DVec3::X, out) + DVec3::Z * rise;
    }

    /// The arms which catch the pulley are stretched once nothing pulls it.
    fn hang_straight(&mut self) {
        let from = self.fixed[0].x;
        match (self.series, &self.device.safety_series, &self.device.safety) {
            (Some((series, _)), Some(safety), _) => {
                self.b =
                    from + series.spacing + safety.bar.1 + 2.0 * safety.length * STRAIGHT + series.spacing;
            }
            (None, _, Some(safety)) => self.b = from + 2.0 * safety.length * STRAIGHT,
            _ => {}
        }
    }

    fn axles(&mut self, out: &mut Tensioned) {
        let spacing = self.series.map_or(0.0, |(series, _)| series.spacing);
        self.fixed[1] = self.fixed[0] + DVec3::X * spacing;
        self.moving = [self.b - spacing, self.b].map(|x| DVec3::new(x, 0.0, self.height));
        let radius = |pulley: &Pulley| 0.5 * pulley.diameter + 0.5 * self.device.rope_diameter;
        let small = self.series.map_or(self.pulley, |(_, small)| small);
        self.radii = [radius(self.pulley), radius(small)];
        if self.moving[0].x - self.fixed[1].x < 2.0 * self.radii[1] {
            out.warn_once("the pulleys overlap: the network pulled the moving one to the structure");
        }
    }

    /// The sheaves, turned by the rope which went over them since +10 °C: when the moving pulley goes a way, over the first it is as much,
    /// then twice, three and four times.
    fn pulleys(&self, out: &mut Tensioned) {
        let table = self.table;
        let known = table.formula || !(table.temperatures.is_empty() || table.distances.is_empty());
        let usual = if known {
            table.look_up(10.0, self.input.distance).0[0]
        } else {
            self.b
        };
        let travel = self.b - usual;
        let [radius, small] = self.radii;
        let mut spun = |role: &str, part: &str, at: DVec3, angle: f64| {
            let (c, s) = (cos(angle), sin(angle));
            let mut placed = placed(role, part, at);
            turn_to(
                &mut placed,
                DVec3::new(c, 0.0, -s),
                DVec3::Y,
                DVec3::new(s, 0.0, c),
            );
            out.parts.push(placed);
        };
        let ([fixed, before], [moving, last]) = (self.fixed, self.moving);
        let Some((series, little)) = self.series else {
            let twin = self.pulley.grooves >= 2;
            let turns = [
                1.0,
                2.0,
                if twin { 3.0 } else { 1.0 },
                if twin { 4.0 } else { 2.0 },
            ];
            let [a, b, c, d] = turns.map(|times| times * travel / radius);
            spun("pulley_fixed", &self.pulley.name, fixed, b);
            spun("pulley_moving", &self.pulley.name, moving, a);
            if twin && !self.pulley.sheave.is_empty() {
                spun("sheave_fixed", &self.pulley.sheave, fixed, d);
                spun("sheave_moving", &self.pulley.sheave, moving, c);
            }
            out.turns = [[b, d], [a, c]];
            return;
        };
        let (a, b) = (travel / small, 2.0 * travel / small);
        let (c, d) = (3.0 * travel / radius, 4.0 * travel / radius);
        spun("pulley_fixed", &self.pulley.name, fixed, d);
        spun("pulley_fixed_small", &little.name, before, b);
        spun("pulley_moving", &little.name, moving, a);
        spun("pulley_moving_big", &self.pulley.name, last, c);
        out.turns = [[b, d], [a, c]];
        if let Some(name) = series.holder.strip_prefix('~') {
            let end = fixed + DVec3::X * series.dead_end;
            out.parts.push(placed_along("holder_fixed", name, end, -DVec3::X));
        } else if !series.holder.is_empty() {
            out.parts
                .push(placed_along("holder_fixed", &series.holder, fixed, DVec3::X));
        }
    }

    fn target(&self, which: usize) -> Option<DVec3> {
        self.input.aim.map(|aim| aim[which])
    }

    /// The axes of the levers where they are pulled now.
    fn set_levers(&mut self) {
        let length = |links: &[super::Link]| links.iter().map(|link| link.length).sum::<f64>();
        let [pull, below] = self.pulls;
        self.arm
            .pull(self.moving[0] + pull * length(&self.device.chains.holder), pull);
        let from = self.arm.point(self.arm.holes[1]);
        if let Some((_, arm)) = &mut self.second {
            arm.pull(from + below * length(&self.device.chains.cascade), below);
        }
    }

    /// A lever on its pin stands square to the resultant of its chains, and the holder goes along this. The holes depend on the tilt and
    /// the tilt on the ways from the holes: some rounds are enough, as the wires go far.
    fn aim_levers(&mut self, out: &mut Tensioned) {
        let [first, second, _] = self.shares;
        out.tensions[0] = out.tension * (first + second);
        out.tensions[1] = out.tension - out.tensions[0];
        self.set_levers();
        if self.input.aim.is_some() {
            for round in 0..6 {
                let before = self.pulls[0];
                if !self.pull_levers() || (round > 0 && (self.pulls[0] - before).length() < 1e-6) {
                    break;
                }
            }
        }
        if self.input.messenger_only {
            // nothing pulls the lower hole: the one of the messenger goes towards the wires
            let arm = &mut self.arm;
            let turn = if arm.sign * (arm.holes[0][0] - arm.axis[0]) >= 0.0 {
                1.0
            } else {
                -1.0
            };
            let (c, s) = (cos(FRAC_PI_4), sin(FRAC_PI_4) * turn);
            (arm.upward, arm.across) = (arm.upward * c + arm.across * s, arm.across * c - arm.upward * s);
        }
        out.lever_tilt = atan2(-self.pulls[0].z, self.pulls[0].x);
    }

    fn pull_levers(&mut self) -> bool {
        let [rope, wires] = [0, 1].map(|which| self.target(which));
        let upper = aim(self.arm.point(self.arm.holes[0]), rope).0;
        let below = if let Some((_, arm)) = &self.second {
            let [messenger, contact] = arm.holes.map(|hole| arm.point(hole));
            let share = arm.share();
            let way = aim(messenger, rope).0 * share + aim(contact, wires).0 * (1.0 - share);
            self.pulls[1] = flat_pull(way).unwrap_or(self.pulls[1]);
            self.pulls[1]
        } else {
            aim(self.arm.point(self.arm.holes[1]), wires).0
        };
        let share = self.shares[0];
        let Some(pull) = flat_pull(upper * share + below * (1.0 - share)) else {
            return false;
        };
        self.pulls[0] = pull;
        self.set_levers();
        true
    }

    fn holder(&self, out: &mut Tensioned) {
        let from = out.parts.len();
        place_chain(
            &self.device.chains.holder,
            "holder",
            self.moving[0],
            self.pulls[0],
            out,
        );
        if self.series.is_some() {
            // the other way round than the holder of the fixed ones
            out.parts[from..].iter_mut().for_each(turn_half);
        }
    }

    /// The arms from the axes of both pulleys to a screw below, or to a bar; turned, above.
    fn safety(&self, out: &mut Tensioned) {
        let safety = if self.series.is_some() {
            &self.device.safety_series
        } else {
            &self.device.safety
        };
        let Some(Safety { arms, length, bar }) = safety else {
            return;
        };
        let (fixed, moving) = (self.fixed[1], self.moving[0]);
        let gap = if self.series.is_some() { bar.1 } else { 0.0 };
        let offset = 0.5 * ((moving.x - fixed.x) - gap);
        if offset.abs() >= *length {
            out.warn_once("the pulleys are further apart than the safety arms reach");
            return;
        }
        let drop = (length * length - offset * offset).sqrt();
        let z = self.height + if self.input.safety_up { drop } else { -drop };
        for (role, side) in [("safety_a", -1.0), ("safety_b", 1.0)] {
            let aside = DVec3::Y * (side * self.device.safety_offset);
            let (a, b) = (fixed + aside, moving + aside);
            // the screw two arms have in common is in the plane of the device, the bar follows the fixed pulleys
            let own = if self.series.is_some() { a.y } else { aside.y };
            let (low_a, low_b) = (DVec3::new(a.x + offset, own, z), DVec3::new(b.x - offset, b.y, z));
            out.parts
                .push(placed_along(&format!("{role}.fixed"), &arms[0], a, low_a - a));
            out.parts
                .push(placed_along(&format!("{role}.moving"), &arms[1], b, low_b - b));
            if self.series.is_some() && !bar.0.is_empty() {
                out.parts
                    .push(placed_along(&format!("{role}.bar"), &bar.0, low_a, low_b - low_a));
            }
        }
    }

    fn levers(&self, out: &mut Tensioned) {
        if let Some(lever) = self.lever {
            self.arm.place("lever", &lever.name, out);
        }
        if let Some((lever, arm)) = &self.second {
            let from = self.arm.point(self.arm.holes[1]);
            place_chain(&self.device.chains.cascade, "cascade", from, self.pulls[1], out);
            arm.place("lever2", &lever.name, out);
        }
    }

    fn way(from: DVec3, target: Option<DVec3>, out: &mut Tensioned) -> DVec3 {
        let (way, behind) = aim(from, target);
        if behind {
            out.warn_once(BEHIND);
        }
        way
    }

    /// An end clamp. Returns where the wire begins behind it.
    fn clamp(&self, role: &str, at: DVec3, way: DVec3, out: &mut Tensioned) -> DVec3 {
        let clamp = self.device.messenger_clamp(self.setting);
        if clamp.name.is_empty() {
            return at;
        }
        out.parts.push(placed_along(role, &clamp.name, at, way));
        at + way * clamp.length
    }

    fn messengers(&self, out: &mut Tensioned) {
        let (input, device, chains) = (self.input, self.device, &self.device.chains);
        let rope = self.target(0);
        let lower = rope.map(|rope| rope - DVec3::Z * input.messenger_stack);
        let start = self.arm.point(self.arm.holes[0]);
        let twins = device.only == Holds::Messenger && input.messengers >= 2;
        if twins && !device.messenger_equalizer.link.name.is_empty() {
            // two of one device, one over the other
            let equalizer = &device.messenger_equalizer;
            let way = Self::way(start, rope, out);
            let end = place_chain(&chains.messenger, "messenger", start, way, out);
            let across = up_from(way);
            let mut placed = placed_along("messenger_equalizer", &equalizer.link.name, end, way);
            if !equalizer.along_z {
                turn_to(&mut placed, -way, across, (-way).cross(across));
            }
            out.parts.push(placed);
            let starts = spread(end + way * equalizer.link.length, across, 2, equalizer.spread);
            let mut ends = [DVec3::ZERO; 2];
            for (index, start) in starts.into_iter().enumerate() {
                let own = Self::way(start, if index == 1 { rope } else { lower }, out);
                let role = format!("messenger_each.{}", index + 1);
                let at = place_chain(&chains.messenger_each, &role, start, own, out);
                ends[index] = self.clamp(&format!("messenger_clamp.{}", index + 1), at, own, out);
            }
            (out.messenger2_end, out.messenger_end) = (Some(ends[0]), Some(ends[1]));
        } else if device.only != Holds::Contact {
            let old = input.old[0] && self.second.is_none() && !chains.messenger_old.is_empty();
            let links = if old {
                &chains.messenger_old
            } else {
                &chains.messenger
            };
            let way = Self::way(start, rope, out);
            let end = place_chain(links, "messenger", start, way, out);
            out.messenger_end = Some(self.clamp("messenger_clamp", end, way, out));
        }
        if let Some((_, arm)) = &self.second {
            let start = arm.point(arm.holes[0]);
            let way = Self::way(start, lower, out);
            let end = place_chain(&chains.messenger2, "messenger2", start, way, out);
            out.messenger2_end = Some(self.clamp("messenger2_clamp", end, way, out));
        }
    }

    fn contacts(&self, out: &mut Tensioned) {
        let (input, chains) = (self.input, &self.device.chains);
        let from = out.parts.len();
        let arm = self.second.as_ref().map_or(&self.arm, |(_, arm)| arm);
        let start = arm.point(arm.holes[1]);
        let way = Self::way(start, self.target(1), out);
        let old = input.old[1] && self.second.is_none() && !chains.contact_old.is_empty();
        let mut end = place_chain(
            if old { &chains.contact_old } else { &chains.contact },
            "contact",
            start,
            way,
            out,
        );
        let equalizer = &self.device.equalizer;
        let mut starts = vec![end];
        if input.contacts >= 2 && !equalizer.link.name.is_empty() {
            out.parts
                .push(placed_along("equalizer", &equalizer.link.name, end, way));
            end += way * equalizer.link.length;
            starts = spread(
                end,
                unit(DVec3::new(-way.y, way.x, 0.0)),
                input.contacts,
                equalizer.spread,
            );
        }
        let clamp = self.device.contact_clamp(input.old_fittings);
        for (index, mut at) in starts.into_iter().enumerate() {
            if !clamp.name.is_empty() {
                out.parts.push(placed_along(
                    &format!("contact_clamp.{}", index + 1),
                    &clamp.name,
                    at,
                    way,
                ));
                at += way * clamp.length;
            }
            out.contact_ends.push(at);
        }
        if input.messenger_only {
            out.parts.truncate(from);
        }
    }
}

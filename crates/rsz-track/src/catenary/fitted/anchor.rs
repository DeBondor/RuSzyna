// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! The tensioning devices of a scenery: where each stands, what its wires and its weights are, and where its chains aim.

use std::borrow::Cow;
use std::f64::consts::PI;

use rsz_core::glam::{DMat4, DVec3};
use rsz_core::math::{atan2, cos, sin};

use super::super::cantilever::{Placed, Pole};
use super::super::entry::{Condition, Wreck};
use super::super::look::{Detail, wire_look};
use super::super::poles::guys;
use super::super::scene::{Catenary, Moored, Strung};
use super::super::solid::{Builder, Material};
use super::super::span::{Element, plan};
use super::super::support::Parts;
use super::super::tension::{Device, Ends, Tension};
use super::super::tensioner::{Depth, DeviceCard, Input, Tensioned, solve, with_eyes};
use super::fallen::{Stub, take_down, turn_about};
use super::{Asked, Fitted, Frame, ScenePart, group, skins};

/// The clamp under a beam without its eye, which is left of a looted one.
const BARE_CLAMP: &str = "4590-03";
/// The leg of a portal is two channels, and the brackets hold on to the flange of one: of a narrow one and of a wide one, metres.
const FLANGES: [f64; 2] = [0.075, 0.085];
/// The ropes turn by so much from point to point where they are drawn from farther away, radians.
const COARSE: f64 = 0.4;

/// The wires which are drawn end where the clamps were at the temperature the scenery began with. In the heat these go away from there.
const GAP: f64 = 0.002;

/// What an anchor stands on.
#[derive(Clone, Debug)]
pub(in super::super) struct Stand {
    /// The type of the pole.
    pub kind: String,
    /// Its axis at the rail head.
    pub foot: DVec3,
    /// The level way of the bracket on it, or of the beam of the portal. Zero: the pole is of the anchor itself.
    pub arm: DVec3,
    /// It leans that way, radians.
    pub lean: f64,
    /// It stands so much higher, metres.
    pub lift: f64,
    /// It is the leg of a portal.
    pub leg: bool,
    /// The suspension whose pole it is.
    pub on: Option<usize>,
}

impl Stand {
    /// The pole is of the anchor itself.
    pub fn is_own(&self) -> bool {
        !self.leg && self.on.is_none()
    }
}

/// An anchor being put together.
pub(in super::super) struct Anchoring<'a> {
    line: &'a Catenary,
    parts: &'a Parts,
    anchor: &'a Moored,
    stand: Stand,
    pole: Cow<'a, Pole>,
    device: &'a DeviceCard,
    input: Input,
    wreck: Option<Wreck>,
    /// The level way of the wires.
    along: DVec3,
    /// From the axis of the pole to its face.
    face: f64,
    frame: Frame,
    /// The turn of the pole which leans.
    tilt: DMat4,
    /// Half the thickness of the messenger and of a contact wire.
    radii: [f64; 2],
}

/// The level run from the axis of a pole to its bracket, at least 10 cm long.
fn arm_of(stand: &Stand) -> Option<DVec3> {
    let reach = (stand.arm.x * stand.arm.x + stand.arm.z * stand.arm.z).sqrt();
    (reach > 0.1).then(|| stand.arm.with_y(0.0) / reach)
}

impl<'a> Anchoring<'a> {
    /// None where nothing at all is left of it. Otherwise why it can't be put together.
    pub fn new(
        line: &'a Catenary,
        parts: &'a Parts,
        anchor: &'a Moored,
        stand: Stand,
        temperature: f64,
    ) -> Result<Option<Self>, String> {
        let entry = &anchor.entry;
        let chain = anchor.chain.map(|(chain, start)| (&line.chains[chain], start));
        let condition = chain.map(|(chain, _)| chain.entry.condition).unwrap_or_default();
        let wreck = line.wreck(anchor);
        if line.is_cleared(anchor) {
            return Ok(None);
        }
        let (catalogue, devices) = (&parts.catalogue, &parts.devices);
        let device = devices.device(&entry.device);
        let mut device = device.ok_or_else(|| {
            format!(
                "uses device \"{}\" which isn't in traction_tensioners.txt",
                entry.device
            )
        })?;
        let pole = catalogue.poles.get(&stand.kind);
        let pole = pole.ok_or_else(|| {
            format!(
                "uses pole \"{}\" which isn't in the supports catalogue",
                stand.kind
            )
        })?;
        let pole = match stand.lift {
            0.0 => Cow::Borrowed(pole),
            lift => Cow::Owned(pole.clone().lifted(lift)),
        };
        let mut input = Input::default();
        let beam = device.fixed && stand.on.is_some() && !pole.drop.is_empty();
        let mut radii = [0.0070, 0.0060];
        let kind = chain
            .map(|(chain, _)| &chain.entry.kind)
            .filter(|kind| !kind.is_empty());
        if let Some(net) = line.types.find(kind.unwrap_or(&entry.kind)) {
            input.code = devices.code_for(&net.symbol, net.code);
            input.contacts = net.contacts as u32;
            input.messengers = net.messengers as u32;
            input.messenger_stack = net.stack;
            let stiff = |count: usize, area: f64, modulus: f64| count as f64 * area * modulus * 0.1;
            input.stiffness = [
                stiff(net.messengers, net.messenger.area, net.messenger.modulus),
                stiff(net.contacts, net.contact.area, net.contact.modulus),
            ];
            let mass = net.messengers as f64 * net.messenger.mass + net.contacts as f64 * net.contact.mass;
            input.load = mass * input.gravity;
            for (radius, wire) in radii.iter_mut().zip([&net.messenger, &net.contact]) {
                if wire.diameter > 0.0 {
                    *radius = 0.5 * wire.diameter;
                }
            }
            if device.setting(input.code).is_none() {
                device = devices
                    .for_type(device, &entry.device, input.code)
                    .unwrap_or(device);
                // with what it has for another type it stands at least
                if let Some(first) = device
                    .settings
                    .first()
                    .filter(|_| device.setting(input.code).is_none())
                {
                    input.code = first.code;
                }
            }
        }
        input.beam = beam.then_some(0.0);
        input.temperature = temperature;
        input.distance = entry.distance;
        input.elongation = entry.elongation;
        input.missing = entry.missing;
        input.ground = entry.ground;
        input.height = entry.height;
        input.rope_height = entry.rope_height;
        input.shift = entry.shift;
        input.pole.clone_from(&stand.kind);
        input.colours.clone_from(&entry.colours);
        input.old_guide = entry.old_guide;
        input.safety_up = entry.safety_up;
        let usual = || devices.table(&device.table).map_or(6.7, |table| table.height);
        let rollers = if entry.height > 0.0 { entry.height } else { usual() } + entry.shift;
        let mast = catalogue.masts.get(&stand.kind).filter(|_| stand.leg);
        let broad = pole.width > 0.0;
        input.depth = if stand.leg {
            let channel = mast.map_or(pole.width, |mast| mast.width);
            Depth::even(FLANGES[usize::from(channel >= 0.235)])
        } else if broad {
            Depth::even(pole.width)
        } else {
            let taper = (pole.depth_base - pole.depth_top) / pole.length;
            Depth {
                at: [pole.depth_top + taper * pole.top, taper],
                top: pole.top,
                half: Some(rollers),
            }
        };
        if let Some((chain, start)) = chain {
            input.old_fittings = chain.entry.state == 1;
            if let Some(distance) = line.way_to_middle(chain, start, stand.foot) {
                input.distance = distance;
            }
            if let Some(span) = line.mean_span(chain) {
                input.span = span;
            }
        }
        input.old = match &*entry.insulators {
            "" => [input.old_fittings; 2],
            old => ["messenger", "contact"].map(|wire| old == "old" || old == wire),
        };
        let between = mast.map(|mast| mast.length).filter(|length| *length > 0.0);
        let face = match between {
            _ if beam => 0.0,
            Some(length) => 0.5 * length,
            None if broad => 0.5 * pole.width,
            None => 0.5 * pole.depth(rollers),
        };
        let mut job = Self {
            line,
            parts,
            anchor,
            pole,
            device,
            input,
            wreck,
            along: DVec3::X,
            face,
            frame: Frame::turned(stand.foot, 0.0),
            tilt: DMat4::IDENTITY,
            radii,
            stand,
        };
        job.turn_to_wires()?;
        job.aim(chain);
        // without the pull of the wires it hangs stretched
        job.input.messenger_only = condition == Condition::MessengerOnly;
        job.input.slack = match wreck {
            Some(Wreck::Whole | Wreck::Cut) => true,
            Some(Wreck::Construction) => condition != Condition::MessengerOnly,
            _ => false,
        };
        Ok(Some(job))
    }

    /// The device is on the face of the pole, whose axis along the track is square to its bracket, and looks to the last support.
    fn turn_to_wires(&mut self) -> Result<(), String> {
        let (foot, toward) = (self.stand.foot, self.anchor.entry.toward);
        let run = (toward - foot).with_y(0.0);
        let distance = run.length();
        if distance < 1.0 {
            return Err("has its \"toward\" point less than 1 m from the pole".to_owned());
        }
        let mut along = run / distance;
        let mut axis = along;
        let arm = arm_of(&self.stand);
        if let Some(arm) = arm {
            axis = DVec3::new(-arm.z, 0.0, arm.x);
            if axis.dot(along) < 0.0 {
                axis = -axis;
            }
        }
        let origin = foot + axis * self.face;
        let run = (toward - origin).with_y(0.0);
        if run.length() > 0.5 {
            along = run.normalize();
        }
        self.along = along;
        self.frame = Frame::turned(origin, atan2(along.z, -along.x));
        if self.stand.lean != 0.0
            && let Some(arm) = arm
        {
            let about = DVec3::new(arm.z, 0.0, -arm.x);
            let turn = turn_about(about, sin(self.stand.lean), cos(self.stand.lean));
            self.tilt =
                DMat4::from_translation(foot) * DMat4::from_mat3(turn) * DMat4::from_translation(-foot);
        }
        if self.input.beam.is_none() {
            let way = |axis_of: DVec3| self.tilt.transform_vector3(axis_of);
            self.input.turn = atan2(axis.dot(way(self.frame.out())), axis.dot(way(self.frame.along())));
        }
        Ok(())
    }

    /// The chains aim at the last support. A messenger which ends before the contact wires goes there from the one before.
    fn aim(&mut self, chain: Option<(&Strung, bool)>) {
        let Some((chain, start)) = chain else { return };
        let end = usize::from(!start);
        let names = &chain.entry.suspensions;
        let early = self.anchor.entry.head.name == chain.entry.anchors[end]
            && self.line.messenger_ends_early(chain, end);
        let skipped = usize::from(early);
        let name = if start {
            names.get(skipped)
        } else {
            names.iter().nth_back(skipped)
        };
        let held = name.and_then(|name| self.line.suspension(chain.file, name));
        let Some((at, rope)) = held.and_then(|held| held.entry.at.zip(held.entry.rope)) else {
            return;
        };
        self.input.aim = Some([rope, at].map(|at| self.to_local(at)));
    }

    fn to_local(&self, at: DVec3) -> DVec3 {
        self.frame.to_local(self.tilt.inverse().transform_point3(at))
    }

    fn to_scene(&self, at: DVec3) -> DVec3 {
        self.tilt.transform_point3(self.frame.to_scene(at))
    }

    /// Works the device out. Why not, when it can't be.
    pub fn solve(&self) -> Result<Tensioned, String> {
        let (good, made) = solve(&self.parts.devices, self.device, &self.input);
        if good {
            Ok(made)
        } else {
            Err(format!("can't be assembled: {}", made.warnings.join("; ")))
        }
    }

    /// As the wires and the calculation of the line want it. `other` has what this device doesn't know.
    pub fn moored(&self, made: &Tensioned, other: Device) -> Device {
        let fixed = self.device.fixed;
        let contacts = &made.contact_ends;
        let contact = (!contacts.is_empty())
            .then(|| contacts.iter().map(|end| self.to_scene(*end)).sum::<DVec3>() / contacts.len() as f64);
        let messenger = made.messenger_end.map(|end| self.to_scene(end));
        let second = made.messenger2_end.filter(|_| self.input.messengers >= 2);
        let hinge = made.hinges.iter().find(|hinge| hinge.group == "messenger");
        let share = if made.nominal_tension > 0.0 {
            made.tension / made.nominal_tension
        } else {
            1.0
        };
        Device {
            tension: Tension {
                fixed,
                height: made.height,
                pulley: made.b,
                weights_at: made.s,
                weights: made.weights as u32,
                stack: made.stack_height,
                share: if fixed { 1.0 } else { share },
                shortening: made.shortening,
                grounded: made.grounded,
            },
            foot: self.stand.foot,
            toward: self.along,
            face: self.face,
            rope_height: hinge.map_or(other.rope_height, |hinge| hinge.at.z),
            holds: [messenger.is_some(), contact.is_some()],
            ends: Ends {
                contact: contact.unwrap_or(other.ends.contact),
                messenger: messenger.unwrap_or(other.ends.messenger),
                second: second.map(|end| self.to_scene(end)),
            },
        }
    }

    fn model(&self, part: &str) -> String {
        let catalogue = &self.parts.catalogue;
        let model = catalogue
            .parts
            .get(part)
            .map(|part| &*part.model)
            .filter(|model| !model.is_empty());
        format!("{}{}", catalogue.models, model.unwrap_or(part))
    }

    /// Its own pole with the foundation: the broad side to the wires, and to the side of them it stands on.
    fn own_pole(&self, out: &mut Fitted) {
        let (entry, pole) = (&self.anchor.entry, &self.pole);
        let mut side = DVec3::new(self.along.z, 0.0, -self.along.x);
        if (self.stand.foot - entry.toward).dot(side) < 0.0 {
            side = -side;
        }
        let mut placed = Placed::new("pole", "", [0.0; 3]);
        let angle = pole.turn * PI / 180.0;
        let (c, s) = (cos(angle), sin(angle));
        placed.rotation = [c, -s, 0.0, s, c, 0.0, 0.0, 0.0, 1.0];
        let base = self.stand.foot + DVec3::Y * pole.lift;
        let mut put = |model: String, skin: String, lift: f64| {
            let at =
                DMat4::from_translation(base + DVec3::Y * lift) * placed.in_scenery(atan2(side.x, side.z));
            out.parts.push(ScenePart { model, skin, at });
        };
        put(pole.model.clone(), pole.skin.clone(), 0.0);
        if pole.foundation.is_empty() {
            return;
        }
        if pole.foundation_skin.is_empty() {
            put(pole.foundation.clone(), String::new(), 0.0);
        } else {
            let [model, skin] = entry.foundation;
            put(
                skins::variant(&pole.foundation, model, true),
                skins::variant(&pole.foundation_skin, skin, false),
                entry.foundation_lift,
            );
        }
    }

    /// Lengthens the wires to where the clamps are at another temperature than the line was made for.
    fn reach_wires(&self, made: &Tensioned, asked: &Asked<'_>, builder: &mut Builder) {
        let Some((chain, _)) = self.anchor.chain else {
            return;
        };
        let Some((before, net)) = self
            .anchor
            .device
            .zip(self.line.types.find(&self.line.chains[chain].entry.kind))
        else {
            return;
        };
        let now = self.moored(made, before).ends;
        let ropes = made.messenger_end.iter().map(|end| (end, Element::Messenger));
        let wires = made.contact_ends.iter().map(|end| (end, Element::Contact));
        for (end, element) in ropes.chain(wires) {
            let run = match element {
                Element::Contact => now.contact - before.ends.contact,
                _ => now.messenger - before.ends.messenger,
            };
            // towards the line the wire only goes on through the clamp
            if run.dot(self.along) > -GAP {
                continue;
            }
            let (material, radius) = wire_look(net, element, self.line.metal(chain));
            let end = self.to_scene(*end);
            builder.tube(material, end - run, end, radius, asked.detail.sides(8, 4, 3));
        }
    }

    fn draw(&self, mut made: Tensioned, asked: &Asked<'_>, out: &mut Fitted) {
        let entry = &self.anchor.entry;
        let stubs: Vec<Stub> = self.wreck.map_or_else(Vec::new, |wreck| {
            let key = format!(
                "{}@{} {}",
                entry.head.name,
                (entry.pole.at.x * 10.0).floor(),
                (entry.pole.at.z * 10.0).floor()
            );
            take_down(
                &mut made,
                &self.parts.devices,
                entry,
                wreck,
                &self.input,
                (&key, self.radii),
            )
        });
        let steel = Material::steel_rope(&entry.skin);
        let mut builder = Builder::new(asked.origin);
        for (rope, role) in [(&made.rope, ""), (&made.rope2, "contact_device.")] {
            let (mut points, eyes) = if self.wreck.is_none() {
                with_eyes(rope, self.device, role)
            } else {
                (rope.clone(), Vec::new())
            };
            if asked.detail != Detail::Near {
                points = thinned(&points);
            }
            made.parts.extend(eyes);
            points.iter_mut().for_each(|point| *point = self.to_scene(*point));
            builder.rope(
                steel,
                &points,
                0.5 * self.device.rope_diameter,
                asked.detail.sides(8, 3, 3),
            );
        }
        if self.wreck.is_none() {
            self.reach_wires(&made, asked, &mut builder);
        }
        for (ends, radius) in stubs {
            builder.rope(
                steel,
                &ends.map(|end| self.to_scene(end)),
                radius,
                asked.detail.sides(6, 3, 3),
            );
        }
        out.shapes.extend(builder.finish());
        let fittings = skins::fittings(&entry.skin);
        out.parts.extend(made.parts.iter().map(|placed| {
            let on_beam = placed.role == "bracket_beam";
            let bare = on_beam && self.wreck == Some(Wreck::Looted);
            let skin = match self.stand.on.filter(|_| on_beam) {
                Some(on) => skins::of_beam(self.line, on),
                None => fittings.to_owned(),
            };
            let model = self.model(if bare { BARE_CLAMP } else { &placed.part });
            ScenePart {
                model,
                skin,
                at: self.tilt * self.frame.place(placed),
            }
        }));
    }
}

/// A line with fewer points, where it turns little from one to the next.
fn thinned(points: &[DVec3]) -> Vec<DVec3> {
    let mut left: Vec<DVec3> = Vec::new();
    for (index, point) in points.iter().enumerate() {
        let turn = left
            .last()
            .zip(points.get(index + 1))
            .map(|(last, next)| (*point - *last).angle_between(*next - *point));
        if turn.is_none_or(|turn| turn > COARSE) {
            left.push(*point);
        }
    }
    left
}

impl Catenary {
    /// Metres along a chain from where it is held fast in the middle, and on to the pole of the anchor at one end of it.
    fn way_to_middle(&self, chain: &Strung, start: bool, foot: DVec3) -> Option<f64> {
        let names = &chain.entry.suspensions;
        let middle = names
            .iter()
            .position(|name| !name.is_empty() && *name == chain.entry.middle)?;
        self.way(chain, middle, if start { 0 } else { names.len() - 1 }, Some(foot))
    }

    /// The mean of its spans between suspensions.
    fn mean_span(&self, chain: &Strung) -> Option<f64> {
        let at = |name: &String| self.suspension(chain.file, name).and_then(|held| held.entry.at);
        let (mut sum, mut spans, mut before) = (0.0, 0, None);
        for here in chain.entry.suspensions.iter().map(at) {
            if let Some((before, here)) = before.zip(here) {
                sum += plan(before, here);
                spans += 1;
            }
            before = here;
        }
        (spans > 0).then(|| sum / f64::from(spans))
    }

    /// The messenger of a chain ends before its contact wires: on the pole of the last suspension, which holds only those, and they go on
    /// to their own anchor.
    fn messenger_ends_early(&self, chain: &Strung, end: usize) -> bool {
        let entry = &chain.entry;
        if entry.suspensions.len() < 2 || entry.contact_anchors[end].is_empty() {
            return false;
        }
        let Some(anchor) = self.anchor(chain.file, &entry.anchors[end]) else {
            return false;
        };
        if !anchor.entry.file.is_empty() {
            return false;
        }
        let name = if end == 0 {
            entry.suspensions.first()
        } else {
            entry.suspensions.last()
        };
        let Some(index) = name.and_then(|name| self.suspension_index(chain.file, name)) else {
            return false;
        };
        let own = &self.suspensions[index].entry;
        if anchor.entry.on == own.head.name {
            return true;
        }
        let Some(pole) = &own.pole else { return false };
        if let Some((portal, _)) = &anchor.entry.portal {
            let over = self.stock().and_then(|stock| stock.portal_of(index));
            return over.is_some_and(|number| self.gantries[number].1.head.name == *portal);
        }
        let other = self
            .suspension(chain.file, &anchor.entry.on)
            .and_then(|held| held.entry.pole.as_ref());
        other.is_some_and(|other| plan(other.at, pole.at) < 0.05)
    }

    /// The device of an anchor put together of its parts; with `own_pole` the pole, too, where that is its own. None when it can't be:
    /// that is for [`Catenary::device_shape`].
    pub fn fitted_anchor(&self, index: usize, asked: &Asked<'_>, own_pole: bool) -> Option<Fitted> {
        let parts = self
            .supports
            .parts()
            .filter(|_| self.shown_stock().is_some() && group::is_near(asked.detail))?;
        let anchor = self.anchors.get(index)?;
        let stand = self.stand(anchor).ok()?;
        let own = stand.is_own();
        let mut fitted = Fitted {
            pole: own,
            ..Fitted::default()
        };
        let Some(job) = Anchoring::new(self, parts, anchor, stand, asked.temperature).ok()? else {
            return Some(fitted);
        };
        let made = job.solve().ok()?;
        if own && own_pole {
            job.own_pole(&mut fitted);
        }
        if own {
            let mut builder = Builder::new(asked.origin);
            guys(
                &mut builder,
                job.stand.foot,
                &anchor.entry.guys,
                &anchor.entry.skin,
                asked.detail,
            );
            fitted.shapes.extend(builder.finish());
        }
        job.draw(made, asked, &mut fitted);
        Some(fitted)
    }
}

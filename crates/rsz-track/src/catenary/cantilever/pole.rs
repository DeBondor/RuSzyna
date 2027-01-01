// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_cantilever.cpp
//! A bracket on its pole: the mounts at the heights of the card, and the bracket between them.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use rsz_core::math::{cos, sin};

use super::build::text_of;
use super::catalog::{Catalogue, Mount, Pole, Scheme};
use super::plane::{Flat, about_x, about_z};
use super::solve::{Input, Overrides, solve_once, with_raises};
use super::{Placed, Solved};

/// What the other brackets of the same pole mean for one: mounts in common, consoles, and how the pole stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Side {
    /// The mounts in common and their height over the rail head, metres.
    pub shared: BTreeMap<&'static str, f64>,
    /// Those which are the half with the nuts on this side.
    pub nuts: BTreeSet<&'static str>,
    /// This one puts the pole.
    pub pole: bool,
    /// The brackets are set apart on consoles, both on one side of the pole.
    pub spread: bool,
    /// The axis of the pole along the track from this bracket, metres.
    pub console_x: f64,
    /// This one puts the consoles.
    pub console_parts: bool,
    /// The pole turned from the plane of the bracket, degrees from X to Y.
    pub turn: f64,
    /// The pole leaning to the track, degrees.
    pub lean: f64,
}

impl Default for Side {
    fn default() -> Self {
        Self {
            shared: BTreeMap::new(),
            nuts: BTreeSet::new(),
            pole: true,
            spread: false,
            console_x: 0.0,
            console_parts: true,
            turn: 0.0,
            lean: 0.0,
        }
    }
}

/// A bracket to be put together on its pole.
#[derive(Clone, Copy, Debug)]
pub struct OnPole<'a> {
    /// The card.
    pub scheme: &'a Scheme,
    /// The pole.
    pub pole: &'a Pole,
    /// Its axis from that of the contact wires, metres.
    pub distance: f64,
    /// The rail head from the contact wires, mostly below zero.
    pub rail_head: f64,
    /// The axis of the messenger.
    pub messenger: Flat,
    /// Other parts.
    pub overrides: &'a Overrides,
    /// The other brackets of the pole.
    pub side: &'a Side,
}

impl OnPole<'_> {
    /// Puts it together. `false` for what can't be; the reason is the last warning.
    pub fn solve(&self, catalogue: &Catalogue) -> (bool, Solved) {
        let registration = catalogue.registrations.get(&self.scheme.registration);
        with_raises(self.scheme, |raise| {
            // the lower mount of the strut goes up with the registration tube
            let mount_strut = self.scheme.mount_strut + (raise - self.scheme.tube_prefer);
            let points = match registration.filter(|_| raise != 0.0) {
                Some(set) => vec![("registration", Flat::new(set.clamp, set.tube + raise))],
                None => Vec::new(),
            };
            match Assembly::new(catalogue, self, mount_strut) {
                Err(warnings) => (
                    false,
                    Solved {
                        warnings,
                        ..Solved::default()
                    },
                ),
                Ok(assembly) => assembly.run(points),
            }
        })
    }

    fn label(&self) -> String {
        format!(
            "cantilever {}-{} on pole \"{}\": ",
            self.scheme.card, self.scheme.execution, self.pole.name
        )
    }
}

struct Assembly<'a> {
    catalogue: &'a Catalogue,
    task: &'a OnPole<'a>,
    mount_strut: f64,
    /// The registration tube alone, without a strut and a stay.
    steady_only: bool,
    pole_x: f64,
    /// The lean by its cosine and sine.
    lean: Option<(f64, f64)>,
    consoles: BTreeMap<&'static str, &'a Mount>,
    strut: &'a Mount,
    stay: &'a Mount,
    steady: Option<&'a Mount>,
    parts: Vec<Placed>,
    notes: Vec<String>,
    heights: BTreeMap<&'static str, f64>,
    /// The messenger over the height of the card.
    raise: f64,
    stay_bolts: f64,
    shackle: f64,
}

/// The mounts for a console are those of the same card with the ending -06.
fn on_console(name: &str, spread: bool) -> String {
    if !spread || name.is_empty() {
        return name.to_owned();
    }
    format!("{}-06", name.split('-').next().unwrap_or(name))
}

impl<'a> Assembly<'a> {
    fn new(catalogue: &'a Catalogue, task: &'a OnPole<'a>, mount_strut: f64) -> Result<Self, Vec<String>> {
        let (scheme, pole, side) = (task.scheme, task.pole, task.side);
        let fault = |why: String| format!("{}{why}", task.label());
        let steady_only = !scheme.roles.contains_key("strut") && !scheme.roles.contains_key("stay");
        let mut consoles = BTreeMap::new();
        for role in ["stay", "strut", "steady"] {
            let needed = if role == "steady" {
                scheme.steady_mounted
            } else {
                !steady_only
            };
            if !side.spread || !needed {
                continue;
            }
            // tubes alone stand on a beam of their own, when the pole has one
            let own = steady_only && !pole.steady_console.is_empty();
            let name = if own { &pole.steady_console } else { &pole.console };
            if name.is_empty() {
                let why = "the pole has no console for spread cantilevers (\"console\" / \"steady_console\" in its entry)";
                return Err(vec![fault(why.to_owned())]);
            }
            let found = catalogue.mounts.get(name).filter(|mount| mount.console.is_some());
            let found = found.ok_or_else(|| {
                vec![fault(format!(
                    "console \"{name}\" isn't in the catalogue as a console"
                ))]
            })?;
            consoles.insert(role, found);
        }
        let mount = |name: &str, what: &str| {
            let name = on_console(name, side.spread);
            if name.is_empty() {
                return Err(fault(format!("the pole has no {what} mount")));
            }
            let found = catalogue.mounts.get(&name);
            found.ok_or_else(|| fault(format!("{what} mount \"{name}\" isn't in the catalogue")))
        };
        let (strut, stay) = (mount(&pole.strut, "strut"), mount(&pole.stay, "stay"));
        let steady = scheme
            .steady_mounted
            .then(|| mount(&pole.steady, "steady arm"))
            .transpose();
        let (strut, stay, steady) = match (strut, stay, steady) {
            (Ok(strut), Ok(stay), Ok(steady)) => (strut, stay, steady),
            // all of them that are missing are told
            (strut, stay, steady) => {
                return Err([strut.err(), stay.err(), steady.err()]
                    .into_iter()
                    .flatten()
                    .collect());
            }
        };
        let alone = !side.spread && side.shared.is_empty();
        let lean = side.lean * PI / 180.0;
        let shackle = task
            .overrides
            .get("stay_shackle")
            .or_else(|| scheme.roles.get("stay_shackle"));
        let shackle = shackle
            .and_then(|name| catalogue.parts.get(name))
            .map_or(0.0, |part| part.length);
        Ok(Self {
            catalogue,
            task,
            mount_strut,
            steady_only,
            pole_x: if side.spread { side.console_x } else { 0.0 },
            lean: (alone && lean != 0.0).then(|| (cos(lean), sin(lean))),
            consoles,
            strut,
            stay,
            steady,
            parts: Vec::new(),
            notes: Vec::new(),
            heights: BTreeMap::new(),
            raise: task.messenger.z - scheme.height,
            stay_bolts: 0.0,
            shackle,
        })
    }

    fn run(mut self, points: Vec<(&'static str, Flat)>) -> (bool, Solved) {
        let OnPole {
            scheme,
            pole,
            rail_head,
            messenger,
            overrides,
            side,
            ..
        } = *self.task;
        // the leg of a portal is put by the portal
        if side.pole && !pole.gantry {
            self.add_pole();
        }
        self.place_stay_bolts();
        if self.too_short() {
            self.notes.push(format!(
                "the pole is too short: the stay mount would have to be {} m above the rail head, the pole allows {} m, \
                 which puts the stay at or below the strut; the cantilever isn't assembled",
                text_of(scheme.mount_stay + self.raise - self.stay.attach()[1] - rail_head),
                text_of(pole.mount_max)
            ));
            let warnings = self.noted();
            return (
                false,
                Solved {
                    warnings,
                    ..Solved::default()
                },
            );
        }
        let stay_eye = self.fix("stay", self.stay, self.stay_bolts);
        let strut_mount = self.fix("strut", self.strut, self.strut_bolts());
        let mut input = Input {
            stay_mount: Flat::new(stay_eye.y - self.shackle, stay_eye.z),
            strut_mount,
            steady_mount: Flat::default(),
            messenger,
            overrides,
            points,
        };
        if let Some(steady) = self.steady {
            self.fix_steady(steady, &mut input);
        }
        self.check_lowest();

        let mut result = self.solve(&input);
        let stay_eye = self.follow_anchor(&mut input, &mut result, stay_eye);
        self.follow_drop(&mut input, &mut result);
        if result.0 && self.shackle > 0.0 {
            self.hang_on_shackle(&mut input, &mut result, stay_eye);
        }
        let (good, mut solved) = result;
        solved.warnings.extend(self.noted());
        for (role, height) in &self.heights {
            let name = if *role == "pulloff_drop" {
                "pulloff.drop".to_owned()
            } else {
                format!("mount.{role}")
            };
            solved.values.insert(name, *height);
        }
        if !good {
            return (false, solved);
        }
        if self.steady_only {
            self.remove("strut_");
            self.remove("stay_");
            solved.values.remove("mount.stay");
            solved.values.remove("mount.strut");
        }
        if let Some((c, s)) = self.lean {
            self.lean_pole(c, s);
            solved.values.insert("pole.lean".to_owned(), side.lean);
        }
        if side.turn != 0.0 {
            self.turn_pole();
            solved.values.insert("pole.turn".to_owned(), side.turn);
        }
        solved.parts.append(&mut self.parts);
        (true, solved)
    }

    fn noted(&mut self) -> Vec<String> {
        let label = self.task.label();
        self.notes
            .drain(..)
            .map(|note| format!("{label}{note}"))
            .collect()
    }

    fn solve(&self, input: &Input<'_>) -> (bool, Solved) {
        solve_once(self.catalogue, self.task.scheme, input)
    }

    fn add(&mut self, role: &str, part: &str, x: f64, y: f64, z: f64) -> &mut Placed {
        self.parts.push(Placed::new(role, part, [x, y, z]));
        let last = self.parts.len() - 1;
        &mut self.parts[last]
    }

    fn add_pole(&mut self) {
        let OnPole {
            pole,
            distance,
            rail_head,
            ..
        } = *self.task;
        let (x, z) = (self.pole_x, rail_head + pole.lift);
        let placed = self.add("pole", &pole.name, x, distance, z);
        placed.model.clone_from(&pole.model);
        if pole.turn != 0.0 {
            let angle = pole.turn * PI / 180.0;
            let (c, s) = (cos(angle), sin(angle));
            placed.rotation = [c, -s, 0.0, s, c, 0.0, 0.0, 0.0, 1.0];
        }
        if !pole.foundation.is_empty() {
            let placed = self.add("foundation", &format!("{}_foundation", pole.name), x, distance, z);
            placed.model.clone_from(&pole.foundation);
        }
    }

    /// A point of the pole after it leans about its base.
    fn leaned(&self, at: Flat) -> Flat {
        let Some((c, s)) = self.lean else { return at };
        let (dy, dz) = (at.y - self.task.distance, at.z - self.task.rail_head);
        Flat::new(
            self.task.distance + c * dy - s * dz,
            self.task.rail_head + s * dy + c * dz,
        )
    }

    /// A mount with the axis of its screws at a height; where it holds the insulator.
    fn fix(&mut self, role: &'static str, mount: &'a Mount, bolts: f64) -> Flat {
        let OnPole {
            pole,
            side,
            distance,
            rail_head,
            ..
        } = *self.task;
        let shared = side.shared.get(role).copied();
        let twin = !side.spread && shared.is_some() && !mount.twin.is_empty();
        let bolts = match shared.filter(|_| twin || side.spread) {
            Some(shared) => rail_head + shared,
            None => bolts,
        };
        let height = bolts - rail_head;
        self.heights.insert(role, height);
        if height > pole.top {
            self.notes.push(format!(
                "{role} mount {} m above the top of the pole",
                text_of(height - pole.top)
            ));
        }
        let depth = pole.depth(height);
        let mut face = distance - 0.5 * depth;
        let console = self.consoles.get(role).copied();
        if let Some(console) = console {
            if side.console_parts {
                self.add(
                    &format!("{role}_console"),
                    &console.name,
                    self.pole_x,
                    face,
                    bolts,
                );
                if !console.back.is_empty() {
                    let role = format!("{role}_console_back");
                    self.add(&role, &console.back, self.pole_x, face + depth, bolts);
                }
            }
            face += console.console.map_or(0.0, |(_, out)| out);
        }
        let name = if twin && side.nuts.contains(role) {
            &mount.twin
        } else {
            &mount.name
        };
        self.add(&format!("{role}_mount"), name, 0.0, face, bolts);
        if !twin && console.is_none() && !mount.back.is_empty() {
            self.add(&format!("{role}_back"), &mount.back, 0.0, face + depth, bolts);
        }
        let [y, z] = mount.point;
        for (kind, part) in [("hinge", &mount.hinge), ("rod", &mount.rod)] {
            if !part.is_empty() {
                self.add(&format!("{role}_{kind}"), part, 0.0, face + y, bolts + z);
            }
        }
        let attach = mount.attach();
        self.leaned(Flat::new(face + attach[0], bolts + attach[1]))
    }

    fn remove(&mut self, prefix: &str) {
        self.parts.retain(|placed| !placed.role.starts_with(prefix));
    }

    fn strut_bolts(&self) -> f64 {
        let with = if self.task.scheme.steady_mounted {
            self.raise
        } else {
            0.0
        };
        self.mount_strut + with - self.strut.attach()[1]
    }

    /// The mount of the stay follows the messenger, as high as the pole lets it.
    fn place_stay_bolts(&mut self) {
        let OnPole {
            scheme,
            pole,
            rail_head,
            ..
        } = *self.task;
        self.stay_bolts = scheme.mount_stay + self.raise - self.stay.attach()[1];
        if pole.mount_max != 0.0 && self.stay_bolts - rail_head > pole.mount_max {
            self.notes.push(format!(
                "the stay mount was lowered to the highest mount position of the pole ({} m above the rail head)",
                text_of(pole.mount_max)
            ));
            self.stay_bolts = rail_head + pole.mount_max;
        }
    }

    /// The stay, lowered to what the pole allows, would be no higher than the strut.
    fn too_short(&self) -> bool {
        let strut = self.strut_bolts();
        let design = (self.task.scheme.mount_stay + self.raise - self.stay.attach()[1]) - strut;
        design > 0.3 && self.stay_bolts - strut < 0.5 * design
    }

    fn fix_steady(&mut self, steady: &'a Mount, input: &mut Input<'_>) {
        let OnPole {
            scheme,
            pole,
            distance,
            rail_head,
            ..
        } = *self.task;
        let mut eye = scheme.mount_steady;
        if scheme.pulloff {
            // by how far the mount is from the track: the face of the pole from the wire and a usual stagger
            let face = distance - 0.5 * pole.depth(-rail_head);
            eye = -self.catalogue.rules.pulloff_drop_at(face + 0.3);
            self.heights.insert("pulloff_drop", -eye);
        }
        let up = steady.attach()[1];
        input.steady_mount = self.fix("steady", steady, eye - up);
        if scheme.upper_mounted {
            let upper = self.fix("upper", steady, scheme.mount_upper + self.raise - up);
            input.points.push(("upper_mount", upper));
        }
    }

    fn check_lowest(&mut self) {
        let Some(lowest) = self.task.pole.mount_min else {
            return;
        };
        for (role, height) in self.heights.iter().filter(|(_, height)| **height < lowest - 1e-6) {
            let by = text_of(lowest - height);
            self.notes.push(format!(
                "{role} mount {by} m below the lowest mount position of the pole"
            ));
        }
    }

    /// The assembly moved the mount of the stay: the mount goes after it. The pole tapers, so that takes a few times.
    fn follow_anchor(&mut self, input: &mut Input<'_>, result: &mut (bool, Solved), eye: Flat) -> Flat {
        let OnPole { pole, rail_head, .. } = *self.task;
        let notes = self.notes.len();
        let mut eye = eye;
        for _ in 0..8 {
            let shift = result
                .1
                .values
                .get("stay_mount.shift")
                .copied()
                .filter(|shift| shift.abs() > 1e-4);
            let Some(shift) = shift.filter(|_| result.0) else {
                break;
            };
            self.notes.truncate(notes);
            self.remove("stay_");
            self.stay_bolts += shift;
            let over = self.stay_bolts - rail_head - pole.mount_max;
            if pole.mount_max != 0.0 && over > 1e-6 {
                self.notes.push(format!(
                    "the stay mount needs to be {} m above the highest mount position of the pole",
                    text_of(over)
                ));
            }
            eye = self.fix("stay", self.stay, self.stay_bolts);
            input.stay_mount = Flat::new(eye.y - self.shackle, eye.z);
            *result = self.solve(input);
        }
        eye
    }

    /// The assembly lowered the mount of the strut.
    fn follow_drop(&mut self, input: &mut Input<'_>, result: &mut (bool, Solved)) {
        let drop = result
            .1
            .values
            .get("strut.drop")
            .copied()
            .filter(|drop| drop.abs() > 1e-4);
        if let Some(drop) = drop.filter(|_| result.0) {
            self.remove("strut_");
            input.strut_mount = self.fix("strut", self.strut, self.strut_bolts() - drop);
            *result = self.solve(input);
        }
    }

    /// Once more with the shackle along the stay.
    fn hang_on_shackle(&mut self, input: &mut Input<'_>, result: &mut (bool, Solved), eye: Flat) {
        let insulator = result.1.find("stay_insulator").or_else(|| result.1.find("stay"));
        if let Some(r) = insulator.map(|placed| placed.rotation) {
            input.stay_mount = Flat::new(eye.y - r[4] * self.shackle, eye.z - r[7] * self.shackle);
            *result = self.solve(input);
        }
    }

    fn lean_pole(&mut self, c: f64, s: f64) {
        let mut parts = std::mem::take(&mut self.parts);
        for placed in &mut parts {
            let at = self.leaned(Flat::new(placed.position[1], placed.position[2]));
            placed.position = [placed.position[0], at.y, at.z];
            placed.rotation = about_x(&placed.rotation, c, s);
        }
        self.parts = parts;
    }

    /// The pole turned about its axis; the bracket stays in its plane on the hinges.
    fn turn_pole(&mut self) {
        let angle = self.task.side.turn * PI / 180.0;
        let (c, s) = (cos(angle), sin(angle));
        for placed in &mut self.parts {
            let dx = placed.position[0] - self.pole_x;
            let dy = placed.position[1] - self.task.distance;
            placed.position[0] = self.pole_x + c * dx - s * dy;
            placed.position[1] = self.task.distance + s * dx + c * dy;
            placed.rotation = about_z(&placed.rotation, c, s);
        }
    }
}

const ROLES: [&str; 3] = ["stay", "strut", "steady"];

/// The height of a mount both have: the middle, but not over what the pole takes unless both are.
fn in_common(pole: &Pole, a: f64, b: f64) -> f64 {
    let middle = 0.5 * (a + b);
    if pole.mount_max == 0.0 {
        middle
    } else {
        middle.min(pole.mount_max.max(a.min(b)))
    }
}

fn height_of(solved: &Solved, role: &str) -> Option<f64> {
    solved.values.get(&format!("mount.{role}")).copied()
}

/// Two brackets set apart on consoles: every mount of both on one console.
pub fn share_consoles(pole: &Pole, first: &Solved, second: &Solved, sides: [&mut Side; 2]) {
    let [one, other] = sides;
    one.shared.clear();
    other.shared.clear();
    for role in ROLES {
        if let (Some(a), Some(b)) = (height_of(first, role), height_of(second, role)) {
            let shared = in_common(pole, a, b);
            one.shared.insert(role, shared);
            other.shared.insert(role, shared);
        }
    }
}

/// An umbrella, two brackets on opposite sides of a pole: the mounts near enough to each other get one in common.
pub fn share_umbrella(
    catalogue: &Catalogue,
    pole: &Pole,
    first: &Solved,
    second: &Solved,
    sides: [&mut Side; 2],
) {
    let [one, other] = sides;
    for side in [&mut *one, &mut *other] {
        side.shared.clear();
        side.nuts.clear();
    }
    let height = |solved: &Solved, role: &str| {
        let name = match role {
            "stay" => &pole.stay,
            "strut" => &pole.strut,
            _ => &pole.steady,
        };
        catalogue
            .mounts
            .get(name)
            .filter(|mount| !mount.twin.is_empty())?;
        height_of(solved, role)
    };
    // the strut of one with the stay of the other: the screws are on the side of the strut
    let pairs = [
        ("stay", "stay", false),
        ("strut", "strut", false),
        ("steady", "steady", false),
        ("strut", "stay", false),
        ("stay", "strut", true),
    ];
    let mut near: Vec<_> = pairs
        .into_iter()
        .filter_map(|(a, b, nuts_first)| {
            let (high_a, high_b) = (height(first, a)?, height(second, b)?);
            let gap = (high_a - high_b).abs();
            (gap <= catalogue.rules.umbrella_spread + 1e-9).then_some((gap, a, b, nuts_first, high_a, high_b))
        })
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, a, b, nuts_first, high_a, high_b) in near {
        if one.shared.contains_key(a) || other.shared.contains_key(b) {
            continue;
        }
        let shared = in_common(pole, high_a, high_b);
        one.shared.insert(a, shared);
        other.shared.insert(b, shared);
        if nuts_first {
            one.nuts.insert(a);
        } else {
            other.nuts.insert(b);
        }
    }
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! One bracket: what its entry asks of the solver, and the parts which fit best where the entry has changed something.

use std::borrow::Cow;

use rsz_core::glam::DVec3;

use super::super::cantilever::{Flat, Input, OnPole, Overrides, Part, Pole, Scheme, Side, Solved, solve};
use super::super::entry::{SIGNS, Suspension};
use super::super::scene::Catenary;
use super::portal::drop_turn;
use super::{Frame, Stock};

/// A bracket is at least so long, metres.
const SHORTEST: f64 = 0.5;
/// So many tubes are tried where a mount was moved.
const MOST_TUBES: usize = 12;

/// Where a bracket is and what it holds.
#[derive(Clone, Copy, Debug)]
pub(super) struct Points {
    pub wire: DVec3,
    /// The messenger. None: over the contact wires by the height of the card.
    pub rope: Option<DVec3>,
    /// The axis of the pole at the rail head, or the upright through the eyes of the insulators.
    pub attach: DVec3,
}

/// A bracket being put together.
pub(super) struct Job<'a> {
    pub line: &'a Catenary,
    pub stock: &'a Stock,
    pub index: usize,
    pub entry: &'a Suspension,
    pub scheme: &'a Scheme,
    pub frame: Frame,
    pub messenger: Flat,
    pub pole: Option<Cow<'a, Pole>>,
    /// Where the upper rope of a pull-off begins which goes on from another one.
    pub upper: Option<DVec3>,
    /// Where it is held, see [`Points::attach`].
    pub attach: DVec3,
    reach: f64,
    /// The axis of the pole over the contact wires.
    rail_head: f64,
    mounts: [Flat; 3],
    points: Vec<(&'static str, Flat)>,
    overrides: Overrides,
    side: Side,
}

/// The parts to choose from for a role, the nearest one first.
type Choices = Vec<(&'static str, Vec<String>)>;

fn lengths<'p>(job: &'p Job<'_>, name: &str, like: &Part) -> Vec<(f64, &'p str)> {
    let Some((family, _)) = name.split_once('-') else {
        return Vec::new();
    };
    let family = format!("{family}-");
    let parts = job.stock.catalogue.parts.range(family.clone()..);
    let same = parts
        .take_while(|(name, _)| name.starts_with(&family))
        .filter(|(_, part)| part.kind == like.kind);
    same.map(|(name, part)| (part.length, name.as_str())).collect()
}

impl<'a> Job<'a> {
    /// None for a bracket which can't be put together. `side` is what the others on its pole mean for it; without them the pole may
    /// lean.
    pub fn new(
        line: &'a Catenary,
        stock: &'a Stock,
        index: usize,
        points: &Points,
        side: Option<&Side>,
        upper: Option<DVec3>,
    ) -> Option<Self> {
        let entry = &line.suspensions[index].entry;
        let catalogue = &stock.catalogue;
        let scheme = catalogue.schemes.get(&(entry.card, entry.execution))?;
        let Points { wire, rope, attach } = *points;
        let toward = (attach - wire).with_y(0.0);
        let reach = (toward.x * toward.x + toward.z * toward.z).sqrt();
        if reach.is_nan() || reach < SHORTEST {
            return None;
        }
        let messenger = match rope {
            Some(rope) => Flat::new((rope - wire).dot(toward) / reach, rope.y - wire.y),
            None => Flat::new(0.0, scheme.height),
        };
        let mut job = Self {
            line,
            stock,
            index,
            entry,
            scheme,
            frame: Frame::new(wire, toward),
            messenger,
            pole: None,
            upper,
            attach,
            reach,
            rail_head: attach.y - wire.y,
            mounts: [Flat::default(); 3],
            points: Vec::new(),
            overrides: Overrides::new(),
            side: side.cloned().unwrap_or_default(),
        };
        job.hook_on(toward, attach);
        job.take_insulators();
        job.take_overrides();
        job.stand(side.is_some()).then_some(job)
    }

    /// Where the insulators are hooked on. The stay goes along with a messenger which hangs otherwise than the card has it, and the
    /// strut, too, where the card keeps them so far apart.
    fn hook_on(&mut self, toward: DVec3, attach: DVec3) {
        let (scheme, reach) = (self.scheme, self.reach);
        let raise = self.messenger.z - scheme.height;
        let strut = scheme.mount_strut + if scheme.steady_mounted { raise } else { 0.0 };
        self.mounts =
            [scheme.mount_stay + raise, strut, scheme.mount_steady].map(|height| Flat::new(reach, height));
        if !scheme.pulloff {
            return;
        }
        // without a pole the rope begins where the pull-off of the next track ends
        let wire = self.frame.wire;
        self.mounts[2] = Flat::new(reach, self.rail_head);
        if scheme.upper_mounted {
            let upper = self.upper.unwrap_or(attach.with_y(wire.y + self.messenger.z));
            let at = Flat::new((upper - wire).dot(toward) / reach, upper.y - wire.y);
            self.points.push(("upper_mount", at));
        }
    }

    /// Another set of insulators: NNNN-xx of the card becomes NNNN-set where there is such a part.
    fn take_insulators(&mut self) {
        let set = &self.entry.insulators;
        if set.is_empty() {
            return;
        }
        let parts = &self.stock.catalogue.parts;
        for (role, own) in &self.scheme.roles {
            if parts.get(own).is_none_or(|part| part.kind != "insulator") {
                continue;
            }
            let other = format!("{}-{set}", own.split('-').next().unwrap_or(own));
            if parts.contains_key(&other) {
                self.overrides.insert(role.clone(), other);
            }
        }
    }

    /// What the entry puts in place of the card. Keys with `#` are no roles, the solver asks for them by themselves.
    fn take_overrides(&mut self) {
        let entry = self.entry;
        self.overrides.extend(entry.overrides.iter().cloned());
        let mut set = |key: &str, value: String| {
            self.overrides.insert(key.to_owned(), value);
        };
        let number = |value: f64| format!("{value:.6}");
        let trim = &entry.trim;
        if trim.stay_gap > 0.0 {
            set("#stay_gap", number(trim.stay_gap));
        }
        if trim.arms_spread > 0.0 {
            set("#arms_spread", number(trim.arms_spread));
        }
        if trim.cord_shift != 0.0 {
            set("#cord_shift", number(trim.cord_shift));
        }
        if trim.stay_hole > 0 {
            set("#stay_end_hole", trim.stay_hole.to_string());
        }
        if let Some((band, at)) = &trim.cord_band {
            set("#cord_band", band.clone());
            set("#cord_band_at", number(*at));
        }
        for (place, name) in [&entry.sign, &entry.sign2].into_iter().enumerate() {
            let Some(sign) = SIGNS.iter().find(|sign| sign.name == name) else {
                continue;
            };
            let back = entry.signs[0].back;
            // the second one faces the other way than the first one
            let way = match place {
                0 if back => "-1",
                1 if !back || entry.sign.is_empty() => "-1",
                _ => "1",
            };
            let key = if place == 0 { "#sign" } else { "#sign2" };
            set(key, way.to_owned());
            set(
                &format!("{key}_above"),
                u8::from(entry.signs[place].above).to_string(),
            );
            set(&format!("{key}_height"), number(sign.height));
            set(&format!("{key}_romb"), number(sign.diamond));
            set(&format!("{key}_bulge"), number(sign.back));
            set(&format!("{key}_model"), sign.model.to_owned());
        }
    }

    /// The pole as it stands there. False when the catalogue has none like it.
    fn stand(&mut self, shares: bool) -> bool {
        let Some(own) = &self.entry.pole else { return true };
        let (line, stock) = (self.line, self.stock);
        let Some(pole) = stock.catalogue.poles.get(&own.kind) else {
            return false;
        };
        let mut pole = Cow::Borrowed(pole);
        if pole.gantry {
            // the leg of a portal: the mounts are under its beam
            let high = stock
                .portal_of(self.index)
                .is_some_and(|number| line.gantries[number].1.high);
            let most = pole.mast[usize::from(high)] - pole.below_beam;
            pole.to_mut().mount_max = most;
        }
        if self.entry.above_pole {
            pole.to_mut().mount_max = 0.0;
        }
        let lift = line.suspensions[stock.first_on_pole(self.index)].entry.pole_lift;
        if lift != 0.0 {
            pole = Cow::Owned(pole.into_owned().lifted(lift));
        }
        self.side.turn = if pole.drop.is_empty() {
            0.0
        } else {
            drop_turn(line, stock, self.index, self.frame.heading)
        };
        self.side.lean = if shares || pole.gantry {
            0.0
        } else {
            self.entry.lean
        };
        self.pole = Some(pole);
        true
    }

    /// `drop` is how much lower the strut is hooked on.
    fn attempt(&self, overrides: &Overrides, drop: f64) -> (bool, Solved) {
        let catalogue = &self.stock.catalogue;
        let (stay, strut) = (self.entry.stay_shift, self.entry.strut_shift - drop);
        let Some(pole) = &self.pole else {
            let raised = |mount: Flat, by: f64| Flat::new(mount.y, mount.z + by);
            let input = Input {
                stay_mount: raised(self.mounts[0], stay),
                strut_mount: raised(self.mounts[1], strut),
                steady_mount: self.mounts[2],
                messenger: self.messenger,
                overrides,
                points: self.points.clone(),
            };
            return solve(catalogue, self.scheme, &input);
        };
        let mut scheme = Cow::Borrowed(self.scheme);
        if stay != 0.0 || strut != 0.0 {
            let scheme = scheme.to_mut();
            scheme.mount_strut += strut;
            scheme.mount_stay += stay;
        }
        let task = OnPole {
            scheme: &scheme,
            pole,
            distance: self.reach,
            rail_head: self.rail_head,
            messenger: self.messenger,
            overrides,
            side: &self.side,
        };
        task.solve(catalogue)
    }

    fn is_given(&self, role: &str) -> bool {
        self.entry.overrides.iter().any(|(given, _)| given == role)
    }

    /// A tube whose insulator is another one: about as much shorter as the insulator is longer.
    fn beside_insulator(&self, tube: &'static str) -> Option<(&'static str, Vec<String>)> {
        let (roles, parts) = (&self.scheme.roles, &self.stock.catalogue.parts);
        let insulator = format!("{tube}_insulator");
        let name = roles.get(tube).filter(|_| !self.is_given(tube))?;
        let own = parts.get(name)?;
        let (before, now) = (
            parts.get(roles.get(&insulator)?)?,
            parts.get(self.overrides.get(&insulator)?)?,
        );
        let wanted = own.length - (now.length - before.length);
        let mut family = lengths(self, name, own);
        family.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
        let away = |at: usize| (family[at].0 - wanted).abs();
        let nearest = (1..family.len()).fold(0, |best, at| if away(at) < away(best) { at } else { best });
        let tried = [Some(nearest), nearest.checked_sub(1), Some(nearest + 1)];
        let tried = tried.into_iter().flatten().filter_map(|at| family.get(at));
        let tried: Vec<String> = tried.map(|(_, name)| (*name).to_owned()).collect();
        (!tried.is_empty()).then_some((tube, tried))
    }

    /// A tube to a mount which was moved: those nearest to the length the card has.
    fn to_moved_mount(&self, tube: &'static str) -> Option<(&'static str, Vec<String>)> {
        let name = self.scheme.roles.get(tube).filter(|_| !self.is_given(tube))?;
        let own = self.stock.catalogue.parts.get(name)?;
        let mut family = lengths(self, name, own);
        family
            .iter_mut()
            .for_each(|(length, _)| *length = (*length - own.length).abs());
        family.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
        family.truncate(MOST_TUBES);
        (family.len() > 1).then(|| (tube, family.iter().map(|(_, name)| (*name).to_owned()).collect()))
    }

    /// Puts it together. None when that can't be done.
    pub fn solve(&self) -> Option<Solved> {
        let entry = self.entry;
        let ends_in = |role: &str| role.len() > 10 && role.ends_with("_insulator");
        let swapped = !entry.insulators.is_empty() || entry.overrides.iter().any(|(role, _)| ends_in(role));
        let mut choices: Choices = Vec::new();
        if swapped {
            choices.extend(
                ["strut", "stay", "steady"]
                    .into_iter()
                    .filter_map(|tube| self.beside_insulator(tube)),
            );
        }
        for (tube, shift) in [("stay", entry.stay_shift), ("strut", entry.strut_shift)] {
            if shift != 0.0 && !choices.iter().any(|(known, _)| *known == tube) {
                choices.extend(self.to_moved_mount(tube));
            }
        }
        let fitted = if choices.is_empty() {
            None
        } else {
            self.fit(&choices, swapped)
        };
        fitted.or_else(|| {
            let (good, solved) = self.attempt(&self.overrides, 0.0);
            good.then_some(solved)
        })
    }

    /// The parts with which the solver has the fewest remarks; of several the nearest ones to the card. With other insulators the strut
    /// may be hooked on lower for it.
    fn fit(&self, choices: &Choices, swapped: bool) -> Option<Solved> {
        // some remarks don't depend on the choice
        let (_, plain) = self.attempt(&self.overrides, 0.0);
        let lowered = |warning: &&String| warning.contains("was lowered to the highest mount position");
        let least = plain.warnings.iter().filter(lowered).count();
        let mut best: Option<Solved> = None;
        let count = |best: &Option<Solved>| best.as_ref().map_or(usize::MAX, |solved| solved.warnings.len());
        for step in 0..=if swapped { 5 } else { 0 } {
            if count(&best) <= least {
                break;
            }
            let mut chosen = vec![0; choices.len()];
            loop {
                let mut overrides = self.overrides.clone();
                for ((role, parts), at) in choices.iter().zip(&chosen) {
                    overrides.insert((*role).to_owned(), parts[*at].clone());
                }
                let (good, solved) = self.attempt(&overrides, 0.1 * f64::from(step));
                if good && solved.warnings.len() < count(&best) {
                    best = Some(solved);
                }
                let mut more = false;
                for (at, (_, parts)) in chosen.iter_mut().zip(choices) {
                    *at += 1;
                    if *at < parts.len() {
                        more = true;
                        break;
                    }
                    *at = 0;
                }
                if !more || count(&best) <= least {
                    break;
                }
            }
        }
        best
    }
}

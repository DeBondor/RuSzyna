// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_suspension.cpp
//! Reads the suspensions.

use std::collections::HashSet;

use super::{FOUNDATION, GUY, MOST_GUYS, PLATE, Reader, foundation, guy, number, plate_number, point};
use crate::catenary::entry::{Condition, Head, Pole, SIGNS, SignPlace, Suspension};
use crate::words::shown;

/// The properties of a suspension: its values go up to the next one of these.
const KEYWORDS: [&str; 46] = [
    "support",
    "scheme",
    "messenger",
    "contact",
    "insulators",
    "override",
    "skin",
    "pole_skin",
    "at",
    "attach",
    "rope",
    "pole",
    "umbrella",
    "spread",
    "shared_pole",
    "above_pole",
    "no_y",
    "stay_shift",
    "strut_shift",
    "turn_by_hand",
    "lean",
    "pull_from",
    "stay_gap",
    "arms_spread",
    "rope_shift",
    "cord_shift",
    "cord_band",
    "stay_hole",
    "arrester",
    "arrester_away",
    "arrester_earth_at",
    "arrester_lead_at",
    "dismantled",
    "dismantled_steady",
    "dismantled_insulators",
    "dismantled_turn",
    "dismantled_tilt",
    "sign",
    "sign2",
    "pole_lift",
    "guy",
    "foundation",
    "foundation_lift",
    "number",
    "endsuspension",
    "node",
];

fn is_sign(name: &str) -> bool {
    SIGNS.iter().any(|sign| sign.name == name)
}

/// The words behind the name of a sign.
fn sign_place(words: &[&str]) -> SignPlace {
    SignPlace {
        skin: words.iter().find_map(|word| word.parse().ok()).unwrap_or(0),
        back: words.contains(&"back"),
        above: words.contains(&"above"),
    }
}

impl Reader<'_, '_> {
    pub(super) fn suspension(&mut self, head: Head, names: &mut HashSet<String>) -> Suspension {
        let mut entry = Suspension {
            head,
            ..Suspension::default()
        };
        while let Some(key) = self.key() {
            if !KEYWORDS.contains(&key) {
                let reason = format!("unexpected token \"{}\"", shown(key));
                self.fail(&reason);
                continue;
            }
            let mut list = Vec::new();
            while let Some(word) = self.source.peek().filter(|word| !KEYWORDS.contains(word)) {
                list.push(word);
                self.source.next += 1;
            }
            self.property(key, &list, &mut entry);
        }
        if self.good {
            self.check(&mut entry, names);
        }
        entry
    }

    pub(super) fn property(&mut self, key: &str, list: &[&str], entry: &mut Suspension) {
        let single = |to: &mut String| match list {
            [word] => {
                (*word).clone_into(to);
                true
            }
            _ => false,
        };
        let within = |low: f64, high: f64| match list {
            [word] => number(word).filter(|value| (low..=high).contains(value)),
            _ => None,
        };
        // the number of a property between two limits
        let mut limited = |to: &mut f64, limit: [f64; 2], reason: &str| match within(limit[0], limit[1]) {
            Some(value) => *to = value,
            None => self.fail(reason),
        };
        const FREE: f64 = 1e-9;
        let good = match key {
            "support" => (
                single(&mut entry.support),
                "\"support\" needs exactly one node name",
            ),
            "scheme" => {
                let values = match list {
                    [card, execution] => number(card).zip(number(execution)),
                    _ => None,
                };
                if let Some((card, execution)) = values {
                    entry.card = card as i32;
                    entry.execution = execution as i32;
                }
                (
                    values.is_some(),
                    "\"scheme\" needs two numbers: catalogue card and variant",
                )
            }
            "messenger" | "contact" => {
                let held = &mut entry.holds[usize::from(key == "contact")];
                held.extend(list.iter().map(|word| (*word).to_owned()));
                return;
            }
            "insulators" => (
                single(&mut entry.insulators),
                "\"insulators\" needs exactly one set name",
            ),
            "override" => {
                if let [role, part] = list {
                    entry.overrides.push(((*role).to_owned(), (*part).to_owned()));
                }
                (list.len() == 2, "\"override\" needs a role and a part")
            }
            "skin" => (single(&mut entry.skin), "\"skin\" needs exactly one texture name"),
            "pole_skin" => (
                single(&mut entry.pole_skin),
                "\"pole_skin\" needs exactly one texture name",
            ),
            "at" | "attach" | "rope" => {
                let place = point(list);
                let to = match key {
                    "at" => &mut entry.at,
                    "attach" => &mut entry.attach,
                    _ => &mut entry.rope,
                };
                *to = place.or(*to);
                if place.is_none() {
                    let reason = format!("\"{key}\" needs three numbers: a point in scenery coordinates");
                    self.fail(&reason);
                }
                return;
            }
            "spread" => {
                entry.spread = point(list).or(entry.spread);
                (
                    point(list).is_some(),
                    "\"spread\" needs three numbers: the point on the console in the plane of the cantilever",
                )
            }
            "pole" => {
                let place = list.split_first().and_then(|(kind, rest)| {
                    Some(Pole {
                        kind: (*kind).to_owned(),
                        at: point(rest)?,
                    })
                });
                let there = place.is_some();
                entry.pole = place.or_else(|| entry.pole.take());
                (
                    there,
                    "\"pole\" needs a pole type and three numbers: the pole axis at the rail head in scenery coordinates",
                )
            }
            "umbrella" => (single(&mut entry.umbrella), "\"umbrella\" needs exactly one name"),
            "pull_from" => (
                single(&mut entry.pull_from),
                "\"pull_from\" needs exactly one name: the pull-off on the next track this one goes on from",
            ),
            "shared_pole" => {
                entry.shared_pole |= list.is_empty();
                (list.is_empty(), "\"shared_pole\" takes no values")
            }
            "above_pole" => {
                entry.above_pole |= list.is_empty();
                (list.is_empty(), "\"above_pole\" takes no values")
            }
            "no_y" => {
                entry.no_stitch |= list.is_empty();
                (list.is_empty(), "\"no_y\" takes no values")
            }
            "arrester_away" => (list.is_empty(), "\"arrester_away\" takes no values"),
            "arrester" => {
                entry.arrester = within(0.0, 5.0);
                (
                    entry.arrester.is_some(),
                    "\"arrester\" needs one number: metres below the default place, 0-5",
                )
            }
            "arrester_lead_at" => {
                let good = within(-10.0, 10.0).is_some_and(|value| value.abs() >= 0.3);
                (
                    good,
                    "\"arrester_lead_at\" needs one number: metres from the pole to the clamp on the messenger, 0.3-10, negative - in the span on the other side of the pole",
                )
            }
            "arrester_earth_at" => (
                within(0.1, 5.0).is_some(),
                "\"arrester_earth_at\" needs one number: metres from the pole along the earthing rope, 0.1-5",
            ),
            "dismantled" => {
                entry.condition = match list {
                    [word] => Condition::named(word),
                    _ => None,
                };
                (
                    entry.condition.is_some(),
                    "\"dismantled\" needs one of: intact, wires, looted, poles, construction, messenger_only, bare",
                )
            }
            "dismantled_steady" => {
                let off = match list {
                    ["hang"] => Some(false),
                    ["off"] => Some(true),
                    _ => None,
                };
                entry.remains.steady_off = off.or(entry.remains.steady_off);
                (off.is_some(), "\"dismantled_steady\" needs \"hang\" or \"off\"")
            }
            "dismantled_insulators" => {
                let left = match list {
                    ["strut"] => Some([true, false]),
                    ["stay"] => Some([false, true]),
                    ["both"] => Some([true; 2]),
                    _ => None,
                };
                entry.remains.insulators = left.unwrap_or(entry.remains.insulators);
                (
                    left.is_some(),
                    "\"dismantled_insulators\" needs \"strut\", \"stay\" or \"both\"",
                )
            }
            "dismantled_turn" => {
                let turn = within(-75.0, 75.0);
                entry.remains.turn = turn.or(entry.remains.turn);
                (
                    turn.is_some(),
                    "\"dismantled_turn\" needs one number of degrees, -75 to 75",
                )
            }
            "dismantled_tilt" => {
                return limited(
                    &mut entry.remains.tilt,
                    [-75.0, 75.0],
                    "\"dismantled_tilt\" needs one number of degrees, -75 to 75",
                );
            }
            "sign" => {
                let good = list.split_first().is_some_and(|(sign, rest)| {
                    let variant = |word: &&&str| !["back", "above"].contains(*word);
                    is_sign(sign)
                        && rest.len() <= 3
                        && rest.iter().skip(1).all(|word| ["back", "above"].contains(word))
                        && rest
                            .first()
                            .iter()
                            .all(|word| !variant(word) || ["1", "2", "3"].contains(*word))
                });
                entry.sign = if good { list[0].to_owned() } else { String::new() };
                entry.signs[0] = sign_place(list);
                (
                    good,
                    "\"sign\" needs an indicator (we1, we2a, we3a, we4a-c, we8a-c, we9a-b), then optionally the texture variant, \"back\" and \"above\"",
                )
            }
            "sign2" => {
                // as the first one, without "back": it faces the other way always
                let good = match list {
                    [sign] => is_sign(sign),
                    [sign, more] => is_sign(sign) && ["1", "2", "3", "above"].contains(more),
                    [sign, variant, "above"] => is_sign(sign) && ["1", "2", "3"].contains(variant),
                    _ => false,
                };
                entry.sign2 = if good { list[0].to_owned() } else { String::new() };
                entry.signs[1] = sign_place(list);
                (
                    good,
                    "\"sign2\" needs an indicator (we1, we2a, we3a, we4a-c, we8a-c, we9a-b), then optionally the texture variant and \"above\"",
                )
            }
            "number" => {
                let number = plate_number(list);
                entry.number = number.or(entry.number);
                (number.is_some(), PLATE)
            }
            "foundation" => {
                let chosen = foundation(list);
                entry.foundation = chosen.unwrap_or(entry.foundation);
                (chosen.is_some(), FOUNDATION)
            }
            "guy" => {
                let guy = guy(list).filter(|_| entry.guys.len() < MOST_GUYS);
                entry.guys.extend(guy);
                (guy.is_some(), GUY)
            }
            "stay_hole" => {
                let hole = within(0.0, 50.0);
                entry.trim.stay_hole = hole.map_or(entry.trim.stay_hole, |hole| hole as u32);
                (
                    hole.is_some(),
                    "\"stay_hole\" needs one number: the hole of the stay end the pin goes through, from the eye, from 1",
                )
            }
            "cord_band" => {
                let band = match list {
                    [part, at] => number(at)
                        .filter(|at| at.abs() <= 3.0 + FREE)
                        .map(|at| ((*part).to_owned(), at)),
                    _ => None,
                };
                let good = band.is_some();
                entry.trim.cord_band = band.or_else(|| entry.trim.cord_band.take());
                (
                    good,
                    "\"cord_band\" needs a part and a number from -3 to 3: the band on the strut the cord goes to and its distance from the head clamp (+ towards the pole), metres",
                )
            }
            "lean" => {
                return limited(
                    &mut entry.lean,
                    [-10.0, 10.0],
                    "\"lean\" needs one number of degrees, up to 10",
                );
            }
            "pole_lift" => {
                return limited(
                    &mut entry.pole_lift,
                    [-3.0, 3.0],
                    "\"pole_lift\" needs one number of metres, up to 3: the pole raised (+) or lowered (-) against the rail head",
                );
            }
            "foundation_lift" => {
                return limited(
                    &mut entry.foundation_lift,
                    [-3.0, 3.0],
                    "\"foundation_lift\" needs one number of metres, up to 3: the cast foundation raised (+) or lowered (-) against the pole",
                );
            }
            "stay_shift" => {
                return limited(
                    &mut entry.stay_shift,
                    [-2.5 - FREE, 2.5 + FREE],
                    "\"stay_shift\" needs one number from -2.5 to 2.5: the top mount moved up (+) or down (-), metres",
                );
            }
            "strut_shift" => {
                return limited(
                    &mut entry.strut_shift,
                    [-2.5 - FREE, 2.5 + FREE],
                    "\"strut_shift\" needs one number from -2.5 to 2.5: the bottom (strut) mount moved up (+) or down (-), metres",
                );
            }
            "rope_shift" => {
                return limited(
                    &mut entry.rope_shift,
                    [-2.5 - FREE, 2.5 + FREE],
                    "\"rope_shift\" needs one number from -2.5 to 2.5: the messenger moved along the cantilever, towards the pole (+), metres",
                );
            }
            "turn_by_hand" => {
                return limited(
                    &mut entry.turn,
                    [-30.0 - FREE, 30.0 + FREE],
                    "\"turn_by_hand\" needs one number of degrees, up to 30: the cantilever turned on its hinge",
                );
            }
            "stay_gap" => {
                return limited(
                    &mut entry.trim.stay_gap,
                    [0.0, 2.5 + FREE],
                    "\"stay_gap\" needs one number from 0 to 2.5: the stay clamp from the head clamp along the strut, metres",
                );
            }
            "arms_spread" => {
                return limited(
                    &mut entry.trim.arms_spread,
                    [0.0, 2.5 + FREE],
                    "\"arms_spread\" needs one number from 0 to 2.5: half the spacing of the arms of the set along the track, metres",
                );
            }
            "cord_shift" => {
                return limited(
                    &mut entry.trim.cord_shift,
                    [-2.5 - FREE, 2.5 + FREE],
                    "\"cord_shift\" needs one number from -2.5 to 2.5: the cord clamp moved along the steady arm tube, towards the pole (+), metres",
                );
            }
            _ => return,
        };
        if !good.0 {
            self.fail(good.1);
        }
    }

    pub(super) fn check(&mut self, entry: &mut Suspension, names: &mut HashSet<String>) {
        if entry.at.is_some() || entry.attach.is_some() || entry.rope.is_some() || entry.pole.is_some() {
            if entry.at.is_none() || (entry.attach.is_none() && entry.pole.is_none()) {
                self.fail("explicit points need \"at\" and either \"attach\" or \"pole\"");
            }
            if entry.attach.is_some() && entry.pole.is_some() {
                self.fail("\"attach\" and \"pole\" can't be used together");
            }
            if entry.card == 0 {
                self.fail("explicit points need a \"scheme\"");
            }
            let needs = [
                (!entry.umbrella.is_empty(), "umbrella"),
                (entry.shared_pole, "shared_pole"),
                (entry.spread.is_some(), "spread"),
            ];
            for (there, key) in needs {
                if there && entry.pole.is_none() {
                    self.fail(&format!("\"{key}\" needs a \"pole\""));
                }
            }
        } else {
            if entry.support.is_empty() {
                self.fail("missing \"support\"");
            }
            if entry.holds.iter().all(Vec::is_empty) {
                self.fail("no spans listed under \"messenger\" or \"contact\"");
            }
        }
        if entry.holds[0].len() > 2 {
            self.fail("more than two spans listed under \"messenger\"");
        }
        if !entry.head.name.is_empty() && !names.insert(entry.head.name.clone()) {
            self.fail("duplicate suspension name");
        }
    }
}

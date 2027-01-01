// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_cantilever.cpp
//! Electric traction signs on a bracket: a plate on a flat bar between two of its tubes.

use super::Placed;
use super::build::{Axis, Builder};
use super::plane::{Flat, place};

/// From the eye of a clamp to the corner of a plate, metres.
const MARGIN: f64 = 0.03;
/// The bar beyond the axis of an eye.
const BAR_END: f64 = 0.015;
/// Half the thickness of the bar.
const BAR_HALF: f64 = 0.001;
/// The radius of the rod of a stay.
const ROD: f64 = 0.0069;

/// A plate.
struct Plate {
    /// The diamond alone, and the whole of it with the plate over the diamond.
    romb: f64,
    height: f64,
    /// Its back behind the zero of the model.
    back: f64,
    model: String,
}

struct Sign {
    role: &'static str,
    facing: f64,
    /// Over the strut, not under it.
    above: bool,
    plate: Plate,
    /// Another one on the same bar, facing the other way.
    twin: Option<Plate>,
}

impl Builder<'_> {
    fn plate(&self, key: &str) -> Plate {
        let number = |what: &str| self.given(&format!("{key}_{what}"));
        let height = number("height").unwrap_or(0.762);
        Plate {
            height,
            romb: number("romb").unwrap_or(height),
            back: number("bulge").unwrap_or(0.0),
            model: self
                .input
                .overrides
                .get(&format!("{key}_model"))
                .cloned()
                .unwrap_or_default(),
        }
    }

    /// The signs of the entry; one which doesn't fit is left out.
    pub(super) fn add_signs(&mut self) {
        let has = |key: &str| self.input.overrides.contains_key(key);
        let (first, second) = (has("#sign"), has("#sign2"));
        let facing = |key: &str, usual: f64| match self.input.overrides.get(key) {
            Some(text) => {
                if text == "-1" {
                    -1.0
                } else {
                    1.0
                }
            }
            None => usual,
        };
        let above = |key: &str| self.input.overrides.get(key).is_some_and(|text| text == "1");
        let (up, up2) = (above("#sign_above"), above("#sign2_above"));
        let together = first && second && up == up2;
        let mut signs = Vec::new();
        if first {
            signs.push(Sign {
                role: "sign",
                facing: facing("#sign", 1.0),
                above: up,
                plate: self.plate("#sign"),
                twin: together.then(|| self.plate("#sign2")),
            });
        }
        if second && !together {
            signs.push(Sign {
                role: "sign2",
                facing: facing("#sign2", -1.0),
                above: up2,
                plate: self.plate("#sign2"),
                twin: None,
            });
        }
        for sign in signs {
            let parts = self.out.parts.clone();
            if let Err(why) = self.place_sign(&sign) {
                self.out.parts = parts;
                self.warn(&format!("the indicator doesn't fit, left out ({why})"));
            }
        }
    }

    /// With a margin for the eyes of the clamps; without; and with the plate over the diamond beside the upper tube.
    fn place_sign(&mut self, sign: &Sign) -> Result<(), String> {
        let plate = &sign.plate;
        let height = sign
            .twin
            .as_ref()
            .map_or(plate.height, |twin| plate.height.max(twin.height));
        self.sign_at(sign, height + 2.0 * MARGIN, MARGIN, 0.0)
            .or_else(|_| self.sign_at(sign, height, 0.0, 0.0))
            .or_else(|why| {
                if sign.twin.is_some() || plate.romb >= plate.height {
                    return Err(why);
                }
                self.sign_at(sign, plate.romb, 0.0, 0.039)
            })
    }

    /// The clamps `gap` apart from eye to eye, the corner of the plate `low` over the lower eye, the bar `aside` of the tubes.
    fn sign_at(&mut self, sign: &Sign, gap: f64, low: f64, aside: f64) -> Result<(), String> {
        let clamp = |role: &str, usual: &str| {
            self.input
                .overrides
                .get(role)
                .cloned()
                .unwrap_or_else(|| usual.to_owned())
        };
        let (foot_name, top_name) = (
            clamp("sign_cord_clamp", "4210-02"),
            clamp("sign_clamp", "4760-01"),
        );
        let (lower, upper) = if sign.above {
            ("strut", "stay")
        } else {
            ("steady", "strut")
        };
        let line = |role: &str| {
            let placed = self.out.find(role)?;
            Some((self.lines.get(role)?.axis, placed.clone()))
        };
        let (Some((t, lower_tube)), Some((s, upper_tube))) = (line(lower), line(upper)) else {
            let needed = if sign.above {
                "a strut and a stay"
            } else {
                "a strut and a steady arm"
            };
            return Err(format!("it needs {needed}"));
        };
        let parts = &self.catalogue.parts;
        let foot_part = parts.get(if sign.above { &top_name } else { &foot_name });
        let (Some(foot_part), Some(top_part)) = (foot_part, parts.get(&top_name)) else {
            return Err(format!(
                "parts {foot_name} / {top_name} missing from the catalogue"
            ));
        };
        // on a rod the bar is bent to a hook
        let hook = sign.above && parts.get(&upper_tube.part).is_none_or(|part| part.radius < 0.025);
        let eye = if hook { 0.0 } else { top_part.eye };
        let r = t.origin + t.normal * foot_part.eye + Flat::new(0.0, gap) - s.origin + s.normal * eye;
        let determinant = t.direction.y * s.direction.z - s.direction.y * t.direction.z;
        if determinant.abs() < 1e-6 {
            return Err(format!("the {lower} and the {upper} are parallel"));
        }
        let top = s.at((t.direction.y * r.z - r.y * t.direction.z) / determinant);
        let foot = t.at((s.direction.y * r.z - s.direction.z * r.y) / determinant);
        let on = |tube: &Placed, axis: &Axis, at: Flat| {
            let along = (at - Flat::new(tube.position[1], tube.position[2])).dot(axis.direction);
            parts
                .get(&tube.part)
                .is_some_and(|part| (0.0..=part.length).contains(&along))
        };
        if !on(&lower_tube, &t, foot) {
            return Err(format!(
                "the gap between the {lower} and the {upper} never fits the plate on the {lower}"
            ));
        }
        if !on(&upper_tube, &s, top) {
            return Err(format!("the clamp would be off the {upper}"));
        }
        let rest = Flat::rest(if sign.above { "-z" } else { "+z" });
        self.put(place("sign_cord_clamp", &foot_part.name, foot, t.normal, rest));
        if !hook {
            self.put(place(
                "sign_clamp",
                &top_part.name,
                top,
                s.normal * -1.0,
                Flat::rest("-z"),
            ));
        }
        let corner = foot + t.normal * foot_part.eye;
        let mut aside = if hook { aside.max(ROD + BAR_HALF) } else { aside };
        if let Some(twin) = sign.twin.as_ref().filter(|_| hook) {
            aside = aside.max(ROD + 2.0 * BAR_HALF + twin.back);
        }
        let facing = sign.facing;
        let turned = [0.0, -facing, 0.0, facing, 0.0, 0.0, 0.0, 0.0, 1.0];
        let mut bar = Placed::new(
            "sign_bar",
            "sign_bar",
            [facing * aside, corner.y, corner.z - BAR_END],
        );
        bar.rotation = turned;
        let slope = if s.direction.y.abs() > 1e-6 {
            facing * s.direction.z / s.direction.y
        } else {
            0.0
        };
        let (bend, rise, over) = if hook {
            (aside, slope, 0.0)
        } else {
            (0.0, 0.0, BAR_END)
        };
        bar.scale = [bend, rise, gap + BAR_END + over];
        self.out.parts.push(bar);
        let plate = |role: &str, of: &Plate, x: f64, rotation| {
            let mut placed = Placed::new(role, "sign", [x, corner.y, corner.z + low]);
            placed.model = of.model.clone();
            placed.rotation = rotation;
            placed
        };
        let x = facing * (aside + BAR_HALF + sign.plate.back);
        self.out.parts.push(plate(sign.role, &sign.plate, x, turned));
        if let Some(twin) = &sign.twin {
            let x = facing * (aside - BAR_HALF - twin.back);
            let back = [0.0, facing, 0.0, -facing, 0.0, 0.0, 0.0, 0.0, 1.0];
            self.out.parts.push(plate("sign2", twin, x, back));
        }
        Ok(())
    }
}

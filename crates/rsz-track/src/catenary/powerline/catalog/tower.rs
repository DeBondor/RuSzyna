// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/powerline_catalog.h, world/powerline_catalog.cpp (addLattice)
//! The lattice towers of the catalogue, `pole_lattice <code> ...`. REF has none: this follows entry 206 of the newer original.

use super::entry::{Entry, MM, numbers};

/// The most phases and earth wires of a tower.
const MOST_PHASES: usize = 6;
const MOST_EARTH_WIRES: usize = 2;
/// No size of a tower is over that, metres: one in millimetres is told.
const LARGEST: f64 = 500.0;

/// Where something is fixed on a tower.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TowerPoint {
    /// From the axis across the line, metres.
    pub across: f64,
    /// Over the lowest arm, metres.
    pub up: f64,
}

/// The window of a portal under its beam, metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TowerWindow {
    /// How high the body parts in two.
    pub waist: f64,
    /// Where the window begins, how high.
    pub crotch: f64,
    /// Where it is the widest, how high.
    pub elbow: f64,
    /// How wide it is there.
    pub elbow_width: f64,
    /// Outside the legs at the beam.
    pub head_outer: f64,
    /// Inside them.
    pub head_inner: f64,
}

/// A lattice tower of a line of high voltage.
#[derive(Clone, Debug, PartialEq)]
pub struct Tower {
    /// Kilovolts.
    pub voltage: u32,
    /// Of a portal, whose phases hang from a beam. None: a mast with arms.
    pub window: Option<TowerWindow>,
    /// The conductors are tied off at its arms; otherwise they hang under their strings.
    pub tension: bool,
    /// The lowest arm, or the beam, over the ground, metres.
    pub hang: f64,
    /// Where the strings of the phases are fixed.
    pub phases: Vec<TowerPoint>,
    /// Where the earth wires are.
    pub earth: Vec<TowerPoint>,
    /// The side of its body on the ground, metres.
    pub base: f64,
    /// At its lowest arm; of a portal where it parts in two.
    pub waist: f64,
    /// At its top; of a portal that of the beam along the line.
    pub top: f64,
    /// The depth of an arm at the body, or that of the beam, metres.
    pub arm_depth: f64,
    /// The length of a string with its fittings, metres.
    pub insulator: f64,
    /// The conductors of a phase, 1 to 3.
    pub bundle: u32,
    /// Between them, metres.
    pub spacing: f64,
    /// The span it is designed for, metres; 0 where it isn't told.
    pub span: f64,
    /// The code of the conductor of its phases.
    pub phase_wire: String,
    /// The code of its earth wires.
    pub earth_wire: String,
}

fn points(entry: &mut Entry<'_>, key: &'static str, most: usize) -> Vec<TowerPoint> {
    let text = entry.text(key);
    let point = |part: &str| match numbers(part, ':')?[..] {
        [across, up] if up >= 0.0 => Some(TowerPoint { across, up }),
        _ => None,
    };
    let Some(points) = (text.split('/').map(point)).collect::<Option<Vec<_>>>() else {
        entry.bad(&format!(
            "{key} isn't <across>:<up>/<across>:<up>..., up from 0: {text}"
        ));
        return Vec::new();
    };
    if points.len() > most {
        entry.bad(&format!("{key} are {most} at most"));
    }
    points
}

fn window(entry: &mut Entry<'_>, hang: f64) -> Option<TowerWindow> {
    let text = entry.text("window");
    let sizes = numbers(text, '/').and_then(|sizes| <[f64; 6]>::try_from(sizes).ok());
    let Some(sizes) = sizes.filter(|sizes| sizes.iter().all(|size| *size > 0.0)) else {
        entry.bad(&format!("window is six numbers above 0, a/b/c/d/e/f: {text}"));
        return None;
    };
    let [waist, crotch, elbow, elbow_width, head_outer, head_inner] = sizes;
    if waist >= crotch || crotch >= elbow || elbow >= hang || head_inner >= head_outer {
        entry.bad("the window doesn't fit under the beam");
    }
    Some(TowerWindow {
        waist,
        crotch,
        elbow,
        elbow_width,
        head_outer,
        head_inner,
    })
}

/// The farthest a phase is from the axis, metres.
pub(in crate::catenary::powerline) fn reach(phases: &[TowerPoint]) -> f64 {
    phases
        .iter()
        .fold(0.0, |most, phase| phase.across.abs().max(most))
}

fn highest(points: &[TowerPoint]) -> f64 {
    points.iter().fold(0.0, |most, point| point.up.max(most))
}

impl Tower {
    /// The top of the highest arm, or of the beam, over the ground, metres.
    pub fn arms_top(&self) -> f64 {
        self.hang + highest(&self.phases) + self.arm_depth
    }

    /// The height of the tower: of its highest earth wire, metres.
    pub fn height(&self) -> f64 {
        self.hang + highest(&self.earth)
    }
}

pub(super) fn tower(entry: &mut Entry<'_>) -> Tower {
    let empty = entry.values.iter().filter(|(_, value)| value.is_empty());
    if let Some(key) = empty.map(|(key, _)| *key).min() {
        entry.bad(&format!("\"{key}\" is empty"));
    }
    let voltage = entry.count("voltage", 1.0);
    let hang = entry.positive("hang", 1.0);
    let window = match entry.text("shape") {
        "portal" => window(entry, hang),
        "mast" => None,
        shape => {
            entry.bad(&format!("the shape is mast or portal, not {shape}"));
            None
        }
    };
    let duty = entry.text("duty");
    if !["suspension", "tension"].contains(&duty) {
        entry.bad(&format!("the duty is suspension or tension, not {duty}"));
    }
    let phases = points(entry, "phases", MOST_PHASES);
    let earth = points(entry, "earth", MOST_EARTH_WIRES);
    let sizes = ["base", "waist", "top", "arm", "insulator"].map(|key| entry.positive(key, 1.0));
    let [base, waist, top, arm_depth, insulator] = sizes;
    let bundle = if entry.values.contains_key("bundle") {
        entry.count("bundle", 1.0)
    } else {
        1
    };
    let tower = Tower {
        voltage,
        window,
        tension: duty == "tension",
        hang,
        phases,
        earth,
        base,
        waist,
        top,
        arm_depth,
        insulator,
        bundle,
        spacing: if bundle > 1 {
            entry.positive("spacing", MM)
        } else {
            0.0
        },
        span: entry.value("span", 1.0, 0.0),
        phase_wire: entry.text("phase_wire").to_owned(),
        earth_wire: entry.text("earth_wire").to_owned(),
    };
    check(entry, &tower);
    tower
}

/// Whether the parts of a tower go together; the first of the faults is kept.
fn check(entry: &mut Entry<'_>, tower: &Tower) {
    if tower.bundle > 3 || tower.span < 0.0 {
        entry.bad("the bundle is 1 to 3 conductors, the span isn't below 0");
    }
    let sizes = [
        tower.hang,
        tower.base,
        tower.waist,
        tower.top,
        tower.arm_depth,
        tower.insulator,
        tower.spacing,
    ];
    let mut places = tower.phases.iter().chain(&tower.earth);
    if sizes.iter().any(|size| *size > LARGEST)
        || places.any(|place| place.across.abs() > LARGEST || place.up > LARGEST)
    {
        entry.bad(&format!("a size over {LARGEST} m"));
    }
    if let Some(window) = &tower.window {
        let level = tower.phases.iter().all(|phase| phase.up == 0.0);
        let reach = reach(&tower.phases);
        let widest = window.head_outer.max(window.elbow_width);
        if !level || reach <= 2.0 * tower.arm_depth || 0.5 * widest > reach {
            entry.bad(
                "the phases of a portal hang from its beam, all at its height, the outer ones past twice its depth and not inside its window",
            );
        }
    }
    if tower.insulator >= tower.hang || tower.waist > tower.base {
        entry.bad("its strings reach the ground, or its body is narrower at the foot than at the waist");
    }
    let highest = highest(&tower.phases) + tower.arm_depth;
    if tower.earth.iter().any(|wire| wire.up < highest) {
        entry.bad("an earth wire is lower than the top of the highest arm");
    }
}

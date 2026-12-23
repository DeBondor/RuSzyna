// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/fizsections.cpp, physics/collision.cpp, physics/couplerphysics.h
//! The sections `BuffCoupl.`, `BuffCoupl1.` and `BuffCoupl2.`: the couplers and the buffers.

use rsz_core::{ByEnd, End};

use super::FizDef;
use super::line::Line;
use super::types::Couplings;
use crate::macros::{data, words};

words! {
    /// The kind of the coupler of an end.
    pub enum CouplerKind {
        /// None set up. The original takes any word it doesn't know for this kind.
        None "None",
        /// The joint of two sections of a vehicle.
        Articulated "Articulated",
        /// Neither buffers nor a coupler of its own; the springs follow from the mass.
        Bare "Bare",
        /// A chain.
        Chain "Chain",
        /// A screw coupling.
        Screw "Screw",
        /// An automatic coupler.
        Automatic "Automatic",
    }

    /// The buffers of EN 15551 by their category.
    pub enum BufferCategory {
        /// 105 mm, 30 kJ.
        A,
        /// 105 mm, 50 kJ.
        B,
        /// 105 mm, 70 kJ.
        C,
        /// The long stroke, 150 mm.
        L,
        /// 110 mm, of the coaches.
        Passenger,
    }
}

impl BufferCategory {
    /// The category of the first letter of a name, in either case.
    fn from_letter(name: &str) -> Option<Self> {
        match name.chars().next()?.to_ascii_uppercase() {
            'A' => Some(Self::A),
            'B' => Some(Self::B),
            'C' => Some(Self::C),
            'L' => Some(Self::L),
            'P' => Some(Self::Passenger),
            _ => None,
        }
    }

    /// The stroke [m] and the energy [J] of one buffer.
    pub fn rating(self) -> (f64, f64) {
        match self {
            Self::A => (0.105, 30.0e3),
            Self::B => (0.105, 50.0e3),
            Self::C => (0.105, 70.0e3),
            Self::L => (0.150, 70.0e3),
            Self::Passenger => (0.110, 30.0e3),
        }
    }

    /// The stiffness [N/m] of the two buffers of an end side by side, with a linear spring which takes their energy over
    /// the stroke.
    pub fn linear_stiffness(self) -> f64 {
        let (stroke, energy) = self.rating();
        let end_force = 2.0 * energy / (stroke * (1.0 / 2.0));
        end_force / stroke
    }
}

data! {
    /// The coupler and the buffers of an end. Forces and springs are in N and N/m already.
    pub struct Coupler {
        /// The kind of the coupler.
        pub kind: CouplerKind,
        /// Stiffness of the buffers [N/m].
        pub buffer_stiffness: f64 = 1.0,
        /// Travel of the buffers [m].
        pub buffer_travel: f64 = 0.1,
        /// Strength of the buffers [N].
        pub buffer_force: f64 = 1000.0,
        /// Stiffness of the draw gear [N/m].
        pub draw_stiffness: f64 = 1.0,
        /// Travel of the draw gear [m].
        pub draw_travel: f64 = 0.1,
        /// Rated breaking force of the coupling [N]. The original makes each coupling up to a fifth stronger, by the name of
        /// the vehicle and the end.
        pub draw_force: f64 = 1000.0,
        /// Damping.
        pub beta: f64,
        /// What couples by itself on touching.
        pub automatic: Couplings = Couplings::COUPLER,
        /// What can be coupled at all.
        pub allowed: Couplings = Couplings::COUPLER.with(Couplings::BRAKE_HOSE),
        /// The connections which carry the low voltage power.
        pub power: Couplings = Couplings::POWER_110V.with(Couplings::POWER_24V),
        /// The connection which has to be there for that.
        pub power_coupling: Couplings = Couplings::PERMANENT,
        /// The kind of the control cable; only vehicles of the same one work in multiple.
        pub control_type: String,
        /// What the file gives of the coupler besides.
        pub given: CouplerOverrides,
        /// What the file gives of the crush of the end.
        pub crush: CrushOverrides,
    }

    /// Optional figures of the coupling. Without one the physics takes it from the others.
    pub struct CouplerOverrides {
        /// Play of the coupling of this end [m]; negative for a screw coupling tightened to press the buffers in.
        pub slack: Option<f64>,
        /// Progression of the buffers, 0 linear.
        pub buffers_progression: Option<f64>,
        /// Progression of the draw gear, 0 linear.
        pub draw_gear_progression: Option<f64>,
        /// Force of the unloading curve of the buffers to that of the loading one.
        pub buffers_unloading: Option<f64>,
        /// Force of the unloading curve of the draw gear to that of the loading one.
        pub draw_gear_unloading: Option<f64>,
        /// The force past which the link stretches for good [N].
        pub yield_force: Option<f64>,
        /// The elongation at which the link breaks [m].
        pub breaking_elongation: Option<f64>,
        /// Stiffness of the steel parts past the travel of the springs [N/m].
        pub link_stiffness: Option<f64>,
        /// The force the buffers give under [N].
        pub crush_force: Option<f64>,
        /// Coefficient of restitution of a hit on the springs gone solid.
        pub solid_restitution: Option<f64>,
    }

    /// Optional figures of the crush of an end in a collision. Without one it follows from the kind of the vehicle.
    pub struct CrushOverrides {
        /// The force the end starts to crush at [N].
        pub peak: Option<f64>,
        /// The force it keeps crushing at [N].
        pub plateau: Option<f64>,
        /// The crush the peak drops at [m].
        pub onset: Option<f64>,
        /// The crush it packs down past [m].
        pub densify: Option<f64>,
        /// The growth of the force past `densify`, to the plateau for each metre [1/m].
        pub hardening: Option<f64>,
        /// The most force the end gives at [N].
        pub ceiling: Option<f64>,
        /// The crush it can't go past [m].
        pub limit: Option<f64>,
        /// Built to EN 15227.
        pub crash_zone: Option<bool>,
        /// The end has anticlimbers.
        pub anticlimber: Option<bool>,
        /// The height of the buffers of the empty vehicle over the rail [m].
        pub buffer_height: Option<f64>,
        /// The category of the buffers.
        pub buffers: Option<BufferCategory>,
    }
}

/// `BuffCoupl.` for both ends, or for the end given.
pub(super) fn couplers(def: &mut FizDef, line: &Line, end: Option<End>) {
    // a section for both ends reads over what the front one had
    let mut coupler = def.couplers[end.unwrap_or(End::Front)].clone();
    read(&mut coupler, line, def.body.empty_mass, def.engine.max_force);
    match end {
        Some(end) => def.couplers[end] = coupler,
        None => def.couplers = ByEnd::new(coupler.clone(), coupler),
    }
}

fn read(coupler: &mut Coupler, line: &Line, empty_mass: f64, max_force: f64) {
    coupler.kind = line.word("CType").unwrap_or_default();
    line.set(&mut coupler.draw_stiffness, "kC");
    line.set(&mut coupler.draw_travel, "DmaxC");
    line.set(&mut coupler.draw_force, "FmaxC");
    line.set(&mut coupler.buffer_stiffness, "kB");
    line.set(&mut coupler.buffer_travel, "DmaxB");
    line.set(&mut coupler.buffer_force, "FmaxB");
    line.set(&mut coupler.beta, "beta");
    let set = |target: &mut Couplings, key: &str| {
        if let Some(number) = line.get::<i32>(key) {
            // only AllowedFlag gives a meaning to a negative number
            *target = if key == "AllowedFlag" {
                Couplings::from_number(number)
            } else {
                Couplings(number.cast_unsigned())
            };
        }
    };
    set(&mut coupler.automatic, "AutomaticFlag");
    set(&mut coupler.allowed, "AllowedFlag");
    set(&mut coupler.power_coupling, "PowerCoupling");
    set(&mut coupler.power, "PowerFlag");
    line.set(&mut coupler.control_type, "ControlType");

    let sprung = matches!(
        coupler.kind,
        CouplerKind::Chain | CouplerKind::Screw | CouplerKind::Automatic
    );
    match coupler.kind {
        CouplerKind::Chain | CouplerKind::Screw | CouplerKind::Automatic => {
            coupler.draw_stiffness *= 1000.0;
            coupler.draw_force *= 1000.0;
            coupler.buffer_stiffness *= 1000.0;
            coupler.buffer_force *= 1000.0;
        }
        CouplerKind::Bare => {
            coupler.draw_stiffness = 50.0 * empty_mass + max_force / 0.05;
            coupler.draw_travel = 0.05;
            coupler.draw_force = 100.0 * empty_mass + 2.0 * max_force;
            coupler.buffer_stiffness = 60.0 * empty_mass + max_force / 0.05;
            coupler.buffer_travel = 0.05;
            coupler.buffer_force = 50.0 * empty_mass + 2.0 * max_force;
            coupler.beta = 0.3;
        }
        CouplerKind::Articulated => {
            coupler.draw_stiffness = 4500.0 * 1000.0;
            coupler.draw_force = 850.0 * 1000.0;
            coupler.buffer_stiffness = 9200.0 * 1000.0;
            coupler.buffer_force = 320.0 * 1000.0;
            coupler.beta = 0.55;
            // long enough to carry the whole of the breaking force, or the sections would collide at every step
            coupler.draw_travel = (coupler.draw_force / coupler.draw_stiffness).max(0.05);
            coupler.buffer_travel = (coupler.draw_force / coupler.buffer_stiffness).max(0.05);
        }
        CouplerKind::None => {}
    }

    // the buffers of a category of EN 15551 stand in for the springs given
    let category = line.text("BufferCategory").and_then(|name| {
        let category = BufferCategory::from_letter(name);
        if category.is_none() {
            line.at().warning(format!(
                "BuffCoupl BufferCategory={name}: expected one of A, B, C, L, P"
            ));
        }
        category
    });
    if let Some(category) = category
        && sprung
    {
        coupler.buffer_stiffness = category.linear_stiffness();
        coupler.buffer_travel = category.rating().0;
    }

    let kilo = |key: &str| {
        line.get::<f64>(key)
            .filter(|value| *value > 0.0)
            .map(|value| value * 1000.0)
    };
    coupler.given = CouplerOverrides {
        slack: line.get("Slack"),
        buffers_progression: line.get("ProgB"),
        draw_gear_progression: line.get("ProgC"),
        buffers_unloading: line.get("UnloadB"),
        draw_gear_unloading: line.get("UnloadC"),
        yield_force: kilo("FyieldC"),
        breaking_elongation: line.get("DbreakC"),
        link_stiffness: kilo("kL"),
        crush_force: kilo("FcrushB"),
        solid_restitution: line.get("RestitutionSolid"),
    };
    let number = |key: &str, scale: f64| {
        line.get::<f64>(key)
            .filter(|value| *value >= 0.0)
            .map(|value| value * scale)
    };
    coupler.crush = CrushOverrides {
        peak: number("FcrushPeak", 1000.0),
        plateau: number("FcrushPlateau", 1000.0),
        onset: number("CrushOnset", 1.0),
        densify: number("CrushDensify", 1.0),
        hardening: number("CrushHardening", 1.0),
        ceiling: number("FcrushMax", 1000.0),
        limit: number("CrushLimit", 1.0),
        crash_zone: line.get("CrashZone"),
        anticlimber: line.get("AntiClimber"),
        buffer_height: number("BufferHeight", 1.0),
        buffers: category,
    };
}

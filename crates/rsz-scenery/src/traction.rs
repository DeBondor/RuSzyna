// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Traction.cpp, world/TractionTail.h, world/TractionPower.cpp
//! The overhead line: `node ... traction` and `node ... tractionpowersource`.

use rsz_core::glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::input::{Input, some_name};
use crate::place::Place;
use crate::{Name, Node};

/// What a wire is made of. Only its colour depends on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WireMaterial {
    /// Not drawn as a wire of any metal.
    None,
    /// Green or red, by its age.
    #[default]
    Copper,
    /// Black.
    Aluminium,
}

/// What may be set apart for each end of a span.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpanEnd {
    /// The end of the second messenger wire, in the world.
    pub second_messenger: Option<DVec3>,
    /// The distance between the contact wires where they are held, metres. 0: as the type of the line has it.
    pub spread: f64,
    /// The messenger is held without a stitch wire here.
    pub no_stitch: bool,
}

/// One span of the overhead line.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Traction {
    /// The name and the range it is visible in.
    pub node: Node,
    /// The name of the power source which feeds it, or of a section.
    pub supply: Name,
    /// Volts.
    pub nominal_voltage: f64,
    /// Amperes.
    pub max_current: f64,
    /// Ohms for a metre.
    pub resistivity: f64,
    /// The metal of the wires.
    pub material: WireMaterial,
    /// Thickness of the wires, millimetres.
    pub wire_thickness: f32,
    /// The flags of damage; 128 breaks a pantograph.
    pub damage: i32,
    /// The ends of the contact wire, in the world.
    pub contact: [DVec3; 2],
    /// The ends of the messenger wire, in the world.
    pub messenger: [DVec3; 2],
    /// How much lower than its ends the messenger hangs in the middle of the span, metres.
    pub sag: f64,
    /// How many parts the droppers divide the span into.
    pub sections: u32,
    /// How many wires are drawn.
    pub wires: i32,
    /// Moves the wires to the sides, metres.
    pub wire_offset: f32,
    /// Whether the wires are drawn.
    pub visible: bool,
    /// `parallel`: another span a pantograph may pass on to.
    pub parallel: Option<Name>,
    /// `type`: the symbol of the type of the line, as written.
    pub line_type: Option<Name>,
    /// `tension`: of the messenger and of the contact wires, daN. 0: as the type of the line has it.
    pub tension: [f64; 2],
    /// What is set for the ends.
    pub ends: [SpanEnd; 2],
    /// `pull`: the span is between two pull-offs, from this much of the whole length.
    pub pull: Option<[f64; 2]>,
    /// `gap contact`: a section insulator in the contact wires, metres from the first end.
    pub contact_gap: Option<[f64; 2]>,
    /// `gap messenger`: the same in the messenger.
    pub messenger_gap: Option<[f64; 2]>,
}

impl Traction {
    pub(crate) fn read(node: Node, place: &Place, input: &mut Input<'_>) -> Self {
        let start = input.location();
        let mut span = Self {
            node,
            supply: input.name("the power source of a wire"),
            nominal_voltage: input.value("the voltage of a wire"),
            max_current: input.value("the current of a wire"),
            ..Self::default()
        };
        let resistivity: f32 = input.value("the resistance of a wire");
        // sceneries have 0.01 ohm/km, a more sensible value goes in its place
        let resistivity = if resistivity == 0.01 { 0.075 } else { resistivity };
        span.resistivity = f64::from(resistivity * 0.001);
        input.next();
        span.material = match input.word.as_str() {
            "none" => WireMaterial::None,
            "al" => WireMaterial::Aluminium,
            _ => WireMaterial::Copper,
        };
        span.wire_thickness = input.value("the thickness of a wire");
        span.damage = input.value("the damage of a wire");
        let mut ends = || [(); 2].map(|()| place.moved(input.point("an end of a wire")));
        span.contact = ends();
        span.messenger = ends();
        let least_height: f64 = input.value("the least height of the messenger");
        span.sag = (span.messenger[0].y - span.contact[0].y + span.messenger[1].y - span.contact[1].y) * 0.5
            - least_height;
        let section: f64 = input.value("the distance between the droppers");
        if section != 0.0 {
            // a negative count makes no sense; the conversion keeps an absurd one within its type
            span.sections = (span.contact[0].distance(span.contact[1]) / section) as u32;
        }
        span.wires = input.value("the number of the wires");
        span.wire_offset = input.value("the offset of the wires");
        input.next();
        span.visible = input.is("vis");
        input.next();
        while !input.is("endtraction") {
            if input.word.is_empty() {
                input.missing_end(start, "endtraction");
                break;
            }
            if span.read_option(place, input) {
                input.next();
            }
        }
        span
    }

    /// The option the word read last begins. False when the next word is read already.
    fn read_option(&mut self, place: &Place, input: &mut Input<'_>) -> bool {
        match input.word.as_str() {
            "parallel" => self.parallel = some_name(input.name("the span to pass on to")),
            "type" => self.line_type = some_name(input.cased_name("the type of the line")),
            "rope2" => {
                let end = Self::read_end(input);
                self.ends[end].second_messenger =
                    Some(place.moved(input.point("an end of a messenger wire")));
            }
            "tension" => self.tension = [(); 2].map(|()| input.value("the tension of a wire")),
            "spread" => {
                let end = Self::read_end(input);
                self.ends[end].spread = input.value("the distance between the contact wires");
            }
            "pull" => self.pull = Some([(); 2].map(|()| input.value("the part of a span"))),
            "noy" => {
                input.next();
                let end = match input.word.as_str() {
                    "start" => 0,
                    "end" => 1,
                    // written by hand without its end: the word is an option of its own
                    _ => return false,
                };
                self.ends[end].no_stitch = true;
            }
            "gap" => {
                input.next();
                let messenger = input.is("messenger");
                let gap = Some([(); 2].map(|()| input.value("a section insulator")));
                match messenger {
                    true => self.messenger_gap = gap,
                    false => self.contact_gap = gap,
                }
            }
            // the original passes over anything else, and so do the older versions over the options above
            _ => {}
        }
        true
    }

    fn read_end(input: &mut Input<'_>) -> usize {
        input.next();
        usize::from(input.is("end"))
    }
}

/// What a power source is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerSourceKind {
    /// A substation.
    #[default]
    Supply,
    /// A substation which takes current back from braking vehicles.
    Recuperation,
    /// No source, only a section of the line which can be cut off.
    Section,
}

/// A substation, or a section of the line.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PowerSource {
    /// Its name.
    pub node: Node,
    /// Where it is, in the world.
    pub position: DVec3,
    /// Volts.
    pub nominal_voltage: f64,
    /// Hertz; 0 for direct current.
    pub frequency: f64,
    /// Ohms.
    pub internal_resistance: f64,
    /// Amperes at which the fast breaker opens.
    pub max_current: f64,
    /// Seconds the fast breaker stays open.
    pub fast_breaker_time: f64,
    /// How many times it closes again before the slow one opens.
    pub fast_breaker_repeats: i32,
    /// Seconds the slow breaker stays open.
    pub slow_breaker_time: f64,
    /// What it is.
    pub kind: PowerSourceKind,
}

impl PowerSource {
    pub(crate) fn read(node: Node, place: &Place, input: &mut Input<'_>) -> Self {
        let start = input.location();
        let mut source = Self {
            node,
            position: place.point(input.point("the place of a power source")),
            nominal_voltage: input.value("the voltage of a power source"),
            frequency: input.value("the frequency of a power source"),
            internal_resistance: input.value("the resistance of a power source"),
            max_current: input.value("the current of a power source"),
            fast_breaker_time: input.value("the time of the fast breaker"),
            fast_breaker_repeats: input.value("the repeats of the fast breaker"),
            slow_breaker_time: input.value("the time of the slow breaker"),
            kind: PowerSourceKind::Supply,
        };
        if source.internal_resistance < 0.1 {
            source.internal_resistance = 0.2;
        }
        let mut first = true;
        while input.next() {
            match input.word.as_str() {
                "end" => return source,
                "recuperation" if first => source.kind = PowerSourceKind::Recuperation,
                "section" if first => source.kind = PowerSourceKind::Section,
                _ => {}
            }
            first = false;
        }
        input.missing_end(start, "end");
        source
    }
}

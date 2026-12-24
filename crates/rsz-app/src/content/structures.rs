// SPDX-License-Identifier: MPL-2.0
//! Lines made by types with their poles, and power lines, put together as the scenery is read.

use rsz_scenery::{Entry, Item};
use rsz_text::Diagnostics;
use rsz_track::catenary::powerline::{Catalog, PowerLines};
use rsz_track::catenary::{Catenary, Plans, Poles, Ropes, Supports, Types, Weather, WireShape};
use rsz_vfs::Vfs;

/// The lines made by types.
pub struct TypedLine {
    /// The lines.
    pub catenary: Catenary,
    /// How the wires hang in the weather the scenery begins with.
    pub shape: WireShape,
    /// The poles.
    pub poles: Poles,
    /// The ropes along them.
    pub ropes: Ropes,
}

/// All of it.
#[derive(Default)]
pub struct Structures {
    /// The lines made by types, if there are any.
    pub line: Option<TypedLine>,
    /// The power lines.
    pub power: PowerLines,
    /// How strongly each span of each of them is drawn, pascals.
    stresses: Vec<Vec<f64>>,
}

impl Structures {
    /// Reads those of a scenery, at a temperature in degrees.
    pub fn read(files: &Vfs, entries: &[Entry], temperature: f64, diagnostics: &Diagnostics) -> Self {
        let plans = Plans::read(entries, files, diagnostics);
        let line = (!plans.is_empty()).then(|| {
            let mut faults = Vec::new();
            let types = Types::read(files, "data/", plans.types(), &mut faults);
            for fault in faults {
                tracing::warn!("a type of the overhead line: {fault}");
            }
            let wires = entries
                .iter()
                .filter(|entry| matches!(entry.item, Item::Traction(_)))
                .count();
            let supports = Supports::read(files, "data/");
            let catenary = Catenary::new(plans, types, supports, wires, temperature, diagnostics);
            let weather = Weather {
                temperature,
                ..Weather::default()
            };
            TypedLine {
                shape: WireShape::new(&catenary, &weather),
                poles: catenary.poles(),
                ropes: catenary.ropes(),
                catenary,
            }
        });
        let is_power = |entry: &Entry| matches!(&entry.item, Item::Other { kind, .. } if matches!(&**kind, "powerline" | "powerpole"));
        let power = if entries.iter().any(is_power) {
            let catalog = Catalog::open(files, "data/powerline_catalog.txt").unwrap_or_default();
            PowerLines::new(entries, &catalog, diagnostics)
        } else {
            PowerLines::default()
        };
        let stresses = power
            .lines
            .iter()
            .map(|line| line.what.stresses(temperature, 1.0))
            .collect();
        Self {
            line,
            power,
            stresses,
        }
    }

    /// How strongly a span of a power line is drawn. Nothing where nothing hangs.
    pub fn stress(&self, line: usize, span: usize) -> Option<f64> {
        let stress = *self.stresses.get(line)?.get(span)?;
        (stress > 0.0).then_some(stress)
    }

    /// The spans of the power lines something hangs in.
    pub fn power_spans(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let lines = self.stresses.iter().enumerate();
        lines.flat_map(|(line, spans)| {
            let hung = spans.iter().enumerate().filter(|(_, stress)| **stress > 0.0);
            hung.map(move |(span, _)| (line, span))
        })
    }
}

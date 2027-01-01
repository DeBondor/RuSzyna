// SPDX-License-Identifier: MPL-2.0
//! Lines made by types with their poles, and power lines, put together as the scenery is read.

use std::collections::HashMap;
use std::sync::OnceLock;

use rsz_scenery::{Entry, Item, Name};
use rsz_sim::load::line::read_line;
use rsz_text::Diagnostics;
use rsz_track::catenary::dust::{Dust, DustRails};
use rsz_track::catenary::powerline::PowerLines;
use rsz_track::catenary::{Catenary, Poles, Ropes, Weather, WireShape};
use rsz_track::power_lines::{LampInstance, LampModels, PowerCatalog};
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
    /// How dust and snow lie on all of it.
    pub dust: Dust,
    rails: OnceLock<DustRails>,
}

impl TypedLine {
    /// How high the rails are for each part, for the dust on it. It is looked for when somebody asks first, on a thread of the loading.
    pub fn rails(&self) -> &DustRails {
        self.rails.get_or_init(|| self.catenary.dust_rails(&self.poles))
    }
}

/// All of it.
#[derive(Default)]
pub struct Structures {
    /// The lines made by types, if there are any.
    pub line: Option<TypedLine>,
    /// The power lines.
    pub power: PowerLines,
    /// The models of the lamps on their poles, where the catalogues name some.
    pub lamps: LampModels,
    /// The places of the poles with a name among all poles of the entries, as events count them. Of two with a name the first has it.
    pub pole_names: HashMap<Name, usize>,
    /// Those of all poles, in the order of the poles.
    hung: Vec<LampInstance>,
    /// How strongly each span of each of them is drawn, pascals.
    stresses: Vec<Vec<f64>>,
}

impl Structures {
    /// Reads those of a scenery, at a temperature in degrees.
    pub fn read(files: &Vfs, entries: &[Entry], temperature: f64, diagnostics: &Diagnostics) -> Self {
        let line = read_line(files, entries, temperature, diagnostics).map(|catenary| {
            let weather = Weather {
                temperature,
                ..Weather::default()
            };
            TypedLine {
                shape: WireShape::new(&catenary, &weather),
                poles: catenary.poles(),
                ropes: catenary.ropes(),
                dust: Dust::read(files, diagnostics),
                rails: OnceLock::new(),
                catenary,
            }
        });
        let is_power = |entry: &Entry| matches!(&entry.item, Item::Other { kind, .. } if matches!(&**kind, "powerline" | "powerpole"));
        let poles = entries.iter().filter_map(|entry| match &entry.item {
            Item::Other { kind, node, .. } if &**kind == "powerpole" => Some(node.name.as_ref()),
            _ => None,
        });
        let mut pole_names = HashMap::new();
        for (number, name) in poles.enumerate() {
            if let Some(name) = name {
                pole_names.entry(name.clone()).or_insert(number);
            }
        }
        let (mut power, mut lamps) = (PowerLines::default(), LampModels::default());
        if entries.iter().any(is_power) {
            // the folders of all models are looked through for the catalogues which lie there
            let catalog = PowerCatalog::open(files, files).unwrap_or_default();
            for remark in &catalog.remarks {
                tracing::warn!("{remark}");
            }
            power = PowerLines::new(entries, &catalog.catalog, diagnostics);
            lamps = LampModels::hang(&mut power, &catalog, files, diagnostics);
        }
        let hung = lamps.instances(&power).collect();
        let stresses = power
            .lines
            .iter()
            .map(|line| line.what.stresses(temperature, 1.0))
            .collect();
        Self {
            line,
            power,
            lamps,
            pole_names,
            hung,
            stresses,
        }
    }

    /// The lamps of a pole which are models.
    pub fn lamps_of(&self, pole: usize) -> &[LampInstance] {
        let first = self.hung.partition_point(|lamp| lamp.pole < pole);
        let count = self.hung[first..].partition_point(|lamp| lamp.pole == pole);
        &self.hung[first..first + count]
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

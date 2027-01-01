// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/perfgraphs.cpp, application/driveruipanels.cpp (graph_data)
//! Fixed-capacity rolling history graphs for frame times and vehicle acceleration/jerk.

use crate::model::{Graph, Page, PageKind, Row, Section, State, Table, TableRow};
use crate::text::{Language, number};

/// History length of performance timing graphs (matches C++ `perfgraph_panel::history`).
pub const PERF_HISTORY: usize = 400;
/// History length of acceleration and jerk graphs (matches C++ `debug_panel::graph_data::data`).
pub const ACC_HISTORY: usize = 150;
/// Hard ceiling on any ring buffer capacity, preventing allocation by a hostile count.
pub const MAX_HISTORY: usize = 1024;
/// Hard ceiling on the number of distinct timing series tracked at once.
pub const MAX_SERIES: usize = 64;
/// Hard ceiling on the byte length of a series name.
const MAX_SERIES_NAME: usize = 64;

/// The 12 standard timer names from `widgets/perfgraphs.h`.
pub const STANDARD_TIMERS: [&str; 12] = [
    "gfx_total",
    "gfx_color",
    "gfx_shadows",
    "gfx_reflections",
    "gfx_swap",
    "gfx_gui",
    "gfx_animate",
    "sim_total",
    "sim_dynamics",
    "sim_events",
    "sim_ai",
    "mainloop_total",
];

/// Summary statistics over a series of samples.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GraphStats {
    /// Most recent sample.
    pub last: f32,
    /// Smallest sample.
    pub min: f32,
    /// Arithmetic mean.
    pub average: f32,
    /// 99th percentile.
    pub p99: f32,
    /// Largest sample.
    pub peak: f32,
}

/// Bounded ring buffer of floating-point samples.
#[derive(Clone, Debug, PartialEq)]
pub struct RingGraph {
    samples: Vec<f32>,
    capacity: usize,
    pos: usize,
    count: usize,
    /// Upper y-axis bound shown by the plot.
    pub range: f32,
}

impl RingGraph {
    /// Creates a new ring buffer with capacity clamped to `1..=MAX_HISTORY`.
    pub fn new(capacity: usize, range: f32) -> Self {
        let capacity = capacity.clamp(1, MAX_HISTORY);
        let range = if range.is_finite() && range > 0.0 {
            range
        } else {
            50.0
        };
        Self {
            samples: Vec::new(),
            capacity,
            pos: 0,
            count: 0,
            range,
        }
    }

    /// Appends one sample. Non-finite values are clamped to `0.0`.
    pub fn push(&mut self, value: f32) {
        let value = if value.is_finite() { value } else { 0.0 };
        if self.samples.len() < self.capacity {
            // Allocate lazily only when samples are actually pushed (closed graphs allocate nothing).
            self.samples.resize(self.capacity, 0.0);
        }
        self.samples[self.pos] = value;
        self.pos = (self.pos + 1) % self.capacity;
        if self.count < self.capacity {
            self.count += 1;
        }
    }

    /// Clears all samples while keeping the configured capacity and range.
    pub fn clear(&mut self) {
        self.samples.clear();
        self.pos = 0;
        self.count = 0;
    }

    /// Number of samples currently recorded.
    pub fn len(&self) -> usize {
        self.count
    }

    /// Whether no sample has been pushed yet.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Samples ordered from oldest to newest.
    pub fn ordered(&self) -> Vec<f32> {
        if self.count == 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(self.count);
        if self.count < self.capacity {
            out.extend_from_slice(&self.samples[..self.count]);
        } else {
            out.extend_from_slice(&self.samples[self.pos..]);
            out.extend_from_slice(&self.samples[..self.pos]);
        }
        out
    }

    /// Computes summary statistics over recorded samples.
    pub fn stats(&self) -> Option<GraphStats> {
        let ordered = self.ordered();
        stats_of(&ordered)
    }

    /// Builds a [`Graph`] snapshot ready for rendering.
    pub fn to_graph(&self, key: &'static str, series_name: Option<String>, unit: &'static str) -> Graph {
        let samples = self.ordered();
        let stats = stats_of(&samples);
        Graph {
            key,
            series_name,
            unit,
            min: 0.0,
            max: self.range,
            samples,
            last: stats.map(|s| s.last),
            average: stats.map(|s| s.average),
            p99: stats.map(|s| s.p99),
            peak: stats.map(|s| s.peak),
        }
    }
}

/// Computes summary statistics for a plain slice of numbers.
pub fn stats_of(values: &[f32]) -> Option<GraphStats> {
    if values.is_empty() {
        return None;
    }
    let mut finite: Vec<f32> = values
        .iter()
        .copied()
        .take(MAX_HISTORY)
        .filter(|v| v.is_finite())
        .collect();
    if finite.is_empty() {
        return None;
    }
    let last = *finite.last()?;
    let sum: f64 = finite.iter().map(|v| f64::from(*v)).sum();
    let average = (sum / finite.len() as f64) as f32;
    finite.sort_by(f32::total_cmp);
    let min = finite[0];
    let peak = *finite.last()?;
    let p99_idx = (finite.len() * 99 / 100).min(finite.len() - 1);
    let p99 = finite[p99_idx];
    Some(GraphStats {
        last,
        min,
        average,
        p99,
        peak,
    })
}

/// Builds a [`Graph`] directly from a plain list of numbers (bounded by [`MAX_HISTORY`]).
pub fn graph_from_numbers(name: &str, samples: &[f32], range: f32, unit: &'static str) -> Graph {
    let take_start = samples.len().saturating_sub(MAX_HISTORY);
    let cleaned: Vec<f32> = samples[take_start..]
        .iter()
        .map(|v| if v.is_finite() { *v } else { 0.0 })
        .collect();
    let stats = stats_of(&cleaned);
    let max = if range.is_finite() && range > 0.0 {
        range
    } else {
        50.0
    };
    Graph {
        key: "panels.perf.graph",
        series_name: Some(truncate_name(name)),
        unit,
        min: 0.0,
        max,
        samples: cleaned,
        last: stats.map(|s| s.last),
        average: stats.map(|s| s.average),
        p99: stats.map(|s| s.p99),
        peak: stats.map(|s| s.peak),
    }
}

/// One named timing channel inside [`FrameGraphs`].
#[derive(Clone, Debug, PartialEq)]
struct Series {
    name: String,
    ring: RingGraph,
}

/// Rolling history of named frame/subsystem timings (port of `widgets/perfgraphs.cpp`).
#[derive(Clone, Debug, PartialEq)]
pub struct FrameGraphs {
    series: Vec<Series>,
    /// Index of the selected timer.
    pub selected: usize,
    /// Upper y-axis range \[ms\], 0.1..250.0.
    pub range: f32,
}

impl Default for FrameGraphs {
    fn default() -> Self {
        Self {
            series: Vec::new(),
            selected: 0,
            range: 50.0,
        }
    }
}

impl FrameGraphs {
    /// Creates an empty tracker with default 50 ms range.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records one frame's measurements from a plain slice of `(name, milliseconds)`.
    /// New channel names are added up to [`MAX_SERIES`]; hostile counts beyond that are ignored.
    pub fn push_frame(&mut self, samples: &[(&str, f32)]) {
        for &(name, ms) in samples.iter().take(MAX_SERIES) {
            let short = truncate_name(name);
            if let Some(existing) = self.series.iter_mut().find(|s| s.name == short) {
                existing.ring.range = self.range;
                existing.ring.push(ms);
            } else if self.series.len() < MAX_SERIES {
                let mut ring = RingGraph::new(PERF_HISTORY, self.range);
                ring.push(ms);
                self.series.push(Series { name: short, ring });
            }
        }
    }

    /// Records one sample for a single named channel.
    pub fn push_sample(&mut self, name: &str, ms: f32) {
        self.push_frame(&[(name, ms)]);
    }

    /// Sets the upper plot range \[ms\], clamped to `0.1..=250.0` as in C++.
    pub fn set_range(&mut self, range: f32) {
        if range.is_finite() {
            self.range = range.clamp(0.1, 250.0);
            for series in &mut self.series {
                series.ring.range = self.range;
            }
        }
    }

    /// Selects a timer by index.
    pub fn select(&mut self, index: usize) {
        if index < self.series.len() {
            self.selected = index;
        }
    }

    /// Names of all tracked series.
    pub fn names(&self) -> Vec<String> {
        self.series.iter().map(|s| s.name.clone()).collect()
    }

    /// Clears all recorded samples.
    pub fn clear(&mut self) {
        self.series.clear();
        self.selected = 0;
    }

    /// Forgets the samples, but not which timer is selected.
    pub(crate) fn forget(&mut self) {
        for series in &mut self.series {
            series.ring.clear();
        }
    }

    /// Builds the [`PageKind::Performance`] page from the recorded history.
    pub fn to_page(&self, language: Language) -> Page {
        let mut sections = Vec::new();
        let mut main = Section::new("panels.perf.section");

        if self.series.is_empty() {
            main.notice = Some("panels.perf.empty");
            sections.push(main);
            return Page {
                kind: PageKind::Performance,
                title_key: PageKind::Performance.title_key(),
                subtitle: None,
                sections,
            };
        }

        let selected = self.selected.min(self.series.len() - 1);
        let current = &self.series[selected];
        let mut ring = current.ring.clone();
        ring.range = self.range;
        let graph = ring.to_graph("panels.perf.graph", Some(current.name.clone()), "ms");

        if let Some(stats) = ring.stats() {
            let state = if stats.last > self.range {
                State::Fault
            } else if stats.last > self.range * 0.8 {
                State::Warning
            } else {
                State::Fine
            };
            main.rows
                .push(Row::number("panels.perf.last", f64::from(stats.last), 2, "ms").with_state(state));
            main.rows
                .push(Row::number("panels.perf.avg", f64::from(stats.average), 2, "ms"));
            main.rows
                .push(Row::number("panels.perf.p99", f64::from(stats.p99), 2, "ms"));
            main.rows
                .push(Row::number("panels.perf.peak", f64::from(stats.peak), 2, "ms"));
            main.rows
                .push(Row::number("panels.perf.min", f64::from(stats.min), 2, "ms"));
        }
        main.graphs.push(graph);
        main.commands.push(crate::model::CommandItem {
            key: "panels.perf.timer",
            detail: None,
            kind: crate::model::ControlKind::Choice {
                selected,
                options: self.names(),
            },
            command: crate::model::PanelCommand::SelectTimer(selected),
            enabled: true,
        });
        main.commands.push(crate::model::CommandItem {
            key: "panels.perf.range",
            detail: None,
            kind: crate::model::ControlKind::Slider {
                value: f64::from(self.range),
                min: 0.1,
                max: 250.0,
                decimals: 1,
                logarithmic: false,
                unit: "ms",
            },
            command: crate::model::PanelCommand::SetTimerRange(self.range),
            enabled: true,
        });
        sections.push(main);

        // Summary table of all series
        let mut overview = Section::new("panels.perf.all_timers");
        let mut rows = Vec::with_capacity(self.series.len());
        for (idx, series) in self.series.iter().enumerate() {
            if let Some(stats) = series.ring.stats() {
                let state = if stats.last > self.range {
                    State::Fault
                } else if stats.last > self.range * 0.8 {
                    State::Warning
                } else {
                    State::Fine
                };
                rows.push(TableRow {
                    cells: vec![
                        series.name.clone(),
                        number(stats.last.into(), 2, language),
                        number(stats.average.into(), 2, language),
                        number(stats.p99.into(), 2, language),
                        number(stats.peak.into(), 2, language),
                    ],
                    state,
                    id: Some(idx as u64),
                });
            }
        }
        overview.tables.push(Table {
            key: "panels.perf.all_timers",
            columns: vec![
                "panels.perf.col_timer",
                "panels.perf.col_last",
                "panels.perf.col_avg",
                "panels.perf.col_p99",
                "panels.perf.col_peak",
            ],
            rows,
        });
        sections.push(overview);

        Page {
            kind: PageKind::Performance,
            title_key: PageKind::Performance.title_key(),
            subtitle: Some(current.name.clone()),
            sections,
        }
    }

    /// Builds a [`PageKind::Performance`] page directly from plain slices of numbers.
    pub fn from_plain_series(series: &[(&str, &[f32])], selected: usize, range: f32) -> Page {
        let mut tracker = Self::new();
        tracker.set_range(range);
        for &(name, samples) in series.iter().take(MAX_SERIES) {
            let start = samples.len().saturating_sub(PERF_HISTORY);
            for &value in &samples[start..] {
                tracker.push_sample(name, value);
            }
        }
        tracker.select(selected);
        tracker.to_page(Language::English)
    }
}

/// Lateral acceleration and jerk ring buffers (from `debug_panel::update_section_vehicle`).
#[derive(Clone, Debug, PartialEq)]
pub struct MotionGraphs {
    /// Lateral acceleration `AccN` \[m/s²\].
    pub acc: RingGraph,
    /// Lateral jerk `d(AccN)/dt` \[m/s³\].
    pub jerk: RingGraph,
    last_time: Option<f64>,
    last_acc_n: f32,
}

impl Default for MotionGraphs {
    fn default() -> Self {
        Self {
            acc: RingGraph::new(ACC_HISTORY, 25.0),
            jerk: RingGraph::new(ACC_HISTORY, 25.0),
            last_time: None,
            last_acc_n: 0.0,
        }
    }
}

impl MotionGraphs {
    /// Appends one sample of `AccN` at simulation `time` \[s\].
    pub fn record(&mut self, time: f64, acc_n: f64) {
        if !time.is_finite() || !acc_n.is_finite() {
            return;
        }
        let acc_f32 = acc_n as f32;
        if let Some(prev_time) = self.last_time {
            let dt = time - prev_time;
            if dt > 1e-6 {
                let jerk = (acc_n - f64::from(self.last_acc_n)) / dt;
                self.jerk.push(jerk as f32);
                self.acc.push(acc_f32);
            }
        }
        self.last_acc_n = acc_f32;
        self.last_time = Some(time);
    }

    /// Resets the recorded history (e.g. when switching the focused vehicle).
    pub fn clear(&mut self) {
        self.acc.clear();
        self.jerk.clear();
        self.last_time = None;
        self.last_acc_n = 0.0;
    }

    /// Sets the acceleration graph range, clamped to `0.5..=60.0` as in C++.
    pub fn set_acc_range(&mut self, range: f32) {
        if range.is_finite() {
            self.acc.range = range.clamp(0.5, 60.0);
        }
    }

    /// Sets the jerk graph range, clamped to `0.5..=60.0` as in C++.
    pub fn set_jerk_range(&mut self, range: f32) {
        if range.is_finite() {
            self.jerk.range = range.clamp(0.5, 60.0);
        }
    }
}

fn truncate_name(raw: &str) -> String {
    let mut end = raw.len().min(MAX_SERIES_NAME);
    while !raw.is_char_boundary(end) {
        end -= 1;
    }
    raw[..end].to_owned()
}

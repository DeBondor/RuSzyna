// SPDX-License-Identifier: MPL-2.0
//! Data structures for every panel page: sections, rows, tables, graphs and commands.

use rsz_core::glam::DVec3;
use rsz_core::{End, MemCellId, PlayerId, VehicleId};
use rsz_physics::settings::CouplerModel;
use serde::{Deserialize, Serialize};

use crate::text::{Language, number, translate};

/// Which debug or telemetry page is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(u8)]
pub enum PageKind {
    /// Vehicle overview, devices, transfers, controllers, forces, motion, energy, mini indicators and AccN/jerk graphs.
    Vehicle = 0,
    /// Induction motor tables, generator set and diesel/hydraulic transmission parameters.
    Engine = 1,
    /// Air brakes, cylinders, pipes, reservoirs, consist pressures, blending and brake weather.
    Brakes = 2,
    /// AI driver orders, distances, velocity restrictions, braking parameters, driving flags and scan table.
    Driver = 3,
    /// Nearest coupler state and live physical coupler parameter tuning.
    Couplers = 4,
    /// Substations, catenary DC feeders/breakers and active vehicle power draw.
    Power = 5,
    /// Queued scenery events with text and vehicle filters.
    Events = 6,
    /// Scenery memory cells with search filter and interactive value editor.
    Cells = 7,
    /// Weather physics switches, sliders, open-air railhead state and effects on the driven vehicle.
    WeatherPhysics = 8,
    /// Scenario environment, vehicle counts, camera and non-OpenGL renderer statistics.
    Scenario = 9,
    /// List of trains/vehicles with quick selection.
    VehicleList = 10,
    /// Frame and subsystem timing graphs with range slider and summary statistics.
    Performance = 11,
}

impl PageKind {
    /// All pages in display order.
    pub const ALL: [Self; 12] = [
        Self::Vehicle,
        Self::Engine,
        Self::Brakes,
        Self::Driver,
        Self::Couplers,
        Self::Power,
        Self::Events,
        Self::Cells,
        Self::WeatherPhysics,
        Self::Scenario,
        Self::VehicleList,
        Self::Performance,
    ];

    /// Total number of page kinds.
    pub const COUNT: usize = Self::ALL.len();

    /// Index into fixed-size arrays indexed by page kind.
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Translation key for this page's title.
    pub const fn title_key(self) -> &'static str {
        match self {
            Self::Vehicle => "panels.page.vehicle",
            Self::Engine => "panels.page.engine",
            Self::Brakes => "panels.page.brakes",
            Self::Driver => "panels.page.driver",
            Self::Couplers => "panels.page.couplers",
            Self::Power => "panels.page.power",
            Self::Events => "panels.page.events",
            Self::Cells => "panels.page.cells",
            Self::WeatherPhysics => "panels.page.weather_physics",
            Self::Scenario => "panels.page.scenario",
            Self::VehicleList => "panels.page.vehicle_list",
            Self::Performance => "panels.page.performance",
        }
    }
}

/// Visual severity of a row, indicator or table entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum State {
    /// Normal / healthy.
    #[default]
    Fine,
    /// Attention needed / degraded / waiting / caution.
    Warning,
    /// Damaged / tripped / broken / fault / alarm.
    Fault,
}

/// Typed value carried by a [`Row`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Value {
    /// Plain text (names, formatted flags, composite descriptions).
    Text(String),
    /// A translation key to look up via [`crate::translate`].
    Translated(&'static str),
    /// Floating-point measurement with recommended decimal places.
    Number {
        /// Numeric value.
        value: f64,
        /// Recommended fraction digits.
        decimals: u8,
    },
    /// Whole number.
    Integer(i64),
    /// Boolean state.
    Flag(bool),
    /// Pair of related numbers (e.g. front/rear blowers or main/actual notch).
    Pair([f64; 2], u8),
    /// 3D coordinates or vector.
    Vec3([f64; 3], u8),
    /// Hexadecimal bitfield with minimum hex digits.
    Hex(u32, u8),
    /// Absent / not applicable.
    None,
}

impl Value {
    /// The value as a player reads it, without its unit.
    pub fn text(&self, language: Language) -> String {
        let all = |values: &[f64], decimals: u8, between: &str| {
            let texts: Vec<String> = values
                .iter()
                .map(|value| number(*value, decimals.into(), language))
                .collect();
            texts.join(between)
        };
        let word = |key| translate(key, language).unwrap_or(key).to_owned();
        match self {
            Self::Text(text) => text.clone(),
            Self::Translated(key) => word(key),
            Self::Number { value, decimals } => number(*value, (*decimals).into(), language),
            Self::Integer(value) => value.to_string().replace('-', "−"),
            Self::Flag(on) => word(if *on {
                "panels.common.yes"
            } else {
                "panels.common.no"
            }),
            Self::Pair(values, decimals) => all(values, *decimals, " / "),
            // the numbers have a comma of their own in Polish
            Self::Vec3(values, decimals) => all(values, *decimals, "; "),
            Self::Hex(bits, digits) => format!("{bits:0width$x}", width = usize::from(*digits)),
            Self::None => "–".to_owned(),
        }
    }
}

/// One labelled datum inside a [`Section`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Row {
    /// Translation key for the row's label.
    pub key: &'static str,
    /// Optional dynamic qualifier (vehicle name, pantograph index, substation name).
    pub label: Option<String>,
    /// Value of the row.
    pub value: Value,
    /// Physical unit (`"km/h"`, `"bar"`, `"kN"`, `""`, ...).
    pub unit: &'static str,
    /// Health / alert state.
    pub state: State,
}

impl Row {
    /// Creates a row with `State::Fine` and no extra label.
    pub fn new(key: &'static str, value: Value, unit: &'static str) -> Self {
        Self {
            key,
            label: None,
            value,
            unit,
            state: State::Fine,
        }
    }

    /// Creates a numeric row.
    pub fn number(key: &'static str, value: f64, decimals: u8, unit: &'static str) -> Self {
        Self::new(key, Value::Number { value, decimals }, unit)
    }

    /// Creates a text row.
    pub fn text(key: &'static str, text: impl Into<String>, unit: &'static str) -> Self {
        Self::new(key, Value::Text(text.into()), unit)
    }

    /// Creates a translated-word row.
    pub fn translated(key: &'static str, value_key: &'static str, state: State) -> Self {
        Self {
            key,
            label: None,
            value: Value::Translated(value_key),
            unit: "",
            state,
        }
    }

    /// Sets the [`State`] on this row.
    pub fn with_state(mut self, state: State) -> Self {
        self.state = state;
        self
    }

    /// Attaches a dynamic qualifier label.
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}

/// One row of a [`Table`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRow {
    /// Column cells in the order of [`Table::columns`].
    pub cells: Vec<String>,
    /// Severity of the row.
    pub state: State,
    /// Optional identifier (e.g. `VehicleId.0`, `MemCellId.0`, `EventId.0`) for selection commands.
    pub id: Option<u64>,
}

/// Tabular data (scan table, power grid, event queue, memory cells, vehicle list, induction motor).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Table {
    /// Translation key for the table heading.
    pub key: &'static str,
    /// Translation keys for the column headers.
    pub columns: Vec<&'static str>,
    /// Rows of the table.
    pub rows: Vec<TableRow>,
}

/// Rolling history graph for time-series values (frame times, lateral acceleration, jerk).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    /// Translation key for the graph title.
    pub key: &'static str,
    /// Optional series name (for dynamically named timing channels).
    pub series_name: Option<String>,
    /// Unit of samples (`"ms"`, `"m/s²"`, `"m/s³"`).
    pub unit: &'static str,
    /// Lower y-axis bound.
    pub min: f32,
    /// Upper y-axis bound.
    pub max: f32,
    /// Samples ordered from oldest to newest.
    pub samples: Vec<f32>,
    /// Most recent sample, if any.
    pub last: Option<f32>,
    /// Arithmetic mean of samples, if any.
    pub average: Option<f32>,
    /// 99th percentile of samples, if any.
    pub p99: Option<f32>,
    /// Peak (maximum) sample, if any.
    pub peak: Option<f32>,
}

/// Interactive widget specification for a [`CommandItem`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ControlKind {
    /// Push button.
    Button,
    /// Boolean checkbox / switch.
    Toggle {
        /// Current state.
        value: bool,
    },
    /// Continuous numeric slider.
    Slider {
        /// Current value in display units.
        value: f64,
        /// Minimum allowed value.
        min: f64,
        /// Maximum allowed value.
        max: f64,
        /// Fraction digits for display.
        decimals: u8,
        /// Whether the UI should present a logarithmic scale.
        logarithmic: bool,
        /// Unit label.
        unit: &'static str,
    },
    /// Combo / selector among named options.
    Choice {
        /// Currently selected index.
        selected: usize,
        /// Option labels (either translation keys or plain names).
        options: Vec<String>,
    },
    /// Editable text box.
    TextInput {
        /// Current text.
        value: String,
        /// Placeholder translation key.
        placeholder_key: &'static str,
    },
    /// Editable numeric input.
    NumberInput {
        /// Current value.
        value: f64,
        /// Unit label.
        unit: &'static str,
    },
}

/// Editable field of a physical coupler's [`rsz_dynamics::coupler::EndParameters`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CouplerField {
    /// Play in tension \[mm\], -100..300.
    SlackMm,
    /// Viscous damping \[kN·s/m\], 0..1000.
    DampingKnSPerM,
    /// Buffer spring stiffness \[kN/m\], 100..50000.
    BuffersStiffnessKnPerM,
    /// Buffer spring travel \[mm\], 5..300.
    BuffersTravelMm,
    /// Buffer spring progression, 0..0.9.
    BuffersProgression,
    /// Buffer unloading ratio, 0.05..1.0.
    BuffersUnloading,
    /// Draw gear spring stiffness \[kN/m\], 100..50000.
    DrawGearStiffnessKnPerM,
    /// Draw gear spring travel \[mm\], 5..300.
    DrawGearTravelMm,
    /// Draw gear spring progression, 0..0.9.
    DrawGearProgression,
    /// Draw gear unloading ratio, 0.05..1.0.
    DrawGearUnloading,
    /// Link ultimate breaking force \[kN\], 10..5000.
    LinkUltimateKn,
    /// Link yield force \[kN\], 10..5000.
    LinkYieldKn,
    /// Permanent stretch to break \[mm\], 1..200.
    LinkStretchToBreakMm,
    /// Steel link stiffness \[kN/m\], 1000..2000000.
    LinkStiffnessKnPerM,
    /// Buffer crush force \[kN\], 100..10000.
    CrushForceKn,
    /// Solid hit restitution coefficient, 0.05..0.95.
    SolidRestitution,
}

/// Field of a railhead in the weather physics panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RailheadField {
    /// Surface water, 0..1.
    Water,
    /// Dry-spell dirt, 0..1.
    Dirt,
    /// Ice / frost, 0..1.
    Ice,
    /// Crushed leaves, 0..1.
    Leaves,
}

/// Which field of a memory cell is ticked for editing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CellField {
    /// Text string.
    Text,
    /// First number.
    Value1,
    /// Second number.
    Value2,
}

/// Typed command offered by a panel page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PanelCommand {
    /// Select a vehicle as the active target for vehicle/engine/brakes/driver panels.
    SelectVehicle(VehicleId),
    /// Back to the vehicle of the player: none is selected any more.
    FollowPlayer,
    /// Toggle showing all vehicles vs only vehicles with drivers in the vehicle list.
    SetVehicleListAll(bool),
    /// Stop and repair the consist (`resetconsist`).
    RepairConsist(VehicleId),
    /// Repair a broken coupler (`repaircoupler`).
    RepairCoupler {
        /// Vehicle owning the coupler.
        vehicle: VehicleId,
        /// End of the vehicle.
        end: End,
    },
    /// Send a radio-stop at the vehicle's position.
    RadioStop(VehicleId),
    /// Return the consist to its initial track and repair it.
    ResetPosition(VehicleId),
    /// Refill the main reservoir to 8 bar.
    FillMainReservoir(VehicleId),
    /// Refill the generator set's fuel tank.
    RefuelGenset(VehicleId),
    /// Pull the alarm chain / rupture the brake pipe.
    RuptureBrakePipe(VehicleId),
    /// Pull or release the brake releasers along the consist.
    ConsistReleaser {
        /// Vehicle of the consist.
        vehicle: VehicleId,
        /// True to pull, false to release.
        pull: bool,
    },
    /// Shift a standing consist along its track by `metres`.
    ShiftConsist {
        /// Vehicle of the consist.
        vehicle: VehicleId,
        /// Distance \[m\].
        metres: f64,
    },
    /// Toggle showing detailed pantograph wire / power source info.
    SetDebugTraction(bool),
    /// Switch the coupler physics model (`Linear`, `Marked`, `All`).
    SetCouplerModel(CouplerModel),
    /// Enable or disable crash damage.
    SetCrashDamage(bool),
    /// Toggle applying coupler parameter edits to both ends of the pair.
    SetCouplerBothEnds(bool),
    /// Edit a numeric physical coupler parameter.
    SetCouplerParameter {
        /// Vehicle.
        vehicle: VehicleId,
        /// End.
        end: End,
        /// Which parameter.
        field: CouplerField,
        /// New value in display units.
        value: f64,
    },
    /// Toggle whether a coupler's link can break.
    SetCouplerBreakable {
        /// Vehicle.
        vehicle: VehicleId,
        /// End.
        end: End,
        /// Whether the link can break.
        breakable: bool,
    },
    /// Reset permanent plastic elongation on a coupler pair.
    ResetCouplerStretch {
        /// Vehicle.
        vehicle: VehicleId,
        /// End.
        end: End,
    },
    /// Toggle a boolean switch in `rsz_dynamics::weather::Settings`.
    SetWeatherPhysicsSwitch {
        /// `eu07.ini` key from `rsz_dynamics::weather::SWITCHES`.
        key: String,
        /// New switch state.
        value: bool,
    },
    /// Change a numeric slider in `rsz_dynamics::weather::Settings`.
    SetWeatherPhysicsNumber {
        /// `eu07.ini` key from `rsz_dynamics::weather::NUMBERS`.
        key: String,
        /// New value.
        value: f32,
    },
    /// Restore all weather physics settings to their defaults.
    ResetWeatherPhysicsDefaults,
    /// Set the snow and railhead time scale (1..600).
    SetSnowTimeScale(f32),
    /// Request changing a railhead contamination slider.
    SetRailhead {
        /// Which surface field.
        field: RailheadField,
        /// New value, 0..1.
        value: f32,
    },
    /// Update the event queue search filter.
    SetEventSearch(String),
    /// Filter event queue to the active vehicle only.
    SetEventActiveVehicleOnly(bool),
    /// Update the memory cells search filter.
    SetCellSearch(String),
    /// Toggle searching inside memory cell text values as well as names.
    SetCellSearchInTexts(bool),
    /// Select a memory cell for editing.
    SelectCell(Option<MemCellId>),
    /// Toggle whether a cell field is written on [`Self::ApplyCellEdit`].
    SetCellEditFlag {
        /// Which field.
        field: CellField,
        /// Enabled state.
        enabled: bool,
    },
    /// Set the draft text for the selected memory cell.
    SetCellEditText(String),
    /// Set draft numeric value 1 (index 0) or 2 (index 1) for the selected memory cell.
    SetCellEditValue {
        /// 0 for value 1, 1 for value 2.
        index: u8,
        /// Draft value.
        value: f64,
    },
    /// Toggle adding instead of replacing values when updating a memory cell.
    SetCellAddMode(bool),
    /// Commit the ticked edits to the selected memory cell.
    ApplyCellEdit,
    /// Reload the draft editor fields from the selected memory cell.
    ReloadSelectedCell,
    /// Write all memory cells to the log.
    LogAllCells,
    /// Set fog end distance \[m\], 10..25000.
    SetFogRange(f32),
    /// Set air temperature \[°C\], -35..40.
    SetAirTemperature(f32),
    /// Set cloud cover / overcast, 0..2.
    SetOvercast(f32),
    /// Set day of year, 1..365.
    SetDayOfYear(u16),
    /// Set time of day in minutes since midnight, 0..1439.
    SetTimeOfDay(u16),
    /// Select which timing series is plotted in the performance panel.
    SelectTimer(usize),
    /// Set the y-axis upper range \[ms\] of the performance graph.
    SetTimerRange(f32),
    /// Set the y-axis upper range \[m/s²\] of the lateral acceleration graph.
    SetAccRange(f32),
    /// Set the y-axis upper range \[m/s³\] of the lateral jerk graph.
    SetJerkRange(f32),
}

/// One interactive control offered by a section.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommandItem {
    /// Translation key for the control label.
    pub key: &'static str,
    /// Optional tooltip or configuration key (such as `"physics.weather.wet"`).
    pub detail: Option<String>,
    /// Control type and current value.
    pub kind: ControlKind,
    /// Command emitted when the user activates or changes the control.
    pub command: PanelCommand,
    /// Whether the control can be used right now.
    pub enabled: bool,
}

/// A collapsible or grouped section of a [`Page`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// Translation key for the section heading.
    pub key: &'static str,
    /// Optional notice translation key (empty state, client restriction, etc.).
    pub notice: Option<&'static str>,
    /// Key-value rows.
    pub rows: Vec<Row>,
    /// Structured tables.
    pub tables: Vec<Table>,
    /// Time-series graphs.
    pub graphs: Vec<Graph>,
    /// Interactive commands and tuning controls.
    pub commands: Vec<CommandItem>,
}

impl Section {
    /// Creates an empty section with the given heading key.
    pub fn new(key: &'static str) -> Self {
        Self {
            key,
            ..Self::default()
        }
    }
}

/// One complete panel page as pure data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Page {
    /// Which page this is.
    pub kind: PageKind,
    /// Translation key for the page title.
    pub title_key: &'static str,
    /// Optional dynamic subtitle (e.g. vehicle name).
    pub subtitle: Option<String>,
    /// Ordered sections of the page.
    pub sections: Vec<Section>,
}

impl Page {
    /// A page which has only something to say.
    pub fn only_notice(
        kind: PageKind,
        section: &'static str,
        notice: &'static str,
        subtitle: Option<String>,
    ) -> Self {
        let mut section = Section::new(section);
        section.notice = Some(notice);
        Self {
            kind,
            title_key: kind.title_key(),
            subtitle,
            sections: vec![section],
        }
    }

    /// What choosing a row of a table of this page does, by the number of the row.
    pub fn row_command(&self, row: &TableRow) -> Option<PanelCommand> {
        let id = u32::try_from(row.id?).ok()?;
        match self.kind {
            PageKind::VehicleList => Some(PanelCommand::SelectVehicle(VehicleId(id))),
            PageKind::Cells => Some(PanelCommand::SelectCell(Some(MemCellId(id)))),
            PageKind::Performance => Some(PanelCommand::SelectTimer(id as usize)),
            _ => None,
        }
    }
}

/// Non-OpenGL renderer and main-loop metrics supplied by the host application (`rsz-app`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RendererStats {
    /// Current vertical field of view \[°\].
    pub fov_deg: f32,
    /// Effective draw range \[m\].
    pub draw_range_m: f32,
    /// Current frames per second.
    pub fps: f32,
    /// Whether vertical sync is enabled.
    pub vsync: bool,
    /// Slow-motion divisor (0 when normal speed).
    pub slow_motion: u32,
    /// Threads which share the work, if it is known.
    pub threads: Option<usize>,
    /// Average vehicle dynamics step time \[ms\], if it is measured.
    pub sim_dynamics_ms: Option<f32>,
    /// Average AI step time \[ms\], if it is measured.
    pub sim_ai_ms: Option<f32>,
    /// Average event step time \[ms\], if it is measured.
    pub sim_events_ms: Option<f32>,
    /// Average total simulation update time \[ms\], if it is measured.
    pub sim_total_ms: Option<f32>,
}

/// External view context passed in by the application when building a page.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Context {
    /// Who looks. Their rights decide which controls are enabled; without one only what changes the view is.
    pub player: Option<PlayerId>,
    /// The language of the words inside of texts and tables.
    pub language: Language,
    /// Focused or driven vehicle, if any.
    pub vehicle: Option<VehicleId>,
    /// Camera world position \[m\], used for nearest coupler lookup and the camera section.
    pub camera_position: Option<DVec3>,
    /// Camera yaw angle \[rad\], as in `rsz-walk` / `rsz-app`.
    pub camera_yaw: Option<f64>,
    /// Optional renderer & loop statistics from `rsz-app`.
    pub renderer: Option<RendererStats>,
    /// True to show the page as a guest of a session sees it. In a simulation of a guest it is so anyway.
    pub is_client: bool,
    /// True when debug mode is enabled (unlocks coupler parameter editing and time-of-day sliders), for who leads.
    pub debug_mode: bool,
}

/// Result of executing a [`PanelCommand`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandOutcome {
    /// Command succeeded and changed state.
    Applied,
    /// Command was valid but nothing changed or the target did not exist.
    NoChange,
    /// Command was refused by simulation permissions or state.
    Refused(rsz_sim::Refusal),
    /// Command is not allowed in the current mode (e.g. multiplayer client).
    NotAllowed,
    /// Command is not yet backed by the underlying simulation crate (e.g. direct railhead mutation in `rsz-weather`).
    Unsupported,
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp, widgets/weatherphysics.cpp, widgets/vehicleparams.cpp, widgets/perfgraphs.cpp, widgets/vehiclelist.cpp, application/editoruipanels.cpp (memcells_panel)
//! Debug, weather physics, vehicle and frame-time panels as pure data without windowing or graphics.
//!
//! Every [`Page`] consists of [`Section`]s with typed [`Row`]s (translation key, value, unit, [`State`]),
//! [`Table`]s, rolling [`Graph`]s and interactive [`CommandItem`]s. All translation keys have complete
//! English and Polish texts via [`translate`].
//!
//! Pages are built lazily only while open: calling [`Panels::build`], [`Panels::record_timings`] or
//! [`Panels::record_vehicle`] on closed pages performs no work and allocates nothing.

mod commands;
pub mod model;
pub mod pages;
pub mod perf;
pub mod text;

use rsz_core::{PlayerId, VehicleId};
use rsz_sim::Simulation;

pub use commands::Hands;
pub use model::{
    CellField, CommandItem, CommandOutcome, Context, ControlKind, CouplerField, Graph, Page, PageKind,
    PanelCommand, RailheadField, RendererStats, Row, Section, State, Table, TableRow, Value,
};
pub use pages::cells::CellsState;
pub use pages::events::EventFilter;
pub use perf::{
    ACC_HISTORY, FrameGraphs, GraphStats, MAX_HISTORY, MAX_SERIES, MotionGraphs, PERF_HISTORY, RingGraph,
    STANDARD_TIMERS, graph_from_numbers, stats_of,
};
pub use text::{Language, texts, translate, weather_physics_key};

/// Stateful coordinator for all panel pages, filters, selection and rolling graph histories.
#[derive(Clone, Debug, PartialEq)]
pub struct Panels {
    open: [bool; PageKind::COUNT],
    selected_vehicle: Option<VehicleId>,
    motion_vehicle: Option<VehicleId>,
    pub(crate) debug_traction: bool,
    pub(crate) coupler_both_ends: bool,
    pub(crate) vehicle_list_all: bool,
    pub(crate) event_filter: EventFilter,
    pub(crate) cells: CellsState,
    pub(crate) motion_graphs: MotionGraphs,
    pub(crate) perf: FrameGraphs,
}

impl Default for Panels {
    fn default() -> Self {
        Self::new()
    }
}

impl Panels {
    /// Creates a panel manager with all pages closed (zero cost until a page is opened).
    pub fn new() -> Self {
        Self {
            open: [false; PageKind::COUNT],
            selected_vehicle: None,
            motion_vehicle: None,
            debug_traction: false,
            coupler_both_ends: true,
            vehicle_list_all: false,
            event_filter: EventFilter::default(),
            cells: CellsState::default(),
            motion_graphs: MotionGraphs::default(),
            perf: FrameGraphs::new(),
        }
    }

    /// Opens or closes a page. A graph begins anew with its page: what was not recorded meanwhile would be a jump in it.
    pub fn set_open(&mut self, page: PageKind, open: bool) {
        if open && !self.is_open(page) {
            match page {
                PageKind::Vehicle => self.motion_graphs.clear(),
                PageKind::Performance => self.perf.forget(),
                _ => {}
            }
        }
        self.open[page.index()] = open;
    }

    /// Whether a page is currently open.
    pub fn is_open(&self, page: PageKind) -> bool {
        self.open[page.index()]
    }

    /// Whether any page is open.
    pub fn any_open(&self) -> bool {
        self.open.iter().any(|&on| on)
    }

    /// Iterates over all currently open pages in display order.
    pub fn open_pages(&self) -> impl Iterator<Item = PageKind> + '_ {
        PageKind::ALL.into_iter().filter(|kind| self.open[kind.index()])
    }

    /// Currently selected vehicle (used when [`Context::vehicle`] is `None`).
    pub fn selected_vehicle(&self) -> Option<VehicleId> {
        self.selected_vehicle
    }

    /// Sets the selected vehicle; resets lateral acceleration/jerk history if it changed.
    pub fn select_vehicle(&mut self, vehicle: Option<VehicleId>) {
        if self.selected_vehicle != vehicle {
            self.selected_vehicle = vehicle;
            self.motion_graphs.clear();
            self.motion_vehicle = vehicle;
        }
    }

    /// Records one frame of named timing samples \[ms\]. Does nothing when [`PageKind::Performance`] is closed.
    pub fn record_timings(&mut self, samples: &[(&str, f32)]) {
        if !self.is_open(PageKind::Performance) {
            return;
        }
        self.perf.push_frame(samples);
    }

    /// Records lateral acceleration (`AccN`) and jerk for the active vehicle.
    /// Does nothing when [`PageKind::Vehicle`] is closed.
    pub fn record_vehicle(&mut self, sim: &Simulation, context: &Context) {
        if !self.is_open(PageKind::Vehicle) {
            return;
        }
        let target = pages::resolve_vehicle(sim, context, self.selected_vehicle);
        if target != self.motion_vehicle {
            self.motion_graphs.clear();
            self.motion_vehicle = target;
        }
        if let Some(id) = target
            && let Some(body) = sim.vehicles().fleet().vehicle(id)
        {
            self.motion_graphs.record(sim.time(), body.state.body.lateral);
        }
    }

    /// Builds one page if it is open, or returns `None` immediately with zero work when closed.
    ///
    /// The controls of the page which the player of `context` may not use are disabled. Of a vehicle another machine moves there is what
    /// that one told: [`Simulation::look_at`] asks it.
    pub fn build(&mut self, page: PageKind, sim: &mut Simulation, context: &Context) -> Option<Page> {
        if !self.is_open(page) {
            return None;
        }
        let may_tune = |player| sim.has_right(player, rsz_sim::action::Right::Instruct);
        let is_client = context.is_client || sim.is_guest();
        let context = &Context {
            is_client,
            debug_mode: context.debug_mode && !is_client && context.player.is_some_and(may_tune),
            ..*context
        };
        let mut built = self.pages(page, sim, context);
        let of_host = |section: &&mut Section| {
            let mut commands = section.commands.iter();
            commands.any(|item| item.command.right().is_some())
        };
        if is_client && let Some(section) = built.sections.iter_mut().find(of_host) {
            section.notice.get_or_insert("panels.common.client_readonly");
        }
        for item in built
            .sections
            .iter_mut()
            .flat_map(|section| &mut section.commands)
        {
            let refusal = |player| item.command.refusal(sim, player, context);
            item.enabled &= match context.player {
                Some(player) => refusal(player).is_none(),
                None => item.command.right().is_none(),
            };
        }
        Some(built)
    }

    fn pages(&mut self, page: PageKind, sim: &mut Simulation, context: &Context) -> Page {
        if let Some(seen) = pages::seen::build(page, sim, context, self.selected_vehicle) {
            return seen;
        }
        match page {
            PageKind::Vehicle => pages::vehicle::build(
                sim,
                context,
                self.selected_vehicle,
                self.debug_traction,
                &self.motion_graphs,
            ),
            PageKind::Engine => pages::engine::build(sim, context, self.selected_vehicle),
            PageKind::Brakes => pages::brakes::build(sim, context, self.selected_vehicle),
            PageKind::Driver => pages::driver::build(sim, context, self.selected_vehicle),
            PageKind::Couplers => {
                pages::couplers::build(sim, context, self.selected_vehicle, self.coupler_both_ends)
            }
            PageKind::Power => pages::power::build(sim, context, self.selected_vehicle, self.debug_traction),
            PageKind::Events => pages::events::build(sim, context, self.selected_vehicle, &self.event_filter),
            PageKind::Cells => pages::cells::build(sim, context, &mut self.cells),
            PageKind::WeatherPhysics => pages::weather::build(sim, context, self.selected_vehicle),
            PageKind::Scenario => pages::scenario::build(sim, context),
            PageKind::VehicleList => {
                pages::vehicles::build(sim, context, self.selected_vehicle, self.vehicle_list_all)
            }
            PageKind::Performance => self.perf.to_page(context.language),
        }
    }

    /// Builds all currently open pages. Returns an empty vector with no allocations when all pages are closed.
    pub fn build_open(&mut self, sim: &mut Simulation, context: &Context) -> Vec<Page> {
        if !self.any_open() {
            return Vec::new();
        }
        let open: Vec<PageKind> = self.open_pages().collect();
        let mut pages = Vec::with_capacity(open.len());
        for kind in open {
            if let Some(page) = self.build(kind, sim, context) {
                pages.push(page);
            }
        }
        pages
    }

    /// Executes a [`PanelCommand`]: on the state of the panels, or on the world where the player has the right for it.
    pub fn apply(
        &mut self,
        hands: &mut impl Hands,
        player: PlayerId,
        context: &Context,
        command: &PanelCommand,
    ) -> CommandOutcome {
        commands::apply(self, hands, player, context, command)
    }

    /// Read-only access to the frame timing tracker.
    pub fn frame_graphs(&self) -> &FrameGraphs {
        &self.perf
    }

    /// Mutable access to the frame timing tracker.
    pub fn frame_graphs_mut(&mut self) -> &mut FrameGraphs {
        &mut self.perf
    }
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (debug_panel) in which vehicle is meant
//! The pages of the debug window, on the thread of the simulation: [`rsz_panels`] makes them, and only the one in front. While the window
//! is closed nothing is made and nothing recorded. What the player changes there goes the way it goes from any other window.

use rsz_core::glam::DVec3;
use rsz_core::{PlayerId, VehicleId};
use rsz_launcher_core::text::Language;
use rsz_panels::{CommandOutcome, Context, Hands, Page, PageKind, PanelCommand, Panels, RendererStats};
use rsz_sim::action::Right;
use rsz_sim::{Action, Refusal, Rules, Simulation};

use super::RunningWorld;
use super::facts::vehicle::{PanelOf, meant};
use crate::session::{Party, rules};

/// A page which shows something of the pictures is made anew after so many of them, also while the time stands.
const PICTURES: u32 = 10;

/// Which page is in front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    /// The page.
    pub page: PageKind,
    /// The language of the words in it.
    pub language: Language,
}

/// What only the picture knows, told for every picture while a page is open which shows it: see [`needs_picture`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PictureNow {
    /// The camera.
    pub camera: DVec3,
    /// Where it looks, radians.
    pub yaw: f64,
    /// What the renderer does.
    pub renderer: RendererStats,
    /// What took how long, by the names of the original, milliseconds.
    pub timings: Vec<(&'static str, f32)>,
}

/// What the debug window does.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAct {
    /// A control of a page was used.
    Do(PanelCommand),
    /// What the picture is like now.
    Picture(Box<PictureNow>),
}

/// Whether a page shows something of the picture.
pub fn needs_picture(page: PageKind) -> bool {
    matches!(
        page,
        PageKind::Scenario | PageKind::Couplers | PageKind::Performance
    )
}

/// The language in the words of the pages.
pub fn language_of(language: Language) -> rsz_panels::Language {
    match language {
        Language::Polish => rsz_panels::Language::Polish,
        Language::English => rsz_panels::Language::English,
    }
}

impl Hands for Party {
    fn simulation(&mut self) -> &mut Simulation {
        self
    }

    fn order(&mut self, player: PlayerId, action: &Action) -> Result<(), Refusal> {
        Party::order(self, player, action)
    }

    fn rule(&mut self, rules: Rules) -> Result<(), Refusal> {
        self.set_rules(rules)
    }
}

/// The page in front and what is kept for it.
#[derive(Default)]
pub struct Desk {
    shown: Option<Shown>,
    /// Made when the window is opened first. What the player looks for and has chosen stays when it is closed.
    panels: Option<Box<Panels>>,
    picture: Option<Box<PictureNow>>,
    /// Pictures told of since the window opened.
    pictures: u32,
    /// The vehicle of the last page.
    vehicle: Option<VehicleId>,
}

impl Desk {
    /// Another page comes to the front, or the window closes.
    pub fn want(&mut self, shown: Option<Shown>) {
        let before = self.shown.map(|shown| shown.page);
        let page = shown.map(|shown| shown.page);
        self.shown = shown;
        if before == page {
            return;
        }
        self.picture = None;
        let panels = match &mut self.panels {
            Some(panels) => panels,
            None if page.is_none() => return,
            empty => empty.insert(Box::default()),
        };
        if let Some(before) = before {
            panels.set_open(before, false);
        }
        if let Some(page) = page {
            panels.set_open(page, true);
        }
    }

    /// The vehicle the page in front is about, which another machine may move. None: no window is open.
    pub fn looks_at(&self) -> Option<VehicleId> {
        self.vehicle.filter(|_| self.shown.is_some())
    }

    /// The chosen vehicle, or the one the player is in or at, or the last one that was.
    fn find_vehicle(&mut self, simulation: &Simulation, me: PlayerId) {
        let chosen = self.panels.as_ref().and_then(|panels| panels.selected_vehicle());
        let there = |id: &VehicleId| simulation.vehicles().vehicle(*id).is_some();
        self.vehicle = chosen
            .or_else(|| simulation.desks().of_player(me))
            .or_else(|| super::facts::beside(simulation, me))
            .or(self.vehicle)
            .filter(there)
            .or_else(|| meant(simulation, PanelOf::Nearest, me));
    }

    fn context(&self, simulation: &Simulation, me: PlayerId, shown: Shown) -> Context {
        let picture = self.picture.as_deref();
        Context {
            player: Some(me),
            language: language_of(shown.language),
            vehicle: self.vehicle,
            camera_position: picture.map(|picture| picture.camera),
            camera_yaw: picture.map(|picture| picture.yaw),
            renderer: picture.map(|picture| picture.renderer),
            is_client: false,
            // the pages keep it from everybody but who leads
            debug_mode: simulation.rules().physics.debug,
        }
    }

    /// After every frame of the simulation: a graph which is looked at goes on.
    pub fn follow(&mut self, simulation: &Simulation, me: PlayerId) {
        let Some(shown) = self.shown.filter(|shown| shown.page == PageKind::Vehicle) else {
            return;
        };
        let context = self.context(simulation, me, shown);
        if let Some(panels) = &mut self.panels {
            panels.record_vehicle(simulation, &context);
        }
    }

    /// The page in front as it is now.
    pub fn page(&mut self, simulation: &mut Simulation, me: PlayerId) -> Option<Page> {
        let shown = self.shown?;
        self.find_vehicle(simulation, me);
        let context = self.context(simulation, me, shown);
        self.panels.as_mut()?.build(shown.page, simulation, &context)
    }

    /// Whether enough pictures were told of for the page to be made anew.
    pub fn has_new_pictures(&self) -> bool {
        self.pictures.is_multiple_of(PICTURES)
    }

    /// Does what was asked for in the window.
    pub fn work(&mut self, hands: &mut impl Hands, me: PlayerId, act: PanelAct) -> CommandOutcome {
        let Some(shown) = self.shown else {
            return CommandOutcome::NoChange;
        };
        match act {
            PanelAct::Do(command) => {
                let context = self.context(hands.simulation(), me, shown);
                let Some(panels) = &mut self.panels else {
                    return CommandOutcome::NoChange;
                };
                panels.apply(hands, me, &context, &command)
            }
            PanelAct::Picture(picture) => {
                if let Some(panels) = &mut self.panels {
                    panels.record_timings(&picture.timings);
                }
                self.picture = Some(picture);
                self.pictures = self.pictures.wrapping_add(1);
                CommandOutcome::NoChange
            }
        }
    }
}

impl RunningWorld {
    /// The debug window did something. Why it can't be done is told.
    pub(super) fn work_panels(&mut self, act: PanelAct) {
        let right = match &act {
            PanelAct::Do(command) => command.right(),
            PanelAct::Picture(_) => None,
        };
        match self.reporter.work_panels(&mut self.simulation, self.me, act) {
            CommandOutcome::Applied => {
                if right == Some(Right::Instruct) {
                    self.reporter.rule(&rules::told(self.simulation.rules()));
                }
            }
            CommandOutcome::Refused(Refusal::Locked) if right == Some(Right::Time) => {
                self.tell_clock_locked()
            }
            CommandOutcome::Refused(why) => self.refuse(why),
            CommandOutcome::NotAllowed => self.refuse(Refusal::NotAllowed),
            CommandOutcome::NoChange | CommandOutcome::Unsupported => {}
        }
    }
}

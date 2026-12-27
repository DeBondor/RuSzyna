// SPDX-License-Identifier: MPL-2.0
//! The add-ons: what is there, in which order, and what can be done with each.

mod list;
mod whole;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::base::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Div, ElementId, Entity, PathPromptOptions, Pixels, ScrollHandle,
    SharedString, Subscription, Window, div,
};
use rsz_launcher_core::addons::{AddonCheck, AddonView, AddonsView, Archive};
use rsz_launcher_core::classic::{ClassicPlan, Consent};
use rsz_launcher_core::launcher::{Cancel, Request, Response};
use rsz_launcher_core::text::Level;

use self::list::{Ground, ROW};
use crate::answer;
use crate::ask::{Line, ask, job};
use crate::desk::{Desk, Progress};
use crate::load::Load;
use crate::logic::addons::order::Order;
use crate::logic::addons::{Flow, Installed, Step, dropped};
use crate::text::{tr, trf};
use crate::theme::{look, u};
use crate::ui::choice::select;
use crate::ui::input::field_state;
use crate::ui::letters::Letters as _;
use crate::ui::motion::{PAGE, appeared};
use crate::ui::page::{is_two, parts, work};
use crate::ui::states::{empty, failed, notices, waiting};
use crate::ui::{Kind, any, button, room, scroll, text};

/// How wide the list is where the chosen one stands beside it.
const LIST: f32 = 380.0;
/// With less room than this beside the parts the list and the chosen one take turns.
const BOTH: f32 = 760.0;
/// How wide what is read is at most.
const WORK: f32 = 760.0;

/// A part of the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Part {
    /// What is installed.
    #[default]
    Installed,
    /// The files several of them have.
    Shared,
    /// The check of the whole game.
    Check,
    /// The add-ons in the folder of the original.
    Original,
}

impl Part {
    fn name(self, cx: &App) -> SharedString {
        match self {
            Self::Installed => tr(cx, "addons.part.installed"),
            Self::Shared => tr(cx, "addons.part.shared"),
            Self::Check => tr(cx, "addons.part.check"),
            Self::Original => tr(cx, "addons.part.original"),
        }
    }
}

/// What takes a while and can be stopped.
pub(super) struct Work {
    pub(super) progress: Option<Progress>,
    pub(super) cancel: Cancel,
}

/// The add-ons.
pub struct Addons {
    pub(super) desk: Entity<Desk>,
    pub(super) view: Load<Box<AddonsView>>,
    part: Part,
    /// Counts the parts and add-ons which were opened, so that each comes in anew.
    visit: usize,
    chosen: Option<String>,
    /// The one beside the list while none was chosen: it stays when others go above it.
    beside: Option<String>,
    /// The rows of the list, one of which may be carried.
    order: Order,
    /// Where the rows are in the window.
    rows: Rc<Cell<Bounds<Pixels>>>,
    /// When the list was drawn before.
    last: Option<Instant>,
    ground: Option<Ground>,
    /// The click which comes was for carrying a row or for its switch, and chooses nothing.
    meant_otherwise: bool,
    /// The archives on their way into the game.
    pub(super) flow: Flow,
    pub(super) flow_work: Option<Cancel>,
    stopping: bool,
    /// Where in the game an archive goes which doesn't say so.
    pub(super) place: Entity<InputState>,
    /// What was installed last, so that it can be undone.
    installed: Option<Installed>,
    /// The last check, and of what.
    pub(super) check: Option<(Option<String>, Load<Box<AddonCheck>>)>,
    pub(super) checking: Option<Work>,
    classic: Option<Load<Box<ClassicPlan>>>,
    applying: Option<Work>,
    line: Line,
    /// Something of what was sent changes the content of the game.
    changes: bool,
    scroll: ScrollHandle,
    side: ScrollHandle,
    pub(super) plan_scroll: ScrollHandle,
    _watching: Vec<Subscription>,
}

impl Addons {
    /// Asks for the add-ons.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let place = field_state(tr(cx, "plan.place"), "", window, cx);
        place.update(cx, |state, cx| state.set_placeholder("dynamic/pkp", window, cx));
        let watching = vec![cx.observe(&desk, |_, _, cx| cx.notify())];
        let mut addons = Self {
            desk,
            view: Load::Waiting,
            part: Part::default(),
            visit: 0,
            chosen: None,
            beside: None,
            order: Order::new(ROW),
            rows: Rc::default(),
            last: None,
            ground: None,
            meant_otherwise: false,
            flow: Flow::default(),
            flow_work: None,
            stopping: false,
            place,
            installed: None,
            check: None,
            checking: None,
            classic: None,
            applying: None,
            line: Line::default(),
            changes: false,
            scroll: ScrollHandle::new(),
            side: ScrollHandle::new(),
            plan_scroll: ScrollHandle::new(),
            _watching: watching,
        };
        addons.load(cx);
        addons
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.send(Request::Addons {}, false, cx);
    }

    /// Sends what is answered with the add-ons, one after another. After a change the game has other content.
    pub(super) fn send(&mut self, request: Request, changes: bool, cx: &mut Context<Self>) {
        self.changes |= changes;
        if let Some(request) = self.line.take(request) {
            self.send_now(request, cx);
        }
    }

    fn send_now(&mut self, request: Request, cx: &mut Context<Self>) {
        ask(
            &self.desk.read(cx).backend(),
            request,
            cx,
            |addons, result, cx| {
                if let Some(next) = addons.line.after() {
                    addons.send_now(next, cx);
                    return;
                }
                let changed = std::mem::take(&mut addons.changes);
                match answer!(result, Response::Addons(view) => view) {
                    Ok(view) => addons.take_view(view, changed, cx),
                    Err(message) if addons.view.ready().is_some() => {
                        addons.desk.update(cx, |desk, cx| desk.tell_failure(&message, cx));
                        // what was shown at once hasn't come true
                        addons.load(cx);
                    }
                    Err(message) => addons.view = Load::Failed(message),
                }
                cx.notify();
            },
        );
    }

    fn take_view(&mut self, view: Box<AddonsView>, changed: bool, cx: &mut Context<Self>) {
        let there = |id: &String| view.addons.iter().any(|addon| addon.id == *id);
        self.chosen = self.chosen.take().filter(there);
        self.view = Load::Ready(view);
        // what is carried just now stays in the hand
        if !self.order.is_pressed() || !self.has_same(self.order.ids()) {
            self.take_order();
        }
        if changed {
            self.classic = None;
            self.desk.update(cx, |desk, cx| desk.read_library(false, cx));
        }
    }

    /// Whether these are all add-ons there are, in whatever order.
    fn has_same(&self, ids: &[String]) -> bool {
        self.view.ready().is_some_and(|view| {
            view.addons.len() == ids.len() && view.addons.iter().all(|addon| ids.contains(&addon.id))
        })
    }

    /// Shows one of the add-ons, or the list where there is no room for both.
    fn choose(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.chosen != id {
            self.visit += 1;
        }
        self.chosen = id;
        self.side.set_offset(gpui_kit::Point::default());
        cx.notify();
    }

    fn open(&mut self, part: Part, cx: &mut Context<Self>) {
        if self.part != part {
            self.visit += 1;
        }
        self.part = part;
        self.choose(None, cx);
    }

    /// Switches one on or off. It is shown at once.
    fn enable(&mut self, id: &str, enabled: bool, cx: &mut Context<Self>) {
        if let Some(view) = self.view.ready_mut()
            && let Some(addon) = view.addons.iter_mut().find(|addon| addon.id == id)
        {
            addon.enabled = enabled;
        }
        let id = id.to_owned();
        self.send(Request::EnableAddon { id, enabled }, true, cx);
        cx.notify();
    }

    /// The last installation was of this one, and can't be undone any more.
    pub(super) fn forget_installed(&mut self, id: &str) {
        self.installed = self.installed.take().filter(|installed| installed.id != id);
    }

    /// Takes the files somebody dropped or chose.
    pub fn take(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let sorted = dropped(paths);
        let words = if sorted.packed_otherwise > 0 {
            Some(tr(cx, "addons.other_archive"))
        } else if sorted.others > 0 {
            Some(tr(cx, "addons.no_archive"))
        } else {
            None
        };
        if let Some(words) = words {
            self.desk
                .update(cx, |desk, cx| desk.tell(Level::Warning, words, cx));
        }
        if let Some(archive) = self.flow.add(sorted.archives) {
            self.inspect(archive, cx);
        }
        cx.notify();
    }

    fn choose_files(&mut self, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(tr(cx, "addons.choose")),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = asked.await {
                let _gone = this.update(cx, |this, cx| this.take(&paths, cx));
            }
        })
        .detach();
    }

    /// Looks into an archive.
    pub(super) fn inspect(&mut self, archive: Archive, cx: &mut Context<Self>) {
        self.stopping = false;
        self.plan_scroll.set_offset(gpui_kit::Point::default());
        let cancel = job(
            &self.desk.read(cx).backend(),
            Request::InspectAddon(archive),
            cx,
            |addons, event, cx| {
                addons.flow.progress(Progress::of(&event));
                cx.notify();
            },
            |addons, result, cx| {
                addons.flow_work = None;
                if addons.stopping {
                    addons.go_on(cx);
                } else {
                    addons
                        .flow
                        .planned(answer!(result, Response::Plan(plan) => *plan));
                }
                cx.notify();
            },
        );
        self.flow_work = Some(cancel);
        cx.notify();
    }

    /// Goes on with the next archive, if there is one.
    pub(super) fn go_on(&mut self, cx: &mut Context<Self>) {
        self.stopping = false;
        if let Some(archive) = self.flow.go_on() {
            self.inspect(archive, cx);
        }
        cx.notify();
    }

    /// Stops the work at the archive. What was written of it is taken away by the core.
    pub(super) fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = &self.flow_work {
            cancel.cancel();
            self.stopping = true;
        } else {
            self.go_on(cx);
        }
        cx.notify();
    }

    pub(super) fn is_stopping(&self) -> bool {
        self.stopping
    }

    pub(super) fn install(&mut self, cx: &mut Context<Self>) {
        let Some((archive, scripts)) = self.flow.install() else {
            return;
        };
        let Step::Installing(plan, _) = &self.flow.step else {
            return;
        };
        let installed = Installed::of(plan);
        let cancel = job(
            &self.desk.read(cx).backend(),
            Request::InstallAddon { archive, scripts },
            cx,
            |addons, event, cx| {
                addons.flow.progress(Progress::of(&event));
                cx.notify();
            },
            move |addons, result, cx| {
                addons.flow_work = None;
                match answer!(result, Response::Addons(view) => view) {
                    Ok(view) => {
                        addons.changes = false;
                        addons.take_view(view, true, cx);
                        addons.open(Part::Installed, cx);
                        addons.choose(Some(installed.id.clone()), cx);
                        addons.installed = Some(installed);
                        addons.go_on(cx);
                    }
                    Err(_) if addons.stopping => addons.go_on(cx),
                    Err(message) => addons.flow.step = Step::Failed(message),
                }
                cx.notify();
            },
        );
        self.flow_work = Some(cancel);
        cx.notify();
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(Installed { id, other_before, .. }) = self.installed.take() {
            let request = if other_before {
                Request::RollBackAddon { id, number: None }
            } else {
                Request::UninstallAddon { id }
            };
            self.send(request, true, cx);
        }
    }

    pub(super) fn uninstall(&mut self, addon: &AddonView, cx: &mut Context<Self>) {
        let words = (
            trf(cx, "addons.uninstall.title", &[("name", &addon.name)]),
            tr(cx, "addons.uninstall.body"),
            tr(cx, "addons.uninstall"),
        );
        let (this, id) = (cx.entity().downgrade(), addon.id.clone());
        self.desk.update(cx, |desk, cx| {
            desk.question(
                words,
                true,
                move |_, cx| {
                    let id = id.clone();
                    let _gone = this.update(cx, |this, cx| {
                        this.forget_installed(&id);
                        this.send(Request::UninstallAddon { id }, true, cx);
                    });
                },
                cx,
            );
        });
    }

    /// Checks an add-on, or the whole game.
    pub(super) fn check(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.check = Some((id.clone(), Load::Waiting));
        let cancel = job(
            &self.desk.read(cx).backend(),
            Request::CheckAddon { id },
            cx,
            |addons, event, cx| {
                if let Some(work) = &mut addons.checking {
                    work.progress = Progress::of(&event);
                    cx.notify();
                }
            },
            |addons, result, cx| {
                addons.checking = None;
                if let Some((_, check)) = &mut addons.check {
                    *check = answer!(result, Response::Check(check) => check).into();
                }
                cx.notify();
            },
        );
        self.checking = Some(Work {
            progress: None,
            cancel,
        });
        cx.notify();
    }

    /// Asks what putting the add-ons into the original would do.
    fn plan_classic(&mut self, cx: &mut Context<Self>) {
        self.classic = Some(Load::Waiting);
        ask(
            &self.desk.read(cx).backend(),
            Request::ClassicPlan {},
            cx,
            |addons, result, cx| {
                addons.classic = Some(answer!(result, Response::ClassicPlan(plan) => plan).into());
                cx.notify();
            },
        );
        cx.notify();
    }

    /// Puts the add-ons into the folder of the original, once the player has agreed to its name.
    fn apply_classic(&mut self, cx: &mut Context<Self>) {
        let Some(Load::Ready(plan)) = &self.classic else {
            return;
        };
        let folder = plan.game.display().to_string();
        let words = (
            tr(cx, "classic.consent"),
            trf(
                cx,
                "classic.consent.addons",
                &[
                    ("folder", &folder),
                    ("added", &plan.added.to_string()),
                    ("replaced", &plan.replaced.to_string()),
                ],
            ),
            tr(cx, "classic.consent.yes"),
        );
        let (this, write_to) = (cx.entity().downgrade(), plan.game.clone());
        self.desk.update(cx, |desk, cx| {
            desk.question(
                words,
                false,
                move |_, cx| {
                    let consent = Consent {
                        write_to: write_to.clone(),
                    };
                    let _gone = this.update(cx, |this, cx| this.write_classic(consent, cx));
                },
                cx,
            );
        });
    }

    fn write_classic(&mut self, consent: Consent, cx: &mut Context<Self>) {
        let cancel = job(
            &self.desk.read(cx).backend(),
            Request::ClassicApply { consent },
            cx,
            |addons, event, cx| {
                if let Some(work) = &mut addons.applying {
                    work.progress = Progress::of(&event);
                    cx.notify();
                }
            },
            |addons, result, cx| {
                addons.applying = None;
                addons.classic = Some(answer!(result, Response::ClassicPlan(plan) => plan).into());
                addons.desk.update(cx, |desk, cx| desk.ask_state(cx));
                cx.notify();
            },
        );
        self.applying = Some(Work {
            progress: None,
            cancel,
        });
        cx.notify();
    }

    fn undo_classic(&mut self, cx: &mut Context<Self>) {
        ask(
            &self.desk.read(cx).backend(),
            Request::ClassicUndo {},
            cx,
            |addons, result, cx| {
                addons.desk.update(cx, |desk, cx| {
                    match answer!(result, Response::ClassicUndone { message, .. } => message) {
                        Ok(message) => {
                            let words = message.text(look(cx).language).to_owned();
                            desk.tell(Level::Note, words, cx);
                        }
                        Err(message) => desk.tell_failure(&message, cx),
                    }
                    desk.ask_state(cx);
                });
                addons.plan_classic(cx);
            },
        );
    }

    /// What was installed last, with the way back.
    fn done(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let installed = self.installed.as_ref()?;
        let words = trf(cx, "addons.installed", &[("name", &installed.name)]);
        Some(any(div()
            .id("installed")
            .role(gpui_kit::Role::Status)
            .flex()
            .flex_wrap()
            .items_center()
            .gap(u(12.0))
            .pb(u(12.0))
            .pl(u(5.0))
            .control()
            .child(div().min_w_0().child(text(words)))
            .child(
                button("undo-install", Kind::Plain, None, tr(cx, "addons.undo"), cx)
                    .on_click(cx.listener(|addons, _, _, cx| addons.undo(cx))),
            )))
    }

    /// What is installed, with the chosen one beside it or in its place.
    fn installed(&mut self, both: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let whole = div().flex().flex_1().min_w_0().min_h_0();
        let view = match &self.view {
            Load::Waiting => {
                return whole.child(waiting(tr(cx, "addons.reading"), None, cx).pt(u(4.0)).pl(u(12.0)));
            }
            Load::Failed(message) => {
                let again = button("again", Kind::Plain, None, tr(cx, "again"), cx)
                    .on_click(cx.listener(|addons, _, _, cx| addons.load(cx)));
                return whole.child(failed(message, Some(again), cx).pt(u(4.0)).pl(u(12.0)));
            }
            Load::Ready(view) => view,
        };
        let told = notices("addons-notices", &view.notices, cx).map(|told| told.pl(u(5.0)).pb(u(16.0)));
        let done = self.done(cx);
        let column = whole.flex_col().children(told).children(done);
        let Some(first) = view.addons.last() else {
            let choose = button("choose-first", Kind::Go, None, tr(cx, "addons.choose"), cx)
                .on_click(cx.listener(|addons, _, _, cx| addons.choose_files(cx)));
            let nothing = empty(
                tr(cx, "addons.none"),
                tr(cx, "addons.none.about"),
                Some(choose),
                cx,
            );
            return column.child(nothing.pt(u(4.0)).pl(u(12.0)));
        };
        // beside the list there is always one
        let there = |id: &String| view.addons.iter().any(|addon| addon.id == *id);
        let before = self.beside.take().filter(there);
        let chosen = self.chosen.clone();
        let chosen = chosen.or_else(|| both.then(|| before.unwrap_or_else(|| first.id.clone())));
        self.beside.clone_from(&chosen);
        let addon = view
            .addons
            .iter()
            .find(|addon| Some(&addon.id) == chosen.as_ref());
        let addon = addon.cloned();
        let list = (both || addon.is_none()).then(|| {
            let rows = self.list(chosen.as_ref(), window, cx);
            let list = div().flex().flex_col().h_full().min_h_0().child(rows);
            if both {
                list.flex_none().w(u(LIST))
            } else {
                list.flex_1().min_w_0()
            }
        });
        let side = addon.map(|addon| {
            let arrived = appeared(ElementId::from(("addon-side", self.visit)), PAGE, window, cx);
            let content = self.one(&addon, cx);
            // alone it stands under the title, or where the names of the list were
            let content = if both {
                content.max_w(u(WORK))
            } else {
                content.max_w(u(WORK + 12.0)).pl(u(12.0))
            };
            div()
                .id("addon")
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .opacity(arrived)
                .child(scroll("addon-side", &self.side.clone(), content.pr(u(16.0))))
        });
        column.child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .gap(u(24.0))
                .children(list)
                .children(side),
        )
    }

    /// The parts there are: only a game with the original program has a folder to put add-ons into.
    fn parts(&self, cx: &App) -> Vec<Part> {
        let state = self.desk.read(cx).state.ready();
        let game = state.and_then(|state| state.game.as_ref());
        let original = game.is_some_and(|game| game.found.check.has_program);
        let mut parts = vec![Part::Installed, Part::Shared, Part::Check];
        parts.extend(original.then_some(Part::Original));
        parts
    }
}

impl Render for Addons {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.flow.is_open() {
            return self.plan(window, cx);
        }
        let title = tr(cx, "nav.addons");
        let all = self.parts(cx);
        if !all.contains(&self.part) {
            self.part = Part::Installed;
        }
        let two = is_two(window, cx);
        let beside = room(window, cx) - 80.0 - if two { 252.0 } else { 0.0 };
        let both = beside >= BOTH;
        // where they take turns the chosen one is a page of its own, with the way back in place of the title
        let alone = self.part == Part::Installed && !both && self.chosen.is_some();
        let part = self.part;
        let content = match part {
            Part::Installed => self.installed(both, window, cx),
            Part::Shared => self.sheet("addons-shared", |addons, cx| addons.shared(cx), window, cx),
            Part::Check => self.sheet("addons-check", |addons, cx| addons.whole_check(cx), window, cx),
            Part::Original => self.sheet("addons-original", |addons, cx| addons.original(cx), window, cx),
        };
        let is_empty = self.view.ready().is_some_and(|view| view.addons.is_empty());
        let choose = (!is_empty || part != Part::Installed).then(|| {
            button("choose", Kind::Plain, None, tr(cx, "addons.choose"), cx)
                .on_click(cx.listener(|addons, _, _, cx| addons.choose_files(cx)))
        });
        let this = cx.entity();
        let names: Vec<_> = all.iter().map(|part| (*part, part.name(cx))).collect();
        let pick = move |part, _: &mut Window, cx: &mut App| {
            this.update(cx, |addons, cx| addons.open(part, cx));
        };
        let back = alone.then(|| {
            button("back", Kind::Plain, None, tr(cx, "addons.back"), cx)
                .on_click(cx.listener(|addons, _, _, cx| addons.choose(None, cx)))
        });
        if two {
            let parts = parts("addons-parts", title.clone(), names, Some(part), pick);
            let deeds = div().flex().gap(u(8.0)).children(back).children(choose);
            let both = div()
                .flex()
                .size_full()
                .pl(u(40.0))
                .pr(u(16.0))
                .gap(u(32.0))
                .child(div().flex_none().pt(u(5.0)).child(parts))
                .child(content);
            return work(title, Some(any(deeds)), both);
        }
        let which = select(
            "addons-parts",
            title.clone(),
            names,
            &part,
            move |part, window, cx| pick(*part, window, cx),
            cx,
        );
        let deeds = div()
            .flex()
            .flex_1()
            .min_w_0()
            .justify_end()
            .gap(u(8.0))
            .children(back)
            .when(!alone, |this| {
                this.child(div().w(u(200.0)).child(which)).children(choose)
            });
        let content = div().flex().size_full().pl(u(23.0)).pr(u(16.0)).child(content);
        work(title, Some(any(deeds)), content)
    }
}

impl Addons {
    /// A part which is read from the top to the bottom.
    fn sheet(
        &mut self,
        id: &'static str,
        content: impl FnOnce(&mut Self, &mut Context<Self>) -> Div,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let arrived = appeared(ElementId::from((id, self.visit)), PAGE, window, cx);
        let content = content(self, cx).max_w(u(WORK + 12.0)).pl(u(12.0));
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .opacity(arrived)
            .child(scroll(id, &self.side.clone(), content))
    }
}

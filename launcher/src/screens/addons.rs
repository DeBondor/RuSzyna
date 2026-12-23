// SPDX-License-Identifier: MPL-2.0
//! The add-ons: what is there, in which order, and what can be done with each.

use std::path::PathBuf;

use gpui_kit::base::Button;
use gpui_kit::base::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Div, Entity, FontWeight, KeyDownEvent, PathPromptOptions, ScrollHandle,
    Subscription, Window, div,
};
use rsz_launcher_core::addons::{AddonCheck, AddonView, AddonsView, Archive};
use rsz_launcher_core::classic::{ClassicPlan, Consent};
use rsz_launcher_core::launcher::{Cancel, Request, Response};
use rsz_launcher_core::text::Level;

use crate::answer;
use crate::ask::{Line, ask, job};
use crate::assets::Icon;
use crate::desk::{Desk, Progress};
use crate::load::Load;
use crate::logic::addons::{Flow, Installed, Step, dropped, moved};
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::switch;
use crate::ui::input::field_state;
use crate::ui::states::{bar, empty, failed, notice, waiting};
use crate::ui::{Kind, any, badge, button, card, faint, head, icon, mark, ring, room, scroll, silent};

/// What takes a while and can be stopped.
pub(super) struct Work {
    pub(super) progress: Option<Progress>,
    pub(super) cancel: Cancel,
}

/// The add-ons.
pub struct Addons {
    pub(super) desk: Entity<Desk>,
    pub(super) view: Load<Box<AddonsView>>,
    pub(super) chosen: Option<String>,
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
    pub(super) classic: Option<Load<Box<ClassicPlan>>>,
    pub(super) applying: Option<Work>,
    line: Line,
    /// Something of what was sent changes the content of the game.
    changes: bool,
    scroll: ScrollHandle,
    pub(super) side: ScrollHandle,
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
            chosen: None,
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
        if changed {
            self.classic = None;
            self.desk.update(cx, |desk, cx| desk.read_library(false, cx));
        }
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
                        addons.chosen = Some(installed.id.clone());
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

    pub(super) fn order(&mut self, id: &str, up: bool, cx: &mut Context<Self>) {
        let ids = self.view.ready().and_then(|view| moved(&view.addons, id, up));
        if let Some(ids) = ids {
            // shown at once, as the player may move it by several places
            if let Some(view) = self.view.ready_mut() {
                view.addons
                    .sort_by_key(|addon| ids.iter().position(|id| *id == addon.id));
            }
            self.send(Request::OrderAddons { ids }, true, cx);
            cx.notify();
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
                        this.installed = this.installed.take().filter(|installed| installed.id != id);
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
    pub(super) fn plan_classic(&mut self, cx: &mut Context<Self>) {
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
    pub(super) fn apply_classic(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn undo_classic(&mut self, cx: &mut Context<Self>) {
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

    fn row(&self, place: usize, addon: &AddonView, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let on = self.chosen.as_ref() == Some(&addon.id);
        let worst = addon
            .notices
            .iter()
            .map(|notice| notice.level)
            .max()
            .filter(|worst| *worst != Level::Note);
        let kinds: Vec<_> = addon
            .kinds
            .iter()
            .map(|kind| kind.text(look(cx).language).to_owned())
            .collect();
        let mut about = kinds.join(", ");
        if !addon.version.is_empty() {
            about = if about.is_empty() {
                addon.version.clone()
            } else {
                format!("{} · {about}", addon.version)
            };
        }
        let state = tr(cx, if addon.enabled { "addons.on" } else { "addons.off" });
        let (id, of_keys, of_switch) = (addon.id.clone(), addon.id.clone(), addon.id.clone());
        let this = cx.entity();
        let body = Button::new(("addon", place))
            .accessibility_label(format!("{}, {about}, {state}", addon.name))
            .selected(on)
            .flex_1()
            .min_w_0()
            .justify_start()
            .gap(u(12.0))
            .py(u(9.0))
            .px(u(10.0))
            .rounded(u(2.0))
            .cursor_pointer()
            .focus_visible(move |style| ring(style, ink(p.focus), ink(p.card)))
            .on_click(cx.listener(move |addons, _, _, cx| {
                addons.chosen = Some(id.clone());
                addons.side.set_offset(gpui_kit::Point::default());
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(u(15.5))
                            .line_height(u(21.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(ink(if addon.enabled { p.ink } else { p.faint }))
                            .truncate()
                            .child(silent(addon.name.clone())),
                    )
                    .child(
                        div()
                            .text_size(u(13.5))
                            .line_height(u(18.0))
                            .text_color(ink(p.faint))
                            .truncate()
                            .child(silent(about)),
                    ),
            )
            .children(worst.map(|worst| {
                let (sign, colour, _) = crate::ui::states::level(worst, cx);
                icon(sign, 17.0).text_color(ink(colour))
            }))
            .when(addon.scripts > 0, |this| {
                this.child(icon(Icon::Script, 16.0).text_color(ink(p.faint)))
            });
        div()
            .flex()
            .items_center()
            .gap(u(8.0))
            .pr(u(12.0))
            .border_b_1()
            .border_color(ink(p.rule))
            .relative()
            .pl(u(4.0))
            .when(on, |this| this.bg(ink(p.raised)))
            .child(mark(on, cx))
            .on_key_down(cx.listener(move |addons, event: &KeyDownEvent, _, cx| {
                let key = event.keystroke.key.as_str();
                if event.keystroke.modifiers.alt && matches!(key, "up" | "down") {
                    cx.stop_propagation();
                    addons.order(&of_keys, key == "up", cx);
                }
            }))
            .child(body)
            .when(!addon.enabled, |this| this.child(badge(state, p.faint)))
            .child(
                switch(
                    ("enabled", place),
                    "".into(),
                    addon.enabled,
                    move |enabled, _, cx| {
                        this.update(cx, |addons, cx| {
                            let id = of_switch.clone();
                            addons.send(Request::EnableAddon { id, enabled }, true, cx);
                        });
                    },
                    cx,
                )
                .accessibility_label(trf(cx, "addons.enabled", &[("name", &addon.name)])),
            )
    }

    fn list(&mut self, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let body = match &self.view {
            Load::Waiting => any(waiting(tr(cx, "addons.reading"), None, cx)),
            Load::Failed(message) => {
                let again = button("again", Kind::Plain, Some(Icon::Reload), tr(cx, "again"), cx)
                    .on_click(cx.listener(|addons, _, _, cx| addons.load(cx)));
                any(failed(message, Some(again), cx))
            }
            Load::Ready(view) if view.addons.is_empty() => {
                let choose = button(
                    "choose-first",
                    Kind::Go,
                    Some(Icon::Plus),
                    tr(cx, "addons.choose"),
                    cx,
                )
                .on_click(cx.listener(|addons, _, _, cx| addons.choose_files(cx)));
                any(empty(
                    Icon::Addons,
                    tr(cx, "addons.none"),
                    tr(cx, "addons.none.about"),
                    Some(choose),
                    cx,
                ))
            }
            Load::Ready(view) => {
                // the one whose files win stands on top
                let addons: Vec<_> = view.addons.iter().rev().cloned().collect();
                let rows: Vec<_> = addons
                    .iter()
                    .enumerate()
                    .map(|(place, addon)| self.row(place, addon, cx))
                    .collect();
                any(scroll(
                    "addons",
                    &self.scroll.clone(),
                    div().flex().flex_col().children(rows),
                ))
            }
        };
        let done = self.installed.as_ref().map(|installed| {
            div()
                .id("installed")
                .role(gpui_kit::Role::Status)
                .flex()
                .items_center()
                .gap(u(10.0))
                .p(u(10.0))
                .border_b_1()
                .border_color(ink(p.rule))
                .bg(ink(p.raised))
                .child(icon(Icon::Check, 18.0).text_color(ink(p.clear)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(u(14.5))
                        .line_height(u(20.0))
                        .child(crate::ui::text(trf(
                            cx,
                            "addons.installed",
                            &[("name", &installed.name)],
                        ))),
                )
                .child(
                    button(
                        "undo-install",
                        Kind::Plain,
                        Some(Icon::Undo),
                        tr(cx, "addons.undo"),
                        cx,
                    )
                    .on_click(cx.listener(|addons, _, _, cx| addons.undo(cx))),
                )
        });
        card(cx)
            .size_full()
            .children(done)
            .child(div().flex().flex_col().flex_1().min_h_0().child(body))
    }

    fn below(&self, cx: &mut Context<Self>) -> Option<Div> {
        let view = self.view.ready().filter(|view| !view.addons.is_empty())?;
        Some(
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap(u(10.0))
                .child(faint(tr(cx, "addons.order"), cx).flex_1().min_w(u(260.0)))
                .when(view.hidden > 0, |this| {
                    this.child(
                        button(
                            "overlaps",
                            Kind::Plain,
                            Some(Icon::Copy),
                            trn(cx, "addons.hidden", view.hidden),
                            cx,
                        )
                        .on_click(cx.listener(|addons, _, _, cx| {
                            addons.chosen = None;
                            addons.side.set_offset(gpui_kit::Point::default());
                            cx.notify();
                        })),
                    )
                }),
        )
    }
}

impl Render for Addons {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wide = room(window, cx) >= 1000.0;
        let choose = button(
            "choose",
            Kind::Plain,
            Some(Icon::Plus),
            tr(cx, "addons.choose"),
            cx,
        )
        .on_click(cx.listener(|addons, _, _, cx| addons.choose_files(cx)));
        let body: AnyElement = if self.flow.is_open() {
            self.plan(window, cx)
        } else {
            // with little room the side shows below what was chosen, as a page of its own
            let beside = wide || self.chosen.is_some();
            let whole = !wide && self.chosen.is_some();
            let list = (!whole).then(|| self.list(cx));
            let side = beside.then(|| self.side(whole, cx));
            any(div()
                .flex()
                .flex_1()
                .min_h_0()
                .gap(u(14.0))
                .children(list.map(|list| div().flex_1().min_w_0().h_full().child(list)))
                .children(side.map(|side| {
                    let side = div().h_full().child(side);
                    if whole {
                        side.flex_1().min_w_0()
                    } else {
                        side.flex_none().w(u(430.0))
                    }
                })))
        };
        let below = if self.flow.is_open() { None } else { self.below(cx) };
        let checking = self.checking.as_ref().map(|work| {
            card(cx).flex_none().p(u(12.0)).child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(14.0))
                    .child(div().flex_1().min_w_0().child(bar(
                        tr(cx, "addons.checking"),
                        work.progress.as_ref(),
                        cx,
                    )))
                    .child(
                        button("stop-check", Kind::Plain, None, tr(cx, "stop"), cx).on_click(cx.listener(
                            |addons, _, _, _| {
                                if let Some(work) = &addons.checking {
                                    work.cancel.cancel();
                                }
                            },
                        )),
                    ),
            )
        });
        let notices = self
            .view
            .ready()
            .map(|view| view.notices.clone())
            .unwrap_or_default();
        div()
            .id("addons-screen")
            .flex()
            .flex_col()
            .size_full()
            .gap(u(14.0))
            .p(u(18.0))
            .child(
                head(tr(cx, "nav.addons"), tr(cx, "addons.about"), cx)
                    .when(!self.flow.is_open(), |this| this.child(choose)),
            )
            .children(
                notices
                    .first()
                    .map(|first| notice(first.level, first.message.text(look(cx).language).to_owned(), cx)),
            )
            .children(checking)
            .child(body)
            .children(below)
    }
}

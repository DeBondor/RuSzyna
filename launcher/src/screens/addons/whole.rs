// SPDX-License-Identifier: MPL-2.0
//! What concerns all add-ons: the files several of them have, the check of the whole game, and the add-ons in the original.

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, div};
use rsz_launcher_core::classic::ClassicPlan;
use rsz_launcher_core::text::Level;

use super::Addons;
use crate::format;
use crate::load::Load;
use crate::logic::addons::order::{Outcome, name_of, shared};
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::page::row;
use crate::ui::states::{bar, notice, notices};
use crate::ui::{Kind, button, faint, text, wrap};

/// So many files of a group are named.
const PATHS: usize = 12;
/// So many programs are named.
const PROGRAMS: usize = 12;

/// A page of sentences and rows, no wider than one reads.
fn sheet() -> Div {
    div().flex().flex_col().gap(u(28.0)).pb(u(40.0))
}

impl Addons {
    /// The files several add-ons have, by those which have them.
    pub(super) fn shared(&self, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let Some(view) = self.view.ready() else {
            return div();
        };
        if view.overlaps.is_empty() {
            return sheet().child(
                div()
                    .prose()
                    .text_color(ink(p.soft))
                    .child(text(tr(cx, "overlap.none"))),
            );
        }
        let name = |id: &String| name_of(&view.addons, id).to_owned();
        let groups = shared(&view.overlaps);
        let groups = groups.iter().enumerate().map(|(place, group)| {
            let all: Vec<_> = group.addons.iter().map(name).collect();
            let (top, others) = all.split_first().map_or(("", String::new()), |(top, others)| {
                (top.as_str(), others.join(", "))
            });
            let (title, about) = match group.outcome {
                Outcome::Hidden => (
                    trf(cx, "overlap.hides", &[("top", top), ("others", &others)]),
                    None,
                ),
                Outcome::Same => (all.join(", ").into(), Some(tr(cx, "overlap.same"))),
                Outcome::Merged => (all.join(", ").into(), Some(tr(cx, "overlap.merged"))),
            };
            let paths = group.paths.iter().take(PATHS).enumerate().map(|(place, path)| {
                div()
                    .id(("shared-file", place))
                    .data()
                    .text_color(ink(p.soft))
                    .child(text(path.clone()))
            });
            let paths: Vec<_> = paths.collect();
            let more = group.paths.len().saturating_sub(PATHS);
            div()
                .id(("overlap", place))
                .flex()
                .flex_col()
                .child(div().heading().child(text(title)))
                .children(about.map(|about| faint(about, cx)))
                .child(div().h(u(8.0)))
                .children(paths)
                .when(more > 0, |this| {
                    this.child(faint(trn(cx, "count.more", more), cx).pt(u(4.0)))
                })
        });
        let groups: Vec<_> = groups.collect();
        // the core names the first of them only
        let unnamed = (view.hidden + view.harmless).saturating_sub(view.overlaps.len());
        sheet()
            .child(
                div()
                    .prose()
                    .text_color(ink(p.soft))
                    .child(text(tr(cx, "overlap.about"))),
            )
            .children(groups)
            .when(unnamed > 0, |this| {
                this.child(faint(trn(cx, "count.more", unnamed), cx))
            })
    }

    /// The check of the whole game.
    pub(super) fn whole_check(&self, cx: &mut Context<Self>) -> Div {
        let there = self
            .desk
            .read(cx)
            .state
            .ready()
            .is_some_and(|state| state.game.is_some());
        let going = self.is_checking(None);
        sheet()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(u(16.0))
                    .child(div().max_w(u(620.0)).prose().child(text(tr(
                        cx,
                        if there {
                            "addons.whole.about"
                        } else {
                            "addons.whole.no_game"
                        },
                    ))))
                    .when(!going, |this| {
                        this.child(
                            button("check-game", Kind::Plain, None, tr(cx, "addons.check_game"), cx)
                                .disabled(self.checking.is_some() || !there)
                                .on_click(cx.listener(|addons, _, _, cx| addons.check(None, cx))),
                        )
                    }),
            )
            .children(self.outcome(None, cx))
    }

    /// How many files of the add-ons are in the folder of the original.
    fn applied(&self, cx: &Context<Self>) -> usize {
        let state = self.desk.read(cx).state.ready();
        state
            .and_then(|state| state.game.as_ref())
            .map_or(0, |game| game.applied)
    }

    /// Putting the add-ons into the folder of the original.
    pub(super) fn original(&mut self, cx: &mut Context<Self>) -> Div {
        let applied = self.applied(cx);
        let page = sheet().child(div().max_w(u(620.0)).prose().child(text(tr(cx, "classic.about"))));
        if let Some(work) = &self.applying {
            let stop = button("classic-stop", Kind::Plain, None, tr(cx, "stop"), cx).on_click(cx.listener(
                |addons, _, _, _| {
                    if let Some(work) = &addons.applying {
                        work.cancel.cancel();
                    }
                },
            ));
            return page.child(
                div()
                    .max_w(u(520.0))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(u(8.0))
                    .child(bar(tr(cx, "classic.applying"), work.progress.as_ref(), cx).w_full())
                    .child(stop),
            );
        }
        let undo = (applied > 0).then(|| {
            row(
                "classic-there",
                trn(cx, "classic.applied", applied),
                None,
                button("classic-undo", Kind::Plain, None, tr(cx, "classic.undo"), cx)
                    .on_click(cx.listener(|addons, _, _, cx| addons.undo_classic(cx))),
                cx,
            )
        });
        let look_first = button("classic-plan", Kind::Plain, None, tr(cx, "classic.plan"), cx)
            .on_click(cx.listener(|addons, _, _, cx| addons.plan_classic(cx)));
        let deed = match self.classic.clone() {
            None => div().flex().child(look_first),
            Some(Load::Waiting) => div()
                .max_w(u(520.0))
                .child(bar(tr(cx, "classic.planning"), None, cx)),
            Some(Load::Failed(message)) => {
                let words = message.text(look(cx).language).to_owned();
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(u(16.0))
                    .child(notice(Level::Fault, words, cx))
                    .child(look_first)
            }
            Some(Load::Ready(plan)) => self.classic_plan(&plan, cx),
        };
        page.children(undo).child(deed)
    }

    fn classic_plan(&self, plan: &ClassicPlan, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let all = div().flex().flex_col().items_start().gap(u(16.0));
        let nothing = if plan.addons.is_empty() {
            Some(tr(cx, "classic.nothing"))
        } else {
            plan.up_to_date.then(|| tr(cx, "classic.up_to_date"))
        };
        let folder = plan.game.display().to_string();
        if let Some(words) = nothing {
            return all
                .child(div().prose().child(text(words)))
                .child(faint(folder, cx))
                .children(notices("classic-notices", &plan.notices, cx));
        }
        let size = format::size(plan.bytes, look(cx).language);
        let what = trf(
            cx,
            "classic.what",
            &[
                ("added", &plan.added.to_string()),
                ("replaced", &plan.replaced.to_string()),
                ("size", &size),
            ],
        );
        let programs = plan
            .scripts
            .iter()
            .take(PROGRAMS)
            .enumerate()
            .map(|(place, path)| {
                div()
                    .id(("program", place))
                    .data()
                    .text_color(ink(p.soft))
                    .child(text(path.clone()))
            });
        let programs: Vec<_> = programs.collect();
        let more = plan.scripts.len().saturating_sub(PROGRAMS);
        let programs = (!plan.scripts.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(u(4.0))
                .child(notice(
                    Level::Warning,
                    trn(cx, "classic.scripts", plan.scripts.len()),
                    cx,
                ))
                .child(div().pl(u(28.0)).children(programs))
                .when(more > 0, |this| {
                    this.child(faint(trn(cx, "count.more", more), cx).pl(u(28.0)))
                })
        });
        all.child(
            div()
                .flex()
                .flex_col()
                .child(div().lead().child(text(what)))
                .child(faint(folder, cx)),
        )
        .children(programs)
        .children(notices("classic-notices", &plan.notices, cx))
        .child(
            wrap(8.0).child(
                button("classic-apply", Kind::Go, None, tr(cx, "classic.apply"), cx)
                    .on_click(cx.listener(|addons, _, _, cx| addons.apply_classic(cx))),
            ),
        )
    }
}

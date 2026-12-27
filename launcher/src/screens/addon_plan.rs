// SPDX-License-Identifier: MPL-2.0
//! An archive on its way into the game: what is in it, what it would do, and the question about its scripts.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, FontWeight, Window, div};
use rsz_launcher_core::addons::{PlanView, RelationKind, ScriptView};
use rsz_launcher_core::text::Level;

use crate::assets::Icon;
use crate::desk::Dialog;
use crate::format;
use crate::logic::addons::{Step, file_name, relation};
use crate::screens::addon_side::page_button;
use crate::screens::addons::Addons;
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::{answer, select, switch};
use crate::ui::input::field;
use crate::ui::old::{card, title};
use crate::ui::states::{bar, failed, notice, notices};
use crate::ui::{Kind, any, badge, button, fact, faint, icon, scroll, text, wrap};

/// So many names of vehicles, sceneries or files are shown.
const NAMES: usize = 12;

impl Addons {
    /// The archive which is worked on, in the place of the list.
    pub(super) fn plan(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let archive = file_name(&self.flow.archive.path);
        let after = self.flow.waiting.len();
        let stop = button("stop", Kind::Plain, None, tr(cx, "stop"), cx)
            .disabled(self.is_stopping())
            .on_click(cx.listener(|addons, _, _, cx| addons.stop(cx)));
        let content: AnyElement = match self.flow.step.clone() {
            Step::Idle => any(div()),
            Step::Looking(progress) => any(working(
                bar(
                    trf(cx, "plan.looking", &[("archive", &archive)]),
                    progress.as_ref(),
                    cx,
                ),
                stop,
            )),
            Step::Installing(plan, progress) => any(working(
                bar(
                    trf(cx, "plan.installing", &[("name", &plan.name)]),
                    progress.as_ref(),
                    cx,
                ),
                stop,
            )),
            Step::Failed(message) => {
                let on = button("next", Kind::Plain, None, tr(cx, "plan.leave"), cx)
                    .on_click(cx.listener(|addons, _, _, cx| addons.go_on(cx)));
                any(failed(&message, Some(on), cx))
            }
            Step::Choosing(plan) => any(self.choosing(&plan, cx)),
            Step::Asking(plan) => any(self.asking(&plan, window, cx)),
        };
        any(card(cx)
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap(u(12.0))
                    .px(u(16.0))
                    .py(u(9.0))
                    .border_b_1()
                    .border_color(ink(palette(cx).line))
                    .child(faint(archive, cx).min_w_0().truncate())
                    .when(after > 0, |this| {
                        this.child(faint(trn(cx, "plan.after", after), cx).flex_none())
                    }),
            )
            .child(content))
    }

    /// The archive holds several add-ons.
    fn choosing(&self, plan: &PlanView, cx: &mut Context<Self>) -> Div {
        let roots: Vec<_> = plan
            .roots
            .iter()
            .enumerate()
            .map(|(place, root)| {
                let of = root.clone();
                let name = if root.is_empty() {
                    tr(cx, "plan.root")
                } else {
                    root.clone().into()
                };
                answer(("root", place), name, "".into(), false, cx).on_click(cx.listener(
                    move |addons, _, _, cx| {
                        let archive = addons.flow.choose(&of);
                        addons.inspect(archive, cx);
                    },
                ))
            })
            .collect();
        let content = div()
            .flex()
            .flex_col()
            .gap(u(12.0))
            .max_w(u(720.0))
            .child(title(tr(cx, "plan.several"), cx))
            .child(faint(tr(cx, "plan.several.about"), cx))
            .children(roots);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(scroll("plan-roots", &self.plan_scroll, content.p(u(10.0))))
            .child(self.deeds(false, plan, cx))
    }

    /// The buttons under a plan.
    fn deeds(&self, install: bool, plan: &PlanView, cx: &mut Context<Self>) -> Div {
        let words = if plan.asks_for_scripts && !self.flow.scripts {
            tr(cx, "plan.install.without")
        } else if plan.relation == RelationKind::Update {
            tr(cx, "plan.install.update")
        } else {
            tr(cx, "plan.install")
        };
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .justify_end()
            .gap(u(10.0))
            .p(u(14.0))
            .border_t_1()
            .border_color(ink(palette(cx).line))
            .child(
                button("leave", Kind::Plain, None, tr(cx, "plan.leave"), cx)
                    .on_click(cx.listener(|addons, _, _, cx| addons.go_on(cx))),
            )
            .when(install, |this| {
                this.child(
                    button("install", Kind::Go, Some(Icon::Plus), words, cx)
                        .disabled(!plan.installable)
                        .on_click(cx.listener(|addons, _, _, cx| addons.install(cx))),
                )
            })
    }

    fn asking(&mut self, plan: &PlanView, window: &Window, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let p = palette(cx);
        let installed = plan.installed.clone().unwrap_or_default();
        let known = |text: &str| {
            if text.is_empty() {
                "?".to_owned()
            } else {
                text.to_owned()
            }
        };
        let what = trf(
            cx,
            relation(plan.relation),
            &[
                ("version", &known(&plan.version)),
                ("installed", &known(&installed)),
            ],
        );
        let by = plan.authors.join(", ");
        let left = div()
            .flex()
            .flex_col()
            .gap(u(12.0))
            .flex_1()
            .min_w(u(330.0))
            .child(
                div()
                    .text_size(u(22.0))
                    .line_height(u(28.0))
                    .font_weight(FontWeight::BOLD)
                    .child(text(plan.name.clone())),
            )
            .child(div().text_size(u(15.0)).line_height(u(21.0)).child(text(what)))
            .when(!by.is_empty(), |this| {
                this.child(faint(trf(cx, "addons.by", &[("authors", &by)]), cx))
            })
            .child(
                wrap(6.0).children(plan.kinds.iter().enumerate().map(|(place, kind)| {
                    div()
                        .id(("kind", place))
                        .child(badge(kind.text(language).to_owned(), p.soft))
                })),
            )
            .children(notices("plan-notices", &plan.notices, cx))
            .when(plan.more_notices > 0, |this| {
                this.child(faint(trn(cx, "count.more", plan.more_notices), cx))
            })
            .when(!plan.description.trim().is_empty(), |this| {
                this.child(
                    div()
                        .text_size(u(15.0))
                        .line_height(u(22.0))
                        .child(text(plan.description.trim().to_owned())),
                )
            })
            .child(
                wrap(24.0)
                    .when(!plan.version.is_empty(), |this| {
                        this.child(fact(tr(cx, "addons.version"), plan.version.clone(), cx))
                    })
                    .child(fact(tr(cx, "addons.files"), format::whole(plan.files as u64), cx))
                    .child(fact(tr(cx, "addons.size"), format::size(plan.size, language), cx)),
            )
            .when(!plan.licence.is_empty(), |this| {
                this.child(faint(
                    trf(cx, "addons.licence", &[("licence", &plan.licence)]),
                    cx,
                ))
            })
            .children(names(
                "plan-sceneries",
                tr(cx, "plan.sceneries"),
                &plan.sceneries,
                cx,
            ))
            .children(names(
                "plan-vehicles",
                tr(cx, "plan.vehicles"),
                &plan.vehicles,
                cx,
            ))
            .child(wrap(8.0).children(self.readme(plan, cx)).children(page_button(
                "plan-page",
                &plan.homepage,
                cx,
            )))
            .child(self.placing(plan, window, cx));
        let right = div()
            .flex()
            .flex_col()
            .gap(u(14.0))
            .flex_1()
            .min_w(u(330.0))
            .children(self.scripts(plan, cx))
            .children(self.conflicts(plan, cx));
        let columns = div()
            .flex()
            .flex_wrap()
            .items_start()
            .gap(u(28.0))
            .child(left)
            .child(right);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(scroll("plan", &self.plan_scroll, columns.p(u(10.0))))
            .child(self.deeds(true, plan, cx))
    }

    fn readme(&self, plan: &PlanView, cx: &mut Context<Self>) -> Option<gpui_kit::base::Button> {
        let words = plan.readme.clone()?;
        Some(
            button(
                "readme",
                Kind::Plain,
                Some(Icon::Document),
                tr(cx, "plan.readme"),
                cx,
            )
            .on_click(
                cx.listener(move |addons, _, _, cx| addons.read(tr(cx, "plan.readme"), words.clone(), cx)),
            ),
        )
    }

    fn read(&self, title: gpui_kit::SharedString, words: String, cx: &mut Context<Self>) {
        self.desk.update(cx, |desk, cx| {
            desk.show(
                Dialog::Read {
                    title,
                    text: words.into(),
                    file: None,
                },
                cx,
            );
        });
    }

    /// What the archive didn't say and the player can: where it belongs, and what it is a new version of.
    fn placing(&mut self, plan: &PlanView, window: &Window, cx: &mut Context<Self>) -> Div {
        let ask_place = !plan.installable || self.flow.archive.place.is_some();
        let others: Vec<_> = self
            .view
            .ready()
            .map(|view| view.addons.clone())
            .unwrap_or_default();
        let ask_id =
            !others.is_empty() && (plan.relation == RelationKind::New || self.flow.archive.id.is_some());
        let this = cx.entity();
        let of = ask_id.then(|| {
            let mut options = vec![(None, tr(cx, "plan.of_none"))];
            options.extend(
                others
                    .into_iter()
                    .map(|addon| (Some(addon.id), addon.name.into())),
            );
            div()
                .flex()
                .flex_col()
                .gap(u(4.0))
                .child(faint(tr(cx, "plan.of"), cx))
                .child(select(
                    "plan-of",
                    tr(cx, "plan.of"),
                    options,
                    &self.flow.archive.id,
                    move |id, _, cx| {
                        this.update(cx, |addons, cx| {
                            let archive = addons.flow.again(|archive| archive.id.clone_from(id));
                            addons.inspect(archive, cx);
                        });
                    },
                    cx,
                ))
        });
        div()
            .flex()
            .flex_col()
            .gap(u(12.0))
            .max_w(u(420.0))
            .children(of)
            .when(ask_place, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(u(6.0))
                        .child(faint(tr(cx, "plan.place"), cx))
                        .child(
                            div()
                                .flex()
                                .gap(u(8.0))
                                .child(div().flex_1().min_w_0().child(field(
                                    "place",
                                    Some(Icon::Folder),
                                    &self.place,
                                    window,
                                    cx,
                                )))
                                .child(
                                    button("look-again", Kind::Plain, None, tr(cx, "plan.look_again"), cx)
                                        .on_click(cx.listener(|addons, _, _, cx| {
                                            let typed = addons.place.read(cx).value().trim().to_owned();
                                            let archive = addons.flow.again(|archive| {
                                                archive.place = (!typed.is_empty()).then_some(typed);
                                            });
                                            addons.inspect(archive, cx);
                                        })),
                                ),
                        )
                        .child(faint(tr(cx, "plan.place.about"), cx)),
                )
            })
    }

    /// The scripts: a program somebody else wrote is only put in when the player has said so.
    fn scripts(&self, plan: &PlanView, cx: &mut Context<Self>) -> Option<Div> {
        if plan.scripts.is_empty() {
            return None;
        }
        let this = cx.entity();
        let rows: Vec<_> = plan
            .scripts
            .iter()
            .take(200)
            .enumerate()
            .map(|(place, script)| self.script(place, script, cx))
            .collect();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(u(10.0))
                .child(title(tr(cx, "scripts.title"), cx))
                .child(if plan.asks_for_scripts {
                    notice(Level::Warning, tr(cx, "scripts.warning"), cx)
                } else {
                    notice(Level::Note, tr(cx, "scripts.known"), cx)
                })
                .child(div().flex().flex_col().gap(u(4.0)).children(rows))
                .when(plan.asks_for_scripts, |this_div| {
                    this_div.child(switch(
                        "with-scripts",
                        tr(cx, "scripts.install"),
                        self.flow.scripts,
                        move |on, _, cx| {
                            this.update(cx, |addons, cx| {
                                addons.flow.scripts = on;
                                cx.notify();
                            });
                        },
                        cx,
                    ))
                }),
        )
    }

    fn script(&self, place: usize, script: &ScriptView, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let about = format!("{} · {}", script.language, format::size(script.size, language));
        let (path, words) = (script.path.clone(), script.text.clone());
        div()
            .flex()
            .items_center()
            .gap(u(8.0))
            .child(icon(Icon::Script, 16.0).text_color(ink(palette(cx).soft)))
            .child(
                div()
                    .id(("script", place))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(u(14.0))
                            .line_height(u(19.0))
                            .truncate()
                            .child(text(script.path.clone())),
                    )
                    .child(faint(
                        if script.in_game {
                            format!("{about} · {}", tr(cx, "scripts.in_game"))
                        } else {
                            about
                        },
                        cx,
                    )),
            )
            .children(words.map(|words| {
                button(
                    ("read-script", place),
                    Kind::Plain,
                    None,
                    tr(cx, "scripts.read"),
                    cx,
                )
                .on_click(
                    cx.listener(move |addons, _, _, cx| addons.read(path.clone().into(), words.clone(), cx)),
                )
            }))
    }

    /// The files which are there already.
    fn conflicts(&self, plan: &PlanView, cx: &mut Context<Self>) -> Option<Div> {
        let hiding: Vec<_> = plan
            .conflicts
            .iter()
            .filter(|conflict| !conflict.merged && !conflict.same_size)
            .collect();
        if plan.conflict_count == 0 {
            return None;
        }
        let more = plan.conflict_count.saturating_sub(hiding.len().min(NAMES));
        let rows: Vec<_> = hiding
            .into_iter()
            .take(NAMES)
            .enumerate()
            .map(|(place, conflict)| {
                let whose = conflict
                    .addon
                    .as_ref()
                    .map_or_else(|| tr(cx, "plan.of_game"), |id| id.clone().into());
                div()
                    .id(("conflict", place))
                    .child(
                        div()
                            .text_size(u(14.0))
                            .line_height(u(19.0))
                            .child(text(conflict.path.clone())),
                    )
                    .child(faint(whose, cx))
            })
            .collect();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(u(8.0))
                .child(title(trn(cx, "plan.conflicts", plan.conflict_count), cx))
                .child(faint(tr(cx, "plan.conflicts.about"), cx))
                .children(rows)
                .when(more > 0, |this| {
                    this.child(faint(trn(cx, "count.more", more), cx))
                }),
        )
    }
}

fn working(bar: Div, stop: gpui_kit::base::Button) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .items_center()
        .justify_center()
        .gap(u(16.0))
        .p(u(24.0))
        .child(
            div()
                .w_full()
                .max_w(u(520.0))
                .flex()
                .flex_col()
                .gap(u(14.0))
                .child(bar)
                .child(div().flex().child(stop)),
        )
}

/// The first of some names, with how many more there are.
fn names(
    id: &'static str,
    label: gpui_kit::SharedString,
    names: &[String],
    cx: &Context<Addons>,
) -> Option<gpui_kit::Stateful<Div>> {
    if names.is_empty() {
        return None;
    }
    let mut shown = names.iter().take(NAMES).cloned().collect::<Vec<_>>().join(", ");
    if names.len() > NAMES {
        shown = format!("{shown}, {}", trn(cx, "count.more", names.len() - NAMES));
    }
    Some(
        div()
            .id(id)
            .flex()
            .flex_col()
            .child(faint(format!("{label} ({})", names.len()), cx))
            .child(div().text_size(u(14.5)).line_height(u(20.0)).child(text(shown))),
    )
}

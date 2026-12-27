// SPDX-License-Identifier: MPL-2.0
//! All about one add-on, and what concerns all of them: hidden files, the check of the game, and the original.

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, SharedString, div};
use rsz_launcher_core::addons::{AddonCheck, AddonView, OverlapView};
use rsz_launcher_core::classic::ClassicPlan;
use rsz_launcher_core::launcher::Request;
use rsz_launcher_core::text::Level;

use crate::assets::Icon;
use crate::format;
use crate::load::Load;
use crate::screens::addons::Addons;
use crate::screens::drive::show_document;
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::old::{card, title};
use crate::ui::states::{bar, notice, notices};
use crate::ui::{Kind, badge, button, fact, faint, icon, icon_button, scroll, text, wrap};

/// So many hidden files are named.
const OVERLAPS: usize = 60;
/// So many places of a fault are named.
const PLACES: usize = 8;

/// A button for a page outside, or nothing if there is none.
pub fn page_button(
    id: &'static str,
    address: &str,
    cx: &mut Context<Addons>,
) -> Option<gpui_kit::base::Button> {
    let address = address.trim().to_owned();
    (!address.is_empty()).then(|| {
        button(id, Kind::Plain, Some(Icon::Outside), tr(cx, "addons.page"), cx).on_click(cx.listener(
            move |addons, _, _, cx| {
                addons.desk.update(cx, |desk, cx| desk.open_page(&address, cx));
            },
        ))
    })
}

impl Addons {
    /// The right side: the chosen add-on, or what concerns all of them.
    pub(super) fn side(&mut self, whole: bool, cx: &mut Context<Self>) -> Div {
        let chosen = self.chosen.as_ref();
        let addon = self
            .view
            .ready()
            .and_then(|view| view.addons.iter().find(|addon| Some(&addon.id) == chosen))
            .cloned();
        let content = match addon {
            Some(addon) => self.one(&addon, whole, cx),
            None => self.all(cx),
        };
        card(cx)
            .size_full()
            .child(scroll("addon-side", &self.side.clone(), content.p(u(10.0))))
    }

    fn one(&mut self, addon: &AddonView, whole: bool, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let p = palette(cx);
        let view = self.view.ready();
        let at = view
            .and_then(|view| view.addons.iter().position(|other| other.id == addon.id))
            .unwrap_or(0);
        let count = view.map_or(0, |view| view.addons.len());
        let by = addon.authors.join(", ");
        let documents: Vec<_> = addon
            .documents
            .iter()
            .take(8)
            .enumerate()
            .map(|(place, path)| {
                let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned();
                let (path, id, title) = (path.clone(), addon.id.clone(), SharedString::from(name.clone()));
                button(
                    ("addon-document", place),
                    Kind::Plain,
                    Some(Icon::Document),
                    name,
                    cx,
                )
                .on_click(cx.listener(move |addons, _, _, cx| {
                    let request = Request::Document {
                        path: path.clone(),
                        addon: Some(id.clone()),
                    };
                    show_document(&addons.desk, title.clone(), request, cx);
                }))
            })
            .collect();
        let back = button("back", Kind::Quiet, Some(Icon::Left), tr(cx, "addons.back"), cx).on_click(
            cx.listener(|addons, _, _, cx| {
                addons.chosen = None;
                cx.notify();
            }),
        );
        let (up, down, check, uninstall) = (
            addon.id.clone(),
            addon.id.clone(),
            addon.id.clone(),
            addon.clone(),
        );
        let installed = rsz_launcher_core::date::Date::of(addon.installed);
        div()
            .flex()
            .flex_col()
            .gap(u(12.0))
            .when(whole, |this| this.child(div().flex().child(back)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(4.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(u(19.0))
                            .line_height(u(25.0))
                            .font_weight(FontWeight::BOLD)
                            .child(text(addon.name.clone())),
                    )
                    .child(
                        icon_button("up", Icon::Up, tr(cx, "addons.up"), cx)
                            .disabled(at + 1 >= count)
                            .on_click(cx.listener(move |addons, _, _, cx| addons.order(&up, true, cx))),
                    )
                    .child(
                        icon_button("down", Icon::Down, tr(cx, "addons.down"), cx)
                            .disabled(at == 0)
                            .on_click(cx.listener(move |addons, _, _, cx| addons.order(&down, false, cx))),
                    ),
            )
            .when(!by.is_empty(), |this| {
                this.child(faint(trf(cx, "addons.by", &[("authors", &by)]), cx))
            })
            .child(
                wrap(6.0).children(addon.kinds.iter().enumerate().map(|(place, kind)| {
                    div()
                        .id(("kind", place))
                        .child(badge(kind.text(language).to_owned(), p.soft))
                })),
            )
            .children(notices("addon-notices", &addon.notices, cx))
            .when(!addon.description.trim().is_empty(), |this| {
                this.child(
                    div()
                        .text_size(u(15.0))
                        .line_height(u(22.0))
                        .child(text(addon.description.trim().to_owned())),
                )
            })
            .child(
                wrap(24.0)
                    .when(!addon.version.is_empty(), |this| {
                        this.child(fact(tr(cx, "addons.version"), addon.version.clone(), cx))
                    })
                    .child(fact(tr(cx, "addons.files"), format::whole(addon.files), cx))
                    .child(fact(
                        tr(cx, "addons.size"),
                        format::size(addon.size, language),
                        cx,
                    ))
                    .child(fact(
                        tr(cx, "addons.since"),
                        format::date(installed, language),
                        cx,
                    )),
            )
            .when(addon.scripts > 0, |this| {
                this.child(notice(
                    Level::Warning,
                    trn(cx, "addons.scripts", addon.scripts as usize),
                    cx,
                ))
            })
            .when(!addon.licence.is_empty(), |this| {
                this.child(faint(
                    trf(cx, "addons.licence", &[("licence", &addon.licence)]),
                    cx,
                ))
            })
            .when(!addon.archive.is_empty(), |this| {
                this.child(faint(trf(cx, "addons.from", &[("archive", &addon.archive)]), cx))
            })
            .child(
                wrap(8.0)
                    .children(documents)
                    .children(page_button("addon-page", &addon.homepage, cx)),
            )
            .children(self.versions(addon, cx))
            .child(
                wrap(8.0)
                    .child(
                        button(
                            "check",
                            Kind::Plain,
                            Some(Icon::Tools),
                            tr(cx, "addons.check"),
                            cx,
                        )
                        .disabled(self.checking.is_some())
                        .on_click(cx.listener(move |addons, _, _, cx| addons.check(Some(check.clone()), cx))),
                    )
                    .child(
                        button(
                            "uninstall",
                            Kind::Grave,
                            Some(Icon::Bin),
                            tr(cx, "addons.uninstall"),
                            cx,
                        )
                        .on_click(cx.listener(move |addons, _, _, cx| addons.uninstall(&uninstall, cx))),
                    ),
            )
            .children(self.outcome(Some(&addon.id), cx))
    }

    fn versions(&self, addon: &AddonView, cx: &mut Context<Self>) -> Option<Div> {
        if addon.others.is_empty() {
            return None;
        }
        let language = look(cx).language;
        let rows: Vec<_> = addon
            .others
            .iter()
            .enumerate()
            .map(|(place, other)| {
                let day = format::date(rsz_launcher_core::date::Date::of(other.installed), language);
                let name = if other.version.is_empty() {
                    day.clone()
                } else {
                    format!("{} · {day}", other.version)
                };
                let (id, number) = (addon.id.clone(), other.number);
                div()
                    .flex()
                    .items_center()
                    .gap(u(10.0))
                    .child(
                        div()
                            .id(("version", place))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(text(name)),
                    )
                    .child(
                        button(
                            ("roll-back", place),
                            Kind::Plain,
                            Some(Icon::Undo),
                            tr(cx, "addons.roll_back"),
                            cx,
                        )
                        .on_click(cx.listener(move |addons, _, _, cx| {
                            let request = Request::RollBackAddon {
                                id: id.clone(),
                                number: Some(number),
                            };
                            addons.send(request, true, cx);
                        })),
                    )
            })
            .collect();
        let id = addon.id.clone();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(u(8.0))
                .child(title(tr(cx, "addons.versions"), cx))
                .children(rows)
                .child(
                    div().flex().child(
                        button(
                            "drop-old",
                            Kind::Plain,
                            Some(Icon::Bin),
                            tr(cx, "addons.drop_old"),
                            cx,
                        )
                        .on_click(cx.listener(move |addons, _, _, cx| {
                            addons.send(Request::DropOldAddon { id: id.clone() }, false, cx)
                        })),
                    ),
                ),
        )
    }

    /// What concerns all add-ons.
    fn all(&mut self, cx: &mut Context<Self>) -> Div {
        let view = self.view.ready();
        let overlaps: Vec<OverlapView> = view.map(|view| view.overlaps.clone()).unwrap_or_default();
        let names = |ids: &[String]| {
            let known = |id: &String| {
                let addon = view.and_then(|view| view.addons.iter().find(|addon| addon.id == *id));
                addon.map_or(id.as_str(), |addon| addon.name.as_str()).to_owned()
            };
            ids.iter().rev().map(known).collect::<Vec<_>>().join(" > ")
        };
        let rows: Vec<_> = overlaps
            .iter()
            .take(OVERLAPS)
            .enumerate()
            .map(|(place, overlap)| {
                let how = if overlap.merged {
                    Some(tr(cx, "overlap.merged"))
                } else if overlap.same {
                    Some(tr(cx, "overlap.same"))
                } else {
                    None
                };
                div()
                    .id(("overlap", place))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(u(14.0))
                            .line_height(u(19.0))
                            .child(text(overlap.path.clone())),
                    )
                    .child(faint(names(&overlap.addons), cx))
                    .children(how.map(|how| faint(how, cx)))
            })
            .collect();
        let harmless = view.map_or(0, |view| view.harmless);
        let game = self
            .desk
            .read(cx)
            .state
            .ready()
            .and_then(|state| state.game.as_ref());
        let classic = game.is_some_and(|game| game.found.check.has_program);
        let is_there = game.is_some();
        div()
            .flex()
            .flex_col()
            .gap(u(12.0))
            .child(title(tr(cx, "addons.whole"), cx))
            .child(faint(tr(cx, "addons.whole.about"), cx))
            .child(
                div().flex().child(
                    button(
                        "check-game",
                        Kind::Plain,
                        Some(Icon::Tools),
                        tr(cx, "addons.check_game"),
                        cx,
                    )
                    .disabled(self.checking.is_some() || !is_there)
                    .on_click(cx.listener(|addons, _, _, cx| addons.check(None, cx))),
                ),
            )
            .children(self.outcome(None, cx))
            .when(classic, |this| this.child(self.classic(cx)))
            .when(!rows.is_empty(), |this| {
                this.child(title(tr(cx, "overlap.title"), cx))
                    .child(faint(tr(cx, "overlap.about"), cx))
                    .when(harmless > 0, |this| {
                        this.child(faint(trn(cx, "overlap.harmless", harmless), cx))
                    })
                    .children(rows)
            })
    }

    /// Putting the add-ons into the folder of the original.
    fn classic(&mut self, cx: &mut Context<Self>) -> Div {
        let applied = self
            .desk
            .read(cx)
            .state
            .ready()
            .and_then(|state| state.game.as_ref())
            .map_or(0, |game| game.applied);
        let part = div()
            .flex()
            .flex_col()
            .gap(u(10.0))
            .child(title(tr(cx, "classic.title"), cx));
        let undo = (applied > 0).then(|| {
            button(
                "classic-undo",
                Kind::Plain,
                Some(Icon::Undo),
                tr(cx, "classic.undo"),
                cx,
            )
            .disabled(self.applying.is_some())
            .on_click(cx.listener(|addons, _, _, cx| addons.undo_classic(cx)))
        });
        if let Some(work) = &self.applying {
            let stop = button("classic-stop", Kind::Plain, None, tr(cx, "stop"), cx).on_click(cx.listener(
                |addons, _, _, _| {
                    if let Some(work) = &addons.applying {
                        work.cancel.cancel();
                    }
                },
            ));
            return part
                .child(bar(tr(cx, "classic.applying"), work.progress.as_ref(), cx))
                .child(div().flex().child(stop));
        }
        let part = part
            .child(faint(tr(cx, "classic.about"), cx))
            .when(applied > 0, |this| {
                this.child(notice(Level::Note, trn(cx, "classic.applied", applied), cx))
            });
        let look_first = button(
            "classic-plan",
            Kind::Plain,
            Some(Icon::Search),
            tr(cx, "classic.plan"),
            cx,
        )
        .on_click(cx.listener(|addons, _, _, cx| addons.plan_classic(cx)));
        match self.classic.clone() {
            None => part.child(wrap(8.0).child(look_first).children(undo)),
            Some(Load::Waiting) => part.child(bar(tr(cx, "classic.planning"), None, cx)),
            Some(Load::Failed(message)) => part
                .child(notice(
                    Level::Fault,
                    message.text(look(cx).language).to_owned(),
                    cx,
                ))
                .child(wrap(8.0).child(look_first).children(undo)),
            Some(Load::Ready(plan)) => part.child(self.classic_plan(&plan, cx)).child(
                wrap(8.0)
                    .child(
                        button(
                            "classic-apply",
                            Kind::Plain,
                            Some(Icon::Check),
                            tr(cx, "classic.apply"),
                            cx,
                        )
                        .disabled(plan.up_to_date || plan.addons.is_empty())
                        .on_click(cx.listener(|addons, _, _, cx| addons.apply_classic(cx))),
                    )
                    .children(undo),
            ),
        }
    }

    fn classic_plan(&self, plan: &ClassicPlan, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let state = if plan.addons.is_empty() {
            Some(tr(cx, "classic.nothing"))
        } else {
            plan.up_to_date.then(|| tr(cx, "classic.up_to_date"))
        };
        div()
            .flex()
            .flex_col()
            .gap(u(8.0))
            .child(faint(plan.game.display().to_string(), cx))
            .children(state.map(|state| notice(Level::Note, state, cx)))
            .when(!plan.up_to_date && !plan.addons.is_empty(), |this| {
                this.child(
                    wrap(24.0)
                        .child(fact(tr(cx, "classic.added"), plan.added.to_string(), cx))
                        .child(fact(tr(cx, "classic.replaced"), plan.replaced.to_string(), cx))
                        .child(fact(
                            tr(cx, "addons.size"),
                            format::size(plan.bytes, language),
                            cx,
                        )),
                )
            })
            .when(!plan.scripts.is_empty(), |this| {
                this.child(notice(
                    Level::Warning,
                    trn(cx, "classic.scripts", plan.scripts.len()),
                    cx,
                ))
                .child(faint(
                    plan.scripts
                        .iter()
                        .take(12)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join("\n"),
                    cx,
                ))
            })
            .children(notices("classic-notices", &plan.notices, cx))
    }

    /// What the last check has found, if it was of this.
    fn outcome(&self, of: Option<&String>, cx: &mut Context<Self>) -> Option<Div> {
        let (checked, check) = self.check.as_ref()?;
        if checked.as_ref() != of {
            return None;
        }
        match check {
            // the bar over the screen shows how far it is
            Load::Waiting => None,
            Load::Failed(message) => {
                let words = message.text(look(cx).language).to_owned();
                Some(div().child(notice(Level::Fault, words, cx)))
            }
            Load::Ready(check) => Some(self.faults(check, cx)),
        }
    }

    fn faults(&self, check: &AddonCheck, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let p = palette(cx);
        let good = check.files.is_empty() && check.faults.is_empty() && check.complete;
        let groups: Vec<_> = check
            .faults
            .iter()
            .enumerate()
            .map(|(place, group)| {
                let places: Vec<_> = group
                    .places
                    .iter()
                    .take(PLACES)
                    .map(|place| {
                        let at = if place.line > 0 {
                            format!("{}:{}", place.file, place.line)
                        } else {
                            place.file.clone()
                        };
                        if place.users.is_empty() {
                            at
                        } else {
                            format!("{at} ({})", place.users.join(", "))
                        }
                    })
                    .collect();
                let more = group.count.saturating_sub(places.len());
                div()
                    .id(("fault", place))
                    .flex()
                    .flex_col()
                    .gap(u(3.0))
                    .child(notice(
                        group.level,
                        format!("{} ({})", group.title.text(language), group.count),
                        cx,
                    ))
                    .child(faint(group.repair.text(language).to_owned(), cx).pl(u(26.0)))
                    .child(faint(places.join("\n"), cx).pl(u(26.0)))
                    .when(more > 0, |this| {
                        this.child(faint(trn(cx, "count.more", more), cx).pl(u(26.0)))
                    })
            })
            .collect();
        let hidden = check.fault_count.saturating_sub(check.faults.len());
        div()
            .flex()
            .flex_col()
            .gap(u(10.0))
            .child(title(tr(cx, "check.title"), cx))
            .child(if good {
                div()
                    .flex()
                    .items_center()
                    .gap(u(8.0))
                    .child(icon(Icon::Check, 18.0).text_color(ink(p.clear)))
                    .child(text(check.summary.message.text(language).to_owned()))
            } else {
                notice(
                    check.summary.level,
                    check.summary.message.text(language).to_owned(),
                    cx,
                )
            })
            .when(!check.complete, |this| {
                this.child(faint(tr(cx, "check.stopped"), cx))
            })
            .children(notices("check-files", &check.files, cx))
            .children(groups)
            .when(hidden > 0, |this| {
                this.child(faint(trn(cx, "count.more", hidden), cx))
            })
    }
}

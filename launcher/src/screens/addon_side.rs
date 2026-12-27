// SPDX-License-Identifier: MPL-2.0
//! All about one add-on: what it is, what it collides with, what a check of it has found, and what can be done with it. All words of
//! its author are shown as plain text.

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, SharedString, Stateful, div};
use rsz_launcher_core::addons::{AddonCheck, AddonView, FaultGroup};
use rsz_launcher_core::launcher::Request;
use rsz_launcher_core::text::Level;

use crate::format;
use crate::load::Load;
use crate::logic::addons::order::{name_of, neighbours};
use crate::screens::addons::Addons;
use crate::screens::drive::show_document;
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::page::row;
use crate::ui::states::{bar, notice, notices};
use crate::ui::{Kind, button, faint, heading, text, wrap};

/// So many places of a fault are named.
const PLACES: usize = 8;
/// So many texts of an author are offered.
const DOCUMENTS: usize = 8;

/// A button for a page outside, or nothing if there is none. It opens after a question only.
pub fn page_button(
    id: &'static str,
    address: &str,
    cx: &mut Context<Addons>,
) -> Option<gpui_kit::base::Button> {
    let address = address.trim().to_owned();
    (!address.is_empty()).then(|| {
        button(id, Kind::Plain, None, tr(cx, "addons.page"), cx).on_click(cx.listener(
            move |addons, _, _, cx| {
                addons.desk.update(cx, |desk, cx| desk.open_page(&address, cx));
            },
        ))
    })
}

/// A word and beside it what there is to say, below others of its kind. Nothing when there is nothing to say.
#[track_caller]
pub fn said(
    word: SharedString,
    what: impl Into<SharedString>,
    cx: &Context<Addons>,
) -> Option<Stateful<Div>> {
    let what = what.into();
    if what.trim().is_empty() {
        return None;
    }
    let p = palette(cx);
    Some(
        div()
            .id(word.clone())
            .flex()
            .gap(u(16.0))
            .py(u(4.0))
            .control()
            .child(
                div()
                    .flex_none()
                    .w(u(112.0))
                    .text_color(ink(p.soft))
                    .child(text(word)),
            )
            .child(div().flex_1().min_w_0().child(text(what))),
    )
}

impl Addons {
    /// The chosen add-on.
    pub(super) fn one(&self, addon: &AddonView, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let authors = addon.authors.join(", ");
        let (check, uninstall) = (addon.id.clone(), addon.clone());
        let deeds = wrap(8.0)
            .child(
                button("check", Kind::Plain, None, tr(cx, "addons.check"), cx)
                    .disabled(self.checking.is_some())
                    .on_click(cx.listener(move |addons, _, _, cx| addons.check(Some(check.clone()), cx))),
            )
            .children(page_button("addon-page", &addon.homepage, cx))
            .child(
                button("uninstall", Kind::Grave, None, tr(cx, "addons.uninstall"), cx)
                    .on_click(cx.listener(move |addons, _, _, cx| addons.uninstall(&uninstall, cx))),
            );
        let description = addon.description.trim();
        div()
            .flex()
            .flex_col()
            .gap(u(20.0))
            .pb(u(40.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(div().w_full().heading().child(text(addon.name.clone())))
                    .when(!authors.is_empty(), |this| {
                        this.child(div().control().text_color(ink(p.soft)).child(text(authors)))
                    }),
            )
            .children(notices("addon-notices", &addon.notices, cx))
            .when(addon.scripts > 0, |this| {
                let words = trn(cx, "addons.scripts", addon.scripts as usize);
                this.child(notice(Level::Warning, words, cx))
            })
            .when(!description.is_empty(), |this| {
                this.child(div().prose().child(text(description.to_owned())))
            })
            .child(deeds)
            .children(self.outcome(Some(&addon.id), cx))
            .child(self.facts(addon, cx))
            .children(self.documents(addon, cx))
            .children(self.versions(addon, cx))
    }

    /// What is known of an add-on, a line for each.
    fn facts(&self, addon: &AddonView, cx: &Context<Self>) -> Div {
        let language = look(cx).language;
        let kinds: Vec<_> = addon
            .kinds
            .iter()
            .map(|kind| kind.text(language).to_owned())
            .collect();
        let (under, over) = self.view.ready().map_or_else(Default::default, |view| {
            let names = |ids: Vec<String>| {
                let names = ids.iter().map(|id| name_of(&view.addons, id));
                names.collect::<Vec<_>>().join(", ")
            };
            let (under, over) = neighbours(&view.overlaps, &addon.id);
            (names(under), names(over))
        });
        let files = usize::try_from(addon.files).unwrap_or(usize::MAX);
        let size = format!(
            "{}, {}",
            format::size(addon.size, language),
            trn(cx, "addons.files", files)
        );
        let day = format::date(rsz_launcher_core::date::Date::of(addon.installed), language);
        div()
            .flex()
            .flex_col()
            .children(said(tr(cx, "addons.kinds"), kinds.join(", "), cx))
            .children(said(tr(cx, "addons.version"), addon.version.clone(), cx))
            .children(said(tr(cx, "addons.size"), size, cx))
            .children(said(tr(cx, "addons.hides"), under, cx))
            .children(said(tr(cx, "addons.hidden_by"), over, cx))
            .children(said(tr(cx, "addons.since"), day, cx))
            .children(said(tr(cx, "addons.from"), addon.archive.clone(), cx))
            .children(said(tr(cx, "addons.licence"), addon.licence.clone(), cx))
    }

    fn documents(&self, addon: &AddonView, cx: &mut Context<Self>) -> Option<Div> {
        if addon.documents.is_empty() {
            return None;
        }
        let all = addon.documents.iter().take(DOCUMENTS).enumerate();
        let all: Vec<_> = all
            .map(|(place, path)| {
                let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned();
                let (path, id, title) = (path.clone(), addon.id.clone(), SharedString::from(name.clone()));
                button(("addon-document", place), Kind::Plain, None, name, cx).on_click(cx.listener(
                    move |addons, _, _, cx| {
                        let request = Request::Document {
                            path: path.clone(),
                            addon: Some(id.clone()),
                        };
                        show_document(&addons.desk, title.clone(), request, cx);
                    },
                ))
            })
            .collect();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(u(8.0))
                .child(heading(tr(cx, "addons.documents")))
                .child(wrap(8.0).children(all)),
        )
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
                let (name, about) = if other.version.is_empty() {
                    (day, None)
                } else {
                    (other.version.clone(), Some(day.into()))
                };
                let (id, number) = (addon.id.clone(), other.number);
                let back = button(
                    ("roll-back", place),
                    Kind::Plain,
                    None,
                    tr(cx, "addons.roll_back"),
                    cx,
                );
                let back = back.on_click(cx.listener(move |addons, _, _, cx| {
                    let request = Request::RollBackAddon {
                        id: id.clone(),
                        number: Some(number),
                    };
                    addons.send(request, true, cx);
                }));
                row(("version", place), name.into(), about, back, cx)
            })
            .collect();
        let of = addon.clone();
        Some(
            div()
                .flex()
                .flex_col()
                .child(heading(tr(cx, "addons.versions")))
                .children(rows)
                .child(
                    div().flex().pt(u(8.0)).child(
                        button("drop-old", Kind::Grave, None, tr(cx, "addons.drop_old"), cx)
                            .on_click(cx.listener(move |addons, _, _, cx| addons.drop_old(&of, cx))),
                    ),
                ),
        )
    }

    /// Whether this is being checked just now.
    pub(super) fn is_checking(&self, of: Option<&String>) -> bool {
        let checked = self.check.as_ref().map(|(checked, _)| checked.as_ref());
        self.checking.is_some() && checked == Some(of)
    }

    /// What the last check has found, if it was of this, or how far it is.
    pub(super) fn outcome(&self, of: Option<&String>, cx: &mut Context<Self>) -> Option<Div> {
        let (checked, check) = self.check.as_ref()?;
        if checked.as_ref() != of {
            return None;
        }
        match check {
            Load::Waiting => {
                let progress = self.checking.as_ref().and_then(|work| work.progress.as_ref());
                let stop = button("stop-check", Kind::Plain, None, tr(cx, "stop"), cx).on_click(cx.listener(
                    |addons, _, _, _| {
                        if let Some(work) = &addons.checking {
                            work.cancel.cancel();
                        }
                    },
                ));
                Some(
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(u(8.0))
                        .max_w(u(520.0))
                        .child(bar(tr(cx, "addons.checking"), progress, cx).w_full())
                        .child(stop),
                )
            }
            Load::Failed(message) => {
                let words = message.text(look(cx).language).to_owned();
                Some(div().child(notice(Level::Fault, words, cx)))
            }
            Load::Ready(check) => Some(self.found(check, cx)),
        }
    }

    fn found(&self, check: &AddonCheck, cx: &Context<Self>) -> Div {
        let language = look(cx).language;
        let summary = check.summary.message.text(language).to_owned();
        let groups: Vec<_> = check
            .faults
            .iter()
            .enumerate()
            .map(|(place, group)| fault(place, group, cx))
            .collect();
        let hidden = check.fault_count.saturating_sub(check.faults.len());
        let files = check.file_count.saturating_sub(check.files.len());
        div()
            .flex()
            .flex_col()
            .gap(u(20.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(u(4.0))
                    .child(heading(tr(cx, "check.title")))
                    .child(div().prose().child(text(summary)))
                    .when(!check.complete, |this| {
                        this.child(faint(tr(cx, "check.stopped"), cx))
                    }),
            )
            .children(notices("check-files", &check.files, cx))
            .when(files > 0, |this| {
                this.child(faint(trn(cx, "count.more", files), cx).pl(u(28.0)))
            })
            .children(groups)
            .when(hidden > 0, |this| {
                this.child(faint(trn(cx, "count.more", hidden), cx))
            })
    }
}

/// One kind of fault: what is wrong and how often, how it is repaired, and where it is.
fn fault(place: usize, group: &FaultGroup, cx: &Context<Addons>) -> Stateful<Div> {
    let language = look(cx).language;
    let p = palette(cx);
    let places = group.places.iter().take(PLACES).enumerate().map(|(at, place)| {
        let mut words = place.file.clone();
        if place.line > 0 {
            words = format!("{words}:{}", place.line);
        }
        if !place.users.is_empty() {
            words = format!("{words} ({})", place.users.join(", "));
        }
        div()
            .id(("fault-place", at))
            .data()
            .text_color(ink(p.soft))
            .child(text(words))
    });
    let places: Vec<_> = places.collect();
    let more = group.count.saturating_sub(places.len());
    let title = format!("{} ({})", group.title.text(language), group.count);
    div()
        .id(("fault", place))
        .flex()
        .flex_col()
        .child(notice(group.level, title, cx))
        .child(
            div()
                .flex()
                .flex_col()
                .pl(u(28.0))
                .child(div().prose().child(text(group.repair.text(language).to_owned())))
                .child(div().h(u(4.0)))
                .children(places)
                .when(more > 0, |this| {
                    this.child(faint(trn(cx, "count.more", more), cx))
                }),
        )
}

impl Addons {
    /// Deletes the versions which aren't used, after a question: they don't come back.
    fn drop_old(&mut self, addon: &AddonView, cx: &mut Context<Self>) {
        let words = (
            trf(cx, "addons.drop_old.title", &[("name", &addon.name)]),
            tr(cx, "addons.drop_old.body"),
            tr(cx, "addons.drop_old"),
        );
        let (this, id) = (cx.entity().downgrade(), addon.id.clone());
        self.desk.update(cx, |desk, cx| {
            let deed = move |_: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
                let id = id.clone();
                let _gone = this.update(cx, |this, cx| {
                    // an installation can't be undone any more when the version before it is gone
                    this.forget_installed(&id);
                    this.send(Request::DropOldAddon { id }, false, cx);
                });
            };
            desk.question(words, true, deed, cx);
        });
    }
}

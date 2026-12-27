// SPDX-License-Identifier: MPL-2.0
//! An archive on its way into the game: what is in it, what it would do, and the question about its scripts. Nothing is written before
//! the player says so, and all words of its author are shown as plain text.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, SharedString, Stateful, Window, div};
use rsz_launcher_core::addons::{PlanView, RelationKind, ScriptView};
use rsz_launcher_core::text::Level;

use crate::desk::{Dialog, Progress};
use crate::format;
use crate::logic::addons::order::name_of;
use crate::logic::addons::{Step, file_name, relation};
use crate::screens::addon_side::{page_button, said};
use crate::screens::addons::Addons;
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::{select, switch};
use crate::ui::input::field;
use crate::ui::letters::Letters as _;
use crate::ui::page::{row, work};
use crate::ui::states::{bar, notice, notices};
use crate::ui::{Kind, any, button, faint, heading, main_button, ring, room, scroll, silent, text, wrap};

/// So many names of vehicles, sceneries or files are shown.
const NAMES: usize = 12;
/// So many scripts are listed.
const SCRIPTS: usize = 200;
/// The height of the bar with the answer.
const FOOT: f32 = 76.0;
/// With so much room the scripts and the hidden files stand beside what the add-on is.
const TWO: f32 = 1040.0;

impl Addons {
    /// The archive which is worked on, in the place of the page.
    pub(super) fn plan(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let archive = SharedString::from(file_name(&self.flow.archive.path));
        match self.flow.step.clone() {
            Step::Idle => div(),
            Step::Looking(progress) => {
                let words = trf(cx, "plan.looking", &[("archive", &archive)]);
                let foot = self.working(words, progress.as_ref(), cx);
                self.paged(tr(cx, "nav.addons"), div(), foot, window, cx)
            }
            Step::Installing(plan, progress) => {
                let words = trf(cx, "plan.installing", &[("name", &plan.name)]);
                let content = self.asking(&plan, false, window, cx);
                let foot = self.working(words, progress.as_ref(), cx);
                self.paged(plan.name.clone().into(), content, foot, window, cx)
            }
            Step::Failed(message) => {
                let words = message.text(look(cx).language).to_owned();
                let on = if self.flow.waiting.is_empty() {
                    "plan.close"
                } else {
                    "plan.on"
                };
                let content = notice(Level::Fault, words, cx).max_w(u(620.0));
                let on = button("next", Kind::Plain, None, tr(cx, on), cx)
                    .on_click(cx.listener(|addons, _, _, cx| addons.go_on(cx)));
                self.paged(archive, content, self.foot(None, cx).child(on), window, cx)
            }
            Step::Choosing(plan) => {
                let content = self.choosing(&plan, cx);
                let leave = self.leave(cx);
                self.paged(archive, content, self.foot(None, cx).child(leave), window, cx)
            }
            Step::Asking(plan) => {
                let content = self.asking(&plan, true, window, cx);
                let words = if plan.asks_for_scripts && !self.flow.scripts {
                    tr(cx, "plan.install.without")
                } else if plan.relation == RelationKind::Update {
                    tr(cx, "plan.install.update")
                } else {
                    tr(cx, "plan.install")
                };
                let install = main_button("install", words, plan.installable, window, cx)
                    .on_click(cx.listener(|addons, _, _, cx| addons.install(cx)));
                let leave = self.leave(cx);
                let foot = self.foot(Some(archive), cx).child(leave).child(install);
                self.paged(plan.name.clone().into(), content, foot, window, cx)
            }
        }
    }

    /// The page of an archive: its title, what is to be read, and the answer at the foot.
    fn paged(
        &self,
        title: SharedString,
        content: Div,
        foot: Div,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        // the title is one line, however long a name an author gives
        let fits = ((room(window, cx) - 240.0) / 17.0).max(12.0) as usize;
        let title = shortened(&title, fits);
        let after = self.flow.waiting.len();
        let after = (after > 0).then(|| any(faint(trn(cx, "plan.after", after), cx).flex_none()));
        let content = content.pl(u(12.0)).pb(u(40.0));
        let content = div()
            .flex()
            .flex_col()
            .size_full()
            .child(div().flex().flex_1().min_h_0().pl(u(23.0)).child(scroll(
                "plan",
                &self.plan_scroll,
                content,
            )))
            .child(foot);
        work(title, after, content)
    }

    /// The bar at the foot, with the name of the archive at its left.
    fn foot(&self, archive: Option<SharedString>, cx: &Context<Self>) -> Div {
        let p = palette(cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(u(FOOT))
            .pl(u(40.0))
            .pr(u(16.0))
            .gap(u(8.0))
            .bg(ink(p.raised))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .note()
                    .text_color(ink(p.soft))
                    .truncate()
                    .children(archive.map(text)),
            )
    }

    fn leave(&self, cx: &mut Context<Self>) -> gpui_kit::base::Button {
        button("leave", Kind::Quiet, None, tr(cx, "plan.leave"), cx)
            .on_click(cx.listener(|addons, _, _, cx| addons.go_on(cx)))
    }

    /// How far it is, where the answer was given.
    fn working(&self, words: SharedString, progress: Option<&Progress>, cx: &mut Context<Self>) -> Div {
        let stop = button("stop", Kind::Plain, None, tr(cx, "stop"), cx)
            .disabled(self.is_stopping())
            .on_click(cx.listener(|addons, _, _, cx| addons.stop(cx)));
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(u(FOOT))
            .pl(u(40.0))
            .pr(u(16.0))
            .gap(u(24.0))
            .bg(ink(palette(cx).raised))
            .child(div().flex_1().min_w_0().child(bar(words, progress, cx)))
            .child(stop)
    }

    /// The archive holds several add-ons.
    fn choosing(&self, plan: &PlanView, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let roots = plan.roots.iter().enumerate().map(|(place, root)| {
            let of = root.clone();
            let name: SharedString = if root.is_empty() {
                tr(cx, "plan.root")
            } else {
                root.clone().into()
            };
            gpui_kit::base::Button::new(("root", place))
                .accessibility_label(name.clone())
                .w_full()
                .justify_start()
                .h(u(36.0))
                .px(u(12.0))
                .rounded(u(6.0))
                .control()
                .cursor_pointer()
                .hover(move |style| style.bg(ink(p.hover)))
                .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
                .on_click(cx.listener(move |addons, _, _, cx| {
                    let archive = addons.flow.choose(&of);
                    addons.inspect(archive, cx);
                }))
                .child(div().min_w_0().truncate().child(silent(name)))
        });
        let roots: Vec<_> = roots.collect();
        div()
            .flex()
            .flex_col()
            .max_w(u(620.0))
            .child(div().lead().child(text(tr(cx, "plan.several"))))
            .child(
                div()
                    .prose()
                    .text_color(ink(p.soft))
                    .child(text(tr(cx, "plan.several.about"))),
            )
            // the names stand under the words above them
            .child(div().pt(u(12.0)).ml(u(-12.0)).children(roots))
    }

    /// What the add-on is and does. While it goes in, nothing of it can be changed.
    fn asking(&mut self, plan: &PlanView, open: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let known = |text: &str| {
            if text.is_empty() {
                "?".to_owned()
            } else {
                text.to_owned()
            }
        };
        let installed = plan.installed.clone().unwrap_or_default();
        let numbers = [
            ("version", &*known(&plan.version)),
            ("installed", &*known(&installed)),
        ]
        .map(|(name, value)| (name, value.to_owned()));
        let numbers = numbers.each_ref().map(|(name, value)| (*name, value.as_str()));
        let what = trf(cx, relation(plan.relation), &numbers);
        let description = plan.description.trim();
        // what the author didn't say comes first when nothing goes on without it
        let place = (open && (!plan.installable || self.flow.archive.place.is_some()))
            .then(|| self.placing(window, cx));
        let of = if open { self.renewing(plan, cx) } else { None };
        let left = div()
            .flex()
            .flex_col()
            .gap(u(20.0))
            .child(div().lead().child(text(what)))
            .children(notices("plan-notices", &plan.notices, cx))
            .when(plan.more_notices > 0, |this| {
                this.child(faint(trn(cx, "count.more", plan.more_notices), cx).pl(u(28.0)))
            })
            .children(place)
            .when(!description.is_empty(), |this| {
                this.child(div().prose().child(text(description.to_owned())))
            })
            .child(self.brings(plan, cx))
            .child(wrap(8.0).children(self.readme(plan, cx)).children(page_button(
                "plan-page",
                &plan.homepage,
                cx,
            )))
            .children(of);
        let (scripts, conflicts) = (self.scripts(plan, open, cx), self.conflicts(plan, cx));
        if scripts.is_none() && conflicts.is_none() {
            return left.max_w(u(760.0));
        }
        let right = div()
            .flex()
            .flex_col()
            .gap(u(28.0))
            .children(scripts)
            .children(conflicts);
        if room(window, cx) < TWO {
            // the question about the scripts isn't to be missed below everything else
            return div()
                .flex()
                .flex_col()
                .gap(u(28.0))
                .max_w(u(760.0))
                .child(left)
                .child(right);
        }
        div()
            .flex()
            .items_start()
            .gap(u(56.0))
            .pr(u(24.0))
            .child(left.flex_1().min_w_0().max_w(u(680.0)))
            .child(right.flex_1().min_w_0().max_w(u(620.0)))
    }

    /// What is in it, a line for each.
    fn brings(&self, plan: &PlanView, cx: &Context<Self>) -> Div {
        let language = look(cx).language;
        let kinds: Vec<_> = plan
            .kinds
            .iter()
            .map(|kind| kind.text(language).to_owned())
            .collect();
        let size = format!(
            "{}, {}",
            format::size(plan.size, language),
            trn(cx, "addons.files", plan.files)
        );
        let names = |names: &[String]| {
            let mut shown = names.iter().take(NAMES).cloned().collect::<Vec<_>>().join(", ");
            if names.len() > NAMES {
                shown = format!("{shown}, {}", trn(cx, "count.more", names.len() - NAMES));
            }
            shown
        };
        div()
            .flex()
            .flex_col()
            .children(said(tr(cx, "addons.kinds"), kinds.join(", "), cx))
            .children(said(tr(cx, "plan.sceneries"), names(&plan.sceneries), cx))
            .children(said(tr(cx, "plan.vehicles"), names(&plan.vehicles), cx))
            .children(said(tr(cx, "addons.version"), plan.version.clone(), cx))
            .children(said(tr(cx, "addons.size"), size, cx))
            .children(said(tr(cx, "addons.authors"), plan.authors.join(", "), cx))
            .children(said(tr(cx, "addons.licence"), plan.licence.clone(), cx))
    }

    fn readme(&self, plan: &PlanView, cx: &mut Context<Self>) -> Option<gpui_kit::base::Button> {
        let words = plan.readme.clone()?;
        let title = tr(cx, "plan.readme");
        Some(
            button("readme", Kind::Plain, None, title.clone(), cx)
                .on_click(cx.listener(move |addons, _, _, cx| addons.read(title.clone(), words.clone(), cx))),
        )
    }

    fn read(&self, title: SharedString, words: String, cx: &mut Context<Self>) {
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

    /// What the archive didn't say and the player can: what it is a new version of.
    fn renewing(&self, plan: &PlanView, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let others = self.view.ready().map(|view| view.addons.clone())?;
        if others.is_empty() || (plan.relation != RelationKind::New && self.flow.archive.id.is_none()) {
            return None;
        }
        let this = cx.entity();
        let mut options = vec![(None, tr(cx, "plan.of_none"))];
        options.extend(
            others
                .into_iter()
                .map(|addon| (Some(addon.id), addon.name.into())),
        );
        let of = select(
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
        );
        Some(row(
            "plan-renews",
            tr(cx, "plan.of"),
            None,
            div().w(u(240.0)).child(of),
            cx,
        ))
    }

    /// What the archive didn't say and the player can: where in the game it belongs.
    fn placing(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let look_again = button("look-again", Kind::Plain, None, tr(cx, "plan.look_again"), cx).on_click(
            cx.listener(|addons, _, _, cx| {
                let typed = addons.place.read(cx).value().trim().to_owned();
                let archive = addons.flow.again(|archive| {
                    archive.place = (!typed.is_empty()).then_some(typed);
                });
                addons.inspect(archive, cx);
            }),
        );
        div()
            .flex()
            .flex_col()
            .gap(u(8.0))
            .child(div().control().child(text(tr(cx, "plan.place"))))
            .child(
                div()
                    .flex()
                    .gap(u(8.0))
                    .child(div().flex_1().min_w_0().max_w(u(320.0)).child(field(
                        "place",
                        None,
                        &self.place,
                        window,
                        cx,
                    )))
                    .child(look_again),
            )
            .child(faint(tr(cx, "plan.place.about"), cx))
    }

    /// The scripts: a program somebody else wrote is only put in when the player has said so.
    fn scripts(&self, plan: &PlanView, open: bool, cx: &mut Context<Self>) -> Option<Div> {
        if plan.scripts.is_empty() {
            return None;
        }
        let this = cx.entity();
        let rows = plan.scripts.iter().take(SCRIPTS).enumerate();
        let rows: Vec<_> = rows
            .map(|(place, script)| self.script(place, script, cx))
            .collect();
        let more = plan.scripts.len().saturating_sub(SCRIPTS);
        let word = if plan.asks_for_scripts {
            notice(Level::Warning, tr(cx, "scripts.warning"), cx)
        } else {
            div().prose().child(text(tr(cx, "scripts.known")))
        };
        let wanted = plan.asks_for_scripts.then(|| {
            let change = move |on, _: &mut Window, cx: &mut gpui_kit::App| {
                this.update(cx, |addons, cx| {
                    addons.flow.scripts = on;
                    cx.notify();
                });
            };
            let words = tr(cx, "scripts.install");
            switch("with-scripts", words, self.flow.scripts, change, cx).disabled(!open)
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(u(8.0))
                .child(heading(tr(cx, "scripts.title")))
                .child(word)
                .child(div().flex().flex_col().children(rows))
                .when(more > 0, |this| {
                    this.child(faint(trn(cx, "count.more", more), cx))
                })
                .children(wanted),
        )
    }

    fn script(&self, place: usize, script: &ScriptView, cx: &mut Context<Self>) -> Stateful<Div> {
        let size = format::size(script.size, look(cx).language);
        let mut about = format!("{} · {size}", script.language);
        if script.in_game {
            about = format!("{about} · {}", tr(cx, "scripts.in_game"));
        }
        let (path, words) = (script.path.clone(), script.text.clone());
        let read: AnyElement = match words {
            Some(words) => any(button(
                ("read-script", place),
                Kind::Plain,
                None,
                tr(cx, "scripts.read"),
                cx,
            )
            .on_click(
                cx.listener(move |addons, _, _, cx| addons.read(path.clone().into(), words.clone(), cx)),
            )),
            None => any(div()),
        };
        div()
            .id(("script", place))
            .flex()
            .items_center()
            .gap(u(16.0))
            .min_h(u(52.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().data().child(text(script.path.clone())))
                    .child(faint(about, cx)),
            )
            .child(read)
    }

    /// The files which are there already and would be hidden.
    fn conflicts(&self, plan: &PlanView, cx: &mut Context<Self>) -> Option<Div> {
        if plan.conflict_count == 0 {
            return None;
        }
        let p = palette(cx);
        let addons = self.view.ready().map_or(&[][..], |view| &view.addons);
        let hiding = plan.conflicts.iter();
        let hiding = hiding.filter(|conflict| !conflict.merged && !conflict.same_size);
        let rows = hiding.take(NAMES).enumerate().map(|(place, conflict)| {
            let whose: SharedString = match &conflict.addon {
                Some(id) => name_of(addons, id).to_owned().into(),
                None => tr(cx, "plan.of_game"),
            };
            div()
                .id(("conflict", place))
                .flex()
                .gap(u(16.0))
                .py(u(2.0))
                .child(div().flex_1().min_w_0().data().child(text(conflict.path.clone())))
                .child(
                    div()
                        .flex_none()
                        .max_w(u(180.0))
                        .truncate()
                        .note()
                        .text_color(ink(p.soft))
                        .child(text(whose)),
                )
        });
        let rows: Vec<_> = rows.collect();
        let more = plan.conflict_count.saturating_sub(rows.len());
        Some(
            div()
                .flex()
                .flex_col()
                .child(heading(trn(cx, "plan.conflicts", plan.conflict_count)))
                .child(faint(tr(cx, "plan.conflicts.about"), cx).pb(u(8.0)))
                .children(rows)
                .when(more > 0, |this| {
                    this.child(faint(trn(cx, "count.more", more), cx).pt(u(4.0)))
                }),
        )
    }
}

/// The beginning of a name which is longer than there is room for.
fn shortened(name: &str, fits: usize) -> SharedString {
    if name.chars().count() <= fits {
        return name.to_owned().into();
    }
    let begins: String = name.chars().take(fits.saturating_sub(1)).collect();
    format!("{}…", begins.trim_end()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_name_is_cut_between_letters() {
        assert_eq!(shortened("Zimowy szlak", 12), "Zimowy szlak");
        assert_eq!(shortened("Żółta źrebica", 6), "Żółta…");
        assert_eq!(shortened("Żółta źrebica", 8), "Żółta ź…");
    }
}

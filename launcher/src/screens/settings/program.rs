// SPDX-License-Identifier: MPL-2.0
//! RuSzyna as a program of this computer: installing, updating from GitHub or from a file, going back and removing.

use std::path::PathBuf;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, PathPromptOptions, SharedString, div};
use rsz_launcher_core::launcher::{Request, Response};
use rsz_launcher_core::program::{ProgramState, ProgramView, UpdateRelation, UpdateView};
use rsz_launcher_core::text::Level;
use rsz_launcher_core::updates::UpdateWay;

use super::SettingsScreen;
use crate::answer;
use crate::ask::{ask, job};
use crate::desk::Progress;
use crate::format;
use crate::load::Load;
use crate::text::{tr, trf};
use crate::theme::{look, u};
use crate::ui::choice::switch;
use crate::ui::page::row;
use crate::ui::states::{bar, notice, notices};
use crate::ui::{Kind, any, button, wrap};
use crate::updates::{Updates, Work};

/// What the settings know of the program.
pub struct OwnProgram {
    view: Load<Box<ProgramView>>,
    /// An installation or an update is going on.
    working: Option<Option<Progress>>,
    /// The player wants a shortcut on the desktop.
    desktop: bool,
}

impl Default for OwnProgram {
    fn default() -> Self {
        Self {
            view: Load::Waiting,
            working: None,
            desktop: true,
        }
    }
}

impl SettingsScreen {
    /// Asks how the program is here.
    pub(super) fn ask_program(&mut self, cx: &mut Context<Self>) {
        ask(
            &self.desk.read(cx).backend(),
            Request::Program {},
            cx,
            |settings, result, cx| {
                settings.program.view = answer!(result, Response::Program(view) => view).into();
                cx.notify();
            },
        );
    }

    /// Does what takes a while, and offers to go on in the program which is there after it.
    fn change_program(&mut self, request: Request, done: &'static str, cx: &mut Context<Self>) {
        if self.program.working.is_some() {
            return;
        }
        self.program.working = Some(None);
        cx.notify();
        job(
            &self.desk.read(cx).backend(),
            request,
            cx,
            |settings, event, cx| {
                if let Some(working) = &mut settings.program.working {
                    *working = Progress::of(&event);
                }
                cx.notify();
            },
            move |settings, result, cx| {
                settings.program.working = None;
                match answer!(result, Response::Program(view) => view) {
                    Ok(view) => settings.offer_restart(&view, done, cx),
                    Err(message) => settings
                        .desk
                        .update(cx, |desk, cx| desk.tell_failure(&message, cx)),
                }
                settings.ask_program(cx);
                cx.notify();
            },
        );
    }

    fn offer_restart(&self, view: &ProgramView, done: &'static str, cx: &mut Context<Self>) {
        let folder = view.folder.display().to_string();
        let words = (
            trf(cx, done, &[("version", &view.version)]),
            trf(cx, "program.restart.body", &[("folder", &folder)]),
            tr(cx, "program.restart"),
        );
        let (of, folder) = (self.desk.clone(), view.folder.clone());
        self.desk.update(cx, |desk, cx| {
            let deed = move |_: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
                of.update(cx, |desk, cx| {
                    let options = desk.updates.options.clone();
                    desk.open_launcher(&folder, &options, cx);
                });
            };
            desk.question(words, false, deed, cx);
        });
    }

    /// Lets the player point at a package, and tells what it is before anything is changed.
    fn choose_update(&mut self, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr(cx, "program.update")),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = asked.await else {
                return;
            };
            if let Some(path) = paths.into_iter().next() {
                let _gone = this.update(cx, |settings, cx| settings.look_at_update(path, cx));
            }
        })
        .detach();
    }

    fn look_at_update(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let request = Request::InspectUpdate { path: path.clone() };
        ask(
            &self.desk.read(cx).backend(),
            request,
            cx,
            move |settings, result, cx| match answer!(result, Response::Update(update) => update) {
                Ok(update) => settings.ask_for_update(path, &update, cx),
                Err(message) => settings
                    .desk
                    .update(cx, |desk, cx| desk.tell_failure(&message, cx)),
            },
        );
    }

    fn ask_for_update(&mut self, path: PathBuf, update: &UpdateView, cx: &mut Context<Self>) {
        let question = match update.relation {
            UpdateRelation::Newer => "program.update.newer",
            UpdateRelation::Same => "program.update.same",
            UpdateRelation::Older => "program.update.older",
        };
        let size = format::size(update.bytes, look(cx).language);
        let commit: String = update.commit.chars().take(12).collect();
        let words = (
            trf(cx, question, &[("version", &update.version)]),
            trf(cx, "program.update.body", &[("size", &size), ("commit", &commit)]),
            tr(cx, "program.update.yes"),
        );
        let grave = update.relation == UpdateRelation::Older;
        let this = cx.entity().downgrade();
        self.desk.update(cx, |desk, cx| {
            let deed = move |_: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
                let request = Request::UpdateProgram { path: path.clone() };
                let _gone = this.update(cx, |settings, cx| {
                    settings.change_program(request, "program.updated", cx);
                });
            };
            desk.question(words, grave, deed, cx);
        });
    }

    /// Asks whether the program is to go; with the files of the player or without them.
    pub fn ask_removal(&mut self, player_files: bool, cx: &mut Context<Self>) {
        let (question, body) = if player_files {
            ("program.remove.all", "program.remove.all.body")
        } else {
            ("program.remove.only", "program.remove.only.body")
        };
        let words = (tr(cx, question), tr(cx, body), tr(cx, "program.remove.yes"));
        let this = cx.entity().downgrade();
        self.desk.update(cx, |desk, cx| {
            let deed = move |_: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
                let _gone = this.update(cx, |settings, cx| settings.remove_program(player_files, cx));
            };
            desk.question(words, true, deed, cx);
        });
    }

    fn remove_program(&mut self, player_files: bool, cx: &mut Context<Self>) {
        let request = Request::RemoveProgram { player_files };
        self.program.working = Some(None);
        cx.notify();
        ask(
            &self.desk.read(cx).backend(),
            request,
            cx,
            |settings, result, cx| {
                settings.program.working = None;
                let language = look(cx).language;
                match answer!(result, Response::Removed(message) => message) {
                    Ok(message) => {
                        let words = (
                            tr(cx, "program.gone"),
                            message.text(language).to_owned().into(),
                            tr(cx, "program.close"),
                        );
                        settings
                            .desk
                            .update(cx, |desk, cx| desk.question(words, false, |_, cx| cx.quit(), cx));
                    }
                    Err(message) => settings
                        .desk
                        .update(cx, |desk, cx| desk.tell_failure(&message, cx)),
                }
                cx.notify();
            },
        );
    }

    /// The version of the program and how it is here. An unpacked one can be installed right there, and what takes a while is told there.
    pub(super) fn version_row(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(progress) = &self.program.working {
            return any(div()
                .py(u(12.0))
                .child(bar(tr(cx, "program.working"), progress.as_ref(), cx)));
        }
        let view = match &self.program.view {
            Load::Waiting => return any(div().h(u(52.0))),
            Load::Failed(message) => {
                let words = message.text(look(cx).language).to_owned();
                return any(div().py(u(12.0)).child(notice(Level::Warning, words, cx)));
            }
            Load::Ready(view) => view.clone(),
        };
        let about = match view.state {
            ProgramState::Installed => "program.installed",
            ProgramState::Portable => "program.portable",
            ProgramState::Loose => "program.loose",
        };
        let name = trf(cx, about, &[("version", &view.version)]);
        let folder = view.folder.display().to_string().into();
        let no_link = view.state == ProgramState::Installed && !view.link;
        any(div()
            .flex()
            .flex_col()
            .child(row("row-version", name, Some(folder), div(), cx))
            .children(notices("program-notices", &view.notices, cx).map(|notices| notices.pb(u(12.0))))
            .when(no_link, |this| {
                this.child(notice(Level::Note, tr(cx, "program.no_link"), cx).pb(u(12.0)))
            })
            .when(view.state == ProgramState::Portable, |this| {
                this.child(self.install_row(&view, cx))
            }))
    }

    /// An unpacked program can be installed.
    fn install_row(&self, view: &ProgramView, cx: &mut Context<Self>) -> Div {
        let target = view.target.as_ref().map(|target| target.display().to_string());
        let about = trf(
            cx,
            "program.install.about",
            &[("folder", &target.unwrap_or_default())],
        );
        let of_desktop = cx.entity();
        let desktop = switch(
            "desktop-shortcut",
            "".into(),
            self.program.desktop,
            move |on, _, cx| {
                of_desktop.update(cx, |settings, cx| {
                    settings.program.desktop = on;
                    cx.notify();
                });
            },
            cx,
        )
        .accessibility_label(tr(cx, "program.desktop"));
        let deed = button("install", Kind::Plain, None, tr(cx, "program.install"), cx).on_click(cx.listener(
            |settings, _, _, cx| {
                let request = Request::InstallProgram {
                    from: None,
                    to: None,
                    desktop: settings.program.desktop,
                };
                settings.change_program(request, "program.install.done", cx);
            },
        ));
        div()
            .flex()
            .flex_col()
            .child(row(
                "row-install",
                tr(cx, "program.install.name"),
                Some(about),
                deed,
                cx,
            ))
            .child(row("row-desktop", tr(cx, "program.desktop"), None, desktop, cx))
    }

    /// What is there of the program, when it is installed and nothing is being done with it.
    fn installed(&self) -> Option<&ProgramView> {
        let view = self.program.view.ready()?;
        (self.program.working.is_none() && view.state == ProgramState::Installed).then_some(&**view)
    }

    /// What is known of newer versions, and what can be done: looking for one, putting it in, taking one from a file, and going back to the
    /// version from before.
    pub(super) fn update_row(&self, name: SharedString, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.program.view.ready()?;
        let updates = self.desk.read(cx).updates.clone();
        let here = view.state != ProgramState::Loose;
        if self.program.working.is_some() || (!here && updates.way() != UpdateWay::Page) {
            return None;
        }
        let about = known(&updates, cx);
        if let Work::Fetching(progress) = &updates.work {
            let bar = bar(tr(cx, "updates.on_its_way"), progress.as_ref(), cx);
            return Some(any(div().id("row-update").py(u(12.0)).child(bar)));
        }
        let back = view.previous.clone().filter(|_| here).map(|previous| {
            let words = trf(cx, "program.roll_back", &[("version", &previous)]);
            button("roll-back", Kind::Quiet, None, words, cx).on_click(cx.listener(|settings, _, _, cx| {
                settings.change_program(Request::RollBackProgram {}, "program.rolled_back", cx);
            }))
        });
        let from_file = here.then(|| {
            button("update", Kind::Quiet, None, tr(cx, "program.update"), cx)
                .on_click(cx.listener(|settings, _, _, cx| settings.choose_update(cx)))
        });
        let desk = self.desk.clone();
        let news = updates.offer().map(|offer| {
            let (page, desk) = (offer.page.clone(), self.desk.clone());
            button("news", Kind::Quiet, None, tr(cx, "updates.news"), cx)
                .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.open_page(&page, cx)))
        });
        let deed = match updates.offer() {
            Some(_) => button("take-newer", Kind::Go, None, tr(cx, "updates.take"), cx)
                .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.ask_for_update(cx))),
            None => button("look-for-newer", Kind::Plain, None, tr(cx, "updates.look"), cx)
                .disabled(updates.work == Work::Looking)
                .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.look_for_update(true, cx))),
        };
        let deeds = wrap(8.0)
            .children(back)
            .children(from_file)
            .children(news)
            .child(deed);
        Some(any(row("row-update", name, Some(about), deeds, cx)))
    }

    /// Removing the program, with the files of the player or without them.
    pub(super) fn removal_row(&self, name: SharedString, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.installed()?;
        let deeds = wrap(8.0)
            .child(
                button(
                    "remove-all",
                    Kind::Grave,
                    None,
                    tr(cx, "program.remove.files"),
                    cx,
                )
                .on_click(cx.listener(|settings, _, _, cx| settings.ask_removal(true, cx))),
            )
            .child(
                button("remove-program", Kind::Grave, None, tr(cx, "program.remove"), cx)
                    .on_click(cx.listener(|settings, _, _, cx| settings.ask_removal(false, cx))),
            );
        Some(any(row("row-remove", name, None, deeds, cx)))
    }
}

/// What is known of newer versions, in a sentence.
fn known(updates: &Updates, cx: &App) -> SharedString {
    let language = look(cx).language;
    if updates.work == Work::Looking {
        return tr(cx, "updates.looking");
    }
    if let Some(offer) = updates.offer() {
        let size = format::size(offer.bytes, language);
        let values = [("version", offer.version.as_str()), ("size", size.as_str())];
        let key = match (offer.ready, offer.declined) {
            (_, true) => "updates.known.declined",
            (true, _) => "updates.known.ready",
            (false, _) => "updates.known.offer",
        };
        return trf(cx, key, &values);
    }
    match updates.known.as_ref().and_then(|known| known.checked) {
        Some(at) => {
            let (today, yesterday) = (tr(cx, "today"), tr(cx, "yesterday"));
            let day = format::day(at, format::now(), language, &today, &yesterday);
            trf(cx, "updates.known.newest", &[("day", &day)])
        }
        None => tr(cx, "updates.known.nothing"),
    }
}

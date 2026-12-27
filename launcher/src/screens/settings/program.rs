// SPDX-License-Identifier: MPL-2.0
//! RuSzyna as a program of this computer: installing, updating from a file, going back and removing.

use std::path::PathBuf;

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, PathPromptOptions, div};
use rsz_launcher_core::launcher::{Request, Response};
use rsz_launcher_core::program::{ProgramState, ProgramView, UpdateRelation, UpdateView};
use rsz_launcher_core::text::Level;

use super::SettingsScreen;
use crate::answer;
use crate::ask::{ask, job};
use crate::assets::Icon;
use crate::desk::Progress;
use crate::format;
use crate::load::Load;
use crate::text::{tr, trf};
use crate::theme::{look, u};
use crate::ui::choice::switch;
use crate::ui::old::title;
use crate::ui::states::{bar, notice, notices};
use crate::ui::{Kind, button, faint, text, wrap};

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
        let program = view
            .folder
            .join(format!("ruszyna-launcher{}", std::env::consts::EXE_SUFFIX));
        let folder = view.folder.display().to_string();
        let words = (
            trf(cx, done, &[("version", &view.version)]),
            trf(cx, "program.restart.body", &[("folder", &folder)]),
            tr(cx, "program.restart"),
        );
        let of = self.desk.clone();
        self.desk.update(cx, |desk, cx| {
            let deed =
                move |_: &mut gpui_kit::Window, cx: &mut gpui_kit::App| match std::process::Command::new(
                    &program,
                )
                .spawn()
                {
                    Ok(_) => cx.quit(),
                    Err(error) => {
                        of.update(cx, |desk, cx| desk.tell(Level::Fault, error.to_string(), cx));
                    }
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

    /// The part of the page about the program.
    pub(super) fn program_part(&mut self, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let frame = div()
            .flex()
            .flex_col()
            .gap(u(8.0))
            .child(title(tr(cx, "program.title"), cx));
        if let Some(progress) = &self.program.working {
            return frame.child(bar(tr(cx, "program.working"), progress.as_ref(), cx));
        }
        let view = match &self.program.view {
            Load::Waiting => return frame,
            Load::Failed(message) => {
                return frame.child(notice(Level::Warning, message.text(language).to_owned(), cx));
            }
            Load::Ready(view) => view.clone(),
        };
        let about = match view.state {
            ProgramState::Installed => "program.installed",
            ProgramState::Portable => "program.portable",
            ProgramState::Loose => "program.loose",
        };
        let folder = view.folder.display().to_string();
        let frame = frame
            .child(div().text_size(u(15.5)).line_height(u(21.0)).child(text(trf(
                cx,
                about,
                &[("version", &view.version)],
            ))))
            .child(faint(folder, cx))
            .children(notices("program-notices", &view.notices, cx));
        match view.state {
            ProgramState::Loose => frame,
            ProgramState::Portable => {
                let target = view
                    .target
                    .map(|target| target.display().to_string())
                    .unwrap_or_default();
                let of_desktop = cx.entity();
                frame
                    .child(faint(
                        trf(cx, "program.install.about", &[("folder", &target)]),
                        cx,
                    ))
                    .child(switch(
                        "desktop-shortcut",
                        tr(cx, "program.desktop"),
                        self.program.desktop,
                        move |on, _, cx| {
                            of_desktop.update(cx, |settings, cx| {
                                settings.program.desktop = on;
                                cx.notify();
                            });
                        },
                        cx,
                    ))
                    .child(
                        div().flex().child(
                            button(
                                "install",
                                Kind::Plain,
                                Some(Icon::Down),
                                tr(cx, "program.install"),
                                cx,
                            )
                            .on_click(cx.listener(|settings, _, _, cx| {
                                let request = Request::InstallProgram {
                                    from: None,
                                    to: None,
                                    desktop: settings.program.desktop,
                                };
                                settings.change_program(request, "program.install.done", cx);
                            })),
                        ),
                    )
            }
            ProgramState::Installed => frame
                .when(!view.link, |this| {
                    this.child(notice(Level::Note, tr(cx, "program.no_link"), cx))
                })
                .child(
                    wrap(8.0)
                        .child(
                            button(
                                "update",
                                Kind::Plain,
                                Some(Icon::Reload),
                                tr(cx, "program.update"),
                                cx,
                            )
                            .on_click(cx.listener(|settings, _, _, cx| settings.choose_update(cx))),
                        )
                        .children(view.previous.as_ref().map(|previous| {
                            let words = trf(cx, "program.roll_back", &[("version", previous)]);
                            button("roll-back", Kind::Plain, Some(Icon::Undo), words, cx).on_click(
                                cx.listener(|settings, _, _, cx| {
                                    settings.change_program(
                                        Request::RollBackProgram {},
                                        "program.rolled_back",
                                        cx,
                                    );
                                }),
                            )
                        }))
                        .child(
                            button(
                                "remove-program",
                                Kind::Grave,
                                Some(Icon::Bin),
                                tr(cx, "program.remove"),
                                cx,
                            )
                            .on_click(cx.listener(|settings, _, _, cx| settings.ask_removal(false, cx))),
                        )
                        .child(
                            button(
                                "remove-all",
                                Kind::Grave,
                                Some(Icon::Bin),
                                tr(cx, "program.remove.files"),
                                cx,
                            )
                            .on_click(cx.listener(|settings, _, _, cx| settings.ask_removal(true, cx))),
                        ),
                )
                .child(faint(tr(cx, "program.update.about"), cx)),
        }
    }
}

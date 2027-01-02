// SPDX-License-Identifier: MPL-2.0
//! Newer versions of RuSzyna, as the window goes about them: by itself when it is opened and every few hours, as far as the player lets it,
//! and when the player asks. One which was fetched is put in when the launcher is opened the next time, or at once after a yes.

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use gpui_kit::{App, Context, Entity};
use rsz_launcher_core::launcher::{Request, Response};
use rsz_launcher_core::settings::UpdateChoice;
use rsz_launcher_core::text::Level;
use rsz_launcher_core::updates::{UpdateOffer, UpdateWay, UpdatesView};

use crate::answer;
use crate::ask::{ask, job};
use crate::desk::{Desk, Progress};
use crate::format;
use crate::text::{tr, trf};
use crate::theme::look;

/// So often is looked whether the settings are known, before anything is done by itself.
const MOMENT: Duration = Duration::from_millis(50);
/// A launcher which stays open looks again after so long.
const AGAIN: Duration = Duration::from_secs(6 * 3600);

/// What is being done about a newer version.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Work {
    /// Nothing.
    #[default]
    None,
    /// GitHub is being asked.
    Looking,
    /// Its package is on its way.
    Fetching(Option<Progress>),
    /// It is being put in. The window shows nothing else meanwhile.
    Installing(Option<Progress>),
}

/// What the window knows of newer versions.
#[derive(Clone, Debug, Default)]
pub struct Updates {
    /// What was heard last.
    pub known: Option<UpdatesView>,
    /// What is being done.
    pub work: Work,
    /// The options this launcher was opened with, for the one which is opened in its place.
    pub options: Vec<OsString>,
}

impl Updates {
    /// The newer version there is.
    pub fn offer(&self) -> Option<&UpdateOffer> {
        self.known.as_ref()?.offer.as_ref()
    }

    /// How a newer version gets here.
    pub fn way(&self) -> UpdateWay {
        self.known.as_ref().map(|known| known.way).unwrap_or_default()
    }

    /// Whether the files of the program are being changed.
    pub fn is_installing(&self) -> bool {
        matches!(self.work, Work::Installing(_))
    }
}

impl Desk {
    /// What the player wants to happen by itself. Nothing as long as it isn't known.
    fn update_choice(&self) -> UpdateChoice {
        let value = self.setting("general.updates").cloned();
        value
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or(UpdateChoice::Off)
    }

    /// The newer version the bar tells of: not one the player went back from, and none for whoever wants to hear of none.
    pub fn told_update(&self) -> Option<&UpdateOffer> {
        let offer = self.updates.offer().filter(|offer| !offer.declined)?;
        (self.update_choice() != UpdateChoice::Off && self.updates.way() != UpdateWay::None).then_some(offer)
    }

    /// Asks what is known, without asking anybody outside.
    pub fn know_updates(&mut self, cx: &mut Context<Self>) {
        let request = Request::Updates {};
        ask(&self.backend(), request, cx, |desk, result, cx| {
            // that it isn't known is worth no word
            if let Ok(view) = answer!(result, Response::Updates(view) => *view) {
                desk.take_updates(view, cx);
            }
        });
    }

    fn take_updates(&mut self, view: UpdatesView, cx: &mut Context<Self>) {
        if let Some(version) = &view.installed {
            self.tell(
                Level::Note,
                trf(cx, "updates.installed", &[("version", version)]),
                cx,
            );
        }
        self.updates.known = Some(view);
        cx.notify();
    }

    /// What is done by itself when the launcher is opened: a version which waits is put in, and `words` are those the new launcher is opened
    /// with. Else a newer one is looked for.
    pub fn begin_updates(&mut self, words: Option<Vec<OsString>>, cx: &mut Context<Self>) {
        let request = Request::Updates {};
        ask(&self.backend(), request, cx, move |desk, result, cx| {
            let Ok(view) = answer!(result, Response::Updates(view) => *view) else {
                return;
            };
            desk.take_updates(view, cx);
            let waits = desk
                .updates
                .offer()
                .is_some_and(|offer| offer.ready && !offer.declined);
            match words {
                Some(words)
                    if waits && desk.update_choice() == UpdateChoice::Automatic && !desk.is_playing() =>
                {
                    desk.install_update(words, false, cx);
                }
                _ => desk.look_by_itself(cx),
            }
        });
    }

    /// Looks for a newer version if the player lets the launcher do so, and fetches it if they want that as well. Nobody is disturbed when
    /// it fails: it is tried again.
    pub fn look_by_itself(&mut self, cx: &mut Context<Self>) {
        let wanted = self.update_choice() != UpdateChoice::Off && self.updates.way() != UpdateWay::None;
        // the questions of the first start come first
        if wanted && !self.is_first_start() {
            self.look_for_update(false, cx);
        }
    }

    /// Asks GitHub for a newer version; `by_hand` when the player pressed for it, who then hears in any case what came of it.
    pub fn look_for_update(&mut self, by_hand: bool, cx: &mut Context<Self>) {
        if self.updates.work != Work::None {
            return;
        }
        self.updates.work = Work::Looking;
        cx.notify();
        let request = Request::LookForUpdate { again: by_hand };
        ask(&self.backend(), request, cx, move |desk, result, cx| {
            desk.updates.work = Work::None;
            cx.notify();
            match answer!(result, Response::Updates(view) => *view) {
                Ok(view) => desk.take_updates(view, cx),
                Err(message) if by_hand => return desk.tell_failure(&message, cx),
                Err(_) => return,
            }
            let automatic = desk.update_choice() == UpdateChoice::Automatic;
            let here = desk.updates.way() == UpdateWay::Here;
            match desk.updates.offer() {
                None if by_hand => desk.tell(Level::Note, tr(cx, "updates.newest"), cx),
                Some(offer) if automatic && here && !offer.ready && !offer.declined => {
                    desk.fetch_update(false, cx);
                }
                _ => {}
            }
        });
    }

    /// Fetches the newer version. After a yes of the player it is put in right after it.
    fn fetch_update(&mut self, then_install: bool, cx: &mut Context<Self>) {
        if self.updates.work != Work::None {
            return;
        }
        self.updates.work = Work::Fetching(None);
        cx.notify();
        job(
            &self.backend(),
            Request::FetchUpdate {},
            cx,
            |desk, event, cx| {
                if let Work::Fetching(progress) = &mut desk.updates.work {
                    *progress = Progress::of(&event);
                }
                cx.notify();
            },
            move |desk, result, cx| {
                desk.updates.work = Work::None;
                cx.notify();
                match answer!(result, Response::Updates(view) => *view) {
                    Ok(view) => desk.take_updates(view, cx),
                    Err(message) if then_install => return desk.tell_failure(&message, cx),
                    Err(_) => return,
                }
                // who began a drive meanwhile isn't thrown out of it
                if then_install && !desk.is_playing() {
                    desk.install_update(desk.updates.options.clone(), true, cx);
                } else if let Some(offer) = desk.updates.offer() {
                    let words = trf(cx, "updates.waits", &[("version", &offer.version)]);
                    desk.tell(Level::Note, words, cx);
                }
            },
        );
    }

    /// Asks the player whether the newer version is to be put in now, or shows the page it is taken from.
    pub fn ask_for_update(&mut self, cx: &mut Context<Self>) {
        let Some(offer) = self.updates.offer().cloned() else {
            return;
        };
        if self.updates.way() != UpdateWay::Here {
            self.open_page(&offer.page, cx);
            return;
        }
        if self.is_playing() {
            self.tell(Level::Warning, tr(cx, "updates.playing"), cx);
            return;
        }
        let size = format::size(offer.bytes, look(cx).language);
        let body = if offer.ready {
            tr(cx, "updates.body.ready")
        } else {
            trf(cx, "updates.body", &[("size", &size)])
        };
        let words = (
            trf(cx, "program.update.newer", &[("version", &offer.version)]),
            body,
            tr(cx, "updates.yes"),
        );
        let this = cx.entity().downgrade();
        let deed = move |_: &mut gpui_kit::Window, cx: &mut App| {
            let ready = offer.ready;
            let _gone = this.update(cx, |desk, cx| {
                if ready {
                    desk.install_update(desk.updates.options.clone(), true, cx);
                } else {
                    desk.fetch_update(true, cx);
                }
            });
        };
        self.question(words, false, deed, cx);
    }

    /// Puts the fetched version in and opens it with `words`.
    fn install_update(&mut self, words: Vec<OsString>, by_hand: bool, cx: &mut Context<Self>) {
        if self.updates.work != Work::None {
            return;
        }
        self.updates.work = Work::Installing(None);
        cx.notify();
        job(
            &self.backend(),
            Request::InstallUpdate {},
            cx,
            |desk, event, cx| {
                if let Work::Installing(progress) = &mut desk.updates.work {
                    *progress = Progress::of(&event);
                }
                cx.notify();
            },
            move |desk, result, cx| {
                desk.updates.work = Work::None;
                match answer!(result, Response::Program(view) => view.folder) {
                    Ok(folder) => desk.open_launcher(&folder, &words, cx),
                    Err(message) => {
                        // a game or another window which is open is no fault: the next start tries again
                        let waits = ["program.playing", "program.busy"].contains(&message.key.as_str());
                        if by_hand || !waits {
                            desk.tell_failure(&message, cx);
                        }
                        desk.know_updates(cx);
                    }
                }
                cx.notify();
            },
        );
    }

    /// Opens the launcher of a folder in the place of this one.
    pub fn open_launcher(&mut self, folder: &Path, words: &[OsString], cx: &mut Context<Self>) {
        let program = folder.join(format!("ruszyna-launcher{}", std::env::consts::EXE_SUFFIX));
        match std::process::Command::new(&program).args(words).spawn() {
            Ok(_) => cx.quit(),
            Err(error) => {
                let (path, reason) = (program.display().to_string(), error.to_string());
                let words = trf(cx, "updates.not_opened", &[("path", &path), ("reason", &reason)]);
                self.tell(Level::Fault, words, cx);
            }
        }
    }
}

/// Looks after newer versions as long as the window is there. `words` are those a new launcher is opened with in the place of this one right
/// at the start; without them nothing is put in then.
pub fn follow(desk: &Entity<Desk>, words: Option<Vec<OsString>>, cx: &App) {
    let desk = desk.downgrade();
    cx.spawn(async move |cx| {
        loop {
            let waits = desk.read_with(cx, |desk, _| {
                desk.settings.is_waiting() || desk.state.is_waiting()
            });
            match waits {
                Ok(true) => cx.background_executor().timer(MOMENT).await,
                Ok(false) => break,
                Err(_) => return,
            }
        }
        if desk.update(cx, |desk, cx| desk.begin_updates(words, cx)).is_err() {
            return;
        }
        loop {
            cx.background_executor().timer(AGAIN).await;
            if desk.update(cx, |desk, cx| desk.look_by_itself(cx)).is_err() {
                return;
            }
        }
    })
    .detach();
}

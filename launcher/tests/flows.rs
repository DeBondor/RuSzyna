// SPDX-License-Identifier: MPL-2.0
//! The main ways through the window, gone with keys and the pointer in windows nobody sees, on an invented game.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::base::Root;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{AnyWindowHandle, App, ElementId, Entity, Role, TestAppContext, Window, px, size};
use rsz_launcher::app::content;
use rsz_launcher::assets::add_fonts;
use rsz_launcher::backend::Backend;
use rsz_launcher::desk::{Desk, Dialog, Forced, Game, News, Screen};
use rsz_launcher::invented::{Invented, Invention, Size, Stand, archives};
use rsz_launcher::load::Load;
use rsz_launcher_core::launcher::{Cancel, Event, RecordRequest, RecordResponse, Request, Response};
use rsz_launcher_core::play::{Start, Weather};
use rsz_launcher_core::program::ProgramState;
use rsz_launcher_core::settings::keys::Place;
use rsz_launcher_core::text::{Language, Result};

#[path = "flows/updates.rs"]
mod updates;

/// The launcher in a window of a test.
struct Look<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    desk: Entity<Desk>,
    backend: Arc<Invented>,
}

fn open(stand: Stand, cx: &mut TestAppContext) -> Look<'_> {
    let world = Invented::open(Invention {
        home: PathBuf::new(),
        stand,
        size: Size::SMALL,
        language: Language::English,
        drive: Duration::ZERO,
    });
    let backend = Arc::new(world.unwrap());
    // the launcher works on threads of its own here and there, as when it reads the game
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        add_fonts(cx).unwrap();
    });
    let mut made = None;
    let window = cx.open_window(size(px(1280.0), px(720.0)), |window, cx| {
        let (desk, shell) = content(backend.clone(), Forced::default(), window, cx);
        made = Some(desk);
        Root::new(shell, window, cx)
    });
    let mut look = Look {
        cx,
        window: window.into(),
        desk: made.unwrap(),
        backend,
    };
    look.rest();
    look
}

impl Look<'_> {
    fn window<R>(&mut self, does: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let done = self
            .cx
            .update_window(self.window, |_, window, cx| does(window, cx))
            .unwrap();
        self.rest();
        done
    }

    /// Lets everything finish which was begun.
    fn rest(&mut self) {
        for _ in 0..3 {
            self.cx.run_until_parked();
            self.cx
                .update_window(self.window, |_, window, cx| window.render_frame(cx))
                .unwrap();
        }
    }

    #[track_caller]
    fn click(&mut self, id: impl Into<ElementId>) {
        self.window(|window, cx| window.click(id, cx));
    }

    #[track_caller]
    fn within(&mut self, scope: &'static str, id: &'static str) {
        self.window(|window, cx| window.within(scope).click(id, cx));
    }

    fn press(&mut self, keys: &str) {
        for key in keys.split_whitespace() {
            self.window(|window, cx| window.press(key, cx));
        }
    }

    /// Goes to a control with the keyboard, and sees to it that it can be seen then.
    #[track_caller]
    fn tab_to(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        for _ in 0..100 {
            self.press("tab");
            let found = self.window(|window, _| {
                let found = window.try_find(id.clone())?;
                (found.focused() == Some(true)).then(|| found.visible())
            });
            if let Some(visible) = found {
                assert!(visible, "{id} has the keyboard and can't be seen");
                return;
            }
        }
        panic!("{id} isn't reached");
    }

    fn sees(&mut self, id: impl Into<ElementId>) -> bool {
        self.window(|window, _| window.try_find(id).is_some())
    }

    /// The names of all buttons in sight.
    fn buttons(&mut self) -> Vec<String> {
        self.window(|window, _| {
            let all = window.find_all_by_role(Role::Button);
            all.iter()
                .map(|button| button.label().unwrap_or_default().to_string())
                .collect()
        })
    }

    fn go(&mut self, screen: Screen) {
        self.desk.clone().update(self.cx, |desk, cx| desk.go(screen, cx));
        self.rest();
    }

    fn desk<R>(&mut self, read: impl FnOnce(&Desk) -> R) -> R {
        self.desk.read_with(self.cx, |desk, _| read(desk))
    }

    #[track_caller]
    fn ask(&self, request: Request) -> Response {
        let answer: Result<Response> = self.backend.handle(request, &Cancel::default(), &|_: Event| ());
        answer.unwrap_or_else(|failure| panic!("{failure}"))
    }

    /// How many drives are in the log.
    fn drives(&self) -> usize {
        match self.ask(Request::Profile {}) {
            Response::Profile(profile) => profile.drives.len(),
            other => panic!("{other:?}"),
        }
    }
}

#[gpui_kit::test]
fn every_place_can_be_gone_to_and_names_its_buttons(cx: &mut TestAppContext) {
    let mut look = open(Stand::Ready, cx);
    for (number, screen) in Screen::ALL.into_iter().enumerate() {
        look.press(&format!("ctrl-{}", number + 1));
        assert_eq!(look.desk(|desk| desk.screen), screen);
        let names = look.buttons();
        assert!(names.len() > 9, "{screen:?}: {names:?}");
        assert!(
            names.iter().all(|name| !name.trim().is_empty()),
            "{screen:?}: {names:?}"
        );
    }
    look.press("f1");
    assert_eq!(look.desk(|desk| desk.screen), Screen::Help);
    for (place, screen) in Screen::ALL.into_iter().enumerate() {
        look.click(("place", place));
        assert_eq!(look.desk(|desk| desk.screen), screen);
    }
    assert!(look.desk(|desk| desk.toasts.is_empty()), "nothing went wrong");
}

#[gpui_kit::test]
fn tab_reaches_every_button(cx: &mut TestAppContext) {
    let mut look = open(Stand::Ready, cx);
    for screen in Screen::ALL {
        look.go(screen);
        let (mut reached, mut first) = (BTreeSet::new(), None);
        for _ in 0..200 {
            look.press("tab");
            let (id, names) = look.window(|window, cx| {
                let all = window.find_all_by_role(Role::Button);
                let names: Vec<_> = all
                    .iter()
                    .filter(|button| button.focused() == Some(true))
                    .map(|button| {
                        let name = button.label().unwrap_or_default().to_owned();
                        assert!(
                            button.visible(),
                            "{screen:?}: {name} has the keyboard, out of sight"
                        );
                        name
                    })
                    .collect();
                (window.focused(cx), names)
            });
            if first.is_some() && first == id {
                break;
            }
            first = first.or(id);
            reached.extend(names);
        }
        let missing: Vec<_> = look.window(|window, _| {
            let all = window.find_all_by_role(Role::Button);
            all.iter()
                .filter(|button| button.disabled() != Some(true))
                .map(|button| button.label().unwrap_or_default().to_owned())
                .filter(|name| !reached.contains(name))
                .collect()
        });
        assert!(missing.is_empty(), "{screen:?}: {missing:?} of {reached:?}");
    }
}

#[gpui_kit::test]
fn every_place_stands_all_that_can_happen(cx: &mut TestAppContext) {
    for stand in [Stand::New, Stand::NoGame, Stand::Error, Stand::Crash] {
        let mut look = open(stand, cx);
        for screen in Screen::ALL {
            look.go(screen);
            assert_eq!(look.desk(|desk| desk.screen), screen, "{stand:?}");
        }
    }
    let mut look = open(Stand::Broken, cx);
    assert!(look.desk(|desk| matches!(desk.state, Load::Failed(_))));
    look.click("again");
}

#[gpui_kit::test]
fn the_first_start_ends_in_the_first_drive(cx: &mut TestAppContext) {
    let mut look = open(Stand::First, cx);
    assert!(look.desk(Desk::is_first_start));
    // a file dropped now and a shortcut to another place don't get in the way
    look.press("ctrl-3");
    assert_eq!(look.desk(|desk| desk.screen), Screen::Home);
    // it is asked only when the system speaks neither of the two
    if look.sees(("language", 0_usize)) {
        look.click(("language", 0_usize));
    }
    look.click("go-on");
    assert!(!look.sees("go-on"), "the experience has to be told");
    // an answer goes on by itself
    look.click(("experience", 0_usize));
    look.click("go-on");
    look.click("set-off");
    assert!(!look.desk(Desk::is_first_start));
    assert_eq!(
        look.desk(|desk| desk.game.clone()),
        Game::None,
        "the invented drive is over at once"
    );
    assert_eq!(look.drives(), 1);
}

#[gpui_kit::test]
fn the_last_drive_is_continued_with_one_click(cx: &mut TestAppContext) {
    let mut look = open(Stand::Ready, cx);
    let before = look.drives();
    look.click("go");
    assert_eq!(look.drives(), before + 1);
    assert!(look.desk(|desk| desk.memory.last.is_some()));
}

#[gpui_kit::test]
fn the_last_drive_is_continued_with_two_keys(cx: &mut TestAppContext) {
    let mut look = open(Stand::Ready, cx);
    let before = look.drives();
    look.press("tab enter");
    assert_eq!(look.drives(), before + 1);
}

#[gpui_kit::test]
fn a_drive_is_chosen_with_the_keyboard(cx: &mut TestAppContext) {
    let mut look = open(Stand::Ready, cx);
    let before = look.drives();
    look.press("ctrl-2");
    // from the top of the window to the list
    for _ in 0..60 {
        if look.window(|window, _| {
            window
                .try_find("sceneries")
                .is_some_and(|list| list.focused() == Some(true))
        }) {
            break;
        }
        look.press("tab");
    }
    look.press("down down");
    let chosen = look
        .desk(|desk| desk.choice.scenery.clone())
        .expect("a scenery is chosen");
    assert!(chosen.0.ends_with(".scn"));
    assert!(
        look.desk(|desk| desk.choice.has_train_place()),
        "its first train is taken"
    );
    look.click("go");
    assert_eq!(look.drives(), before + 1);
}

#[gpui_kit::test]
fn a_crash_is_told_and_offers_the_safe_mode(cx: &mut TestAppContext) {
    let mut look = open(Stand::Crash, cx);
    look.click("go");
    assert!(look.desk(|desk| matches!(desk.dialog, Some(Dialog::Ended(_)))));
    look.within("dialog-0", "to-help");
    assert!(look.desk(|desk| desk.dialog.is_none() && desk.screen == Screen::Help));
    look.go(Screen::Home);
    look.click("go");
    look.press("escape");
    assert!(
        look.desk(|desk| desk.dialog.is_none()),
        "Escape closes what lies over the window"
    );
}

#[gpui_kit::test]
fn a_dropped_archive_is_shown_first_and_can_be_undone(cx: &mut TestAppContext) {
    let mut look = open(Stand::New, cx);
    let place = tempfile::tempdir().unwrap();
    let files = archives(place.path()).unwrap();
    let addons = |look: &Look| match look.ask(Request::Addons {}) {
        Response::Addons(view) => view
            .addons
            .iter()
            .map(|addon| addon.name.clone())
            .collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    look.desk
        .clone()
        .update(look.cx, |_, cx| cx.emit(News::Dropped(vec![files[0].clone()])));
    look.rest();
    assert_eq!(look.desk(|desk| desk.screen), Screen::Addons);
    assert!(
        addons(&look).is_empty(),
        "nothing is installed before the player says so"
    );
    look.click("install");
    assert_eq!(addons(&look), ["Zimowy szlak"]);
    look.click("undo-install");
    assert!(addons(&look).is_empty());
}

#[gpui_kit::test]
fn an_undone_update_brings_the_version_before_back(cx: &mut TestAppContext) {
    let mut look = open(Stand::New, cx);
    let place = tempfile::tempdir().unwrap();
    let files = archives(place.path()).unwrap();
    let version = |look: &Look| match look.ask(Request::Addons {}) {
        Response::Addons(view) => view.addons[0].version.clone(),
        other => panic!("{other:?}"),
    };
    let named = |version: &str| {
        let ends = format!("{version}.zip");
        files
            .iter()
            .find(|file| file.to_string_lossy().ends_with(&ends))
            .unwrap()
            .clone()
    };
    for number in ["1.2", "1.3"] {
        let file = named(number);
        look.desk
            .clone()
            .update(look.cx, |_, cx| cx.emit(News::Dropped(vec![file])));
        look.rest();
        look.click("install");
        assert!(version(&look).starts_with(number));
    }
    look.click("undo-install");
    assert!(version(&look).starts_with("1.2"));
}

#[gpui_kit::test]
fn scripts_come_in_only_when_the_player_wants_them(cx: &mut TestAppContext) {
    let mut look = open(Stand::New, cx);
    let place = tempfile::tempdir().unwrap();
    let files = archives(place.path()).unwrap();
    let scripts = |look: &Look| match look.ask(Request::Addons {}) {
        Response::Addons(view) => view.addons[0].scripts,
        other => panic!("{other:?}"),
    };
    for (wanted, expected) in [(false, 0), (true, 1)] {
        look.desk
            .clone()
            .update(look.cx, |_, cx| cx.emit(News::Dropped(vec![files[4].clone()])));
        look.rest();
        if wanted {
            look.click("with-scripts");
        }
        look.click("install");
        assert_eq!(scripts(&look), expected);
        look.click("undo-install");
    }
}

#[gpui_kit::test]
fn a_link_asks_before_anything_happens(cx: &mut TestAppContext) {
    let mut look = open(Stand::New, cx);
    let link = format!("ruszyna://join/{}?at=192.0.2.1:7000", "05".repeat(32));
    look.desk
        .clone()
        .update(look.cx, |desk, cx| desk.opened(&link, cx));
    look.rest();
    assert_eq!(look.desk(|desk| desk.screen), Screen::Together);
    assert_eq!(look.desk(|desk| desk.game.clone()), Game::None);
    assert_eq!(look.drives(), 0);
    look.desk
        .clone()
        .update(look.cx, |desk, cx| desk.opened("ruszyna://run?program=x", cx));
    look.rest();
    assert_eq!(look.desk(|desk| desk.toasts.len()), 1, "a broken one is told");
}

#[gpui_kit::test]
fn a_page_opens_only_after_a_yes(cx: &mut TestAppContext) {
    let mut look = open(Stand::New, cx);
    let desk = look.desk.clone();
    desk.update(look.cx, |desk, cx| desk.open_page("https://example.org/a", cx));
    look.rest();
    assert_eq!(look.cx.opened_url(), None);
    look.click("no");
    assert_eq!(look.cx.opened_url(), None);
    for refused in [
        "http://example.org",
        "file:///c:/windows",
        "https://example.org@evil.example",
    ] {
        desk.update(look.cx, |desk, cx| desk.open_page(refused, cx));
        look.rest();
        assert!(look.desk(|desk| desk.dialog.is_none()), "{refused}");
    }
    desk.update(look.cx, |desk, cx| desk.open_page("https://example.org/a", cx));
    look.rest();
    look.click("yes");
    assert_eq!(look.cx.opened_url().as_deref(), Some("https://example.org/a"));
}

/// Somebody else wrote the scenery and the address in it, so it isn't gone to at once.
#[gpui_kit::test]
fn a_page_among_the_papers_of_a_scenery_asks_first(cx: &mut TestAppContext) {
    let mut look = open(Stand::Ready, cx);
    let desk = look.desk.clone();
    let chosen = ("szkolenie_pierwsza_jazda.scn".to_owned(), Default::default());
    desk.update(look.cx, |desk, cx| {
        desk.choice.scenery = Some(chosen);
        desk.choice.train = None;
        cx.notify();
    });
    look.go(Screen::Drive);
    let paper = (0..4).find(|place| {
        let id = ("document", *place as usize);
        look.sees(id)
            && look.window(|window, _| {
                let label = window.find(id).label().unwrap_or_default().to_string();
                label.contains("on the net")
            })
    });
    let paper = paper.expect("the first scenery has a page") as usize;
    look.click(("document", paper));
    assert_eq!(look.cx.opened_url(), None);
    look.click("yes");
    assert_eq!(look.cx.opened_url().as_deref(), Some("https://example.org/line"));
}

#[gpui_kit::test]
fn a_train_is_built_weighed_and_kept(cx: &mut TestAppContext) {
    let mut look = open(Stand::New, cx);
    look.go(Screen::Train);
    look.click("vehicle-search");
    look.window(|window, cx| window.input("LE12", cx));
    look.click(("stand", 0_usize));
    look.click(("stand", 1_usize));
    assert!(look.sees(("car", 0_usize)) && look.sees(("car", 1_usize)) && !look.sees(("car", 2_usize)));
    look.click(("car", 0_usize));
    look.press("alt-right");
    look.press("delete");
    assert!(!look.sees(("car", 1_usize)));
    look.press("ctrl-z");
    assert!(look.sees(("car", 1_usize)));
    look.click("name");
    look.window(|window, cx| window.input("Two of them", cx));
    look.click("save");
    match look.ask(Request::SavedTrains {}) {
        Response::SavedTrains(trains) => {
            assert_eq!(
                (trains[0].name.as_str(), trains[0].cars.len()),
                ("Two of them", 2)
            );
        }
        other => panic!("{other:?}"),
    }
}

#[gpui_kit::test]
fn a_setting_is_changed_and_found(cx: &mut TestAppContext) {
    let mut look = open(Stand::New, cx);
    look.go(Screen::Settings);
    look.click("search-settings");
    look.window(|window, cx| window.input("no such thing at all", cx));
    assert!(!look.sees("suggest"), "only what was found is shown");
    look.press("escape");
    // the look of the window is among the interface
    look.click(("part", 3_usize));
    look.window(|window, cx| window.within("theme").click(("option", 2_usize), cx));
    assert_eq!(
        look.desk(|desk| desk.memory.theme),
        rsz_launcher::theme::ThemeChoice::Light
    );
}

#[gpui_kit::test]
fn a_drive_is_looked_at_and_a_recording_removed(cx: &mut TestAppContext) {
    let mut look = open(Stand::Ready, cx);
    let recordings = |look: &Look| {
        let request = RecordRequest::Recordings {};
        match look.backend.records(request, &Cancel::default(), &|_: Event| ()) {
            Ok(RecordResponse::Recordings(view)) => view.recordings.len(),
            other => panic!("{other:?}"),
        }
    };
    look.go(Screen::Log);
    // the newest drive is told of at once
    assert!(look.sees("speed-picture") && look.sees("drive-report") && look.sees("rules"));
    look.tab_to("rules");
    look.press("enter");
    assert!(look.desk(|desk| matches!(desk.dialog, Some(Dialog::Read { .. }))));
    look.press("escape");
    assert!(look.desk(|desk| desk.dialog.is_none()));

    look.click("driver");
    assert!(
        !look.sees("speed-picture"),
        "the driver has taken the place of the drive"
    );
    let before = recordings(&look);
    look.tab_to("drives");
    look.press("down enter");
    assert!(look.sees("speed-picture") && look.sees("remove-recording"));
    look.tab_to("remove-recording");
    look.press("enter");
    assert_eq!(recordings(&look), before, "nothing without an answer");
    look.within("dialog-0", "yes");
    assert_eq!(recordings(&look), before - 1);
    assert!(!look.sees("remove-recording"));
}

#[gpui_kit::test]
fn reports_of_crashes_are_read_and_deleted(cx: &mut TestAppContext) {
    let mut look = open(Stand::Ready, cx);
    look.go(Screen::Help);
    look.click(("crash-read", 0_usize));
    let read = look.desk(|desk| match &desk.dialog {
        Some(Dialog::Read { text, .. }) => text.contains("0.1.0"),
        _ => false,
    });
    assert!(read);
    look.press("escape");
    // it is below what fits, and comes into sight with the keyboard
    look.tab_to("crashes-remove");
    look.press("enter");
    look.within("dialog-0", "yes");
    assert!(!look.sees(("crash-read", 0_usize)));
}

#[gpui_kit::test]
fn a_saved_drive_is_named_gone_on_with_and_deleted(cx: &mut TestAppContext) {
    let mut look = open(Stand::Ready, cx);
    let ids = |look: &mut Look<'_>| {
        look.desk(|desk| desk.saves.iter().map(|save| save.id.clone()).collect::<Vec<_>>())
    };
    let before = ids(&mut look);
    assert_eq!(before.len(), 4);
    look.click(("rename", 0_usize));
    look.press("n e u enter");
    let first = look.desk(|desk| desk.saves[0].clone());
    assert_eq!((&first.id, first.header.name.as_str()), (&before[0], "neu"));
    assert!(look.sees(("go-on", 3_usize)), "all of them are there");
    let drives = look.drives();
    look.click(("go-on", 1_usize));
    assert_eq!(
        (look.drives(), look.desk(|desk| desk.game.clone())),
        (drives + 1, Game::None)
    );
    // it says that something is lost, and does nothing without a yes
    look.click(("remove-save", 0_usize));
    assert_eq!(ids(&mut look), before);
    look.press("escape");
    assert_eq!(ids(&mut look), before);
    look.click(("remove-save", 0_usize));
    look.click("yes");
    assert_eq!(ids(&mut look), before[1..]);
}

#[gpui_kit::test]
fn the_weather_of_now_needs_a_yes_once(cx: &mut TestAppContext) {
    let mut look = open(Stand::Ready, cx);
    let Response::Sceneries(rows) = look.ask(Request::Sceneries {
        search: String::new(),
        drivable: true,
    }) else {
        panic!("another answer")
    };
    let start = Start {
        scenery: rows[0].file.clone(),
        weather: Some(Weather::Live),
        ..Start::default()
    };
    let agreed = |look: &mut Look<'_>| {
        look.desk(|desk| {
            desk.setting("general.live_weather")
                .and_then(|value| value.as_bool())
        })
    };
    let play = |look: &mut Look<'_>| {
        let start = start.clone();
        let desk = look.desk.clone();
        desk.update(look.cx, |desk, cx| {
            desk.play(start, String::new(), String::new(), cx)
        });
        look.rest();
    };
    let drives = look.drives();
    play(&mut look);
    look.press("escape");
    assert_eq!((look.drives(), agreed(&mut look)), (drives, Some(false)));
    play(&mut look);
    look.click("yes");
    assert_eq!((look.drives(), agreed(&mut look)), (drives + 1, Some(true)));
    play(&mut look);
    assert_eq!(look.drives(), drives + 2);
}

#[gpui_kit::test]
fn a_button_of_a_pad_gets_another_use(cx: &mut TestAppContext) {
    let mut look = open(Stand::Ready, cx);
    look.go(Screen::Settings);
    look.click(("part", 6_usize));
    assert!(look.sees(("does", 0_usize)));
    let west = |look: &Look<'_>| match look.ask(Request::Devices {
        place: Place::Driving,
    }) {
        Response::Devices(view) => {
            let row = view.pads[0]
                .buttons
                .iter()
                .find(|row| row.button == "west")
                .cloned();
            (row.unwrap().action.map(|action| action.action), view.pads[0].own)
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(west(&look), (Some("hornlowactivate".to_owned()), false));
    let place = match look.ask(Request::Devices {
        place: Place::Driving,
    }) {
        Response::Devices(view) => view.pads[0].buttons.iter().position(|row| row.button == "west"),
        other => panic!("{other:?}"),
    };
    look.click(("does", place.unwrap()));
    look.click("no-use");
    assert_eq!(west(&look), (None, true));
    look.click("reset-pad");
    assert_eq!(west(&look), (Some("hornlowactivate".to_owned()), false));
}

#[gpui_kit::test]
fn the_program_is_removed_only_after_a_yes(cx: &mut TestAppContext) {
    let mut look = open(Stand::Ready, cx);
    let state = |look: &Look<'_>| match look.ask(Request::Program {}) {
        Response::Program(view) => view.state,
        other => panic!("{other:?}"),
    };
    assert_eq!(state(&look), ProgramState::Installed);
    // as the system's list of programs asks for it
    let desk = look.desk.clone();
    desk.update(look.cx, |_, cx| cx.emit(News::Remove));
    look.rest();
    assert_eq!(look.desk(|desk| desk.screen), Screen::Settings);
    look.press("escape");
    assert_eq!(state(&look), ProgramState::Installed);
    desk.update(look.cx, |_, cx| cx.emit(News::Remove));
    look.rest();
    look.click("yes");
    assert_eq!(state(&look), ProgramState::Loose);
}

#[gpui_kit::test]
fn a_saved_drive_which_crashed_is_what_is_driven_again(cx: &mut TestAppContext) {
    let mut look = open(Stand::Crash, cx);
    look.click(("go-on", 1_usize));
    assert!(look.desk(|desk| matches!(desk.dialog, Some(Dialog::Ended(_)))));
    let begun = look.desk(|desk| desk.begun.clone()).unwrap().0;
    let id = look.desk(|desk| desk.saves[1].id.clone());
    assert_eq!(begun.saved.as_ref(), Some(&id));
    let drives = look.drives();
    look.click("drive-again");
    assert_eq!(look.drives(), drives + 1);
    // the same one, and not the last which was chosen from its beginning
    let again = look.desk(|desk| desk.begun.clone()).unwrap().0;
    assert_eq!((again.saved, again.scenery), (Some(id), String::new()));
}

#[gpui_kit::test]
fn a_list_is_chosen_from_with_the_arrows(cx: &mut TestAppContext) {
    let mut look = open(Stand::Ready, cx);
    look.go(Screen::Drive);
    let before = look.desk(|desk| desk.choice.weather);
    look.tab_to(("weather", 0_usize));
    // the keyboard stands at what holds already, so one step down is the next one
    look.press("enter");
    look.press("down enter");
    let after = look.desk(|desk| desk.choice.weather);
    assert_ne!(before, after);
    look.press("enter");
    look.press("up enter");
    assert_eq!(before, look.desk(|desk| desk.choice.weather));
}

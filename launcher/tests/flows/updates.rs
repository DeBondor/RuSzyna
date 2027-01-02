// SPDX-License-Identifier: MPL-2.0
//! Newer versions of RuSzyna, on an invented release: looked for by hand and by itself, fetched and put in.

use std::ffi::OsString;
use std::time::Duration;

use gpui_kit::TestAppContext;
use rsz_launcher::desk::Screen;
use rsz_launcher::invented::Stand;
use rsz_launcher::updates::follow;
use rsz_launcher_core::launcher::{Request, Response};
use rsz_launcher_core::updates::UpdatesView;

use super::{Look, open};

impl Look<'_> {
    /// The version of the program which is installed.
    fn version(&self) -> String {
        match self.ask(Request::Program {}) {
            Response::Program(view) => view.version,
            other => panic!("{other:?}"),
        }
    }

    /// What is known of newer versions, as another window would hear it.
    fn heard(&self) -> UpdatesView {
        match self.ask(Request::Updates {}) {
            Response::Updates(view) => *view,
            other => panic!("{other:?}"),
        }
    }

    fn choose_updates(&mut self, choice: &str) {
        self.ask(Request::ChangeSetting {
            id: "general.updates".to_owned(),
            value: choice.into(),
        });
        self.desk
            .clone()
            .update(self.cx, |desk, cx| desk.ask_settings(cx));
        self.rest();
    }

    /// What the window does by itself when it is opened.
    fn begins(&mut self, words: Option<Vec<OsString>>) {
        let desk = self.desk.clone();
        self.cx.update(|cx| follow(&desk, words, cx));
        self.rest();
    }

    fn told(&mut self) -> Vec<String> {
        self.desk(|desk| desk.toasts.iter().map(|toast| toast.text.to_string()).collect())
    }

    fn look_by_hand(&mut self) {
        self.go(Screen::Settings);
        self.click(("part", PROGRAM));
        self.click("look-for-newer");
    }
}

/// The place of the program among the parts of the settings.
const PROGRAM: usize = 7;

#[gpui_kit::test]
fn a_newer_version_is_looked_for_fetched_and_put_in(cx: &mut TestAppContext) {
    let mut look = open(Stand::Ready, cx);
    assert!(!look.sees("newer"));
    assert_eq!(look.heard().checked, None, "nobody is asked before it is wanted");
    look.look_by_hand();
    // it comes by itself, but changes nothing yet
    assert!(look.heard().offer.unwrap().ready);
    assert_eq!(look.version(), "0.1.0");
    assert!(
        look.told()[0].contains("0.2.0 is downloaded"),
        "{:?}",
        look.told()
    );
    look.click("newer");
    look.press("escape");
    assert_eq!(look.version(), "0.1.0", "nothing happens before a yes");
    look.click("take-newer");
    look.click("yes");
    assert_eq!(look.version(), "0.2.0");
    // the package of the invented world has no launcher which could be opened
    assert!(
        look.told().last().unwrap().contains("doesn't open"),
        "{:?}",
        look.told()
    );
}

#[gpui_kit::test]
fn what_waits_is_put_in_when_the_launcher_opens(cx: &mut TestAppContext) {
    let mut look = open(Stand::Ready, cx);
    look.begins(Some(Vec::new()));
    assert!(look.heard().offer.unwrap().ready, "it was looked for and fetched");
    assert_eq!(
        look.version(),
        "0.1.0",
        "but not put in under the hands of the player"
    );
    // whoever only wants it to be told isn't surprised by it, and neither is a launcher which may not go
    look.choose_updates("tell");
    look.begins(Some(Vec::new()));
    look.choose_updates("automatic");
    look.begins(None);
    assert_eq!(look.version(), "0.1.0");
    look.begins(Some(Vec::new()));
    assert_eq!(look.version(), "0.2.0");

    // the one from before comes back and stays, until there is a newer one still
    look.ask(Request::RollBackProgram {});
    look.begins(Some(Vec::new()));
    assert_eq!(look.version(), "0.1.0");
    assert!(!look.sees("newer"));
    look.backend.publish("0.3.0").unwrap();
    look.desk
        .clone()
        .update(look.cx, |desk, cx| desk.look_for_update(true, cx));
    look.rest();
    assert!(look.sees("newer"));
    look.begins(Some(Vec::new()));
    assert_eq!(look.version(), "0.3.0");
}

#[gpui_kit::test]
fn a_launcher_which_stays_open_looks_again(cx: &mut TestAppContext) {
    let mut look = open(Stand::Ready, cx);
    look.choose_updates("off");
    look.begins(Some(Vec::new()));
    look.cx.executor().advance_clock(Duration::from_secs(7 * 3600));
    look.rest();
    assert_eq!(look.heard().checked, None, "whoever wants none is left alone");
    look.choose_updates("tell");
    look.cx.executor().advance_clock(Duration::from_secs(6 * 3600));
    look.rest();
    assert!(look.sees("newer"));
    assert!(
        !look.heard().offer.unwrap().ready,
        "it is told of and not fetched"
    );
    look.click("newer");
    look.click("yes");
    assert_eq!(look.version(), "0.2.0");
}

#[gpui_kit::test]
fn the_questions_of_the_first_start_come_before_updates(cx: &mut TestAppContext) {
    let mut look = open(Stand::First, cx);
    look.begins(Some(Vec::new()));
    assert_eq!(look.heard().checked, None);
}

#[gpui_kit::test]
fn only_who_looks_by_hand_hears_that_there_is_no_answer(cx: &mut TestAppContext) {
    let mut look = open(Stand::New, cx);
    look.backend.publish("0.1.0").unwrap();
    look.look_by_hand();
    assert_eq!(look.told(), ["You have the newest version."]);
    look.backend.cut_off().unwrap();
    look.desk.clone().update(look.cx, |desk, _| desk.toasts.clear());
    look.begins(Some(Vec::new()));
    assert!(look.told().is_empty());
    look.click("look-for-newer");
    assert_eq!(look.told().len(), 1);
    assert!(!look.sees("newer"));
}

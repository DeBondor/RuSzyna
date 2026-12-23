// SPDX-License-Identifier: MPL-2.0
//! The window on the real game. It needs an installation, which is only read: what the launcher writes goes to a folder which
//! is gone afterwards.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use gpui_kit::base::Root;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Entity, TestAppContext, px, size};
use rsz_launcher::app::content;
use rsz_launcher::assets::add_fonts;
use rsz_launcher::backend::{Backend, Real};
use rsz_launcher::desk::{Desk, Forced, Screen};
use rsz_launcher::load::Load;
use rsz_launcher_core::launcher::{Cancel, Event, Options, Request, Response};

/// The folders beside the program and when they were changed the last time.
fn stand(game: &Path) -> Vec<(PathBuf, Option<SystemTime>)> {
    let folder = std::fs::read_dir(game).unwrap();
    let mut all: Vec<_> = folder
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.path(),
                entry.metadata().and_then(|about| about.modified()).ok(),
            )
        })
        .collect();
    all.sort();
    all
}

#[gpui_kit::test]
#[ignore = "needs a MaSzyna installation"]
fn the_window_shows_the_real_game(cx: &mut TestAppContext) {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let before = stand(&game);
    let home = tempfile::tempdir().unwrap();
    let backend = Arc::new(
        Real::open(Options {
            home: Some(home.path().to_owned()),
            game: Some(game.clone()),
            ..Options::default()
        })
        .unwrap(),
    );
    let ask = |request: Request| {
        let began = Instant::now();
        let answer = backend.handle(request, &Cancel::default(), &|_: Event| ());
        (answer.unwrap(), began.elapsed())
    };
    ask(Request::Begin {
        language: Default::default(),
        experience: Default::default(),
    });
    let (library, time) = ask(Request::Library { reload: false });
    let Response::Library(library) = library else {
        panic!("{library:?}")
    };
    println!(
        "library: {} sceneries, {} to drive, {} vehicles with {} skins in {time:?}",
        library.sceneries, library.drivable, library.vehicles, library.skins
    );
    assert!(library.sceneries > 0 && library.vehicles > 0);

    let (rows, time) = ask(Request::Sceneries {
        search: String::new(),
        drivable: false,
    });
    let Response::Sceneries(rows) = rows else {
        panic!("{rows:?}")
    };
    println!("list of {} sceneries in {time:?}", rows.len());
    let began = Instant::now();
    let (mut trains, mut slowest) = (0, Default::default());
    for row in &rows {
        let (view, time) = ask(Request::Scenery {
            file: row.file.clone(),
        });
        let Response::Scenery(view) = view else {
            panic!("{view:?}")
        };
        trains += view.trains.len();
        slowest = std::cmp::max(slowest, time);
    }
    println!(
        "{trains} trains of all sceneries in {:?}, the slowest scenery {slowest:?}",
        began.elapsed()
    );

    // the window itself
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        add_fonts(cx).unwrap();
    });
    let mut made: Option<Entity<Desk>> = None;
    let window = cx.open_window(size(px(1280.0), px(720.0)), |window, cx| {
        let (desk, shell) = content(backend.clone(), Forced::default(), window, cx);
        made = Some(desk);
        Root::new(shell, window, cx)
    });
    let desk = made.unwrap();
    let rest = |cx: &mut TestAppContext| {
        let began = Instant::now();
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update_window(window.into(), |_, window, cx| window.render_frame(cx))
                .unwrap();
        }
        began.elapsed()
    };
    rest(cx);
    assert!(desk.read_with(cx, |desk, _| matches!(desk.library, Load::Ready(_))));
    for screen in Screen::ALL {
        desk.update(cx, |desk, cx| desk.go(screen, cx));
        println!("{screen:?} in {:?}", rest(cx));
        let faults = desk.read_with(cx, |desk, _| desk.toasts.len());
        assert_eq!(faults, 0, "{screen:?}");
    }
    desk.update(cx, |desk, cx| desk.go(Screen::Home, cx));
    rest(cx);
    let board = cx
        .update_window(window.into(), |_, window, _| {
            (0..6)
                .filter(|place| window.try_find(("departure", *place as usize)).is_some())
                .count()
        })
        .unwrap();
    println!("{board} departures on the board");
    assert!(board > 0);
    assert_eq!(stand(&game), before, "nothing is written into the game");
}

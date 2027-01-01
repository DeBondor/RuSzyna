// SPDX-License-Identifier: MPL-2.0
//! Which windows there are to be, without a game.

use rsz_launcher_core::text::Language;

use super::*;
use crate::apart::monitors::tests::monitor;

const LEFT: &str = "A:-1920,0 0 0 1 -1.5 -0.3 -0.5 -0.5 -0.3 -0.6 -1.5 0.3 -0.5 0 0 0";

fn apart(change: impl FnOnce(&mut Settings)) -> Apart {
    let mut settings = Settings::default();
    change(&mut settings);
    let mut apart = Apart::new(None);
    apart.take(&settings);
    apart.main = Some(monitor("M", (0, 0)).area);
    apart.monitors = vec![
        monitor("A", (-1920, 0)),
        monitor("M", (0, 0)),
        monitor("C", (1920, 0)),
    ];
    apart
}

fn worlds(apart: &mut Apart) -> (Vec<Wanted>, Vec<Message>) {
    let mut told = Vec::new();
    apart.wanted.clear();
    apart.want_worlds(&mut told);
    (apart.wanted.clone(), told)
}

#[test]
fn as_the_game_comes_there_is_nothing() {
    let apart = apart(|_| {});
    assert!(!apart.is_on());
    assert!(apart.section().is_none());
    assert!(apart.of_main().is_none());
    assert_eq!(apart.menus().count(), 0);
}

#[test]
fn without_a_list_each_other_monitor_shows_what_is_beside_the_picture_of_the_game() {
    let mut apart = apart(|settings| {
        settings.graphics.extra_monitors = true;
        settings.graphics.monitor_angle = 45.0;
    });
    let (wanted, told) = worlds(&mut apart);
    assert!(told.is_empty());
    let places: Vec<_> = wanted.iter().map(|wanted| wanted.place).collect();
    let fills = |x| Place::Fills(monitor("", (x, 0)).area);
    assert_eq!(places, [fills(-1920), fills(1920)]);
    for wanted in &wanted {
        let What::World(number) = wanted.what else {
            panic!("{wanted:?}")
        };
        let Stands::Beside { angle, place, .. } = apart.views[&number].stands else {
            panic!("it has a place of its own")
        };
        assert!((angle.to_degrees() - 45.0).abs() < 1e-9);
        assert_eq!(Place::Fills(place), wanted.place);
    }
    // the window of the game went to the right one
    apart.main = Some(monitor("C", (1920, 0)).area);
    let places: Vec<_> = worlds(&mut apart).0.iter().map(|wanted| wanted.place).collect();
    assert_eq!(places, [fills(-1920), fills(0)]);
}

#[test]
fn a_monitor_which_is_pulled_out_is_told_once_and_again_when_it_was_there_meanwhile() {
    let mut apart = apart(|settings| {
        settings.graphics.extra_monitors = true;
        settings.graphics.extra_views = LEFT.into();
    });
    let (wanted, told) = worlds(&mut apart);
    assert!(wanted.len() == 1 && told.is_empty(), "{wanted:?}, {told:?}");
    let all = apart.monitors.clone();
    for _ in 0..2 {
        // one which has another name and another place is no stand-in for it
        apart.monitors = all[1..].to_vec();
        let (wanted, told) = worlds(&mut apart);
        assert!(wanted.is_empty());
        assert_eq!(told.len(), 1);
        for language in [Language::Polish, Language::English] {
            assert!(told[0].text(language).contains("A:-1920,0"), "{told:?}");
        }
        for _ in 0..3 {
            assert!(worlds(&mut apart).1.is_empty(), "it is told in every picture");
        }
        apart.monitors.clone_from(&all);
        let (wanted, told) = worlds(&mut apart);
        assert!(wanted.len() == 1 && told.is_empty());
    }
    // before the window said which monitors there are none is missing
    apart.monitors.clear();
    assert!(worlds(&mut apart).1.is_empty());
}

#[test]
fn a_view_is_as_fine_as_its_picture_was_to_be() {
    assert!((share((960, 540), (1920, 1080)) - 0.5).abs() < 1e-6);
    assert!((share((0, 0), (1920, 1080)) - 1.0).abs() < 1e-6);
    // finer than the monitor is for nobody
    assert!((share((7680, 4320), (1920, 1080)) - 1.0).abs() < 1e-6);
    assert!(share((1, 1), (1920, 1080)) >= 0.1);
}

#[test]
fn a_screen_is_called_as_in_the_original_or_by_its_script() {
    let is = |surface| is_called(surface, "dynamic/pkp/ep09_v1", "scripts/Pfd.py");
    for name in [
        "dynamic/pkp/ep09_v1/scripts/pfd",
        r"dynamic\pkp\ep09_v1\scripts\Pfd.py",
        "scripts/pfd.py",
        "pfd",
        "PFD.py",
    ] {
        assert!(is(name), "{name}");
    }
    for name in ["pfd2", "ep09_v1", "", "d.py", "dynamic/pkp/eu07/scripts/pfd"] {
        assert!(!is(name), "{name}");
    }
    assert_eq!(short(r"scripts\pfd.main.lua"), "pfd.main");
}

fn with_screens(apart: &mut Apart) {
    apart.screens = ["pfd", "radio"]
        .map(|name| CabScreen {
            name: name.into(),
            number: Some(0),
            view: None,
        })
        .into();
}

#[test]
fn screens_and_panels_are_opened_on_their_page_and_stay_as_they_were_left() {
    let mut apart = apart(|settings| {
        settings.graphics.screen_windows = true;
        settings.graphics.panel_windows = true;
    });
    with_screens(&mut apart);
    let screens = |apart: &mut Apart| {
        apart.wanted.clear();
        apart.want_screens(&mut Vec::new());
        apart.wanted.clone()
    };
    assert!(screens(&mut apart).is_empty());
    let page = apart.section().expect("a page");
    let ids: Vec<_> = page.settings.iter().map(|setting| &*setting.id).collect();
    for id in [
        "apart.on_top",
        "apart.screen.pfd",
        "apart.screen.radio",
        "apart.panel.map",
    ] {
        assert!(ids.contains(&id), "{id}: {ids:?}");
    }
    for setting in &page.settings {
        for text in [&setting.name, &setting.help] {
            let (polish, english) = (text.text(Language::Polish), text.text(Language::English));
            assert!(
                !polish.is_empty() && !english.is_empty() && !english.contains("apart."),
                "{english}"
            );
        }
    }
    assert!(apart.set("apart.screen.radio", &true.into()));
    assert!(apart.set("apart.on_top", &true.into()));
    assert!(!apart.set("graphics.quality", &true.into()));
    let wanted = screens(&mut apart);
    assert!(wanted.len() == 1 && wanted[0].what == What::Screen("radio".into()) && wanted[0].on_top);
    apart.kept.moved(&wanted[0].what, (100, 200));
    apart.kept.resized(&wanted[0].what, (300, 400));
    let place = Place::Free {
        position: Some((100, 200)),
        size: (300, 400),
    };
    assert_eq!(screens(&mut apart)[0].place, place);
    // without power the screen is black, and its window stays
    apart.screens[1].number = None;
    assert_eq!(screens(&mut apart).len(), 1);
    apart.reset();
    assert!(screens(&mut apart).is_empty());
    // one of them off: its entries go
    let mut settings = Settings::default();
    settings.graphics.screen_windows = true;
    apart.take(&settings);
    let page = apart.section().expect("a page");
    assert!(page.settings.iter().all(|setting| !setting.id.contains("panel")));
}

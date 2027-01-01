// SPDX-License-Identifier: MPL-2.0
//! The debug window in real games without a window of the system: of a player alone, and of a host and a guest over sockets of 127.0.0.1,
//! on a small made-up line. The guest may read and not change.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use clap::Parser;
use rsz_app::session::trial::Trial;
use rsz_app::shell::{args::Args, start};
use rsz_app::world::Act;
use rsz_app::world::running::facts::Wanted;
use rsz_app::world::running::panels::{PanelAct, PictureNow, Shown};
use rsz_core::VehicleId;
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::text::Language;
use rsz_panels::{Page, PageKind, PanelCommand};

const WAGON: &str = "\
Param. Category=train M=20000 Mred=1600 Vmax=120 PWR=0\n\
Dimensions: L=12.0 H=4.0 W=2.9 Cx=0.3\n\
Wheels: D=0.94 Tw=1.435 Axle=1'1' Ad=0 Bd=2.6 Rmin=120 BearingType=Roll\n\
Brake: BrakeValve=ESt3 Size=14 NBpA=4 MBF=50 MaxBP=3.8 BCN=1 BCR=0.2 BCD=0.12 BCM=8 BCS=1.4 BSA=0.4 BRE=0.85 BM=P10-Bg Vv=0.1 HiPP=5.0 LoPP=3.4\n\
BuffCoupl. CType=Screw kB=6000 DmaxB=0.105 FmaxB=590 kC=4200 DmaxC=0.10 FmaxC=850 beta=0.5 AllowedFlag=115\n\
Cntrl. BrakeSystem=Pneumatic BDelay1=20 BDelay2=7 BDelay3=50 BDelay4=22 BrakeDelays=GP LocalBrake=ManualBrake ManualBrake=Yes\n\
Load: MaxLoad=40 LoadQ=tonns LoadAccepted=coal,sand OverLoadFactor=0\n";

const LINE: &str = "\
camera 2 1 90 0 0 0 1 endcamera\n\
node -1 0 main_track track normal 1000 1.435 0.25 25 20 0 flat unvis \
0 0 0 0  0 0 0  0 0 0  0 0 1000 0  0 endtrack\n\
node -1 0 cell_a memcell 0 0 0 SetVelocity 80 0 main_track endmemcell\n\
FirstInit\n\
trainset none main_track 100 0\n\
node -1 0 wagon_a dynamic made none wagon 0 nobody 0 20 coal enddynamic\n\
endtrainset\n\
trainset none main_track 300 0\n\
node -1 0 wagon_b dynamic made none wagon 0 nobody 0 20 coal enddynamic\n\
endtrainset\n";

/// The folder of a game which has nothing but the line.
fn game(home: &Path) -> PathBuf {
    let root = home.join("game");
    for (file, text) in [
        ("scenery/line.scn", LINE),
        ("dynamic/made/wagon.fiz", WAGON),
        ("dynamic/made/wagon.mmd", "models: wagon.t3d\nendmodels\n"),
    ] {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, text).expect("a file");
    }
    root
}

fn begin(home: &Path, name: &str, more: &[&str]) -> Trial {
    let folders = Folders::at(&home.join(name)).expect("the folders of the player");
    let game = home.join("game").display().to_string();
    let line = [
        "ruszyna-game",
        "--player",
        name,
        "--game",
        &game,
        "--scenery",
        "line.scn",
    ];
    let args = Args::try_parse_from(line.iter().chain(more)).expect("a command line");
    let settings = start::settings_of(Some(&folders));
    let begin = start::begin(&args.game, Some(&folders), &settings).expect("a game");
    Trial::new(name, begin, None).expect("it loads")
}

fn open(trial: &mut Trial, page: PageKind) -> Page {
    trial.act(Act::Watch(Wanted {
        debug: Some(Shown {
            page,
            language: Language::English,
        }),
        ..Wanted::default()
    }));
    let told = trial.until(20.0, "the page doesn't come", |trial| {
        trial
            .scene()
            .facts
            .debug
            .as_ref()
            .is_some_and(|known| known.kind == page)
    });
    told.expect("a page");
    page_of(trial)
}

fn page_of(trial: &Trial) -> Page {
    let page = trial.scene().facts.debug.as_ref().expect("a page");
    Page::clone(page)
}

fn give(trial: &mut Trial, command: PanelCommand) {
    trial.act(Act::Panels(PanelAct::Do(command)));
    trial.go(0.3);
}

fn refusals(trial: &Trial) -> usize {
    let refused = trial
        .said
        .iter()
        .filter(|(key, _)| key == "sim.refused.not_allowed");
    refused.count()
}

/// The names of the vehicles in the list.
fn listed(page: &Page) -> Vec<String> {
    let tables = page.sections.iter().flat_map(|section| &section.tables);
    tables
        .flat_map(|table| &table.rows)
        .map(|row| row.cells[0].to_lowercase())
        .collect()
}

fn temperature(trial: &Trial) -> f32 {
    trial.scene().weather.temperature
}

#[test]
fn a_player_alone_opens_every_page_and_changes_the_world_by_it() {
    let home = tempfile::tempdir().expect("a folder");
    game(home.path());
    let mut alone = begin(home.path(), "Alone", &["--on-foot"]);
    assert!(alone.scene().facts.debug.is_none());
    for page in PageKind::ALL {
        assert!(!open(&mut alone, page).sections.is_empty(), "{page:?}");
    }
    open(&mut alone, PageKind::VehicleList);
    give(&mut alone, PanelCommand::SetVehicleListAll(true));
    assert_eq!(listed(&page_of(&alone)), ["wagon_a", "wagon_b"]);
    give(&mut alone, PanelCommand::SelectVehicle(VehicleId(1)));
    let page = open(&mut alone, PageKind::Vehicle);
    assert!(
        page.subtitle
            .is_some_and(|name| name.eq_ignore_ascii_case("wagon_b")),
        "the chosen one, not the nearest"
    );
    give(&mut alone, PanelCommand::SetAirTemperature(-7.0));
    assert!((temperature(&alone) + 7.0).abs() < 0.5, "{}", temperature(&alone));
    assert_eq!(refusals(&alone), 0);

    // the times of the pictures are kept while their page is looked at, and not a moment longer
    let picture = || {
        let timings = vec![("mainloop_total", 16.0)];
        Act::Panels(PanelAct::Picture(Box::new(PictureNow {
            timings,
            ..PictureNow::default()
        })))
    };
    let samples = |page: Page| {
        let graphs = page.sections.iter().flat_map(|section| &section.graphs);
        graphs.map(|graph| graph.samples.len()).sum::<usize>()
    };
    open(&mut alone, PageKind::Performance);
    for _ in 0..20 {
        alone.act(picture());
    }
    alone.go(0.3);
    assert_eq!(samples(page_of(&alone)), 20);
    alone.act(Act::Watch(Wanted::default()));
    alone.act(picture());
    alone.go(0.3);
    assert!(alone.scene().facts.debug.is_none(), "the window is closed");
    assert_eq!(samples(open(&mut alone, PageKind::Performance)), 0);
}

#[test]
fn a_guest_reads_the_pages_and_changes_nothing() {
    let home = tempfile::tempdir().expect("a folder");
    game(home.path());
    let file = home.path().join("link");
    let place = home.path().to_owned();
    let to = file.display().to_string();
    let host = std::thread::Builder::new().stack_size(16 << 20).spawn(move || {
        let mut host = begin(&place, "Host", &["--on-foot", "--host", "--reach", "localhost"]);
        let before = temperature(&host);
        host.play(&format!("write {to}\npeople 1 90\nsay ready\nhear tried 90"))
            .expect("the guest tries");
        assert!(
            (temperature(&host) - before).abs() < 1.0,
            "a guest changed the weather"
        );
        let page = open(&mut host, PageKind::Scenario);
        let mut commands = page.sections.iter().flat_map(|section| &section.commands);
        assert!(commands.all(|item| item.enabled), "the host leads");
        give(&mut host, PanelCommand::SetAirTemperature(-7.0));
        assert_eq!(refusals(&host), 0);
        host.play("say cold\nhear seen 60").expect("the guest sees it");
    });
    let host = host.expect("a thread");
    let until = Instant::now() + Duration::from_secs(120);
    let link = loop {
        match std::fs::read_to_string(&file) {
            Ok(link) if link.starts_with("ruszyna://") => break link,
            _ if Instant::now() > until || host.is_finished() => panic!("the host doesn't open"),
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    let mut guest = begin(home.path(), "Guest", &["--join", &link]);
    guest
        .play("people 1 30\nhear ready 60")
        .expect("the host is there");
    for page in PageKind::ALL {
        let page = open(&mut guest, page);
        for item in page.sections.iter().flat_map(|section| &section.commands) {
            assert!(!item.enabled || item.command.right().is_none(), "{item:?}");
        }
    }
    // the host moves the wagons, and its machine tells how they are
    open(&mut guest, PageKind::Brakes);
    let told = guest.until(20.0, "the host doesn't answer", |guest| {
        let page = guest.scene().facts.debug.as_ref();
        page.is_some_and(|page| page.sections.iter().any(|section| section.rows.len() > 3))
    });
    told.expect("the brakes of a wagon of the host");
    // what one only looks by is free
    open(&mut guest, PageKind::VehicleList);
    give(&mut guest, PanelCommand::SetVehicleListAll(true));
    assert_eq!(listed(&page_of(&guest)), ["wagon_a", "wagon_b"]);
    assert_eq!(refusals(&guest), 0);
    let changes = [
        PanelCommand::SetAirTemperature(30.0),
        PanelCommand::SetTimeOfDay(5),
        PanelCommand::RepairConsist(VehicleId(0)),
        PanelCommand::SetCrashDamage(false),
        PanelCommand::ApplyCellEdit,
    ];
    let count = changes.len();
    for command in changes {
        give(&mut guest, command);
    }
    assert_eq!(refusals(&guest), count, "{:?}", guest.said);
    guest
        .play("wait 1\nsay tried\nhear cold 60")
        .expect("the host changes it");
    let cold = guest.until(20.0, "it stays warm", |guest| {
        (temperature(guest) + 7.0).abs() < 0.5
    });
    cold.expect("the weather of the host");
    guest.play("say seen\nwait 1\nleave").expect("the end");
    host.join().expect("the host goes on to its end");
}

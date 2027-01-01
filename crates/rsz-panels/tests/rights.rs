// SPDX-License-Identifier: MPL-2.0
//! Who may do what from a panel, and the pages of what a small made-up line has: a source of power, a memory cell and queued events.

use std::path::Path;
use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_core::{MemCellId, PlayerId, VehicleId};
use rsz_panels::{
    CommandOutcome, Context, Language, Page, PageKind, PanelCommand, Panels, RailheadField, Value,
};
use rsz_physics::settings::CouplerModel;
use rsz_sim::action::{Right, Rights};
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::{FRAME, Player, Refusal, Rules, Simulation};
use rsz_vfs::{Layer, LayerSource, Vfs};

const WAGON: &str = "\
Param. Category=train M=20000 Mred=1600 Vmax=120 PWR=0\n\
Dimensions: L=12.0 H=4.0 W=2.9 Cx=0.3\n\
Wheels: D=0.94 Tw=1.435 Axle=1'1' Ad=0 Bd=2.6 Rmin=120 BearingType=Roll\n\
Brake: BrakeValve=ESt3 Size=14 NBpA=4 MBF=50 MaxBP=3.8 BCN=1 BCR=0.2 BCD=0.12 BCM=8 BCS=1.4 BSA=0.4 BRE=0.85 BM=P10-Bg Vv=0.1 HiPP=5.0 LoPP=3.4\n\
BuffCoupl. CType=Screw kB=6000 DmaxB=0.105 FmaxB=590 kC=4200 DmaxC=0.10 FmaxC=850 beta=0.5 AllowedFlag=115\n\
Cntrl. BrakeSystem=Pneumatic BDelay1=20 BDelay2=7 BDelay3=50 BDelay4=22 BrakeDelays=GP LocalBrake=ManualBrake ManualBrake=Yes\n\
Load: MaxLoad=40 LoadQ=tonns LoadAccepted=coal,sand OverLoadFactor=0\n";

const LINE: &str = "\
node -1 0 sub1 tractionpowersource 0 0 0 3300 0 0.2 2000 1 3 60 end\n\
node -1 0 main_track track normal 1000 1.435 0.25 25 20 0 flat unvis \
0 0 0 0  0 0 0  0 0 0  0 0 1000 0  0 eventall0 ev_waits endtrack\n\
node -1 0 cell_a memcell 0 0 0 SetVelocity 80 0 main_track endmemcell\n\
event ev_waits multiple 60.0 none endevent\n\
FirstInit\n\
trainset none main_track 100 0\n\
node -1 0 wagon_a dynamic made none wagon 0 nobody 0 20 coal enddynamic\n\
endtrainset\n\
trainset none main_track 300 0\n\
node -1 0 wagon_b dynamic made none wagon 0 nobody 0 20 coal enddynamic\n\
endtrainset\n";

/// The line with a player who may do everything and another one who has these rights.
fn line(name: &str, rights: Rights) -> (Simulation, PlayerId, PlayerId) {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    for (file, text) in [
        ("scenery/line.scn", LINE),
        ("dynamic/made/wagon.fiz", WAGON),
        ("dynamic/made/wagon.mmd", "models: wagon.t3d\nendmodels\n"),
    ] {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, text).expect("a file");
    }
    let layer = Layer::scan(LayerSource::installation(root)).expect("the files");
    let wish = Wish {
        scenery: "line.scn".to_owned(),
        ground: GroundDetail::None,
        vehicle_models: false,
        ..Wish::default()
    };
    let files = Vfs::new(vec![Arc::new(layer)]).expect("the files");
    let content = Content::load(files, &wish, &Watch::new()).expect("a scenery");
    let mut sim = Simulation::new(&content, Rules::default());
    let leader = sim.enter_alone("Leader", DVec3::new(0.0, 1.0, 100.0), 0.0);
    let other = PlayerId(7);
    let player = Player {
        id: other,
        name: "Other".to_owned(),
        rights,
        outfit: 0,
        remote: false,
        keys: (Vec::new(), false),
    };
    sim.enter(player, DVec3::new(2.0, 1.0, 100.0), 0.0);
    for _ in 0..(1.0 / FRAME) as u32 {
        sim.step();
    }
    (sim, leader, other)
}

fn context(player: PlayerId, vehicle: VehicleId) -> Context {
    Context {
        player: Some(player),
        vehicle: Some(vehicle),
        debug_mode: true,
        ..Context::default()
    }
}

fn open(panels: &mut Panels, page: PageKind, sim: &mut Simulation, context: &Context) -> Page {
    panels.set_open(page, true);
    let built = panels.build(page, sim, context);
    panels.set_open(page, false);
    built.expect("an open page")
}

/// One of each command which changes the world.
fn changes(vehicle: VehicleId) -> Vec<(PanelCommand, Right)> {
    use PanelCommand as C;
    let wet = || "physics.weather.wet".to_owned();
    vec![
        (C::RepairConsist(vehicle), Right::Spawn),
        (C::ShiftConsist { vehicle, metres: 5.0 }, Right::Spawn),
        (C::ConsistReleaser { vehicle, pull: true }, Right::Spawn),
        (C::RuptureBrakePipe(vehicle), Right::Spawn),
        (C::RadioStop(vehicle), Right::Events),
        (C::ApplyCellEdit, Right::Events),
        (C::SetCouplerModel(CouplerModel::All), Right::Instruct),
        (C::SetCrashDamage(false), Right::Instruct),
        (
            C::SetWeatherPhysicsNumber {
                key: wet(),
                value: 0.5,
            },
            Right::Instruct,
        ),
        (C::ResetWeatherPhysicsDefaults, Right::Instruct),
        (C::SetSnowTimeScale(20.0), Right::Weather),
        (C::SetFogRange(500.0), Right::Weather),
        (C::SetAirTemperature(-5.0), Right::Weather),
        (C::SetOvercast(1.0), Right::Weather),
        (C::SetTimeOfDay(600), Right::Time),
        (C::SetDayOfYear(20), Right::Time),
    ]
}

#[test]
fn without_the_right_nothing_of_the_world_is_changed() {
    let (mut sim, leader, other) = line("panels-rights", Rights::NONE);
    let vehicle = sim.vehicles().ids()[0];
    let mut panels = Panels::new();
    let context_of = |player| context(player, vehicle);
    let refused = CommandOutcome::Refused(Refusal::NotAllowed);
    panels.apply(
        &mut sim,
        leader,
        &context_of(leader),
        &PanelCommand::SelectCell(Some(MemCellId(0))),
    );
    // the draft of the editor is no part of the world
    let field = rsz_panels::CellField::Value1;
    let draft = PanelCommand::SetCellEditFlag { field, enabled: true };
    let done = panels.apply(&mut sim, other, &context_of(other), &draft);
    assert_eq!(done, CommandOutcome::Applied);
    for (command, right) in changes(vehicle) {
        assert_eq!(command.right(), Some(right), "{command:?}");
        let (rules, temperature) = (sim.rules().clone(), sim.sky().world().temperature());
        let done = panels.apply(&mut sim, other, &context_of(other), &command);
        assert_eq!(done, refused, "{command:?}");
        // who sees it as a guest may not either, whatever their rights
        let guest = Context {
            is_client: true,
            ..context_of(leader)
        };
        let done = panels.apply(&mut sim, leader, &guest, &command);
        assert_eq!(done, CommandOutcome::NotAllowed, "{command:?}");
        assert_eq!(*sim.rules(), rules, "{command:?}");
        assert_eq!(sim.sky().world().temperature(), temperature, "{command:?}");
    }
    for (command, _) in changes(vehicle) {
        let done = panels.apply(&mut sim, leader, &context_of(leader), &command);
        assert!(
            matches!(
                done,
                CommandOutcome::Applied | CommandOutcome::Refused(Refusal::NothingToDo)
            ),
            "{command:?}: {done:?}"
        );
    }
    let rails = PanelCommand::SetRailhead {
        field: RailheadField::Water,
        value: 0.5,
    };
    let done = panels.apply(&mut sim, leader, &context_of(leader), &rails);
    assert_eq!(done, CommandOutcome::Unsupported);
}

#[test]
fn one_right_gives_what_it_is_for_and_nothing_else() {
    let (mut sim, _, other) = line("panels-weather", Rights::NONE.with(Right::Weather));
    let vehicle = sim.vehicles().ids()[0];
    let mut panels = Panels::new();
    for (command, right) in changes(vehicle) {
        let done = panels.apply(&mut sim, other, &context(other, vehicle), &command);
        let is_done = done == CommandOutcome::Applied;
        assert_eq!(is_done, right == Right::Weather, "{command:?}: {done:?}");
    }
}

#[test]
fn the_controls_one_may_not_use_are_shown_as_such() {
    let (mut sim, leader, other) = line("panels-controls", Rights::NONE);
    let vehicle = sim.vehicles().ids()[0];
    let mut panels = Panels::new();
    for page in PageKind::ALL {
        let seen = open(&mut panels, page, &mut sim, &context(other, vehicle));
        let own = open(&mut panels, page, &mut sim, &context(leader, vehicle));
        for section in &seen.sections {
            for item in &section.commands {
                let changes_world = item.command.right().is_some();
                assert!(!(item.enabled && changes_world), "{page:?}: {item:?}");
            }
        }
        // what one only looks by is free to everybody
        let free = |page: &Page| {
            let sections = page.sections.iter().flat_map(|section| &section.commands);
            let free = sections.filter(|item| item.command.right().is_none() && item.enabled);
            free.count()
        };
        // which ends of a coupler are tuned is asked of nobody but who may tune them
        let tuning = usize::from(page == PageKind::Couplers);
        assert_eq!(free(&seen) + tuning, free(&own), "{page:?}");
    }
    let own = open(
        &mut panels,
        PageKind::Vehicle,
        &mut sim,
        &context(leader, vehicle),
    );
    let mut actions = own.sections.iter().flat_map(|section| &section.commands);
    assert!(actions.any(|item| item.enabled && item.command.right() == Some(Right::Spawn)));
}

fn rows(page: &Page) -> Vec<Vec<String>> {
    let tables = page.sections.iter().flat_map(|section| &section.tables);
    tables
        .flat_map(|table| &table.rows)
        .map(|row| row.cells.clone())
        .collect()
}

#[test]
fn a_waiting_event_says_for_which_vehicle_it_waits() {
    let (mut sim, leader, _) = line("panels-events", Rights::NONE);
    let [first, second] = ["wagon_a", "wagon_b"].map(|name| sim.vehicles().find(name).expect("a wagon"));
    let mut panels = Panels::new();
    let all = rows(&open(
        &mut panels,
        PageKind::Events,
        &mut sim,
        &context(leader, first),
    ));
    assert!(!all.is_empty(), "both wagons stand on the track of the event");
    assert!(all.iter().all(|row| row[1] == "ev_waits"), "{all:?}");
    let name_of = |row: &Vec<String>| row[2].to_lowercase();
    let only = PanelCommand::SetEventActiveVehicleOnly(true);
    panels.apply(&mut sim, leader, &context(leader, first), &only);
    for (vehicle, name) in [(first, "wagon_a"), (second, "wagon_b")] {
        let own = rows(&open(
            &mut panels,
            PageKind::Events,
            &mut sim,
            &context(leader, vehicle),
        ));
        let expected: Vec<String> = all.iter().map(name_of).filter(|other| other == name).collect();
        assert_eq!(own.iter().map(name_of).collect::<Vec<_>>(), expected);
    }
    // the search looks at the vehicle as well, whatever the letters
    panels.apply(
        &mut sim,
        leader,
        &context(leader, first),
        &PanelCommand::SetEventActiveVehicleOnly(false),
    );
    let search = PanelCommand::SetEventSearch("by: WAGON".to_owned());
    panels.apply(&mut sim, leader, &context(leader, first), &search);
    let found = rows(&open(
        &mut panels,
        PageKind::Events,
        &mut sim,
        &context(leader, first),
    ));
    assert_eq!(found.len(), all.len());
}

#[test]
fn the_source_of_power_and_the_cell_show_all_their_columns() {
    let (mut sim, leader, _) = line("panels-power", Rights::NONE);
    let vehicle = sim.vehicles().ids()[0];
    let mut panels = Panels::new();
    let polish = Context {
        language: Language::Polish,
        ..context(leader, vehicle)
    };
    let power = rows(&open(&mut panels, PageKind::Power, &mut sim, &polish));
    let source = power.iter().find(|row| row[0] == "sub1").expect("the source");
    // a fuse which hasn't opened waits for nothing, and says so as a number
    assert_eq!(source[3], "0,0");
    let cells = rows(&open(&mut panels, PageKind::Cells, &mut sim, &polish));
    let cell = cells.iter().find(|row| row[0] == "cell_a").expect("the cell");
    assert!(cell.iter().any(|text| text == "main_track"), "{cell:?}");
}

#[test]
fn a_value_is_written_as_the_language_writes_it() {
    let number = |value| Value::Number { value, decimals: 2 };
    assert_eq!(number(-0.001).text(Language::English), "0.00");
    assert_eq!(number(-1.5).text(Language::Polish), "−1,50");
    assert_eq!(number(f64::NAN).text(Language::Polish), "–");
    assert_eq!(Value::Integer(-3).text(Language::English), "−3");
    assert_eq!(Value::Hex(0xaf, 8).text(Language::English), "000000af");
    assert_eq!(Value::Pair([1.0, -2.5], 1).text(Language::Polish), "1,0 / −2,5");
    assert_eq!(Value::Flag(true).text(Language::Polish), "tak");
}

#[test]
fn a_control_gives_its_command_with_the_new_value() {
    let day = PanelCommand::SetDayOfYear(1).with_number(199.6);
    assert_eq!(day, PanelCommand::SetDayOfYear(200));
    let search = PanelCommand::SetCellSearch(String::new()).with_text("sem");
    assert_eq!(search, PanelCommand::SetCellSearch("sem".to_owned()));
    let timer = PanelCommand::SelectTimer(0).with_choice(3);
    assert_eq!(timer, PanelCommand::SelectTimer(3));
    // a number for something which has none changes nothing
    let all = PanelCommand::SetVehicleListAll(true);
    assert_eq!(all.with_number(4.0), all);
}

#[test]
fn the_camera_looks_where_the_compass_says() {
    let (mut sim, leader, _) = line("panels-camera", Rights::NONE);
    let mut panels = Panels::new();
    for (yaw, words) in [
        (0.0, "0° N"),
        (std::f64::consts::FRAC_PI_2, "270° W"),
        (std::f64::consts::PI, "180° S"),
        (-std::f64::consts::FRAC_PI_2, "90° E"),
    ] {
        let context = Context {
            player: Some(leader),
            camera_position: Some(DVec3::ZERO),
            camera_yaw: Some(yaw),
            ..Context::default()
        };
        let page = open(&mut panels, PageKind::Scenario, &mut sim, &context);
        let camera = page
            .sections
            .iter()
            .find(|section| section.key == "panels.scenario.camera_section")
            .expect("the camera");
        assert!(
            camera
                .rows
                .iter()
                .any(|row| row.value.text(Language::English) == words),
            "yaw {yaw}: {:?}",
            camera.rows
        );
    }
}

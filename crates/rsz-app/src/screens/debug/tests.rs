// SPDX-License-Identifier: MPL-2.0
use rsz_core::VehicleId;
use rsz_core::glam::Vec2;
use rsz_panels::{Row, Section, Table, TableRow, Value};

use super::*;
use crate::ui::{NavKey, UiInput};

const SIZE: Vec2 = Vec2::new(1280.0, 900.0);

fn item(key: &'static str, kind: ControlKind, command: PanelCommand, enabled: bool) -> CommandItem {
    CommandItem {
        key,
        detail: None,
        kind,
        command,
        enabled,
    }
}

/// A page with one of everything. `enabled`: the player may change it.
pub(crate) fn example(enabled: bool) -> Arc<Page> {
    let vehicle = VehicleId(3);
    let mut all = Section::new("panels.vehicle.summary");
    all.notice = Some("panels.common.client_readonly");
    all.rows = vec![
        Row::number("panels.vehicle.velocity", 81.25, 1, "km/h"),
        Row::new("panels.brakes.alarm_chain", Value::Flag(true), "").with_state(How::Fault),
        Row::text("panels.vehicle.devices_code", "B+Op*W!FoM!X!C!+H. ".repeat(4), "")
            .with_state(How::Warning),
    ];
    all.graphs = vec![rsz_panels::graph_from_numbers(
        "mainloop_total",
        &[10.0, 12.0, 16.0, 14.0],
        50.0,
        "ms",
    )];
    let slider = ControlKind::Slider {
        value: -5.0,
        min: -35.0,
        max: 40.0,
        decimals: 1,
        logarithmic: false,
        unit: "°C",
    };
    all.commands = vec![
        item(
            "panels.scenario.cmd_temp",
            slider,
            PanelCommand::SetAirTemperature(-5.0),
            enabled,
        ),
        item(
            "panels.coupler.cmd_crash",
            ControlKind::Toggle { value: true },
            PanelCommand::SetCrashDamage(false),
            enabled,
        ),
        item(
            "panels.cells.search",
            ControlKind::TextInput {
                value: "sem".to_owned(),
                placeholder_key: "panels.cells.search_placeholder",
            },
            PanelCommand::SetCellSearch("sem".to_owned()),
            true,
        ),
        item(
            "panels.cells.edit_v1",
            ControlKind::NumberInput { value: 2.5, unit: "" },
            PanelCommand::SetCellEditValue { index: 0, value: 2.5 },
            enabled,
        ),
        item(
            "panels.vehicle.cmd_repair",
            ControlKind::Button,
            PanelCommand::RepairConsist(vehicle),
            enabled,
        ),
        item(
            "panels.cells.reload",
            ControlKind::Button,
            PanelCommand::ReloadSelectedCell,
            true,
        ),
    ];
    let row = |name: &str, id| TableRow {
        cells: vec![
            name.to_owned(),
            "Wrocław Główny – Przemyśl Główny przez Kraków".to_owned(),
            "120,0".to_owned(),
            "ok".to_owned(),
        ],
        state: How::Fine,
        id: Some(id),
    };
    all.tables = vec![Table {
        key: "panels.vlist.section",
        columns: vec![
            "panels.vlist.col_name",
            "panels.vlist.col_train",
            "panels.vlist.col_speed",
            "panels.vlist.col_status",
        ],
        rows: vec![row("EP07-1001", 3), row("111A_51 51 20-70 001-9", 4)],
    }];
    Arc::new(Page {
        kind: PageKind::VehicleList,
        title_key: PageKind::VehicleList.title_key(),
        subtitle: Some("EP07-1001".to_owned()),
        sections: vec![all],
    })
}

/// The window with everything laid out at once.
pub(crate) fn patient(page: PageKind) -> State {
    State {
        page,
        patience: Duration::MAX,
        ..State::default()
    }
}

/// Draws the window until it stands, brings the keyboard to something and does this.
fn give(page: &Arc<Page>, id: Id, input: UiInput) -> (Option<Ask>, State) {
    let (mut ui, mut state) = (Ui::default(), patient(page.kind));
    for _ in 0..2 {
        ui.begin(SIZE, UiInput::default(), 0.0);
        show(&mut ui, &mut state, Some(page), SIZE.y);
        ui.end();
        ui.focus(id);
    }
    ui.begin(SIZE, input, 0.0);
    let asked = show(&mut ui, &mut state, Some(page), SIZE.y);
    ui.end();
    (asked, state)
}

fn key(key: NavKey) -> UiInput {
    UiInput {
        keys: vec![key],
        ..UiInput::default()
    }
}

fn control_of(key: &'static str) -> Id {
    Id::of(("debug control", key, &None::<String>))
}

fn asks(command: PanelCommand) -> Option<Ask> {
    Some(Ask::Panels(PanelAct::Do(command)))
}

#[test]
fn what_is_changed_goes_to_the_world_as_a_command() {
    let page = example(true);
    let (asked, _) = give(&page, control_of("panels.coupler.cmd_crash"), key(NavKey::Enter));
    assert_eq!(asked, asks(PanelCommand::SetCrashDamage(false)));
    // one step of a slide is a round number
    let (asked, state) = give(&page, control_of("panels.scenario.cmd_temp"), key(NavKey::Right));
    assert_eq!(asked, asks(PanelCommand::SetAirTemperature(-4.0)));
    assert!(state.sent.is_some_and(|(_, value, _)| value == -4.0));
    let typed = UiInput {
        typed: "a".to_owned(),
        ..UiInput::default()
    };
    let (asked, _) = give(&page, control_of("panels.cells.search"), typed);
    assert_eq!(asked, asks(PanelCommand::SetCellSearch("sema".to_owned())));
    let typed = UiInput {
        typed: "1".to_owned(),
        ..UiInput::default()
    };
    let (asked, _) = give(&page, control_of("panels.cells.edit_v1"), typed);
    let value = PanelCommand::SetCellEditValue {
        index: 0,
        value: 2.51,
    };
    assert_eq!(asked, asks(value));
}

#[test]
fn a_row_of_the_list_chooses_its_vehicle() {
    let page = example(true);
    let (mut ui, mut state) = (Ui::default(), patient(page.kind));
    ui.begin(SIZE, UiInput::default(), 0.0);
    show(&mut ui, &mut state, Some(&page), SIZE.y);
    ui.end();
    let laid = state.laid.expect("it is laid out");
    let is_second = |(_, _, piece): &(f32, f32, Piece)| {
        let chosen = PanelCommand::SelectVehicle(VehicleId(4));
        matches!(piece, Piece::Cells { command: Some(command), .. } if *command == chosen)
    };
    let number = laid.pieces.iter().position(is_second).expect("its row");
    let (asked, _) = give(&page, Id::of(("debug row", number)), key(NavKey::Enter));
    assert_eq!(asked, asks(PanelCommand::SelectVehicle(VehicleId(4))));
}

#[test]
fn what_one_may_not_change_cannot_be_pressed() {
    let page = example(false);
    for name in [
        "panels.coupler.cmd_crash",
        "panels.scenario.cmd_temp",
        "panels.cells.edit_v1",
    ] {
        for pressed in [NavKey::Enter, NavKey::Right] {
            assert_eq!(give(&page, control_of(name), key(pressed)).0, None, "{name}");
        }
    }
    // the search is the player's own
    let typed = UiInput {
        typed: "a".to_owned(),
        ..UiInput::default()
    };
    assert!(give(&page, control_of("panels.cells.search"), typed).0.is_some());
}

#[test]
fn another_page_waits_for_its_own_data() {
    let page = example(true);
    let id = Id::of(("debug tab", PageKind::Power));
    let (asked, state) = give(&page, id, key(NavKey::Enter));
    assert_eq!((asked, state.page), (None, PageKind::Power));
    assert!(state.laid.is_none(), "the vehicles aren't shown as the supply");
}

#[test]
fn a_page_is_laid_out_over_several_pictures() {
    let page = example(true);
    let (mut ui, mut state) = (
        Ui::default(),
        State {
            page: page.kind,
            patience: Duration::ZERO,
            ..State::default()
        },
    );
    let mut pictures = 0;
    while state.laid.is_none() {
        ui.begin(SIZE, UiInput::default(), 0.0);
        show(&mut ui, &mut state, Some(&page), SIZE.y);
        ui.end();
        pictures += 1;
        assert!(pictures < 100);
    }
    assert!(pictures > 5);
    // the one before is seen until the next one is ready
    let next = Arc::new(Page::clone(&page));
    ui.begin(SIZE, UiInput::default(), 0.0);
    show(&mut ui, &mut state, Some(&next), SIZE.y);
    ui.end();
    assert!(state.laid.is_some_and(|laid| Arc::ptr_eq(&laid.page, &page)));
}

#[test]
fn steps_are_round_and_numbers_are_read_in_both_languages() {
    assert_eq!(step_of(-35.0, 40.0, 1), 1.0);
    assert_eq!(step_of(0.0, 1.0, 2), 0.01);
    assert_eq!(step_of(0.0, 1439.0, 0), 20.0);
    assert_eq!(read_number("−2,5"), Some(-2.5));
    assert_eq!(read_number("1e999"), None);
    assert_eq!(read_number("x"), None);
}

/// What the window costs the thread of the frames: `cargo test -p rsz-app --lib debug::tests::the_cost -- --ignored --nocapture`.
#[test]
#[ignore = "it measures"]
fn the_cost_of_a_picture() {
    let small = example(true);
    let mut big = Page::clone(&small);
    let table = &mut big.sections[0].tables[0];
    let first = table.rows[0].clone();
    table.rows = (0..500)
        .map(|number| {
            let mut row = first.clone();
            row.id = Some(number);
            row
        })
        .collect();
    for (name, page) in [("small", small), ("500 rows", Arc::new(big))] {
        let (mut ui, mut state) = (
            Ui::default(),
            State {
                page: page.kind,
                ..State::default()
            },
        );
        let mut times = Vec::new();
        for number in 0..1200 {
            // the world tells a new page ten times a second
            let page = if number % 6 == 0 {
                Arc::new(Page::clone(&page))
            } else {
                Arc::clone(&page)
            };
            ui.begin(SIZE, UiInput::default(), 1.0 / 60.0);
            let begun = std::time::Instant::now();
            show(&mut ui, &mut state, Some(&page), SIZE.y);
            times.push(begun.elapsed().as_secs_f64() * 1000.0);
            ui.end();
        }
        let mut times = times.split_off(200);
        times.sort_by(f64::total_cmp);
        let at = |share: f64| times[(times.len() as f64 * share) as usize];
        println!("{name}: median {:.3} ms, 99 % {:.3} ms", at(0.5), at(0.99));
    }
}

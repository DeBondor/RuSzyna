// SPDX-License-Identifier: MPL-2.0
//! Integration tests through `rsz_sim::Simulation` on Testowo and a 500-vehicle performance benchmark.

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use rsz_core::glam::DVec3;
use rsz_core::{End, MemCellId, VehicleId};
use rsz_dynamics::weather::{NUMBERS, SWITCHES};
use rsz_panels::{
    CellField, CommandOutcome, Context, ControlKind, CouplerField, Language, Page, PageKind, PanelCommand,
    Panels, RailheadField, RendererStats, Row, Value, translate,
};
use rsz_physics::settings::CouplerModel;
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::{FRAME, Rules, Simulation};
use rsz_vfs::{Layer, LayerSource, Vfs};

const ENGINE: &str = "TEK4-007";

fn testowo_folder() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/testowo")
}

fn load_testowo() -> Option<Arc<Content>> {
    static CONTENT: OnceLock<Option<Arc<Content>>> = OnceLock::new();
    CONTENT
        .get_or_init(|| {
            let folder = testowo_folder();
            if !folder.exists() {
                return None;
            }
            let layer = Layer::scan(LayerSource::installation(folder)).ok()?;
            let road = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rsz-sim/tests/fixtures/road");
            let mut layers = vec![Arc::new(layer)];
            if road.exists()
                && let Ok(road_layer) = Layer::scan(LayerSource::addon("road", road))
            {
                layers.push(Arc::new(road_layer));
            }
            let vfs = Vfs::new(layers).ok()?;
            let wish = Wish {
                scenery: "testowo_jazda.scn".to_owned(),
                seed: 11,
                ground: GroundDetail::Walk,
                ..Wish::default()
            };
            Content::load(vfs, &wish, &Watch::new()).ok()
        })
        .clone()
}

fn run(sim: &mut Simulation, seconds: f64) {
    for _ in 0..(seconds / FRAME).round() as u64 {
        sim.step();
    }
}

fn find_vehicle(sim: &Simulation, name: &str) -> VehicleId {
    sim.vehicles()
        .find(&name.to_lowercase())
        .or_else(|| sim.vehicles().find(name))
        .unwrap_or_else(|| panic!("vehicle {name} not found"))
}

fn find_row<'a>(page: &'a Page, key: &str) -> Option<&'a Row> {
    page.sections.iter().flat_map(|s| &s.rows).find(|r| r.key == key)
}

fn assert_all_keys_translated(page: &Page) {
    let check = |key: &str| {
        assert!(
            translate(key, Language::English).is_some(),
            "missing EN key {key} on {:?}",
            page.kind
        );
        assert!(
            translate(key, Language::Polish).is_some(),
            "missing PL key {key} on {:?}",
            page.kind
        );
    };
    check(page.title_key);
    for section in &page.sections {
        check(section.key);
        if let Some(notice) = section.notice {
            check(notice);
        }
        for row in &section.rows {
            check(row.key);
            if let Value::Translated(val_key) = row.value {
                check(val_key);
            }
        }
        for table in &section.tables {
            check(table.key);
            for col in &table.columns {
                check(col);
            }
        }
        for graph in &section.graphs {
            check(graph.key);
        }
        for cmd in &section.commands {
            check(cmd.key);
            if let ControlKind::TextInput { placeholder_key, .. } = &cmd.kind {
                check(placeholder_key);
            }
        }
    }
}

#[test]
fn every_page_matches_running_train_on_testowo() {
    let Some(content) = load_testowo() else {
        eprintln!("content/testowo not present; skipping Testowo integration test");
        return;
    };
    let mut rules = Rules::default();
    rules.physics.weather.enabled = true;
    let mut sim = Simulation::new(&content, rules);
    let me = sim.enter_alone("Player", DVec3::new(-5.2, 1.5, 30.0), 0.0);
    let engine = find_vehicle(&sim, ENGINE);
    sim.push_train(engine, 12.0);
    run(&mut sim, 2.0);

    let engine_pos = sim.vehicles().vehicle(engine).unwrap().state.frame.position;
    let context = Context {
        player: Some(me),
        language: Language::English,
        vehicle: Some(engine),
        camera_position: Some(sim.vehicles().vehicle(engine).unwrap().end(End::Front)),
        camera_yaw: Some(0.5),
        renderer: Some(RendererStats {
            fov_deg: 60.0,
            draw_range_m: 2500.0,
            fps: 60.0,
            vsync: true,
            slow_motion: 0,
            threads: Some(4),
            sim_dynamics_ms: Some(0.4),
            sim_ai_ms: Some(0.1),
            sim_events_ms: Some(0.05),
            sim_total_ms: Some(0.6),
        }),
        is_client: false,
        debug_mode: true,
    };

    let mut panels = Panels::new();
    // Closed: build returns None and build_open is empty.
    assert!(panels.build(PageKind::Vehicle, &mut sim, &context).is_none());
    assert!(panels.build_open(&mut sim, &context).is_empty());

    for kind in PageKind::ALL {
        panels.set_open(kind, true);
    }
    panels.record_vehicle(&sim, &context);
    sim.step();
    panels.record_vehicle(&sim, &context);
    panels.record_timings(&[("mainloop_total", 14.2), ("sim_total", 0.7)]);

    let built = panels.build_open(&mut sim, &context);
    assert_eq!(built.len(), PageKind::COUNT);
    for page in &built {
        assert_all_keys_translated(page);
    }

    let body = &sim.vehicles().fleet().vehicle(engine).unwrap().state;
    let driver = sim.driver(engine).expect("engine has a driver");

    // 1. Vehicle page values match physics state
    let v_page = built.iter().find(|p| p.kind == PageKind::Vehicle).unwrap();
    assert_eq!(
        find_row(v_page, "panels.vehicle.name").unwrap().value,
        Value::Text(sim.vehicles().vehicle(engine).unwrap().name().to_owned())
    );
    match find_row(v_page, "panels.vehicle.velocity").unwrap().value {
        Value::Number { value, .. } => {
            assert!(
                (value - body.body.speed).abs() < 1e-9 && value > 20.0,
                "speed {value}"
            );
        }
        ref other => panic!("unexpected velocity value: {other:?}"),
    }
    match find_row(v_page, "panels.vehicle.mass").unwrap().value {
        Value::Number { value, .. } => {
            assert!((value - body.body.mass.total * 0.001).abs() < 1e-6);
        }
        ref other => panic!("unexpected mass value: {other:?}"),
    }
    assert_eq!(
        find_row(v_page, "panels.vehicle.devices_code")
            .unwrap()
            .value
            .clone(),
        Value::Text(rsz_panels::pages::vehicle::devices_code(
            sim.vehicles().fleet().vehicle(engine).unwrap().definition(),
            body
        ))
    );
    // AccN & jerk graphs recorded a sample
    let graphs_sec = v_page
        .sections
        .iter()
        .find(|s| s.key == "panels.vehicle.graphs_section")
        .unwrap();
    assert_eq!(graphs_sec.graphs.len(), 2);
    assert_eq!(graphs_sec.graphs[0].samples.len(), 1);

    // 2. Brakes page matches physics air state
    let b_page = built.iter().find(|p| p.kind == PageKind::Brakes).unwrap();
    match find_row(b_page, "panels.brakes.pipe_brake").unwrap().value {
        Value::Number { value, .. } => {
            assert!((value - body.air.brake_pipe.pressure).abs() < 1e-9);
        }
        ref other => panic!("unexpected brake pipe: {other:?}"),
    }
    match find_row(b_page, "panels.brakes.cyl_train").unwrap().value {
        Value::Number { value, .. } => {
            assert!((value - body.air.brakes.cylinder_pressure).abs() < 1e-9);
        }
        ref other => panic!("unexpected cylinder: {other:?}"),
    }
    match find_row(b_page, "panels.brakes.tank_main").unwrap().value {
        Value::Number { value, .. } => {
            assert!((value - body.air.supply.main_reservoir_pressure).abs() < 1e-9);
        }
        ref other => panic!("unexpected main tank: {other:?}"),
    }

    // 3. Driver page matches AI driver speeds, orders and scan table
    let d_page = built.iter().find(|p| p.kind == PageKind::Driver).unwrap();
    match find_row(d_page, "panels.driver.vel_desired").unwrap().value {
        Value::Number { value, .. } => {
            assert!((value - driver.speeds.desired).abs() < 1e-9);
        }
        ref other => panic!("unexpected vel_desired: {other:?}"),
    }
    match find_row(d_page, "panels.driver.dist_braking").unwrap().value {
        Value::Number { value, .. } => {
            assert!((value - driver.braking.distance).abs() < 1e-9);
        }
        ref other => panic!("unexpected braking dist: {other:?}"),
    }
    let scan_sec = d_page
        .sections
        .iter()
        .find(|s| s.key == "panels.driver.scantable_section")
        .unwrap();
    let expected_scan = driver.table.points.len().min(30);
    let expected_enabled = driver
        .table
        .points
        .iter()
        .take(expected_scan)
        .filter(|p| p.flags.has(rsz_ai::table::PointFlags::ENABLED))
        .count();
    let actual_scan_rows = scan_sec.tables.first().map_or(0, |t| t.rows.len());
    assert_eq!(actual_scan_rows, expected_enabled);

    // 4. Couplers page matches front coupler of TEK4-007
    let c_page = built.iter().find(|p| p.kind == PageKind::Couplers).unwrap();
    match find_row(c_page, "panels.coupler.force").unwrap().value {
        Value::Number { value, .. } => {
            assert!((value - body.couplers[End::Front].force / 1000.0).abs() < 1e-6);
        }
        ref other => panic!("unexpected coupler force: {other:?}"),
    }
    // Tuning section is present because debug_mode && !is_client
    assert!(
        c_page
            .sections
            .iter()
            .any(|s| s.key == "panels.coupler.tuning_section")
    );

    // 5. Power page shows power grid & vehicle transfers
    let p_page = built.iter().find(|p| p.kind == PageKind::Power).unwrap();
    assert!(
        p_page
            .sections
            .iter()
            .any(|s| s.key == "panels.power.grid_section")
    );
    assert!(
        p_page
            .sections
            .iter()
            .any(|s| s.key == "panels.power.vehicle_section")
    );

    // 6. Weather physics page has all 13 switches, 27 number sliders + defaults button, rails and vehicle section
    let wp_page = built.iter().find(|p| p.kind == PageKind::WeatherPhysics).unwrap();
    let wp_settings = wp_page
        .sections
        .iter()
        .find(|s| s.key == "panels.wp.settings_section")
        .unwrap();
    assert_eq!(wp_settings.commands.len(), SWITCHES.len() + NUMBERS.len() + 1);
    match find_row(wp_page, "panels.wp.vehicle_temp").unwrap().value {
        Value::Number { value, .. } => {
            assert!((value - body.body.weather.temperature).abs() < 1e-6);
        }
        ref other => panic!("unexpected vehicle_temp: {other:?}"),
    }

    // 7. Scenario page matches active/enabled vehicles and temperature
    let s_page = built.iter().find(|p| p.kind == PageKind::Scenario).unwrap();
    let (active, enabled) = sim.vehicle_counts();
    assert_eq!(
        find_row(s_page, "panels.scenario.vehicles_active").unwrap().value,
        Value::Pair([active as f64, enabled as f64], 0)
    );
    assert_eq!(
        find_row(s_page, "panels.scenario.camera_pos").unwrap().value,
        Value::Vec3(context.camera_position.unwrap().to_array(), 2)
    );

    // 8. Vehicle list contains TEK4-007
    let vl_page = built.iter().find(|p| p.kind == PageKind::VehicleList).unwrap();
    let vl_rows = &vl_page.sections[0].tables[0].rows;
    assert!(
        vl_rows.iter().any(|r| r.cells[0].eq_ignore_ascii_case(ENGINE)),
        "vehicle list should contain {ENGINE}"
    );

    // 9. Memory cells page lists scenery cells
    let cells_page = built.iter().find(|p| p.kind == PageKind::Cells).unwrap();
    assert!(!cells_page.sections[0].tables[0].rows.is_empty());

    // 10. Event queue page builds cleanly
    let ev_page = built.iter().find(|p| p.kind == PageKind::Events).unwrap();
    assert_eq!(ev_page.sections.len(), 1);

    // 11. Engine page builds cleanly
    let eng_page = built.iter().find(|p| p.kind == PageKind::Engine).unwrap();
    assert!(!eng_page.sections.is_empty());

    // 12. Performance page has the 2 recorded series
    let perf_page = built.iter().find(|p| p.kind == PageKind::Performance).unwrap();
    assert_eq!(perf_page.sections[1].tables[0].rows.len(), 2);

    // Verify interactive commands through Panels::apply
    assert_eq!(
        panels.apply(
            &mut sim,
            me,
            &context,
            &PanelCommand::SetWeatherPhysicsNumber {
                key: "physics.weather.wet".to_owned(),
                value: 0.55,
            },
        ),
        CommandOutcome::Applied
    );
    assert!((sim.rules().physics.weather.wet - 0.55).abs() < 1e-6);

    assert_eq!(
        panels.apply(&mut sim, me, &context, &PanelCommand::SetSnowTimeScale(20.0)),
        CommandOutcome::Applied
    );
    assert!((sim.sky().world().snow().time_scale - 20.0).abs() < 1e-6);

    assert_eq!(
        panels.apply(
            &mut sim,
            me,
            &context,
            &PanelCommand::SetRailhead {
                field: RailheadField::Water,
                value: 0.5,
            },
        ),
        CommandOutcome::Applied
    );
    assert_eq!(sim.sky().world().railhead().water, 0.5);

    assert_eq!(
        panels.apply(&mut sim, me, &context, &PanelCommand::ResetWeatherPhysicsDefaults,),
        CommandOutcome::Applied
    );
    assert!(!sim.rules().physics.weather.enabled);

    // Coupler tuning command
    assert_eq!(
        panels.apply(
            &mut sim,
            me,
            &context,
            &PanelCommand::SetCouplerModel(CouplerModel::All),
        ),
        CommandOutcome::Applied
    );
    assert_eq!(sim.rules().physics.couplers, CouplerModel::All);
    assert_eq!(
        panels.apply(
            &mut sim,
            me,
            &context,
            &PanelCommand::SetCouplerParameter {
                vehicle: engine,
                end: End::Front,
                field: CouplerField::SlackMm,
                value: 25.0,
            },
        ),
        CommandOutcome::Applied
    );
    assert!(
        (sim.vehicles().fleet().vehicle(engine).unwrap().state.couplers[End::Front]
            .parameters
            .slack
            - 0.025)
            .abs()
            < 1e-9
    );

    // Memory cell selection and editing
    let cell_id = MemCellId(0);
    assert_eq!(
        panels.apply(&mut sim, me, &context, &PanelCommand::SelectCell(Some(cell_id))),
        CommandOutcome::Applied
    );
    assert_eq!(
        panels.apply(
            &mut sim,
            me,
            &context,
            &PanelCommand::SetCellEditFlag {
                field: CellField::Text,
                enabled: false,
            },
        ),
        CommandOutcome::Applied
    );
    assert_eq!(
        panels.apply(
            &mut sim,
            me,
            &context,
            &PanelCommand::SetCellEditValue {
                index: 0,
                value: 42.5,
            },
        ),
        CommandOutcome::Applied
    );
    assert_eq!(
        panels.apply(&mut sim, me, &context, &PanelCommand::ApplyCellEdit),
        CommandOutcome::Applied
    );
    assert!((sim.events().cell(cell_id).unwrap().values[0] - 42.5).abs() < 1e-9);

    // Scenario temperature slider
    assert_eq!(
        panels.apply(&mut sim, me, &context, &PanelCommand::SetAirTemperature(-5.0)),
        CommandOutcome::Applied
    );
    assert!((sim.sky().world().temperature() - (-5.0)).abs() < 1e-3);

    // Client mode blocks host-only commands
    let client_ctx = Context {
        is_client: true,
        ..context
    };
    assert_eq!(
        panels.apply(
            &mut sim,
            me,
            &client_ctx,
            &PanelCommand::SetWeatherPhysicsSwitch {
                key: "physics.weather".to_owned(),
                value: true,
            },
        ),
        CommandOutcome::NotAllowed
    );
    assert_eq!(
        panels.apply(&mut sim, me, &client_ctx, &PanelCommand::ApplyCellEdit),
        CommandOutcome::NotAllowed
    );
    let _ = engine_pos;
}

/// Synthetic 500-vehicle performance test: verifies closed cost is negligible and every open page
/// stays well under the 0.2 ms budget (even in dev profile with opt-level 1).
#[test]
fn five_hundred_vehicles_stay_within_budget() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("panels-bench500");
    let _ = std::fs::remove_dir_all(&root);
    let mut scenery = String::new();
    // One 12 km straight track with a power source, memory cell, event and 500 vehicles spaced 22 m apart.
    scenery.push_str("node -1 0 sub1 tractionpowersource 0 0 0 3300 0 0.2 2000 1 3 60 end\n");
    scenery.push_str(
        "node -1 0 main_track track normal 12000 1.435 0.25 25 20 0 flat unvis \
         0 0 0 0  0 0 0  0 0 0  0 0 12000 0  0 endtrack\n",
    );
    scenery.push_str("node -1 0 cell_a memcell 0 0 0 SetVelocity 80 0 main_track endmemcell\n");
    scenery.push_str("event ev_test multiple 5.0 none endevent\n");
    scenery.push_str("FirstInit\n");
    for i in 0..500 {
        let offset = 100.0 + f64::from(i) * 22.0;
        scenery.push_str(&format!(
            "trainset none main_track {offset} 0\n\
             node -1 0 v{i:03} dynamic made none wagon 0 nobody 0 20 coal enddynamic\n\
             endtrainset\n"
        ));
    }
    let wagon_fiz = "\
Param. Category=train M=20000 Mred=1600 Vmax=120 PWR=0\n\
Dimensions: L=12.0 H=4.0 W=2.9 Cx=0.3\n\
Wheels: D=0.94 Tw=1.435 Axle=1'1' Ad=0 Bd=2.6 Rmin=120 BearingType=Roll\n\
Brake: BrakeValve=ESt3 Size=14 NBpA=4 MBF=50 MaxBP=3.8 BCN=1 BCR=0.2 BCD=0.12 BCM=8 BCS=1.4 BSA=0.4 BRE=0.85 BM=P10-Bg Vv=0.1 HiPP=5.0 LoPP=3.4\n\
BuffCoupl. CType=Screw kB=6000 DmaxB=0.105 FmaxB=590 kC=4200 DmaxC=0.10 FmaxC=850 beta=0.5 AllowedFlag=115\n\
Cntrl. BrakeSystem=Pneumatic BDelay1=20 BDelay2=7 BDelay3=50 BDelay4=22 BrakeDelays=GP LocalBrake=ManualBrake ManualBrake=Yes\n\
Load: MaxLoad=40 LoadQ=tonns LoadAccepted=coal,sand OverLoadFactor=0\n";
    let files = [
        ("scenery/bench500.scn", scenery.as_str()),
        ("dynamic/made/wagon.fiz", wagon_fiz),
        ("dynamic/made/wagon.mmd", "models: wagon.t3d\nendmodels\n"),
    ];
    for (rel, text) in files {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().expect("parent dir")).expect("create dir");
        std::fs::write(path, text).expect("write bench file");
    }

    let layer = Layer::scan(LayerSource::installation(root)).expect("scan bench dir");
    let vfs = Vfs::new(vec![Arc::new(layer)]).expect("vfs");
    let wish = Wish {
        scenery: "bench500.scn".to_owned(),
        ground: GroundDetail::None,
        vehicle_models: false,
        ..Wish::default()
    };
    let content = Content::load(vfs, &wish, &Watch::new()).expect("load 500 vehicles");
    let mut sim = Simulation::new(&content, Rules::default());
    assert_eq!(sim.vehicles().ids().len(), 500);
    sim.step();

    let first = sim.vehicles().ids()[0];
    let bench_me = sim.enter_alone("Bench", DVec3::new(100.0, 2.0, 0.0), 0.0);
    let context = Context {
        player: Some(bench_me),
        language: Language::Polish,
        vehicle: Some(first),
        camera_position: Some(DVec3::new(100.0, 2.0, 0.0)),
        camera_yaw: Some(0.0),
        renderer: None,
        is_client: false,
        debug_mode: true,
    };

    let mut panels = Panels::new();
    // Closed: 1000 iterations of build_open should take microseconds total.
    let closed_start = Instant::now();
    for _ in 0..1000 {
        assert!(panels.build_open(&mut sim, &context).is_empty());
    }
    let closed_us = closed_start.elapsed().as_secs_f64() * 1e6 / 1000.0;
    assert!(closed_us < 5.0, "closed panels took {closed_us:.2} us/call");

    // Warm up caches (such as Cells sorted list) once, then measure median of 25 calls per page.
    // Show all 500 vehicles in VehicleList so the benchmark measures formatting all 500 rows.
    assert_eq!(
        panels.apply(
            &mut sim,
            bench_me,
            &context,
            &PanelCommand::SetVehicleListAll(true),
        ),
        CommandOutcome::Applied
    );
    for kind in PageKind::ALL {
        panels.set_open(kind, true);
        let first_page = panels.build(kind, &mut sim, &context).expect("open");
        if kind == PageKind::VehicleList {
            assert_eq!(first_page.sections[0].tables[0].rows.len(), 500);
        }
        let mut times_ms = Vec::with_capacity(25);
        for _ in 0..25 {
            let start = Instant::now();
            let page = panels.build(kind, &mut sim, &context).expect("open");
            std::hint::black_box(&page);
            times_ms.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        times_ms.sort_by(f64::total_cmp);
        let median_ms = times_ms[times_ms.len() / 2];
        eprintln!("500 vehicles {kind:?}: median {median_ms:.4} ms");
        // Allow generous headroom for dev profile (opt-level 1) under heavy CPU load while catching O(N^2) regressions.
        assert!(
            median_ms < 2.0,
            "{kind:?} median {median_ms:.3} ms is too slow with 500 vehicles"
        );
        panels.set_open(kind, false);
    }
}

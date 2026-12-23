// TMP: not kept
use std::path::Path;
use super::reference::{COLUMNS, as_drawn, flag, single};
use rsz_core::{End, VehicleId};
use rsz_physics::CommandResult;
use rsz_physics::rig::Rig;
use rsz_physics::Vehicle;
use rsz_vehicle_def::fiz::Couplings;
use crate::support::folder;
use crate::support::replay::Column;

pub fn op(rig: &mut Rig, id: VehicleId, what: &str, w: &[&str]) -> Option<CommandResult> {
    use rsz_physics::VehicleCommand as C;
    let n = |i: usize| crate::support::scenario::number(w[i]);
    Some(match what {
        "RunCommand" => {
            let (command, argument) = rsz_physics::commands::wire::parse_wire_command(w[0]).unwrap_or((rsz_physics::commands::WireCommand::Unknown, String::new()));
            Ok(rig.fleet.with_turn(id, |t| rsz_physics::commands::run::run_command(t, command, n(1), n(2), Couplings::CONTROL, &argument)).unwrap())
        }
        "PutCommand" => { let _ = rig.fleet.command(id, C::PutCommand { text: w[0].to_owned(), value1: n(1), value2: n(2), location: glam::DVec3::new(0.0, 0.0, rig.position(id)) }); return None; }
        "ChangeDoorPermitPreset" => rig.fleet.command(id, C::ChangeDoorPermitPreset { change: n(0) as i32, scope: rsz_physics::types::Scope::Consist }),
        "ChangeDoorControlMode" => rig.fleet.command(id, C::ChangeDoorControlMode { on: n(0) != 0.0, scope: rsz_physics::types::Scope::Consist }),
        "CurrentSwitch" => rig.fleet.command(id, C::CurrentSwitch { on: n(0) != 0.0 }),
        "CabActivisationAuto" => rig.fleet.command(id, C::CabActivisationAuto { enforce: n(0) != 0.0 }),
        "CabDeactivisationAuto" => rig.fleet.command(id, C::CabDeactivisationAuto { enforce: n(0) != 0.0 }),
        _ => return crate::support::operations::operate(rig, id, what, w),
    })
}

fn all() -> Vec<Column> {
    let mut a = COLUMNS.to_vec();
    a.extend_from_slice(MORE);
    a
}
const MORE: &[Column] = &[
    ("eimicReal", |v| v.state.controllers.integrated.effective),
    ("TUHEX_StageActual", |v| f64::from(v.state.traction.tuhex.stage)),
    ("TUHEX_Active", |v| flag(v.state.traction.tuhex.active)),
    ("brakes.electrodynamic.emuWorking", |v| flag(v.state.air.brakes.electrodynamic.unit_works)),
    ("WaterPump.breaker", |v| flag(v.state.diesel.water_pump_breaker)),
    ("WaterPump.is_enabled", |v| flag(v.state.diesel.water_pump.enabled)),
    ("WaterPump.is_disabled", |v| flag(v.state.diesel.water_pump.disabled)),
    ("WaterHeater.breaker", |v| flag(v.state.diesel.water_heater.breaker)),
    ("WaterHeater.is_enabled", |v| flag(v.state.diesel.water_heater.enabled)),
    ("FuelPump.is_enabled", |v| flag(v.state.diesel.fuel_pump.enabled)),
    ("FuelPump.is_disabled", |v| flag(v.state.diesel.fuel_pump.disabled)),
    ("OilPump.is_enabled", |v| flag(v.state.diesel.oil_pump.enabled)),
    ("OilPump.is_disabled", |v| flag(v.state.diesel.oil_pump.disabled)),
    ("CompartmentLights.is_disabled", |v| flag(v.state.electrics.lights.compartments.disabled)),
    ("air.compressor.listPosition", |v| f64::from(v.state.air.supply.compressor.preset)),
    ("lineBreaker.closed", |v| flag(v.state.traction.main.line_breaker.closed)),
    ("autoRelayFlag", |v| flag(v.state.controllers.auto_relay)),
    ("Doors.remote_only", |v| flag(v.state.doors.remote_only)),
    ("converter.allow", |v| flag(v.state.electrics.converter.allowed)),
    ("pantographAir.valve.is_enabled", |v| flag(v.state.electrics.pantograph_air.valve.enabled)),
    ("pantographAir.valve.is_disabled", |v| flag(v.state.electrics.pantograph_air.valve.disabled)),
    ("pantographs.0.valve.is_enabled", |v| flag(v.state.electrics.pantographs[End::Front].valve.enabled)),
    ("pantographs.0.valve.is_disabled", |v| flag(v.state.electrics.pantographs[End::Front].valve.disabled)),
    ("MotorBlowers.0.is_enabled", |v| flag(v.state.traction.blowers[End::Front].enabled)),
    ("MotorBlowers.0.is_disabled", |v| flag(v.state.traction.blowers[End::Front].disabled)),
    ("pantographs.1.valve.is_enabled", |v| flag(v.state.electrics.pantographs[End::Rear].valve.enabled)),
    ("pantographs.1.valve.is_disabled", |v| flag(v.state.electrics.pantographs[End::Rear].valve.disabled)),
    ("MotorBlowers.1.is_enabled", |v| flag(v.state.traction.blowers[End::Rear].enabled)),
    ("MotorBlowers.1.is_disabled", |v| flag(v.state.traction.blowers[End::Rear].disabled)),
    ("motorOverloadRelayHighThreshold", |v| flag(v.state.traction.high_overload_threshold)),
    ("imin", |v| f64::from(v.state.traction.min_current)),
    ("imax", |v| f64::from(v.state.traction.max_current)),
    ("loadAmount", |v| single(v.state.load.amount)),
    ("loadStatus", |v| f64::from(v.state.load.exchange.0)),
    ("brakes.delaySetting", |v| f64::from(v.state.air.brakes.delay_setting.bits())),
    ("brakes.distributor.BrakeStatus", |v| f64::from(v.state.air.brakes.distributor.base().status.bits())),
    ("SpeedCtrlUnit.IsActive", |v| flag(v.state.controllers.speed_control.active)),
    ("SpeedCtrlUnit.Start", |v| flag(v.state.controllers.speed_control.starting)),
    ("SpeedCtrlUnit.ManualStateOverride", |v| flag(v.state.controllers.speed_control.manual_override)),
    ("SpeedCtrlUnit.Standby", |v| flag(v.state.controllers.speed_control.standby)),
    ("SpeedCtrlUnit.Parking", |v| flag(v.state.controllers.speed_control.parking)),
    ("SpeedCtrlUnit.DesiredVelocity", |v| v.state.controllers.speed_control.desired_speed),
    ("SpeedCtrlUnit.DesiredPower", |v| v.state.controllers.speed_control.desired_power),
    ("SpeedCtrlValue", |v| v.state.controllers.speed_control.speed),
    ("lineContactors.closed", |v| flag(v.state.traction.main.contactors.closed)),
];

#[test]
#[ignore]
fn tmp_all() {
    let installation = folder("RSZ_MASZYNA_DIR").unwrap();
    let results = folder("RSZ_REF_PHYSICS").unwrap();
    let name = std::env::var("S").unwrap();
    let path = results.join(format!("{name}.txt"));
    let mut scenario = crate::support::scenario::Scenario::read(&path);
    let (mut rig, names) = scenario.rig(&installation);
    let text = std::fs::read_to_string(results.join(format!("{name}.csv"))).unwrap();
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().unwrap().split(',').collect();
    let rows: Vec<Vec<&str>> = lines.map(|l| l.split(',').collect::<Vec<_>>()).collect();
    for row in rows.iter().take(names.len()) {
        let v = names.iter().find(|n| n.0 == row[2]).unwrap().1;
        as_drawn(rig.vehicle_mut(v), &|c| row[header.iter().position(|h| *h == c)?].parse().ok());
    }
    let ops = std::fs::read_to_string(results.join(format!("{name}.ops.csv"))).unwrap();
    let ops: Vec<Vec<&str>> = ops.lines().skip(1 + scenario.done_before()).map(|l| l.split(',').collect()).collect();
    let columns: Vec<(Column, usize)> = all().into_iter().filter_map(|c| header.iter().position(|h| *h == c.0).map(|at| (c, at))).collect();
    println!("{} columns", columns.len());
    let mut wrong = std::collections::BTreeSet::new();
    let mut shown = 0;
    let mut at = 0;
    let mut row = 0;
    let mut last = std::collections::HashMap::new();
    let limit: usize = std::env::var("N").map_or(80, |n| n.parse().unwrap());
    let skip = std::env::var("X").unwrap_or_default();
    while row < rows.len() {
        let frame: u64 = rows[row][0].parse().unwrap();
        while row < rows.len() && rows[row][0].parse() == Ok(frame) {
            let r = &rows[row];
            row += 1;
            let id = names.iter().find(|n| n.0 == r[2]).unwrap().1;
            for ((c, value), i) in &columns {
                if skip.split(',').any(|s| s == *c) { continue; }
                let Ok(theirs) = r[*i].parse::<f64>() else { continue };
                let ours = value(rig.fleet.vehicle(id).unwrap());
                let ok = (ours - theirs).abs() <= 1e-6 * theirs.abs().max(1.0);
                if !ok && wrong.insert((r[2].to_owned(), *c)) && shown < limit {
                    shown += 1;
                    println!("DIFF {} {} {c}: {theirs} ours {ours} after {:?}", r[1], r[2], last.get(r[2]));
                }
            }
        }
        while at < ops.len() && ops[at][0].parse() == Ok(frame) {
            let o = &ops[at];
            at += 1;
            let words: Vec<&str> = o[4].split_whitespace().collect();
            if o[3] == "set" {
                let words: Vec<String> = words.iter().map(|w| (*w).to_owned()).collect();
                scenario.change(&mut rig, o[2], &words);
                continue;
            }
            let Some(v) = names.iter().find(|n| n.0 == o[2]) else { continue };
            let r = op(&mut rig, v.1, o[3], &words);
            last.insert(o[2].to_owned(), format!("{} {}", o[3], o[4]));
            if let Some(r) = r && !o[5].is_empty() && r != Ok(o[5] == "1") && shown < limit {
                shown += 1;
                println!("RESULT {} {} {} {} -> {} ours {r:?}", o[1], o[2], o[3], o[4], o[5]);
            }
        }
        rig.step(scenario.frame);
    }
    println!("{} wrong; {:?}", wrong.len(), rig.fleet.take_unported());
}
// TMP
#[test]
#[ignore]
fn tmp_values() {
    let installation = folder("RSZ_MASZYNA_DIR").unwrap();
    let results = folder("RSZ_REF_PHYSICS").unwrap();
    let name = std::env::var("S").unwrap();
    let who = std::env::var("W").unwrap();
    let want = std::env::var("C").unwrap();
    let from: f64 = std::env::var("F").unwrap().parse().unwrap();
    let to: f64 = std::env::var("T").unwrap().parse().unwrap();
    let mut scenario = crate::support::scenario::Scenario::read(&{ let p = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/reference/{name}.txt")); if p.exists() { p } else { results.join(format!("{name}.txt")) } });
    let (mut rig, names) = scenario.rig(&installation);
    let text = std::fs::read_to_string(results.join(format!("{name}.csv"))).unwrap();
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().unwrap().split(',').collect();
    let id = names.iter().find(|n| n.0 == who).unwrap().1;
    let rows: Vec<Vec<&str>> = lines.map(|l| l.split(',').collect::<Vec<_>>()).collect();
    for row in rows.iter().take(names.len()) {
        let v = names.iter().find(|n| n.0 == row[2]).unwrap().1;
        as_drawn(rig.vehicle_mut(v), &|c| row[header.iter().position(|h| *h == c)?].parse().ok());
    }
    let ops = std::fs::read_to_string(results.join(format!("{name}.ops.csv"))).unwrap();
    let ops: Vec<Vec<&str>> = ops.lines().skip(1 + scenario.done_before()).map(|l| l.split(',').collect()).collect();
    let mut at = 0;
    for frame in 0..=((to / scenario.frame.total()) as u64) {
        for row in rows.iter().filter(|r| r[0].parse() == Ok(frame) && r[2] == who) {
            let t: f64 = row[1].parse().unwrap();
            if t < from { continue; }
            print!("{t:.2}");
            for c in want.split(',') {
                let theirs = row[header.iter().position(|h| *h == c).unwrap()];
                let ours = all().iter().find(|x| x.0 == c).map(|x| (x.1)(rig.fleet.vehicle(id).unwrap()));
                print!("  {c} {theirs} / {}", ours.unwrap_or(f64::NAN));
            }
            println!();
        }
        while at < ops.len() && ops[at][0].parse() == Ok(frame) {
            let o = &ops[at];
            at += 1;
            let words: Vec<&str> = o[4].split_whitespace().collect();
            if o[3] == "set" {
                let words: Vec<String> = words.iter().map(|w| (*w).to_owned()).collect();
                scenario.change(&mut rig, o[2], &words);
                continue;
            }
            let Some(v) = names.iter().find(|n| n.0 == o[2]) else { continue };
            let r = op(&mut rig, v.1, o[3], &words);
            if o[2] == who { println!("{} {} {} -> {} / {r:?}", o[1], o[3], o[4], o[5]); }
        }
        rig.step(scenario.frame);
    }
    println!("{:?}", rig.fleet.take_unported());
    if std::env::var("D").is_ok() { println!("{:#?}", rig.state(id)); }
}

mod support;
use std::path::PathBuf;
use rsz_vehicle_def::fiz::Couplings;
use support::*;
#[test]
fn dbg() {
    for path in ["pkp/en57akm_2013_v1/akm_2013_ra_duze_okna","pkp/en57_v1/6bsii","pkp/dr2_v1/dr2","pkp/6dg_v1/6dg-s","pkp/en57akl_v1/akl_s"] {
        let disk = Disk(PathBuf::from("D:/SteamLibrary/steamapps/common/MaSzyna"));
        let def = vehicle(&disk, path).unwrap();
        let kit = kit(&disk, &def, &mut Models::new());
        let d = rsz_physics::VehicleDefinition::new(def.type_name, def.fiz).unwrap();
        let mut trip = Trip::new(&[d], kit, Couplings(255), 3300.0);
        println!("SUMMARY == {path}"); let _ = trip.cab.advise(rsz_cab::guide::Goal::Moving, &mut trip.rig.fleet);
        trip.follow(rsz_cab::guide::Goal::Moving, 100.0, |t, _| t.speed() > 5.0);
        let s = trip.rig.state(trip.vehicles[0]);
        let t = &s.traction;
        print!("{}", trip.story());
        println!("    0.0 {:?}", s.controllers); println!("    0.0 {:?} cab {:?} starts {:?}", s.electrics.low_voltage, s.cab.active, trip.rig.fleet.vehicle(trip.vehicles[0]).unwrap().definition().fiz.control.starts); println!("    0.0 V {} obst {:?} ", trip.rig.fleet.vehicle(trip.vehicles[0]).unwrap().definition().fiz.power.battery_voltage, trip.cab.kit().cabs.middle.is_some());
        println!("    0.0 {:?} lock {:?} chain {} spring {:?} pc {} max {}", t.main, s.air.brakes.pipe_lock, s.air.brakes.alarm_chain, s.air.brakes.spring, s.air.brakes.emergency_valve.open, t.main_voltage_dbg());
        println!("    0.0 ind {:?}", t.induction.as_ref().map(|m| &m.state));
        println!("    0.0 sec {:?}", s.security.protection.security);
        println!("    0.0 diesel {:?} {:?}", s.diesel.engine, s.diesel.guard);
        println!("    0.0 faults {:?} dmg {:?} rev {} doors {:?} blowers {:?}", s.body.faults, s.body.damage, t.revolutions, s.doors.locked, t.blowers);
    }
}
trait Dbg { fn main_voltage_dbg(&self) -> f64; }
impl Dbg for rsz_physics::traction::state::TractionState { fn main_voltage_dbg(&self) -> f64 { self.engine_voltage } }

mod support;
use std::path::PathBuf;
use rsz_vehicle_def::fiz::Couplings;
use support::*;
#[test]
fn dbg() {
    for path in ["pkp/elf_v1/21we-a","pkp/21xm_v1/214m","pkp/dl2_v2/dl2","pkp/en57al_v1/al-alc_s"] {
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
        println!("    0.0 {:?}", s.controllers);
        println!("    0.0 {:?} lock {:?} chain {} spring {:?} pc {} max {}", t.main, s.air.brakes.pipe_lock, s.air.brakes.alarm_chain, s.air.brakes.spring, s.air.brakes.emergency_valve.open, t.main_voltage_dbg());
        println!("    0.0 ind {:?}", t.induction.as_ref().map(|m| &m.state));
        println!("    0.0 sec {:?}", s.security.protection.security);
        println!("    0.0 diesel {:?} {:?}", s.diesel.engine, s.diesel.guard);
        println!("    0.0 faults {:?} dmg {:?} rev {} doors {:?} blowers {:?}", s.body.faults, s.body.damage, t.revolutions, s.doors.locked, t.blowers);
    }
}
trait Dbg { fn main_voltage_dbg(&self) -> f64; }
impl Dbg for rsz_physics::traction::state::TractionState { fn main_voltage_dbg(&self) -> f64 { self.engine_voltage } }

// SPDX-License-Identifier: MPL-2.0
//! Every vehicle definition of a real installation: it becomes a vehicle, is put down as by the original, and is stepped.

mod support;

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use rayon::prelude::*;
use rsz_core::{End, VehicleId};
use rsz_physics::rig::Rig;
use rsz_physics::settings::CouplerModel;
use rsz_physics::vehicle::Individual;
use rsz_physics::{FrameTime, Placement, Settings, Vehicle, VehicleDefinition};
use support::replay::Column;
use support::{all_definitions, definition, folder};

/// What a vehicle put down has, by the names of the original.
const SET_UP: &[Column] = &[
    ("totalMass", |v| v.state.body.mass.total),
    ("TotalMassxg", |v| v.state.body.mass.weight),
    ("FrictConst1", |v| v.state.body.mass.friction_square),
    ("FrictConst2s", |v| v.state.body.mass.friction_standing),
    ("FrictConst2d", |v| v.state.body.mass.friction_moving),
    ("dragConst", |v| v.state.body.mass.drag),
    ("Sand", |v| v.state.body.sand.amount),
    ("SandDoseAutoAllow", |v| flag(v.state.body.sand.automatic_allowed)),
    ("mainCtrlPos", |v| f64::from(v.state.controllers.main)),
    ("scndCtrlPos", |v| f64::from(v.state.controllers.second)),
    ("autoRelayFlag", |v| flag(v.state.controllers.auto_relay)),
    ("SpeedCtrlUnit.ManualStateOverride", |v| {
        flag(v.state.controllers.speed_control.manual_override)
    }),
    ("SpeedCtrlUnit.BrakeIntervention", |v| {
        flag(v.state.controllers.speed_control.brake_intervention)
    }),
    ("SpeedCtrlUnit.DesiredPower", |v| {
        v.state.controllers.speed_control.desired_power
    }),
    ("lowVoltage.batteryOn", |v| {
        flag(v.state.electrics.low_voltage.battery_on)
    }),
    ("lowVoltage.batteryVoltage", |v| {
        v.state.electrics.low_voltage.battery_voltage
    }),
    ("pantographAir.volume", |v| {
        v.state.electrics.pantograph_air.volume
    }),
    ("pantographAir.connectedToMainReservoir", |v| {
        flag(v.state.electrics.pantograph_air.connected_to_main)
    }),
    ("lightsPos", |v| f64::from(v.state.electrics.lights.position)),
    ("modernDimmerPosition", |v| {
        f64::from(v.state.electrics.lights.dimmer)
    }),
    ("Genset.fuel_level", |v| v.state.electrics.genset.fuel_level),
    ("air.compressedVolume", |v| v.state.air.supply.compressed_volume),
    ("brakePipe.pressure", |v| v.state.air.brake_pipe.pressure),
    ("brakePipe.reservoir.Cap", |v| {
        v.state.air.brake_pipe.reservoir.capacity()
    }),
    ("brakePipe.reservoir.Vol", |v| {
        v.state.air.brake_pipe.reservoir.volume()
    }),
    ("mainPipe.pressure", |v| v.state.air.main_pipe.pressure),
    ("mainPipe.reservoir.Cap", |v| {
        v.state.air.main_pipe.reservoir.capacity()
    }),
    ("mainPipe.reservoir.Vol", |v| {
        v.state.air.main_pipe.reservoir.volume()
    }),
    ("brakes.controlReservoirPressure", |v| {
        v.state.air.brakes.control_reservoir_pressure
    }),
    ("brakes.equivalentPipePressure", |v| {
        v.state.air.brakes.equivalent_pipe_pressure
    }),
    ("brakes.pipeLimiterPressure", |v| {
        v.state.air.brakes.pipe_limiter_pressure
    }),
    ("brakes.cylinderPressure", |v| {
        v.state.air.brakes.cylinder_pressure
    }),
    ("brakes.delaySetting", |v| {
        f64::from(v.state.air.brakes.delay_setting.bits())
    }),
    ("brakes.operatingMode", |v| {
        f64::from(v.state.air.brakes.operating_mode.bits())
    }),
    ("brakes.loadSetting", |v| {
        f64::from(v.state.air.brakes.load_setting)
    }),
    ("brakes.cylinderPressureRate", |v| {
        v.state.air.brakes.cylinder_pressure_rate
    }),
    ("brakes.reservoirAir", |v| v.state.air.brakes.reservoir_air),
    ("brakes.pipeCylinderPressure", |v| {
        v.state.air.brakes.pipe_cylinder_pressure
    }),
    ("brakes.handlePosition", |v| {
        f64::from(v.state.air.brakes.levers.handle)
    }),
    ("brakes.handlePositionReal", |v| {
        v.state.air.brakes.levers.handle_real
    }),
    ("brakes.handlePositionSmooth", |v| {
        v.state.air.brakes.levers.handle_smooth
    }),
    ("brakes.independentPosition", |v| {
        v.state.air.brakes.levers.independent
    }),
    ("brakes.handBrakePosition", |v| {
        f64::from(v.state.air.brakes.levers.hand_brake)
    }),
    ("brakes.electrodynamic.resistance", |v| {
        v.state.air.brakes.electrodynamic.resistance
    }),
    ("brakes.spring.isReady", |v| flag(v.state.air.brakes.spring.ready)),
    ("brakes.spring.shutOff", |v| {
        flag(!v.state.air.brakes.spring.connected)
    }),
    ("brakes.spring.activate", |v| {
        flag(v.state.air.brakes.spring.activate)
    }),
    ("brakes.spring.cylinder.Cap", |v| {
        v.state.air.brakes.spring.cylinder.capacity()
    }),
    ("brakes.distributor.BrakeCyl.Cap", |v| {
        v.state.air.brakes.distributor.base().cylinder.air.capacity()
    }),
    ("brakes.distributor.BrakeRes.Cap", |v| {
        v.state.air.brakes.distributor.base().auxiliary.capacity()
    }),
    ("brakes.distributor.BrakeRes.Vol", |v| {
        v.state.air.brakes.distributor.base().auxiliary.volume()
    }),
    ("brakes.distributor.ValveRes.Vol", |v| {
        v.state.air.brakes.distributor.base().chamber.volume()
    }),
    ("brakes.distributor.BrakeDelayFlag", |v| {
        f64::from(v.state.air.brakes.distributor.base().delay.bits())
    }),
    ("brakes.distributor.BCA", |v| {
        v.state.air.brakes.distributor.base().piston_area
    }),
    ("brakes.distributor.SizeBR", |v| {
        v.state.air.brakes.distributor.base().auxiliary_size
    }),
    ("brakes.distributor.SizeBC", |v| {
        v.state.air.brakes.distributor.base().cylinder_size
    }),
    ("brakes.distributor.MaxBP", |v| {
        v.state.air.brakes.distributor.base().max_pressure
    }),
    ("Couplers.0.AutomaticCouplingAllowed", |v| {
        flag(v.state.couplers[End::Front].automatic_allowed)
    }),
    ("Couplers.0.physics.buffers.stiffness", |v| {
        v.state.couplers[End::Front].parameters.buffers.stiffness
    }),
    ("Couplers.0.physics.buffers.travel", |v| {
        v.state.couplers[End::Front].parameters.buffers.travel
    }),
    ("Couplers.1.physics.draw_gear.stiffness", |v| {
        v.state.couplers[End::Rear].parameters.draw_gear.stiffness
    }),
    ("Couplers.1.physics.draw_gear.progression", |v| {
        v.state.couplers[End::Rear].parameters.draw_gear.progression
    }),
    ("Couplers.0.physics.link.yield", |v| {
        v.state.couplers[End::Front].parameters.link.yield_force
    }),
    ("Couplers.1.physics.link.ultimate", |v| {
        v.state.couplers[End::Rear].parameters.link.ultimate
    }),
    ("Couplers.0.physics.slack", |v| {
        v.state.couplers[End::Front].parameters.slack
    }),
    ("Couplers.0.physics.damping", |v| {
        v.state.couplers[End::Front].parameters.damping
    }),
    ("Couplers.0.physics.crush_force", |v| {
        v.state.couplers[End::Front].parameters.crush_force
    }),
    ("epFuse", |v| flag(v.state.air.brakes.ep_fuse)),
    ("radioFuse", |v| flag(v.state.cab.radio_fuse)),
    ("AutomaticCabActivation", |v| {
        flag(v.state.cab.automatic_activation)
    }),
    ("physicActivation", |v| flag(v.state.body.awake)),
];

/// A file which is no vehicle but a part of one, included by others: the original loads it as a vehicle without a mass, whose
/// speed isn't a number after a step.
fn no_vehicle(error: &str) -> bool {
    error.contains("Param: M is 0")
}

fn flag(on: bool) -> f64 {
    f64::from(u8::from(on))
}

/// The values the original wrote for a definition.
fn values(path: &Path) -> Option<HashMap<String, f64>> {
    // the names of the files in it aren't always UTF-8
    let text = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&text);
    let value = |line: &str| {
        line.split_once('=')
            .and_then(|(name, value)| Some((name.to_owned(), value.parse().ok()?)))
    };
    Some(text.lines().filter_map(value).collect())
}

/// The dice of the original for this vehicle.
fn drawn(definition: &VehicleDefinition, values: &HashMap<String, f64>) -> Individual {
    let of = |name: &str| values.get(name).copied().unwrap_or_else(|| panic!("no {name}"));
    let brakes = &definition.fiz.brakes;
    let factor = |index: usize| match brakes.delays[index] {
        0.0 => 1.0,
        delay => of(&format!("brakes.config.delays.{index}")) / delay,
    };
    Individual {
        brake_delay_factors: [1.0, factor(1), factor(2), factor(3)],
        pipe_high_pressure: of("brakes.config.pipeHighPressure"),
        pipe_low_pressure: of("brakes.config.pipeLowPressure"),
        lever_ratios: [brakes.cylinders.lever_ratio[1], brakes.cylinders.lever_ratio[2]],
    }
}

/// The columns of a vehicle: the name, our value, the one of the original.
type Compared = Vec<(&'static str, f64, f64)>;

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_definition_is_put_down_as_by_the_original() {
    let (Some(installation), Some(results)) = (folder("RSZ_MASZYNA_DIR"), folder("RSZ_REF_PHYSICS")) else {
        println!("RSZ_MASZYNA_DIR or RSZ_REF_PHYSICS isn't set");
        return;
    };
    let paths = all_definitions(&installation);
    let settings = Settings::default();
    let compared: Vec<Result<Compared, String>> = paths
        .par_iter()
        .map(|path| {
            let definition = definition(&installation, path)?;
            let file = results.join("params").join(format!("{path}.txt"));
            let values = values(&file).ok_or_else(|| format!("{path}: no {}", file.display()))?;
            let place = Placement {
                ready: true,
                ..Placement::default()
            };
            let name = definition.type_name.clone();
            let individual = drawn(&definition, &values);
            let mut vehicle = Vehicle::new(VehicleId(0), name, definition, &place, &settings, 1);
            vehicle.renew(individual, &place, &settings);
            let pair =
                |(name, ours): &Column| values.get(*name).map(|theirs| (*name, ours(&vehicle), *theirs));
            Ok(SET_UP.iter().filter_map(pair).collect())
        })
        .collect();
    let mut errors = Vec::new();
    let mut other: BTreeMap<&str, (usize, String)> = BTreeMap::new();
    let mut seen: BTreeMap<&str, usize> = SET_UP.iter().map(|(name, _)| (*name, 0)).collect();
    let (mut exact, mut near) = (0_usize, 0_usize);
    for (path, result) in paths.iter().zip(compared) {
        match result {
            Err(error) => errors.push(error),
            Ok(values) => {
                for (name, ours, theirs) in values {
                    *seen.entry(name).or_default() += 1;
                    if ours == theirs {
                        exact += 1;
                    } else if (ours - theirs).abs() <= 1e-9 * theirs.abs() {
                        near += 1;
                    } else {
                        let entry = other
                            .entry(name)
                            .or_insert_with(|| (0, format!("{path}: {ours}, not {theirs}")));
                        entry.0 += 1;
                    }
                }
            }
        }
    }
    println!(
        "{} definitions, {} not loaded; {exact} values the same, {near} within 1e-9",
        paths.len(),
        errors.len()
    );
    errors.iter().take(20).for_each(|error| println!("  {error}"));
    let missing: Vec<_> = seen
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(name, _)| *name)
        .collect();
    println!("  not among the values of the original: {missing:?}");
    for (name, (count, first)) in &other {
        println!("  {name}: {count} other values, the first {first}");
    }
    assert!(errors.iter().all(|error| no_vehicle(error)) && other.is_empty() && missing.is_empty());
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_definition_can_be_stepped() {
    let Some(installation) = folder("RSZ_MASZYNA_DIR") else {
        println!("RSZ_MASZYNA_DIR isn't set");
        return;
    };
    let paths = all_definitions(&installation);
    let loaded: Vec<_> = paths
        .par_iter()
        .map(|path| (path, definition(&installation, path)))
        .collect();
    let mut rig = Rig::with(
        Settings {
            couplers: CouplerModel::All,
            ..Settings::default()
        },
        1,
    );
    let (mut errors, mut warnings, mut kinds) = (Vec::new(), Vec::new(), BTreeMap::new());
    for (at, (path, definition)) in loaded.into_iter().enumerate() {
        let definition = match definition {
            Ok(definition) => definition,
            Err(error) => {
                errors.push(error);
                continue;
            }
        };
        warnings.extend(
            definition
                .warnings
                .iter()
                .map(|warning| format!("{path}: {warning}")),
        );
        *kinds.entry(format!("{:?}", definition.engine())).or_insert(0) += 1;
        // half of them roll, the others stand braked; five in a row are near enough to meet
        let place = Placement {
            velocity: if at % 2 == 0 { 8.0 } else { 0.0 },
            ready: at % 2 == 0,
            ..Placement::default()
        };
        rig.add(
            path,
            definition,
            &place,
            if at % 5 == 0 { 300.0 } else { 0.5 },
            at % 3 == 0,
        );
    }
    println!(
        "{} definitions, {} not loaded, {} warnings: {kinds:?}",
        paths.len(),
        errors.len(),
        warnings.len()
    );
    errors
        .iter()
        .chain(&warnings)
        .take(30)
        .for_each(|text| println!("  {text}"));
    let begin = std::time::Instant::now();
    const FRAMES: u32 = 200;
    for _ in 0..FRAMES {
        rig.step(FrameTime::of_steps(2));
    }
    let took = begin.elapsed().as_secs_f64();
    let count = rig.fleet.ids().len();
    println!(
        "  {FRAMES} frames of 2 steps of {count} vehicles in {took:.2} s on {} threads",
        rayon::current_num_threads()
    );
    println!(
        "  asked for and not written yet: {}",
        rig.fleet.take_unported().len()
    );
    for vehicle in rig.fleet.vehicles() {
        let body = &vehicle.state.body;
        let numbers = [
            body.velocity,
            body.acceleration,
            body.distance,
            body.forces.total,
            body.wheels.revolutions,
        ];
        assert!(
            numbers.iter().all(|number| number.is_finite()),
            "{}: {numbers:?}",
            vehicle.name()
        );
        assert!(
            body.velocity.abs() < 30.0,
            "{}: {} m/s",
            vehicle.name(),
            body.velocity
        );
    }
    // a snapshot of all of them, there and back
    let snapshot = rig.fleet.snapshot();
    let bytes = postcard::to_stdvec(&snapshot).unwrap();
    println!(
        "  a snapshot of {} bytes, {} for a vehicle",
        bytes.len(),
        bytes.len() / count.max(1)
    );
    assert!(postcard::from_bytes::<rsz_physics::FleetSnapshot>(&bytes).unwrap() == snapshot);
    assert!(errors.iter().all(|error| no_vehicle(error)) && warnings.is_empty());
}

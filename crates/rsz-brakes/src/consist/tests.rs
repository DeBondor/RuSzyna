// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_consist_braking.cpp, tests/unit/test_elf_controller.cpp
//! The blending against the C++ one, bit for bit, and the cases of its tests.

use super::*;
use crate::friction::FrictionPair;
use crate::original::{Digest, Random};
use proptest::prelude::*;

/// A consist put through random demands. A small program ran the same on the C++ class itself, with a stand-in of the
/// vehicle, and printed the numbers of the tests below.
struct Run {
    random: Random,
    lead: LeadInput,
    units: Vec<UnitInput>,
    blending: ConsistBlending,
    outputs: Vec<UnitOutput>,
    /// The settings of the independent brakes, which a vehicle without a Traxx-like one keeps.
    local_brakes: Vec<f64>,
    /// The steps to the next change.
    wait: u64,
    /// The setting of the controller the program gives for an Elf in its full braking position.
    told_controller: Option<f64>,
}

impl Run {
    /// Whatever is random is drawn in the order of the program.
    fn new(seed: u64) -> Self {
        let mut r = Random(seed);
        let mut units = Vec::new();
        for _ in 0..1 + r.below(8) {
            let friction = [
                FrictionPair::P10,
                FrictionPair::Disc1,
                FrictionPair::Disc2,
                FrictionPair::Fr513,
                FrictionPair::Cosid,
                FrictionPair::Fr510,
            ][r.below(6) as usize];
            let mut unit = UnitInput {
                friction,
                weather_factor: r.range(0.5, 1.0),
                rigging: BrakeRigging {
                    pressure_to_force: r.range(5.0, 40.0),
                    max_pressure: r.range(2.0, 6.0),
                    spring_force: r.range(0.0, 3.0),
                    lever_ratio: r.range(0.5, 8.0),
                    slack_adjuster_force: r.range(0.0, 4.0),
                    cylinder_count: 1 + r.below(8) as u32,
                    efficiency: r.range(0.7, 1.0),
                    axles: 2 + r.below(5) as u32,
                    blocks_per_axle: 1 << r.below(3),
                },
                ed_share: 1.0,
                ..UnitInput::default()
            };
            unit.max_pressure_mass = if r.coin() { 1.0 } else { r.range(3e4, 9e4) };
            unit.empty_mass = r.range(2e4, 8e4);
            unit.rotating_mass = r.range(0.0, 8e3);
            unit.total_mass = unit.empty_mass + r.range(0.0, 2e4);
            unit.traxx_independent_brake = r.below(4) == 0;
            unit.ed_max_force = if r.below(3) == 0 {
                0.0
            } else {
                r.range(50.0, 200.0)
            };
            unit.powered_axles = r.below(5) as u32;
            unit.max_ep_deceleration = r.range(0.1, 2.5);
            let s = &mut unit.settings;
            s.max_speed = r.range(60.0, 160.0);
            s.min_speed = r.range(0.0, 60.0);
            s.reference_speed = r.range(20.0, 120.0);
            s.max_deceleration = r.range(0.8, 1.6);
            s.ep_correction = r.coin();
            s.ep_correction_time = if r.coin() { -1.0 } else { r.range(0.0, 3.0) };
            s.min_ed_demand = if r.coin() { 0.0 } else { r.range(0.0, 0.2) };
            s.ed_force_factor = r.range(0.8, 1.1);
            s.ed_first_delay = if r.coin() { 0.0 } else { r.range(0.0, 1.0) };
            s.ed_next_delay = if r.coin() { 0.0 } else { r.range(0.0, 0.3) };
            units.push(unit);
        }
        let mut lead = LeadInput {
            available_delays: BrakeDelays::from_bits(r.below(16) as u8).expect("four settings"),
            delay: BrakeDelays::from_bits(1 << r.below(4)).expect("one of them"),
            rapid_ratio: r.range(1.0, 1.8),
            handle: if r.below(4) == 0 {
                HandleKind::MHZ_EN57
            } else {
                HandleKind::FV4a
            },
            cylinder_pressure_gain: if r.coin() { 0.0 } else { r.unit() },
            ed_full_speed: r.range(5.0, 50.0),
            ..LeadInput::default()
        };
        lead.holding_brake.deceleration = r.range(0.0, 1.0);
        lead.holding_brake.release_delay = if r.coin() { 0.0 } else { r.range(0.0, 1.0) };
        lead.doors.permit_needed = r.coin();
        lead.spring_brake.replaces_holding = r.coin();
        lead.spring_brake.replaces_holding_with_open_door = r.coin();
        Self {
            random: r,
            lead,
            local_brakes: vec![0.0; units.len()],
            units,
            blending: ConsistBlending::default(),
            outputs: Vec::new(),
            wait: 0,
            told_controller: None,
        }
    }

    fn change(&mut self) {
        let (r, lead) = (&mut self.random, &mut self.lead);
        self.wait = 1 + r.below(60);
        lead.controller = if r.below(3) == 0 { 0.0 } else { r.range(-1.0, 1.0) };
        lead.speed_control = if r.below(3) == 0 { r.range(-1.0, 1.0) } else { 1.0 };
        // such a position asks for the full braking by the controller itself here, and by a figure of its own in the program
        self.told_controller = (r.below(10) == 0).then(|| std::mem::replace(&mut lead.controller, -1.0));
        lead.ai_driving = r.coin();
        self.local_brakes[0] = if r.below(3) == 0 { r.unit() } else { 0.0 };
        for side in 0..2 {
            lead.doors.closed[side] = r.below(6) != 0;
            lead.doors.permitted[side] = r.below(6) == 0;
        }
        lead.spring_brake.active = r.below(5) == 0;
        lead.electrodynamic_pressure = if r.below(3) == 0 { r.range(0.0, 3.0) } else { 0.0 };
        lead.cylinder_pressure = r.range(0.0, 0.5);
        lead.handle_in_emergency = r.below(8) == 0;
        lead.emergency_valve_flow = if r.below(10) == 0 { 1.0 } else { 0.0 };
        lead.force_share_control = r.below(5) == 0;
        lead.operating_mode = OperatingModes::from_bits(1 << r.below(4)).expect("a mode");
        lead.ep_fuse = r.below(4) != 0;
        let speed = if r.below(3) == 0 {
            r.range(0.0, 1.5)
        } else {
            r.range(0.0, 130.0)
        };
        for unit in &mut self.units {
            unit.speed = speed;
            unit.drive_ready = r.below(8) != 0;
            unit.drive_force = if r.below(3) == 0 {
                r.range(0.0, 100.0)
            } else if r.coin() {
                0.0
            } else {
                r.range(-150.0, 0.0)
            };
            unit.full_drive_force = r.range(-200.0, 50.0);
        }
    }

    /// A step, with what it sets put back as a vehicle does.
    fn step(&mut self) -> LeadOutput {
        if self.wait == 0 {
            self.change();
        }
        self.wait -= 1;
        self.lead.unit = self.units[0];
        self.lead.local_brake = self.local_brakes[0];
        let output = self
            .blending
            .update(&self.lead, &self.units, 0.01, &mut self.outputs);
        self.lead.shunt_mode = output.shunt_mode;
        self.lead.shunt_mode_allowed = output.shunt_mode_allowed;
        self.lead.holding_brake.release_timer = output.holding_timer;
        self.lead.ed_delay_timer = output.ed_delay_timer;
        for (index, set) in self.outputs.iter().enumerate() {
            self.units[index].ep_correction_timer = set.ep_correction_timer;
            if let Some(local_brake) = set.local_brake {
                self.local_brakes[index] = local_brake;
            }
        }
        output
    }

    /// The figures of the debug screen of the original, in its order.
    fn figures(&self) -> [f64; 8] {
        let f = self.blending.figures();
        [
            f.mass,
            f.max_deceleration,
            f.demand,
            f.max_pneumatic,
            f.max_ed,
            f.ed,
            f.pneumatic_demand,
            f64::from(f.saturated),
        ]
    }
}

/// What the first run gave after a step: the most deceleration, the demand of the ED brake, the figures, and the ED and the
/// EP position of each vehicle.
type Sample = (usize, [f64; 10], [(f64, f64); 3]);

#[rustfmt::skip]
#[allow(clippy::excessive_precision)]
const SAMPLES: [Sample; 3] = [
    (0, [1.536104538914727, 0.0, 217.927404953451, 1.536104538914727, 0.0, 301.56576378962603, 277.90630693430774, 5.6354690870057595, -5.1965132766011699, 0.0], [(0.0, 0.0), (0.0, 0.0), (0.0, 0.0)]),
    (300, [1.536104538914727, 0.0, 217.927404953451, 1.536104538914727, 271.85390457607696, 301.56576378962603, 277.90630693430774, 110.06857198960779, 170.35875184790726, 0.0], [(0.0, 1.2614407358813793), (0.0, 0.62478725661429735), (0.0, 0.34237713590219521)]),
    (599, [1.536104538914727, -81515.06281711912, 217.927404953451, 1.536104538914727, -81.515062817119116, 301.56576378962603, 277.90630693430774, 232.65067350959188, -296.04419873065677, 0.0], [(0.37824044980194227, 0.0), (0.37824044980194227, 0.0), (0.37824044980194227, 0.0)]),
];

#[test]
fn the_blending_gives_the_bits_of_the_original() {
    let mut digest = Digest::default();
    let mut saturated = 0;
    for seed in 0..200 {
        let mut run = Run::new(5000 + seed);
        for step in 0..600 {
            let output = run.step();
            let figures = run.figures();
            let told = run
                .told_controller
                .map(|controller| f64::min(controller, run.lead.speed_control));
            for value in [
                output.max_deceleration,
                told.unwrap_or(output.controller),
                output.consist_power,
                f64::from(u8::from(output.shunt_mode)),
                f64::from(u8::from(output.shunt_mode_allowed)),
                output.holding_timer,
                output.ed_delay_timer,
                run.blending.last_ed_demand(),
            ]
            .into_iter()
            .chain(figures)
            {
                digest.add(value);
            }
            for (set, local_brake) in run.outputs.iter().zip(&run.local_brakes) {
                digest.add(set.ed_position);
                digest.add(set.ep_position);
                digest.add(*local_brake);
                digest.add(set.ep_correction_timer);
            }
            saturated += usize::from(run.blending.figures().saturated > 0);
            if let Some((_, numbers, positions)) = SAMPLES.iter().find(|sample| seed == 0 && sample.0 == step)
            {
                assert_eq!(output.max_deceleration, numbers[0]);
                assert_eq!(run.blending.last_ed_demand(), numbers[1]);
                assert_eq!(figures, numbers[2..], "step {step}");
                let ours: Vec<_> = run
                    .outputs
                    .iter()
                    .map(|set| (set.ed_position, set.ep_position))
                    .collect();
                assert_eq!(ours, positions, "step {step}");
            }
        }
    }
    assert_eq!(digest.0, 0xc116_91b9_f01c_e346);
    assert!(saturated > 1000, "the limits are met in {saturated} steps");
}

/// A car of a made-up unit of three, all alike: 576 kN on its blocks with a friction of 0.15 gives 86.4 kN, a tenth of the
/// pressure goes into the springs, and its mass of 40 t is braked with at most 1 m/s^2.
fn car() -> UnitInput {
    UnitInput {
        rigging: BrakeRigging {
            pressure_to_force: 10.0,
            max_pressure: 4.0,
            spring_force: 2.0,
            lever_ratio: 2.0,
            slack_adjuster_force: 4.0,
            cylinder_count: 8,
            efficiency: 1.0,
            axles: 4,
            blocks_per_axle: 2,
        },
        friction: FrictionPair::Fr510,
        weather_factor: 1.0,
        settings: BlendingSettings {
            max_deceleration: 1.0,
            reference_speed: 60.0,
            ..BlendingSettings::default()
        },
        max_pressure_mass: 48_000.0,
        empty_mass: 36_000.0,
        rotating_mass: 2_000.0,
        total_mass: 40_000.0,
        ed_max_force: 60.0,
        ed_share: 1.0,
        powered_axles: 4,
        max_ep_deceleration: 10.0,
        ..UnitInput::default()
    }
}

/// The unit at a stop with the controller in full braking.
fn braking() -> (LeadInput, Vec<UnitInput>) {
    let lead = LeadInput {
        unit: car(),
        controller: -1.0,
        speed_control: 1.0,
        available_delays: BrakeDelays::P,
        delay: BrakeDelays::P,
        rapid_ratio: 1.5,
        ep_fuse: true,
        holding_brake: HoldingBrake {
            deceleration: 0.6,
            ..HoldingBrake::default()
        },
        ..LeadInput::default()
    };
    (lead, vec![car(); 3])
}

/// A single step from a state at rest.
fn one_step(lead: &LeadInput, units: &[UnitInput]) -> (LeadOutput, Vec<UnitOutput>, BlendingFigures) {
    let mut blending = ConsistBlending::default();
    let mut outputs = Vec::new();
    let output = blending.update(lead, units, 0.01, &mut outputs);
    assert_eq!(outputs.len(), units.len());
    (output, outputs, *blending.figures())
}

#[track_caller]
fn assert_near(value: f64, expected: f64) {
    assert!((value - expected).abs() < 1e-6, "{value} is not {expected}");
}

/// Where the valve stands for a force, N, by hand.
fn position_for(force: f64) -> f64 {
    0.1 + 0.9 * force / 86_400.0
}

#[test]
fn full_braking_demands_the_most_deceleration_of_all_the_mass() {
    let (lead, units) = braking();
    let (output, _, figures) = one_step(&lead, &units);
    assert_eq!(output.max_deceleration, 1.0);
    assert_near(figures.mass, 120.0);
    assert_near(figures.demand, 120.0);
    assert_near(figures.max_pneumatic, 3.0 * 86.4);
    assert_eq!((figures.axles, figures.saturated), (12, 0));
    // a consist which can brake no better: 86.4 kN for the 48 t it is loaded to and 2 t of its rotating parts
    let mut weak = lead;
    weak.unit.settings.max_deceleration = 9.81;
    let (output, _, _) = one_step(&weak, &units);
    assert_near(output.max_deceleration, 86.4 / 50.0);
}

#[test]
fn standing_at_full_braking_every_car_brakes_with_its_ep_brake() {
    let (lead, units) = braking();
    let (output, outputs, _) = one_step(&lead, &units);
    assert!(output.shunt_mode, "the holding brake");
    for output in outputs {
        assert_near(output.ep_position, position_for(40_000.0));
        assert_eq!((output.ed_position, output.local_brake), (0.0, None));
        assert_near(output.ep_correction_timer, 0.01);
    }
}

#[test]
fn moving_with_the_controller_at_neutral_nothing_is_demanded() {
    let (mut lead, mut units) = braking();
    lead.controller = 0.0;
    lead.shunt_mode = true;
    lead.unit.speed = 36.0;
    units.iter_mut().for_each(|unit| unit.speed = 36.0);
    let (output, outputs, figures) = one_step(&lead, &units);
    assert!(!output.shunt_mode);
    assert_eq!(figures.demand, 0.0);
    assert!(outputs.iter().all(|output| output.ep_position == 0.0));
}

/// The positions and the vehicles over their limit with these most decelerations, m/s^2.
fn limited(decelerations: [f64; 3]) -> ([f64; 3], u32) {
    let (lead, mut units) = braking();
    for (unit, deceleration) in units.iter_mut().zip(decelerations) {
        unit.max_ep_deceleration = deceleration;
    }
    let (_, outputs, figures) = one_step(&lead, &units);
    let over = outputs.iter().filter(|output| output.saturated).count();
    assert_eq!(over, figures.saturated as usize);
    (
        std::array::from_fn(|index| outputs[index].ep_position),
        figures.saturated,
    )
}

#[test]
fn the_force_over_what_a_car_takes_goes_to_the_others() {
    let (free, over) = limited([10.0, 10.0, 10.0]);
    assert_eq!(over, 0);
    // the middle one keeps 0.999 of 0.2 m/s^2 of its 40 t
    let (positions, over) = limited([10.0, 0.2, 10.0]);
    assert_eq!(over, 1);
    assert_near(positions[1], position_for(7_992.0));
    assert_near(positions[0], position_for(40_000.0 + 32_008.0 / 2.0));
    assert_eq!(positions[0], positions[2]);
    assert!(positions[0] > free[0]);
}

#[test]
fn the_cars_taking_the_force_of_another_go_no_further_than_they_take() {
    let (positions, over) = limited([1.2, 0.2, 1.2]);
    assert_eq!(over, 3);
    assert_near(positions[0], position_for(47_952.0));
    assert_near(positions[1], position_for(7_992.0));
    assert_near(positions[2], position_for(47_952.0));
    let (positions, over) = limited([0.2, 0.2, 0.2]);
    assert_eq!(over, 3);
    positions
        .iter()
        .for_each(|&position| assert_near(position, position_for(7_992.0)));
}

#[test]
fn the_electrodynamic_brake_comes_first() {
    let (mut lead, mut units) = braking();
    lead.unit.speed = 80.0;
    for unit in &mut units[..2] {
        unit.speed = 80.0;
        unit.drive_ready = true;
    }
    // nothing brakes yet: it is asked for all it can give, 120 kN, the air for the whole 120 kN too
    let (_, outputs, figures) = one_step(&lead, &units);
    assert_near(figures.max_ed, 120.0);
    assert_near(figures.ed_demand, 120.0);
    assert_near(figures.pneumatic_demand, 120.0);
    assert!(outputs.iter().all(|output| output.ed_position == 1.0));
    // with the drives at 50 kN each the air gets the rest
    for unit in &mut units[..2] {
        unit.drive_force = -50.0;
    }
    let (_, outputs, figures) = one_step(&lead, &units);
    assert_near(figures.ed, 100.0);
    assert_near(figures.pneumatic_demand, 20.0);
    assert_near(outputs[2].ep_position, position_for(20_000.0 / 3.0));
    assert_eq!(outputs[2].ep_correction_timer, 0.0);
    // without its fuse, or in the emergency position when the air cuts it off, the air alone
    let mut fuse = lead;
    fuse.ep_fuse = false;
    assert_eq!(one_step(&fuse, &units).2.ed_demand, 0.0);
    let mut emergency = lead;
    emergency.controller = 0.0;
    emergency.handle_in_emergency = true;
    let (_, _, figures) = one_step(&emergency, &units);
    assert_eq!(figures.ed_demand, 0.0);
    assert_near(figures.demand, 120.0);
    emergency.cylinder_pressure_gain = 1.0;
    assert_eq!(one_step(&emergency, &units).2.demand, 0.0);
    // the EN57 handle asks for the MED mode in place of the fuse
    fuse.handle = HandleKind::MHZ_EN57;
    fuse.operating_mode = OperatingModes::MED;
    assert_near(one_step(&fuse, &units).2.ed_demand, 120.0);
}

#[test]
fn the_electrodynamic_brake_grows_with_a_delay() {
    let (mut lead, mut units) = braking();
    lead.unit.speed = 80.0;
    lead.unit.settings.ed_first_delay = 0.5;
    units.iter_mut().for_each(|unit| unit.drive_ready = true);
    let mut blending = ConsistBlending::default();
    let mut outputs = Vec::new();
    let mut steps_to = |lead: &mut LeadInput, controller: f64| {
        lead.controller = controller;
        for step in 1..200 {
            let output = blending.update(lead, &units, 0.01, &mut outputs);
            lead.ed_delay_timer = output.ed_delay_timer;
            if (blending.figures().ed_demand - blending.figures().demand).abs() < 1e-9 {
                return step;
            }
        }
        panic!("never");
    };
    assert_eq!(steps_to(&mut lead, -0.5), 1, "the first time ever at once");
    let grown = steps_to(&mut lead, -1.0);
    assert!((51..=53).contains(&grown), "{grown}");
    assert_eq!(steps_to(&mut lead, -0.3), 1, "less at once");
}

#[test]
fn the_rapid_ratio_and_the_controls_of_the_lead() {
    let (mut lead, units) = braking();
    lead.available_delays = BrakeDelays::P | BrakeDelays::R;
    assert_eq!(one_step(&lead, &units).0.max_deceleration, 1.5);
    lead.delay = BrakeDelays::R;
    assert_eq!(one_step(&lead, &units).0.max_deceleration, 1.0);
    // the lower of the two controls counts
    lead.controller = 0.7;
    lead.speed_control = 0.4;
    let (output, _, _) = one_step(&lead, &units);
    assert_eq!((output.controller, output.consist_power), (0.4, 0.4));
    lead.controller = -1.0;
    let (output, _, figures) = one_step(&lead, &units);
    assert_eq!((output.controller, output.consist_power), (-1.0, 0.0));
    assert_near(figures.demand, 120.0);
    // a drive set by the share of its force takes the braking as its ED position, without the air
    lead.force_share_control = true;
    lead.unit.speed = 50.0;
    let mut driven = units;
    driven[0].drive_ready = true;
    let (_, outputs, figures) = one_step(&lead, &driven);
    assert_eq!((figures.demand, outputs[1].ed_position), (0.0, 1.0));
    assert_eq!(outputs[1].ep_position, 0.0);
}

#[test]
fn a_traxx_like_independent_brake_counts_when_it_is_higher() {
    let (mut lead, mut units) = braking();
    lead.unit.traxx_independent_brake = true;
    lead.local_brake = 0.8;
    units[1].traxx_independent_brake = true;
    let (_, outputs, _) = one_step(&lead, &units);
    assert_near(outputs[0].ep_position, position_for(40_000.0));
    assert_eq!((outputs[1].ep_position, outputs[1].local_brake), (0.8, Some(0.8)));
    lead.ai_driving = true;
    lead.independent_position = 0.3;
    let (_, outputs, _) = one_step(&lead, &units);
    assert_eq!(outputs[1].local_brake, Some(0.0));
    // where the motors have a lever of their own, what the AI asks for goes to the air
    lead.controller = 0.0;
    lead.ed_lever = true;
    let (_, outputs, _) = one_step(&lead, &units);
    assert_eq!((outputs[1].ep_position, outputs[1].local_brake), (0.3, Some(0.3)));
    lead.ai_driving = false;
    let (_, outputs, _) = one_step(&lead, &units);
    assert_eq!(outputs[1].local_brake, Some(0.8));
}

#[test]
fn with_half_of_the_inverters_out_the_others_brake_or_none() {
    let (mut lead, mut units) = braking();
    lead.unit.speed = 80.0;
    for unit in &mut units[..2] {
        unit.speed = 80.0;
        unit.drive_ready = true;
    }
    units[0].ed_share = 0.5;
    assert_near(one_step(&lead, &units).2.max_ed, 90.0);
    units[0].ed_share = 0.0;
    let (_, outputs, figures) = one_step(&lead, &units);
    assert_near(figures.max_ed, 60.0);
    assert_near(figures.ed_demand, 60.0);
    assert!(outputs.iter().all(|output| output.ed_position == 1.0));
}

#[test]
fn the_emergency_position_of_a_controller_brakes_by_the_friction_over_the_service_braking() {
    let (mut lead, mut units) = braking();
    lead.unit.speed = 80.0;
    for unit in &mut units {
        unit.speed = 80.0;
        unit.drive_ready = true;
    }
    let service = one_step(&lead, &units).2;
    lead.controller_in_emergency = true;
    let (_, outputs, figures) = one_step(&lead, &units);
    let (most, weight) = (figures.max_pneumatic, 50_000.0 * 3.0);
    assert!(
        figures.demand > service.demand,
        "{} and {}",
        figures.demand,
        service.demand
    );
    assert_near(figures.demand, most / weight * 40_000.0 * 3.0);
    assert_eq!((figures.ed_demand, outputs[0].ed_position), (0.0, 0.0));
    // with the share of the pressure set the motors stay in it
    lead.cylinder_pressure_gain = 1.0;
    assert!(one_step(&lead, &units).2.ed_demand > 0.0);
}

#[test]
fn the_doors_hold_the_consist() {
    let (mut lead, units) = braking();
    lead.controller = 0.0;
    lead.doors.closed[1] = false;
    let (output, _, figures) = one_step(&lead, &units);
    assert!(output.shunt_mode && !output.shunt_mode_allowed);
    assert_near(figures.demand, 0.6 * 120.0);
    // the same with only a permit, where one is needed
    lead.doors.closed[1] = true;
    lead.doors.permitted[0] = true;
    assert_eq!(one_step(&lead, &units).2.demand, 0.0);
    lead.doors.permit_needed = true;
    assert_near(one_step(&lead, &units).2.demand, 0.6 * 120.0);
    // the spring brake takes it over
    lead.spring_brake.active = true;
    lead.spring_brake.replaces_holding = true;
    assert_eq!(one_step(&lead, &units).2.demand, 0.0);
}

#[test]
fn the_holding_brake_lets_go_at_the_first_demand_without_a_delay() {
    let mut brake = HoldingBrake {
        deceleration: 0.6,
        ..HoldingBrake::default()
    };
    assert!(!brake.release(0.0, 0.01));
    assert!(!brake.release(-0.5, 0.01));
    assert!(brake.release(0.001, 0.01));
    assert!(brake.release(0.01, 0.01));
    assert!(!brake.release(0.0, 0.01), "holds again");
}

#[test]
fn the_holding_brake_waits_for_its_delay() {
    let mut brake = HoldingBrake {
        deceleration: 0.6,
        release_delay: 1.0,
        ..HoldingBrake::default()
    };
    let held = (0..500).take_while(|_| !brake.release(0.01, 0.01)).count();
    assert!(
        (f64::from(held as u32) * 0.01 - 1.0).abs() < 0.015 * 2.0,
        "{held}"
    );
    assert!(!brake.release(0.0, 0.01));
    assert_eq!(brake.release_timer, 0.0);
    assert!(!brake.release(0.01, 0.01));
}

#[test]
fn a_followed_controller() {
    assert_eq!(followed_position(3, 6, 12), 6);
    assert_eq!(followed_position(5, 6, 10), 8); // cut, not rounded
    assert_eq!(followed_position(3, 0, 10), 30);
    assert_eq!(followed_position(i32::MAX, 1, i32::MAX), i32::MAX);
}

#[test]
fn an_empty_consist_and_an_empty_definition_do_no_harm() {
    let (output, _, figures) = one_step(&LeadInput::default(), &[]);
    assert_eq!((output.max_deceleration, figures.demand), (0.0, 0.0));
    // nor does a wagon without brakes behind the others: in the original no force is a number any more
    let (lead, mut units) = braking();
    let (_, _, alone) = one_step(&lead, &units);
    units.push(UnitInput {
        total_mass: 1.0,
        ..UnitInput::default()
    });
    let (_, outputs, figures) = one_step(&lead, &units);
    assert!(alone.demand > 0.0 && figures.demand >= alone.demand);
    assert!(
        outputs
            .iter()
            .all(|output| output.ed_position.is_finite() && output.ep_force.is_finite())
    );
    assert!(outputs[0].ep_position > 0.0);
    // the sums of such a consist are no numbers, as in the original, but nothing of it reaches the valves
    let (_, outputs, _) = one_step(&lead, &[UnitInput::default(); 2]);
    assert!(outputs.iter().all(|output| output.ep_position == 0.0));
}

proptest! {
    #[test]
    fn nothing_of_the_ep_force_is_lost_while_a_car_can_take_it(seed in any::<u64>()) {
        let mut run = Run::new(seed);
        for _ in 0..200 {
            run.step();
            for output in &run.outputs {
                prop_assert!(output.ep_position.is_finite() && output.ep_position >= 0.0);
                prop_assert!(output.ed_position.is_finite() && output.ep_force.is_finite());
            }
            let figures = run.blending.figures();
            let given: f64 = run.outputs.iter().map(|output| f64::from(output.ep_force)).sum();
            if (figures.saturated as usize) < run.outputs.len() {
                let demand = figures.pneumatic_demand * 1000.0;
                prop_assert!((given - demand).abs() <= 1e-4 * demand.abs() + 1.0, "{} of {}", given, demand);
            }
        }
    }
}

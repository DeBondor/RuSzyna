// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/vehicletable.cpp (update_traction), vehicle/dynamic/update.cpp (updateCurrentCollectors, updatePantograph, updatePantographVoltage, updatePantographMotion), vehicle/dynamic/weather.cpp (wire_ice_break)
//! The pantographs and the wires over them. The one at the front feeds the first circuit of the roof, the one at the rear the
//! second; more of them only move.

use rsz_core::glam::DVec3;
use rsz_core::{ByEnd, End, Rng, VehicleId};
use rsz_dynamics::weather;
use rsz_physics::electrics;
use rsz_physics::{Vehicle, VehicleDefinition, VehicleState};
use rsz_scenery::Surroundings as Around;
use rsz_track::{Slide, Wire, Wires};

use super::report::Sign;
use super::vehicle::Contact;
use super::{Surroundings, VehicleWorld, WeatherAround, WorldVehicle};
use crate::animation::pantograph::{Arms, Drive, HEIGHT_FOR_POWER, HORN, Measures};

/// A line which isn't there gives so much of the most voltage of the vehicle.
const FAKE_LINE: f64 = 0.95;
/// The least pressure which raises the pantographs, of a multiple unit and of others \[bar\].
const LEAST_PRESSURE: [f64; 2] = [2.45, 3.45];

/// How often the wires over a train which goes without its forces are looked at \[s\].
const WATCH_INTERVAL: f64 = 1.0;
/// The place along a span at which its voltage is asked then.
const MIDDLE: f64 = 0.5;

/// The end whose switch and whose circuit a pantograph is on.
fn end_of(pantograph: usize) -> End {
    if pantograph & 1 == 0 {
        End::Front
    } else {
        End::Rear
    }
}

/// The pressure which raises the arms \[bar\], where it is enough for them and the valves have their voltage
/// (`pantographArmsDriven`).
fn driving_pressure(definition: &VehicleDefinition, state: &VehicleState) -> Option<f64> {
    let least = LEAST_PRESSURE[usize::from(!definition.is_multiple_unit())];
    let pressure = state.electrics.pantograph_air.pressure;
    (pressure > least && state.electrics.low_voltage.is_available()).then_some(pressure)
}

/// The most voltage of a vehicle \[V\], by the supply system it is set to.
fn most_voltage(body: &Vehicle) -> f64 {
    let definition = body.definition();
    definition
        .supply_system(body.state.traction.supply_system)
        .map_or(definition.fiz.power.engine.max_voltage, |system| {
            system.max_voltage
        })
}

/// What the ice on the wire goes by in a step.
struct Icing<'a> {
    settings: &'a weather::Settings,
    weather: &'a WeatherAround,
    /// The wire is in a tunnel, or the pantograph has none.
    sheltered: bool,
    /// The first pantograph on the wire in the direction of the travel, which scrapes the ice off for those behind it.
    leading: bool,
    /// Of the vehicle \[m/s\].
    speed: f64,
    /// Through the pantograph \[A\].
    current: f64,
    /// The arcs of the ice are to be drawn.
    arcs: bool,
}

/// Whether the ice on the wire keeps the strip off it now (`wire_ice_break`).
fn is_kept_off(contact: &mut Contact, icing: &Icing<'_>, dice: &mut Rng, dt: f64) -> bool {
    let settings = icing.settings;
    if !settings.enabled || !settings.pantographs || icing.sheltered {
        (contact.break_time, contact.arc) = (0.0, 0.0);
        return false;
    }
    if contact.break_time > 0.0 {
        contact.break_time -= dt;
        if contact.break_time <= 0.0 {
            contact.arc = 0.0;
        }
        return true;
    }
    let ice = weather::contact_ice(settings, &icing.weather.wire_ice);
    let rate = weather::break_rate(settings, ice, icing.weather.plaster, icing.speed, icing.leading);
    if rate <= 0.0 || dice.unit() >= rate * dt {
        return false;
    }
    contact.break_time = weather::break_length(settings, ice, dice.unit());
    contact.was_broken = true;
    // a break under a current strikes an arc
    contact.arc = if icing.arcs {
        weather::arc_strength(icing.current) as f32
    } else {
        0.0
    };
    true
}

/// How many pantographs share the current of the vehicle.
fn on_the_wire(arms: &[Arms], contacts: &[Contact], active: ByEnd<bool>, live_wires: bool) -> u32 {
    let touches = |(index, (arms, contact)): &(usize, (&Arms, &Contact))| {
        if live_wires {
            contact.wire.is_some() && active[end_of(*index)] && arms.at_wire()
        } else {
            arms.height >= HEIGHT_FOR_POWER
        }
    };
    arms.iter().zip(contacts).enumerate().filter(touches).count() as u32
}

impl WorldVehicle {
    /// Where the strip of a pantograph slides.
    fn slide(&self, measures: &Measures, height: f64) -> Slide {
        let frame = &self.state.frame;
        Slide {
            base: frame.point(measures.place),
            front: frame.front,
            up: frame.up,
            left: frame.left,
            half_width: measures.half_width,
            horn: HORN,
            height,
        }
    }

    /// Where the strip of a pantograph meets its wire. None with no wire over it (`pantograph_head`).
    pub fn pantograph_head(&self, pantograph: usize) -> Option<DVec3> {
        let measures = self.stock.parts.pantographs.get(pantograph)?;
        self.state.contacts.get(pantograph)?.wire?;
        let arms = self.state.moves.pantographs.get(pantograph)?;
        let frame = &self.state.frame;
        Some(frame.point(measures.place) + frame.up * arms.wire)
    }

    /// Looks for the wires over its raised pantographs (`vehicle_table::update_traction`).
    fn find_wires(
        &mut self,
        active: ByEnd<bool>,
        wires: &Wires,
        sway: &dyn Fn(&Wire, f64) -> DVec3,
        (live, breaking): (bool, bool),
    ) {
        let stock = self.stock.clone();
        for (index, measures) in stock.parts.pantographs.iter().enumerate() {
            let (Some(arms), Some(contact)) = (
                self.state.moves.pantographs.get(index).copied(),
                self.state.contacts.get(index).copied(),
            ) else {
                continue;
            };
            let (mut arms, mut contact) = (arms, contact);
            if active[end_of(index)] {
                let slide = self.slide(measures, arms.height);
                let touch = wires.touch(&slide, contact.wire, breaking, sway);
                contact.wire = touch.wire.map(|(wire, _)| wire);
                match touch.wire {
                    Some((wire, height)) => {
                        arms.wire = height;
                        let place = wires.wire(wire).and_then(|wire| slide.meet(wire));
                        contact.along = place.map_or(contact.along, |place| place.parameter.clamp(0.0, 1.0));
                    }
                    None => {
                        if let Some(height) = measures.height_without_wire(live) {
                            arms.wire = height;
                        }
                    }
                }
                if touch.broken {
                    arms.break_down();
                }
            } else {
                contact.wire = None;
            }
            self.state.moves.pantographs[index] = arms;
            self.state.contacts[index] = contact;
        }
    }
}

impl WorldVehicle {
    /// Whether a pantograph is raised and whole (`pantographUp`).
    fn is_raised(&self, body: &Vehicle, pantograph: usize) -> bool {
        body.state.electrics.pantographs[end_of(pantograph)].active
            && (self.state.moves.pantographs.get(pantograph)).is_some_and(|arms| !arms.is_broken())
    }

    /// Whether it takes its power from a wire with at least one pantograph raised (`wirePowered`).
    pub(super) fn is_wire_powered(&self, body: &Vehicle) -> bool {
        let definition = body.definition();
        definition.has_collectors()
            && !(definition.fiz.power.engine.collector()).is_some_and(|collector| collector.fake_power)
            && !electrics::sources::genset_selected(&body.state)
            && (0..self.stock.parts.pantographs.len()).any(|index| self.is_raised(body, index))
    }
}

impl VehicleWorld {
    /// The voltage of the wires over the raised pantographs of a vehicle which goes without its forces \[V\]: the arms stay where
    /// they were, and a lower wire doesn't break them (`wireVoltage`).
    fn voltage_over(&self, id: VehicleId, around: &mut Surroundings<'_>) -> f64 {
        let (Some(vehicle), Some(body)) = (self.vehicle(id), self.fleet.vehicle(id)) else {
            return 0.0;
        };
        let supply = body.state.electrics.pantograph_circuit.supply_voltage;
        let mut voltage = 0.0_f64;
        for (index, measures) in vehicle.stock.parts.pantographs.iter().enumerate() {
            if !vehicle.is_raised(body, index) {
                continue;
            }
            let mut slide = vehicle.slide(measures, 0.0);
            (slide.half_width, slide.horn) = (slide.half_width + slide.horn, 0.0);
            let over = around.wires.touch(&slide, None, false, around.sway).wire;
            let now = match over {
                Some((wire, _)) => {
                    let by_type = around.supply.as_deref_mut();
                    by_type
                        .and_then(|lines| lines.voltage(wire, MIDDLE, 0.0))
                        .unwrap_or_else(|| around.wires.voltage(wire, supply, 0.0))
                }
                None if !self.settings.live_wires => FAKE_LINE * most_voltage(body),
                None => 0.0,
            };
            voltage = voltage.max(now);
        }
        voltage
    }

    /// Looks now and then whether the wires over a train which goes without its forces have a voltage (`WatchKinematicSupply`,
    /// pull request 657).
    pub(super) fn watch_supply(&mut self, id: VehicleId, around: &mut Surroundings<'_>) {
        let (Some(vehicle), Some(body)) = (self.vehicle(id), self.fleet.vehicle(id)) else {
            return;
        };
        let now = vehicle.state.kinematics;
        if !now.active {
            // its last tick
            return;
        }
        let unwatched = now.unwatched + now.time;
        let looks = now.dead_time.is_none() || unwatched >= WATCH_INTERVAL;
        let dead_time = if !looks {
            now.dead_time
        } else if !vehicle.is_wire_powered(body) {
            None
        } else if self.voltage_over(id, around)
            >= electrics::sources::collector_min_voltage(body.definition(), &body.state)
        {
            Some(0.0)
        } else {
            Some(now.dead_time.unwrap_or(0.0) + unwatched)
        };
        if let Some(vehicle) = self.vehicle_mut(id) {
            let kinematics = &mut vehicle.state.kinematics;
            kinematics.dead_time = dead_time;
            kinematics.unwatched = if looks { 0.0 } else { unwatched };
        }
    }

    /// Looks for the wires over the pantographs of a vehicle which takes its power from them.
    pub(super) fn touch_wires(&mut self, id: VehicleId, wires: &Wires, sway: &dyn Fn(&Wire, f64) -> DVec3) {
        let settings = (self.settings.live_wires, self.settings.wires_break);
        let Some(body) = self
            .fleet
            .vehicle(id)
            .filter(|body| body.definition().has_collectors())
        else {
            return;
        };
        let active = &body.state.electrics.pantographs;
        let active = ByEnd::new(active[End::Front].active, active[End::Rear].active);
        if let Some(vehicle) = self.vehicle_mut(id) {
            let (live, breaking) = settings;
            // back from going without its forces the strips still have the height of a wire far behind, and only reach the one over them in
            // this same frame (`resume_pantographs`): that isn't a wire which tears them off
            let breaking = breaking && !vehicle.state.kinematics.resumed;
            vehicle.find_wires(active, wires, sway, (live, breaking));
        }
    }

    /// The current of a vehicle through its pantographs, the voltage the wires give it for the next frame, and the arms moved by
    /// a step \[s\] (`updateCurrentCollectors`).
    pub(super) fn run_collectors(&mut self, id: VehicleId, around: &mut Surroundings<'_>, dt: f64) {
        let (settings, ice) = (self.settings, self.fleet.settings().weather);
        let Some(Some(vehicle)) = self.vehicles.get_mut(id.index()) else {
            return;
        };
        let stock = vehicle.stock.clone();
        let collector = stock.definition.fiz.power.engine.collector();
        if stock.parts.pantographs.is_empty() && !collector.is_some_and(|collector| collector.fake_power) {
            return;
        }
        let Some(body) = self.fleet.vehicle(id) else {
            return;
        };
        let state = &body.state;
        let most = collector.map_or(0.0, |_| most_voltage(body));
        let circuit = &state.electrics.pantograph_circuit;
        let (supply, mut voltage) = (circuit.supply_voltage, circuit.voltage);
        let pantographs = &state.electrics.pantographs;
        let active = ByEnd::new(pantographs[End::Front].active, pantographs[End::Rear].active);
        let pressure = driving_pressure(&stock.definition, state);
        let speed = state.body.velocity;

        let WorldVehicle { state: world, .. } = &mut **vehicle;
        let tunnel = (world.registered.and_then(|track| around.network.track(track)))
            .is_some_and(|track| track.surroundings == Around::Tunnel);
        let touching = on_the_wire(
            &world.moves.pantographs,
            &world.contacts,
            active,
            settings.live_wires,
        );
        let share = self
            .fleet
            .with_own_turn(id, |turn| {
                electrics::catenary_current(turn) / f64::from(touching.max(1))
            })
            .unwrap_or(0.0);

        let mut signs = Vec::new();
        let mut fitted = ByEnd::new(false, false);
        let parts = stock
            .parts
            .pantographs
            .iter()
            .zip(&mut world.moves.pantographs)
            .zip(&mut world.contacts);
        for (index, ((measures, arms), contact)) in parts.enumerate() {
            let end = end_of(index);
            let feeds = index < 2;
            if arms.is_broken() {
                arms.step(
                    measures,
                    Drive {
                        active: false,
                        pressure: None,
                    },
                    dt,
                );
                if feeds {
                    voltage[end] = 0.0;
                }
                continue;
            }
            let at_wire = arms.at_wire();
            let icing = Icing {
                settings: &ice,
                weather: &around.weather,
                sheltered: tunnel || contact.wire.is_none(),
                leading: touching < 2 || measures.place.z * speed >= 0.0,
                speed,
                current: share,
                arcs: ice.arcs && !settings.wire_arcs,
            };
            let struck = contact.break_time;
            // the ice on the wire breaks the contact of a pantograph touching it now and then
            let kept_off = at_wire && is_kept_off(contact, &icing, &mut world.dice, dt);
            if struck <= 0.0 && contact.break_time > 0.0 && contact.arc > 0.0 {
                signs.push(Sign::Arc(index, contact.arc));
            }
            if feeds {
                fitted[end] = true;
                voltage[end] = match contact.wire {
                    // no wire: it may cheat
                    None if !settings.live_wires => {
                        if arms.height >= HEIGHT_FOR_POWER {
                            FAKE_LINE * most
                        } else {
                            0.0
                        }
                    }
                    Some(wire) if active[end] && at_wire && !kept_off => {
                        let last = voltage[end];
                        // without a load as it comes up to the wire: the supply would break down
                        let current = if last == 0.0 { 0.0 } else { share };
                        let by_type = around.supply.as_deref_mut();
                        let now = by_type
                            .and_then(|lines| lines.voltage(wire, contact.along, current))
                            .unwrap_or_else(|| around.wires.voltage(wire, supply, current));
                        if now > 0.0 {
                            // the contact back after a break of the ice isn't the pantograph coming up to the wire
                            if last == 0.0 && !contact.was_broken {
                                signs.push(Sign::PantographUp(index));
                            }
                            contact.was_broken = false;
                        }
                        now
                    }
                    _ => 0.0,
                };
            }
            if contact.raised && !active[end] {
                signs.push(Sign::PantographDown(index));
            }
            contact.raised = active[end];
            arms.step(
                measures,
                Drive {
                    active: active[end],
                    pressure,
                },
                dt,
            );
        }
        if collector.is_some_and(|collector| collector.fake_power) {
            voltage = ByEnd::new(FAKE_LINE * most, FAKE_LINE * most);
        }
        world.input.pantograph_voltage = voltage;
        self.fleet.with_own_turn(id, |turn| {
            turn.state_mut().electrics.pantograph_circuit.voltage = voltage;
            electrics::count_energy(turn, fitted, touching, dt);
        });
        self.report.signs.extend(signs.into_iter().map(|sign| (id, sign)));
    }

    /// Brings the raised pantographs of a vehicle back to their wires at once: its train went without its forces, and they
    /// kept touching them all the time (`resumePantographs`).
    pub(super) fn resume_pantographs(&mut self, id: VehicleId) {
        let live = self.settings.live_wires;
        let Some(body) = self.fleet.vehicle(id) else {
            return;
        };
        if driving_pressure(body.definition(), &body.state).is_none() {
            return;
        }
        let active = body
            .state
            .electrics
            .pantographs
            .0
            .each_ref()
            .map(|pantograph| pantograph.active);
        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        let stock = vehicle.stock.clone();
        let state = &mut vehicle.state;
        let parts = stock
            .parts
            .pantographs
            .iter()
            .zip(&mut state.moves.pantographs)
            .zip(&state.contacts);
        for (index, ((measures, arms), contact)) in parts.enumerate() {
            if active[end_of(index).index()] && !arms.is_broken() && (contact.wire.is_some() || !live) {
                arms.reach_wire(measures);
            }
        }
    }
}

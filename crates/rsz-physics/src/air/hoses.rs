// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/pneumatics.cpp (GetDVc, GetScndDVc, hose_substeps, hose_trains, exchange_through_hoses, UpdatePipeCouplers), physics/components/hosetrains.h
//! The air which goes through the hoses between the vehicles, along the whole train.
//!
//! It is a phase of its own after all vehicles of a group were stepped. The vehicles of a train go one after another in the
//! order of the list, and each takes the pressure its neighbours have by then: the wave of a brake application goes down the
//! whole train at once in the direction of the list, and against it by one vehicle in each part of a step. How a long train
//! brakes depends on that, so the order is that of the original.

use rsz_brakes::flow::pf;
use rsz_brakes::{PIPE_SECTION, Reservoir};
use rsz_core::{End, VehicleId};
use rsz_vehicle_def::fiz::Couplings;

use super::pipe_section;
use super::state::PipeKind;
use crate::body::sleep;
use crate::fleet::{Turn, place_of};
use crate::types::WakeCause;
use crate::vehicle::Vehicle;

/// The most parts a step is cut into.
const MOST_SUBSTEPS: i32 = 10;
/// A flow whose square is under this is none, and wakes nobody.
const LEAST_FLOW_SQUARED: f64 = 0.000_000_000_000_01;

/// The coupling of the hose of a pipe.
fn hose(kind: PipeKind) -> Couplings {
    match kind {
        PipeKind::Brake => Couplings::BRAKE_HOSE,
        PipeKind::Main => Couplings::MAIN_HOSE,
    }
}

/// The section of a pipe as the air of its hoses has it. The brake pipe gets the narrower the longer the vehicle is.
fn hose_section(vehicle: &Vehicle, kind: PipeKind) -> f64 {
    match kind {
        PipeKind::Brake => {
            let definition = vehicle.definition();
            let section = pipe_section(definition);
            section / (1.0 + 0.015 / section * definition.length())
        }
        PipeKind::Main => PIPE_SECTION * 0.75,
    }
}

/// What a vehicle of the group is joined with by the hoses of a pipe, as places in the group: at the front, at the rear.
type Joined = [Option<usize>; 2];

fn joined(vehicles: &[&mut Vehicle], place: usize, kind: PipeKind) -> Joined {
    let state = &vehicles[place].state;
    End::BOTH.map(|end| {
        let coupler = &state.couplers[end];
        let other = coupler.coupled.filter(|_| coupler.couplings.has(hose(kind)))?;
        place_of(vehicles, place, other.vehicle)
    })
}

/// The parts of a step of `dt` the exchange through the hoses of a vehicle needs, so that in one the air a hose carries stays
/// below what evens out the pipes at its ends. In one part of 0.01 s the pipes of two wagons overshoot each other in turns,
/// and the distributors see a pressure up to 0.28 bar off (`hose_substeps`).
fn hose_substeps(vehicles: &[&mut Vehicle], member: &Member, kind: PipeKind, dt: f64) -> i32 {
    let area = member.section;
    let pipe = vehicles[member.place].state.air.pipe(kind);
    let capacity = pipe.reservoir.capacity();
    let mut substeps = 1;
    for &other in member.joined.iter().flatten() {
        let other = vehicles[other].state.air.pipe(kind);
        // the flow for a bar of difference at small differences, where it is the largest
        let pressure = rsz_brakes::flow::max(pipe.pressure, other.pressure);
        let conductance = pf(pressure, pressure - 0.01, area).abs() / 0.01;
        let other_capacity = other.reservoir.capacity();
        let equalising = capacity * other_capacity / (capacity + other_capacity);
        substeps = substeps.max((dt * conductance / equalising).ceil() as i32);
    }
    substeps.min(MOST_SUBSTEPS)
}

/// The parts of a step of `dt` seconds the exchange through the hoses of this vehicle needs (`PipeCouplersSubsteps`,
/// `ScndPipeCouplersSubsteps`).
pub fn pipe_couplers_substeps(turn: &mut Turn<'_, '_>, kind: PipeKind, dt: f64) -> i32 {
    let id = turn.id();
    let vehicles = &*turn.group_mut();
    vehicles
        .binary_search_by_key(&id, |vehicle| vehicle.id())
        .map_or(1, |place| {
            hose_substeps(vehicles, &Member::new(vehicles, place, kind), kind, dt)
        })
}

/// A vehicle which takes part in the exchange.
#[derive(Clone, Copy)]
struct Member {
    place: usize,
    joined: Joined,
    /// Of its pipe, for the air of its hoses.
    section: f64,
}

impl Member {
    fn new(vehicles: &[&mut Vehicle], place: usize, kind: PipeKind) -> Self {
        Self {
            place,
            joined: joined(vehicles, place, kind),
            section: hose_section(vehicles[place], kind),
        }
    }
}

/// The trains of a pipe: their vehicles one train after another, and where each train ends among them.
struct Trains {
    members: Vec<Member>,
    ends: Vec<usize>,
}

impl Trains {
    fn iter(&self) -> impl Iterator<Item = &[Member]> {
        let starts = std::iter::once(0).chain(self.ends.iter().copied());
        starts
            .zip(&self.ends)
            .filter_map(|(start, &end)| self.members.get(start..end))
    }
}

/// The trains of a pipe: the vehicles of the list which stepped it, those which its hoses join together, each train in the
/// order of the list and the trains in the order of their first vehicles (`hose_trains`, `lay_out_trains`). One which didn't
/// step the pipe, as it sleeps, takes the air it is sent and doesn't pass it on, so it ends a train.
fn trains(vehicles: &[&mut Vehicle], list: &[usize], kind: PipeKind) -> Trains {
    const NONE: usize = usize::MAX;
    // where each vehicle of the group is in the list, with those left out which didn't step the pipe
    let mut listed = vec![NONE; vehicles.len()];
    for (index, &place) in list.iter().enumerate() {
        if vehicles[place].state.air.pipe(kind).couplers_pending {
            listed[place] = index;
        }
    }
    let all: Vec<Member> = list
        .iter()
        .map(|&place| Member::new(vehicles, place, kind))
        .collect();
    // the train of each, and how many each has
    let mut train_of = vec![NONE; list.len()];
    let mut ends: Vec<usize> = Vec::with_capacity(list.len());
    let mut open = Vec::with_capacity(list.len());
    for (first, member) in all.iter().enumerate() {
        if listed[member.place] != first || train_of[first] != NONE {
            continue;
        }
        let train = ends.len();
        ends.push(0);
        train_of[first] = train;
        open.push(first);
        while let Some(index) = open.pop() {
            ends[train] += 1;
            for &place in all[index].joined.iter().flatten() {
                let other = listed[place];
                if other != NONE && train_of[other] == NONE {
                    train_of[other] = train;
                    open.push(other);
                }
            }
        }
    }
    let mut sum = 0;
    for end in &mut ends {
        sum += *end;
        *end = sum;
    }
    // from the last one on, each goes before those of its train which are there already
    let mut free = ends.clone();
    let mut members = all.clone();
    members.truncate(sum);
    for (member, &train) in all.iter().zip(&train_of).rev() {
        if train != NONE {
            free[train] -= 1;
            members[free[train]] = *member;
        }
    }
    Trains { members, ends }
}

/// The pressure of the pipe of a neighbour the flow to it goes by. That of one asleep is of its last step, and with the
/// setting it can take air for long without waking: the flow would carry on past the pressure it comes from, so of one asleep
/// it is the pressure with what has flown in since (`neighbour_pipe_pressure`).
fn neighbour_pressure(neighbour: &Vehicle, kind: PipeKind, threshold: f64) -> f64 {
    let pipe = neighbour.state.air.pipe(kind);
    if threshold <= 0.0 || neighbour.state.body.awake {
        pipe.pressure
    } else {
        pipe.reservoir.pending_pressure()
    }
}

/// Whether air flowing into the pipe of a neighbour wakes it. Every flow does, but with a threshold only one which leaves its
/// pressure that far from the one the air comes from, or has changed it by that much since it fell asleep: a pressure followed
/// in small steps would never reach the valves of a vehicle asleep otherwise (`pipe_wakes`).
fn pipe_wakes(flow: f64, pressure: f64, reservoir: &Reservoir, threshold: f64) -> bool {
    if flow * flow <= LEAST_FLOW_SQUARED {
        return false;
    }
    let pending = reservoir.pending_pressure();
    threshold <= 0.0
        || (pressure - pending).abs() > threshold
        || (pending - reservoir.pressure()).abs() > threshold
}

/// The air the hoses carry in `dt` between the pipe of a vehicle and those of its neighbours: the shares of the neighbours go
/// to them, its own goes back to the caller (`GetDVc`, `GetScndDVc`). The second value has the neighbours it wakes.
fn exchange(
    vehicles: &mut [&mut Vehicle],
    member: &Member,
    kind: PipeKind,
    threshold: f64,
    dt: f64,
) -> (f64, [Option<VehicleId>; 2]) {
    let pressure = vehicles[member.place].state.air.pipe(kind).pressure;
    let section = member.section;
    let mut own_share = [0.0; 2];
    let mut woken = [None; 2];
    for (end, other) in member.joined.iter().enumerate() {
        let Some(other) = *other else { continue };
        let other = &mut *vehicles[other];
        let flow = 0.5 * dt * pf(pressure, neighbour_pressure(other, kind, threshold), section);
        let pipe = other.state.air.pipe_mut(kind);
        pipe.reservoir.flow(-flow);
        own_share[end] = flow;
        if pipe_wakes(flow, pressure, &pipe.reservoir, threshold) {
            woken[end] = Some(other.id());
        }
    }
    if let ([Some(front), Some(rear)], PipeKind::Main) = (member.joined, kind) {
        // a little goes past the vehicle in the middle at once
        let pressure_of = |place: usize| vehicles[place].state.air.main_pipe.pressure;
        let flow = 0.00025 * dt * pf(pressure_of(front), pressure_of(rear), PIPE_SECTION * 0.25);
        vehicles[front].state.air.main_pipe.reservoir.flow(flow);
        vehicles[rear].state.air.main_pipe.reservoir.flow(-flow);
    }
    (own_share[1] + own_share[0], woken)
}

/// The exchange of a train in so many parts of a step, each going through its vehicles one after another
/// (`exchange_train`).
fn exchange_train(turn: &mut Turn<'_, '_>, train: &[Member], kind: PipeKind, substeps: i32, dt: f64) {
    let threshold = turn.settings().pipe_wake;
    let cause = match kind {
        PipeKind::Brake => WakeCause::BrakePipe,
        PipeKind::Main => WakeCause::MainPipe,
    };
    let part = dt / f64::from(substeps);
    for _ in 0..substeps {
        for member in train {
            let vehicles = turn.group_mut();
            // what the neighbours have sent in the meantime
            vehicles[member.place].state.air.pipe_mut(kind).settle();
            let (flow, woken) = exchange(vehicles, member, kind, threshold, part);
            let pipe = vehicles[member.place].state.air.pipe_mut(kind);
            pipe.reservoir.flow(flow);
            pipe.settle();
            for id in woken.into_iter().flatten() {
                turn.on(id, |other| sleep::switch_physics(other, true, cause));
            }
        }
    }
}

/// The exchange through the hoses of a pipe for the vehicles at these places of the group, in their order: each train in as
/// many parts of the step as its vehicle which needs the most of them (`exchange_through_hoses`).
fn exchange_pipe(turn: &mut Turn<'_, '_>, list: &[usize], kind: PipeKind, dt: f64) {
    let vehicles = &*turn.group_mut();
    let trains = trains(vehicles, list, kind);
    // of all trains before the first one changes: they can meet in a vehicle which sleeps
    let substeps: Vec<i32> = trains
        .iter()
        .map(|train| {
            train
                .iter()
                .map(|member| hose_substeps(vehicles, member, kind, dt))
                .fold(1, i32::max)
        })
        .collect();
    for (train, substeps) in trains.iter().zip(substeps) {
        exchange_train(turn, train, kind, substeps, dt);
    }
    let vehicles = turn.group_mut();
    for &place in list {
        vehicles[place].state.air.pipe_mut(kind).couplers_pending = false;
    }
}

/// The air which goes through the hoses of a whole group of coupled vehicles, once a step after all of them were stepped: that
/// of the brake pipe, then that of the main reservoir pipe (`UpdatePipeCouplers`). Called in the turn of the first of them; the
/// vehicles go in the order of their ids.
pub fn exchange_through_hoses(turn: &mut Turn<'_, '_>, dt: f64) {
    let list: Vec<usize> = (0..turn.group_mut().len()).collect();
    exchange_pipe(turn, &list, PipeKind::Brake, dt);
    exchange_pipe(turn, &list, PipeKind::Main, dt);
}

/// [`exchange_through_hoses`] for the vehicles of a list only, and in its order: how the original settles the brakes of a train
/// which was just put down, along the train. Ids which aren't in the group are left out.
pub fn exchange_through_hoses_along(turn: &mut Turn<'_, '_>, line: &[VehicleId], dt: f64) {
    let vehicles = &*turn.group_mut();
    let place = |id: &VehicleId| vehicles.binary_search_by_key(id, |vehicle| vehicle.id()).ok();
    let list: Vec<usize> = line.iter().filter_map(place).collect();
    exchange_pipe(turn, &list, PipeKind::Brake, dt);
    exchange_pipe(turn, &list, PipeKind::Main, dt);
}

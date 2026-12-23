// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/couplers.cpp (Attach, DettachStatus, Dettach, ControlCouplingAllowed, CompatibleCoupling, automatic_coupling), vehicle/dynamic/couplers.cpp (attach_coupler_adapter, remove_coupler_adapter)
//! Joining two vehicles and taking them apart.

use rsz_core::{End, VehicleId, math};
use rsz_dynamics::coupler::CouplerType;
use rsz_vehicle_def::fiz::{Couplings, EngineKind};

use super::state::{Adapter, Coupled};
use super::{TOUCHING, collision_speed, fitted, kind};
use crate::definition::VehicleDefinition;
use crate::event::{CouplerSound, Event, MessageKind};
use crate::fleet::Turn;
use crate::settings::{CollisionModel, Settings};
use crate::types::{CouplingSet, Damage, SAFE_COLLISION_SPEED};
use crate::vehicle::Vehicle;

/// The couplings which are heard as they are joined and taken apart.
const HEARD: Couplings = Couplings::COUPLER
    .with(Couplings::BRAKE_HOSE)
    .with(Couplings::MAIN_HOSE)
    .with(Couplings::CONTROL)
    .with(Couplings::GANGWAY)
    .with(Couplings::HEATING);

/// How far apart the ends of two vehicles are \[m\], by the middles of the vehicles in the plan and their lengths, as if they
/// were balls (`CouplerDist`).
pub fn distance_between(vehicle: &Vehicle, other: &Vehicle, settings: &Settings) -> f64 {
    let apart = other.state.body.location - vehicle.state.body.location;
    // on a curved body the vertical isn't the y of the location, so the distance is taken in all three axes
    let apart = if settings.curved_world {
        apart.length()
    } else {
        math::hypot(apart.x, apart.z)
    };
    apart - 0.5 * (other.definition().length() + vehicle.definition().length())
}

/// How an end is to be joined with another vehicle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joining {
    /// The end of this vehicle.
    pub end: End,
    /// The other vehicle.
    pub other: VehicleId,
    /// The end of it.
    pub other_end: End,
    /// What is joined.
    pub couplings: Couplings,
    /// Whatever the kinds of the couplers and the distance, as a scenery does at its start.
    pub enforce: bool,
    /// The sounds are heard.
    pub audible: bool,
}

/// Joins an end with another vehicle, both of them at once (`Attach`). Returns whether they are joined.
pub fn attach(turn: &mut Turn<'_, '_>, joining: &Joining) -> bool {
    let Joining {
        end,
        other: other_id,
        other_end,
        couplings,
        enforce,
        audible,
    } = *joining;
    let settings = turn.settings();
    let id = turn.id();
    if couplings.is_none() {
        return false;
    }
    let Some((this, other)) = turn.pair(other_id) else {
        return false;
    };
    if !enforce {
        let adapters = [(&*this, end), (&*other, other_end)].map(|(vehicle, end)| {
            vehicle.state.couplers[end]
                .adapter
                .map_or(0.0, |adapter| adapter.length)
        });
        let distance = distance_between(this, other, settings) - (adapters[0] + adapters[1]);
        let kinds = [(&*this, end), (&*other, other_end)]
            .map(|(vehicle, end)| kind(vehicle.definition(), &vehicle.state.couplers[end], end));
        if distance > TOUCHING || kinds[0] == CouplerType::None || kinds[0] != kinds[1] {
            return false;
        }
    }
    // no multiple-unit control between an electric and a diesel locomotive, whoever asks for it
    let compatible = compatible_coupling(
        settings,
        (this.definition(), end),
        (other.definition(), other_end),
        couplings,
    );
    if compatible.is_none() {
        turn.message(
            MessageKind::Information,
            "physics.couplers.no_shared_control",
            &[],
            Some(other_id),
        );
        return false;
    }

    let this_coupler = &mut this.state.couplers[end];
    let other_coupler = &mut other.state.couplers[other_end];
    if this_coupler.couplings.is_none() {
        // a new coupling has its play as set up anew, without the stretch of the one before
        this_coupler.pair.couple();
        other_coupler.pair.couple();
    }
    let change = compatible.difference(this_coupler.couplings);
    this_coupler.coupled = Some(Coupled {
        vehicle: other_id,
        end: other_end,
    });
    this_coupler.couplings = compatible;
    other_coupler.coupled = Some(Coupled { vehicle: id, end });
    other_coupler.couplings = compatible;

    if compatible != couplings {
        turn.message(
            MessageKind::Information,
            "physics.couplers.no_shared_control",
            &[],
            Some(other_id),
        );
    }
    let heard = change.common(HEARD);
    if audible && !heard.is_none() {
        turn.emit(Event::CouplerSound {
            end,
            sound: CouplerSound::Attached(heard),
            loud: false,
        });
    }
    true
}

/// Whether an end can be parted (`DettachStatus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parting {
    /// Nothing is joined there.
    Apart,
    /// It can be.
    Possible,
    /// The coupler is stretched: the buffers have to be pressed together first. The hoses and the rest can be parted.
    Stretched,
}

/// Whether an end can be parted.
pub fn parting(turn: &Turn<'_, '_>, end: End) -> Parting {
    let state = turn.state();
    let coupler = &state.couplers[end];
    if coupler.coupled.is_none() || coupler.couplings.is_none() {
        // also after the coupler broke, when the original still remembers whom it was joined with
        return Parting::Apart;
    }
    if !coupler.couplings.any(Couplings::COUPLER) || state.body.damage.has(Damage::COUPLING) {
        // not by the hook, or the hook is torn off
        return Parting::Possible;
    }
    // with nobody seen there the original has the greatest distance
    let distance = state.neighbours[end]
        .as_ref()
        .map_or(f32::MAX, |neighbour| neighbour.distance);
    let screw = kind(turn.definition(), coupler, end) == CouplerType::Screw;
    // a pair farther apart than the hook reaches is parted already
    if !screw || distance < 0.01 || distance > 0.2 {
        Parting::Possible
    } else {
        Parting::Stretched
    }
}

/// Parts an end from what it is joined with, as far as it can be (`Dettach`). Returns whether nothing joins them any more;
/// false too if it was the coupler which broke.
pub fn detach(turn: &mut Turn<'_, '_>, end: End) -> bool {
    let Some(coupled) = turn.state().couplers[end].coupled else {
        return true;
    };
    let before = turn.state().couplers[end].couplings;
    let parting = parting(turn, end);
    if parting == Parting::Apart {
        return false;
    }
    let left = if parting == Parting::Stretched {
        before.common(Couplings::COUPLER)
    } else {
        Couplings(0)
    };
    let part = |coupler: &mut super::state::CouplerState| {
        coupler.couplings = left;
        if parting != Parting::Stretched {
            coupler.coupled = None;
        }
    };
    part(&mut turn.state_mut().couplers[end]);
    turn.on(coupled.vehicle, |other| {
        part(&mut other.state_mut().couplers[coupled.end])
    });
    let change = before.difference(left);
    if !change.is_none() {
        // the sound of the parting is there even when none of the couplings heard was parted
        let sound = CouplerSound::Detached(change.common(HEARD));
        turn.emit(Event::CouplerSound {
            end,
            sound,
            loud: false,
        });
    }
    parting != Parting::Stretched
}

/// The kind of traction an engine stands for, as far as its multiple-unit control goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Traction {
    None,
    Electric,
    Diesel,
}

fn traction_of(engine: EngineKind) -> Traction {
    match engine {
        EngineKind::ElectricSeriesMotor | EngineKind::ElectricInductionMotor => Traction::Electric,
        EngineKind::DieselEngine | EngineKind::DieselElectric => Traction::Diesel,
        _ => Traction::None,
    }
}

/// Whether two vehicles can share their control (`ControlCouplingAllowed`).
pub fn control_coupling_allowed(
    settings: &Settings,
    (definition, end): (&VehicleDefinition, End),
    (other, other_end): (&VehicleDefinition, End),
) -> bool {
    if !settings.control_coupling_check {
        return true;
    }
    // the same control named on both couplers is the word of the authors of the vehicles that they work together
    let control = &fitted(definition, end).control_type;
    if !control.is_empty() && *control == fitted(other, other_end).control_type {
        return true;
    }
    let (traction, other_traction) = (traction_of(definition.engine()), traction_of(other.engine()));
    traction == Traction::None || other_traction == Traction::None || traction == other_traction
}

/// The couplings without that of the control between vehicles which can't share it (`CompatibleCoupling`). A permanent one is
/// left as it is.
pub fn compatible_coupling(
    settings: &Settings,
    this: (&VehicleDefinition, End),
    other: (&VehicleDefinition, End),
    couplings: Couplings,
) -> Couplings {
    if !couplings.any(Couplings::CONTROL)
        || couplings.any(Couplings::PERMANENT)
        || control_coupling_allowed(settings, this, other)
    {
        return couplings;
    }
    couplings.without(Couplings::CONTROL)
}

/// Couples two vehicles whose automatic couplers touch (`automatic_coupling`), if nothing forbids it and they meet slowly
/// enough.
pub(super) fn automatic_coupling(turn: &mut Turn<'_, '_>, end: End, other_id: VehicleId, other_end: End) {
    let settings = turn.settings();
    let Some(other) = turn.other(other_id) else { return };
    let this = turn.vehicle();
    let (definition, other_definition) = (this.definition(), other.definition());
    let (coupler, other_coupler) = (&this.state.couplers[end], &other.state.couplers[other_end]);
    if kind(definition, coupler, end) != CouplerType::Automatic
        || kind(other_definition, other_coupler, other_end) != CouplerType::Automatic
        || !coupler.couplings.is_none()
        || !coupler.automatic_allowed
        || !other_coupler.automatic_allowed
    {
        return;
    }
    // a coupler torn off by the crush of its end doesn't catch
    if settings.collisions == CollisionModel::Physical && (coupler.broken || other_coupler.broken) {
        return;
    }
    let (made, other_made) = (fitted(definition, end), fitted(other_definition, other_end));
    let mut couplings = made.automatic.common(other_made.automatic);
    if made.control_type != other_made.control_type {
        couplings = couplings.without(Couplings::CONTROL);
    }
    let couplings = compatible_coupling(
        settings,
        (definition, end),
        (other_definition, other_end),
        couplings,
    );

    // too fast for the couplers to catch, the vehicles collide instead
    let safe = !settings.crash_damage
        || collision_speed(&this.state, end, &other.state, other_end) <= SAFE_COLLISION_SPEED;
    let joining = Joining {
        end,
        other: other_id,
        other_end,
        couplings,
        enforce: false,
        audible: true,
    };
    let caught = safe && attach(turn, &joining);
    if caught {
        turn.emit(Event::ConsistChanged { end });
    }
    // coupled, or locked until the vehicles part, so that they don't couple as soon as the collision slows them down
    let allowed = safe && !caught;
    turn.state_mut().couplers[end].automatic_allowed = allowed;
    turn.on(other_id, |other| {
        other.state_mut().couplers[other_end].automatic_allowed = allowed
    });
}

/// Puts an adapter on a coupler, or takes it off. Returns whether that changed anything.
pub fn set_adapter(turn: &mut Turn<'_, '_>, end: End, adapter: Option<Adapter>) -> bool {
    let coupler = &mut turn.state_mut().couplers[end];
    if coupler.adapter == adapter {
        return false;
    }
    coupler.adapter = adapter;
    let sound = if adapter.is_some() {
        CouplerSound::AdapterAttached
    } else {
        CouplerSound::AdapterRemoved
    };
    turn.emit(Event::CouplerSound {
        end,
        sound,
        loud: false,
    });
    true
}

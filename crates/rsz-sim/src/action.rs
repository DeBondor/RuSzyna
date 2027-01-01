// SPDX-License-Identifier: MPL-2.0
//! What a player can do to the world, as typed orders. Each is checked for whether the player may do it and whether their person
//! can reach it, so a server takes them from anybody.

use rsz_brakes::BrakeDelays;
use rsz_core::glam::DVec3;
use rsz_core::{End, EventId, InstanceId, TrackId, VehicleId};
use rsz_input::{Command, Phase};
use rsz_physics::types::{Faults, LampSet, Side};
use rsz_vehicle_def::fiz::Couplings;
use serde::{Deserialize, Serialize};

use crate::signals::{Instruction, RouteOrder};

/// Something a player may have to be allowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Right {
    /// To take a train.
    Drive,
    /// To work the doors of the crew.
    Doors,
    /// To couple and uncouple, and to work the brakes from outside.
    Couple,
    /// To throw switches by hand.
    Switches,
    /// To set off events of the scenery, and to give orders to the drivers of the program.
    Events,
    /// To set the clock.
    Time,
    /// To change the weather.
    Weather,
    /// To put vehicles on the tracks, to move and mend them and to take them away.
    Spawn,
    /// To set routes and to take them back.
    Signals,
    /// The tools of an instructor. Only who leads the session has it: no role of a session gives it.
    Instruct,
}

/// What a player is allowed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rights(pub u32);

impl Rights {
    /// Nothing but to walk and to ride.
    pub const NONE: Self = Self(0);
    /// Everything: a player alone.
    pub const ALL: Self = Self(u32::MAX);

    /// This one besides.
    pub const fn with(self, right: Right) -> Self {
        Self(self.0 | 1 << right as u8)
    }

    /// Whether it is among them.
    pub const fn has(self, right: Right) -> bool {
        self.0 & (1 << right as u8) != 0
    }
}

/// What the train of a driver who leaves is left to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Leaving {
    /// The program drives on.
    ToComputer,
    /// It is stopped and stays braked.
    Braked,
}

/// What an instructor does to a train from the panel of one of its vehicles, wherever they are.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Tending {
    /// The train is mended, stopped, and put back on the track the vehicle began on (`consistteleport`, `resetconsist`).
    ToStart,
    /// The standing train is moved along its track by so much \[m\] (`dynamicmove`).
    Shift(f64),
    /// The main reservoir of the vehicle gets its 8 bar (`fillcompressor`).
    FillReservoir,
    /// The tank of its generator set is filled up. Nothing else burns what it has: the original counts no other fuel, and its
    /// sand never runs out.
    Refuel,
    /// Its brake pipe is open to the air, by the chain of the emergency brake, until the train is mended (`pullalarmchain`).
    BreakPipe,
    /// The releasers of the whole train are pulled, or let go (`consistreleaser`).
    Releasers(bool),
}

/// What a conductor does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Conducting {
    /// Takes the train over as its conductor: from then on it leaves its stops on their signal. Or gives that up.
    Serve(bool),
    /// Opens the doors of a side of the whole train, or lets the passengers open them. The side is that of the vehicle.
    OpenDoors(Side),
    /// Shuts all doors of the train.
    CloseDoors,
    /// Gives the signal to go.
    Signal,
}

/// Something a player does. What a person does with their hands needs them to be there; what a session is ruled by needs only the
/// right.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Action {
    /// Sits down at the desk of a cab, or takes a place beside who sits there: 1 the front cab, 2 the rear one, 0 the one between
    /// them.
    TakeCab {
        /// The vehicle.
        vehicle: VehicleId,
        /// The number of the cab.
        cab: u8,
    },
    /// Gives the cab up.
    LeaveCab(Leaving),
    /// A command for the cab the player has taken: a key, a click, a lever of a desk.
    Cab {
        /// What is to be done.
        command: Command,
        /// Whether the key goes down, is held or let go.
        phase: Phase,
        /// Its parameters.
        value: [f64; 2],
    },
    /// Opens or closes a door, by its place in [`rsz_walk::VehicleWalk::openings`]. One for the passengers opens only if the crew
    /// lets it, one with a handle always.
    Door {
        /// The vehicle.
        vehicle: VehicleId,
        /// Which door.
        opening: u16,
        /// To open it, not to close it.
        open: bool,
    },
    /// Joins an end with the vehicle there by the next of the couplings both have: the coupler first, then the hoses and the cables.
    Couple {
        /// The vehicle.
        vehicle: VehicleId,
        /// Its end.
        end: End,
    },
    /// Parts an end from the vehicle there altogether.
    Uncouple {
        /// The vehicle.
        vehicle: VehicleId,
        /// Its end.
        end: End,
    },
    /// Parts a single hose or cable, with its cocks closed.
    Disconnect {
        /// The vehicle.
        vehicle: VehicleId,
        /// Its end.
        end: End,
        /// Which one. The coupler itself goes by [`Action::Uncouple`].
        what: Couplings,
    },
    /// Puts an adapter on the coupler, or takes it off.
    Adapter {
        /// The vehicle.
        vehicle: VehicleId,
        /// Its end.
        end: End,
        /// To put it on.
        attach: bool,
    },
    /// Turns the hand brake by so many notches, on with more than 0.
    HandBrake {
        /// The vehicle.
        vehicle: VehicleId,
        /// How far.
        notches: i8,
    },
    /// Pulls the releaser of the brake, or lets it go.
    Releaser {
        /// The vehicle.
        vehicle: VehicleId,
        /// To pull it.
        pull: bool,
    },
    /// Cuts the brake of a vehicle out by its cock, or in again.
    CutOutBrake {
        /// The vehicle.
        vehicle: VehicleId,
        /// To cut it out.
        out: bool,
    },
    /// Sets the lever of the kind of train: goods, passengers, fast.
    BrakeSetting {
        /// The vehicle.
        vehicle: VehicleId,
        /// The setting.
        setting: BrakeDelays,
    },
    /// Lights the lamps of an end, or puts its boards up.
    Lamps {
        /// The vehicle.
        vehicle: VehicleId,
        /// Its end.
        end: End,
        /// Which.
        lamps: LampSet,
    },
    /// Pulls the chain of the emergency brake in a compartment, or puts it back.
    AlarmChain {
        /// The vehicle.
        vehicle: VehicleId,
        /// To pull it.
        pull: bool,
    },
    /// Throws a switch by its lever.
    Switch {
        /// The switch.
        track: TrackId,
        /// The path: 0 straight on, 1 aside.
        path: u8,
    },
    /// Mends a switch which was run through.
    MendSwitch(TrackId),
    /// Works a thing of the scenery with a launcher of its own, with shift or without.
    Click {
        /// The model.
        model: InstanceId,
        /// With shift.
        shift: bool,
    },
    /// The keys held for the launchers of the scenery: the codes of capital letters and digits.
    Keys {
        /// Which.
        keys: Vec<u8>,
        /// Shift is held.
        shift: bool,
    },

    /// Sets off an event.
    Event(EventId),
    /// An order for the driver of a vehicle, by the names the sceneries use.
    Order {
        /// The vehicle.
        vehicle: VehicleId,
        /// The command.
        text: String,
        /// Its numbers.
        values: [f64; 2],
    },
    /// Changes the weather or the clock.
    Weather(Box<rsz_weather::Command>),
    /// Puts trainsets on the tracks, written as in a scenery.
    Spawn(String),
    /// Takes a train away with all its vehicles.
    Remove(VehicleId),
    /// Puts a whole train somewhere else: the front of its first vehicle so far from the start of a track \[m\].
    Move {
        /// A vehicle of it.
        vehicle: VehicleId,
        /// The track.
        track: TrackId,
        /// Where.
        offset: f64,
    },
    /// Mends a whole train and puts it back on the rails.
    Repair(VehicleId),
    /// The radio-stop for all within 2 km of a place.
    RadioStop(DVec3),
    /// The lever of a desk of the player which gives the power as a share, 0 to 1, in the cab they have (`SetEimicAnalog`).
    Power(f64),
    /// Breaks the equipment of a whole train, or mends what isn't among the faults, as an instructor does.
    Faults {
        /// A vehicle of it.
        vehicle: VehicleId,
        /// What is broken from now on.
        faults: Faults,
    },
    /// What the panel of a vehicle has buttons for.
    Tend {
        /// The vehicle.
        vehicle: VehicleId,
        /// What.
        what: Tending,
    },
    /// What a conductor does for a whole train, from any place in it or beside it.
    Conduct {
        /// A vehicle of it.
        vehicle: VehicleId,
        /// What.
        what: Conducting,
    },
    /// Sets a route or takes one back.
    Route(RouteOrder),
    /// What an instructor does from the map.
    Instruct(Instruction),
    /// Mends the broken coupler of an end, and the one it was joined with, wherever the train is and whether it moves or not.
    RepairCoupler {
        /// The vehicle.
        vehicle: VehicleId,
        /// Its end.
        end: End,
    },
    /// Works a disconnector of the overhead line by its lever: it goes on to its next state, see [`Simulation::disconnector`].
    ///
    /// [`Simulation::disconnector`]: crate::Simulation::disconnector
    Disconnector {
        /// Its place in [`Catenary::disconnectors`](rsz_track::catenary::Catenary::disconnectors).
        index: u32,
    },
}

impl Action {
    /// A command for the cab.
    pub fn cab(command: Command, phase: Phase) -> Self {
        Self::Cab {
            command,
            phase,
            value: [0.0; 2],
        }
    }

    /// The right it needs, if any.
    pub fn right(&self) -> Option<Right> {
        match self {
            Self::TakeCab { .. } => Some(Right::Drive),
            Self::Couple { .. }
            | Self::Uncouple { .. }
            | Self::Disconnect { .. }
            | Self::Adapter { .. }
            | Self::HandBrake { .. }
            | Self::Releaser { .. }
            | Self::CutOutBrake { .. }
            | Self::BrakeSetting { .. }
            | Self::Lamps { .. } => Some(Right::Couple),
            Self::Switch { .. } | Self::MendSwitch(_) => Some(Right::Switches),
            Self::Event(_) | Self::Order { .. } | Self::RadioStop(_) => Some(Right::Events),
            Self::Weather(command) => Some(match &**command {
                rsz_weather::Command::Clock { .. } => Right::Time,
                _ => Right::Weather,
            }),
            Self::Spawn(_)
            | Self::Remove(_)
            | Self::Move { .. }
            | Self::Repair(_)
            | Self::Faults { .. }
            | Self::Tend { .. }
            | Self::RepairCoupler { .. } => Some(Right::Spawn),
            Self::Route(_) => Some(Right::Signals),
            Self::Instruct(_) => Some(Right::Instruct),
            Self::Conduct { .. } => Some(Right::Doors),
            // everybody who is there may do these
            Self::LeaveCab(_)
            | Self::Cab { .. }
            | Self::Power(_)
            | Self::Door { .. }
            | Self::AlarmChain { .. }
            | Self::Click { .. }
            | Self::Disconnector { .. }
            | Self::Keys { .. } => None,
        }
    }
}

/// Why something a player asked for isn't done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Refusal {
    /// There is no such player here.
    NoPlayer,
    /// They aren't allowed to.
    NotAllowed,
    /// It isn't there, or not any more.
    NoSuchThing,
    /// It is too far away for the person.
    TooFar,
    /// They sit at no desk.
    NoCab,
    /// Somebody else has the cab, or another one of the vehicle.
    Taken,
    /// Another driver leads the train.
    DrivenByAnother,
    /// It is locked, or the crew hasn't let it.
    Locked,
    /// The vehicle moves too fast for it.
    Moving,
    /// A vehicle stands on it.
    Occupied,
    /// The switch is damaged and has to be mended first.
    Damaged,
    /// Nobody stands at that end.
    NobodyThere,
    /// Nothing more can be joined there.
    NothingToJoin,
    /// The coupler is stretched: the buffers have to be pressed together first.
    Stretched,
    /// The vehicles are parts of one unit.
    Permanent,
    /// The vehicle hasn't got it, or it is as asked for already.
    NothingToDo,
    /// It makes no sense.
    Impossible,
    /// Another machine moves the vehicle: it has to be asked there.
    Elsewhere,
    /// The train has a conductor already.
    HasConductor,
    /// They aren't the conductor of the train.
    NotConductor,
    /// They drive the train.
    DrivesIt,
    /// Its time to leave hasn't come.
    TooEarly,
    /// No way leads there over the tracks.
    NoWay,
    /// The signal can't show it.
    NoAspect,
    /// Another route needs a track of it.
    RouteTaken,
    /// The conditions of the scenery are against it now.
    HeldByScenery,
}

impl Refusal {
    /// All of them.
    pub const ALL: [Self; 26] = [
        Self::NoPlayer,
        Self::NotAllowed,
        Self::NoSuchThing,
        Self::TooFar,
        Self::NoCab,
        Self::Taken,
        Self::DrivenByAnother,
        Self::Locked,
        Self::Moving,
        Self::Occupied,
        Self::Damaged,
        Self::NobodyThere,
        Self::NothingToJoin,
        Self::Stretched,
        Self::Permanent,
        Self::NothingToDo,
        Self::Impossible,
        Self::Elsewhere,
        Self::HasConductor,
        Self::NotConductor,
        Self::DrivesIt,
        Self::TooEarly,
        Self::NoWay,
        Self::NoAspect,
        Self::RouteTaken,
        Self::HeldByScenery,
    ];

    /// The key of its text.
    pub fn key(self) -> &'static str {
        self.texts().0
    }

    /// In English and in Polish, for the player to read.
    pub fn text(self) -> [&'static str; 2] {
        let (_, english, polish) = self.texts();
        [english, polish]
    }

    fn texts(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::NoPlayer => (
                "sim.refused.no_player",
                "This player isn't here.",
                "Tego gracza tu nie ma.",
            ),
            Self::NotAllowed => (
                "sim.refused.not_allowed",
                "Your role doesn't allow it.",
                "Twoja rola na to nie pozwala.",
            ),
            Self::NoSuchThing => ("sim.refused.no_such_thing", "It isn't there.", "Tego tu nie ma."),
            Self::TooFar => ("sim.refused.too_far", "It is too far away.", "To jest za daleko."),
            Self::NoCab => (
                "sim.refused.no_cab",
                "You aren't at the desk of a cab.",
                "Nie siedzisz przy pulpicie.",
            ),
            Self::Taken => ("sim.refused.taken", "The cab is taken.", "Kabina jest zajęta."),
            Self::DrivenByAnother => (
                "sim.refused.driven_by_another",
                "Somebody else drives this train.",
                "Ten pociąg prowadzi ktoś inny.",
            ),
            Self::Locked => ("sim.refused.locked", "It is locked.", "To jest zablokowane."),
            Self::Moving => (
                "sim.refused.moving",
                "The vehicle has to stand first.",
                "Pojazd musi najpierw stanąć.",
            ),
            Self::Occupied => (
                "sim.refused.occupied",
                "A vehicle stands on it.",
                "Stoi na tym pojazd.",
            ),
            Self::Damaged => (
                "sim.refused.damaged",
                "It is damaged and has to be repaired.",
                "To jest uszkodzone i wymaga naprawy.",
            ),
            Self::NobodyThere => (
                "sim.refused.nobody_there",
                "There is no vehicle at that end.",
                "Przy tym końcu nie ma pojazdu.",
            ),
            Self::NothingToJoin => (
                "sim.refused.nothing_to_join",
                "There is nothing more to connect here.",
                "Nie ma tu już nic do połączenia.",
            ),
            Self::Stretched => (
                "sim.refused.stretched",
                "The coupler is under tension: push the vehicles together first.",
                "Sprzęg jest naprężony: najpierw dopchnij pojazdy.",
            ),
            Self::Permanent => (
                "sim.refused.permanent",
                "These vehicles belong together and can't be parted.",
                "Te pojazdy tworzą całość i nie można ich rozłączyć.",
            ),
            Self::NothingToDo => (
                "sim.refused.nothing_to_do",
                "There is nothing to be done here.",
                "Nie ma tu nic do zrobienia.",
            ),
            Self::Impossible => ("sim.refused.impossible", "That isn't possible.", "To niemożliwe."),
            Self::Elsewhere => (
                "sim.refused.elsewhere",
                "The computer of the driver has to do that.",
                "Musi to wykonać komputer maszynisty.",
            ),
            Self::HasConductor => (
                "sim.refused.has_conductor",
                "This train has a conductor already.",
                "Ten pociąg ma już konduktora.",
            ),
            Self::NotConductor => (
                "sim.refused.not_conductor",
                "Go on duty as the conductor of this train first.",
                "Najpierw obejmij służbę konduktora w tym pociągu.",
            ),
            Self::DrivesIt => (
                "sim.refused.drives_it",
                "You drive this train yourself.",
                "Sam prowadzisz ten pociąg.",
            ),
            Self::TooEarly => (
                "sim.refused.too_early",
                "It isn't time to leave yet.",
                "Jeszcze nie pora odjazdu.",
            ),
            Self::NoWay => (
                "sim.refused.no_way",
                "No route leads there.",
                "Nie ma tam drogi przebiegu.",
            ),
            Self::NoAspect => (
                "sim.refused.no_aspect",
                "The signal can't be cleared for this.",
                "Sygnalizator nie może podać takiego sygnału.",
            ),
            Self::RouteTaken => (
                "sim.refused.route_taken",
                "Another route is set over these tracks.",
                "Przez te tory jest już ułożony inny przebieg.",
            ),
            Self::HeldByScenery => (
                "sim.refused.held_by_scenery",
                "The interlocking of the station doesn't allow this route now.",
                "Urządzenia stacji nie pozwalają teraz na ten przebieg.",
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_refusal_has_texts_of_its_own() {
        let keys: BTreeSet<_> = Refusal::ALL.iter().map(|refusal| refusal.key()).collect();
        assert_eq!(keys.len(), Refusal::ALL.len());
        for refusal in Refusal::ALL {
            let [english, polish] = refusal.text();
            assert!(
                !english.is_empty() && !polish.is_empty() && english != polish,
                "{refusal:?}"
            );
        }
    }

    #[test]
    fn rights_are_counted_one_by_one() {
        let rights = Rights::NONE.with(Right::Drive).with(Right::Spawn);
        assert!(rights.has(Right::Drive) && rights.has(Right::Spawn) && !rights.has(Right::Doors));
        assert!(Rights::ALL.has(Right::Weather));
        let clock = rsz_weather::Command::Overcast(1.0);
        assert_eq!(Action::Weather(Box::new(clock)).right(), Some(Right::Weather));
        assert_eq!(Action::LeaveCab(Leaving::Braked).right(), None);
        let tend = Action::Tend {
            vehicle: VehicleId(1),
            what: Tending::BreakPipe,
        };
        assert_eq!(tend.right(), Some(Right::Spawn));
    }

    #[test]
    fn a_command_goes_over_the_line_by_its_number() {
        let action = Action::cab(Command::BatteryToggle, Phase::Release);
        let bytes = postcard::to_allocvec(&action).expect("it can be written");
        assert_eq!(postcard::from_bytes::<Action>(&bytes).expect("and read"), action);
    }
}

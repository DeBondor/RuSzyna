// SPDX-License-Identifier: MPL-2.0
//! Who may do what.

use serde::{Deserialize, Serialize};

/// The part somebody plays in the session. What nobody plays is done by the computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Role {
    /// Walks and rides.
    Passenger,
    /// Drives a train of their own.
    #[default]
    Driver,
    /// Couples wagons, works switches by hand.
    Shunter,
    /// Doors, departures, tickets.
    Conductor,
    /// Signals and routes.
    Dispatcher,
    /// Keeps order: may do everything.
    Moderator,
}

/// Something which isn't allowed to everybody.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Permission {
    /// To take a train.
    Drive,
    /// To work the doors of any train one is aboard of or beside.
    Doors,
    /// To couple and uncouple vehicles of any train one stands at, and to couple on to the train of another player.
    Couple,
    /// To move switches.
    Switches,
    /// To set signals.
    Signals,
    /// To launch events and to write memory cells.
    Events,
    /// To set the clock, its speed and the pause.
    Time,
    Weather,
    /// To put vehicles on the tracks and to take them away.
    Spawn,
    Chat,
    /// To speak, by the radio and nearby.
    Voice,
    /// To use a fixed radio station, which reaches further than the set of a cab.
    Station,
    Mute,
    Kick,
    Ban,
    /// To give roles to others.
    Roles,
}

/// A set of permissions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Permissions(u32);

impl Permissions {
    /// Nothing at all.
    pub const NONE: Self = Self(0);
    /// Everything, also what comes in later versions.
    pub const ALL: Self = Self(u32::MAX);

    /// Exactly these.
    pub fn of(list: &[Permission]) -> Self {
        Self(list.iter().fold(0, |bits, one| bits | 1 << *one as u8))
    }

    /// Whether this is in it.
    pub fn has(self, one: Permission) -> bool {
        self.0 & 1 << one as u8 != 0
    }

    /// The same and this one.
    pub fn with(self, one: Permission) -> Self {
        Self(self.0 | 1 << one as u8)
    }

    /// The same but this one.
    pub fn without(self, one: Permission) -> Self {
        Self(self.0 & !(1 << one as u8))
    }

    /// What is in both.
    pub fn shared_with(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// Everything which is in `other` is in this one as well.
    pub fn covers(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl Role {
    /// What the role may do, unless the host has decided otherwise for the player.
    pub fn permissions(self) -> Permissions {
        use Permission::*;
        let own: &[Permission] = match self {
            Role::Passenger => &[],
            Role::Driver => &[Drive],
            Role::Shunter => &[Drive, Couple, Switches],
            Role::Conductor => &[Doors],
            Role::Dispatcher => &[Switches, Signals, Events, Station],
            Role::Moderator => return Permissions::ALL,
        };
        own.iter()
            .fold(Permissions::of(&[Chat, Voice]), |all, one| all.with(*one))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_may_what_they_need_and_no_more() {
        assert!(Role::Driver.permissions().has(Permission::Drive));
        assert!(!Role::Passenger.permissions().has(Permission::Drive));
        assert!(!Role::Driver.permissions().has(Permission::Switches));
        assert!(!Role::Dispatcher.permissions().has(Permission::Kick));
        assert!(
            Role::Moderator
                .permissions()
                .covers(Role::Dispatcher.permissions())
        );
        assert!(!Role::Dispatcher.permissions().covers(Role::Shunter.permissions()));
        let quiet = Role::Driver.permissions().without(Permission::Chat);
        assert!(!quiet.has(Permission::Chat) && quiet.has(Permission::Drive));
        let shared = quiet.shared_with(Role::Conductor.permissions());
        assert_eq!(shared, Permissions::of(&[Permission::Voice]));
    }
}

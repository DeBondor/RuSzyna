// SPDX-License-Identifier: MPL-2.0
//! Driving with others: the way in, and what one's own session is like.

use rsz_launcher_core::play::{Host, Join, Password, Reach, Role, Session};

use crate::link;

/// The numbers of players which are offered.
pub const PLAYERS: [u32; 5] = [2, 4, 8, 16, 32];

/// The session the player opens for others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hosting {
    /// The most players, with the host.
    pub players: u32,
    /// Who can find it.
    pub reach: Reach,
    /// The host lets everybody in by hand.
    pub ask: bool,
    /// What the host is among the others.
    pub role: Role,
}

impl Default for Hosting {
    fn default() -> Self {
        Self {
            players: 8,
            reach: Reach::Internet,
            ask: true,
            role: Role::Driver,
        }
    }
}

impl Hosting {
    /// The session with this password; an empty one is none.
    pub fn session(self, password: &str) -> Session {
        Session::Host(Host {
            players: Some(self.players),
            reach: self.reach,
            port: None,
            ask: self.ask,
            password: secret(password),
            role: Some(self.role),
        })
    }
}

/// A password as it was typed; an empty one is none.
pub fn secret(password: &str) -> Option<Password> {
    (!password.is_empty()).then(|| Password(password.to_owned()))
}

/// The session behind an invitation.
pub fn joining(invitation: &str, password: &str, role: Role) -> Session {
    Session::Join(Join {
        invitation: invitation.to_owned(),
        password: secret(password),
        role: Some(role),
    })
}

/// The key of the name of a role.
pub fn role_name(role: Role) -> &'static str {
    match role {
        Role::Driver => "role.driver",
        Role::Dispatcher => "role.dispatcher",
        Role::Conductor => "role.conductor",
        Role::Shunter => "role.shunter",
        Role::Passenger => "role.passenger",
    }
}

/// How far the typed invitation is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    /// Nothing yet.
    Nothing,
    /// So many characters of a code.
    Part(usize),
    /// It can be used.
    Whole(String),
    /// It is long enough and still wrong.
    Wrong(rsz_launcher_core::text::Message),
}

/// The characters of a code.
const CODE: usize = 12;

/// Looks at an invitation while it is typed, so that nobody is told off for a code which isn't finished.
pub fn typed(text: &str) -> Typed {
    let text = text.trim();
    if text.is_empty() {
        return Typed::Nothing;
    }
    let letters = text.chars().filter(|letter| letter.is_alphanumeric()).count();
    match link::invitation(text) {
        Ok(invitation) => Typed::Whole(invitation),
        Err(_) if letters < CODE && !text.contains("://") => Typed::Part(letters),
        Err(failure) => Typed::Wrong(failure.message),
    }
}

/// The roles there are in a session: the key of the name and of what one may do.
pub const ROLES: [(&str, &str); 6] = [
    ("role.driver", "role.driver.text"),
    ("role.dispatcher", "role.dispatcher.text"),
    ("role.conductor", "role.conductor.text"),
    ("role.shunter", "role.shunter.text"),
    ("role.passenger", "role.passenger.text"),
    ("role.moderator", "role.moderator.text"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_of_ones_own() {
        let Session::Host(host) = Hosting::default().session("") else {
            panic!("not a host");
        };
        assert_eq!((host.players, host.ask, host.password), (Some(8), true, None));
        let Session::Host(host) = Hosting::default().session("x") else {
            panic!("not a host");
        };
        assert_eq!(host.password, Some(Password("x".to_owned())));
    }

    #[test]
    fn a_code_grows_while_it_is_typed() {
        assert_eq!(typed("  "), Typed::Nothing);
        assert_eq!(typed("7Q4K-2"), Typed::Part(5));
        assert!(matches!(typed("7Q4K-2M9X-HD3PZZZ"), Typed::Wrong(_)));
        assert!(matches!(typed("ruszyna://join/7"), Typed::Wrong(_)));
        let link = format!("ruszyna://join/{}?at=192.0.2.1:7000", "01".repeat(32));
        assert!(matches!(typed(&link), Typed::Whole(_)));
        assert!(matches!(
            joining(&link, "", Role::Shunter),
            Session::Join(Join {
                password: None,
                role: Some(Role::Shunter),
                ..
            })
        ));
    }
}

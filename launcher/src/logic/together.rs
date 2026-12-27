// SPDX-License-Identifier: MPL-2.0
//! Driving with others: the way in, what one's own session is like, and what stands on the board.

use rsz_launcher_core::play::{Host, Join, Password, Reach, Role, Session};
use rsz_launcher_core::sessions::Server;
use rsz_launcher_core::text::{Language, plain};

use crate::link;
use crate::logic::board::Board;
use crate::logic::drive::scenery_title;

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

/// The key of what a role does.
pub fn role_text(role: Role) -> &'static str {
    match role {
        Role::Driver => "role.driver.text",
        Role::Dispatcher => "role.dispatcher.text",
        Role::Conductor => "role.conductor.text",
        Role::Shunter => "role.shunter.text",
        Role::Passenger => "role.passenger.text",
    }
}

/// The code in an invitation, to be read aloud. A link with the address of a computer has none.
pub fn code(invitation: &str) -> Option<&str> {
    let (_, place) = invitation
        .trim()
        .split_once("://join/")
        .unwrap_or(("", invitation.trim()));
    let letters = place.chars().filter(|letter| *letter != '-').count();
    (letters == CODE
        && place
            .chars()
            .all(|letter| letter == '-' || letter.is_ascii_alphanumeric()))
    .then_some(place)
}

/// A line on the board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// The player's own drive.
    Own,
    /// An invitation which was typed or came from a link, and isn't kept.
    Guest,
    /// The heading over what is kept.
    Kept,
    /// One which is kept: its place in the list.
    Server(usize),
}

/// The board: one's own drive, an invitation which isn't kept, and those which are.
pub fn lines(guest: bool, servers: usize) -> Vec<Line> {
    let mut lines = vec![Line::Own];
    lines.extend(guest.then_some(Line::Guest));
    lines.extend((servers > 0).then_some(Line::Kept));
    lines.extend((0..servers).map(Line::Server));
    lines
}

/// Those which are kept, with their invitations in the form [`link::invitation`] gives, so that the same place is the same text.
pub fn in_one_form(servers: Vec<Server>) -> Vec<Server> {
    let one = |server: Server| match link::invitation(&server.invitation) {
        Ok(invitation) => Server { invitation, ..server },
        Err(_) => server,
    };
    servers.into_iter().map(one).collect()
}

/// The place in the list of the one which leads where an invitation does.
pub fn kept(servers: &[Server], invitation: &str) -> Option<usize> {
    servers.iter().position(|server| server.invitation == invitation)
}

/// The scenery of a session, as far as it is here as well.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scene {
    /// Its name.
    pub title: String,
    /// Its trains on the board, those which leave first at the beginning.
    pub trains: Vec<usize>,
}

/// Looks for the scenery a host names: by its file, or by its title.
pub fn scene(board: &Board, name: &str, language: Language) -> Option<Scene> {
    fn file(path: &str) -> &str {
        path.rsplit(['/', '\\']).next().unwrap_or(path)
    }
    let wanted = plain(name);
    if wanted.trim().is_empty() {
        return None;
    }
    let entries = board
        .entries
        .iter()
        .map(|entry| (&entry.duty.scenery, &entry.duty.title));
    let rows = board.sceneries.iter().map(|row| (&row.file, &row.title));
    let known = || entries.clone().chain(rows.clone());
    let (path, title) = known()
        .find(|(path, _)| file(path).eq_ignore_ascii_case(file(name)))
        .or_else(|| known().find(|(path, title)| plain(&scenery_title(path, title, language)) == wanted))?;
    let of_it = board.entries.iter().enumerate();
    let mut trains: Vec<usize> = of_it
        .filter(|(_, entry)| entry.duty.scenery == *path)
        .map(|(place, _)| place)
        .collect();
    // those without a time stand at the end
    trains.sort_by_key(|place| {
        board
            .entries
            .get(*place)
            .map(|entry| (entry.duty.departs.is_none(), entry.duty.departs))
    });
    Some(Scene {
        title: scenery_title(path, title, language),
        trains,
    })
}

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

    #[test]
    fn a_code_is_read_out_of_its_link() {
        assert_eq!(code("ruszyna://join/7Q4K-2M9X-HD3P"), Some("7Q4K-2M9X-HD3P"));
        assert_eq!(code(" 7Q4K-2M9X-HD3P "), Some("7Q4K-2M9X-HD3P"));
        let direct = format!("ruszyna://join/{}?at=192.0.2.1:7000", "01".repeat(32));
        assert_eq!(code(&direct), None);
        assert_eq!(code(""), None);
    }

    #[test]
    fn the_board_begins_with_ones_own_drive() {
        assert_eq!(lines(false, 0), [Line::Own]);
        assert_eq!(lines(true, 0), [Line::Own, Line::Guest]);
        let all = [
            Line::Own,
            Line::Guest,
            Line::Kept,
            Line::Server(0),
            Line::Server(1),
        ];
        assert_eq!(lines(true, 2), all);
    }

    #[test]
    fn what_is_kept_is_found_however_it_is_written() {
        let link = |byte: &str| format!("ruszyna://join/{}?at=192.0.2.1:7000", byte.repeat(32));
        let server = |byte: &str| Server {
            name: byte.to_owned(),
            invitation: link(byte),
        };
        let servers = in_one_form(vec![server("0A"), server("0b"), Server::default()]);
        let find = |text: &str| kept(&servers, &link::invitation(text).unwrap_or_default());
        assert_eq!(find(&link("0a")), Some(0));
        assert_eq!(find(&link("0B")), Some(1));
        assert_eq!(find(&link("0c")), None);
    }

    #[test]
    fn the_scenery_of_a_host_is_found_by_its_file_and_by_its_title() {
        use rsz_launcher_core::launcher::{Duty, SceneryRow};
        use rsz_launcher_core::library::LocalText;
        let duty = |scenery: &str, departs| Duty {
            scenery: scenery.to_owned(),
            title: LocalText::plain("Mijanka w lesie"),
            departs,
            ..Duty::default()
        };
        let duties = vec![
            duty("mijanka.scn", None),
            duty("mijanka.scn", Some((9, 5))),
            duty("other.scn", Some((7, 0))),
            duty("mijanka.scn", Some((6, 30))),
        ];
        let lonely = SceneryRow {
            file: "lonely.scn".to_owned(),
            ..SceneryRow::default()
        };
        let board = Board::new(duties, vec![lonely], Language::Polish);
        let found = scene(&board, "scenery/MIJANKA.scn", Language::Polish).unwrap();
        assert_eq!(found.title, "Mijanka w lesie");
        let times: Vec<_> = found
            .trains
            .iter()
            .map(|place| board.entries[*place].duty.departs)
            .collect();
        assert_eq!(times, [Some((6, 30)), Some((9, 5)), None]);
        assert!(scene(&board, "mijanka w lesie", Language::Polish).is_some());
        assert!(
            scene(&board, "lonely.scn", Language::Polish)
                .unwrap()
                .trains
                .is_empty()
        );
        assert_eq!(scene(&board, "nowhere.scn", Language::Polish), None);
        assert_eq!(scene(&board, " ", Language::Polish), None);
    }
}

// SPDX-License-Identifier: MPL-2.0
//! Finding games in the local network, for those who sit in the same room.
//!
//! Nothing of this happens by itself. A host is silent until its player says that the game may be found (`Host::set_findable()`), and
//! somebody looks only as long as they have the list open ([`Search`]). Then the one who looks asks the whole local network with a
//! small packet, and each host answers to the one who has asked.
//!
//! The question holds a random number and nothing else. The answer holds the public key of the host, which one needs to connect,
//! the name of the scenario without its folder, how many play and how many may, and whether there is a password. No names of
//! players, of the computer or of its user. Hosts answer only to addresses of a local network, with less than they were asked
//! with, and not too often: so nobody can use them to flood somebody else.

use super::{OpenError, Reach, Shared};
use crate::bounded::Line;
use crate::code::Invitation;
use crate::host::HostSession;
use crate::message::PROTOCOL_VERSION;
use crate::rate::RateLimit;
use iroh::SecretKey;
use netwatch::interfaces::{IpNet, State};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Where hosts listen for questions: each takes the first one which is free on its computer.
pub const PORTS: [u16; 4] = [48_620, 48_621, 48_622, 48_623];
const QUESTION: [u8; 4] = *b"RSZ?";
const ANSWER: [u8; 4] = *b"RSZ!";
/// A question is as long as this, and an answer isn't longer.
const LENGTH: usize = 512;
/// How often it's asked, and how long a host which doesn't answer any more is shown, s.
const ASKED_EVERY: f64 = 1.5;
const SHOWN_FOR: f64 = 6.0;
const MOST_FOUND: usize = 64;

/// Something is in the way of being found.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NearbyError {
    #[error("the ports {PORTS:?} are all taken")]
    PortsTaken,
    #[error(transparent)]
    Closed(#[from] OpenError),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Note {
    protocol: u32,
    key: [u8; 32],
    port: u16,
    scenario: Line<96>,
    players: u8,
    most: u8,
    password: bool,
    asks: bool,
}

/// A game in the local network.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// The public key of the host.
    pub host: [u8; 32],
    pub address: SocketAddr,
    /// The version of its protocol: with another one than `PROTOCOL_VERSION` nobody gets in.
    pub protocol: u32,
    pub scenario: String,
    /// How many play, and how many may.
    pub players: u8,
    pub most: u8,
    pub password: bool,
    /// The host is asked before somebody comes in.
    pub asks: bool,
}

impl Found {
    /// For `JoinConfig`, with `Reach::Local`.
    pub fn invitation(&self) -> Invitation {
        Invitation::Direct {
            host: self.host,
            addresses: vec![self.address],
        }
    }

    /// Whether this game can join it.
    pub fn is_compatible(&self) -> bool {
        self.protocol == PROTOCOL_VERSION
    }
}

fn is_local(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => address.is_private() || address.is_link_local() || address.is_loopback(),
        IpAddr::V6(address) => address.is_loopback(),
    }
}

/// The number of a question. None if it isn't one.
fn read_question(bytes: &[u8]) -> Option<[u8; 16]> {
    if bytes.len() != LENGTH {
        return None;
    }
    let number = bytes.strip_prefix(&QUESTION)?;
    number.first_chunk().copied()
}

fn question(number: [u8; 16]) -> [u8; LENGTH] {
    let mut bytes = [0; LENGTH];
    bytes[..4].copy_from_slice(&QUESTION);
    bytes[4..20].copy_from_slice(&number);
    bytes
}

fn answer(number: [u8; 16], note: &Note) -> Option<Vec<u8>> {
    let mut bytes = ANSWER.to_vec();
    bytes.extend_from_slice(&number);
    postcard::to_extend(note, bytes)
        .ok()
        .filter(|bytes| bytes.len() <= LENGTH)
}

fn read_answer(bytes: &[u8], number: [u8; 16]) -> Option<Note> {
    if bytes.len() > LENGTH {
        return None;
    }
    let rest = bytes.strip_prefix(&ANSWER)?.strip_prefix(&number)?;
    postcard::from_bytes(rest).ok()
}

/// A host which can be found, for as long as this is kept.
pub struct Nearby {
    task: tokio::task::JoinHandle<()>,
    port: u16,
}

impl Nearby {
    /// The port at which it listens for questions.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// To be called inside the runtime. `port`: of the session.
    pub(super) fn open(
        reach: Reach,
        shared: Arc<Shared<HostSession>>,
        key: [u8; 32],
        port: u16,
    ) -> Result<Self, NearbyError> {
        let own = match reach {
            Reach::Localhost => Ipv4Addr::LOCALHOST,
            Reach::Local | Reach::Internet => Ipv4Addr::UNSPECIFIED,
        };
        let (socket, taken) = PORTS
            .iter()
            .find_map(|port| Some((UdpSocket::bind((own, *port)).ok()?, *port)))
            .ok_or(NearbyError::PortsTaken)?;
        socket.set_nonblocking(true).map_err(OpenError::of)?;
        let socket = tokio::net::UdpSocket::from_std(socket).map_err(OpenError::of)?;
        let task = tokio::spawn(async move {
            let start = Instant::now();
            let mut limit = RateLimit::new(20.0, 40.0);
            let mut bytes = [0; LENGTH + 1];
            loop {
                let Ok((length, from)) = socket.recv_from(&mut bytes).await else {
                    // Windows tells here that an answer of before has reached nobody
                    tokio::time::sleep(Duration::from_millis(10)).await;
                    continue;
                };
                let Some(number) = bytes.get(..length).and_then(read_question) else {
                    continue;
                };
                if !is_local(from.ip()) || !limit.take(start.elapsed().as_secs_f64(), 1.0) {
                    continue;
                }
                let note = note_of(&shared, key, port);
                if let Some(bytes) = answer(number, &note) {
                    let _ = socket.send_to(&bytes, from).await;
                }
            }
        });
        Ok(Self { task, port: taken })
    }
}

impl Drop for Nearby {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn note_of(shared: &Shared<HostSession>, key: [u8; 32], port: u16) -> Note {
    // without a guard: nothing has changed
    let session = shared
        .session
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let config = session.config();
    let count = |number: usize| u8::try_from(number).unwrap_or(u8::MAX);
    // the folder may have the name of somebody in it
    let name = config.scenario.rsplit(['/', '\\']).next().unwrap_or_default();
    Note {
        protocol: PROTOCOL_VERSION,
        key,
        port,
        scenario: Line::tidy(name),
        players: count(session.players().len()),
        most: count(config.players),
        password: config.password.is_some(),
        asks: config.ask,
    }
}

/// Looks for games in the local network, for as long as it's kept. The question holds a random number and nothing else; the answers hold
/// the key of the host, the name of the scenario, the number of players and whether there is a password. `look()` has to be called every frame or some times in a second.
pub struct Search {
    /// A socket for each network, and where the questions go from it.
    sockets: Vec<(UdpSocket, Vec<SocketAddr>)>,
    number: [u8; 16],
    start: Instant,
    asked: Option<f64>,
    found: BTreeMap<[u8; 32], (Found, f64)>,
}

impl Search {
    /// Begins to look. Finding out about the networks of this computer takes some tenths of a second. With `Reach::Localhost` only
    /// this computer is asked.
    pub fn begin(reach: Reach) -> Result<Self, OpenError> {
        let networks = if reach == Reach::Localhost {
            vec![(Ipv4Addr::LOCALHOST, Ipv4Addr::LOCALHOST)]
        } else {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(OpenError::of)?;
            networks_of(&runtime.block_on(State::new()))
        };
        let mut sockets = Vec::new();
        let mut last = None;
        for (own, all) in networks {
            let open = || {
                let socket = UdpSocket::bind((own, 0))?;
                socket.set_nonblocking(true)?;
                socket.set_broadcast(true)?;
                Ok::<_, std::io::Error>(socket)
            };
            match open() {
                Ok(socket) => {
                    let to = PORTS.map(|port| SocketAddr::from((all, port))).to_vec();
                    sockets.push((socket, to));
                }
                Err(error) => last = Some(error),
            }
        }
        if let (true, Some(error)) = (sockets.is_empty(), last) {
            return Err(OpenError::of(error));
        }
        let mut number = [0; 16];
        number.copy_from_slice(&SecretKey::generate().to_bytes()[..16]);
        Ok(Self {
            sockets,
            number,
            start: Instant::now(),
            asked: None,
            found: BTreeMap::new(),
        })
    }

    /// Asks again when it's time, and gives the games which answer. Never waits.
    pub fn look(&mut self) -> Vec<Found> {
        let now = self.start.elapsed().as_secs_f64();
        if self.asked.is_none_or(|asked| now - asked >= ASKED_EVERY) {
            self.asked = Some(now);
            let question = question(self.number);
            for (socket, to) in &self.sockets {
                for address in to {
                    let _ = socket.send_to(&question, address);
                }
            }
        }
        let mut bytes = [0; LENGTH + 1];
        for (socket, _) in &self.sockets {
            // whoever floods us gets no more than this of a frame
            for _ in 0..64 {
                match socket.recv_from(&mut bytes) {
                    Ok((length, from)) => {
                        let note = bytes
                            .get(..length)
                            .filter(|_| is_local(from.ip()))
                            .and_then(|bytes| read_answer(bytes, self.number));
                        if let Some(note) = note
                            && (self.found.len() < MOST_FOUND || self.found.contains_key(&note.key))
                        {
                            self.found.insert(note.key, (found(note, from.ip()), now));
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                    // nobody listens at one of the ports
                    Err(_) => {}
                }
            }
        }
        self.found.retain(|_, (_, seen)| now - *seen < SHOWN_FOR);
        self.found.values().map(|(found, _)| found.clone()).collect()
    }
}

fn found(note: Note, from: IpAddr) -> Found {
    Found {
        host: note.key,
        address: SocketAddr::new(from, note.port),
        protocol: note.protocol,
        scenario: note.scenario.to_string(),
        players: note.players,
        most: note.most,
        password: note.password,
        asks: note.asks,
    }
}

/// The local networks of this computer: its address there, and the one which reaches everybody. The computer itself is one too, for
/// a second game on it.
fn networks_of(state: &State) -> Vec<(Ipv4Addr, Ipv4Addr)> {
    let mut networks: Vec<(Ipv4Addr, Ipv4Addr)> = state
        .interfaces
        .values()
        .filter(|interface| interface.is_up())
        .flat_map(|interface| interface.addrs().collect::<Vec<_>>())
        .filter_map(|network| match network {
            IpNet::V4(network) => Some((network.addr(), network.broadcast())),
            IpNet::V6 { .. } => None,
        })
        .filter(|(own, _)| !own.is_loopback() && is_local(IpAddr::V4(*own)))
        .collect();
    networks.sort();
    networks.dedup();
    networks.push((Ipv4Addr::LOCALHOST, Ipv4Addr::LOCALHOST));
    networks
}

/// The port of the session in IPv4, by which others in the local network reach it.
pub(super) fn session_port(endpoint: &iroh::Endpoint) -> Option<u16> {
    endpoint
        .bound_sockets()
        .iter()
        .find(|address| address.is_ipv4())
        .map(SocketAddr::port)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn note() -> Note {
        Note {
            protocol: 2,
            key: [7; 32],
            port: 5000,
            scenario: Line::tidy(&"ż".repeat(48)),
            players: 255,
            most: 255,
            password: true,
            asks: true,
        }
    }

    #[test]
    fn a_question_is_never_shorter_than_the_answer() {
        let number = [9; 16];
        let asked = question(number);
        assert_eq!(read_question(&asked), Some(number));
        assert_eq!(read_question(&asked[..100]), None);
        let answered = answer(number, &note()).unwrap();
        assert!(answered.len() < asked.len());
        assert_eq!(read_answer(&answered, number), Some(note()));
        // an answer to somebody else's question, or one nobody has asked for
        assert_eq!(read_answer(&answered, [8; 16]), None);
        assert_eq!(read_question(&answered), None);
    }

    #[test]
    fn only_the_local_network_is_answered() {
        for (address, local) in [
            ("192.168.1.5", true),
            ("10.0.0.1", true),
            ("172.16.3.3", true),
            ("169.254.1.1", true),
            ("127.0.0.1", true),
            ("8.8.8.8", false),
            ("2001:db8::1", false),
        ] {
            assert_eq!(is_local(address.parse().unwrap()), local, "{address}");
        }
        let networks = networks_of(&State::fake());
        let here = Ipv4Addr::LOCALHOST;
        let expected = (Ipv4Addr::new(192, 168, 0, 189), Ipv4Addr::new(192, 168, 0, 255));
        assert_eq!(networks, [expected, (here, here)]);
    }

    proptest! {
        #[test]
        fn garbage_is_no_answer(bytes in proptest::collection::vec(any::<u8>(), 0..600)) {
            let _ = read_question(&bytes);
            let mut answered = ANSWER.to_vec();
            answered.extend([9; 16]);
            answered.extend(&bytes);
            if let Some(note) = read_answer(&answered, [9; 16]) {
                prop_assert!(answer([9; 16], &note).is_some());
            }
        }
    }
}

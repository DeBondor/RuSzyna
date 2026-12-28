// SPDX-License-Identifier: MPL-2.0
//! The host of a session on the network.

use super::directory::Directory;
use super::door::{self, Door, Origin};
use super::line::{self, Line, Way};
use super::nearby::{self, Nearby, NearbyError};
use super::nearest::{self, Near};
use super::*;
use crate::code::{Invitation, SessionCode};
use crate::host::{HostConfig, HostOutput, HostSession, Route};
use crate::session::{CloseReason, ConnId, PeerAddress};
use crate::wire::{MAX_CLIENT_MESSAGE, MAX_HELLO};
use iroh::endpoint::{Connection, IncomingAddr};
use iroh::{EndpointAddr, RelayUrl, Watcher};
use rsz_core::PlayerId;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use tokio::sync::watch;

/// Connections at the same time: every place of a session, those who wait to be let in, and some which are being closed.
const MOST_LINES: usize = 128;
/// How often the note in the directory is renewed.
const RENEWED: Duration = Duration::from_secs(240);
const RETRIED: Duration = Duration::from_secs(15);
/// How often is looked by which way the players are reached.
const LOOK: Duration = Duration::from_secs(1);

/// Whether a session can be found by its code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listing {
    /// There is no code in this reach.
    Without,
    /// Not yet.
    Pending,
    Listed,
    /// The directory can't be reached at the moment. It's tried again.
    Failed,
}

/// What has gone over the line to one player, with everything around it: bytes in UDP.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Traffic {
    pub player: PlayerId,
    pub sent: u64,
    pub received: u64,
    /// Seconds there and back.
    pub round_trip: Option<f64>,
    /// Straight to the other computer, and not through a relay.
    pub direct: bool,
}

type Lines = Arc<Mutex<HashMap<ConnId, Line>>>;

/// A session others can join. Dropping it ends the session at once; `close()` says goodbye.
pub struct Host {
    shared: Arc<Shared<HostSession>>,
    lines: Lines,
    endpoint: Endpoint,
    key: SecretKey,
    code: Option<SessionCode>,
    listing: Arc<AtomicU8>,
    reach: Reach,
    nearby: Mutex<Option<Nearby>>,
    runtime: Option<Runtime>,
}

impl Host {
    /// Opens a session. `identity` and `session` of the configuration are filled in here.
    pub fn open(mut config: HostConfig, net: NetConfig) -> Result<Self, OpenError> {
        let runtime = runtime("rsz-net host")?;
        let key = net
            .key
            .map_or_else(SecretKey::generate, |key| SecretKey::from_bytes(&key));
        config.identity = *key.public().as_bytes();
        config.session = random_number();
        let endpoint = runtime.block_on(endpoint(&net, key.clone(), true))?;
        let shared = Arc::new(Shared::new(HostSession::new(config, 0.0), Instant::now()));
        let lines = Lines::default();
        let listing = Arc::new(AtomicU8::new(Listing::Without as u8));
        let mut code = None;
        {
            let _inside = runtime.enter();
            if let Some(directory) = Directory::new(&net, &endpoint)? {
                let own = SessionCode::of_host(key.public().as_bytes());
                code = Some(own);
                listing.store(Listing::Pending as u8, Ordering::Relaxed);
                let (found, near) = watch::channel(None);
                if net.reach == Reach::Internet {
                    tokio::spawn(nearest::stay_near(endpoint.clone(), net.own_relays(), found));
                }
                tokio::spawn(keep_listed(
                    directory,
                    own,
                    endpoint.clone(),
                    listing.clone(),
                    near,
                ));
            }
            tokio::spawn(accept(endpoint.clone(), shared.clone(), lines.clone()));
            tokio::spawn(drive(shared.clone(), lines.clone(), net.own_relays()));
        }
        Ok(Self {
            shared,
            lines,
            endpoint,
            key,
            code,
            listing,
            reach: net.reach,
            nearby: Mutex::new(None),
            runtime: Some(runtime),
        })
    }

    /// The session as it is at this moment. To be held only for a moment.
    pub fn lock(&self) -> SessionGuard<'_, HostSession> {
        let now = self.shared.now();
        let mut session = self.shared.lock();
        session.update(now);
        session
    }

    /// The secret key, for the next time: with it the code stays the same.
    pub fn key(&self) -> [u8; 32] {
        self.key.to_bytes()
    }

    /// The code others join by. None if there is no directory in this reach: then it's `invitation()`.
    pub fn code(&self) -> Option<SessionCode> {
        self.code
    }

    /// Whether others can find the session by its code.
    pub fn listing(&self) -> Listing {
        match self.listing.load(Ordering::Relaxed) {
            1 => Listing::Pending,
            2 => Listing::Listed,
            3 => Listing::Failed,
            _ => Listing::Without,
        }
    }

    /// The addresses of this computer the session is open at, as far as they are known.
    pub fn addresses(&self) -> Vec<SocketAddr> {
        let known: Vec<SocketAddr> = self.endpoint.addr().ip_addrs().copied().collect();
        if known.is_empty() {
            self.endpoint.bound_sockets()
        } else {
            known
        }
    }

    /// A link with the key and the addresses, for those who reach them without any help.
    pub fn invitation(&self) -> Invitation {
        Invitation::Direct {
            host: *self.key.public().as_bytes(),
            addresses: self.addresses(),
        }
    }

    /// Lets the game be found in the local network (`Search`), or not any more. It can't be until the player says so. What it tells of itself
    /// then is in the documentation of `Search`; Windows may ask whether the program is let through its firewall.
    pub fn set_findable(&self, findable: bool) -> Result<(), NearbyError> {
        let mut nearby = self.nearby.lock().unwrap_or_else(PoisonError::into_inner);
        if !findable {
            *nearby = None;
        } else if nearby.is_none() {
            let (Some(runtime), Some(port)) = (&self.runtime, nearby::session_port(&self.endpoint)) else {
                return Err(OpenError::of("the session is reached by IPv6 only").into());
            };
            let _inside = runtime.enter();
            let key = *self.key.public().as_bytes();
            *nearby = Some(Nearby::open(self.reach, self.shared.clone(), key, port)?);
        }
        Ok(())
    }

    /// Whether the game can be found in the local network at the moment.
    pub fn is_findable(&self) -> bool {
        self.nearby
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// What has gone to each player and come from them over the present connections.
    pub fn traffic(&self) -> Vec<Traffic> {
        let players = self.shared.lock().connections();
        let lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        players
            .into_iter()
            .filter_map(|(conn, player)| {
                let line = lines.get(&conn)?;
                let stats = line.connection().stats();
                Some(Traffic {
                    player,
                    sent: stats.udp_tx.bytes,
                    received: stats.udp_rx.bytes,
                    round_trip: line.round_trip(),
                    direct: line.way() == Some(Way::Straight),
                })
            })
            .collect()
    }

    /// Ends the session: everybody is told. Takes two seconds at most.
    pub fn close(mut self) {
        self.shared.lock().close_session();
        if let Some(runtime) = self.runtime.take() {
            runtime.block_on(async {
                let gone = async {
                    while !self
                        .lines
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .is_empty()
                    {
                        tokio::time::sleep(TICK).await;
                    }
                    self.endpoint.close().await;
                };
                let _ = tokio::time::timeout(LAST_WORDS, gone).await;
            });
            runtime.shutdown_background();
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            // the game isn't to wait for it
            runtime.shutdown_background();
        }
    }
}

/// Lets those who come in, each one by itself.
async fn accept(endpoint: Endpoint, shared: Arc<Shared<HostSession>>, lines: Lines) {
    let door = Door::default();
    let numbers = Arc::new(AtomicU64::new(1));
    while let Some(incoming) = endpoint.accept().await {
        if !door.is_easy() && !incoming.remote_addr_validated() {
            let _ = incoming.retry();
            continue;
        }
        let address = incoming.remote_addr();
        let origin = Origin::of(&address);
        let Some(handshake) = door.knock(origin) else {
            // they knock again by themselves
            incoming.ignore();
            continue;
        };
        let (shared, lines, numbers) = (shared.clone(), lines.clone(), numbers.clone());
        let door = door.clone();
        tokio::spawn(async move {
            let Some(connection) = line::soon(incoming.into_future()).await else {
                return;
            };
            let (silent, gone) = door.wait(origin, connection.clone());
            drop(handshake);
            if let Some(gone) = gone {
                gone.close(VarInt::from_u32(0), b"");
            }
            let Some((send, receive)) = line::soon(connection.accept_bi()).await else {
                connection.close(VarInt::from_u32(0), b"");
                return;
            };
            drop(silent);
            let conn = ConnId(numbers.fetch_add(1, Ordering::Relaxed));
            let peer = PeerAddress {
                identity: *connection.remote_id().as_bytes(),
                place: match address {
                    IncomingAddr::Ip(address) => door::place_of(address.ip()),
                    _ => None,
                },
            };
            serve(conn, peer, connection, send, receive, shared, lines).await;
        });
    }
}

/// Makes room for one more line. If there are too many, one goes at once which is only there for its last words: the session doesn't know
/// it any more. False if there is none like that.
pub(super) fn make_room(lines: &mut HashMap<ConnId, Line>, most: usize) -> bool {
    if lines.len() < most {
        return true;
    }
    let closing = lines.iter().filter(|(_, line)| line.is_closing());
    let Some(oldest) = closing.map(|(conn, _)| *conn).min() else {
        return false;
    };
    if let Some(line) = lines.remove(&oldest) {
        line.close_now(CloseReason::Refused);
    }
    true
}

async fn serve(
    conn: ConnId,
    peer: PeerAddress,
    connection: Connection,
    send: iroh::endpoint::SendStream,
    mut receive: iroh::endpoint::RecvStream,
    shared: Arc<Shared<HostSession>>,
    lines: Lines,
) {
    {
        let mut lines = lines.lock().unwrap_or_else(PoisonError::into_inner);
        if !make_room(&mut lines, MOST_LINES) {
            tracing::warn!("there are too many connections");
            connection.close(VarInt::from_u32(CloseReason::Refused.code()), b"");
            return;
        }
        lines.insert(conn, Line::new(connection.clone(), send));
    }
    shared.lock().connected(conn, peer, shared.now());
    let messages = async {
        let mut longest = MAX_HELLO;
        while let Some(bytes) = line::read(&mut receive, longest).await {
            shared.lock().receive(conn, &bytes, shared.now());
            longest = MAX_CLIENT_MESSAGE;
        }
    };
    let packets = async {
        while let Ok(bytes) = connection.read_datagram().await {
            shared.lock().receive_packet(conn, &bytes, shared.now());
        }
    };
    tokio::select! {
        () = messages => {}
        () = packets => {}
    }
    let reason = line::end_of(&connection).await;
    shared.lock().disconnected(conn, reason, shared.now());
    lines.lock().unwrap_or_else(PoisonError::into_inner).remove(&conn);
}

/// Lets the time of the session go on, and sends what it wants to send.
async fn drive(shared: Arc<Shared<HostSession>>, lines: Lines, own: Vec<RelayUrl>) {
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut ways: HashMap<ConnId, Way> = HashMap::new();
    let mut looked = Instant::now();
    loop {
        let ticked = tokio::select! {
            _ = tick.tick() => true,
            () = shared.wake.notified() => false,
        };
        let mut places = Vec::new();
        if looked.elapsed() > LOOK {
            looked = Instant::now();
            places = tell_ways(&lines, &mut ways);
        }
        let mut outputs = Vec::new();
        {
            let lines = lines.lock().unwrap_or_else(PoisonError::into_inner);
            // not with a guard: it would wake this up again and again
            let mut session = shared.session.lock().unwrap_or_else(PoisonError::into_inner);
            for (conn, place) in places {
                session.set_place(conn, place);
            }
            if ticked {
                for (conn, line) in lines.iter() {
                    session.set_line(*conn, line.waiting(), line.round_trip());
                    session.set_route(*conn, route(line.way(), &own));
                }
                session.update(shared.now());
            }
            while let Some(output) = session.next_output() {
                outputs.push(output);
            }
        }
        let lines = lines.lock().unwrap_or_else(PoisonError::into_inner);
        for output in outputs {
            match output {
                HostOutput::Message { conn, bytes } => {
                    if let Some(line) = lines.get(&conn) {
                        line.send_message(bytes);
                    }
                }
                HostOutput::Packet { conn, bytes } => {
                    if let Some(line) = lines.get(&conn) {
                        line.send_packet(bytes);
                    }
                }
                HostOutput::Close { conn, reason } => {
                    if let Some(line) = lines.get(&conn) {
                        line.close(reason);
                    }
                }
            }
        }
    }
}

/// How much may go there. Until a way is chosen it may be a public relay.
fn route(way: Option<Way>, own: &[RelayUrl]) -> Route {
    match way {
        Some(Way::Straight) => Route::Straight,
        Some(Way::Relay(relay)) if own.contains(&relay) => Route::Own,
        _ => Route::Public,
    }
}

/// Writes into the log by which way each connection goes, when it's another one than before. Gives the places of those who are reached
/// straight from now on: nobody knows where they are who came through a relay.
fn tell_ways(lines: &Lines, ways: &mut HashMap<ConnId, Way>) -> Vec<(ConnId, [u8; 16])> {
    let mut places = Vec::new();
    let lines = lines.lock().unwrap_or_else(PoisonError::into_inner);
    ways.retain(|conn, _| lines.contains_key(conn));
    for (conn, line) in lines.iter() {
        if let Some(way) = line.way()
            && ways.get(conn) != Some(&way)
        {
            let round_trip = line.round_trip();
            tracing::info!(conn = conn.0, %way, round_trip, "the way to a player");
            ways.insert(*conn, way);
            let place = line.address().and_then(door::place_of);
            places.extend(place.map(|place| (*conn, place)));
        }
    }
    places
}

/// Keeps the note in the directory right: when the relay changes, and before it's forgotten.
async fn keep_listed(
    directory: Directory,
    code: SessionCode,
    endpoint: Endpoint,
    listing: Arc<AtomicU8>,
    mut near: Near,
) {
    let mut address = endpoint.watch_addr();
    loop {
        let own = endpoint.addr();
        let own = match &*near.borrow_and_update() {
            Some(near) => EndpointAddr::new(own.id).with_relay_url(near.clone()),
            None => own,
        };
        let next = if own.is_empty() {
            RETRIED
        } else if directory.publish(code, &own).await {
            listing.store(Listing::Listed as u8, Ordering::Relaxed);
            RENEWED
        } else {
            listing.store(Listing::Failed as u8, Ordering::Relaxed);
            RETRIED
        };
        tokio::select! {
            () = tokio::time::sleep(next) => {}
            // when nobody looks for one any more, the note is only renewed
            Ok(()) = near.changed() => {}
            changed = address.updated() => {
                if changed.is_err() {
                    return;
                }
                // several changes come together
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
    }
}

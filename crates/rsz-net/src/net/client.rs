// SPDX-License-Identifier: MPL-2.0
//! Somebody who joins, on the network.

use super::directory::{Directory, LookupError};
use super::line::{self, Line};
use super::*;
use crate::channel::ChannelRule;
use crate::client::{ClientConfig, ClientOutput, ClientSession, Ended};
use crate::code::{Invitation, SessionCode};
use crate::motion::Playout;
use crate::wire::MAX_HOST_MESSAGE;
use iroh::{EndpointAddr, EndpointId, RelayUrl, TransportAddr};
use std::sync::Arc;

/// Whoever has a link waits so long for the relays of the host, and then does without them.
const RELAYS_WITHIN: Duration = Duration::from_secs(3);

/// Who joins, and where.
#[derive(Clone, Debug)]
pub struct JoinConfig {
    pub invitation: Invitation,
    /// The version of the game, for the player to read.
    pub build: String,
    pub name: String,
    pub password: Option<String>,
    pub playout: Playout,
    /// The channels this build of the game knows.
    pub channels: Vec<ChannelRule>,
    pub net: NetConfig,
}

impl JoinConfig {
    /// Joins by an invitation with everything else as it usually is.
    pub fn new(invitation: Invitation, name: &str) -> Self {
        let ClientConfig {
            build,
            playout,
            channels,
            ..
        } = ClientConfig::default();
        Self {
            invitation,
            build,
            name: name.to_owned(),
            password: None,
            playout,
            channels,
            net: NetConfig::default(),
        }
    }
}

/// The connection of the moment. One which was given up may still tell of its end: that's of no interest any more.
#[derive(Default)]
pub(super) struct Current {
    number: u64,
    pub(super) line: Option<Line>,
}

/// A session somebody else hosts. Dropping it breaks the connection; `close()` says goodbye.
pub struct Client {
    shared: Arc<Shared<ClientSession>>,
    pub(super) current: Arc<Mutex<Current>>,
    endpoint: Endpoint,
    key: SecretKey,
    runtime: Option<Runtime>,
}

struct Way {
    endpoint: Endpoint,
    directory: Option<Directory>,
    invitation: Invitation,
}

impl Client {
    /// Begins to join. Everything which comes of it is an event of the session.
    pub fn join(config: JoinConfig) -> Result<Self, OpenError> {
        let runtime = runtime("rsz-net client")?;
        let key = config
            .net
            .key
            .map_or_else(SecretKey::generate, |key| SecretKey::from_bytes(&key));
        let endpoint = runtime.block_on(endpoint(&config.net, key.clone(), false))?;
        let session = ClientSession::new(
            ClientConfig {
                build: config.build,
                name: config.name,
                password: config.password,
                identity: *key.public().as_bytes(),
                playout: config.playout,
                channels: config.channels,
                ..ClientConfig::default()
            },
            0.0,
        );
        let shared = Arc::new(Shared::new(session, Instant::now()));
        let current = Arc::new(Mutex::new(Current::default()));
        let directory = {
            let _inside = runtime.enter();
            Directory::new(&config.net, &endpoint)?
        };
        let way = Way {
            endpoint: endpoint.clone(),
            directory,
            invitation: config.invitation,
        };
        runtime.spawn(drive(shared.clone(), current.clone(), Arc::new(way)));
        Ok(Self {
            shared,
            current,
            endpoint,
            key,
            runtime: Some(runtime),
        })
    }

    /// The session as it is at this moment. To be held only for a moment.
    pub fn lock(&self) -> SessionGuard<'_, ClientSession> {
        let now = self.shared.now();
        let mut session = self.shared.lock();
        session.update(now);
        session
    }

    /// The secret key, for the next time: by it the host knows the player again.
    pub fn key(&self) -> [u8; 32] {
        self.key.to_bytes()
    }

    /// Bytes in UDP sent and received over the present connection.
    pub fn traffic(&self) -> (u64, u64) {
        let current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        current.line.as_ref().map_or((0, 0), |line| {
            let stats = line.connection().stats();
            (stats.udp_tx.bytes, stats.udp_rx.bytes)
        })
    }

    /// Leaves the session. Takes two seconds at most.
    pub fn close(mut self) {
        self.shared.lock().leave();
        if let Some(runtime) = self.runtime.take() {
            runtime.block_on(async {
                let gone = async {
                    let line = || {
                        let current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
                        current.line.as_ref().map(|line| line.connection().clone())
                    };
                    if let Some(connection) = line() {
                        connection.closed().await;
                    }
                    self.endpoint.close().await;
                };
                let _ = tokio::time::timeout(LAST_WORDS, gone).await;
            });
            runtime.shutdown_background();
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

/// Lets the time of the session go on, and does what it wants.
async fn drive(shared: Arc<Shared<ClientSession>>, current: Arc<Mutex<Current>>, way: Arc<Way>) {
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let ticked = tokio::select! {
            _ = tick.tick() => true,
            () = shared.wake.notified() => false,
        };
        let mut current_line = current.lock().unwrap_or_else(PoisonError::into_inner);
        // not with a guard: it would wake this up again and again
        let mut session = shared.session.lock().unwrap_or_else(PoisonError::into_inner);
        if ticked {
            if let Some(line) = &current_line.line {
                session.set_backlog(line.waiting());
            }
            session.update(shared.now());
        }
        while let Some(output) = session.next_output() {
            match (output, &current_line.line) {
                (ClientOutput::Connect, _) => {
                    current_line.number += 1;
                    current_line.line = None;
                    tokio::spawn(connect(
                        current_line.number,
                        shared.clone(),
                        current.clone(),
                        way.clone(),
                    ));
                }
                (ClientOutput::Message(bytes), Some(line)) => line.send_message(bytes),
                (ClientOutput::Packet(bytes), Some(line)) => line.send_packet(bytes),
                (ClientOutput::Close(reason), Some(line)) => line.close(reason),
                (_, None) => {}
            }
        }
    }
}

impl Way {
    /// The relays the host is at, by its note in the directory: a link has only addresses, and there may be no way straight to them.
    async fn relays_of(&self, host: [u8; 32]) -> Vec<RelayUrl> {
        let Some(directory) = &self.directory else {
            return Vec::new();
        };
        let look = async {
            // it takes some tenths of a second on purpose
            let code = tokio::task::spawn_blocking(move || SessionCode::of_host(&host));
            directory.look_up(code.await.ok()?).await.ok()
        };
        let found = tokio::time::timeout(RELAYS_WITHIN, look).await.ok().flatten();
        found.map_or_else(Vec::new, |found| found.relay_urls().cloned().collect())
    }

    async fn find(&self) -> Result<EndpointAddr, Ended> {
        match &self.invitation {
            Invitation::Direct { host, addresses } => {
                let id = EndpointId::from_bytes(host).map_err(|_| Ended::Unreachable)?;
                let straight = addresses.iter().copied().map(TransportAddr::Ip);
                let relays = self.relays_of(*host).await;
                Ok(EndpointAddr::from_parts(
                    id,
                    straight.chain(relays.into_iter().map(TransportAddr::Relay)),
                ))
            }
            Invitation::Code(code) => {
                let Some(directory) = &self.directory else {
                    return Err(Ended::NoDirectory);
                };
                directory.look_up(*code).await.map_err(|error| match error {
                    LookupError::Unreachable => Ended::NoDirectory,
                    LookupError::NotThere => Ended::Unreachable,
                })
            }
        }
    }
}

/// Makes a connection, and reads from it to its end.
async fn connect(
    number: u64,
    shared: Arc<Shared<ClientSession>>,
    current: Arc<Mutex<Current>>,
    way: Arc<Way>,
) {
    let connected = async {
        let address = way.find().await?;
        let host = *address.id.as_bytes();
        let connection = line::soon(way.endpoint.connect(address, ALPN))
            .await
            .ok_or(Ended::Unreachable)?;
        let streams = line::soon(connection.open_bi()).await.ok_or(Ended::NoAnswer)?;
        Ok::<_, Ended>((host, connection, streams))
    };
    let (host, connection, (send, mut receive)) = match connected.await {
        Ok(connected) => connected,
        Err(why) => {
            if current.lock().unwrap_or_else(PoisonError::into_inner).number == number {
                shared.lock().connect_failed(why, shared.now());
            }
            return;
        }
    };
    {
        let mut current = current.lock().unwrap_or_else(PoisonError::into_inner);
        if current.number != number {
            return;
        }
        current.line = Some(Line::new(connection.clone(), send));
        let mut session = shared.lock();
        session.set_host(host);
        session.connected(shared.now());
    }
    let is_current = || current.lock().unwrap_or_else(PoisonError::into_inner).number == number;
    let messages = async {
        while let Some(bytes) = line::read(&mut receive, MAX_HOST_MESSAGE).await {
            if !is_current() {
                return;
            }
            shared.lock().receive(&bytes, shared.now());
        }
    };
    let packets = async {
        while let Ok(bytes) = connection.read_datagram().await {
            if !is_current() {
                return;
            }
            shared.lock().receive_packet(&bytes, shared.now());
        }
    };
    tokio::select! {
        () = messages => {}
        () = packets => {}
    }
    let reason = line::end_of(&connection).await;
    if is_current() {
        shared.lock().disconnected(reason, shared.now());
    }
}

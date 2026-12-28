// SPDX-License-Identifier: MPL-2.0
//! The sessions over iroh: QUIC between two public keys, straight where it can be and through a relay where it can't.
//!
//! `Host` and `Client` run a session on threads of their own and never wait for the network: the game takes the session with
//! `lock()`, tells it what there is to tell, takes the events, and gives it back.

mod client;
mod directory;
mod door;
mod host;
mod line;
mod nearby;
mod nearest;

pub use client::{Client, JoinConfig};
pub use host::{Host, Listing, Traffic};
pub use nearby::{Found, Nearby, NearbyError, PORTS, Search};

use crate::text::Sentence;
use iroh::endpoint::{Endpoint, IdleTimeout, PortmapperConfig, QuicTransportConfig, VarInt, presets};
use iroh::{NetReportConfig, RelayMode, RelayUrl, SecretKey};
use std::net::{Ipv4Addr, SocketAddr};
use std::ops::{Deref, DerefMut};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tokio::runtime::Runtime;
use tokio::sync::Notify;

/// The versions of the protocol tell each other apart themselves, and say so to the player: here it's always the same name.
const ALPN: &[u8] = b"ruszyna-session";
/// How often a session goes on without anything having come.
const TICK: Duration = Duration::from_millis(10);
/// A line is lost after this time without a sign of life ...
const SILENCE: Duration = Duration::from_secs(15);
const KEEP_ALIVE: Duration = Duration::from_secs(4);
/// ... and a handshake which takes longer comes to nothing.
const HANDSHAKE: Duration = Duration::from_secs(10);
/// The last words have to be through by then.
const LAST_WORDS: Duration = Duration::from_secs(2);
/// A line which is to be closed is closed after this time even if the other side reads nothing of what waits before the last words.
/// Through a slow relay that takes some seconds.
const CLOSED_WITHIN: Duration = Duration::from_secs(5);

/// How far a host can be reached, and a client reaches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reach {
    /// Only this computer: for tests, and for two games side by side. Nothing leaves it.
    Localhost,
    /// The local network, and whoever knows the address: nobody is asked for anything. Behind a router a port has to be opened by
    /// hand.
    Local,
    /// Everybody, by a code: with the relays and the directory of iroh, which make the two ends find each other.
    #[default]
    Internet,
}

/// How to get on the network.
#[derive(Clone)]
pub struct NetConfig {
    pub reach: Reach,
    /// The UDP port. None: any free one.
    pub port: Option<u16>,
    /// The secret key of this game or server. None: a new one. A client is known to the host by its key, so with the same one it gets its
    /// place back; the code of a host follows from its key, so with the same one the code stays.
    pub key: Option<[u8; 32]>,
    /// The address (URL) of the directory where the codes are kept. None: the one of iroh for `Reach::Internet`, and otherwise none, so there
    /// are no codes.
    pub directory: Option<String>,
    /// Never straight, only through a relay: to try how a session is for those who have no other way.
    pub only_relayed: bool,
    /// Relays of our own (URLs): they come before the public ones of iroh, which stay for the case that ours don't answer. One which is no
    /// URL is left out.
    pub relays: Vec<String>,
}

/// The relays of RuSzyna, for everybody who plays it. `docs/RELAY.md` says how one is set up.
pub const OWN_RELAYS: &[&str] = &["https://relay.debondor.com:8443/"];

impl Default for NetConfig {
    fn default() -> Self {
        Self {
            reach: Reach::default(),
            port: None,
            key: None,
            directory: None,
            only_relayed: false,
            relays: OWN_RELAYS.iter().map(|&relay| relay.to_owned()).collect(),
        }
    }
}

impl NetConfig {
    /// Those of [`NetConfig::relays`] which are relays.
    fn own_relays(&self) -> Vec<RelayUrl> {
        let read = |relay: &String| {
            relay
                .parse()
                .inspect_err(|error| tracing::warn!(%error, relay, "this is no relay"))
                .ok()
        };
        self.relays.iter().filter_map(read).collect()
    }
}

impl std::fmt::Debug for NetConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        // the key is nobody's business
        f.debug_struct("NetConfig")
            .field("reach", &self.reach)
            .field("port", &self.port)
            .field("directory", &self.directory)
            .field("only_relayed", &self.only_relayed)
            .field("relays", &self.relays)
            .finish_non_exhaustive()
    }
}

/// The network can't be used at all.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the network can't be opened: {0}")]
pub struct OpenError(String);

impl OpenError {
    fn of(error: impl std::fmt::Display) -> Self {
        Self(error.to_string())
    }

    /// What to say to the player.
    pub fn sentence(&self) -> Sentence {
        Sentence::new("net.open.socket").with("reason", &self.0)
    }
}

/// A session which the threads of the network and the game share.
struct Shared<S> {
    session: Mutex<S>,
    /// Something may have to go out.
    wake: Notify,
    start: Instant,
}

impl<S> Shared<S> {
    fn new(session: S, start: Instant) -> Self {
        Self {
            session: Mutex::new(session),
            wake: Notify::new(),
            start,
        }
    }

    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    fn lock(&self) -> SessionGuard<'_, S> {
        // a panic of the game while it had the session doesn't take the others with it
        let session = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        SessionGuard {
            session,
            wake: &self.wake,
        }
    }
}

/// The session, for as long as this is held: only for a moment, the network waits for it. What is to be sent goes out when it's
/// dropped.
pub struct SessionGuard<'a, S> {
    session: MutexGuard<'a, S>,
    wake: &'a Notify,
}

impl<S> Deref for SessionGuard<'_, S> {
    type Target = S;
    fn deref(&self) -> &S {
        &self.session
    }
}

impl<S> DerefMut for SessionGuard<'_, S> {
    fn deref_mut(&mut self) -> &mut S {
        &mut self.session
    }
}

impl<S> Drop for SessionGuard<'_, S> {
    fn drop(&mut self) {
        self.wake.notify_one();
    }
}

fn runtime(name: &str) -> Result<Runtime, OpenError> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name(name)
        .enable_all()
        .build()
        .map_err(OpenError::of)
}

fn transport() -> QuicTransportConfig {
    QuicTransportConfig::builder()
        .max_idle_timeout(IdleTimeout::try_from(SILENCE).ok())
        .keep_alive_interval(KEEP_ALIVE)
        // one stream for everything in its order, and datagrams
        .max_concurrent_bidi_streams(VarInt::from_u32(1))
        .max_concurrent_uni_streams(VarInt::from_u32(0))
        // what is on its way in the memory of the line counts for nobody, so there shouldn't be much of it
        .send_window(256 * 1024)
        .stream_receive_window(VarInt::from_u32(1024 * 1024))
        .receive_window(VarInt::from_u32(1024 * 1024))
        .datagram_receive_buffer_size(Some(256 * 1024))
        .datagram_send_buffer_size(64 * 1024)
        .build()
}

/// Opens the socket. `listens`: for a host, which others find by its key as well.
async fn endpoint(config: &NetConfig, key: SecretKey, listens: bool) -> Result<Endpoint, OpenError> {
    let port = config.port.unwrap_or(0);
    let builder = match config.reach {
        Reach::Localhost => Endpoint::builder(presets::Minimal)
            .clear_ip_transports()
            .bind_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
            .map_err(OpenError::of)?,
        Reach::Local | Reach::Internet => {
            let builder = if config.reach == Reach::Local {
                Endpoint::builder(presets::Minimal)
            } else {
                Endpoint::builder(presets::N0)
            };
            if port == 0 {
                builder
            } else {
                builder
                    .bind_addr(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)))
                    .map_err(OpenError::of)?
            }
        }
    };
    let builder = match config.reach {
        Reach::Localhost | Reach::Local => builder
            .relay_mode(RelayMode::Disabled)
            .clear_address_lookup()
            .portmapper_config(PortmapperConfig::Disabled)
            .net_report_config(NetReportConfig::minimal()),
        Reach::Internet if listens => builder,
        // a client is found by nobody: it's the one who calls
        Reach::Internet => builder
            .clear_address_lookup()
            .address_lookup(iroh::address_lookup::PkarrResolver::n0_dns())
            .address_lookup(iroh::address_lookup::DnsAddressLookup::n0_dns()),
    };
    let builder = if config.reach == Reach::Internet {
        let public = iroh::defaults::prod::default_relay_map();
        let own = config.own_relays().into_iter();
        builder.relay_mode(RelayMode::Custom(
            public.urls::<Vec<_>>().into_iter().chain(own).collect(),
        ))
    } else {
        builder
    };
    let builder = if config.only_relayed {
        builder.clear_ip_transports()
    } else {
        builder
    };
    let builder = builder.secret_key(key).transport_config(transport());
    let builder = if listens {
        builder.alpns(vec![ALPN.to_vec()])
    } else {
        builder
    };
    builder.bind().await.map_err(OpenError::of)
}

/// A number nobody can guess.
fn random_number() -> u64 {
    let bytes = SecretKey::generate().to_bytes();
    u64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ])
}

#[cfg(test)]
mod tests;

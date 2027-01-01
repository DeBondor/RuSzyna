// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/phoneserver.cpp, application/lanaddresses.cpp
//! Small HTTP/SSE server for the phone/tablet view on a dedicated thread, plus LAN interface discovery and peer filtering.

use std::cell::RefCell;
use std::collections::HashSet;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener as StdTcpListener};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use socket2::{Domain, Protocol, SockAddr, Socket, TcpKeepalive, Type};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};

use super::crypto;

/// Maximum number of cab screens a device can watch (0..63).
pub const MOST_SCREENS: usize = 64;
/// Maximum number of devices watching the same screen (or the timetable) at once.
pub const MOST_PER_SCREEN: usize = 3;
/// Maximum queued touches waiting for [`PhoneServer::take_touches`].
pub const MOST_TOUCHES: usize = 32;
/// Default HTTP port (`remotetimetable.port`).
pub const DEFAULT_PORT: u16 = 7424;

/// Maximum length of the client page identifier `me=...`.
const LONGEST_NAME: usize = 32;
/// Requests with headers longer than this are dropped immediately.
const LONGEST_REQUEST: usize = 8 * 1024;
/// Maximum total concurrent TCP connections.
const MOST_CONNECTIONS: usize = 64;
/// Maximum concurrent SSE event streams (leaving room for pages and images).
const MOST_STREAMS: usize = 48;
/// Maximum concurrent connections from a single IPv4 address.
const MOST_PER_DEVICE: usize = 12;
/// A device watching has nothing to say: a stream which sends more than this is closed.
const MOST_HEARD: usize = 4 * 1024;
/// Maximum queued outgoing messages per SSE stream before dropping a slow consumer.
const LONGEST_QUEUE: usize = 32;
/// Timeout for sending a non-streaming HTTP reply.
const REPLY_TIME: Duration = Duration::from_secs(10);
/// Keepalive SSE comment interval.
const PING_TIME: Duration = Duration::from_secs(10);

/// Substrings of virtual/tunnel interface names no phone reaches this computer through.
const VIRTUAL_PARTS: [&str; 11] = [
    "vethernet",
    "wsl",
    "hyper-v",
    "virtualbox",
    "vmware",
    "docker",
    "vpn",
    "tailscale",
    "zerotier",
    "hamachi",
    "wireguard",
];
/// Prefixes of virtual/tunnel interface names.
const VIRTUAL_PREFIXES: [&str; 9] = ["veth", "br-", "virbr", "tun", "tap", "wg", "ppp", "zt", "vmnet"];

/// A local IPv4 address to show in the UI / QR code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanAddress {
    /// Dotted IPv4 address.
    pub ip: String,
    /// Human-readable adapter name.
    pub adapter: String,
}

/// An interface reported by the operating system before filtering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanCandidate {
    /// IPv4 address in host byte order (MSB is first octet).
    pub ip: u32,
    /// Adapter name.
    pub adapter: String,
    /// Adapter description, empty when unavailable.
    pub description: String,
    /// Whether this adapter has a default gateway.
    pub has_gateway: bool,
}

fn is_private_ipv4(ip: u32) -> bool {
    (ip >> 24) == 10 || (ip >> 20) == 0xac1 || (ip >> 16) == 0xc0a8
}

/// Whether an IPv4 address (host byte order) is loopback, private RFC1918, or link-local (`127/8`, `10/8`, `172.16/12`, `192.168/16`,
/// `169.254/16`).
pub fn is_local_peer(ip: u32) -> bool {
    is_private_ipv4(ip) || (ip >> 24) == 127 || (ip >> 16) == 0xa9fe
}

fn is_virtual(candidate: &LanCandidate) -> bool {
    let name = candidate.adapter.to_ascii_lowercase();
    let desc = candidate.description.to_ascii_lowercase();
    // Hyper-V external switch carrying the machine's own network has a gateway.
    if candidate.has_gateway && name.starts_with("vethernet") && !name.contains("wsl") {
        return false;
    }
    VIRTUAL_PARTS
        .iter()
        .any(|part| name.contains(part) || desc.contains(part))
        || VIRTUAL_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

fn dotted(ip: u32) -> String {
    format!(
        "{}.{}.{}.{}",
        ip >> 24,
        (ip >> 16) & 0xff,
        (ip >> 8) & 0xff,
        ip & 0xff
    )
}

/// Picks private IPv4 addresses worth showing: drops virtual/tunnel adapters unless nothing else exists, and puts interfaces with a
/// gateway first.
pub fn choose_addresses(candidates: &[LanCandidate]) -> Vec<LanAddress> {
    let mut usable: Vec<&LanCandidate> = candidates.iter().filter(|c| is_private_ipv4(c.ip)).collect();
    if usable.iter().any(|c| !is_virtual(c)) {
        usable.retain(|c| !is_virtual(c));
    }
    let mut with_gw = Vec::new();
    let mut without_gw = Vec::new();
    for c in usable {
        if c.has_gateway {
            with_gw.push(c);
        } else {
            without_gw.push(c);
        }
    }
    with_gw
        .into_iter()
        .chain(without_gw)
        .map(|c| LanAddress {
            ip: dotted(c.ip),
            adapter: c.adapter.clone(),
        })
        .collect()
}

/// Discovers usable local IPv4 addresses of this machine via `netdev`.
pub fn lan_addresses() -> Vec<LanAddress> {
    let mut candidates = Vec::new();
    for iface in netdev::get_interfaces() {
        if !iface.is_up() || iface.is_loopback() {
            continue;
        }
        let adapter = iface.friendly_name.clone().unwrap_or_else(|| iface.name.clone());
        let description = iface.description.clone().unwrap_or_default();
        let has_gateway = iface.gateway.is_some();
        for ipv4 in &iface.ipv4 {
            candidates.push(LanCandidate {
                ip: u32::from(ipv4.addr()),
                adapter: adapter.clone(),
                description: description.clone(),
                has_gateway,
            });
        }
    }
    choose_addresses(&candidates)
}

/// What a device must know to access the server (both carried in the QR code).
#[derive(Clone, Default)]
pub struct PhoneSecrets {
    /// Query token `t=...` required on every request when non-empty.
    pub token: String,
    /// 32-byte symmetric key for XSalsa20-Poly1305. Empty disables encryption (tests only).
    pub key: Vec<u8>,
}

/// The secrets themselves never get into a log, whatever is written out.
impl std::fmt::Debug for PhoneSecrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PhoneSecrets(..)")
    }
}

/// Timeouts used by [`PhoneServer`].
#[derive(Clone, Copy, Debug)]
pub struct PhoneTimes {
    /// Maximum wait for HTTP request headers.
    pub request: Duration,
    /// Maximum age since last [`PhoneServer::take_touches`] before new touches are refused and stale ones dropped.
    pub touch: Duration,
    /// Maximum wait for a peer to accept outgoing stream bytes before dropping it.
    pub lost: Duration,
}

impl Default for PhoneTimes {
    fn default() -> Self {
        Self {
            request: Duration::from_millis(3000),
            touch: Duration::from_millis(1000),
            lost: Duration::from_secs(20),
        }
    }
}

/// A touch on a cab screen image, 0 to 1 from its top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhoneTouch {
    /// Monitor index (0..63).
    pub screen: usize,
    /// Horizontal position, 0..=1.
    pub x: f32,
    /// Vertical position, 0..=1.
    pub y: f32,
}

/// Closure producing JPEG bytes on the server thread.
pub type PictureMaker = Box<dyn FnOnce() -> Result<Vec<u8>, String> + Send + 'static>;

struct Handover {
    touches: Vec<PhoneTouch>,
    taken: Instant,
    dropping: usize,
    failures: Vec<String>,
    last_failure: String,
}

struct Shared {
    watched: AtomicU64,
    waiting: AtomicU64,
    devices: AtomicUsize,
    /// The server is about to end: images which still wait to be made are let go, so that nobody waits for them.
    closing: AtomicBool,
    handover: Mutex<Handover>,
}

impl Shared {
    fn new() -> Self {
        Self {
            watched: AtomicU64::new(0),
            waiting: AtomicU64::new(0),
            devices: AtomicUsize::new(0),
            closing: AtomicBool::new(false),
            handover: Mutex::new(Handover {
                touches: Vec::new(),
                taken: Instant::now(),
                dropping: 0,
                failures: Vec::new(),
                last_failure: String::new(),
            }),
        }
    }

    fn failed(&self, reason: String) {
        let mut h = self.handover.lock().unwrap_or_else(PoisonError::into_inner);
        if reason == h.last_failure || h.failures.len() >= LONGEST_QUEUE {
            return;
        }
        h.last_failure = reason.clone();
        h.failures.push(reason);
    }
}

enum HubCmd {
    Timetable(String),
    State(String),
    Screens(String),
    FullNote(String),
    DropFrames,
    Frame { screen: usize, make: PictureMaker },
}

/// The running phone HTTP/SSE server on its own background thread. Dropping it closes the port and joins the thread.
pub struct PhoneServer {
    port: u16,
    rejected: Vec<String>,
    touch: Duration,
    shared: Arc<Shared>,
    cmd_tx: mpsc::UnboundedSender<HubCmd>,
    shutdown: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl PhoneServer {
    /// Returns `asked` when it is a valid port (1..=65535), otherwise [`DEFAULT_PORT`] (7424).
    pub fn port_of(asked: i32) -> u16 {
        u16::try_from(asked)
            .ok()
            .filter(|&port| port >= 1)
            .unwrap_or(DEFAULT_PORT)
    }

    /// Starts the server on the first free port in `port .. port + attempts` (`port == 0` lets the OS pick a free port).
    /// When `local_only` is true, binds `127.0.0.1` only (used by tests so no firewall prompt opens); only then may a secret be left out.
    pub fn start(
        port: u16,
        attempts: usize,
        page: String,
        local_only: bool,
        secrets: PhoneSecrets,
        times: PhoneTimes,
    ) -> Result<Self, String> {
        if !local_only && (secrets.token.is_empty() || secrets.key.len() != crypto::KEY_BYTES) {
            return Err("the network is served only with a token and a key".to_owned());
        }
        let addr = if local_only {
            Ipv4Addr::LOCALHOST
        } else {
            Ipv4Addr::UNSPECIFIED
        };
        let mut rejected = Vec::new();
        let mut bound = None;
        for attempt in 0..attempts {
            let Some(try_port) = port.checked_add(attempt as u16) else {
                break;
            };
            match bind_listener(addr, try_port) {
                Ok(listener) => {
                    bound = Some(listener);
                    break;
                }
                Err(reason) => rejected.push(reason),
            }
        }
        let Some(std_listener) = bound else {
            return Err(rejected.join("; "));
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .map_err(|error| format!("no runtime for the phone server: {error}"))?;
        let actual_port = std_listener
            .local_addr()
            .map_err(|error| format!("local_addr: {error}"))?
            .port();

        let shared = Arc::new(Shared::new());
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (shutdown_tx, shutdown_rx) = oneshot::channel();
        let shared_thread = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("rsz-phone".to_owned())
            .spawn(move || {
                let hub = Hub::new(page, secrets, times, shared_thread);
                run_server(&runtime, std_listener, hub, cmd_rx, shutdown_rx);
            })
            .map_err(|error| format!("no thread for phone server: {error}"))?;

        Ok(Self {
            port: actual_port,
            rejected,
            touch: times.touch,
            shared,
            cmd_tx,
            shutdown: Some(shutdown_tx),
            thread: Some(thread),
        })
    }

    /// The TCP port actually listened on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Reasons why earlier ports before [`Self::port`] could not be bound.
    pub fn rejected(&self) -> &[String] {
        &self.rejected
    }

    /// Publishes a one-line timetable JSON snapshot (sent only when changed).
    pub fn publish_timetable(&self, json: String) {
        let _ = self.cmd_tx.send(HubCmd::Timetable(json));
    }

    /// Publishes a one-line state JSON snapshot (sent only when changed).
    pub fn publish_state(&self, json: String) {
        let _ = self.cmd_tx.send(HubCmd::State(json));
    }

    /// Publishes the list of screen names (sent only when changed).
    pub fn publish_screens(&self, names: &[String]) {
        let text = serde_json::to_string(names).unwrap_or_else(|_| "[]".to_owned());
        let _ = self.cmd_tx.send(HubCmd::Screens(text));
    }

    /// Publishes the localized JSON string sent to a refused 4th device.
    pub fn publish_full_note(&self, json: String) {
        let _ = self.cmd_tx.send(HubCmd::FullNote(json));
    }

    /// Forgets all cached screen images and queued touches (used when switching cabs).
    pub fn drop_frames(&self) {
        {
            let mut h = self
                .shared
                .handover
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            h.touches.clear();
            h.dropping += 1;
        }
        let _ = self.cmd_tx.send(HubCmd::DropFrames);
    }

    /// Queues a new frame for `screen`, produced by `make` on the server thread.
    pub fn publish_frame(&self, screen: usize, make: PictureMaker) {
        if screen >= MOST_SCREENS {
            return;
        }
        let bit = 1_u64 << screen;
        self.shared.waiting.fetch_or(bit, Ordering::AcqRel);
        if self.cmd_tx.send(HubCmd::Frame { screen, make }).is_err() {
            self.shared.waiting.fetch_and(!bit, Ordering::AcqRel);
        }
    }

    /// False while the previous frame for `screen` is still waiting to be encoded on the server thread.
    pub fn ready(&self, screen: usize) -> bool {
        screen < MOST_SCREENS && (self.shared.waiting.load(Ordering::Acquire) & (1_u64 << screen)) == 0
    }

    /// Bitmask of screens currently watched by at least one device.
    pub fn watched(&self) -> u64 {
        self.shared.watched.load(Ordering::Acquire)
    }

    /// Number of distinct IPv4 devices currently connected to the SSE stream.
    pub fn devices(&self) -> usize {
        self.shared.devices.load(Ordering::Acquire)
    }

    /// Takes touches queued since the last call. To be called all the time: left alone for [`PhoneTimes::touch`], the server refuses
    /// touches and lets go of those it has.
    pub fn take_touches(&self) -> Vec<PhoneTouch> {
        let now = Instant::now();
        let mut h = self
            .shared
            .handover
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut touches = std::mem::take(&mut h.touches);
        let prev = std::mem::replace(&mut h.taken, now);
        if now.saturating_duration_since(prev) > self.touch {
            touches.clear();
        }
        touches
    }

    /// Takes server-side error messages recorded since the last call.
    pub fn take_failures(&self) -> Vec<String> {
        let mut h = self
            .shared
            .handover
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut h.failures)
    }
}

impl Drop for PhoneServer {
    fn drop(&mut self) {
        self.shared.closing.store(true, Ordering::Release);
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn bind_listener(addr: Ipv4Addr, port: u16) -> Result<StdTcpListener, String> {
    let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))
        .map_err(|error| format!("port {port}: {error}"))?;
    #[cfg(unix)]
    socket
        .set_reuse_address(true)
        .map_err(|error| format!("port {port}: {error}"))?;
    // without it another program could bind the same port and take the connections
    #[cfg(windows)]
    socket
        .set_exclusive_address(true)
        .map_err(|error| format!("port {port}: {error}"))?;
    let sock_addr = SockAddr::from(SocketAddrV4::new(addr, port));
    socket
        .bind(&sock_addr)
        .map_err(|error| format!("port {port}: {error}"))?;
    socket
        .listen(128)
        .map_err(|error| format!("port {port}: {error}"))?;
    socket
        .set_nonblocking(true)
        .map_err(|error| format!("port {port}: {error}"))?;
    Ok(StdTcpListener::from(socket))
}

#[derive(Default)]
struct FrameSlot {
    jpeg: Vec<u8>,
    serial: u64,
}

struct StreamSlot {
    id: u64,
    peer: u32,
    screen: Option<usize>,
    name: String,
    seat: String,
    touched: f64,
    tx: mpsc::Sender<Vec<u8>>,
    /// Goes with the slot, which closes the connection at once, whatever still waits to be sent.
    _open: oneshot::Sender<()>,
}

struct Hub {
    page: String,
    timetable: String,
    state: String,
    screens: String,
    full_note: String,
    frames: Vec<FrameSlot>,
    serial: u64,
    sealed: u64,
    secrets: PhoneSecrets,
    times: PhoneTimes,
    connections: Vec<Connection>,
    next_connection_id: u64,
    /// The nonces of the messages which asked for a stream: each opens one. Only who has the key can add to them.
    asked: HashSet<Vec<u8>>,
    next_stream_id: u64,
    streams: Vec<StreamSlot>,
    shared: Arc<Shared>,
}

impl Hub {
    fn new(page: String, secrets: PhoneSecrets, times: PhoneTimes, shared: Arc<Shared>) -> Self {
        Self {
            page,
            timetable: "{}".to_owned(),
            state: "{}".to_owned(),
            screens: "[]".to_owned(),
            full_note: "\"full\"".to_owned(),
            frames: (0..MOST_SCREENS).map(|_| FrameSlot::default()).collect(),
            serial: 0,
            sealed: 0,
            secrets,
            times,
            connections: Vec::new(),
            next_connection_id: 1,
            asked: HashSet::new(),
            next_stream_id: 1,
            streams: Vec::new(),
            shared,
        }
    }

    fn seal_binary(&mut self, plain: &[u8]) -> Vec<u8> {
        if self.secrets.key.is_empty() {
            plain.to_vec()
        } else {
            self.sealed += 1;
            crypto::seal(plain, &self.secrets.key, self.sealed).unwrap_or_default()
        }
    }

    fn seal_text(&mut self, plain: &str) -> String {
        if self.secrets.key.is_empty() {
            plain.to_owned()
        } else {
            let sealed = self.seal_binary(plain.as_bytes());
            crypto::base64(&sealed)
        }
    }

    fn event(&mut self, name: &str, plain: &str) -> Vec<u8> {
        let data = self.seal_text(plain);
        format!("event: {name}\ndata: {data}\n\n").into_bytes()
    }

    fn count(&mut self) {
        self.streams.retain(|s| !s.tx.is_closed());
        let mut machines = Vec::new();
        let mut watched = 0_u64;
        for s in &self.streams {
            if !machines.contains(&s.peer) {
                machines.push(s.peer);
            }
            if let Some(screen) = s.screen {
                watched |= 1_u64 << screen;
            }
        }
        self.shared.devices.store(machines.len(), Ordering::Release);
        self.shared.watched.store(watched, Ordering::Release);
    }

    fn broadcast(&mut self, message: &[u8]) {
        let mut dropped = false;
        self.streams
            .retain(|stream| match stream.tx.try_send(message.to_vec()) {
                Ok(()) => true,
                Err(_) => {
                    dropped = true;
                    false
                }
            });
        if dropped {
            self.count();
        }
    }

    fn broadcast_screen(&mut self, screen: usize, message: &[u8]) {
        let mut dropped = false;
        self.streams.retain(|stream| {
            if stream.screen != Some(screen) {
                return true;
            }
            match stream.tx.try_send(message.to_vec()) {
                Ok(()) => true,
                Err(_) => {
                    dropped = true;
                    false
                }
            }
        });
        if dropped {
            self.count();
        }
    }

    /// Closes the connection which has the least right to stay, the oldest of its kind. False when all of them watch.
    fn make_room(&mut self) -> bool {
        let places = self.connections.iter().enumerate();
        let least = places
            .filter(|(_, c)| c.stage != Stage::Watches)
            .min_by_key(|(_, c)| (c.stage, c.id));
        let Some((at, _)) = least else { return false };
        self.connections.remove(at);
        true
    }

    fn reached(&mut self, connection: u64, stage: Stage) {
        if let Some(c) = self.connections.iter_mut().find(|c| c.id == connection) {
            c.stage = stage;
        }
    }

    /// The screen and the name of a page which asks for a stream. The token and the address can be heard on the network, so they come
    /// sealed with the key, and the same message a second time opens nothing. Without a key they stand in the address.
    fn watcher_of(&mut self, query: &str) -> Option<(Option<usize>, String)> {
        let name_of = |text: &str| text.chars().take(LONGEST_NAME).collect();
        if self.secrets.key.is_empty() {
            let screen = screen_number(value_of(query, "screen"));
            return Some((screen, name_of(value_of(query, "me"))));
        }
        let sealed = crypto::from_hex(value_of(query, "m"));
        let opened = crypto::open(&sealed, &self.secrets.key)?;
        let wish: serde_json::Value = serde_json::from_slice(&opened).ok()?;
        // no touch and nothing the server itself sends has this field
        let name = name_of(wish.get("watch")?.as_str()?);
        if !self.asked.insert(sealed[..crypto::NONCE_BYTES].to_vec()) {
            return None;
        }
        let screen = wish.get("screen").and_then(serde_json::Value::as_u64);
        let screen = screen.and_then(|number| usize::try_from(number).ok());
        Some((screen.filter(|&number| number < MOST_SCREENS), name))
    }

    fn room_for(&self, watched_screen: Option<usize>) -> bool {
        let mut total = 0;
        let mut same = 0;
        for stream in &self.streams {
            if !stream.tx.is_closed() {
                total += 1;
                if stream.screen == watched_screen {
                    same += 1;
                }
            }
        }
        same < MOST_PER_SCREEN && total < MOST_STREAMS
    }

    fn replace_named(&mut self, page_name: &str) {
        if page_name.is_empty() {
            return;
        }
        let before = self.streams.len();
        self.streams.retain(|s| s.name != page_name);
        if self.streams.len() != before {
            self.count();
        }
    }

    fn remove_stream(&mut self, id: u64) {
        let before = self.streams.len();
        self.streams.retain(|s| s.id != id);
        if self.streams.len() != before {
            self.count();
        }
    }

    fn touch(&mut self, message_hex: &str) -> bool {
        let raw = crypto::from_hex(message_hex);
        let Some(opened) = crypto::open(&raw, &self.secrets.key) else {
            return false;
        };
        let Ok(json) = serde_json::from_slice::<serde_json::Value>(&opened) else {
            return false;
        };
        let Some(obj) = json.as_object() else {
            return false;
        };
        let Some(seat) = obj.get("seat").and_then(|v| v.as_str()) else {
            return false;
        };
        let num = |key: &str| {
            obj.get(key)
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite())
                .unwrap_or(-1.0)
        };
        let x = num("x");
        let y = num("y");
        if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
            return false;
        }
        let n = num("n");
        let req_screen = num("screen");
        let Some(stream) = self
            .streams
            .iter_mut()
            .find(|s| !s.tx.is_closed() && crypto::equal(s.seat.as_bytes(), seat.as_bytes()))
        else {
            return false;
        };
        let Some(screen) = stream.screen else {
            return false;
        };
        if req_screen != screen as f64 || self.frames[screen].jpeg.is_empty() || n <= stream.touched {
            return false;
        }
        stream.touched = n;
        let mut h = self
            .shared
            .handover
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if h.dropping > 0
            || h.touches.len() >= MOST_TOUCHES
            || Instant::now().saturating_duration_since(h.taken) > self.times.touch
        {
            return false;
        }
        h.touches.push(PhoneTouch {
            screen,
            x: x as f32,
            y: y as f32,
        });
        true
    }
}

struct WaitingGuard {
    shared: Arc<Shared>,
    bit: u64,
}

impl Drop for WaitingGuard {
    fn drop(&mut self) {
        self.shared.waiting.fetch_and(!self.bit, Ordering::AcqRel);
    }
}

/// How far a connection has come. Without room the first of these goes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    /// It hasn't shown the token.
    Unknown,
    /// It has, which may have been heard on the network.
    Known,
    /// It has shown the key and watches.
    Watches,
}

struct Connection {
    id: u64,
    peer: u32,
    stage: Stage,
    /// Gone with the connection's place here, which ends it.
    _open: oneshot::Sender<()>,
}

struct ConnGuard {
    hub: Rc<RefCell<Hub>>,
    connection: u64,
    peer: u32,
    stream_id: Option<u64>,
}

impl Drop for ConnGuard {
    fn drop(&mut self) {
        let mut hub = self.hub.borrow_mut();
        hub.connections.retain(|c| c.id != self.connection);
        if let Some(id) = self.stream_id.take() {
            hub.remove_stream(id);
        }
    }
}

fn run_server(
    runtime: &tokio::runtime::Runtime,
    std_listener: StdTcpListener,
    hub: Hub,
    mut cmd_rx: mpsc::UnboundedReceiver<HubCmd>,
    shutdown_rx: oneshot::Receiver<()>,
) {
    let local = tokio::task::LocalSet::new();
    runtime.block_on(local.run_until(async move {
        let listener = match TcpListener::from_std(std_listener) {
            Ok(listener) => listener,
            Err(error) => {
                hub.shared
                    .failed(format!("could not adopt the listening socket: {error}"));
                return;
            }
        };
        let hub = Rc::new(RefCell::new(hub));

        // Command dispatcher
        let hub_cmd = Rc::clone(&hub);
        tokio::task::spawn_local(async move {
            while let Some(cmd) = cmd_rx.recv().await {
                match cmd {
                    HubCmd::Timetable(text) => {
                        let mut h = hub_cmd.borrow_mut();
                        if text != h.timetable {
                            h.timetable = text;
                            let plain = h.timetable.clone();
                            let msg = h.event("timetable", &plain);
                            h.broadcast(&msg);
                        }
                    }
                    HubCmd::State(text) => {
                        let mut h = hub_cmd.borrow_mut();
                        if text != h.state {
                            h.state = text;
                            let plain = h.state.clone();
                            let msg = h.event("state", &plain);
                            h.broadcast(&msg);
                        }
                    }
                    HubCmd::Screens(text) => {
                        let mut h = hub_cmd.borrow_mut();
                        if text != h.screens {
                            h.screens = text;
                            let plain = h.screens.clone();
                            let msg = h.event("screens", &plain);
                            h.broadcast(&msg);
                        }
                    }
                    HubCmd::FullNote(text) => {
                        hub_cmd.borrow_mut().full_note = text;
                    }
                    HubCmd::DropFrames => {
                        let mut h = hub_cmd.borrow_mut();
                        for slot in &mut h.frames {
                            *slot = FrameSlot::default();
                        }
                        let mut handover = h.shared.handover.lock().unwrap_or_else(PoisonError::into_inner);
                        handover.dropping = handover.dropping.saturating_sub(1);
                    }
                    HubCmd::Frame { screen, make } => {
                        let _guard = WaitingGuard {
                            shared: Arc::clone(&hub_cmd.borrow().shared),
                            bit: 1_u64 << screen,
                        };
                        if hub_cmd.borrow().shared.closing.load(Ordering::Acquire) {
                            continue;
                        }
                        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(make));
                        match made {
                            Ok(Ok(jpeg)) => {
                                let mut h = hub_cmd.borrow_mut();
                                let sealed = h.seal_binary(&jpeg);
                                h.serial += 1;
                                let serial = h.serial;
                                h.frames[screen] = FrameSlot { jpeg: sealed, serial };
                                let note = format!(r#"{{"id":{screen},"v":{serial}}}"#);
                                let msg = h.event("frame", &note);
                                h.broadcast_screen(screen, &msg);
                            }
                            Ok(Err(reason)) => {
                                hub_cmd.borrow().shared.failed(reason);
                            }
                            Err(payload) => {
                                let reason = payload
                                    .downcast_ref::<&str>()
                                    .map(|s| (*s).to_owned())
                                    .or_else(|| payload.downcast_ref::<String>().cloned())
                                    .unwrap_or_else(|| "screen frame encoding panicked".to_owned());
                                hub_cmd.borrow().shared.failed(reason);
                            }
                        }
                    }
                }
            }
        });

        // Ping timer
        let hub_ping = Rc::clone(&hub);
        tokio::task::spawn_local(async move {
            let mut interval = tokio::time::interval(PING_TIME);
            interval.tick().await;
            loop {
                interval.tick().await;
                hub_ping.borrow_mut().broadcast(b": ping\n\n");
            }
        });

        // Accept loop until shutdown
        let hub_accept = Rc::clone(&hub);
        let accept_task = async move {
            loop {
                match listener.accept().await {
                    Ok((stream, peer)) => {
                        admit(stream, peer, &hub_accept);
                    }
                    Err(_) => {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
            }
        };

        tokio::select! {
            _ = shutdown_rx => {}
            _ = accept_task => {}
        }
    }));
}

fn admit(stream: TcpStream, peer: SocketAddr, hub: &Rc<RefCell<Hub>>) {
    let SocketAddr::V4(v4) = peer else {
        return;
    };
    let ip = u32::from(*v4.ip());
    if !is_local_peer(ip) {
        return;
    }
    let (open, closed) = oneshot::channel();
    let guard = {
        let mut h = hub.borrow_mut();
        if h.connections.iter().filter(|c| c.peer == ip).count() >= MOST_PER_DEVICE {
            return;
        }
        // whoever holds all places with idle connections doesn't keep the phone out
        if h.connections.len() >= MOST_CONNECTIONS && !h.make_room() {
            return;
        }
        let id = h.next_connection_id;
        h.next_connection_id += 1;
        h.connections.push(Connection {
            id,
            peer: ip,
            stage: Stage::Unknown,
            _open: open,
        });
        ConnGuard {
            hub: Rc::clone(hub),
            connection: id,
            peer: ip,
            stream_id: None,
        }
    };
    let _ = stream.set_nodelay(true);
    tokio::task::spawn_local(async move {
        tokio::select! {
            biased;
            _ = closed => {}
            () = handle_session(stream, guard) => {}
        }
    });
}

fn response_of(status: &str, content_type: &str, body: &[u8]) -> Vec<u8> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    let mut out = Vec::with_capacity(head.len() + body.len());
    out.extend_from_slice(head.as_bytes());
    out.extend_from_slice(body);
    out
}

fn value_of<'a>(mut query: &'a str, key: &str) -> &'a str {
    while !query.is_empty() {
        let (pair, rest) = match query.find('&') {
            Some(at) => (&query[..at], &query[at + 1..]),
            None => (query, ""),
        };
        query = rest;
        if let Some(after) = pair.strip_prefix(key)
            && let Some(value) = after.strip_prefix('=')
        {
            return value;
        }
    }
    ""
}

fn screen_number(text: &str) -> Option<usize> {
    if text.is_empty() || text.len() > 2 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number: usize = text.parse().ok()?;
    (number < MOST_SCREENS).then_some(number)
}

async fn read_headers(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::with_capacity(512);
    let mut chunk = [0_u8; 512];
    loop {
        let remaining = LONGEST_REQUEST.saturating_sub(buf.len());
        if remaining == 0 {
            return None;
        }
        let max_read = remaining.min(chunk.len());
        let n = stream.read(&mut chunk[..max_read]).await.ok()?;
        if n == 0 {
            return None;
        }
        // the end may have begun in what came before; no more is looked at again, however small the pieces are
        let from = buf.len().saturating_sub(3);
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf[from..].windows(4).position(|w| w == b"\r\n\r\n") {
            let head = &buf[..from + pos + 4];
            return Some(String::from_utf8_lossy(head).into_owned());
        }
        if buf.len() >= LONGEST_REQUEST {
            return None;
        }
    }
}

async fn handle_session(mut stream: TcpStream, mut guard: ConnGuard) {
    let hub = Rc::clone(&guard.hub);
    let request_timeout = hub.borrow().times.request;
    let Ok(Some(request)) = tokio::time::timeout(request_timeout, read_headers(&mut stream)).await else {
        return;
    };

    let line = request.split("\r\n").next().unwrap_or("");
    let Some(method_end) = line.find(' ') else {
        let _ = write_reply(
            &mut stream,
            &response_of("400 Bad Request", "text/plain", b"bad request"),
        )
        .await;
        return;
    };
    let Some(target_end) = line.rfind(' ') else {
        let _ = write_reply(
            &mut stream,
            &response_of("400 Bad Request", "text/plain", b"bad request"),
        )
        .await;
        return;
    };
    if target_end <= method_end || !line[target_end + 1..].starts_with("HTTP/1.") {
        let _ = write_reply(
            &mut stream,
            &response_of("400 Bad Request", "text/plain", b"bad request"),
        )
        .await;
        return;
    }
    let method = &line[..method_end];
    let target = &line[method_end + 1..target_end];
    let (path, query) = match target.find('?') {
        Some(at) => (&target[..at], &target[at + 1..]),
        None => (target, ""),
    };
    let expected_method = if path == "/touch" { "POST" } else { "GET" };
    if method != expected_method {
        let _ = write_reply(
            &mut stream,
            &response_of("405 Method Not Allowed", "text/plain", b"wrong method"),
        )
        .await;
        return;
    }

    // Token check (constant-time comparison).
    let unauthorized = {
        let h = hub.borrow();
        !h.secrets.token.is_empty()
            && !crypto::equal(value_of(query, "t").as_bytes(), h.secrets.token.as_bytes())
    };
    if unauthorized {
        let _ = write_reply(
            &mut stream,
            &response_of(
                "403 Forbidden",
                "text/plain; charset=utf-8",
                b"scan the QR code shown by the simulator",
            ),
        )
        .await;
        return;
    }
    hub.borrow_mut().reached(guard.connection, Stage::Known);

    match path {
        "/" | "/rozklad" | "/ekran" => {
            let reply = {
                let h = hub.borrow();
                response_of("200 OK", "text/html; charset=utf-8", h.page.as_bytes())
            };
            let _ = write_reply(&mut stream, &reply).await;
        }
        "/api/timetable.json" => {
            let reply = {
                let mut h = hub.borrow_mut();
                let body = format!(r#"{{"timetable":{},"state":{}}}"#, h.timetable, h.state);
                let sealed = h.seal_text(&body);
                let content_type = if h.secrets.key.is_empty() {
                    "application/json; charset=utf-8"
                } else {
                    "text/plain"
                };
                response_of("200 OK", content_type, sealed.as_bytes())
            };
            let _ = write_reply(&mut stream, &reply).await;
        }
        "/touch" => {
            let taken = hub.borrow_mut().touch(value_of(query, "m"));
            let reply = if taken {
                response_of("200 OK", "text/plain", b"ok")
            } else {
                response_of("403 Forbidden", "text/plain", b"refused")
            };
            let _ = write_reply(&mut stream, &reply).await;
        }
        "/events" => {
            let watcher = hub.borrow_mut().watcher_of(query);
            let Some((watched_screen, page_name)) = watcher else {
                let refusal = response_of("403 Forbidden", "text/plain", b"refused");
                let _ = write_reply(&mut stream, &refusal).await;
                return;
            };
            handle_stream(stream, &mut guard, &hub, watched_screen, page_name).await;
        }
        other if other.starts_with("/screen/") && other.ends_with(".jpg") => {
            let digits = &other[8..other.len() - 4];
            let reply = match screen_number(digits) {
                Some(number) => {
                    let h = hub.borrow();
                    if h.frames[number].jpeg.is_empty() {
                        response_of("404 Not Found", "text/plain", b"not found")
                    } else {
                        let content_type = if h.secrets.key.is_empty() {
                            "image/jpeg"
                        } else {
                            "application/octet-stream"
                        };
                        response_of("200 OK", content_type, &h.frames[number].jpeg)
                    }
                }
                None => response_of("404 Not Found", "text/plain", b"not found"),
            };
            let _ = write_reply(&mut stream, &reply).await;
        }
        _ => {
            let _ = write_reply(
                &mut stream,
                &response_of("404 Not Found", "text/plain", b"not found"),
            )
            .await;
        }
    }
}

async fn write_reply(stream: &mut TcpStream, data: &[u8]) -> Result<(), ()> {
    tokio::time::timeout(REPLY_TIME, stream.write_all(data))
        .await
        .map_err(|_| ())?
        .map_err(|_| ())?;
    let _ = stream.shutdown().await;
    Ok(())
}

async fn handle_stream(
    mut stream: TcpStream,
    guard: &mut ConnGuard,
    hub: &Rc<RefCell<Hub>>,
    watched_screen: Option<usize>,
    page_name: String,
) {
    let (lost_timeout, initial_or_refusal) = {
        let mut h = hub.borrow_mut();
        h.replace_named(&page_name);
        if !h.room_for(watched_screen) {
            let tt = h.timetable.clone();
            let sc = h.screens.clone();
            let full = h.full_note.clone();
            let mut body = b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\nretry: 5000\n\n".to_vec();
            body.extend_from_slice(&h.event("timetable", &tt));
            body.extend_from_slice(&h.event("screens", &sc));
            body.extend_from_slice(&h.event("full", &full));
            (h.times.lost, Err(body))
        } else if let Ok(secret) = crypto::random(8) {
            let seat = crypto::hex(&secret);
            let id = h.next_stream_id;
            h.next_stream_id += 1;
            let (tx, rx) = mpsc::channel(LONGEST_QUEUE);
            let (open, gone) = oneshot::channel();
            h.streams.push(StreamSlot {
                id,
                peer: guard.peer,
                screen: watched_screen,
                name: page_name,
                seat: seat.clone(),
                touched: 0.0,
                tx,
                _open: open,
            });
            guard.stream_id = Some(id);
            h.reached(guard.connection, Stage::Watches);
            h.count();

            let mut init = Vec::new();
            init.extend_from_slice(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\n\
                  X-Accel-Buffering: no\r\nX-Content-Type-Options: nosniff\r\nConnection: keep-alive\r\n\r\nretry: 2000\n\n",
            );
            init.extend_from_slice(&h.event("seat", &format!(r#""{seat}""#)));
            let tt = h.timetable.clone();
            init.extend_from_slice(&h.event("timetable", &tt));
            let st = h.state.clone();
            init.extend_from_slice(&h.event("state", &st));
            let sc = h.screens.clone();
            init.extend_from_slice(&h.event("screens", &sc));
            if let Some(screen) = watched_screen
                && !h.frames[screen].jpeg.is_empty()
            {
                let note = format!(r#"{{"id":{screen},"v":{}}}"#, h.frames[screen].serial);
                init.extend_from_slice(&h.event("frame", &note));
            }
            (h.times.lost, Ok((init, rx, gone)))
        } else {
            // a seat which can be guessed would let an old touch be sent again
            h.shared
                .failed("the system gives no random bytes for a device".to_owned());
            let refusal = response_of("503 Service Unavailable", "text/plain", b"try again");
            (h.times.lost, Err(refusal))
        }
    };

    let (init, mut rx, gone) = match initial_or_refusal {
        Err(refusal) => {
            let _ = write_reply(&mut stream, &refusal).await;
            return;
        }
        Ok(pair) => pair,
    };

    limit_unconfirmed(&stream, lost_timeout);
    let (mut reader, mut writer) = stream.split();
    let pump = async {
        let mut ignored = [0_u8; 128];
        let mut heard = 0;
        let mut next = Some(init);
        while let Some(bytes) = next.take() {
            match tokio::time::timeout(lost_timeout, writer.write_all(&bytes)).await {
                Ok(Ok(())) => {}
                _ => return,
            }
            while next.is_none() {
                tokio::select! {
                    message = rx.recv() => match message {
                        Some(bytes) => next = Some(bytes),
                        None => return,
                    },
                    // a device watching sends nothing more; the read ends when it goes away
                    read = reader.read(&mut ignored) => match read {
                        Ok(0) | Err(_) => return,
                        Ok(count) => {
                            heard += count;
                            if heard > MOST_HEARD {
                                return;
                            }
                        }
                    }
                }
            }
        }
    };
    tokio::select! {
        // looked at first: the system may take all which waits at once
        biased;
        _ = gone => {}
        () = pump => {}
    }
}

/// The connection breaks when what was sent isn't confirmed for that long: Linux waits up to a quarter of an hour by itself, and
/// keepalive looks only at a connection with nothing on its way, which a stream hardly ever is. Windows gives up after about twenty
/// seconds by itself; its `TCP_MAXRT` can't be set without `unsafe`.
fn limit_unconfirmed(stream: &TcpStream, time: Duration) {
    let socket = socket2::SockRef::from(stream);
    // a system without it only frees the place later
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let _ = socket.set_tcp_user_timeout(Some(time));
    let keepalive = TcpKeepalive::new()
        .with_time(time)
        .with_interval(Duration::from_secs(2));
    let _ = socket.set_tcp_keepalive(&keepalive);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream as StdTcpStream;

    const fn ipv4(a: u8, b: u8, c: u8, d: u8) -> u32 {
        ((a as u32) << 24) | ((b as u32) << 16) | ((c as u32) << 8) | (d as u32)
    }

    fn connect_to(port: u16) -> StdTcpStream {
        let stream = StdTcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(10)))
            .expect("write timeout");
        stream
    }

    fn ask(port: u16, line: &str) -> String {
        let mut stream = connect_to(port);
        let req = format!("{line}\r\nHost: test\r\n\r\n");
        let _ = stream.write_all(req.as_bytes());
        let mut reply = Vec::new();
        let _ = stream.read_to_end(&mut reply);
        String::from_utf8_lossy(&reply).into_owned()
    }

    fn ask_raw(port: u16, line: &str) -> Vec<u8> {
        let mut stream = connect_to(port);
        let req = format!("{line}\r\nHost: test\r\n\r\n");
        let _ = stream.write_all(req.as_bytes());
        let mut reply = Vec::new();
        let _ = stream.read_to_end(&mut reply);
        reply
    }

    fn read_until(stream: &mut StdTcpStream, needle: &str) -> String {
        let mut buf = Vec::new();
        let mut chunk = [0_u8; 256];
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    buf.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&buf);
                    if text.contains(needle) {
                        return text.into_owned();
                    }
                }
                Err(_) => break,
            }
        }
        panic!(
            "timed out waiting for {needle:?}, got {:?}",
            String::from_utf8_lossy(&buf)
        );
    }

    /// Waits until the server has done all it was given before, one after another.
    fn settle(server: &PhoneServer) {
        let last = MOST_SCREENS - 1;
        server.publish_frame(last, Box::new(|| Ok(b"last".to_vec())));
        let deadline = Instant::now() + Duration::from_secs(20);
        while !server.ready(last) {
            assert!(Instant::now() < deadline, "the server doesn't get on");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn wait_for_devices(server: &PhoneServer, count: usize) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while server.devices() != count && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        server.devices() == count
    }

    fn decode_base64(input: &str) -> Vec<u8> {
        const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = Vec::new();
        let mut bits = 0_u32;
        let mut count = 0_u32;
        for &b in input.as_bytes() {
            if b == b'=' {
                break;
            }
            if let Some(pos) = DIGITS.iter().position(|&d| d == b) {
                bits = (bits << 6) | (pos as u32);
                count += 6;
                if count >= 8 {
                    count -= 8;
                    out.push(((bits >> count) & 0xff) as u8);
                }
            }
        }
        out
    }

    /// What the page asks for a stream with.
    fn watch_of(key: &[u8], number: u64, name: &str, screen: usize) -> String {
        let wish = format!(r#"{{"watch":"{name}","screen":{screen}}}"#);
        let sealed = crypto::seal(wish.as_bytes(), key, number).expect("seal");
        format!("m={}", crypto::hex(&sealed))
    }

    /// A device of another address of this computer's own network.
    #[cfg(not(target_os = "macos"))]
    fn connect_from(source: [u8; 4], port: u16) -> StdTcpStream {
        let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP)).expect("socket");
        let own = SocketAddrV4::new(Ipv4Addr::from(source), 0);
        socket.bind(&SockAddr::from(own)).expect("bind");
        let server = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        socket.connect(&SockAddr::from(server)).expect("connect");
        let stream: StdTcpStream = socket.into();
        let time = Some(Duration::from_secs(10));
        stream.set_read_timeout(time).expect("read timeout");
        stream
    }

    fn seat_of(received: &str, key: &[u8]) -> String {
        let head = "event: seat\ndata: ";
        let begin = received.find(head).expect("seat event") + head.len();
        let end = received[begin..].find('\n').expect("newline") + begin;
        let sealed = decode_base64(&received[begin..end]);
        let opened = crypto::open(&sealed, key).expect("open seat");
        let text = String::from_utf8(opened).expect("utf8");
        text[1..text.len() - 1].to_owned()
    }

    #[test]
    fn page_and_data_nothing_else() {
        // Ported from tests/unit/test_phone_server.cpp
        let server = PhoneServer::start(
            0,
            1,
            "<p>page</p>".to_owned(),
            true,
            PhoneSecrets::default(),
            PhoneTimes::default(),
        )
        .expect("server");
        assert_ne!(server.port(), 0);
        server.publish_timetable(r#"{"train":"1"}"#.to_owned());
        server.publish_state(r#"{"time":"1:00:00"}"#.to_owned());
        settle(&server);

        assert!(ask(server.port(), "GET / HTTP/1.1").ends_with("<p>page</p>"));
        assert!(ask(server.port(), "GET /rozklad?x=1 HTTP/1.1").ends_with("<p>page</p>"));
        assert!(
            ask(server.port(), "GET /api/timetable.json HTTP/1.1")
                .ends_with(r#"{"timetable":{"train":"1"},"state":{"time":"1:00:00"}}"#)
        );
        assert!(ask(server.port(), "GET /../eu07.ini HTTP/1.1").starts_with("HTTP/1.1 404"));
        assert!(ask(server.port(), "GET /rozklad/ HTTP/1.1").starts_with("HTTP/1.1 404"));
        assert!(ask(server.port(), "POST / HTTP/1.1").starts_with("HTTP/1.1 405"));
        assert!(ask(server.port(), "GET /touch HTTP/1.1").starts_with("HTTP/1.1 405"));
        assert!(ask(server.port(), "nonsense").starts_with("HTTP/1.1 400"));
    }

    #[test]
    fn device_watching_gets_changes_and_is_counted_until_it_goes() {
        // Ported from tests/unit/test_phone_server.cpp
        let server = PhoneServer::start(
            0,
            1,
            String::new(),
            true,
            PhoneSecrets::default(),
            PhoneTimes::default(),
        )
        .expect("server");
        {
            let mut stream = connect_to(server.port());
            stream.write_all(b"GET /events HTTP/1.1\r\n\r\n").expect("write");
            assert!(wait_for_devices(&server, 1));
            server.publish_state(r#"{"time":"2:00:00"}"#.to_owned());
            let received = read_until(&mut stream, "data: {\"time\":\"2:00:00\"}\n\n");
            assert!(received.contains("Content-Type: text/event-stream"));
        }
        assert!(wait_for_devices(&server, 0));
    }

    #[test]
    fn taken_port_is_skipped_and_freed_when_server_goes() {
        // Ported from tests/unit/test_phone_server.cpp
        let first;
        {
            let one = PhoneServer::start(
                0,
                1,
                String::new(),
                true,
                PhoneSecrets::default(),
                PhoneTimes::default(),
            )
            .expect("one");
            first = one.port();
            let two = PhoneServer::start(
                first,
                // the tests beside this one have the ports next to it
                1000,
                String::new(),
                true,
                PhoneSecrets::default(),
                PhoneTimes::default(),
            )
            .expect("two");
            assert_ne!(two.port(), first);
            assert!(!two.rejected().is_empty());
            for reason in two.rejected() {
                assert!(serde_json::to_string(reason).is_ok());
            }
            assert!(
                PhoneServer::start(
                    first,
                    1,
                    String::new(),
                    true,
                    PhoneSecrets::default(),
                    PhoneTimes::default(),
                )
                .is_err()
            );
        }
        let again = PhoneServer::start(
            first,
            1,
            String::new(),
            true,
            PhoneSecrets::default(),
            PhoneTimes::default(),
        )
        .expect("again");
        assert_eq!(again.port(), first);
    }

    #[test]
    fn number_which_is_not_a_port_gives_default() {
        // Ported from tests/unit/test_phone_server.cpp
        assert_eq!(PhoneServer::port_of(1), 1);
        assert_eq!(PhoneServer::port_of(8080), 8080);
        assert_eq!(PhoneServer::port_of(65535), 65535);
        for asked in [0, -1, 65536] {
            assert_eq!(PhoneServer::port_of(asked), 7424);
        }
    }

    #[test]
    fn lan_addresses_only_private_virtual_only_as_fallback() {
        // Ported from tests/unit/test_phone_server.cpp
        assert!(is_local_peer(ipv4(127, 0, 0, 1)));
        assert!(is_local_peer(ipv4(172, 31, 0, 1)));
        assert!(!is_local_peer(ipv4(172, 32, 0, 1)));
        assert!(!is_local_peer(ipv4(8, 8, 8, 8)));

        let chosen = choose_addresses(&[
            LanCandidate {
                ip: ipv4(172, 20, 0, 1),
                adapter: "vEthernet (WSL)".to_owned(),
                description: "Hyper-V Virtual Ethernet Adapter".to_owned(),
                has_gateway: false,
            },
            LanCandidate {
                ip: ipv4(192, 168, 56, 1),
                adapter: "Ethernet 2".to_owned(),
                description: "VirtualBox Host-Only Ethernet Adapter".to_owned(),
                has_gateway: false,
            },
            LanCandidate {
                ip: ipv4(192, 168, 1, 20),
                adapter: "Wi-Fi".to_owned(),
                description: String::new(),
                has_gateway: true,
            },
            LanCandidate {
                ip: ipv4(169, 254, 3, 4),
                adapter: "Ethernet".to_owned(),
                description: String::new(),
                has_gateway: false,
            },
            LanCandidate {
                ip: ipv4(100, 100, 0, 1),
                adapter: "Tailscale".to_owned(),
                description: String::new(),
                has_gateway: false,
            },
        ]);
        assert_eq!(chosen.len(), 1);
        assert_eq!(chosen[0].ip, "192.168.1.20");

        let fallback = choose_addresses(&[LanCandidate {
            ip: ipv4(172, 17, 0, 1),
            adapter: "docker0".to_owned(),
            description: String::new(),
            has_gateway: false,
        }]);
        assert_eq!(fallback.len(), 1);
    }

    #[test]
    fn device_gets_images_of_screen_it_watches_and_only_those() {
        // Ported from tests/unit/test_phone_server.cpp
        let server = PhoneServer::start(
            0,
            1,
            String::new(),
            true,
            PhoneSecrets::default(),
            PhoneTimes::default(),
        )
        .expect("server");
        let mut stream = connect_to(server.port());
        stream
            .write_all(b"GET /events?screen=1 HTTP/1.1\r\n\r\n")
            .expect("write");
        assert!(wait_for_devices(&server, 1));
        assert_eq!(server.watched(), 2);
        server.publish_screens(&["a".to_owned(), "b".to_owned()]);
        server.publish_frame(0, Box::new(|| Ok(b"jpeg 7".to_vec())));
        server.publish_frame(1, Box::new(|| Ok(b"jpeg 9".to_vec())));
        let received = read_until(&mut stream, "event: frame\ndata: {\"id\":1,\"v\":2}\n\n");
        assert!(!received.contains("\"id\":0"));
        assert!(ask(server.port(), "GET /screen/1.jpg?v=2 HTTP/1.1").ends_with("jpeg 9"));
        assert!(ask(server.port(), "GET /screen/5.jpg HTTP/1.1").starts_with("HTTP/1.1 404"));
        assert!(ask(server.port(), "GET /screen/-1.jpg HTTP/1.1").starts_with("HTTP/1.1 404"));
        assert!(ask(server.port(), "GET /screen/999999.jpg HTTP/1.1").starts_with("HTTP/1.1 404"));

        server.drop_frames();
        settle(&server);
        assert!(ask(server.port(), "GET /screen/1.jpg HTTP/1.1").starts_with("HTTP/1.1 404"));
    }

    #[test]
    fn request_without_token_is_refused() {
        // Ported from tests/unit/test_phone_server.cpp
        let server = PhoneServer::start(
            0,
            1,
            "the page".to_owned(),
            true,
            PhoneSecrets {
                token: "secret".to_owned(),
                key: Vec::new(),
            },
            PhoneTimes::default(),
        )
        .expect("server");
        assert!(ask(server.port(), "GET / HTTP/1.1").starts_with("HTTP/1.1 403"));
        assert!(ask(server.port(), "GET /?t=secre HTTP/1.1").starts_with("HTTP/1.1 403"));
        assert!(ask(server.port(), "GET /events?screen=0 HTTP/1.1").starts_with("HTTP/1.1 403"));
        assert!(ask(server.port(), "GET /ekran?n=2&t=secret HTTP/1.1").ends_with("the page"));
    }

    #[test]
    fn three_watch_one_screen_fourth_is_told_it_is_full() {
        // Ported from tests/unit/test_phone_server.cpp
        let server = PhoneServer::start(
            0,
            1,
            "the page".to_owned(),
            true,
            PhoneSecrets::default(),
            PhoneTimes::default(),
        )
        .expect("server");
        server.publish_timetable(r#"{"train":"11012"}"#.to_owned());
        server.publish_screens(&["a".to_owned(), "b".to_owned()]);
        settle(&server);

        let mut watching = Vec::new();
        let mut watch = |target: &str| {
            let mut stream = connect_to(server.port());
            stream
                .write_all(format!("GET {target} HTTP/1.1\r\n\r\n").as_bytes())
                .expect("write");
            let received = read_until(&mut stream, "event: ");
            watching.push(stream);
            received.contains("retry: 5000")
        };
        for _ in 0..3 {
            assert!(!watch("/events?screen=1"));
        }
        assert!(watch("/events?screen=1"));
        let refusal = ask(server.port(), "GET /events?screen=1 HTTP/1.1");
        assert!(refusal.contains("event: timetable\ndata: {\"train\":\"11012\"}\n\n"));
        assert!(refusal.contains("event: screens\ndata: [\"a\",\"b\"]\n\n"));
        assert!(refusal.ends_with("event: full\ndata: \"full\"\n\n"));

        assert!(!watch("/events?screen=0"));
        assert!(!watch("/events"));
        assert!(ask(server.port(), "GET / HTTP/1.1").ends_with("the page"));
    }

    #[test]
    fn with_key_data_and_images_leave_sealed() {
        // Ported from tests/unit/test_phone_server.cpp
        let key = crypto::random(crypto::KEY_BYTES).expect("key");
        let server = PhoneServer::start(
            0,
            1,
            "the page".to_owned(),
            true,
            PhoneSecrets {
                token: String::new(),
                key: key.clone(),
            },
            PhoneTimes::default(),
        )
        .expect("server");
        let mut stream = connect_to(server.port());
        stream
            .write_all(format!("GET /events?{} HTTP/1.1\r\n\r\n", watch_of(&key, 1 << 50, "a", 0)).as_bytes())
            .expect("write");
        assert!(wait_for_devices(&server, 1));
        server.publish_timetable(r#"{"train":"11012"}"#.to_owned());
        server.publish_frame(0, Box::new(|| Ok(b"picture of the cab".to_vec())));
        let received = read_until(&mut stream, "event: frame\ndata: ");
        assert!(!received.contains("11012"));
        let image = ask_raw(server.port(), "GET /screen/0.jpg HTTP/1.1");
        assert!(!image.windows(7).any(|w| w == b"picture"));
        let body_at = image.windows(4).position(|w| w == b"\r\n\r\n").expect("body") + 4;
        assert_eq!(
            crypto::open(&image[body_at..], &key).as_deref(),
            Some(&b"picture of the cab"[..])
        );
    }

    #[test]
    fn touch_comes_once_from_device_watching_screen() {
        // Ported from tests/unit/test_phone_server.cpp
        let key = crypto::random(crypto::KEY_BYTES).expect("key");
        let times = PhoneTimes {
            touch: Duration::from_secs(60),
            ..PhoneTimes::default()
        };
        let server = PhoneServer::start(
            0,
            1,
            String::new(),
            true,
            PhoneSecrets {
                token: String::new(),
                key: key.clone(),
            },
            times,
        )
        .expect("server");
        let mut stream = connect_to(server.port());
        stream
            .write_all(format!("GET /events?{} HTTP/1.1\r\n\r\n", watch_of(&key, 1 << 50, "a", 1)).as_bytes())
            .expect("write");
        server.publish_frame(1, Box::new(|| Ok(b"image".to_vec())));
        let received = read_until(&mut stream, "event: frame\ndata: ");
        let seat = seat_of(&received, &key);
        assert_eq!(seat.len(), 16);

        let mut number = 1_u64 << 40;
        let mut line = |text: &str, with: &[u8]| {
            number += 1;
            format!(
                "POST /touch?m={} HTTP/1.1",
                crypto::hex(&crypto::seal(text.as_bytes(), with, number).expect("seal"))
            )
        };
        let msg = |rest: &str| format!(r#"{{"seat":"{seat}",{rest}}}"#);
        let taken = |req: &str| ask(server.port(), req).starts_with("HTTP/1.1 200");

        let good = line(&msg(r#""n":1,"screen":1,"x":0.25,"y":0.5"#), &key);
        assert!(taken(&good));
        assert!(!taken(&good));
        assert!(!taken(&line(&msg(r#""n":1,"screen":1,"x":0.5,"y":0.5"#), &key)));
        assert!(!taken(&line(&msg(r#""n":2,"screen":0,"x":0.5,"y":0.5"#), &key)));
        assert!(!taken(&line(&msg(r#""n":2,"screen":1,"x":1.5,"y":0.5"#), &key)));
        let other_key = crypto::random(crypto::KEY_BYTES).expect("other");
        assert!(!taken(&line(
            &msg(r#""n":2,"screen":1,"x":0.5,"y":0.5"#),
            &other_key
        )));
        assert!(!taken(&line(&msg(r#""screen":1,"x":0.5,"y":0.5"#), &key)));
        assert!(!taken(&line(
            r#"{"seat":"x","n":2,"screen":1,"x":0.5,"y":0.5}"#,
            &key
        )));
        assert!(!taken(&line("[]", &key)));
        assert!(!taken("POST /touch?m=zz HTTP/1.1"));

        let touches = server.take_touches();
        assert_eq!(touches.len(), 1);
        assert_eq!(touches[0].screen, 1);
        assert!((touches[0].x - 0.25).abs() < 1e-5);
        assert!((touches[0].y - 0.5).abs() < 1e-5);
        assert!(server.take_touches().is_empty());

        for i in 0..MOST_TOUCHES {
            assert!(taken(&line(
                &msg(&format!(r#""screen":1,"x":0,"y":1,"n":{}"#, i + 2)),
                &key
            )));
        }
        assert!(!taken(&line(&msg(r#""screen":1,"x":0,"y":1,"n":99"#), &key)));
        assert_eq!(server.take_touches().len(), MOST_TOUCHES);

        assert!(taken(&line(&msg(r#""n":100,"screen":1,"x":0,"y":1"#), &key)));
        server.drop_frames();
        settle(&server);
        assert!(server.take_touches().is_empty());
        assert!(!taken(&line(&msg(r#""n":101,"screen":1,"x":0,"y":1"#), &key)));
    }

    #[test]
    fn touches_game_does_not_take_do_not_wait_for_it() {
        // Ported from tests/unit/test_phone_server.cpp
        let key = crypto::random(crypto::KEY_BYTES).expect("key");
        let times = PhoneTimes {
            touch: Duration::from_millis(1),
            ..PhoneTimes::default()
        };
        let server = PhoneServer::start(
            0,
            1,
            String::new(),
            true,
            PhoneSecrets {
                token: String::new(),
                key: key.clone(),
            },
            times,
        )
        .expect("server");
        let mut stream = connect_to(server.port());
        stream
            .write_all(format!("GET /events?{} HTTP/1.1\r\n\r\n", watch_of(&key, 1 << 50, "a", 1)).as_bytes())
            .expect("write");
        server.publish_frame(1, Box::new(|| Ok(b"image".to_vec())));
        let received = read_until(&mut stream, "event: frame\ndata: ");
        let seat = seat_of(&received, &key);
        std::thread::sleep(Duration::from_millis(10));
        let box_bytes = crypto::seal(
            format!(r#"{{"seat":"{seat}","n":1,"screen":1,"x":0,"y":0}}"#).as_bytes(),
            &key,
            1_u64 << 40,
        )
        .expect("seal");
        assert!(
            ask(
                server.port(),
                &format!("POST /touch?m={} HTTP/1.1", crypto::hex(&box_bytes))
            )
            .starts_with("HTTP/1.1 403")
        );
        assert!(server.take_touches().is_empty());
    }

    #[test]
    fn page_which_comes_back_takes_over_from_stream_it_left() {
        // Ported from tests/unit/test_phone_server.cpp
        let server = PhoneServer::start(
            0,
            1,
            String::new(),
            true,
            PhoneSecrets::default(),
            PhoneTimes::default(),
        )
        .expect("server");
        let mut watching = Vec::new();
        for _ in 0..5 {
            let mut stream = connect_to(server.port());
            stream
                .write_all(b"GET /events?me=abc HTTP/1.1\r\n\r\n")
                .expect("write");
            let received = read_until(&mut stream, "event: ");
            assert!(received.contains("retry: 2000"));
            watching.push(stream);
        }
    }

    #[test]
    fn image_which_cannot_be_made_is_reported_and_next_goes_out() {
        // Ported from tests/unit/test_phone_server.cpp
        let server = PhoneServer::start(
            0,
            1,
            String::new(),
            true,
            PhoneSecrets::default(),
            PhoneTimes::default(),
        )
        .expect("server");
        server.publish_frame(0, Box::new(|| Err("no image".to_owned())));
        server.publish_frame(1, Box::new(|| Ok(b"image".to_vec())));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !server.ready(0) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        settle(&server);
        assert!(ask(server.port(), "GET /screen/1.jpg HTTP/1.1").ends_with("image"));
        assert!(server.ready(0));
        assert_eq!(server.take_failures(), vec!["no image".to_owned()]);
    }

    #[test]
    fn one_address_holds_no_more_connections_than_its_share() {
        // Ported from tests/unit/test_phone_server.cpp
        let times = PhoneTimes {
            request: Duration::from_millis(1500),
            ..PhoneTimes::default()
        };
        let server =
            PhoneServer::start(0, 1, "ok".to_owned(), true, PhoneSecrets::default(), times).expect("server");
        let mut held = Vec::new();
        for _ in 0..12 {
            held.push(connect_to(server.port()));
        }
        assert!(!ask(server.port(), "GET / HTTP/1.1").starts_with("HTTP/1.1 200"));

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut served = false;
        while !served && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
            served = ask(server.port(), "GET / HTTP/1.1").starts_with("HTTP/1.1 200");
        }
        assert!(served);
    }

    /// Nothing is served to the network without a secret: refused before a port is opened.
    #[test]
    fn network_is_served_only_with_both_secrets() {
        for (token, key) in [("", 32), ("token", 0), ("token", 16)] {
            let secrets = PhoneSecrets {
                token: token.to_owned(),
                key: vec![1; key],
            };
            let started = PhoneServer::start(0, 1, String::new(), false, secrets, PhoneTimes::default());
            assert!(started.is_err_and(|why| why.contains("only with a token and a key")));
        }
    }

    #[test]
    fn secrets_are_not_written_out() {
        let secrets = PhoneSecrets {
            token: "a1b2c3d4".to_owned(),
            key: vec![77; 32],
        };
        let written = format!("{secrets:?}");
        assert!(!written.contains("a1b2") && !written.contains("77"), "{written}");
    }

    /// As another program would which wants to take the connections over.
    #[cfg(windows)]
    #[test]
    fn port_cannot_be_taken_over() {
        let server = PhoneServer::start(
            0,
            1,
            String::new(),
            true,
            PhoneSecrets::default(),
            PhoneTimes::default(),
        )
        .expect("server");
        let thief = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP)).expect("socket");
        thief.set_reuse_address(true).expect("reuse");
        let place = SockAddr::from(SocketAddrV4::new(Ipv4Addr::LOCALHOST, server.port()));
        assert!(thief.bind(&place).is_err());
    }

    /// A device which takes nothing is dropped with what waits for it, not after everything was sent.
    #[test]
    fn device_which_takes_nothing_loses_its_place_at_once() {
        let times = PhoneTimes {
            lost: Duration::from_secs(60),
            ..PhoneTimes::default()
        };
        let server =
            PhoneServer::start(0, 1, "ok".to_owned(), true, PhoneSecrets::default(), times).expect("server");
        let mut stream = connect_to(server.port());
        stream.write_all(b"GET /events HTTP/1.1\r\n\r\n").expect("write");
        assert!(wait_for_devices(&server, 1));
        let (size, count) = (1 << 20, LONGEST_QUEUE + 30);
        for number in 0..count {
            server.publish_timetable(format!("\"{number}{}\"", "x".repeat(size)));
        }
        assert!(wait_for_devices(&server, 0));
        let mut got = 0;
        let mut chunk = vec![0; 1 << 16];
        loop {
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => got += read,
                Err(error) => {
                    assert_eq!(error.kind(), std::io::ErrorKind::ConnectionReset, "{error}");
                    break;
                }
            }
        }
        assert!(
            got < size * LONGEST_QUEUE,
            "{got} bytes of a stream which was dropped"
        );
    }

    /// The stream a page left is closed when it comes back, though nobody reads it.
    #[test]
    fn stream_taken_over_is_closed() {
        let server = PhoneServer::start(
            0,
            1,
            String::new(),
            true,
            PhoneSecrets::default(),
            PhoneTimes::default(),
        )
        .expect("server");
        let mut streams = Vec::new();
        for _ in 0..2 {
            let mut stream = connect_to(server.port());
            stream
                .write_all(b"GET /events?me=abc HTTP/1.1\r\n\r\n")
                .expect("write");
            read_until(&mut stream, "event: screens\ndata: []\n\n");
            streams.push(stream);
        }
        assert!(matches!(streams[0].read(&mut [0; 64]), Ok(0)));
        assert_eq!(server.devices(), 1);
    }

    /// Switched off, it doesn't make the images which still wait: the game waits for one at most.
    #[test]
    fn closing_lets_waiting_images_go() {
        let server = PhoneServer::start(
            0,
            1,
            String::new(),
            true,
            PhoneSecrets::default(),
            PhoneTimes::default(),
        )
        .expect("server");
        let made = Arc::new(AtomicUsize::new(0));
        for screen in 0..20 {
            let made = Arc::clone(&made);
            server.publish_frame(
                screen,
                Box::new(move || {
                    made.fetch_add(1, Ordering::AcqRel);
                    std::thread::sleep(Duration::from_millis(50));
                    Ok(b"image".to_vec())
                }),
            );
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        while made.load(Ordering::Acquire) == 0 {
            assert!(Instant::now() < deadline, "no image is made");
            std::thread::sleep(Duration::from_millis(1));
        }
        drop(server);
        assert!(made.load(Ordering::Acquire) <= 5, "{made:?} images were made");
    }

    #[test]
    fn oversized_and_broken_requests_do_no_harm() {
        let server = PhoneServer::start(
            0,
            1,
            "ok".to_owned(),
            true,
            PhoneSecrets::default(),
            PhoneTimes::default(),
        )
        .expect("server");
        // Oversized header (> 8 KiB) without \r\n\r\n must be dropped without crashing or hanging.
        {
            let mut stream = connect_to(server.port());
            let huge = vec![b'A'; 10 * 1024];
            let _ = stream.write_all(&huge);
            let mut reply = Vec::new();
            let _ = stream.read_to_end(&mut reply);
            assert!(reply.is_empty());
        }
        // The same with its end: up to 8 KiB are read, no more.
        for (size, is_served) in [(7 * 1024, true), (9 * 1024, false)] {
            let reply = ask(
                server.port(),
                &format!("GET / HTTP/1.1\r\nX: {}", "A".repeat(size)),
            );
            assert_eq!(reply.ends_with("ok"), is_served, "{size}");
        }
        // Binary garbage with CRLFCRLF -> 400 Bad Request, server stays healthy.
        {
            let mut stream = connect_to(server.port());
            let _ = stream.write_all(b"\xff\x00\xfe\r\n\r\n");
            let mut reply = Vec::new();
            let _ = stream.read_to_end(&mut reply);
            assert!(String::from_utf8_lossy(&reply).starts_with("HTTP/1.1 400"));
        }
        // Valid request right after still succeeds.
        assert!(ask(server.port(), "GET / HTTP/1.1").ends_with("ok"));
    }

    #[test]
    fn game_thread_never_waits_for_slow_server_encoding() {
        let server = PhoneServer::start(
            0,
            1,
            "ok".to_owned(),
            true,
            PhoneSecrets::default(),
            PhoneTimes::default(),
        )
        .expect("server");
        let start = Instant::now();
        server.publish_frame(
            0,
            Box::new(|| {
                std::thread::sleep(Duration::from_millis(1000));
                Ok(b"slow jpeg".to_vec())
            }),
        );
        server.publish_timetable(r#"{"train":"101"}"#.to_owned());
        server.publish_state(r#"{"time":"12:00:00"}"#.to_owned());
        let _ = server.take_touches();
        let ready_while_busy = server.ready(0);
        let caller_elapsed = start.elapsed();
        assert!(
            caller_elapsed < Duration::from_millis(500),
            "caller waited {caller_elapsed:?} for slow frame encoding"
        );
        assert!(!ready_while_busy, "slot must report busy until encoding finishes");

        let deadline = Instant::now() + Duration::from_secs(5);
        while !server.ready(0) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(server.ready(0));
        assert!(ask(server.port(), "GET /screen/0.jpg HTTP/1.1").ends_with("slow jpeg"));
    }

    fn server_with_secrets() -> (PhoneServer, Vec<u8>) {
        let key = crypto::random(crypto::KEY_BYTES).expect("key");
        let secrets = PhoneSecrets {
            token: "secret".to_owned(),
            key: key.clone(),
        };
        let server = PhoneServer::start(0, 1, "the page".to_owned(), true, secrets, PhoneTimes::default());
        (server.expect("server"), key)
    }

    /// The address of every request can be heard on the network: with all of it, but without the key, nobody takes a place or closes
    /// the stream of who has it.
    #[test]
    fn token_and_messages_heard_on_the_network_take_no_place() {
        let (server, key) = server_with_secrets();
        // no number the server itself has used: a message of its own has to be refused for what it says
        let heard = watch_of(&key, 1 << 50, "abc", 1);
        let mut owner = connect_to(server.port());
        owner
            .write_all(format!("GET /events?t=secret&{heard} HTTP/1.1\r\n\r\n").as_bytes())
            .expect("write");
        let received = read_until(&mut owner, "event: screens\ndata: ");
        let seat = received
            .split("data: ")
            .nth(1)
            .and_then(|rest| rest.lines().next());
        let mirrored = crypto::hex(&decode_base64(seat.expect("seat")));
        for _ in 0..2 * MOST_PER_SCREEN {
            for query in [
                heard.clone(),
                heard.to_uppercase().replace("M=", "m="),
                "me=abc&screen=1".to_owned(),
                watch_of(&[3; 32], 2, "abc", 1),
                format!("m={mirrored}"),
                "m=".to_owned(),
            ] {
                let answer = ask(server.port(), &format!("GET /events?t=secret&{query} HTTP/1.1"));
                assert!(answer.starts_with("HTTP/1.1 403"), "{query}: {answer}");
            }
        }
        // the owner's stream goes on, and there is room for two more
        server.publish_state(r#"{"time":"2:00:00"}"#.to_owned());
        read_until(&mut owner, "event: state\ndata: ");
        for number in 2..=MOST_PER_SCREEN as u64 {
            let mut other = connect_to(server.port());
            let line = watch_of(&key, number, "", 1);
            other
                .write_all(format!("GET /events?t=secret&{line} HTTP/1.1\r\n\r\n").as_bytes())
                .expect("write");
            assert!(read_until(&mut other, "retry: ").contains("200 OK"));
        }
    }

    /// Idle connections which hold all places give way, those which know the token after the others; a stream stays.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn idle_connections_of_many_addresses_do_not_shut_the_phone_out() {
        let (server, key) = server_with_secrets();
        let mut owner = connect_to(server.port());
        let line = watch_of(&key, 1, "abc", 1);
        owner
            .write_all(format!("GET /events?t=secret&{line} HTTP/1.1\r\n\r\n").as_bytes())
            .expect("write");
        read_until(&mut owner, "event: screens\ndata: ");
        let begun = Instant::now();
        let held: Vec<_> = (0..MOST_CONNECTIONS + 8)
            .map(|number| connect_from([127, 0, 1, 1 + (number / MOST_PER_DEVICE) as u8], server.port()))
            .collect();
        for _ in 0..5 {
            let answer = ask(server.port(), "GET /?t=secret HTTP/1.1");
            assert!(answer.ends_with("the page"), "{answer:?}");
        }
        // otherwise they went by themselves
        assert!(
            begun.elapsed() < PhoneTimes::default().request,
            "too slow to tell"
        );
        assert_eq!(server.devices(), 1);
        server.publish_state(r#"{"time":"2:00:00"}"#.to_owned());
        read_until(&mut owner, "event: state\ndata: ");
        drop(held);
    }

    #[test]
    fn who_has_no_token_goes_before_who_has_it_and_a_stream_stays() {
        let shared = Arc::new(Shared::new());
        let mut hub = Hub::new(
            String::new(),
            PhoneSecrets::default(),
            PhoneTimes::default(),
            shared,
        );
        for (id, stage) in [
            (1, Stage::Watches),
            (2, Stage::Known),
            (3, Stage::Unknown),
            (4, Stage::Unknown),
        ] {
            let (_open, _) = oneshot::channel();
            hub.connections.push(Connection {
                id,
                peer: 1,
                stage,
                _open,
            });
        }
        for left in [vec![1, 2, 4], vec![1, 2], vec![1]] {
            assert!(hub.make_room());
            assert_eq!(hub.connections.iter().map(|c| c.id).collect::<Vec<_>>(), left);
        }
        assert!(!hub.make_room());
    }

    /// A watching device has nothing to say: it can't keep the server busy by sending on.
    #[test]
    fn stream_which_sends_without_end_is_closed() {
        let server = PhoneServer::start(
            0,
            1,
            String::new(),
            true,
            PhoneSecrets::default(),
            PhoneTimes::default(),
        )
        .expect("server");
        let mut stream = connect_to(server.port());
        stream.write_all(b"GET /events HTTP/1.1\r\n\r\n").expect("write");
        read_until(&mut stream, "event: screens\ndata: []\n\n");
        // as much as a browser may ever say of itself
        stream.write_all(&[b'x'; 64]).expect("write");
        server.publish_state(r#"{"time":"2:00:00"}"#.to_owned());
        read_until(&mut stream, "2:00:00");
        let (junk, mut sent) = (vec![b'x'; 1 << 16], 0);
        while sent < 64 << 20 {
            match stream.write(&junk) {
                Ok(count) => sent += count,
                Err(_) => break,
            }
        }
        assert!(sent < 64 << 20, "{sent} bytes were taken");
        assert!(wait_for_devices(&server, 0));
    }

    #[test]
    fn address_with_the_token_is_given_to_no_other_page() {
        let (server, _) = server_with_secrets();
        for line in ["GET /?t=secret HTTP/1.1", "GET / HTTP/1.1"] {
            assert!(ask(server.port(), line).contains("\r\nReferrer-Policy: no-referrer\r\n"));
        }
    }
}

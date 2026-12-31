// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/diagnosticserver.h, application/diagnosticserver.cpp
//! Non-blocking loopback TCP server for the diagnostic channel.

use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use thiserror::Error;

use crate::protocol::{error_json, is_http_request_line, ok_json};

/// Default maximum byte length of a single incoming line (64 KiB, matching MaSzyna's `longestLine`).
pub const DEFAULT_MAX_LINE_BYTES: usize = 64 * 1024;
/// Default maximum concurrent client connections.
pub const DEFAULT_MAX_CONNECTIONS: usize = 16;
/// Default maximum unprocessed requests buffered for the game thread.
pub const DEFAULT_MAX_PENDING_REQUESTS: usize = 256;
/// Default maximum queued reply bytes per connection (8 MiB). One reply larger than this is replaced by an error.
pub const DEFAULT_MAX_OUTGOING_BYTES: usize = 8 * 1024 * 1024;
/// Default sustained request rate limit per connection (requests per second).
pub const DEFAULT_MAX_REQUESTS_PER_SECOND: u32 = 120;
/// Default burst allowance per connection before rate limiting kicks in.
pub const DEFAULT_BURST: u32 = 60;
/// Default time a connection has to give the token, so that programs without it can't occupy all connections for good.
pub const DEFAULT_AUTH_TIMEOUT: Duration = Duration::from_secs(10);

const IDLE_SLEEP: Duration = Duration::from_millis(1);
const CLOSE_FLUSH_TIMEOUT: Duration = Duration::from_millis(100);
/// How long a tool which has closed its sending side still gets the replies it is owed.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(5);
/// How much of one connection is read, and how many connections are accepted, before the others have their turn.
const READS_PER_TURN: usize = 16;
const ACCEPTS_PER_TURN: usize = 64;

/// Errors returned when starting [`DiagnosticServer`].
#[derive(Debug, Error)]
pub enum ServerError {
    /// Failed to bind or configure the loopback listening socket.
    #[error("failed to listen on 127.0.0.1:{port}: {source}")]
    Bind {
        /// Requested port.
        port: u16,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },
    /// Failed to spawn the background server thread.
    #[error("failed to start diagnostic server thread: {0}")]
    Thread(#[source] io::Error),
}

/// Resource and rate limits protecting the simulator from hostile local clients.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Maximum byte length of a single incoming line before the connection is dropped.
    pub max_line_bytes: usize,
    /// Maximum simultaneous connections accepted.
    pub max_connections: usize,
    /// Maximum queued requests waiting to be drained by [`DiagnosticServer::take`].
    pub max_pending_requests: usize,
    /// Maximum buffered reply bytes per connection before dropping a slow reader.
    pub max_outgoing_bytes: usize,
    /// Maximum sustained requests per second per connection (`0` disables rate limiting).
    pub max_requests_per_second: u32,
    /// Maximum burst of requests allowed per connection before throttling.
    pub burst: u32,
    /// How long a connection may stay without having given the token, when there is one.
    pub auth_timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_line_bytes: DEFAULT_MAX_LINE_BYTES,
            max_connections: DEFAULT_MAX_CONNECTIONS,
            max_pending_requests: DEFAULT_MAX_PENDING_REQUESTS,
            max_outgoing_bytes: DEFAULT_MAX_OUTGOING_BYTES,
            max_requests_per_second: DEFAULT_MAX_REQUESTS_PER_SECOND,
            burst: DEFAULT_BURST,
            auth_timeout: DEFAULT_AUTH_TIMEOUT,
        }
    }
}

/// Configuration for [`DiagnosticServer`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerConfig {
    /// Loopback port to bind (`0` asks the operating system for an ephemeral port).
    pub port: u16,
    /// Optional authentication token required via `auth <token>` as the first line. One that is empty, or has white space at
    /// its ends or a line break in it, can't be given by anybody: every connection is refused then.
    pub token: Option<String>,
    /// Size, connection, and rate limits.
    pub limits: Limits,
}

impl ServerConfig {
    /// Creates a configuration listening on `127.0.0.1:<port>` with the given optional token.
    pub fn new(port: u16, token: Option<String>) -> Self {
        Self {
            port,
            token,
            limits: Limits::default(),
        }
    }

    /// Creates a configuration on an OS-assigned loopback port with a fresh random token.
    pub fn ephemeral_with_token() -> Self {
        Self::new(0, Some(generate_token()))
    }
}

/// Generates a 32-character hexadecimal token using OS-seeded hashers.
pub fn generate_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let pid = std::process::id();
    let mut out = String::with_capacity(32);
    for round in 0u64..2 {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u128(nanos);
        hasher.write_u32(pid);
        hasher.write_u64(round);
        let value = hasher.finish();
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{value:016x}");
    }
    out
}

/// The reply to a line of a connection, by the number of the line.
struct Reply {
    connection: u64,
    number: u64,
    text: String,
}

/// Sends a single-line reply back to the client connection that issued a request.
///
/// Replies reach the tool in the order of its lines, whatever order they are given in: the protocol has nothing else to tell them
/// apart by. A request which is never answered holds back the replies to the lines after it.
#[derive(Clone, Debug)]
pub struct Responder {
    connection: u64,
    number: u64,
    tx: Option<Sender<Reply>>,
}

impl Responder {
    fn new(connection: u64, number: u64, tx: Sender<Reply>) -> Self {
        Self {
            connection,
            number,
            tx: Some(tx),
        }
    }

    fn noop(connection: u64) -> Self {
        Self {
            connection,
            number: 0,
            tx: None,
        }
    }

    /// Queues a reply line (a trailing `\n` is appended automatically). Never blocks. Only the first reply to a request counts.
    pub fn send(&self, reply: impl Into<String>) {
        if let Some(tx) = &self.tx {
            let mut text = reply.into();
            // Replies are strictly one line; strip any accidental embedded newlines.
            if text.contains('\n') || text.contains('\r') {
                text = text.replace(['\r', '\n'], " ");
            }
            // the server may be gone by then
            let _ = tx.send(Reply {
                connection: self.connection,
                number: self.number,
                text,
            });
        }
    }
}

/// A line received from a connected tool, or a notification that the connection closed.
#[derive(Debug)]
pub struct DiagnosticRequest {
    /// Incoming command line with trailing `\r\n` stripped (empty when `closed` is `true`).
    pub line: String,
    /// Handle used to send the reply back to this connection.
    pub responder: Responder,
    /// `true` when the client disconnected or was dropped.
    pub closed: bool,
    /// Monotonic identifier distinguishing concurrent client connections.
    pub connection: u64,
}

/// Loopback-only (`127.0.0.1`) diagnostic TCP server running on its own background thread.
pub struct DiagnosticServer {
    port: u16,
    inbox: Arc<Mutex<Vec<DiagnosticRequest>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl DiagnosticServer {
    /// Binds to `127.0.0.1:<config.port>` and spawns the server thread.
    pub fn bind(config: ServerConfig) -> Result<Self, ServerError> {
        let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, config.port);
        let listener = TcpListener::bind(addr).map_err(|source| ServerError::Bind {
            port: config.port,
            source,
        })?;
        listener
            .set_nonblocking(true)
            .map_err(|source| ServerError::Bind {
                port: config.port,
                source,
            })?;
        let port = listener
            .local_addr()
            .map_err(|source| ServerError::Bind {
                port: config.port,
                source,
            })?
            .port();

        let inbox = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (reply_tx, reply_rx) = mpsc::channel();

        let worker_inbox = Arc::clone(&inbox);
        let worker_stop = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("rsz-diagnostics".to_owned())
            .spawn(move || {
                run_loop(listener, config, worker_inbox, worker_stop, reply_tx, reply_rx);
            })
            .map_err(ServerError::Thread)?;

        Ok(Self {
            port,
            inbox,
            stop,
            thread: Some(thread),
        })
    }

    /// Returns the `127.0.0.1` port this server listens on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Drains all requests and disconnect notices received since the last call. Never blocks on I/O.
    pub fn take(&self) -> Vec<DiagnosticRequest> {
        let mut guard = self.inbox.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *guard)
    }
}

impl Drop for DiagnosticServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

struct RateBucket {
    tokens: f64,
    last: Instant,
}

impl RateBucket {
    fn new(burst: u32, now: Instant) -> Self {
        Self {
            tokens: f64::from(burst.max(1)),
            last: now,
        }
    }

    fn allow(&mut self, rate: u32, burst: u32, now: Instant) -> bool {
        if rate == 0 {
            return true;
        }
        let cap = f64::from(burst.max(1));
        let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
        self.last = now;
        self.tokens = (self.tokens + elapsed * f64::from(rate)).min(cap);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

struct Client {
    id: u64,
    stream: TcpStream,
    incoming: Vec<u8>,
    outgoing: VecDeque<u8>,
    /// Replies which wait for those to earlier lines, by the numbers of their lines.
    ready: BTreeMap<u64, String>,
    ready_bytes: usize,
    /// The number of the next line, and that of the next reply to go out.
    next_line: u64,
    next_reply: u64,
    first_line: bool,
    authenticated: bool,
    opened: Instant,
    /// Whether the game thread was given a line of it, and may hold something down for it.
    handed: bool,
    close_after_flush: Option<Instant>,
    /// The tool closed its sending side: until then it may still read the replies it is owed.
    draining: Option<Instant>,
    bucket: RateBucket,
}

impl Client {
    fn new(id: u64, stream: TcpStream, authenticated: bool, burst: u32, now: Instant) -> Self {
        Self {
            id,
            stream,
            incoming: Vec::new(),
            outgoing: VecDeque::new(),
            ready: BTreeMap::new(),
            ready_bytes: 0,
            next_line: 0,
            next_reply: 0,
            first_line: true,
            authenticated,
            opened: now,
            handed: false,
            close_after_flush: None,
            draining: None,
            bucket: RateBucket::new(burst, now),
        }
    }

    /// Takes the reply to a line and queues what can go out in order now. False when the tool reads too slowly.
    fn reply(&mut self, number: u64, mut text: String, max_outgoing_bytes: usize) -> bool {
        if number < self.next_reply || self.ready.contains_key(&number) {
            return true;
        }
        if text.len() >= max_outgoing_bytes {
            text = error_json(&format!(
                "the reply is too long ({} bytes, at most {max_outgoing_bytes})",
                text.len()
            ));
        }
        self.ready_bytes += text.len() + 1;
        self.ready.insert(number, text);
        if self.outgoing.len() + self.ready_bytes > max_outgoing_bytes {
            return false;
        }
        while let Some(text) = self.ready.remove(&self.next_reply) {
            self.next_reply += 1;
            self.ready_bytes -= text.len() + 1;
            self.outgoing.extend(text.as_bytes());
            self.outgoing.push_back(b'\n');
        }
        true
    }

    fn is_owed_nothing(&self) -> bool {
        self.next_reply == self.next_line && self.outgoing.is_empty()
    }
}

fn run_loop(
    listener: TcpListener,
    config: ServerConfig,
    inbox: Arc<Mutex<Vec<DiagnosticRequest>>>,
    stop: Arc<AtomicBool>,
    reply_tx: Sender<Reply>,
    reply_rx: Receiver<Reply>,
) {
    let mut clients: HashMap<u64, Client> = HashMap::new();
    let mut next_id: u64 = 0;
    let mut scratch = [0u8; 4096];

    while !stop.load(Ordering::Acquire) {
        let now = Instant::now();

        // 1. Accept pending loopback connections up to max_connections.
        let mut did_work = accept_clients(&listener, &config, &mut clients, &mut next_id, now);

        // 2. Drain replies from the game thread into each client's outgoing queue.
        let mut drop_ids: Vec<u64> = Vec::new();
        while let Ok(reply) = reply_rx.try_recv() {
            did_work = true;
            if let Some(client) = clients.get_mut(&reply.connection)
                && !client.reply(reply.number, reply.text, config.limits.max_outgoing_bytes)
                && !drop_ids.contains(&reply.connection)
            {
                drop_ids.push(reply.connection);
            }
        }

        // 3. Read incoming lines and flush outgoing replies on every active client.
        let mut ids: Vec<u64> = clients.keys().copied().collect();
        ids.sort_unstable();
        for conn_id in ids {
            if drop_ids.contains(&conn_id) {
                continue;
            }
            let Some(client) = clients.get_mut(&conn_id) else {
                continue;
            };
            let mut should_close = !client.authenticated
                && now.saturating_duration_since(client.opened) >= config.limits.auth_timeout;

            if !should_close && client.close_after_flush.is_none() && client.draining.is_none() {
                match read_client(client, &config, &inbox, &reply_tx, &mut scratch, now) {
                    ReadOutcome::Active => did_work = true,
                    ReadOutcome::Idle => {}
                    ReadOutcome::End => {
                        did_work = true;
                        // what the tool held is let go at once, but it still gets its replies, as in the original
                        push_closed(&inbox, client, config.limits.max_pending_requests);
                        client.draining = Some(now + DRAIN_TIMEOUT);
                    }
                    ReadOutcome::Close => {
                        did_work = true;
                        should_close = true;
                    }
                }
            }

            if !should_close {
                match flush_client(client) {
                    FlushOutcome::Wrote => did_work = true,
                    FlushOutcome::Idle => {}
                    FlushOutcome::Broken => {
                        did_work = true;
                        should_close = true;
                    }
                }
            }

            if let Some(deadline) = client.close_after_flush
                && (client.outgoing.is_empty() || now >= deadline)
            {
                should_close = true;
            }
            if let Some(deadline) = client.draining
                && (client.is_owed_nothing() || now >= deadline)
            {
                should_close = true;
            }

            if should_close {
                drop_ids.push(conn_id);
            }
        }

        // 4. Remove dropped/closed clients and notify the game thread so holds are released.
        for conn_id in drop_ids {
            if let Some(client) = clients.remove(&conn_id)
                && client.draining.is_none()
            {
                push_closed(&inbox, &client, config.limits.max_pending_requests);
            }
        }

        if !did_work {
            thread::sleep(IDLE_SLEEP);
        }
    }

    // The last replies, that to `quit` above all, still go out.
    while let Ok(reply) = reply_rx.try_recv() {
        if let Some(client) = clients.get_mut(&reply.connection) {
            client.reply(reply.number, reply.text, config.limits.max_outgoing_bytes);
        }
    }
    let until = Instant::now() + CLOSE_FLUSH_TIMEOUT;
    loop {
        clients.retain(|_, client| {
            !matches!(flush_client(client), FlushOutcome::Broken) && !client.outgoing.is_empty()
        });
        if clients.is_empty() || Instant::now() >= until {
            break;
        }
        thread::sleep(IDLE_SLEEP);
    }
}

fn accept_clients(
    listener: &TcpListener,
    config: &ServerConfig,
    clients: &mut HashMap<u64, Client>,
    next_id: &mut u64,
    now: Instant,
) -> bool {
    let mut did_work = false;
    for _ in 0..ACCEPTS_PER_TURN {
        // a failed accept doesn't end the listening: it's tried again in the next turn
        let Ok((stream, _peer)) = listener.accept() else {
            break;
        };
        did_work = true;
        if clients.len() >= config.limits.max_connections {
            // one which only waits for its last replies makes room
            let leaving = clients.values().filter(|client| client.draining.is_some());
            let Some(id) = leaving.map(|client| client.id).min() else {
                continue;
            };
            clients.remove(&id);
        }
        if stream.set_nonblocking(true).is_err() {
            continue;
        }
        let _ = stream.set_nodelay(true);
        *next_id += 1;
        let authenticated = config.token.is_none();
        clients.insert(
            *next_id,
            Client::new(*next_id, stream, authenticated, config.limits.burst, now),
        );
    }
    did_work
}

enum ReadOutcome {
    Active,
    Idle,
    /// The tool sends nothing more.
    End,
    Close,
}

enum FlushOutcome {
    Wrote,
    Idle,
    Broken,
}

fn read_client(
    client: &mut Client,
    config: &ServerConfig,
    inbox: &Arc<Mutex<Vec<DiagnosticRequest>>>,
    reply_tx: &Sender<Reply>,
    scratch: &mut [u8; 4096],
    now: Instant,
) -> ReadOutcome {
    let mut read_any = false;
    for _ in 0..READS_PER_TURN {
        match client.stream.read(scratch) {
            // every whole line was handed out as it came; half a line is nothing
            Ok(0) => return ReadOutcome::End,
            Ok(n) => {
                read_any = true;
                client.incoming.extend_from_slice(&scratch[..n]);
                match process_lines(client, config, inbox, reply_tx, now) {
                    LineOutcome::Continue => {}
                    LineOutcome::CloseAfterFlush => return ReadOutcome::Active,
                    LineOutcome::DropNow => return ReadOutcome::Close,
                }
                if client.incoming.len() >= config.limits.max_line_bytes {
                    return ReadOutcome::Close;
                }
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => break,
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return ReadOutcome::Close,
        }
    }
    if read_any {
        ReadOutcome::Active
    } else {
        ReadOutcome::Idle
    }
}

#[derive(PartialEq, Eq)]
enum LineOutcome {
    Continue,
    CloseAfterFlush,
    DropNow,
}

fn process_lines(
    client: &mut Client,
    config: &ServerConfig,
    inbox: &Arc<Mutex<Vec<DiagnosticRequest>>>,
    reply_tx: &Sender<Reply>,
    now: Instant,
) -> LineOutcome {
    let limits = &config.limits;
    while let Some(newline_pos) = client.incoming.iter().position(|&b| b == b'\n') {
        // the line break counts, as in the buffer of the original
        if newline_pos >= limits.max_line_bytes {
            return LineOutcome::DropNow;
        }
        let mut raw_line: Vec<u8> = client.incoming.drain(..=newline_pos).collect();
        while matches!(raw_line.last(), Some(b'\n' | b'\r')) {
            raw_line.pop();
        }

        let is_first = std::mem::replace(&mut client.first_line, false);
        if is_first && is_http_request_line(&String::from_utf8_lossy(&raw_line)) {
            return LineOutcome::DropNow;
        }
        let line = String::from_utf8(raw_line);
        let number = client.next_line;
        client.next_line += 1;

        if let Some(expected_token) = &config.token
            && !client.authenticated
        {
            if line.is_ok_and(|line| is_valid_auth(&line, expected_token)) {
                client.authenticated = true;
                if !client.reply(number, ok_json(), limits.max_outgoing_bytes) {
                    return LineOutcome::DropNow;
                }
                continue;
            }
            client.reply(number, error_json("unauthorized"), limits.max_outgoing_bytes);
            client.close_after_flush = Some(now + CLOSE_FLUSH_TIMEOUT);
            return LineOutcome::CloseAfterFlush;
        }

        let refusal = if !client
            .bucket
            .allow(limits.max_requests_per_second, limits.burst, now)
        {
            "rate limit exceeded"
        } else if let Ok(line) = line {
            let mut guard = inbox.lock().unwrap_or_else(PoisonError::into_inner);
            if guard.len() < limits.max_pending_requests {
                client.handed = true;
                guard.push(DiagnosticRequest {
                    line,
                    responder: Responder::new(client.id, number, reply_tx.clone()),
                    closed: false,
                    connection: client.id,
                });
                continue;
            }
            "server busy"
        } else {
            "the line isn't UTF-8"
        };
        if !client.reply(number, error_json(refusal), limits.max_outgoing_bytes) {
            return LineOutcome::DropNow;
        }
    }
    LineOutcome::Continue
}

fn flush_client(client: &mut Client) -> FlushOutcome {
    if client.outgoing.is_empty() {
        return FlushOutcome::Idle;
    }
    let mut wrote_any = false;
    while !client.outgoing.is_empty() {
        let (front, _) = client.outgoing.as_slices();
        if front.is_empty() {
            client.outgoing.make_contiguous();
            continue;
        }
        match client.stream.write(front) {
            Ok(0) => return FlushOutcome::Broken,
            Ok(n) => {
                wrote_any = true;
                client.outgoing.drain(..n);
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => {
                return if wrote_any {
                    FlushOutcome::Wrote
                } else {
                    FlushOutcome::Idle
                };
            }
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return FlushOutcome::Broken,
        }
    }
    FlushOutcome::Wrote
}

fn push_closed(inbox: &Arc<Mutex<Vec<DiagnosticRequest>>>, client: &Client, max_pending_requests: usize) {
    let mut guard = inbox.lock().unwrap_or_else(PoisonError::into_inner);
    // Connections nobody heard of hold nothing. Without this, opening and closing them while the game loads would fill the memory.
    if !client.handed && guard.len() >= max_pending_requests {
        return;
    }
    guard.push(DiagnosticRequest {
        line: String::new(),
        responder: Responder::noop(client.id),
        closed: true,
        connection: client.id,
    });
}

fn is_valid_auth(line: &str, expected: &str) -> bool {
    let trimmed = line.trim();
    let Some(rest) = trimmed.strip_prefix("auth") else {
        return false;
    };
    if rest.is_empty() || !rest.as_bytes()[0].is_ascii_whitespace() {
        return false;
    }
    let provided = rest.trim();
    constant_time_eq(provided.as_bytes(), expected.as_bytes())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let max_len = a.len().max(b.len());
    let mut diff: u8 = if a.len() == b.len() { 0 } else { 1 };
    for idx in 0..max_len {
        let x = a.get(idx).copied().unwrap_or(0);
        let y = b.get(idx).copied().unwrap_or(0);
        diff |= x ^ y;
    }
    diff == 0
}

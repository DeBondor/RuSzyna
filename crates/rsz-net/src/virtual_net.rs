// SPDX-License-Identifier: MPL-2.0
//! A network which exists only in memory and in a time of its own, as bad as one likes: for tests of the sessions, here and in
//! the crates which use them. Nothing in it waits, so an hour of play takes seconds, and it goes the same way every time.

use crate::client::{ClientConfig, ClientOutput, ClientSession, Ended};
use crate::host::{HostOutput, HostSession};
use crate::session::{CloseReason, ConnId, PeerAddress};
use rsz_core::Rng;

/// How bad a line is, each way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineQuality {
    /// Every packet takes this long, s, and up to `jitter` more: so they overtake one another.
    pub delay: f64,
    pub jitter: f64,
    /// The part of the packets which is lost, and which comes twice, 0 to 1.
    pub loss: f64,
    pub doubled: f64,
    /// Bytes in a second.
    pub rate: f64,
}

impl LineQuality {
    /// A cable at home.
    pub const GOOD: Self = Self {
        delay: 0.001,
        jitter: 0.001,
        loss: 0.0,
        doubled: 0.0,
        rate: 10e6,
    };
    /// Through half of a continent on a bad evening.
    pub const BAD: Self = Self {
        delay: 0.05,
        jitter: 0.06,
        loss: 0.08,
        doubled: 0.03,
        rate: 250e3,
    };
}

/// One way of a line: messages come surely and in their order, packets as they like.
struct Way {
    messages: Vec<(f64, f64, Vec<u8>)>,
    packets: Vec<(f64, Vec<u8>)>,
    free: f64,
    last: f64,
    sent: usize,
    /// Datagrams.
    count: usize,
}

impl Way {
    fn new() -> Self {
        Self {
            messages: Vec::new(),
            packets: Vec::new(),
            free: 0.0,
            last: 0.0,
            sent: 0,
            count: 0,
        }
    }

    fn send_message(&mut self, bytes: Vec<u8>, now: f64, line: &LineQuality, rng: &mut Rng) {
        self.sent += bytes.len();
        self.free = self.free.max(now) + bytes.len() as f64 / line.rate;
        let mut comes = self.free + line.delay + line.jitter * rng.unit();
        // each time it's lost, it's sent again after the other side has missed it
        while rng.unit() < line.loss {
            comes += 3.0 * line.delay + line.jitter;
        }
        self.last = self.last.max(comes);
        self.messages.push((self.last, self.free, bytes));
    }

    fn send_packet(&mut self, bytes: Vec<u8>, now: f64, line: &LineQuality, rng: &mut Rng) {
        self.sent += bytes.len();
        self.count += 1;
        if rng.unit() < line.loss {
            return;
        }
        let times = if rng.unit() < line.doubled { 2 } else { 1 };
        for _ in 0..times {
            self.packets
                .push((now + line.delay + line.jitter * rng.unit(), bytes.clone()));
        }
    }

    fn backlog(&self, now: f64) -> usize {
        self.messages
            .iter()
            .filter(|(_, leaves, _)| *leaves > now)
            .map(|(_, _, bytes)| bytes.len())
            .sum()
    }

    fn come_messages(&mut self, now: f64) -> Vec<Vec<u8>> {
        let come = self.messages.partition_point(|(comes, _, _)| *comes <= now);
        self.messages.drain(..come).map(|(_, _, bytes)| bytes).collect()
    }

    fn come_packets(&mut self, now: f64) -> Vec<Vec<u8>> {
        let mut come: Vec<(f64, Vec<u8>)> = self.packets.extract_if(.., |(comes, _)| *comes <= now).collect();
        come.sort_by(|a, b| a.0.total_cmp(&b.0));
        come.into_iter().map(|(_, bytes)| bytes).collect()
    }
}

struct Wire {
    conn: ConnId,
    up: Way,
    down: Way,
    /// One side has closed it: what is underway still comes, and then this.
    closed_by_host: Option<CloseReason>,
    closed_by_client: Option<CloseReason>,
}

/// A client, and its line to the host.
pub struct VirtualClient {
    pub session: ClientSession,
    pub line: LineQuality,
    /// The line is cut: nothing goes through, and neither side is told.
    pub cut: bool,
    /// The host reaches them through a relay.
    pub relayed: bool,
    peer: PeerAddress,
    wire: Option<Wire>,
}

/// A host and its clients.
pub struct VirtualNet {
    pub host: HostSession,
    pub clients: Vec<VirtualClient>,
    /// The clock of the host. Those of the clients are other ones.
    pub now: f64,
    rng: Rng,
    next_conn: u64,
}

impl VirtualNet {
    /// `host` has to have been made for the moment 0.
    pub fn new(host: HostSession, seed: u64) -> Self {
        Self {
            host,
            clients: Vec::new(),
            now: 0.0,
            rng: Rng::named(seed, "virtual net"),
            next_conn: 1,
        }
    }

    /// How far the clock of a client is from the host's, s.
    fn skew(index: usize) -> f64 {
        1000.0 + 77.7 * index as f64
    }

    /// The moment now by the clock of a client.
    pub fn now_of(&self, client: usize) -> f64 {
        self.now + Self::skew(client)
    }

    /// Lets somebody connect. Returns the place in `clients`.
    pub fn join(&mut self, config: ClientConfig, line: LineQuality) -> usize {
        let index = self.clients.len();
        let mut place = [0; 16];
        place[..8].copy_from_slice(&(index as u64).to_le_bytes());
        self.clients.push(VirtualClient {
            peer: PeerAddress {
                identity: config.identity,
                place: Some(place),
            },
            session: ClientSession::new(config, self.now + Self::skew(index)),
            line,
            cut: false,
            relayed: false,
            wire: None,
        });
        index
    }

    /// Bytes the host has sent to a client, and the client to the host, over the present connection.
    pub fn traffic(&self, client: usize) -> (usize, usize) {
        self.clients[client]
            .wire
            .as_ref()
            .map_or((0, 0), |wire| (wire.down.sent, wire.up.sent))
    }

    /// Datagrams the host has sent to a client, and the client to the host, over the present connection: each has the overhead of the line.
    pub fn packets(&self, client: usize) -> (usize, usize) {
        self.clients[client]
            .wire
            .as_ref()
            .map_or((0, 0), |wire| (wire.down.count, wire.up.count))
    }

    /// Everything goes on by `step` seconds.
    pub fn step(&mut self, step: f64) {
        self.now += step;
        let now = self.now;
        for index in 0..self.clients.len() {
            self.deliver(index);
        }
        self.host.update(now);
        for index in 0..self.clients.len() {
            let own = now + Self::skew(index);
            self.clients[index].session.update(own);
        }
        self.carry();
    }

    /// `step()` for so many seconds, 100 times in each.
    pub fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds * 100.0).round() as u64 {
            self.step(0.01);
        }
    }

    fn deliver(&mut self, index: usize) {
        let now = self.now;
        let own = now + Self::skew(index);
        let client = &mut self.clients[index];
        let (Some(wire), false) = (&mut client.wire, client.cut) else {
            return;
        };
        for bytes in wire.up.come_messages(now) {
            self.host.receive(wire.conn, &bytes, now);
        }
        for bytes in wire.up.come_packets(now) {
            self.host.receive_packet(wire.conn, &bytes, now);
        }
        self.host.set_line(
            wire.conn,
            wire.down.backlog(now),
            Some(2.0 * client.line.delay + client.line.jitter),
        );
        self.host.set_relayed(wire.conn, client.relayed);
        for bytes in wire.down.come_messages(now) {
            client.session.receive(&bytes, own);
        }
        for bytes in wire.down.come_packets(now) {
            client.session.receive_packet(&bytes, own);
        }
        client.session.set_backlog(wire.up.backlog(now));
        if let Some(reason) = wire.closed_by_host.filter(|_| wire.down.messages.is_empty()) {
            client.session.disconnected(reason, own);
            client.wire = None;
        } else if let Some(reason) = wire.closed_by_client.filter(|_| wire.up.messages.is_empty()) {
            self.host.disconnected(wire.conn, reason, now);
            client.wire = None;
        }
    }

    /// Puts what the sessions want to send on the lines.
    fn carry(&mut self) {
        let now = self.now;
        while let Some(output) = self.host.next_output() {
            let (HostOutput::Message { conn, .. }
            | HostOutput::Packet { conn, .. }
            | HostOutput::Close { conn, .. }) = output;
            let Some(client) = self
                .clients
                .iter_mut()
                .find(|client| client.wire.as_ref().is_some_and(|wire| wire.conn == conn))
            else {
                continue;
            };
            let (Some(wire), line) = (&mut client.wire, client.line) else {
                continue;
            };
            match output {
                HostOutput::Message { bytes, .. } => wire.down.send_message(bytes, now, &line, &mut self.rng),
                HostOutput::Packet { bytes, .. } => wire.down.send_packet(bytes, now, &line, &mut self.rng),
                HostOutput::Close { reason, .. } => wire.closed_by_host = Some(reason),
            }
        }
        for index in 0..self.clients.len() {
            let own = now + Self::skew(index);
            while let Some(output) = self.clients[index].session.next_output() {
                let client = &mut self.clients[index];
                let line = client.line;
                match output {
                    ClientOutput::Connect if client.cut => {
                        client.session.connect_failed(Ended::Unreachable, own);
                    }
                    ClientOutput::Connect => {
                        let conn = ConnId(self.next_conn);
                        self.next_conn += 1;
                        client.wire = Some(Wire {
                            conn,
                            up: Way::new(),
                            down: Way::new(),
                            closed_by_host: None,
                            closed_by_client: None,
                        });
                        self.host.connected(conn, client.peer, now);
                        client.session.connected(own);
                    }
                    ClientOutput::Message(bytes) => {
                        if let Some(wire) = &mut client.wire {
                            wire.up.send_message(bytes, now, &line, &mut self.rng);
                        }
                    }
                    ClientOutput::Packet(bytes) => {
                        if let Some(wire) = &mut client.wire {
                            wire.up.send_packet(bytes, now, &line, &mut self.rng);
                        }
                    }
                    ClientOutput::Close(reason) => {
                        if let Some(wire) = &mut client.wire {
                            wire.closed_by_client = Some(reason);
                        }
                    }
                }
            }
        }
    }
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/motiontelemetry.cpp
//! The connection to the program of a motion platform, on a thread of its own: looking an address up, connecting and sending
//! can each take seconds, which the game must not notice.

use crate::input::Tick;
use crate::motion::{
    MOTION_PACKET, MotionCalculator, MotionFault, MotionPacket, MotionProtocol, MotionSettings, MotionState,
};
use std::io::{self, ErrorKind, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How the connection to the motion platform is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MotionStatus {
    /// Being looked up or connected.
    #[default]
    Connecting,
    /// Packets are being sent. With UDP this doesn't mean that anybody gets them.
    Connected,
    /// It didn't work for this reason and will be tried again.
    Failed(String),
}

/// Why no motion platform can be started.
#[derive(Debug, thiserror::Error)]
pub enum MotionError {
    /// The settings don't allow it.
    #[error(transparent)]
    Settings(#[from] MotionFault),
    /// The system gives no thread.
    #[error("can't start the thread for the motion platform: {0}")]
    Thread(#[from] io::Error),
}

#[derive(Debug, Default)]
struct State {
    /// The newest packet not sent yet.
    packet: Option<[u8; MOTION_PACKET]>,
    status: MotionStatus,
    sent: u64,
    closed: bool,
}

/// What the game and the thread share. The lock is only ever held to copy a few bytes.
#[derive(Debug, Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        // the state is whole at any time, so a panic elsewhere spoils nothing
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_status(&self, status: MotionStatus) {
        self.lock().status = status;
    }

    /// Waits for the next packet. Nothing when the game has closed the connection.
    fn next(&self) -> Option<[u8; MOTION_PACKET]> {
        let mut state = self.lock();
        loop {
            if state.closed {
                return None;
            }
            if let Some(packet) = state.packet.take() {
                return Some(packet);
            }
            state = self.wake.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Waits before the next try. Returns whether the game has closed the connection meanwhile.
    fn pause(&self, time: Duration) -> bool {
        let end = Instant::now() + time;
        let mut state = self.lock();
        while !state.closed {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            let waited = self.wake.wait_timeout(state, left);
            state = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
        true
    }
}

/// How long to wait after a failure.
const RETRY: Duration = Duration::from_secs(3);
/// How long connecting or sending over TCP may take.
const PATIENCE: Duration = Duration::from_secs(3);

/// Sends packets to one address. When packets come faster than they can be sent, only the newest is kept: a seat has no use
/// for where the vehicle was. Dropping it closes the connection without waiting for the thread.
#[derive(Debug)]
pub struct MotionLink {
    shared: Arc<Shared>,
}

impl MotionLink {
    /// Starts connecting and returns at once. Goes on trying until dropped.
    pub fn open(settings: &MotionSettings) -> Result<Self, MotionError> {
        Self::open_with(settings, RETRY)
    }

    fn open_with(settings: &MotionSettings, retry: Duration) -> Result<Self, MotionError> {
        settings.check()?;
        let shared = Arc::new(Shared::default());
        let (theirs, settings) = (Arc::clone(&shared), settings.clone());
        std::thread::Builder::new()
            .name("motion".into())
            .spawn(move || run(&theirs, &settings, retry))?;
        Ok(Self { shared })
    }

    /// Hands a packet over. Never waits for the network.
    pub fn send(&self, packet: MotionPacket) {
        self.shared.lock().packet = Some(packet.to_bytes());
        self.shared.wake.notify_one();
    }

    /// How the connection is now.
    pub fn status(&self) -> MotionStatus {
        self.shared.lock().status.clone()
    }

    /// How many packets went out.
    pub fn sent(&self) -> u64 {
        self.shared.lock().sent
    }
}

impl Drop for MotionLink {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.wake.notify_all();
    }
}

fn run(shared: &Shared, settings: &MotionSettings, retry: Duration) {
    loop {
        shared.set_status(MotionStatus::Connecting);
        match connect(settings).and_then(|mut line| serve(shared, &mut line)) {
            Ok(()) => return,
            Err(error) => shared.set_status(MotionStatus::Failed(error.to_string())),
        }
        if shared.pause(retry) {
            return;
        }
    }
}

enum Line {
    Udp(UdpSocket),
    Tcp(TcpStream),
}

fn connect(settings: &MotionSettings) -> io::Result<Line> {
    let found = (settings.address.as_str(), settings.port).to_socket_addrs()?;
    let mut addresses: Vec<SocketAddr> = found.collect();
    // "localhost" is both; the programs of motion platforms listen on the old kind
    addresses.sort_by_key(SocketAddr::is_ipv6);
    let mut problem = io::Error::new(ErrorKind::NotFound, "the address leads nowhere");
    for address in addresses {
        let line = match settings.protocol {
            MotionProtocol::Udp => connect_udp(address).map(Line::Udp),
            MotionProtocol::Tcp => connect_tcp(address).map(Line::Tcp),
        };
        match line {
            Ok(line) => return Ok(line),
            Err(error) => problem = error,
        }
    }
    Err(problem)
}

fn connect_udp(address: SocketAddr) -> io::Result<UdpSocket> {
    let socket = match address {
        SocketAddr::V4(_) => UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?,
        SocketAddr::V6(_) => UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0))?,
    };
    socket.connect(address)?;
    Ok(socket)
}

fn connect_tcp(address: SocketAddr) -> io::Result<TcpStream> {
    let stream = TcpStream::connect_timeout(&address, PATIENCE)?;
    stream.set_write_timeout(Some(PATIENCE))?;
    // a packet waiting to be joined with the next one comes too late
    stream.set_nodelay(true)?;
    Ok(stream)
}

/// Sends until the game closes the connection. After an error a part of a packet may have gone out, so the stream has to be
/// started again.
fn serve(shared: &Shared, line: &mut Line) -> io::Result<()> {
    shared.set_status(MotionStatus::Connected);
    while let Some(packet) = shared.next() {
        match line {
            Line::Tcp(stream) => stream.write_all(&packet)?,
            Line::Udp(socket) => match socket.send(&packet) {
                Ok(_) => {}
                // nobody listens there yet, which is told about the packet before
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::ConnectionRefused | ErrorKind::ConnectionReset
                    ) =>
                {
                    continue;
                }
                Err(e) => return Err(e),
            },
        }
        shared.lock().sent += 1;
    }
    Ok(())
}

/// A motion platform: makes the packets and sends them.
#[derive(Debug)]
pub struct MotionPlatform {
    settings: MotionSettings,
    calculator: MotionCalculator,
    /// The real time since the last packet. Nothing before the first one.
    elapsed: Option<f64>,
    link: MotionLink,
}

impl MotionPlatform {
    /// Starts connecting to the address in the settings and returns at once.
    pub fn start(settings: MotionSettings) -> Result<Self, MotionError> {
        let link = MotionLink::open(&settings)?;
        Ok(Self {
            settings,
            calculator: MotionCalculator::default(),
            elapsed: None,
            link,
        })
    }

    /// Call once for each picture with the vehicle the player is in. Sends nothing while the simulation is paused.
    pub fn update(&mut self, tick: Tick, state: Option<&MotionState>) {
        let elapsed = self.elapsed.map(|e| e + tick.real_dt);
        if elapsed.is_some_and(|e| e < self.settings.interval) {
            self.elapsed = elapsed;
            return;
        }
        self.elapsed = Some(0.0);
        let Some(state) = state else {
            self.reset();
            return;
        };
        if tick.dt.is_nan() || tick.dt <= 0.0 {
            return;
        }
        let packet = self.calculator.packet(&self.settings, tick.dt, state);
        // the C++ sends these as well; what a platform makes of them is not worth finding out
        if packet.is_finite() {
            self.link.send(packet);
        }
    }

    /// Forgets where the vehicle was. Call it when the player takes another vehicle or the vehicle was put elsewhere, or the
    /// seat gets the jump.
    pub fn reset(&mut self) {
        self.calculator = MotionCalculator::default();
    }

    /// How the connection is now.
    pub fn status(&self) -> MotionStatus {
        self.link.status()
    }

    /// How many packets went out.
    pub fn sent(&self) -> u64 {
        self.link.sent()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::tests::level;
    use std::io::Read;
    use std::net::TcpListener;

    const HERE: (Ipv4Addr, u16) = (Ipv4Addr::LOCALHOST, 0);
    const LONG: Option<Duration> = Some(Duration::from_secs(10));
    const TICK: Tick = Tick {
        dt: 0.02,
        real_dt: 0.02,
    };

    fn settings(protocol: MotionProtocol, port: u16) -> MotionSettings {
        MotionSettings {
            enabled: true,
            protocol,
            address: "127.0.0.1".into(),
            port,
            ..MotionSettings::default()
        }
    }

    fn wait_until(mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(10), "waited too long");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn a_datagram_is_one_packet() {
        let receiver = UdpSocket::bind(HERE).unwrap();
        receiver.set_read_timeout(LONG).unwrap();
        let port = receiver.local_addr().unwrap().port();
        let settings = settings(MotionProtocol::Udp, port);
        let mut platform = MotionPlatform::start(settings.clone()).unwrap();
        platform.update(TICK, Some(&level()));
        let mut buffer = [0; 100];
        assert_eq!(receiver.recv(&mut buffer).unwrap(), MOTION_PACKET);
        let expected = MotionCalculator::default().packet(&settings, 0.02, &level());
        assert_eq!(buffer[..MOTION_PACKET], expected.to_bytes());
        wait_until(|| platform.sent() == 1);
        assert_eq!(platform.status(), MotionStatus::Connected);
    }

    #[test]
    fn a_stream_has_one_packet_after_another_and_ends_with_the_platform() {
        let listener = TcpListener::bind(HERE).unwrap();
        let port = listener.local_addr().unwrap().port();
        let link = MotionLink::open(&settings(MotionProtocol::Tcp, port)).unwrap();
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(LONG).unwrap();
        for i in 0..20 {
            let packet = MotionPacket([i as f32; 12]);
            link.send(packet);
            let mut buffer = [0; MOTION_PACKET];
            stream.read_exact(&mut buffer).unwrap();
            assert_eq!(buffer, packet.to_bytes());
        }
        drop(link);
        assert_eq!(stream.read(&mut [0; 1]).unwrap(), 0);
    }

    #[test]
    fn a_lost_stream_is_opened_again() {
        let listener = TcpListener::bind(HERE).unwrap();
        let port = listener.local_addr().unwrap().port();
        let settings = settings(MotionProtocol::Tcp, port);
        let link = MotionLink::open_with(&settings, Duration::from_millis(10)).unwrap();
        drop(listener.accept().unwrap());
        listener.set_nonblocking(true).unwrap();
        // the loss shows when something is sent
        let mut again = None;
        wait_until(|| {
            link.send(MotionPacket([1.0; 12]));
            again = listener.accept().ok();
            again.is_some()
        });
        let mut stream = again.unwrap().0;
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(LONG).unwrap();
        link.send(MotionPacket([1.0; 12]));
        let mut buffer = [0; MOTION_PACKET];
        stream.read_exact(&mut buffer).unwrap();
        assert_eq!(buffer, MotionPacket([1.0; 12]).to_bytes());
    }

    #[test]
    fn a_program_which_does_not_read_does_not_hold_the_game_up() {
        let listener = TcpListener::bind(HERE).unwrap();
        let port = listener.local_addr().unwrap().port();
        let link = MotionLink::open(&settings(MotionProtocol::Tcp, port)).unwrap();
        let _unread = listener.accept().unwrap();
        let start = Instant::now();
        for i in 0..100_000 {
            link.send(MotionPacket([i as f32; 12]));
        }
        drop(link);
        // each would wait for PATIENCE if it were sent from here
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
    }

    #[test]
    fn a_closed_port_is_told_and_tried_again() {
        let port = {
            let listener = TcpListener::bind(HERE).unwrap();
            listener.local_addr().unwrap().port()
        };
        let settings = settings(MotionProtocol::Tcp, port);
        let link = MotionLink::open_with(&settings, Duration::from_secs(60)).unwrap();
        wait_until(|| matches!(link.status(), MotionStatus::Failed(_)));
        assert_eq!(link.sent(), 0);
    }

    #[test]
    fn without_a_wish_of_the_player_nothing_starts() {
        let result = MotionPlatform::start(MotionSettings::default());
        assert!(matches!(
            result,
            Err(MotionError::Settings(MotionFault::Disabled))
        ));
    }

    #[test]
    fn packets_keep_their_distance_and_stop_in_a_pause() {
        let receiver = UdpSocket::bind(HERE).unwrap();
        receiver.set_read_timeout(LONG).unwrap();
        let port = receiver.local_addr().unwrap().port();
        let mut platform = MotionPlatform::start(MotionSettings {
            interval: 0.05,
            ..settings(MotionProtocol::Udp, port)
        })
        .unwrap();
        let mut buffer = [0; MOTION_PACKET];
        let mut times = Vec::new();
        for i in 0..9 {
            let state = MotionState {
                time: f64::from(i),
                ..level()
            };
            let before = platform.elapsed;
            platform.update(TICK, Some(&state));
            if before.is_none_or(|e| e + 0.02 >= 0.05) {
                receiver.recv(&mut buffer).unwrap();
                times.push(f32::from_le_bytes(*buffer.first_chunk().unwrap()));
            }
        }
        assert_eq!(times, [0.0, 3.0, 6.0]);
        let paused = Tick {
            dt: 0.0,
            real_dt: 1.0,
        };
        platform.update(paused, Some(&level()));
        let broken = MotionState {
            speed: f64::NAN,
            ..level()
        };
        platform.update(
            Tick {
                dt: 0.02,
                real_dt: 1.0,
            },
            Some(&broken),
        );
        // would be told by the time if anything had gone out in between
        let last = MotionState {
            time: 77.0,
            ..level()
        };
        platform.update(
            Tick {
                dt: 0.02,
                real_dt: 1.0,
            },
            Some(&last),
        );
        receiver.recv(&mut buffer).unwrap();
        assert_eq!(f32::from_le_bytes(*buffer.first_chunk().unwrap()), 77.0);
    }
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/uart.cpp (setup_port, find_ports)
//! The serial ports of this computer. Each open port has a thread of its own, since opening and writing can take long.

use crate::desk::{DeskPort, DeskPorts};
use serialport::{ClearBuffer, SerialPort};
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError, sync_channel};
use std::thread::JoinHandle;
use std::time::Duration;

/// The rates offered for a desk.
pub const BAUD_RATES: [u32; 15] = [
    300, 1200, 2400, 4800, 9600, 19200, 38400, 57600, 74880, 115_200, 230_400, 250_000, 500_000, 1_000_000,
    2_000_000,
];

/// The serial ports of this computer.
#[derive(Clone, Copy, Debug, Default)]
pub struct SerialPorts;

impl SerialPorts {
    /// The names of the ports there are now. Doesn't open any.
    pub fn names() -> io::Result<Vec<String>> {
        let ports = serialport::available_ports()?;
        Ok(ports.into_iter().map(|port| port.port_name).collect())
    }
}

impl DeskPorts for SerialPorts {
    /// Returns at once. That a port can't be opened is told by the first read after it became clear.
    fn open(&mut self, port: &str, baud: u32) -> io::Result<Box<dyn DeskPort>> {
        let name = port.to_owned();
        let open = move || -> io::Result<Box<dyn SerialPort>> {
            let port = serialport::new(name, baud).timeout(READ_WAIT).open()?;
            port.clear(ClearBuffer::All)?;
            Ok(port)
        };
        Ok(Box::new(Link::start(open)?))
    }
}

/// How long the thread waits for bytes before it looks for something to send.
const READ_WAIT: Duration = Duration::from_millis(5);
/// How many messages may wait in each direction.
const QUEUE: usize = 256;

/// A stream served by its own thread.
struct Link {
    /// Taken on closing, which tells the thread to end.
    to_send: Option<SyncSender<Vec<u8>>>,
    received: Receiver<io::Result<Vec<u8>>>,
    unsent: Arc<AtomicUsize>,
    thread: Option<JoinHandle<()>>,
}

impl Link {
    fn start<S: Read + Write>(open: impl FnOnce() -> io::Result<S> + Send + 'static) -> io::Result<Self> {
        let (to_send, orders) = sync_channel::<Vec<u8>>(QUEUE);
        let (results, received) = sync_channel(QUEUE);
        let unsent = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&unsent);
        let work = move || {
            if let Err(error) = open().and_then(|stream| serve(stream, &orders, &results, &counter)) {
                // if nobody listens any more, nobody needs to know
                let _closed = results.send(Err(error));
            }
        };
        let thread = std::thread::Builder::new().name("desk".into()).spawn(work)?;
        Ok(Self {
            to_send: Some(to_send),
            received,
            unsent,
            thread: Some(thread),
        })
    }
}

fn serve<S: Read + Write>(
    mut stream: S,
    orders: &Receiver<Vec<u8>>,
    results: &SyncSender<io::Result<Vec<u8>>>,
    unsent: &AtomicUsize,
) -> io::Result<()> {
    let mut buffer = [0; 256];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => {}
            Ok(count) => {
                let bytes = buffer.get(..count).unwrap_or_default().to_vec();
                // When the game doesn't read, what comes is dropped: old positions of levers are worth nothing.
                if let Err(TrySendError::Disconnected(_)) = results.try_send(Ok(bytes)) {
                    return Ok(());
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) => {}
            Err(e) => return Err(e),
        }
        loop {
            // the read above waits, except on streams without a timeout, which must not spin
            match orders.recv_timeout(Duration::from_millis(1)) {
                Ok(bytes) => {
                    let sent = stream.write_all(&bytes);
                    unsent.fetch_sub(1, Ordering::AcqRel);
                    sent?;
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return stream.flush(),
            }
        }
    }
}

fn lost() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "the connection has ended")
}

impl DeskPort for Link {
    fn read(&mut self) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        // no more than there was room for, so that this ends however fast the bytes come
        for _ in 0..QUEUE {
            match self.received.try_recv() {
                Ok(result) => bytes.extend(result?),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) if bytes.is_empty() => return Err(lost()),
                Err(TryRecvError::Disconnected) => break,
            }
        }
        Ok(bytes)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        let sender = self.to_send.as_ref().ok_or_else(lost)?;
        self.unsent.fetch_add(1, Ordering::AcqRel);
        sender.try_send(bytes.to_vec()).map_err(|e| {
            self.unsent.fetch_sub(1, Ordering::AcqRel);
            match e {
                TrySendError::Full(_) => io::Error::new(io::ErrorKind::TimedOut, "the port doesn't send"),
                TrySendError::Disconnected(_) => lost(),
            }
        })
    }

    fn is_idle(&self) -> bool {
        self.unsent.load(Ordering::Acquire) == 0
    }
}

impl Drop for Link {
    /// Closes the port after the last frame went out. A thread which hangs in the driver is left behind rather than the game.
    fn drop(&mut self) {
        self.to_send = None;
        let Some(thread) = self.thread.take() else {
            return;
        };
        for _ in 0..50 {
            if thread.is_finished() {
                // a panic there would have been reported already
                let _result = thread.join();
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::time::Instant;

    /// A stream which gives some bytes and then times out, or breaks.
    struct Fake {
        input: Vec<u8>,
        breaks: bool,
        written: Arc<Mutex<Vec<u8>>>,
    }

    impl Read for Fake {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.input.is_empty() {
                let kind = if self.breaks {
                    io::ErrorKind::BrokenPipe
                } else {
                    io::ErrorKind::TimedOut
                };
                return Err(kind.into());
            }
            buffer[0] = self.input.remove(0);
            Ok(1)
        }
    }

    impl Write for Fake {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.written.lock().unwrap().extend(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn link(breaks: bool) -> (Link, Arc<Mutex<Vec<u8>>>) {
        let written = Arc::new(Mutex::new(Vec::new()));
        let fake = Fake {
            input: vec![1, 2, 3],
            breaks,
            written: Arc::clone(&written),
        };
        (Link::start(move || Ok(fake)).unwrap(), written)
    }

    /// Calls `done` until it gives something, for at most ten seconds.
    fn wait<T>(mut done: impl FnMut() -> Option<T>) -> T {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            if let Some(result) = done() {
                return result;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("nothing came in 10 seconds")
    }

    #[test]
    fn bytes_go_both_ways_and_the_last_ones_arrive() {
        let (mut link, written) = link(false);
        let mut got = Vec::new();
        wait(|| {
            got.extend(link.read().unwrap());
            (got.len() == 3).then_some(())
        });
        assert_eq!(got, [1, 2, 3]);
        link.write(&[7, 8]).unwrap();
        wait(|| link.is_idle().then_some(()));
        link.write(&[9]).unwrap();
        drop(link);
        assert_eq!(*written.lock().unwrap(), [7, 8, 9]);
    }

    #[test]
    fn a_broken_port_is_reported() {
        let (mut link, _) = link(true);
        let kind = wait(|| link.read().err().map(|e| e.kind()));
        assert_eq!(kind, io::ErrorKind::BrokenPipe);
        // the thread tells the fault first and is gone a moment later: only then every reading fails
        wait(|| link.read().err());
    }

    #[test]
    fn a_port_which_does_not_open_is_reported_later() {
        let mut link = Link::start(|| Err::<Fake, _>(io::ErrorKind::NotFound.into())).unwrap();
        let kind = wait(|| link.read().err().map(|e| e.kind()));
        assert_eq!(kind, io::ErrorKind::NotFound);
    }
}

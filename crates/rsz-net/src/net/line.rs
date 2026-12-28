// SPDX-License-Identifier: MPL-2.0
//! One connection: the messages one after another in one stream, each with its length before it, and the packets in datagrams.

use super::{CLOSED_WITHIN, HANDSHAKE, LAST_WORDS};
use crate::session::CloseReason;
use iroh::endpoint::{Connection, ConnectionError, RecvStream, SendStream, VarInt};
use iroh::{RelayUrl, TransportAddr};
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::mpsc;

enum Item {
    Message(Vec<u8>),
    Close(CloseReason),
}

/// The sending end of a connection. Nothing here waits.
pub(super) struct Line {
    connection: Connection,
    items: mpsc::UnboundedSender<Item>,
    /// Bytes of messages which haven't gone out yet. The session gives the line up when it's too many.
    waiting: Arc<AtomicUsize>,
    closing: AtomicBool,
}

/// By which way a connection goes. Addresses of players are nobody's business.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Way {
    /// To the other computer itself.
    Straight,
    Relay(RelayUrl),
}

impl std::fmt::Display for Way {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Straight => f.write_str("straight"),
            Self::Relay(relay) => relay.fmt(f),
        }
    }
}

impl Line {
    pub fn new(connection: Connection, send: SendStream) -> Self {
        let (items, queue) = mpsc::unbounded_channel();
        let waiting = Arc::new(AtomicUsize::new(0));
        tokio::spawn(write(connection.clone(), send, queue, waiting.clone()));
        Self {
            connection,
            items,
            waiting,
            closing: AtomicBool::new(false),
        }
    }

    pub fn send_message(&self, bytes: Vec<u8>) {
        self.waiting.fetch_add(bytes.len(), Ordering::Relaxed);
        // if the line is broken, the one who reads from it tells the session
        let _ = self.items.send(Item::Message(bytes));
    }

    /// If too many wait, the oldest ones are dropped: they are worth the least.
    pub fn send_packet(&self, bytes: Vec<u8>) {
        if let Err(error) = self.connection.send_datagram(bytes.into()) {
            tracing::trace!(%error, "a datagram isn't sent");
        }
    }

    /// Closes it when everything before has come to the other side, or after a while if it doesn't read.
    pub fn close(&self, reason: CloseReason) {
        if self.items.send(Item::Close(reason)).is_err() {
            return self.close_now(reason);
        }
        if self.closing.swap(true, Ordering::Relaxed) {
            return;
        }
        let connection = self.connection.clone();
        tokio::spawn(async move {
            if tokio::time::timeout(CLOSED_WITHIN, connection.closed())
                .await
                .is_err()
            {
                close_now(&connection, reason);
            }
        });
    }

    /// Closes it whatever still waits.
    pub fn close_now(&self, reason: CloseReason) {
        close_now(&self.connection, reason);
    }

    /// It's only there for the last words.
    pub fn is_closing(&self) -> bool {
        self.closing.load(Ordering::Relaxed)
    }

    pub fn waiting(&self) -> usize {
        self.waiting.load(Ordering::Relaxed)
    }

    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    /// Which way is used. None as long as none is chosen.
    pub fn way(&self) -> Option<Way> {
        let paths = self.connection.paths();
        let used = paths.iter().find(|path| path.is_selected())?;
        Some(match used.remote_addr() {
            TransportAddr::Relay(relay) => Way::Relay(relay.clone()),
            _ => Way::Straight,
        })
    }

    /// The address of the other computer, if it's reached straight.
    pub fn address(&self) -> Option<IpAddr> {
        let paths = self.connection.paths();
        let used = paths.iter().find(|path| path.is_selected())?;
        match used.remote_addr() {
            TransportAddr::Ip(address) => Some(address.ip()),
            _ => None,
        }
    }

    /// Seconds there and back on the way which is used.
    pub fn round_trip(&self) -> Option<f64> {
        let paths = self.connection.paths();
        paths
            .iter()
            .find(|path| path.is_selected())
            .map(|path| path.rtt().as_secs_f64())
    }
}

fn close_now(connection: &Connection, reason: CloseReason) {
    connection.close(VarInt::from_u32(reason.code()), b"");
}

async fn write(
    connection: Connection,
    mut send: SendStream,
    mut queue: mpsc::UnboundedReceiver<Item>,
    waiting: Arc<AtomicUsize>,
) {
    while let Some(item) = queue.recv().await {
        match item {
            Item::Message(bytes) => {
                let length = (bytes.len() as u32).to_le_bytes();
                let sent = async {
                    send.write_all(&length).await?;
                    send.write_all(&bytes).await
                };
                if sent.await.is_err() {
                    return;
                }
                waiting.fetch_sub(bytes.len(), Ordering::Relaxed);
            }
            Item::Close(reason) => {
                // what isn't acknowledged when the connection is closed is thrown away, and so is what the other side has got but not
                // read yet
                if send.finish().is_ok() {
                    let _ = tokio::time::timeout(LAST_WORDS, send.stopped()).await;
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                close_now(&connection, reason);
                return;
            }
        }
    }
    // nobody will send anything any more
    close_now(&connection, CloseReason::Lost);
}

/// Reads the next message. None when no more come, or when it's longer than it may be.
pub(super) async fn read(receive: &mut RecvStream, longest: usize) -> Option<Vec<u8>> {
    let mut length = [0; 4];
    receive.read_exact(&mut length).await.ok()?;
    let length = u32::from_le_bytes(length) as usize;
    if length > longest {
        tracing::warn!(length, "a message is longer than it may be");
        return None;
    }
    let mut bytes = vec![0; length];
    receive.read_exact(&mut bytes).await.ok()?;
    Some(bytes)
}

/// Why the connection is over. Nothing can be read from it any more; if the other side doesn't close it, this one does.
pub(super) async fn end_of(connection: &Connection) -> CloseReason {
    let error = match tokio::time::timeout(Duration::from_secs(1), connection.closed()).await {
        Ok(error) => error,
        Err(_) => {
            close_now(connection, CloseReason::Misbehaviour);
            return CloseReason::Lost;
        }
    };
    match error {
        ConnectionError::ApplicationClosed(close) => CloseReason::from_code(close.error_code.into_inner()),
        _ => CloseReason::Lost,
    }
}

/// Something which has to happen within the time of a handshake.
pub(super) async fn soon<T, E>(what: impl Future<Output = Result<T, E>>) -> Option<T> {
    tokio::time::timeout(HANDSHAKE, what).await.ok()?.ok()
}

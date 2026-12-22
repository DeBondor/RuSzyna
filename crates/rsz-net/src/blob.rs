// SPDX-License-Identifier: MPL-2.0
//! Large things (the state of the world, of a train) in parts, so that the rest of the talk isn't held up behind them.

use crate::bounded::Bytes;
use crate::message::{BLOB_PART, BlobBegin, BlobKind};
use std::collections::VecDeque;
use std::sync::Arc;

/// The state of the world is this large at most.
pub const MAX_WORLD: usize = 64 * 1024 * 1024;
/// The state of a train is this large at most.
pub const MAX_TRAIN: usize = 1024 * 1024;
/// More large things don't wait for one connection.
const MOST_WAITING: usize = 8;

fn hash(bytes: &[u8]) -> [u8; 16] {
    let mut short = [0; 16];
    short.copy_from_slice(&blake3::hash(bytes).as_bytes()[..16]);
    short
}

/// What goes out next of the large things which wait.
#[derive(Clone, Debug, PartialEq)]
pub enum BlobPiece {
    Begin(BlobBegin),
    Part(Bytes<BLOB_PART>),
}

struct Outgoing {
    kind: BlobKind,
    bytes: Arc<[u8]>,
    /// None until the beginning went out.
    sent: Option<usize>,
}

/// Sends large things one after another.
#[derive(Default)]
pub struct BlobSender {
    waiting: VecDeque<Outgoing>,
}

impl BlobSender {
    /// Returns false if too much waits already, or it's larger than it may be.
    pub fn add(&mut self, kind: BlobKind, bytes: Arc<[u8]>) -> bool {
        let is_checkpoint = |kind: &BlobKind| matches!(kind, BlobKind::Checkpoint { .. });
        if is_checkpoint(&kind) {
            // the newer one says it all
            self.waiting
                .retain(|one| one.sent.is_some() || !is_checkpoint(&one.kind));
        }
        if self.waiting.len() >= MOST_WAITING || bytes.len() > most(&kind) {
            return false;
        }
        self.waiting.push_back(Outgoing {
            kind,
            bytes,
            sent: None,
        });
        true
    }

    /// Whether nothing waits any more.
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// Whether the next piece is one of the state of the world, which is the large one.
    pub fn is_at_world(&self) -> bool {
        self.waiting
            .front()
            .is_some_and(|first| first.kind == BlobKind::World)
    }

    /// The next message to send. None if nothing waits.
    pub fn next_piece(&mut self) -> Option<BlobPiece> {
        let first = self.waiting.front_mut()?;
        let Some(sent) = first.sent else {
            first.sent = Some(0);
            let begin = BlobBegin {
                kind: first.kind.clone(),
                size: first.bytes.len() as u32,
                hash: hash(&first.bytes),
            };
            if first.bytes.is_empty() {
                self.waiting.pop_front();
            }
            return Some(BlobPiece::Begin(begin));
        };
        let end = first.bytes.len().min(sent + BLOB_PART);
        let part = Bytes::new(first.bytes[sent..end].to_vec())?;
        first.sent = Some(end);
        if end == first.bytes.len() {
            self.waiting.pop_front();
        }
        Some(BlobPiece::Part(part))
    }
}

fn most(kind: &BlobKind) -> usize {
    match kind {
        BlobKind::World => MAX_WORLD,
        _ => MAX_TRAIN,
    }
}

/// Puts the parts together again.
#[derive(Default)]
pub struct BlobReceiver {
    coming: Option<(BlobBegin, Vec<u8>)>,
}

/// The parts don't make what was announced: whoever sends them is broken or means harm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlobError;

impl BlobReceiver {
    /// The beginning of a large thing. An empty one is there at once.
    pub fn begin(&mut self, begin: BlobBegin) -> Result<Option<(BlobKind, Vec<u8>)>, BlobError> {
        if self.coming.is_some() || begin.size as usize > most(&begin.kind) {
            return Err(BlobError);
        }
        if begin.size == 0 {
            return Ok(Some((begin.kind, Vec::new())));
        }
        // the memory grows with what comes, not with what was announced
        self.coming = Some((begin, Vec::new()));
        Ok(None)
    }

    /// The next part. Gives the whole when it was the last one.
    pub fn part(&mut self, part: &[u8]) -> Result<Option<(BlobKind, Vec<u8>)>, BlobError> {
        let (begin, bytes) = self.coming.as_mut().ok_or(BlobError)?;
        let size = begin.size as usize;
        if part.is_empty() || bytes.len() + part.len() > size {
            return Err(BlobError);
        }
        bytes.extend_from_slice(part);
        if bytes.len() < size {
            return Ok(None);
        }
        let (begin, bytes) = self.coming.take().ok_or(BlobError)?;
        if hash(&bytes) != begin.hash {
            return Err(BlobError);
        }
        Ok(Some((begin.kind, bytes)))
    }

    /// Whether something is on its way.
    pub fn is_busy(&self) -> bool {
        self.coming.is_some()
    }

    /// How much of the state of the world has come, 0 to 1. None if it isn't on its way.
    pub fn world_progress(&self) -> Option<f32> {
        let (begin, bytes) = self.coming.as_ref()?;
        (begin.kind == BlobKind::World).then(|| bytes.len() as f32 / begin.size as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bounded::List;
    use crate::message::LeaveMode;
    use rsz_core::VehicleId;

    fn deliver(
        receiver: &mut BlobReceiver,
        piece: BlobPiece,
    ) -> Result<Option<(BlobKind, Vec<u8>)>, BlobError> {
        match piece {
            BlobPiece::Begin(begin) => receiver.begin(begin),
            BlobPiece::Part(part) => receiver.part(&part),
        }
    }

    #[test]
    fn large_things_come_whole_and_in_their_order() {
        let world: Arc<[u8]> = (0..100_000_u32).map(|i| (i * 7) as u8).collect();
        let left = BlobKind::TrainLeft {
            vehicles: List::first(vec![VehicleId(4)]),
            at: 5.0,
            mode: LeaveMode::Braked,
        };
        let mut sender = BlobSender::default();
        assert!(sender.add(BlobKind::World, world.clone()));
        assert!(sender.add(left.clone(), Arc::from([])));
        let mut receiver = BlobReceiver::default();
        let mut come = Vec::new();
        while let Some(piece) = sender.next_piece() {
            come.extend(deliver(&mut receiver, piece).unwrap());
        }
        assert_eq!(come, [(BlobKind::World, world.to_vec()), (left, Vec::new())]);
    }

    #[test]
    fn what_was_not_announced_is_refused() {
        let begin = BlobBegin {
            kind: BlobKind::World,
            size: 4,
            hash: hash(b"abcd"),
        };
        let mut receiver = BlobReceiver::default();
        assert_eq!(receiver.part(b"abcd"), Err(BlobError));
        receiver.begin(begin.clone()).unwrap();
        assert_eq!(receiver.begin(begin.clone()), Err(BlobError));
        assert_eq!(receiver.part(b""), Err(BlobError));
        assert_eq!(receiver.part(b"ab"), Ok(None));
        assert_eq!(receiver.world_progress(), Some(0.5));
        assert_eq!(receiver.part(b"cde"), Err(BlobError));
        assert_eq!(receiver.part(b"cx"), Err(BlobError));
        // a train of 60 MB is none
        let kind = BlobKind::Checkpoint {
            vehicles: List::first(vec![VehicleId(1)]),
            at: 0.0,
        };
        assert_eq!(
            BlobReceiver::default().begin(BlobBegin {
                kind,
                size: 60 << 20,
                hash: [0; 16]
            }),
            Err(BlobError)
        );
    }

    #[test]
    fn only_the_newest_checkpoint_waits() {
        let mut sender = BlobSender::default();
        for i in 0..100 {
            assert!(sender.add(
                BlobKind::Checkpoint {
                    vehicles: List::first(vec![VehicleId(1)]),
                    at: f64::from(i)
                },
                Arc::from([1, 2, 3])
            ));
        }
        assert_eq!(sender.waiting.len(), 1);
        assert!(!sender.add(
            BlobKind::Checkpoint {
                vehicles: List::first(vec![VehicleId(1)]),
                at: 0.0
            },
            vec![0; MAX_TRAIN + 1].into()
        ));
    }
}

// SPDX-License-Identifier: MPL-2.0
//! The state of the world for whoever joins or is back: sections of several channels, packed, in parts, and only what isn't there
//! yet.
//!
//! The host cuts the state into chunks where its contents say so and not at fixed places, so that a byte more at the beginning
//! moves nothing behind it. It offers a list with a hash of each. The client asks for those it hasn't got: whoever lost the
//! connection in the middle, or was in the world a minute ago, has most of them, even though the world has gone on meanwhile
//! and it's another state. The chunks come packed one by one, and each is checked by its hash.

use crate::bounded::{Bytes, List};
use crate::channel::{ChannelId, MAX_CHANNELS};
use rsz_core::Rng;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

/// The state of the world is this large at most, unpacked.
pub const MAX_STATE: usize = 64 * 1024 * 1024;
/// The sizes of a chunk, unpacked: the last one of a section may be shorter.
const LEAST_CHUNK: usize = 8 * 1024;
pub(crate) const MOST_CHUNK: usize = 32 * 1024;
/// A place is a cut if these bits of the hash of what is before it are 0: so chunks are of 16 KiB in the middle.
const CUT: u64 = (LEAST_CHUNK as u64 - 1) << 40;
/// A state of the largest size has at most so many.
const MOST_CHUNKS: usize = MAX_STATE / LEAST_CHUNK + MAX_CHANNELS;
/// The most chunks in one message of an offer.
pub const OFFER_CHUNKS: usize = 4096;
/// The most ranges of chunks somebody can ask for.
pub const MAX_RANGES: usize = MOST_CHUNKS / 2 + 1;
/// Quick to pack; the next levels take twice the time for a few percent.
const LEVEL: u8 = 3;
/// Chunks of a state which is there are kept up to this size, for the case that the connection is lost, bytes.
const KEPT: usize = 16 * 1024 * 1024;

/// The beginning of a hash of a chunk.
pub type ChunkHash = [u8; 16];

/// The part of the state which one channel has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Section {
    /// `ChannelId::WORLD` for what has no channel.
    pub channel: ChannelId,
    pub version: u16,
    /// Opaque here.
    pub data: Vec<u8>,
}

/// The whole state of a moment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorldState {
    pub sections: Vec<Section>,
}

impl WorldState {
    /// Adds the state of a channel.
    pub fn with(mut self, channel: ChannelId, version: u16, data: Vec<u8>) -> Self {
        self.sections.push(Section {
            channel,
            version,
            data,
        });
        self
    }

    /// The state of a channel. None if there is none, or not in this version.
    pub fn section(&self, channel: ChannelId, version: u16) -> Option<&[u8]> {
        self.sections
            .iter()
            .find(|section| section.channel == channel && section.version == version)
            .map(|section| &*section.data)
    }

    /// Cuts and packs it: a state of 3 MB takes some 50 ms, so better before the session is locked.
    pub fn pack(&self) -> PackedState {
        PackedState::new(self)
    }
}

impl From<Vec<u8>> for WorldState {
    /// All of it as one section of `ChannelId::WORLD`, version 0.
    fn from(data: Vec<u8>) -> Self {
        Self::default().with(ChannelId::WORLD, 0, data)
    }
}

/// A section, as it's told of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionHead {
    pub channel: ChannelId,
    pub version: u16,
    pub size: u32,
}

/// A chunk, as it's told of. All the sections one after another are made of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkHead {
    pub hash: ChunkHash,
    pub size: u32,
}

/// What there is of a state. A long list comes in several of them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StateOffer {
    /// Only in the first one.
    pub sections: List<SectionHead, MAX_CHANNELS>,
    pub chunks: List<ChunkHead, OFFER_CHUNKS>,
    /// Another one follows.
    pub more: bool,
}

/// The chunks somebody hasn't got: from which on, and how many, in their order.
pub type Ranges = List<(u16, u16), MAX_RANGES>;

/// A chunk on its way: packed, or as it is if it doesn't get shorter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StatePart {
    pub number: u16,
    pub data: Bytes<MOST_CHUNK>,
}

fn hash(bytes: &[u8]) -> ChunkHash {
    let mut short = [0; 16];
    short.copy_from_slice(&blake3::hash(bytes).as_bytes()[..16]);
    short
}

/// Packs bytes; as they are if they don't get shorter by it.
pub(crate) fn pack(bytes: &[u8]) -> Vec<u8> {
    let packed = miniz_oxide::deflate::compress_to_vec(bytes, LEVEL);
    if packed.len() < bytes.len() {
        packed
    } else {
        bytes.to_vec()
    }
}

/// The bytes which `pack()` got, of which it's known how many they are. None if they aren't.
pub(crate) fn unpack(packed: Vec<u8>, size: usize) -> Option<Vec<u8>> {
    if packed.len() == size {
        return Some(packed);
    }
    // no more memory than the size, whatever a stranger has packed
    miniz_oxide::inflate::decompress_to_vec_with_limit(&packed, size)
        .ok()
        .filter(|bytes| bytes.len() == size)
}

/// Where to cut: a rolling hash of the last 64 bytes with a number for each value of a byte ("gear").
struct Cutter {
    gear: Vec<u64>,
}

impl Cutter {
    fn new() -> Self {
        let mut rng = Rng::named(0, "chunks of the state");
        Self {
            gear: (0..256).map(|_| rng.next_u64()).collect(),
        }
    }

    /// The length of the first chunk of these bytes.
    fn cut(&self, bytes: &[u8]) -> usize {
        let most = bytes.len().min(MOST_CHUNK);
        let mut hash = 0_u64;
        for (place, byte) in bytes[..most].iter().enumerate().skip(LEAST_CHUNK - 64) {
            hash = (hash << 1).wrapping_add(self.gear[usize::from(*byte)]);
            if place >= LEAST_CHUNK && hash & CUT == 0 {
                return place;
            }
        }
        most
    }
}

/// A state which is ready to be sent, to any number of players.
#[derive(Clone, Debug, Default)]
pub struct PackedState {
    sections: Vec<SectionHead>,
    chunks: Vec<ChunkHead>,
    parts: Vec<Arc<[u8]>>,
    size: usize,
}

impl PackedState {
    fn new(state: &WorldState) -> Self {
        let cutter = Cutter::new();
        let mut packed = Self {
            size: state.sections.iter().map(|section| section.data.len()).sum(),
            ..Self::default()
        };
        if !packed.fits(state.sections.len()) {
            // nobody could take it: it isn't worth the time
            return packed;
        }
        for section in &state.sections {
            packed.sections.push(SectionHead {
                channel: section.channel,
                version: section.version,
                size: section.data.len() as u32,
            });
            let mut rest = &section.data[..];
            while !rest.is_empty() {
                let (chunk, after) = rest.split_at(cutter.cut(rest));
                packed.chunks.push(ChunkHead {
                    hash: hash(chunk),
                    size: chunk.len() as u32,
                });
                packed.parts.push(pack(chunk).into());
                rest = after;
            }
        }
        packed
    }

    fn fits(&self, sections: usize) -> bool {
        self.size <= MAX_STATE && sections <= MAX_CHANNELS
    }

    /// Whether it isn't too large to be sent.
    pub fn is_sendable(&self) -> bool {
        self.fits(self.sections.len()) && (self.size == 0 || !self.chunks.is_empty())
    }

    /// Bytes, unpacked.
    pub fn size(&self) -> usize {
        self.size
    }

    /// Bytes which go over the line to somebody who has nothing of it.
    pub fn packed_size(&self) -> usize {
        self.parts.iter().map(|part| part.len()).sum()
    }

    pub(crate) fn offer(&self) -> Vec<StateOffer> {
        let mut offers: Vec<StateOffer> = self
            .chunks
            .chunks(OFFER_CHUNKS)
            .map(|some| StateOffer {
                sections: List::default(),
                chunks: List::first(some.to_vec()),
                more: true,
            })
            .collect();
        if offers.is_empty() {
            offers.push(StateOffer {
                sections: List::default(),
                chunks: List::default(),
                more: true,
            });
        }
        if let Some(first) = offers.first_mut() {
            first.sections = List::first(self.sections.clone());
        }
        if let Some(last) = offers.last_mut() {
            last.more = false;
        }
        offers
    }
}

impl From<WorldState> for PackedState {
    fn from(state: WorldState) -> Self {
        state.pack()
    }
}

impl From<Vec<u8>> for PackedState {
    fn from(state: Vec<u8>) -> Self {
        WorldState::from(state).pack()
    }
}

/// Sends the chunks somebody asked for.
#[derive(Debug)]
pub(crate) struct StateSender {
    state: Arc<PackedState>,
    wanted: VecDeque<u16>,
}

impl StateSender {
    /// None if they aren't chunks of this state, each at most once and in their order.
    pub fn new(state: Arc<PackedState>, ranges: &Ranges) -> Option<Self> {
        let mut wanted = VecDeque::new();
        let mut next = 0;
        for (from, count) in ranges.iter() {
            let (from, count) = (usize::from(*from), usize::from(*count));
            if from < next || count == 0 || from + count > state.parts.len() {
                return None;
            }
            wanted.extend((from..from + count).map(|number| number as u16));
            next = from + count;
        }
        Some(Self { state, wanted })
    }

    pub fn is_done(&self) -> bool {
        self.wanted.is_empty()
    }

    /// The size of the next one, bytes.
    pub fn next_size(&self) -> Option<usize> {
        let number = self.wanted.front()?;
        self.state.parts.get(usize::from(*number)).map(|part| part.len())
    }

    pub fn next_part(&mut self) -> Option<StatePart> {
        let number = self.wanted.pop_front()?;
        let data = Bytes::new(self.state.parts.get(usize::from(number))?.to_vec())?;
        Some(StatePart { number, data })
    }
}

/// How far the state of the world has come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StateProgress {
    /// Bytes, unpacked: those which are here, and all of them.
    pub done: usize,
    pub total: usize,
    /// Of `done`: was here before, so it hasn't come over the line.
    pub known: usize,
}

impl StateProgress {
    /// 0 to 1.
    pub fn share(&self) -> f32 {
        if self.total == 0 {
            1.0
        } else {
            (self.done as f64 / self.total as f64) as f32
        }
    }
}

/// The host sent something which is no state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NoState;

#[derive(Debug, Default)]
struct Coming {
    sections: Vec<SectionHead>,
    chunks: Vec<ChunkHead>,
    /// The whole list is there, and the chunks are asked for.
    listed: bool,
    waiting: VecDeque<u16>,
    progress: StateProgress,
}

/// Puts a state together, and keeps its chunks for the next one.
#[derive(Debug, Default)]
pub(crate) struct StateReceiver {
    /// Survives a lost connection.
    store: HashMap<ChunkHash, Vec<u8>>,
    coming: Option<Coming>,
}

impl StateReceiver {
    /// A list of chunks, or a piece of it. Gives the ranges to ask for when it's complete.
    pub fn offered(&mut self, offer: StateOffer) -> Result<Option<Ranges>, NoState> {
        let coming = self.coming.get_or_insert_default();
        let is_first = coming.chunks.is_empty() && coming.sections.is_empty();
        if coming.listed || (!is_first && !offer.sections.is_empty()) {
            return Err(NoState);
        }
        if is_first {
            coming.sections = offer.sections.into_vec();
        }
        coming.chunks.extend_from_slice(&offer.chunks);
        if coming.chunks.len() > MOST_CHUNKS || (offer.more && offer.chunks.is_empty()) {
            return Err(NoState);
        }
        if offer.more {
            return Ok(None);
        }
        coming.listed = true;
        let sound = |chunk: &ChunkHead| (1..=MOST_CHUNK).contains(&(chunk.size as usize));
        let total: u64 = coming.sections.iter().map(|one| u64::from(one.size)).sum();
        let listed: u64 = coming.chunks.iter().map(|one| u64::from(one.size)).sum();
        if !coming.chunks.iter().all(sound) || total != listed || total > MAX_STATE as u64 {
            return Err(NoState);
        }
        coming.progress.total = total as usize;
        // what isn't in this state any more is of no use
        let listed: HashSet<ChunkHash> = coming.chunks.iter().map(|chunk| chunk.hash).collect();
        self.store.retain(|hash, _| listed.contains(hash));
        let mut asked = HashSet::new();
        let mut ranges: Vec<(u16, u16)> = Vec::new();
        for (number, chunk) in coming.chunks.iter().enumerate() {
            let is_here = self
                .store
                .get(&chunk.hash)
                .is_some_and(|known| known.len() == chunk.size as usize);
            if is_here {
                coming.progress.known += chunk.size as usize;
                continue;
            }
            // the same chunk once more comes only once
            if !asked.insert(chunk.hash) {
                coming.progress.known += chunk.size as usize;
                continue;
            }
            let number = number as u16;
            coming.waiting.push_back(number);
            match ranges.last_mut() {
                Some((from, count)) if *from + *count == number => *count += 1,
                _ => ranges.push((number, 1)),
            }
        }
        coming.progress.done = coming.progress.known;
        Ranges::new(ranges).map(Some).ok_or(NoState)
    }

    /// A chunk has come: they come in the order they were asked for.
    pub fn came(&mut self, part: StatePart) -> Result<(), NoState> {
        let coming = self
            .coming
            .as_mut()
            .filter(|coming| coming.listed)
            .ok_or(NoState)?;
        if coming.waiting.pop_front() != Some(part.number) {
            return Err(NoState);
        }
        let head = coming.chunks.get(usize::from(part.number)).ok_or(NoState)?;
        let bytes = unpack(part.data.into_vec(), head.size as usize).ok_or(NoState)?;
        if hash(&bytes) != head.hash {
            return Err(NoState);
        }
        coming.progress.done += bytes.len();
        self.store.insert(head.hash, bytes);
        Ok(())
    }

    /// The whole state, once nothing is missing any more.
    pub fn finished(&mut self) -> Result<Option<WorldState>, NoState> {
        if self
            .coming
            .as_ref()
            .is_none_or(|coming| !coming.listed || !coming.waiting.is_empty())
        {
            return Ok(None);
        }
        let Some(coming) = self.coming.take() else {
            return Ok(None);
        };
        let mut chunks = coming.chunks.iter();
        let mut sections = Vec::new();
        for head in &coming.sections {
            // no more than what is here
            let mut data = Vec::new();
            while data.len() < head.size as usize {
                let chunk = chunks.next().ok_or(NoState)?;
                let bytes = self.store.get(&chunk.hash).ok_or(NoState)?;
                if bytes.len() != chunk.size as usize {
                    return Err(NoState);
                }
                data.extend_from_slice(bytes);
                if data.len() > MAX_STATE {
                    return Err(NoState);
                }
            }
            if data.len() != head.size as usize {
                return Err(NoState);
            }
            sections.push(Section {
                channel: head.channel,
                version: head.version,
                data,
            });
        }
        if self.store.values().map(Vec::len).sum::<usize>() > KEPT {
            self.store = HashMap::new();
        }
        Ok(Some(WorldState { sections }))
    }

    /// The connection is lost: what has come stays here.
    pub fn interrupted(&mut self) {
        self.coming = None;
    }

    pub fn progress(&self) -> Option<StateProgress> {
        self.coming
            .as_ref()
            .filter(|coming| coming.listed)
            .map(|coming| coming.progress)
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;

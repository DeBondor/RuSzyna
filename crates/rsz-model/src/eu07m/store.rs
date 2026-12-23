// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/eu07m/eu07m_store.cpp
//! The geometry a family of models has in common, `geometry.ng3p` in their folder.
//!
//! A repaint of a vehicle is a model of its own with nearly the same meshes. A primitive which is in more than one of them is
//! kept once, as a block of the store, and the models refer to it by the hash of the block.
//!
//! | bytes | what |
//! |---|---|
//! | 32 | the head: `EU7P`, `u16` version 1, `u16` 0, `u32` number of blocks, `u32` 0, `u64` place of the index, `u64` 0 |
//! | | the blocks, each perhaps one frame of zstd |
//! | 40 each | the index, sorted: `u64`×2 name, `u64` place, `u32` size in the file, `u32` size, `u32` 1 if it is zstd, `u32` 0 |
//!
//! A block has a head of four `u32`: which streams it has (1 `VPOS`, 2 `VATT`, 4 `VSKN`, 8 `VSKW`, 16 `VUSR`, 32 `VBND`), how many
//! vertices, how many indices and the size of one. The streams follow in that order, then the indices.

use bytemuck::{Pod, Zeroable};
use rsz_text::FileBytes;

use super::format::{PrimitiveRecord, ReferenceRecord};
use super::{Contents, Error, codec, hash, hash_from};

/// The name of a block: its hash from two seeds.
pub type BlockId = [u64; 2];

/// Where the blocks come from: a [`Store`], or something which has them in memory.
pub trait BlockSource {
    /// The block of that name, `None` if there is none.
    fn block(&self, id: BlockId) -> Option<Vec<u8>>;
}

/// The hash of a block, which is its name.
pub fn block_id(block: &[u8]) -> BlockId {
    [hash(block), hash_from(0x8422_2325_cbf2_9ce4, block)]
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Head {
    magic: [u8; 4],
    major: u16,
    minor: u16,
    count: u32,
    flags: u32,
    index_offset: u64,
    reserved: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Entry {
    id: BlockId,
    offset: u64,
    stored_size: u32,
    size: u32,
    flags: u32,
    reserved: u32,
}

const ENTRY_ZSTD: u32 = 1;
/// The largest block there may be.
const BLOCK_LIMIT: u32 = 1 << 30;
/// How much of the blocks one model may take.
const MODEL_LIMIT: usize = 1 << 30;

/// The store of a folder.
#[derive(Debug)]
pub struct Store {
    file: FileBytes,
    index: Vec<Entry>,
}

impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:016x}{:016x}", self.id[0], self.id[1])
    }
}

impl Store {
    /// The name of the file, in the folder of the models.
    pub const FILE_NAME: &'static str = "geometry.ng3p";

    /// Reads the index. The blocks are read as they are asked for, so give it a memory map.
    pub fn open(file: FileBytes) -> Result<Self, Error> {
        let bytes = file.as_slice();
        let not_one = || Error::Store("it isn't a store of geometry of the version 1".into());
        let head = bytes.get(..size_of::<Head>()).ok_or_else(not_one)?;
        let head: Head = bytemuck::pod_read_unaligned(head);
        if &head.magic != b"EU7P" || head.major != 1 {
            return Err(not_one());
        }
        let length = bytes.len() as u64;
        let end = u64::from(head.count) * size_of::<Entry>() as u64;
        let end = head.index_offset.checked_add(end).filter(|end| *end <= length);
        let end = end.ok_or_else(|| Error::Store("its index is cut short".into()))?;
        let index = &bytes[head.index_offset as usize..end as usize];
        let (index, _) = index.as_chunks::<{ size_of::<Entry>() }>();
        let index = index.iter().map(|entry| bytemuck::pod_read_unaligned(entry));
        let index: Vec<Entry> = index.collect();
        let fits = |entry: &Entry| {
            let end = entry.offset.checked_add(entry.stored_size.into());
            end.is_some_and(|end| end <= length) && entry.size <= BLOCK_LIMIT
        };
        if !index.iter().all(fits) || !index.is_sorted_by_key(|entry| entry.id) {
            return Err(Error::Store(
                "its index is out of order or out of the file".into(),
            ));
        }
        Ok(Self { file, index })
    }

    /// The names of all the blocks, sorted.
    pub fn ids(&self) -> impl ExactSizeIterator<Item = BlockId> + '_ {
        self.index.iter().map(|entry| entry.id)
    }
}

impl BlockSource for Store {
    fn block(&self, id: BlockId) -> Option<Vec<u8>> {
        let at = self.index.binary_search_by_key(&id, |entry| entry.id).ok()?;
        let entry = self.index[at];
        let from = entry.offset as usize;
        let stored = self
            .file
            .as_slice()
            .get(from..from + entry.stored_size as usize)?;
        let size = entry.size as usize;
        let block = match entry.flags & ENTRY_ZSTD != 0 {
            true => codec::unzstd(stored, size)?,
            false => stored.to_vec(),
        };
        (block.len() == size).then_some(block)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BlockHead {
    streams: u32,
    vertex_count: u32,
    index_count: u32,
    index_size: u32,
}

/// The sizes of the elements of the streams of a block, in their order.
const STREAMS: [usize; 6] = [12, 16, 8, 16, 16, 4];

/// A block which was checked against the primitive.
struct Block {
    head: BlockHead,
    bytes: Vec<u8>,
    primitive: PrimitiveRecord,
}

impl Block {
    fn read(
        contents: &Contents,
        reference: &ReferenceRecord,
        source: &dyn BlockSource,
        verify: bool,
    ) -> Result<Self, Error> {
        let number = reference.primitive;
        let refuse = |what: &str| Err(Error::Store(format!("the block of primitive {number} {what}")));
        let Some(&primitive) = contents.primitives.get(number as usize) else {
            let what = format!("a reference to it names primitive {number}, which the model hasn't");
            return Err(Error::Store(what));
        };
        let Some(bytes) = source.block(reference.block) else {
            return refuse("isn't in it");
        };
        let head = bytes.get(..size_of::<BlockHead>());
        let Some(head) = head.filter(|_| !verify || block_id(&bytes) == reference.block) else {
            return refuse("isn't the one the model refers to");
        };
        let head: BlockHead = bytemuck::pod_read_unaligned(head);
        let indices = if primitive.is_indexed() {
            primitive.index_count
        } else {
            0
        };
        let counts = [head.vertex_count, head.index_count];
        if counts != [primitive.vertex_count, indices]
            || counts != [reference.vertex_count, reference.index_count]
            || head.index_size != primitive.index_size()
        {
            return refuse("has other counts than the primitive");
        }
        let vertex: usize = (0..STREAMS.len())
            .filter(|stream| head.streams >> stream & 1 != 0)
            .map(|stream| STREAMS[stream])
            .sum();
        let size = head.vertex_count as usize * vertex + head.index_count as usize * head.index_size as usize;
        if bytes.len() - size_of::<BlockHead>() < size {
            return refuse("is cut short");
        }
        Ok(Self {
            head,
            bytes,
            primitive,
        })
    }

    fn has(&self, stream: usize) -> bool {
        self.head.streams >> stream & 1 != 0
    }

    /// Where the stream begins; the indices are after all of them.
    fn offset(&self, stream: usize) -> usize {
        let before = (0..stream)
            .filter(|stream| self.has(*stream))
            .map(|stream| STREAMS[stream]);
        size_of::<BlockHead>() + before.sum::<usize>() * self.head.vertex_count as usize
    }

    fn stream(&self, stream: usize) -> &[u8] {
        let from = self.offset(stream);
        &self.bytes[from..from + self.head.vertex_count as usize * STREAMS[stream]]
    }

    fn indices(&self) -> &[u8] {
        let from = self.offset(STREAMS.len());
        &self.bytes[from..from + self.head.index_count as usize * self.head.index_size as usize]
    }
}

/// Puts the blocks the file refers to in their places in the streams.
pub(super) fn insert_blocks(
    contents: &mut Contents,
    source: Option<&dyn BlockSource>,
    verify: bool,
) -> Result<(), Error> {
    if contents.references.is_empty() {
        return Ok(());
    }
    let source = source.ok_or_else(|| Error::Store("there is none, and the model needs it".into()))?;
    let mut blocks = Vec::with_capacity(contents.references.len());
    let mut total = 0;
    for reference in &contents.references {
        let block = Block::read(contents, reference, source, verify)?;
        total += block.bytes.len();
        if total > MODEL_LIMIT {
            return Err(Error::Store("the model takes too much out of it".into()));
        }
        blocks.push(block);
    }
    blocks.sort_by_key(|block| block.primitive.base_vertex);
    insert(&mut contents.positions, &blocks, 0)?;
    insert(&mut contents.attributes, &blocks, 1)?;
    insert(&mut contents.weights, &blocks, 2)?;
    insert(&mut contents.wide_weights, &blocks, 3)?;
    insert(&mut contents.user_data, &blocks, 4)?;
    insert(&mut contents.bindings, &blocks, 5)?;
    blocks.sort_by_key(|block| block.primitive.first_index);
    let of_size = |size: u32| {
        let blocks = blocks
            .iter()
            .filter(move |block| block.head.index_size == size && block.head.index_count > 0);
        blocks.map(|block| (block.primitive.first_index as usize, block.indices()))
    };
    fill(&mut contents.indices16, of_size(2))?;
    fill(&mut contents.indices32, of_size(4))
}

fn insert<T: Pod>(stream: &mut Vec<T>, blocks: &[Block], number: usize) -> Result<(), Error> {
    if stream.is_empty() && !blocks.iter().any(|block| block.has(number)) {
        return Ok(());
    }
    if !blocks.iter().all(|block| block.has(number)) {
        return Err(Error::Store("a block lacks a stream the model has".into()));
    }
    let pieces = blocks
        .iter()
        .map(|block| (block.primitive.base_vertex as usize, block.stream(number)));
    fill(stream, pieces)
}

/// The whole stream from what the file kept of it and from pieces, each with its place in the whole.
fn fill<'b, T: Pod>(
    stream: &mut Vec<T>,
    pieces: impl Iterator<Item = (usize, &'b [u8])>,
) -> Result<(), Error> {
    let no_fit = || Error::Store("its pieces don't fit in the streams of the model".into());
    let mut whole: Vec<T> = Vec::new();
    let mut kept = stream.as_slice();
    for (place, piece) in pieces {
        let gap = place.checked_sub(whole.len()).ok_or_else(no_fit)?;
        let (before, rest) = kept.split_at_checked(gap).ok_or_else(no_fit)?;
        kept = rest;
        whole.extend_from_slice(before);
        let from = whole.len();
        whole.resize(from + piece.len() / size_of::<T>(), T::zeroed());
        bytemuck::cast_slice_mut(&mut whole[from..]).copy_from_slice(piece);
    }
    whole.extend_from_slice(kept);
    *stream = whole;
    Ok(())
}

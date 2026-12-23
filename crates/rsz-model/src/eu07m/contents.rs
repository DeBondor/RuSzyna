// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/eu07m/eu07m_model.h, model/eu07m/eu07m_io.cpp
//! The tables of a file, unpacked and not yet made into a model.

use std::mem::size_of;

use bytemuck::Pod;
use rsz_text::decode;

use super::format::*;
use super::store::{BlockSource, insert_blocks};
use super::{Error, codec, hash};

/// Everything a file has, table by table. This is what [`read`](super::read) makes a model of; tools which show or change a file
/// go by it, and it is all there is in the file.
#[derive(Clone, Debug, Default)]
#[allow(
    missing_docs,
    reason = "each field is named after its records, which say what they are"
)]
pub struct Contents {
    /// Of the header.
    pub flags: u32,
    /// Of the file this one was made from.
    pub source_hash: u64,
    pub strings: Vec<String>,
    pub name_index: Vec<NameRecord>,
    pub nodes: Vec<NodeRecord>,
    pub matrices: Vec<MatrixRecord>,
    pub meshes: Vec<MeshRecord>,
    pub primitives: Vec<PrimitiveRecord>,
    pub positions: Vec<[f32; 3]>,
    pub attributes: Vec<AttributeRecord>,
    pub weights: Vec<WeightRecord>,
    pub wide_weights: Vec<WideWeightRecord>,
    pub user_data: Vec<[f32; 4]>,
    pub bindings: Vec<BindingRecord>,
    pub indices16: Vec<u16>,
    pub indices32: Vec<u32>,
    pub materials: Vec<MaterialRecord>,
    pub skins: Vec<SkinRecord>,
    pub joints: Vec<JointRecord>,
    pub vertex_groups: Vec<VertexGroupRecord>,
    /// Vertices, or pairs of the first one and how many.
    pub group_items: Vec<u32>,
    pub group_weights: Vec<u8>,
    pub components: Vec<ComponentRecord>,
    /// Of all the components, one after another.
    pub component_data: Vec<u8>,
    /// Of each node, then of the whole model.
    pub bounds: Vec<BoundsRecord>,
    pub edit: Vec<EditRecord>,
    pub clips: Vec<ClipRecord>,
    pub tracks: Vec<TrackRecord>,
    /// Of the keys, in seconds.
    pub key_times: Vec<f32>,
    /// Shifts and scales; the curved ones have three for each key: the slope before it, the value, the slope after it.
    pub key_vectors: Vec<[f32; 3]>,
    pub key_rotations: Vec<RotationRecord>,
    /// The primitives whose geometry is in the store.
    pub references: Vec<ReferenceRecord>,
    /// The sections this program doesn't know, if they were asked for.
    pub unknown: Vec<UnknownSection>,
}

/// A section this program doesn't know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownSection {
    /// Its name.
    pub id: FourCc,
    /// What is in it, unpacked.
    pub data: Vec<u8>,
}

/// How to read the tables.
#[derive(Clone, Copy)]
pub struct ReadOptions<'a> {
    /// Go by the hash of the content. It costs a while, and the checks find what could do harm without it.
    pub verify_hash: bool,
    /// Keep the sections this program doesn't know.
    pub keep_unknown: bool,
    /// Read the vertices and the indices as well. Without them the rest is checked as far as it can be.
    pub streams: bool,
    /// Where the geometry is which isn't in the file.
    pub blocks: Option<&'a dyn BlockSource>,
}

impl Default for ReadOptions<'_> {
    fn default() -> Self {
        Self {
            verify_hash: false,
            keep_unknown: false,
            streams: true,
            blocks: None,
        }
    }
}

/// The largest section there may be, once unpacked.
const SECTION_LIMIT: u64 = 1 << 30;
/// All of them together.
const FILE_LIMIT: u64 = 2 << 30;
/// Without these there is no model.
const REQUIRED: [FourCc; 7] = [
    section::STRINGS,
    section::NODES,
    section::MESHES,
    section::PRIMITIVES,
    section::POSITIONS,
    section::ATTRIBUTES,
    section::MATERIALS,
];

impl Contents {
    /// Reads the tables and [checks](Contents::faults) them, so that what the records refer to is there.
    pub fn read(file: &[u8], options: &ReadOptions<'_>) -> Result<Self, Error> {
        let (header, file) = read_header(file, options.verify_hash)?;
        let sections = read_list(&header, file)?;
        let mut contents = Self {
            flags: header.flags,
            source_hash: header.source_hash,
            ..Self::default()
        };
        for entry in &sections {
            if !is_stream(entry.id) {
                contents.section(entry, stored(file, entry), options)?;
            } else if options.streams {
                contents.stream(entry, stored(file, entry))?;
            }
        }
        if let Some(missing) = REQUIRED
            .iter()
            .find(|id| sections.iter().all(|entry| entry.id != **id))
        {
            return Err(Error::NoSection { section: *missing });
        }
        if options.streams {
            insert_blocks(&mut contents, options.blocks, options.verify_hash)?;
        }
        if let Some(fault) = contents.check(1, options.streams).pop() {
            return Err(Error::Content(fault));
        }
        if !options.streams {
            contents.check_ranges(&sections)?;
        }
        Ok(contents)
    }

    /// The string of the number, `None` for [`NONE`] and for one which isn't there.
    pub fn string(&self, id: u32) -> Option<&str> {
        self.strings.get(id as usize).map(String::as_str)
    }

    /// The data of a component, empty if they aren't there.
    pub fn payload(&self, component: &ComponentRecord) -> &[u8] {
        let from = component.data_offset as usize;
        let to = from.saturating_add(component.data_size as usize);
        self.component_data.get(from..to).unwrap_or_default()
    }

    /// Everything the tables have wrong, at most `limit` faults: a reference to what isn't there, a value which makes no sense.
    /// A file which was read has none.
    pub fn faults(&self, limit: usize) -> Vec<String> {
        self.check(limit, true)
    }

    fn section(
        &mut self,
        entry: &SectionEntry,
        stored: &[u8],
        options: &ReadOptions<'_>,
    ) -> Result<(), Error> {
        let known = is_known(entry.id);
        if !known {
            if entry.flags & section_flag::REQUIRED != 0 {
                return Err(Error::UnknownSection { section: entry.id });
            }
            if !options.keep_unknown || entry.flags & section_flag::MESHOPT != 0 {
                return Ok(());
            }
        }
        let unpacked;
        let bytes = if entry.flags & section_flag::MESHOPT != 0 {
            return Err(fault(
                entry,
                "is in a codec only the vertices and the indices may be in".into(),
            ));
        } else if entry.flags & section_flag::ZSTD != 0 {
            unpacked = unzstd(entry, stored)?;
            &unpacked
        } else {
            whole(entry, stored)?
        };
        macro_rules! tables {
            ($($id:ident => $read:ident $field:ident,)*) => {
                match entry.id {
                    section::STRINGS => self.strings = strings(entry, bytes)?,
                    section::COMPONENT_DATA => self.component_data = bytes.to_vec(),
                    $(section::$id => self.$field = $read(entry, bytes)?,)*
                    id => self.unknown.push(UnknownSection { id, data: bytes.to_vec() }),
                }
            };
        }
        tables! {
            NAME_INDEX => table name_index,
            NODES => table nodes,
            TRANSFORMS => table matrices,
            MESHES => table meshes,
            PRIMITIVES => table primitives,
            MATERIALS => table materials,
            SKINS => table skins,
            JOINTS => table joints,
            VERTEX_GROUPS => table vertex_groups,
            GROUP_ITEMS => elements group_items,
            GROUP_WEIGHTS => elements group_weights,
            COMPONENTS => table components,
            BOUNDS => table bounds,
            EDIT => table edit,
            CLIPS => table clips,
            TRACKS => table tracks,
            KEY_TIMES => elements key_times,
            KEY_VECTORS => elements key_vectors,
            KEY_ROTATIONS => elements key_rotations,
            REFERENCES => table references,
        }
        Ok(())
    }

    fn stream(&mut self, entry: &SectionEntry, stored: &[u8]) -> Result<(), Error> {
        match entry.id {
            section::POSITIONS => self.positions = vertices(entry, stored)?,
            section::ATTRIBUTES => self.attributes = vertices(entry, stored)?,
            section::WEIGHTS => self.weights = vertices(entry, stored)?,
            section::WIDE_WEIGHTS => self.wide_weights = vertices(entry, stored)?,
            section::USER_DATA => self.user_data = vertices(entry, stored)?,
            section::BINDINGS => self.bindings = vertices(entry, stored)?,
            section::INDICES16 => {
                // the codec knows only whole numbers of four bytes; the smaller ones are what is left of them
                self.indices16 = match coded_indices(entry, stored, 2)? {
                    Some(indices) => indices.into_iter().map(|index| index as u16).collect(),
                    None => vertices(entry, stored)?,
                }
            }
            _ => {
                self.indices32 = match coded_indices(entry, stored, 4)? {
                    Some(indices) => indices,
                    None => vertices(entry, stored)?,
                }
            }
        }
        Ok(())
    }

    /// Without the vertices and the indices: whether they would be enough for the primitives.
    fn check_ranges(&self, sections: &[SectionEntry]) -> Result<(), Error> {
        let elements = |id: FourCc, size: usize| {
            let entry = sections.iter().find(|entry| entry.id == id);
            entry.map_or(0, |entry| entry.size / size as u64)
        };
        let mut vertices = elements(section::POSITIONS, 12);
        let mut indices = [elements(section::INDICES16, 2), elements(section::INDICES32, 4)];
        let wide = |primitive: &PrimitiveRecord| usize::from(primitive.index_size() == 4);
        for reference in &self.references {
            if let Some(primitive) = self.primitives.get(reference.primitive as usize) {
                vertices += u64::from(primitive.vertex_count);
                if primitive.is_indexed() {
                    indices[wide(primitive)] += u64::from(primitive.index_count);
                }
            }
        }
        for (at, primitive) in self.primitives.iter().enumerate() {
            if u64::from(primitive.base_vertex) + u64::from(primitive.vertex_count) > vertices {
                return Err(Error::Content(format!(
                    "primitive {at} has vertices out of range"
                )));
            }
            let end = u64::from(primitive.first_index) + u64::from(primitive.index_count);
            if primitive.is_indexed() && end > indices[wide(primitive)] {
                return Err(Error::Content(format!("primitive {at} has indices out of range")));
            }
        }
        Ok(())
    }
}

fn read_header(file: &[u8], verify_hash: bool) -> Result<(Header, &[u8]), Error> {
    let (header, content) = file
        .split_at_checked(size_of::<Header>())
        .ok_or(Error::NoHeader)?;
    let header: Header = bytemuck::pod_read_unaligned(header);
    if header.magic != MAGIC {
        return Err(Error::NotAModel);
    }
    if header.major != MAJOR {
        let (major, minor) = (header.major, header.minor);
        return Err(Error::Version { major, minor });
    }
    let length = file.len() as u64;
    if header.file_size > length || header.file_size < size_of::<Header>() as u64 {
        let claimed = header.file_size;
        return Err(Error::CutShort { length, claimed });
    }
    let size = header.file_size as usize;
    if verify_hash && hash(&content[..size - size_of::<Header>()]) != header.content_hash {
        return Err(Error::Hash);
    }
    Ok((header, &file[..size]))
}

fn read_list(header: &Header, file: &[u8]) -> Result<Vec<SectionEntry>, Error> {
    let size = u64::from(header.section_count) * size_of::<SectionEntry>() as u64;
    let end = header
        .list_offset
        .checked_add(size)
        .filter(|end| *end <= file.len() as u64);
    let end = end.ok_or(Error::List)?;
    let list = &file[header.list_offset as usize..end as usize];
    let mut sections: Vec<SectionEntry> = Vec::with_capacity(header.section_count as usize);
    let mut seen = std::collections::HashSet::new();
    let mut total = 0_u64;
    for entry in list.as_chunks::<{ size_of::<SectionEntry>() }>().0 {
        let entry: SectionEntry = bytemuck::pod_read_unaligned(entry);
        let end = entry.offset.checked_add(entry.stored_size);
        if end.is_none_or(|end| end > file.len() as u64) {
            return Err(fault(&entry, "lies outside the file".into()));
        }
        if !seen.insert(entry.id) {
            return Err(fault(&entry, "is there twice".into()));
        }
        total = total.saturating_add(entry.size);
        if entry.size > SECTION_LIMIT || total > FILE_LIMIT {
            return Err(fault(
                &entry,
                format!("claims {} bytes, which is too many", entry.size),
            ));
        }
        sections.push(entry);
    }
    Ok(sections)
}

/// The bytes of a section as they are in the file; the list was checked to be in it.
fn stored<'f>(file: &'f [u8], entry: &SectionEntry) -> &'f [u8] {
    &file[entry.offset as usize..(entry.offset + entry.stored_size) as usize]
}

fn is_stream(id: FourCc) -> bool {
    matches!(
        id,
        section::POSITIONS
            | section::ATTRIBUTES
            | section::WEIGHTS
            | section::WIDE_WEIGHTS
            | section::USER_DATA
            | section::BINDINGS
            | section::INDICES16
            | section::INDICES32
    )
}

fn is_known(id: FourCc) -> bool {
    is_stream(id)
        || matches!(
            id,
            section::STRINGS
                | section::NAME_INDEX
                | section::NODES
                | section::TRANSFORMS
                | section::MESHES
                | section::PRIMITIVES
                | section::MATERIALS
                | section::SKINS
                | section::JOINTS
                | section::VERTEX_GROUPS
                | section::GROUP_ITEMS
                | section::GROUP_WEIGHTS
                | section::COMPONENTS
                | section::COMPONENT_DATA
                | section::BOUNDS
                | section::EDIT
                | section::CLIPS
                | section::TRACKS
                | section::KEY_TIMES
                | section::KEY_VECTORS
                | section::KEY_ROTATIONS
                | section::REFERENCES
        )
}

fn fault(entry: &SectionEntry, what: String) -> Error {
    Error::Section {
        section: entry.id,
        what,
    }
}

/// A section which isn't packed.
fn whole<'f>(entry: &SectionEntry, stored: &'f [u8]) -> Result<&'f [u8], Error> {
    if entry.stored_size == entry.size {
        return Ok(stored);
    }
    let (there, claimed) = (entry.stored_size, entry.size);
    Err(fault(
        entry,
        format!("has {there} bytes, and should have {claimed}"),
    ))
}

fn unpacked_fault(entry: &SectionEntry) -> Error {
    fault(entry, format!("doesn't unpack to its {} bytes", entry.size))
}

/// A section packed by zstd alone.
fn unzstd(entry: &SectionEntry, stored: &[u8]) -> Result<Vec<u8>, Error> {
    let size = entry.size as usize; // at most SECTION_LIMIT
    let unpacked = codec::unzstd(stored, size).filter(|unpacked| unpacked.len() == size);
    unpacked.ok_or_else(|| unpacked_fault(entry))
}

/// How many elements of so many bytes a stream has.
fn count(entry: &SectionEntry, element: usize) -> Result<usize, Error> {
    let size = entry.size as usize;
    if size.is_multiple_of(element) {
        return Ok(size / element);
    }
    let what = format!("of {size} bytes isn't a whole number of elements of {element} bytes");
    Err(fault(entry, what))
}

/// A stream of vertices, or of indices which aren't in their codec.
fn vertices<T: Pod>(entry: &SectionEntry, stored: &[u8]) -> Result<Vec<T>, Error> {
    let element = size_of::<T>();
    let count = count(entry, element)?;
    let zstd = entry.flags & section_flag::ZSTD != 0;
    if entry.flags & section_flag::MESHOPT == 0 {
        return match zstd {
            true => elements(entry, &unzstd(entry, stored)?),
            false => elements(entry, whole(entry, stored)?),
        };
    }
    let coded;
    let bytes = match zstd {
        true => {
            let bound = codec::vertex_bound(count, element);
            coded = codec::unzstd(stored, bound).ok_or_else(|| unpacked_fault(entry))?;
            &coded
        }
        false => stored,
    };
    let unpacked = codec::vertices(bytes, count, element).ok_or_else(|| unpacked_fault(entry))?;
    elements(entry, &unpacked)
}

/// Indices in their codec, `None` if they aren't in it.
fn coded_indices(entry: &SectionEntry, stored: &[u8], size: usize) -> Result<Option<Vec<u32>>, Error> {
    if entry.flags & section_flag::MESHOPT == 0 {
        return Ok(None);
    }
    let count = count(entry, size)?;
    let coded;
    let bytes = match entry.flags & section_flag::ZSTD != 0 {
        true => {
            let bound = codec::index_bound(count, size);
            coded = codec::unzstd(stored, bound).ok_or_else(|| unpacked_fault(entry))?;
            &coded
        }
        false => stored,
    };
    let indices = codec::indices(bytes, count).ok_or_else(|| unpacked_fault(entry))?;
    Ok(Some(indices))
}

/// Records, each perhaps with more at its end than this program knows of.
fn table<T: Pod>(entry: &SectionEntry, bytes: &[u8]) -> Result<Vec<T>, Error> {
    let Some((head, records)) = bytes.split_first_chunk::<8>() else {
        return Err(fault(entry, "is shorter than the head of its table".into()));
    };
    let [count, stride] = bytemuck::cast::<_, [u32; 2]>(*head);
    let known = size_of::<T>();
    let stride = stride as usize;
    if stride < known {
        let what = format!("has records of {stride} bytes, and they should have {known} at least");
        return Err(fault(entry, what));
    }
    let size = u64::from(count) * stride as u64;
    if size > records.len() as u64 {
        let length = records.len();
        let what = format!("can't have {count} records of {stride} bytes in {length}");
        return Err(fault(entry, what));
    }
    let records = records[..size as usize].chunks_exact(stride);
    Ok(records
        .map(|record| bytemuck::pod_read_unaligned(&record[..known]))
        .collect())
}

/// Elements one after another, without a head.
fn elements<T: Pod>(entry: &SectionEntry, bytes: &[u8]) -> Result<Vec<T>, Error> {
    let mut elements = vec![T::zeroed(); count(entry, size_of::<T>())?];
    let target: &mut [u8] = bytemuck::cast_slice_mut(&mut elements);
    if target.len() != bytes.len() {
        return Err(unpacked_fault(entry));
    }
    target.copy_from_slice(bytes);
    Ok(elements)
}

fn strings(entry: &SectionEntry, bytes: &[u8]) -> Result<Vec<String>, Error> {
    let broken = || {
        fault(
            entry,
            "has strings which don't lie one after another in it".into(),
        )
    };
    let (head, rest) = bytes.split_first_chunk::<8>().ok_or_else(broken)?;
    let [count, size] = bytemuck::cast::<_, [u32; 2]>(*head);
    let ends = (u64::from(count) + 1) * 4;
    let ends = usize::try_from(ends).map_err(|_| broken())?;
    let (ends, texts) = rest.split_at_checked(ends).ok_or_else(broken)?;
    let texts = texts.get(..size as usize).ok_or_else(broken)?;
    let mut ends = ends
        .as_chunks::<4>()
        .0
        .iter()
        .map(|end| u32::from_le_bytes(*end) as usize);
    let mut from = ends.next().filter(|first| *first == 0).ok_or_else(broken)?;
    let mut strings = Vec::with_capacity(count as usize);
    for to in ends {
        let text = texts.get(from..to).ok_or_else(broken)?;
        strings.push(decode(text).into_owned());
        from = to;
    }
    if from == texts.len() {
        Ok(strings)
    } else {
        Err(broken())
    }
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/eu07m/eu07m_format.h, model/eu07m/eu07m_load.cpp
//! Models of the development version of the original, EU07M, `.ng3d`.
//!
//! [`Rigged::load`] gives a [`Model`](crate::Model) like that of an `.e3d`, and beside it what only this format has: bones and
//! clips as a [`Rig`](crate::rig::Rig), and [components](Component), which say what the parts of the model are for.
//! [`Contents`] has the tables of a file as they are, for tools.
//!
//! # The file
//!
//! All numbers are little endian. The [head](Header) of 64 bytes begins with `EU7M`; it has the place of the list of the
//! [sections](SectionEntry). A section may be packed: by zstd, and if it has vertices or indices by the codecs of
//! meshoptimizer, or by both one after the other. Most sections are tables: a `u32` count, a `u32` size of a record, and the
//! records, which may be longer than those known here. The others, marked with *, are elements one after another.
//!
//! | section | what is in it |
//! |---|---|
//! | `STRS` | strings: count, size, count + 1 ends, the text |
//! | `NIDX` | [names](NameRecord) of nodes, sorted by hash |
//! | `NODE` | [nodes](NodeRecord), each after its parent, with all that is below it right after it |
//! | `XFRM` | [matrices](MatrixRecord) of the nodes whose transforms can't be told by a shift, a turn and a scale |
//! | `MESH`, `PRIM` | [meshes](MeshRecord) and [primitives](PrimitiveRecord): what is drawn at once |
//! | `MATL` | [materials](MaterialRecord) |
//! | `SKIN`, `SKJT` | [sets of bones](SkinRecord) and [bones](JointRecord) |
//! | `VGRP`, `VGIT`*, `VGWT`* | [vertices with a name](VertexGroupRecord), which vertices, and their weights |
//! | `CMPT`, `CDAT`* | [components](ComponentRecord) and their data |
//! | `BNDS` | [sizes](BoundsRecord) of the nodes, then that of the model |
//! | `EDIT` | [what the file was made of](EditRecord) |
//! | `ACLP`, `ATRK` | [clips](ClipRecord) and their [tracks](TrackRecord) |
//! | `ATIM`*, `AVEC`*, `AROT`* | times of keys, shifts and scales, [turns](RotationRecord) |
//! | `GREF` | [primitives](ReferenceRecord) whose geometry is in the [`Store`] of the folder |
//! | `VPOS`*, `VATT`* | places of the vertices, and [how they are turned](AttributeRecord) |
//! | `VSKN`*, `VSKW`* | which bones they follow, [narrow](WeightRecord) or [wide](WideWeightRecord) |
//! | `VUSR`* | four numbers for the shader |
//! | `VBND`* | [which light slot and which bone](BindingRecord) a vertex of joined parts belongs to |
//! | `IDX2`*, `IDX4`* | indices of 16 and of 32 bits, counted from the first vertex of the primitive |
//!
//! `STRS`, `NODE`, `MESH`, `PRIM`, `MATL`, `VPOS` and `VATT` have to be there. A section which isn't known is passed over,
//! unless its flags say that the model needs it.
//!
//! # Markers of clips
//!
//! The format has no place for the moments of a clip which mean something, such as a foot coming down. We keep them in a
//! `PROP` of the whole model, where the original doesn't mind them: a real number named `clip.<clip>.<marker>` is a
//! [`Marker`](crate::rig::Marker) at that time in seconds. The name of the marker has no dot in it.
//!
//! # What the original doesn't do
//!
//! * It draws the first primitive of a mesh alone. Here each further one of the finest level of detail is a submodel without a
//!   name, which hangs on that of the node.
//! * Of a model which wasn't converted from an `.e3d` it doesn't regard whether a node is hidden, nor in which pass a
//!   primitive is drawn.

mod behaviour;
mod build;
mod check;
mod codec;
mod components;
mod contents;
mod details;
mod format;
mod load;
mod store;
mod unpack;

pub use behaviour::{Choices, Lamp, Shown, Swing};
pub use build::{LightVertex, Rigged, read};
pub use components::{
    Attached, BindingData, BindingTarget, Chain, ChainKind, ChannelData, Collision, Component, ComponentId,
    Emission, JointData, LightSlot, Property, Shape, Socket, Spring, SpringMode, Target, Value, Variants,
};
pub use contents::{Contents, ReadOptions, UnknownSection};
pub use details::{Details, Level, Size, VertexGroup};
pub use format::*;
pub use load::RiggedError;
pub use store::{BlockId, BlockSource, Store, block_id};

use thiserror::Error;

/// Why a model is refused.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum Error {
    /// There isn't even a whole head.
    #[error("the file is shorter than its head")]
    NoHeader,
    /// It doesn't begin as one.
    #[error("the file isn't an EU07M model: it doesn't begin with \"EU7M\"")]
    NotAModel,
    /// It is of a version this program can't read.
    #[error("the model has version {major}.{minor}, this program reads version {MAJOR}")]
    Version {
        /// Of the version.
        major: u16,
        /// Of the version.
        minor: u16,
    },
    /// It ends before it should.
    #[error("the file is cut short: it has {length} bytes and claims {claimed}")]
    CutShort {
        /// How many bytes there are.
        length: u64,
        /// How many the head says.
        claimed: u64,
    },
    /// The content was changed.
    #[error("the content of the file doesn't match its hash")]
    Hash,
    /// The list of the sections isn't in the file.
    #[error("the list of the sections lies outside the file")]
    List,
    /// A section is broken.
    #[error("the section {section} {what}")]
    Section {
        /// Its name.
        section: FourCc,
        /// What is wrong with it.
        what: String,
    },
    /// A section which has to be there isn't.
    #[error("the model has no section {section}")]
    NoSection {
        /// Its name.
        section: FourCc,
    },
    /// The model can't be used without something this program doesn't know.
    #[error("the model needs the section {section}, which this program doesn't know")]
    UnknownSection {
        /// Its name.
        section: FourCc,
    },
    /// The geometry which is beside the file can't be had.
    #[error("the store of geometry (geometry.ng3p): {0}")]
    Store(String),
    /// The records don't hold together.
    #[error("{0}")]
    Content(String),
    /// There is nothing in it.
    #[error("the model has no nodes")]
    Empty,
    /// The nodes share so much that together they have many times what is in the file.
    #[error("the nodes have {total} {what} together, which is more than a model can have")]
    TooMuch {
        /// What there is too much of.
        what: &'static str,
        /// How much.
        total: u64,
    },
}

/// The hash the files go by, FNV-1a of 64 bits.
pub fn hash(bytes: &[u8]) -> u64 {
    hash_from(0xCBF2_9CE4_8422_2325, bytes)
}

fn hash_from(seed: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(seed, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01B3)
    })
}

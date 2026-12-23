// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/eu07m/eu07m_format.h
//! The records of a file, as they lie in it: little endian, without gaps the compiler would add.

use std::fmt;

use bytemuck::{Pod, Zeroable};

#[cfg(target_endian = "big")]
compile_error!("the records are read as they lie in the file, little endian");

/// A name of four letters: of a section or of a component.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Pod, Zeroable)]
pub struct FourCc(pub [u8; 4]);

impl fmt::Display for FourCc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(f, "{}", byte.escape_ascii())?;
        }
        Ok(())
    }
}

impl fmt::Debug for FourCc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

/// No string, no node, no component and the like.
pub const NONE: u32 = u32::MAX;
/// The first four bytes of a file.
pub const MAGIC: [u8; 4] = *b"EU7M";
/// The version of the files this program reads. A file of a later minor version is read by what is known of it.
pub const MAJOR: u16 = 1;

/// The names of the sections.
#[allow(
    missing_docs,
    reason = "the table in the documentation of the module says what each is"
)]
pub mod section {
    use super::FourCc;
    pub const STRINGS: FourCc = FourCc(*b"STRS");
    pub const NAME_INDEX: FourCc = FourCc(*b"NIDX");
    pub const NODES: FourCc = FourCc(*b"NODE");
    pub const TRANSFORMS: FourCc = FourCc(*b"XFRM");
    pub const MESHES: FourCc = FourCc(*b"MESH");
    pub const PRIMITIVES: FourCc = FourCc(*b"PRIM");
    pub const POSITIONS: FourCc = FourCc(*b"VPOS");
    pub const ATTRIBUTES: FourCc = FourCc(*b"VATT");
    pub const WEIGHTS: FourCc = FourCc(*b"VSKN");
    pub const WIDE_WEIGHTS: FourCc = FourCc(*b"VSKW");
    pub const USER_DATA: FourCc = FourCc(*b"VUSR");
    pub const BINDINGS: FourCc = FourCc(*b"VBND");
    pub const INDICES16: FourCc = FourCc(*b"IDX2");
    pub const INDICES32: FourCc = FourCc(*b"IDX4");
    pub const MATERIALS: FourCc = FourCc(*b"MATL");
    pub const SKINS: FourCc = FourCc(*b"SKIN");
    pub const JOINTS: FourCc = FourCc(*b"SKJT");
    pub const VERTEX_GROUPS: FourCc = FourCc(*b"VGRP");
    pub const GROUP_ITEMS: FourCc = FourCc(*b"VGIT");
    pub const GROUP_WEIGHTS: FourCc = FourCc(*b"VGWT");
    pub const COMPONENTS: FourCc = FourCc(*b"CMPT");
    pub const COMPONENT_DATA: FourCc = FourCc(*b"CDAT");
    pub const BOUNDS: FourCc = FourCc(*b"BNDS");
    pub const EDIT: FourCc = FourCc(*b"EDIT");
    pub const CLIPS: FourCc = FourCc(*b"ACLP");
    pub const TRACKS: FourCc = FourCc(*b"ATRK");
    pub const KEY_TIMES: FourCc = FourCc(*b"ATIM");
    pub const KEY_VECTORS: FourCc = FourCc(*b"AVEC");
    pub const KEY_ROTATIONS: FourCc = FourCc(*b"AROT");
    pub const REFERENCES: FourCc = FourCc(*b"GREF");
}

/// The names of the components.
#[allow(
    missing_docs,
    reason = "Component has one variant for each, which says what it is"
)]
pub mod component {
    use super::FourCc;
    pub const PROPERTIES: FourCc = FourCc(*b"PROP");
    pub const SOCKET: FourCc = FourCc(*b"SOCK");
    pub const JOINT: FourCc = FourCc(*b"JOIN");
    pub const SPRING: FourCc = FourCc(*b"SPRG");
    pub const CHAIN: FourCc = FourCc(*b"CHAN");
    pub const VARIANTS: FourCc = FourCc(*b"VARI");
    pub const CHANNEL: FourCc = FourCc(*b"CHNL");
    pub const LIGHT_SLOT: FourCc = FourCc(*b"LSLT");
    pub const LIGHT: FourCc = FourCc(*b"LGHT");
    pub const EMITTER: FourCc = FourCc(*b"EMIT");
    pub const MODEL_REFERENCE: FourCc = FourCc(*b"MREF");
    pub const COLLISION: FourCc = FourCc(*b"COLL");
    pub const ANIMATION: FourCc = FourCc(*b"LANM");
    pub const TEXT: FourCc = FourCc(*b"LTXT");
    pub const STARS: FourCc = FourCc(*b"STAR");
    pub const MATERIAL: FourCc = FourCc(*b"LMAT");
}

/// The head of a file.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Header {
    /// [`MAGIC`].
    pub magic: [u8; 4],
    /// [`MAJOR`].
    pub major: u16,
    /// Of the version.
    pub minor: u16,
    /// 1: the order of the indices was made the best for the graphics card.
    pub flags: u32,
    /// How many entries the list of the sections has.
    pub section_count: u32,
    /// Where the list of the sections is.
    pub list_offset: u64,
    /// Of the whole file.
    pub file_size: u64,
    /// [`hash`](super::hash) of what follows the header.
    pub content_hash: u64,
    /// Of the file the model was made from.
    pub source_hash: u64,
    /// Zeroes.
    pub reserved: [u8; 16],
}

/// A section, as the list has it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SectionEntry {
    /// Its name.
    pub id: FourCc,
    /// Of [`section_flag`].
    pub flags: u32,
    /// Where it is in the file.
    pub offset: u64,
    /// How many bytes it takes in the file.
    pub stored_size: u64,
    /// How many bytes there are once it is unpacked.
    pub size: u64,
}

/// The flags of a section.
pub mod section_flag {
    /// Who doesn't know the section can't use the file.
    pub const REQUIRED: u32 = 0x1;
    /// It is one frame of zstd.
    pub const ZSTD: u32 = 0x2;
    /// It is in the codec of meshoptimizer for vertices or for a sequence of indices; only the streams may be.
    pub const MESHOPT: u32 = 0x4;
}

/// An entry of the index of the names.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct NameRecord {
    /// Of the name in lower case.
    pub hash: u64,
    /// Whose name it is.
    pub node: u32,
    /// Zero.
    pub reserved: u32,
}

/// The flags of a node.
pub mod node_flag {
    /// It is moved as the game runs.
    pub const ANIMATED: u32 = 0x1;
    /// It isn't seen until something shows it.
    pub const HIDDEN: u32 = 0x2;
    /// Its transform is a matrix in `XFRM`; that of the node is nearly the same.
    pub const MATRIX: u32 = 0x4;
    /// It was made of a submodel without a transform.
    pub const NO_TRANSFORM: u32 = 0x8;
}

/// A node. A parent comes before its children, and what is below a node comes right after it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct NodeRecord {
    /// A string.
    pub name: u32,
    /// -1 is none.
    pub parent: i32,
    /// One past the last node below this one.
    pub subtree_end: u32,
    /// Of [`node_flag`].
    pub flags: u32,
    /// In the frame of the parent, m.
    pub translation: [f32; 3],
    /// A quaternion: x, y, z, w.
    pub rotation: [f32; 4],
    /// Along each axis.
    pub scale: [f32; 3],
    /// -1 is none.
    pub mesh: i32,
    /// The components of the node lie together: the first of them.
    pub component_first: u32,
    /// How many.
    pub component_count: u32,
    /// It is seen from that distance on, squared, m^2.
    pub range_min_squared: f32,
    /// Up to that distance; 0 is any.
    pub range_max_squared: f32,
    /// The flags of the submodel of an `.e3d` it was made of, 0 if it wasn't.
    pub legacy_flags: u32,
}

impl Default for NodeRecord {
    fn default() -> Self {
        Self {
            name: NONE,
            parent: -1,
            subtree_end: 0,
            flags: 0,
            translation: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            mesh: -1,
            component_first: 0,
            component_count: 0,
            range_min_squared: 0.0,
            range_max_squared: 0.0,
            legacy_flags: 0,
        }
    }
}

/// The transform of a node which can't be told by a shift, a turn and a scale.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct MatrixRecord {
    /// Whose it is.
    pub node: u32,
    /// Zeroes.
    pub reserved: [u32; 3],
    /// By columns.
    pub matrix: [f32; 16],
}

/// A mesh: some of the primitives.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct MeshRecord {
    /// The first primitive.
    pub primitive_first: u32,
    /// How many.
    pub primitive_count: u32,
    /// -1 is none.
    pub skin: i32,
    /// 1: there were numbers for the shader.
    pub flags: u32,
}

/// The flags of a primitive.
pub mod primitive_flag {
    /// Of [`topology`](super::topology).
    pub const TOPOLOGY: u32 = 0xF;
    /// It has indices.
    pub const INDEXED: u32 = 0x10;
    /// They are in `IDX4`, not in `IDX2`.
    pub const INDEX32: u32 = 0x20;
    /// It is drawn with the opaque ones.
    pub const OPAQUE: u32 = 0x40;
    /// It is drawn with the translucent ones.
    pub const TRANSLUCENT: u32 = 0x80;
    /// It casts no shadow.
    pub const NO_SHADOW: u32 = 0x100;
    /// Each vertex follows the joint named in `VBND`: parts of several nodes put together.
    pub const RIGID_JOINTS: u32 = 0x200;
    /// The vertices belong to the light slots named in `VBND`.
    pub const LIGHT_SLOTS: u32 = 0x400;
    /// How far to shift the flags for the level of detail, 0 being the finest.
    pub const LEVEL_SHIFT: u32 = 16;
    /// The bits of the level of detail.
    pub const LEVEL: u32 = 0xFF_0000;
}

/// The kinds of primitives, by the numbers of OpenGL.
pub mod topology {
    /// Single points.
    pub const POINTS: u32 = 0;
    /// Every two vertices make a line.
    pub const LINES: u32 = 1;
    /// A line from each vertex to the next, and back to the first.
    pub const LINE_LOOP: u32 = 2;
    /// A line from each vertex to the next.
    pub const LINE_STRIP: u32 = 3;
    /// Every three vertices make a triangle.
    pub const TRIANGLES: u32 = 4;
    /// Each vertex makes a triangle with the two before it.
    pub const TRIANGLE_STRIP: u32 = 5;
    /// Each vertex makes a triangle with the one before it and the first.
    pub const TRIANGLE_FAN: u32 = 6;
}

/// Something drawn at once.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct PrimitiveRecord {
    /// Of the indices; without any, the first vertex counted from `base_vertex`.
    pub first_index: u32,
    /// Of the indices, or of the vertices drawn if there are none.
    pub index_count: u32,
    /// Its first vertex in the streams.
    pub base_vertex: u32,
    /// How many vertices it has.
    pub vertex_count: u32,
    /// [`NONE`] is none.
    pub material: u32,
    /// In whose frame it is.
    pub node: u32,
    /// -1 is none.
    pub skin: i32,
    /// Of [`primitive_flag`].
    pub flags: u32,
    /// The ball around it: the middle and the radius.
    pub sphere: [f32; 4],
}

impl Default for PrimitiveRecord {
    fn default() -> Self {
        Self {
            first_index: 0,
            index_count: 0,
            base_vertex: 0,
            vertex_count: 0,
            material: NONE,
            node: 0,
            skin: -1,
            flags: 0,
            sphere: [0.0; 4],
        }
    }
}

impl PrimitiveRecord {
    /// Whether it has indices.
    pub fn is_indexed(&self) -> bool {
        self.flags & primitive_flag::INDEXED != 0
    }

    /// How many bytes an index takes, 0 without indices.
    pub fn index_size(&self) -> u32 {
        match (self.is_indexed(), self.flags & primitive_flag::INDEX32 != 0) {
            (false, _) => 0,
            (true, false) => 2,
            (true, true) => 4,
        }
    }
}

/// How a vertex is turned, and where it is in the texture.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct AttributeRecord {
    /// The turn of the normal and the tangent: see [`AttributeRecord::unpack`].
    pub frame: [i16; 4],
    /// The place in the texture.
    pub uv: [f32; 2],
}

impl Default for AttributeRecord {
    fn default() -> Self {
        Self {
            frame: [0, 0, 0, i16::MAX],
            uv: [0.0; 2],
        }
    }
}

/// Which joints a vertex follows, and how much each: 255 is wholly.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct WeightRecord {
    /// Of the skin of the primitive.
    pub joints: [u8; 4],
    /// They add up to 255.
    pub weights: [u8; 4],
}

/// The same for skins of more than 256 joints: 65535 is wholly.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct WideWeightRecord {
    /// Of the skin of the primitive.
    pub joints: [u16; 4],
    /// They add up to 65535.
    pub weights: [u16; 4],
}

/// What a vertex of parts put together belongs to.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct BindingRecord {
    /// Of the skin of the primitive.
    pub joint: u8,
    /// The number of the light slot.
    pub slot: u8,
    /// 0 no slot, 1 it is seen while the slot is lit, 2 while it is dark.
    pub role: u8,
    /// Zero.
    pub reserved: u8,
}

/// What something is covered with.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct MaterialRecord {
    /// The material file or the texture; [`NONE`] is the colours alone.
    pub name: u32,
    /// -1 to -4 for a texture the user of the model gives, else 0.
    pub replaceable: i32,
    /// 1: the replaceable texture tells by its alpha channel when it is drawn.
    pub flags: u32,
    /// It shines when the light around is below this.
    pub self_illumination: f32,
    /// In the shade.
    pub ambient: [f32; 4],
    /// In the light.
    pub diffuse: [f32; 4],
    /// Of the highlights.
    pub specular: [f32; 4],
    /// The last one is how strongly it shines.
    pub emission: [f32; 4],
}

impl Default for MaterialRecord {
    fn default() -> Self {
        Self {
            name: NONE,
            replaceable: 0,
            flags: 0,
            self_illumination: -1.0,
            ambient: [1.0; 4],
            diffuse: [1.0; 4],
            specular: [0.0, 0.0, 0.0, 1.0],
            emission: [1.0; 4],
        }
    }
}

/// A set of joints.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct SkinRecord {
    /// The first joint.
    pub joint_first: u32,
    /// How many.
    pub joint_count: u32,
    /// The node it hangs from, -1 is none.
    pub root: i32,
    /// Zero.
    pub reserved: u32,
}

/// A joint of a skin.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct JointRecord {
    /// The node which moves it.
    pub node: u32,
    /// Zeroes.
    pub reserved: [u32; 3],
    /// Four columns of three: from the frame of the model to that of the joint as the mesh was made.
    pub inverse_bind: [f32; 12],
}

/// The flags of a vertex group.
pub mod group_flag {
    /// The items are pairs: the first vertex and how many.
    pub const RANGES: u32 = 0x1;
    /// `VGWT` has a weight for each item.
    pub const WEIGHTED: u32 = 0x2;
}

/// Vertices with a name.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct VertexGroupRecord {
    /// A string.
    pub name: u32,
    /// Of which mesh.
    pub mesh: u32,
    /// The first item.
    pub item_first: u32,
    /// How many.
    pub item_count: u32,
    /// Of [`group_flag`].
    pub flags: u32,
    /// The first component of the group.
    pub component_first: u32,
    /// How many.
    pub component_count: u32,
    /// Zero.
    pub reserved: u32,
}

/// What a component belongs to, by its number in the file.
pub mod target {
    /// The whole model.
    pub const MODEL: u8 = 0;
    /// A node.
    pub const NODE: u8 = 1;
    /// A mesh.
    pub const MESH: u8 = 2;
    /// A vertex group.
    pub const VERTEX_GROUP: u8 = 3;
}

/// Something more a node, a mesh, a vertex group or the model has.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ComponentRecord {
    /// What it is.
    pub kind: FourCc,
    /// Of its data.
    pub version: u16,
    /// Of [`target`].
    pub target_kind: u8,
    /// None is known.
    pub flags: u8,
    /// Which node, mesh or vertex group.
    pub target: u32,
    /// Where its data is.
    pub data_offset: u32,
    /// How many bytes it has.
    pub data_size: u32,
}

/// The flags of a clip.
pub mod clip_flag {
    /// It starts over at its end.
    pub const LOOP: u32 = 0x1;
    /// It plays from the start on its own.
    pub const AUTOPLAY: u32 = 0x2;
}

/// A clip.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct ClipRecord {
    /// A string.
    pub name: u32,
    /// Of [`clip_flag`].
    pub flags: u32,
    /// The first track.
    pub track_first: u32,
    /// How many.
    pub track_count: u32,
    /// In seconds.
    pub duration: f32,
    /// Zeroes.
    pub reserved: [u32; 3],
}

/// What moves one part of the transform of a node.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct TrackRecord {
    /// Which node.
    pub node: u32,
    /// 0 the shift, 1 the turn, 2 the scale.
    pub path: u8,
    /// 0 steps, 1 straight, 2 curved.
    pub interpolation: u8,
    /// Zero.
    pub reserved0: u16,
    /// How many keys.
    pub key_count: u32,
    /// The first time.
    pub time_first: u32,
    /// The first value, of the vectors or of the rotations.
    pub value_first: u32,
    /// Zero.
    pub reserved1: u32,
}

/// A turn in eight bytes: see [`RotationRecord::unpack`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct RotationRecord {
    /// The three components other than the largest, times the root of 2.
    pub components: [i16; 3],
    /// Which one is the largest: 0 is x, 3 is w. It is positive.
    pub largest: u16,
}

impl Default for RotationRecord {
    fn default() -> Self {
        Self {
            components: [0; 3],
            largest: 3,
        }
    }
}

/// A primitive whose vertices and indices are in the [`Store`](super::Store) beside the file.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct ReferenceRecord {
    /// Which primitive.
    pub primitive: u32,
    /// Zero.
    pub reserved: u32,
    /// The name of the block.
    pub block: [u64; 2],
    /// How many vertices the block has.
    pub vertex_count: u32,
    /// How many indices.
    pub index_count: u32,
}

/// The size of a node or of the model.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct BoundsRecord {
    /// The least corner of the box.
    pub min: [f32; 3],
    /// The greatest corner.
    pub max: [f32; 3],
    /// The ball: the middle and the radius. All zeroes with nothing in it.
    pub sphere: [f32; 4],
}

/// What the file was made of and by what.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct EditRecord {
    /// The path of the source, a string.
    pub source: u32,
    /// The program, a string.
    pub tool: u32,
    /// Zeroes.
    pub reserved: [u32; 2],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_have_the_sizes_of_the_format() {
        let sizes = [
            size_of::<Header>(),
            size_of::<SectionEntry>(),
            size_of::<NameRecord>(),
            size_of::<NodeRecord>(),
            size_of::<MatrixRecord>(),
            size_of::<MeshRecord>(),
            size_of::<PrimitiveRecord>(),
            size_of::<AttributeRecord>(),
            size_of::<MaterialRecord>(),
            size_of::<SkinRecord>(),
            size_of::<JointRecord>(),
            size_of::<VertexGroupRecord>(),
            size_of::<ComponentRecord>(),
            size_of::<ClipRecord>(),
            size_of::<TrackRecord>(),
            size_of::<RotationRecord>(),
            size_of::<ReferenceRecord>(),
            size_of::<BoundsRecord>(),
            size_of::<EditRecord>(),
        ];
        assert_eq!(
            sizes,
            [
                64, 32, 16, 80, 80, 16, 48, 16, 80, 16, 64, 32, 20, 32, 24, 8, 32, 40, 16
            ]
        );
    }

    #[test]
    fn names_which_are_no_letters_are_shown() {
        assert_eq!(FourCc(*b"NODE").to_string(), "NODE");
        assert_eq!(FourCc([0, b'A', 0xFF, b'"']).to_string(), "\\x00A\\xff\\\"");
    }
}

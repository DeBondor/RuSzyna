// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/eu07m/eu07m_format.h, model/eu07m/eu07m_io.cpp (valid_payload)
//! What a model says of its nodes besides what they look like.

use std::cell::Cell;
use std::ops::Range;

use bytemuck::Pod;
use rsz_core::End;
use rsz_core::glam::{Quat, Vec3, Vec4};

use super::Contents;
use super::check::Budget;
use super::format::{ComponentRecord, FourCc, NONE, component, target};
use crate::animation::Animation;
use crate::e3d::light_cones;
use crate::model::{Light, SubmodelId};
use crate::rig::JointKind;

/// A component of a [`Rigged`](super::Rigged) model: its place in the table of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ComponentId(pub(super) u32);

impl ComponentId {
    /// The place in the table.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// What a component belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// The whole model.
    Model,
    /// A submodel.
    Submodel(SubmodelId),
    /// A mesh, by its number in the file.
    Mesh(u32),
    /// A vertex group, by its number in the file.
    VertexGroup(u32),
}

/// A component and what it belongs to.
#[derive(Clone, Debug, PartialEq)]
pub struct Attached {
    /// What it belongs to.
    pub target: Target,
    /// What it is.
    pub component: Component,
}

/// What a model says of its nodes besides what they look like. Lengths are in metres, angles in radians, places and
/// directions in the frame of the node.
///
/// The original reads all of these and uses the lights, the animations, the materials, the stars, and of the channels those
/// which move a joint or a clip. The others are there for the rest of the game to use.
#[derive(Clone, Debug, PartialEq)]
pub enum Component {
    /// `PROP`: anything the author wanted to say.
    Properties(Vec<Property>),
    /// `SOCK`: a place where something is put or attached.
    Socket(Socket),
    /// `JOIN`: how the node moves against its parent. A [`Channel`](crate::rig::Channel) moves it.
    Joint(JointData),
    /// `SPRG`: something between two nodes which follows both.
    Spring(Spring),
    /// `CHAN`: a hose, a cable or a bellows of bones one after another.
    Chain(Chain),
    /// `VARI`: nodes of which some are shown at a time.
    Variants(Variants),
    /// `CHNL`: a value which moves things.
    Channel(ChannelData),
    /// `LSLT`: a lamp of a vehicle or a signal.
    LightSlot(LightSlot),
    /// `LGHT`: a source of light.
    Light {
        /// The source.
        light: Light,
        /// Red, green, blue and one number more, which the original doesn't use.
        colour: Vec4,
    },
    /// `EMIT`: a place where smoke, steam or sparks come from.
    Emitter {
        /// Which of them.
        kind: Emission,
        /// Where they go.
        direction: Vec3,
    },
    /// `MREF`: another model stands here.
    ModelReference {
        /// Its path.
        path: String,
        /// On which socket, else in the origin of the node.
        socket: Option<ComponentId>,
        /// The texture for its replaceable material, empty for none.
        skin: String,
    },
    /// `COLL`: a shape for collisions.
    Collision(Collision),
    /// `LANM`: the node moves on its own as a submodel of an `.e3d`.
    Animation(Animation),
    /// `LTXT`: the node shows a text.
    Text,
    /// `STAR`: the vertices of the mesh of the node are points of light in these colours.
    Stars(Vec<Vec3>),
    /// `LMAT`: the material of a node without a mesh, by its number in the file.
    Material(u32),
    /// One this program doesn't know, or one of a later version.
    Unknown {
        /// What it is.
        kind: FourCc,
        /// The version of its data.
        version: u16,
        /// The data.
        data: Vec<u8>,
    },
}

/// A named value.
#[derive(Clone, Debug, PartialEq)]
pub struct Property {
    /// Its name.
    pub key: String,
    /// The value.
    pub value: Value,
}

/// The value of a [`Property`].
#[derive(Clone, Debug, PartialEq)]
#[allow(missing_docs, reason = "each variant is named after what it holds")]
pub enum Value {
    Bool(bool),
    Integer(i32),
    Real(f32),
    Vec2([f32; 2]),
    Vec3(Vec3),
    Vec4(Vec4),
    Text(String),
    Submodel(Option<SubmodelId>),
    Component(Option<ComponentId>),
}

/// A place where something is put or attached.
#[derive(Clone, Debug, PartialEq)]
pub struct Socket {
    /// What it is for.
    pub role: String,
    /// At which end of the vehicle, if it matters.
    pub end: Option<End>,
    /// Which one of those with the same role.
    pub index: u16,
    /// Where it is.
    pub position: Vec3,
    /// How it is turned.
    pub rotation: Quat,
}

/// How a node moves against its parent, and in what limits.
#[derive(Clone, Debug, PartialEq)]
pub struct JointData {
    /// In which way.
    pub kind: JointKind,
    /// What it is for.
    pub role: String,
    /// In the frame of the node.
    pub axis: Vec3,
    /// The least and the greatest value, in radians or in metres.
    pub limits: Option<(f32, f32)>,
    /// The value the model was made in.
    pub rest: f32,
    /// How far a screw goes in a turn, m.
    pub pitch: f32,
}

/// How a [`Spring`] follows its ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpringMode {
    /// It keeps its place between them.
    Follow,
    /// It gets longer and shorter.
    Stretch,
    /// It turns to the other end.
    Aim,
    /// It hangs and swings.
    Pendulum {
        /// To the sides as well.
        sideways: bool,
    },
}

/// Something between two nodes which follows both.
#[derive(Clone, Debug, PartialEq)]
pub struct Spring {
    /// In which way.
    pub mode: SpringMode,
    /// What it is between, each with a socket if it isn't in the origin of the node.
    pub anchors: [(Option<SubmodelId>, Option<ComponentId>); 2],
    /// Along which it is stretched or aimed.
    pub axis: Vec3,
    /// How long it is at rest, m.
    pub rest_length: f32,
    /// By how much it may be longer: the least and the most, m.
    pub travel: (f32, f32),
    /// Of the pendulum, m.
    pub pendulum_length: f32,
    /// How soon the pendulum stops.
    pub pendulum_damping: f32,
}

/// What a [`Chain`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChainKind {
    /// The hose of the brake pipe.
    BrakeHose,
    /// The hose of the main reservoirs.
    MainHose,
    /// An electric cable.
    Cable,
    /// The bellows of a gangway.
    Bellows,
    /// Something else.
    Other,
}

/// Something soft made of bones one after another.
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    /// What it is.
    pub kind: ChainKind,
    /// The skin its bones move, by its number in the file.
    pub skin: Option<u32>,
    /// It isn't bent more than that, m.
    pub min_bend_radius: f32,
    /// How hard it is to bend.
    pub stiffness: f32,
    /// Of the coupling head at its end, kg.
    pub head_mass: f32,
    /// Of the head, m.
    pub head_length: f32,
    /// The sockets its ends are at.
    pub ends: [Option<ComponentId>; 2],
    /// The nodes which are its bones.
    pub bones: Vec<SubmodelId>,
    /// How long it is from each bone to the next, m: one fewer than the bones.
    pub lengths: Vec<f32>,
}

/// Nodes of which those of one state are shown at a time.
#[derive(Clone, Debug, PartialEq)]
pub struct Variants {
    /// What they are variants of.
    pub name: String,
    /// The state to begin with, if there is any state.
    pub initial: usize,
    states: Vec<(String, Range<usize>)>,
    nodes: Vec<SubmodelId>,
}

impl Variants {
    /// Of these states, each with its name and the submodels it shows. `initial`: the one shown first.
    pub fn new<'a>(
        name: &str,
        initial: usize,
        states: impl IntoIterator<Item = (&'a str, &'a [SubmodelId])>,
    ) -> Self {
        let mut variants = Self {
            name: name.to_owned(),
            initial,
            states: Vec::new(),
            nodes: Vec::new(),
        };
        for (name, nodes) in states {
            let from = variants.nodes.len();
            variants.nodes.extend_from_slice(nodes);
            variants
                .states
                .push((name.to_owned(), from..variants.nodes.len()));
        }
        variants
    }

    /// The names of the states and the nodes shown in each.
    pub fn states(&self) -> impl ExactSizeIterator<Item = (&str, &[SubmodelId])> + '_ {
        let states = self.states.iter();
        states.map(|(name, nodes)| (name.as_str(), &self.nodes[nodes.clone()]))
    }

    /// All the nodes which are in some state; those which aren't in the state chosen are hidden.
    pub fn nodes(&self) -> &[SubmodelId] {
        &self.nodes
    }
}

/// A value which moves things, as the file has it; the [`Rig`](crate::rig::Rig) has it ready for use.
#[derive(Clone, Debug, PartialEq)]
pub struct ChannelData {
    /// What the game or an event calls it.
    pub name: String,
    /// The least value.
    pub min: f32,
    /// The greatest one.
    pub max: f32,
    /// The value to begin with.
    pub initial: f32,
    /// What it moves.
    pub bindings: Vec<BindingData>,
}

/// What a channel moves: to the value of the channel times `scale` plus `offset`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BindingData {
    /// What.
    pub target: BindingTarget,
    /// By what to multiply the value.
    pub scale: f32,
    /// And what to add to it.
    pub offset: f32,
}

/// What a channel can move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingTarget {
    /// Nothing: it was left out as the model was made.
    None,
    /// A [`Component::Joint`].
    Joint(ComponentId),
    /// A clip, by its number: 0 is its start and 1 its end.
    Clip(usize),
    /// A [`Component::Variants`]: the value is the number of the state.
    Variants(ComponentId),
    /// A [`Component::LightSlot`]: the value is its state.
    LightSlot(ComponentId),
}

/// A lamp.
#[derive(Clone, Debug, PartialEq)]
pub struct LightSlot {
    /// Its number, that of the submodels `Light_On..` of older models.
    pub slot: u16,
    /// Its state to begin with, as the events of lights have it.
    pub initial: f32,
    /// In place of the colours of the lights.
    pub colour: Option<Vec3>,
    /// Shown while it is lit.
    pub lit: Vec<SubmodelId>,
    /// Shown while it is dark.
    pub dark: Vec<SubmodelId>,
    /// The lights it turns on.
    pub lights: Vec<ComponentId>,
}

/// What comes out of an emitter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs, reason = "each variant is what it says")]
pub enum Emission {
    Smoke,
    Steam,
    Sparks,
}

/// A shape for collisions.
#[derive(Clone, Debug, PartialEq)]
pub struct Collision {
    /// Which shape, and its size.
    pub shape: Shape,
    /// What it is for.
    pub role: String,
    /// Its middle.
    pub centre: Vec3,
    /// How it is turned.
    pub rotation: Quat,
}

/// The shapes for collisions, with their sizes in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// Half of its edges.
    Box(Vec3),
    /// Its radius.
    Sphere(f32),
    /// Along `y`.
    Capsule {
        /// Of the cylinder and of the halves of balls at its ends.
        radius: f32,
        /// Half of the cylinder between them.
        half_length: f32,
    },
}

/// The data of a component don't hold together.
#[derive(Debug)]
pub(super) struct Fault;

/// Reads the data of a component from the front.
struct Data<'c> {
    contents: &'c Contents,
    left: Cell<&'c [u8]>,
    budget: &'c Budget,
}

impl Data<'_> {
    fn get<T: Pod>(&self) -> Result<T, Fault> {
        let (value, left) = self.left.get().split_at_checked(size_of::<T>()).ok_or(Fault)?;
        self.left.set(left);
        Ok(bytemuck::pod_read_unaligned(value))
    }

    /// So many of something of `size` bytes, if the data can have them.
    fn list<T>(
        &self,
        count: usize,
        size: usize,
        read: impl Fn(&Self) -> Result<T, Fault>,
    ) -> Result<Vec<T>, Fault> {
        if count
            .checked_mul(size)
            .is_none_or(|size| size > self.left.get().len())
        {
            return Err(Fault);
        }
        (0..count).map(|_| read(self)).collect()
    }

    fn vec3(&self) -> Result<Vec3, Fault> {
        self.get().map(Vec3::from_array)
    }

    fn quat(&self) -> Result<Quat, Fault> {
        let turn = Quat::from_array(self.get()?);
        let turn = turn.is_finite().then(|| turn.normalize());
        Ok(turn.filter(|turn| turn.is_finite()).unwrap_or(Quat::IDENTITY))
    }

    fn text(&self) -> Result<String, Fault> {
        self.text_of(self.get()?)
    }

    fn text_of(&self, id: u32) -> Result<String, Fault> {
        if id == NONE {
            return Ok(String::new());
        }
        let text = self.contents.string(id).ok_or(Fault)?;
        self.budget.text(text.len()).then(|| text.to_owned()).ok_or(Fault)
    }

    fn node(&self) -> Result<SubmodelId, Fault> {
        self.maybe_node()?.ok_or(Fault)
    }

    fn maybe_node(&self) -> Result<Option<SubmodelId>, Fault> {
        within(self.get()?, self.contents.nodes.len()).map(|id| id.map(SubmodelId))
    }

    fn maybe_component(&self) -> Result<Option<ComponentId>, Fault> {
        within(self.get()?, self.contents.components.len()).map(|id| id.map(ComponentId))
    }

    fn component(&self, kind: FourCc) -> Result<ComponentId, Fault> {
        let id = self.maybe_component()?.ok_or(Fault)?;
        let is_one = self.contents.components[id.index()].kind == kind;
        is_one.then_some(id).ok_or(Fault)
    }
}

fn within(id: u32, count: usize) -> Result<Option<u32>, Fault> {
    match id {
        NONE => Ok(None),
        id if (id as usize) < count => Ok(Some(id)),
        _ => Err(Fault),
    }
}

impl Component {
    /// Reads a component whose data are in the table of them. A kind of joint, chain or shape this program doesn't know makes
    /// it [`Component::Unknown`].
    pub(super) fn read(
        contents: &Contents,
        record: &ComponentRecord,
        budget: &Budget,
    ) -> Result<Self, Fault> {
        let bytes = contents.payload(record);
        let data = Data {
            contents,
            left: Cell::new(bytes),
            budget,
        };
        let known = if record.version == 1 {
            data.known(record)?
        } else {
            None
        };
        Ok(known.unwrap_or_else(|| Component::Unknown {
            kind: record.kind,
            version: record.version,
            data: bytes.to_vec(),
        }))
    }
}

impl Data<'_> {
    fn known(&self, record: &ComponentRecord) -> Result<Option<Component>, Fault> {
        Ok(Some(match record.kind {
            component::PROPERTIES => {
                let count = self.get::<u32>()? as usize;
                Component::Properties(self.list(count, 24, Self::property)?)
            }
            component::SOCKET => {
                let role = self.text()?;
                let [end, _, low, high] = self.get()?;
                Component::Socket(Socket {
                    role,
                    end: match end {
                        1 => Some(End::Front),
                        2 => Some(End::Rear),
                        _ => None,
                    },
                    index: u16::from_le_bytes([low, high]),
                    position: self.vec3()?,
                    rotation: self.quat()?,
                })
            }
            component::JOINT => Component::Joint(self.joint()?),
            component::SPRING => return self.spring(),
            component::CHAIN => return self.chain(),
            component::VARIANTS => Component::Variants(self.variants()?),
            component::CHANNEL => {
                let name = self.text()?;
                let [min, max, initial] = self.get()?;
                let [count, _] = self.get::<[u16; 2]>()?;
                Component::Channel(ChannelData {
                    name,
                    min,
                    max,
                    initial,
                    bindings: self.list(count.into(), 16, Self::binding)?,
                })
            }
            component::LIGHT_SLOT => Component::LightSlot(self.light_slot()?),
            component::LIGHT => self.light()?,
            component::EMITTER => {
                let [kind, ..]: [u8; 4] = self.get()?;
                let direction = self.vec3()?;
                let kind = match kind {
                    0 => Emission::Smoke,
                    1 => Emission::Steam,
                    2 => Emission::Sparks,
                    _ => return Ok(None),
                };
                Component::Emitter { kind, direction }
            }
            component::MODEL_REFERENCE => Component::ModelReference {
                path: self.text()?,
                socket: self.maybe_component()?,
                skin: self.text()?,
            },
            component::COLLISION => {
                let [shape, ..]: [u8; 4] = self.get()?;
                let role = self.text()?;
                let (centre, rotation, size) = (self.vec3()?, self.quat()?, self.vec3()?);
                let shape = match shape {
                    0 => Shape::Box(size),
                    1 => Shape::Sphere(size.x),
                    2 => Shape::Capsule {
                        radius: size.x,
                        half_length: size.y,
                    },
                    _ => return Ok(None),
                };
                Component::Collision(Collision {
                    shape,
                    role,
                    centre,
                    rotation,
                })
            }
            component::ANIMATION => Component::Animation(Animation::from_code(self.get()?)),
            component::TEXT => Component::Text,
            component::STARS => Component::Stars(self.stars(record)?),
            component::MATERIAL => {
                let material = within(self.get()?, self.contents.materials.len())?;
                Component::Material(material.ok_or(Fault)?)
            }
            _ => return Ok(None),
        }))
    }

    fn property(&self) -> Result<Property, Fault> {
        let key = self.text()?;
        let [kind, ..]: [u8; 4] = self.get()?;
        let bits: [u32; 4] = self.get()?;
        let [x, y, z, w] = bits.map(f32::from_bits);
        let value = match kind {
            0 => Value::Bool(bits[0] != 0),
            1 => Value::Integer(bits[0] as i32),
            2 => Value::Real(x),
            3 => Value::Vec2([x, y]),
            4 => Value::Vec3(Vec3::new(x, y, z)),
            5 => Value::Vec4(Vec4::new(x, y, z, w)),
            6 => Value::Text(self.text_of(bits[0])?),
            7 => Value::Submodel(within(bits[0], self.contents.nodes.len())?.map(SubmodelId)),
            8 => Value::Component(within(bits[0], self.contents.components.len())?.map(ComponentId)),
            _ => return Err(Fault),
        };
        Ok(Property { key, value })
    }

    fn joint(&self) -> Result<JointData, Fault> {
        let [kind, limited, ..]: [u8; 4] = self.get()?;
        let kind = match kind {
            0 => JointKind::Fixed,
            1 => JointKind::Hinge,
            2 => JointKind::Ball,
            3 => JointKind::Slider,
            4 => JointKind::Screw,
            _ => return Err(Fault),
        };
        let role = self.text()?;
        let axis = self.vec3()?;
        let [min, max, rest, pitch] = self.get()?;
        Ok(JointData {
            kind,
            role,
            axis,
            limits: (limited != 0).then_some((min, max)),
            rest,
            pitch,
        })
    }

    fn spring(&self) -> Result<Option<Component>, Fault> {
        let [mode, sideways, ..]: [u8; 4] = self.get()?;
        let anchors = [
            (self.maybe_node()?, self.maybe_component()?),
            (self.maybe_node()?, self.maybe_component()?),
        ];
        let axis = self.vec3()?;
        let [rest_length, least, most, pendulum_length, pendulum_damping] = self.get()?;
        let mode = match mode {
            0 => SpringMode::Follow,
            1 => SpringMode::Stretch,
            2 => SpringMode::Aim,
            3 => SpringMode::Pendulum {
                sideways: sideways != 0,
            },
            _ => return Ok(None),
        };
        Ok(Some(Component::Spring(Spring {
            mode,
            anchors,
            axis,
            rest_length,
            travel: (least, most),
            pendulum_length,
            pendulum_damping,
        })))
    }

    fn chain(&self) -> Result<Option<Component>, Fault> {
        let [kind, _, low, high]: [u8; 4] = self.get()?;
        let count = usize::from(u16::from_le_bytes([low, high]));
        let skin: i32 = self.get()?;
        let skin = u32::try_from(skin).ok();
        if skin.is_some_and(|skin| skin as usize >= self.contents.skins.len()) {
            return Err(Fault);
        }
        let [min_bend_radius, stiffness, head_mass, head_length] = self.get()?;
        let ends = [self.maybe_component()?, self.maybe_component()?];
        let bones = self.list(count, 4, Self::node)?;
        let lengths = self.list(count.saturating_sub(1), 4, Self::get)?;
        let kind = match kind {
            0 => ChainKind::BrakeHose,
            1 => ChainKind::MainHose,
            2 => ChainKind::Cable,
            3 => ChainKind::Bellows,
            4 => ChainKind::Other,
            _ => return Ok(None),
        };
        Ok(Some(Component::Chain(Chain {
            kind,
            skin,
            min_bend_radius,
            stiffness,
            head_mass,
            head_length,
            ends,
            bones,
            lengths,
        })))
    }

    fn variants(&self) -> Result<Variants, Fault> {
        let name = self.text()?;
        let [count, initial] = self.get::<[u16; 2]>()?;
        if count > 0 && initial >= count {
            return Err(Fault);
        }
        let states = self.list(count.into(), 12, |data| {
            let name = data.text()?;
            let [first, count] = data.get::<[u32; 2]>()?;
            let end = first.checked_add(count).ok_or(Fault)?;
            Ok((name, first as usize..end as usize))
        })?;
        let nodes = states.iter().map(|(_, nodes)| nodes.end).max().unwrap_or(0);
        Ok(Variants {
            name,
            initial: initial.into(),
            nodes: self.list(nodes, 4, Self::node)?,
            states,
        })
    }

    fn binding(&self) -> Result<BindingData, Fault> {
        let [kind, ..]: [u8; 4] = self.get()?;
        let target: u32 = self.get()?;
        let [scale, offset] = self.get()?;
        let components = &self.contents.components;
        let component = |target| within(target, components.len()).map(|id| id.map(ComponentId));
        let target = match kind {
            0 => match component(target)? {
                Some(id) if components[id.index()].kind != component::JOINT => return Err(Fault),
                id => id.map(BindingTarget::Joint),
            },
            1 => within(target, self.contents.clips.len())?.map(|clip| BindingTarget::Clip(clip as usize)),
            2 => component(target)?.map(BindingTarget::Variants),
            3 => component(target)?.map(BindingTarget::LightSlot),
            _ => return Err(Fault),
        };
        Ok(BindingData {
            target: target.unwrap_or(BindingTarget::None),
            scale,
            offset,
        })
    }

    fn light_slot(&self) -> Result<LightSlot, Fault> {
        let [slot, _] = self.get::<[u16; 2]>()?;
        let initial = self.get()?;
        let colour = self.vec3()?;
        let [lit, dark, lights, _] = self.get::<[u16; 4]>()?;
        Ok(LightSlot {
            slot,
            initial,
            colour: (colour.min_element() >= 0.0).then_some(colour),
            lit: self.list(lit.into(), 4, Self::node)?,
            dark: self.list(dark.into(), 4, Self::node)?,
            lights: self.list(lights.into(), 4, |data| data.component(component::LIGHT))?,
        })
    }

    fn light(&self) -> Result<Component, Fault> {
        let [_kind, flags, ..]: [u8; 4] = self.get()?;
        let colour = Vec4::from_array(self.get()?);
        let [power, radius, near_start, near_end] = self.get()?;
        let decay = self.get()?;
        let [decay_radius, falloff, hotspot] = self.get()?;
        let (cos_falloff, cos_hotspot) = light_cones(falloff, hotspot);
        let light = Light {
            power,
            radius,
            near_fade: (flags & 0x10 != 0).then_some((near_start, near_end)),
            decay,
            decay_radius,
            cos_falloff,
            cos_hotspot,
            casts_shadows: flags & 0x2 == 0,
            shades_own_model: flags & 0x1 != 0,
            soft_falloff: flags & 0x4 != 0,
            unseen: flags & 0x8 != 0,
        };
        Ok(Component::Light { light, colour })
    }

    /// The colours go with the vertices of the mesh of the node.
    fn stars(&self, record: &ComponentRecord) -> Result<Vec<Vec3>, Fault> {
        let contents = self.contents;
        let count: u32 = self.get()?;
        let node = contents.nodes.get(record.target as usize);
        let node = node.filter(|_| record.target_kind == target::NODE).ok_or(Fault)?;
        let mesh = usize::try_from(node.mesh)
            .ok()
            .and_then(|mesh| contents.meshes.get(mesh));
        let mesh = mesh.ok_or(Fault)?;
        let primitives = contents.primitives.iter().skip(mesh.primitive_first as usize);
        let primitives = primitives.take(mesh.primitive_count as usize);
        let vertices: u64 = primitives
            .map(|primitive| u64::from(primitive.vertex_count))
            .sum();
        if vertices != u64::from(count) || !self.budget.elements(mesh.primitive_count) {
            return Err(Fault);
        }
        self.list(count as usize, 4, |data| {
            let [red, green, blue, _]: [u8; 4] = data.get()?;
            Ok(Vec3::new(red.into(), green.into(), blue.into()) / 255.0)
        })
    }
}

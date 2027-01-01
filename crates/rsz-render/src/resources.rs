// SPDX-License-Identifier: MPL-2.0
//! What the renderer keeps on the card: textures, materials and models. The application gets handles at once and may use them in the
//! same frame; what is behind them comes later, when the renderer has asked for it and the application has found it.

mod room;

use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::bending::WeightStore;
use crate::geometry::{Geometry, Place};
use crate::gpu::Gpu;
use crate::ids::{MaterialId, ModelId, TextureId};
use crate::material::{Features, MaterialDesc, Role, TEXTURES};
use crate::mesh::PreparedModel;
use crate::textures::{CanvasBrush, PreparedTexture, Textures};
use crate::tint::Tint;
use crate::trees::SwayStore;

/// Something the renderer needs.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// What it is.
    pub wanted: Wanted,
    /// The name its handle was made with.
    pub name: Arc<str>,
    /// How far from the camera it is seen, metres: the nearest first.
    pub distance: f32,
}

/// What the renderer needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Wanted {
    /// Answered with [`Resources::supply_texture`] or [`Resources::texture_missing`].
    Texture(TextureId, rsz_texture::ColorSpace),
    /// Answered with [`Resources::supply_model`] or [`Resources::model_missing`].
    Model(ModelId),
}

/// A material as the shader takes it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct MaterialData {
    features: u32,
    opaque_from: f32,
    blend_to: f32,
    reflection: f32,
    relief: [f32; 4],
    special: [f32; 4],
    glossiness: f32,
    effects: [f32; 3],
}

/// How a material is drawn, known once its texture is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct MaterialLook {
    /// It can be drawn.
    pub ready: bool,
    /// It is drawn with the translucent things.
    pub translucent: bool,
    /// It is drawn with the solid things as well.
    pub cut_out: bool,
    /// There are holes in it.
    pub holes: bool,
    pub two_sided: bool,
    /// Its textures move the corners, so shadows need it too.
    pub moves: bool,
    /// [`MaterialDesc::shadow_rank`].
    pub shadow_rank: i32,
    /// What is behind it is seen bent.
    pub water: bool,
    /// Those the program finds in its numbers: without the ones whose textures there are not.
    pub features: Features,
}

#[derive(Debug)]
pub(crate) struct MaterialSlot {
    pub desc: MaterialDesc,
    /// What it becomes as soon as the textures of that are there: [`Resources::alter`].
    next: Option<Box<MaterialDesc>>,
    /// That of its description.
    pub colour: Option<Tint>,
    pub look: MaterialLook,
    /// Its looks, if it has several: [`Resources::vary`].
    looks: Option<Box<[MaterialId]>>,
    pub group: Option<wgpu::BindGroup>,
    generations: Option<([u32; TEXTURES], u32)>,
    /// The features in its numbers on the card.
    sent: Features,
    checked: u64,
}

#[derive(Debug, Default)]
enum ModelState {
    #[default]
    Absent,
    /// So many bytes are sent. It has a place from the first of them on.
    Arriving(Option<Place>, u64),
    Whole(Place),
    Failed,
}

#[derive(Debug, Default)]
pub(crate) struct ModelSlot {
    name: Arc<str>,
    state: ModelState,
    /// All but the triangles stays here.
    pub model: PreparedModel,
    /// Its size is known.
    pub known: bool,
    bytes: u64,
    /// How many times its triangles came to the card.
    pub sent: u32,
    asked: bool,
    /// Nobody could give it again, so it isn't sent away.
    stays: bool,
    seen: u64,
    distance: f32,
}

impl ModelSlot {
    /// Where its corners and triangles are, once all of them are there.
    pub fn place(&self) -> Option<Place> {
        match self.state {
            ModelState::Whole(place) => Some(place),
            _ => None,
        }
    }

    /// The place which is to be given back when another state follows.
    fn held(&self) -> Option<Place> {
        match self.state {
            ModelState::Whole(place) => Some(place),
            ModelState::Arriving(place, _) => place,
            _ => None,
        }
    }
}

/// How much there is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Holdings {
    /// Bytes of textures on the card.
    pub texture_bytes: u64,
    /// Bytes of triangles on the card.
    pub model_bytes: u64,
    /// Textures and models sent away so far to make room.
    pub evicted: u64,
    /// Something still waits to be sent.
    pub busy: bool,
}

const PAGE: u32 = 256;
const SLOT: u64 = 256;

/// Everything kept on the card.
#[derive(Debug)]
pub struct Resources {
    gpu: Gpu,
    pub(crate) textures: Textures,
    pub(crate) materials: Vec<MaterialSlot>,
    pages: Vec<wgpu::Buffer>,
    pub(crate) models: Vec<ModelSlot>,
    pub(crate) geometry: Geometry,
    model_names: HashMap<Arc<str>, ModelId>,
    arriving: Vec<ModelId>,
    model_bytes: u64,
    /// Bytes the structures for rays take, which share the budget.
    pub(crate) ray_bytes: u64,
    evicted: u64,
    pub(crate) layout: wgpu::BindGroupLayout,
    samplers: Vec<wgpu::Sampler>,
    sampler_generation: u32,
    anisotropy: u16,
    pub(crate) white: wgpu::TextureView,
    black: wgpu::TextureView,
    flat: wgpu::TextureView,
    grey: wgpu::TextureView,
    /// Drawn on what has a colour but no material.
    pub(crate) plain: MaterialId,
    /// The materials of the screens, by their texture, and by the material under it those which don't shine.
    screens: HashMap<(TextureId, Option<MaterialId>), MaterialId>,
    /// How much of each bone the corners of the models follow which bend.
    pub(crate) weights: WeightStore,
    /// How the corners of the generated trees go in the wind.
    pub(crate) sways: SwayStore,
    yellow: wgpu::TextureView,
    red: wgpu::TextureView,
    frame: u64,
    /// The most bytes kept whatever the settings say, since the card had no room for more.
    limit: Option<u64>,
    /// The card was full since this was asked last.
    was_full: bool,
    /// Frames until something is sent again.
    rests: u32,
    /// Nobody sees how long a frame takes.
    patient: bool,
}

/// The bindings of a material.
pub(crate) fn material_entries() -> Vec<wgpu::BindGroupLayoutEntry> {
    let picture = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let sampler = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    };
    let mut entries = vec![wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: wgpu::BufferSize::new(size_of::<MaterialData>() as u64),
        },
        count: None,
    }];
    entries.extend((1..=TEXTURES as u32).map(picture));
    entries.extend([sampler(7), sampler(8)]);
    entries
}

impl Resources {
    pub(crate) fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material"),
            entries: &material_entries(),
        });
        let solid = |name: &str, texel: [u8; 4], format| {
            device
                .create_texture_with_data(
                    &gpu.queue,
                    &wgpu::TextureDescriptor {
                        label: Some(name),
                        size: wgpu::Extent3d {
                            width: 1,
                            height: 1,
                            depth_or_array_layers: 1,
                        },
                        format,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING,
                        ..crate::targets::TEXTURE
                    },
                    wgpu::util::TextureDataOrder::LayerMajor,
                    &texel,
                )
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let linear = wgpu::TextureFormat::Rgba8Unorm;
        let mut resources = Self {
            gpu: gpu.clone(),
            textures: Textures::default(),
            materials: Vec::new(),
            pages: Vec::new(),
            models: Vec::new(),
            geometry: Geometry::default(),
            model_names: HashMap::new(),
            arriving: Vec::new(),
            model_bytes: 0,
            ray_bytes: 0,
            evicted: 0,
            layout,
            samplers: Vec::new(),
            sampler_generation: 0,
            anisotropy: 0,
            white: solid("white", [255; 4], linear),
            black: solid("black", [0, 0, 0, 255], linear),
            flat: solid("flat", [128, 128, 0, 255], linear),
            grey: solid("grey", [192, 192, 192, 255], wgpu::TextureFormat::Rgba8UnormSrgb),
            plain: MaterialId(0),
            screens: HashMap::new(),
            weights: WeightStore::new(gpu),
            sways: SwayStore::new(gpu),
            // of a physical material without these textures: no hollows, rough, no metal; varnish all over, as smooth as can be
            yellow: solid("yellow", [255, 255, 0, 255], linear),
            red: solid("red", [255, 0, 0, 255], linear),
            frame: 1,
            limit: None,
            was_full: false,
            rests: 0,
            patient: false,
        };
        resources.set_anisotropy(1);
        resources.plain = resources.material(MaterialDesc {
            features: Features::COLOURED,
            ..MaterialDesc::default()
        });
        resources
    }

    /// The texture of a name, for the given role. The same name gives the same texture. The name is only handed back in
    /// [`Request`]; the letters after a colon in it say whether the texture repeats (see [`rsz_texture::TextureName`]).
    pub fn texture(&mut self, name: &str, role: Role) -> TextureId {
        self.textures.named(name, role)
    }

    /// A new material.
    pub fn material(&mut self, desc: MaterialDesc) -> MaterialId {
        self.materials.push(MaterialSlot {
            colour: desc.colour.map(|colour| Tint::new(colour.truncate())),
            desc,
            next: None,
            look: MaterialLook::default(),
            looks: None,
            group: None,
            generations: None,
            sent: Features::NONE,
            checked: 0,
        });
        MaterialId(self.materials.len() as u32 - 1)
    }

    /// Makes another thing of a material, for all which have it. What is seen keeps its old look until the new textures are there.
    pub fn alter(&mut self, material: MaterialId, desc: MaterialDesc) {
        if let Some(slot) = self.materials.get_mut(material.index()) {
            slot.next = (slot.desc != desc).then(|| Box::new(desc));
        }
    }

    /// What a material is, or is about to be.
    pub fn description(&self, material: MaterialId) -> Option<&MaterialDesc> {
        let slot = self.materials.get(material.index())?;
        Some(slot.next.as_deref().unwrap_or(&slot.desc))
    }

    /// Gives a material its other looks: an instance has one of `looks`, by [`Instance::variant`](crate::frame::Instance::variant).
    pub fn vary(&mut self, material: MaterialId, looks: Vec<MaterialId>) {
        if let Some(slot) = self.materials.get_mut(material.index()) {
            slot.looks = (looks.len() > 1).then(|| looks.into());
        }
    }

    /// The model of a name. The same name gives the same model.
    pub fn model(&mut self, name: &str) -> ModelId {
        let name: Arc<str> = name.into();
        if let Some(&id) = self.model_names.get(&name) {
            return id;
        }
        self.models.push(ModelSlot {
            name: Arc::clone(&name),
            ..ModelSlot::default()
        });
        let id = ModelId(self.models.len() as u32 - 1);
        self.model_names.insert(name, id);
        id
    }

    /// What the last frames needed and was not there, the nearest first. Each thing is asked for once, and again when it was sent
    /// away in between.
    pub fn take_requests(&mut self) -> Vec<Request> {
        let mut requests: Vec<_> = Vec::new();
        for (id, name, distance) in self.textures.wanted(self.frame) {
            let colour = self
                .textures
                .name(id)
                .map(|(_, colour)| colour)
                .unwrap_or_default();
            requests.push(Request {
                wanted: Wanted::Texture(id, colour),
                name,
                distance,
            });
        }
        for (index, slot) in self.models.iter_mut().enumerate() {
            let seen = slot.seen > 0 && slot.seen + 1 >= self.frame;
            if matches!(slot.state, ModelState::Absent) && !slot.asked && seen {
                slot.asked = true;
                requests.push(Request {
                    wanted: Wanted::Model(ModelId(index as u32)),
                    name: Arc::clone(&slot.name),
                    distance: slot.distance,
                });
            }
        }
        requests.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        requests
    }

    /// Gives a texture, asked for or not. It is sent to the card over the next frames.
    pub fn supply_texture(&mut self, id: TextureId, texture: PreparedTexture) {
        self.textures.supply(id, texture, self.frame);
    }

    /// Whether the card takes compressed textures, for [`PreparedTexture::new`].
    pub fn compressed(&self) -> bool {
        self.gpu.has(wgpu::Features::TEXTURE_COMPRESSION_BC)
    }

    /// There is no such texture: what it covers is drawn in grey.
    pub fn texture_missing(&mut self, id: TextureId) {
        self.textures.fail(id);
    }

    /// Gives a model, asked for or not. It is seen once all of it is on the card.
    pub fn supply_model(&mut self, id: ModelId, model: PreparedModel) {
        let Some(slot) = self.models.get_mut(id.index()) else {
            return;
        };
        self.model_bytes = self.model_bytes.saturating_sub(slot.bytes);
        self.arriving.retain(|other| *other != id);
        if let Some(place) = slot.held() {
            self.geometry.give(place);
        }
        self.sways.give(id.0);
        slot.asked = true;
        slot.known = true;
        // on a full card it isn't to go before anybody could see it
        slot.seen = slot.seen.max(self.frame);
        slot.bytes = model.bytes();
        slot.model = model;
        let weights = std::mem::take(&mut slot.model.bending.weights);
        self.weights.put(id.0, weights);
        let most = self.gpu.device.limits().max_buffer_size;
        let vertices = size_of_val(slot.model.vertices.as_slice()) as u64;
        let indices = size_of_val(slot.model.indices.as_slice()) as u64;
        if vertices.max(indices) > most {
            tracing::warn!(name = %slot.name, vertices, indices, "the model is too large for the card");
            self.weights.put(id.0, Vec::new());
            slot.model = PreparedModel::default();
            slot.bytes = 0;
            slot.state = ModelState::Failed;
            return;
        }
        self.model_bytes += slot.bytes;
        slot.state = ModelState::Arriving(None, 0);
        self.arriving.push(id);
    }

    /// The model stays on the card from now on, however long nobody sees it: for a small one which was made in code, and which nobody could
    /// give again when it is asked for.
    pub fn keep_model(&mut self, id: ModelId) {
        if let Some(slot) = self.models.get_mut(id.index()) {
            slot.stays = true;
        }
    }

    /// There is no such model: nothing is drawn.
    pub fn model_missing(&mut self, id: ModelId) {
        if let Some(slot) = self.models.get_mut(id.index()) {
            self.model_bytes = self.model_bytes.saturating_sub(slot.bytes);
            if let Some(place) = slot.held() {
                self.geometry.give(place);
            }
            slot.bytes = 0;
            slot.model = PreparedModel::default();
            slot.state = ModelState::Failed;
            self.weights.put(id.0, Vec::new());
            self.sways.give(id.0);
        }
        self.arriving.retain(|other| *other != id);
    }

    /// A texture for a script to draw into: the screen of a cab. It is drawn into with
    /// [`Renderer::draw_canvas`](crate::Renderer::draw_canvas) or [`Resources::paint`], and never leaves the card.
    pub fn canvas(&mut self, width: u32, height: u32) -> TextureId {
        self.textures.canvas(&self.gpu, width, height)
    }

    /// Fills a canvas with texels: sRGB with opacity, the top row first. False, and nothing happens, when their number is wrong or it
    /// is not a canvas.
    pub fn paint(&mut self, canvas: TextureId, rgba: &[u8]) -> bool {
        self.textures.paint(&self.gpu, canvas, rgba)
    }

    /// A brush for a canvas, to fill it from another thread, so that the one which draws spends nothing on it. `None`: it is not a canvas.
    pub fn brush(&mut self, canvas: TextureId) -> Option<CanvasBrush> {
        self.textures.brush(&self.gpu, canvas)
    }

    /// How much there is.
    pub fn holdings(&self) -> Holdings {
        Holdings {
            texture_bytes: self.textures.bytes,
            model_bytes: self.model_bytes,
            evicted: self.evicted,
            busy: self.textures.busy() || !self.arriving.is_empty(),
        }
    }

    /// Whether all triangles of a model are on the card.
    pub fn is_whole(&self, id: ModelId) -> bool {
        self.models
            .get(id.index())
            .is_some_and(|slot| slot.place().is_some())
    }

    /// A ball around a model at rest, if it is known.
    pub fn model_ball(&self, id: ModelId) -> Option<(glam::Vec3, f32)> {
        self.models
            .get(id.index())
            .filter(|slot| slot.known)
            .map(|slot| slot.model.ball())
    }

    // ---- for the renderer

    pub(crate) fn frame(&self) -> u64 {
        self.frame
    }

    /// The model is needed by this frame.
    pub(crate) fn see_model(&mut self, id: ModelId, distance: f32) {
        let frame = self.frame;
        if let Some(slot) = self.models.get_mut(id.index()) {
            slot.distance = if slot.seen == frame {
                slot.distance.min(distance)
            } else {
                distance
            };
            slot.seen = frame;
        }
    }

    /// The look of a material for a number: itself, unless it has several.
    pub(crate) fn look_for(&self, material: MaterialId, variant: u32) -> MaterialId {
        match self
            .materials
            .get(material.index())
            .and_then(|slot| slot.looks.as_deref())
        {
            Some(looks) => looks[variant as usize % looks.len()],
            None => material,
        }
    }

    /// The material is needed by this frame.
    pub(crate) fn see_material(&mut self, id: MaterialId, distance: f32) -> MaterialLook {
        let frame = self.frame;
        let Some(slot) = self.materials.get_mut(id.index()) else {
            return MaterialLook::default();
        };
        for texture in slot.desc.textures.into_iter().flatten() {
            self.textures.see(texture, frame, distance);
        }
        if slot.checked != frame {
            slot.checked = frame;
            if let Some(next) = slot.next.take() {
                for texture in next.textures.into_iter().flatten() {
                    self.textures.see(texture, frame, distance);
                }
                if look_of(&next, &self.textures).ready {
                    slot.colour = next.colour.map(|colour| Tint::new(colour.truncate()));
                    slot.desc = *next;
                    (slot.group, slot.generations) = (None, None);
                } else {
                    slot.next = Some(next);
                }
            }
            slot.look = look_of(&slot.desc, &self.textures);
            if slot.look.ready {
                self.bind(id);
                let slot = &mut self.materials[id.index()];
                slot.look.features = slot.sent;
            }
        }
        self.materials
            .get(id.index())
            .map(|slot| slot.look)
            .unwrap_or_default()
    }

    /// The material of a screen with a texture. `under`: that of its submodel, when it doesn't shine and is lit as all else.
    pub(crate) fn screen_material(&mut self, texture: TextureId, under: Option<MaterialId>) -> MaterialId {
        if let Some(&material) = self.screens.get(&(texture, under)) {
            return material;
        }
        let under_it = under.and_then(|under| self.materials.get(under.index()));
        let mut desc = match under_it {
            Some(slot) if !slot.desc.features.has(Features::COLOURED) => {
                slot.desc.clone().with(Role::Diffuse, texture)
            }
            _ => MaterialDesc::of_texture(texture),
        };
        desc.opacity = Some(0.004);
        let material = self.material(desc);
        self.screens.insert((texture, under), material);
        material
    }

    /// Makes the bind group again if any of the textures changed.
    fn bind(&mut self, id: MaterialId) {
        let index = id.index();
        let page = index as u32 / PAGE;
        while self.pages.len() <= page as usize {
            self.pages
                .push(self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("materials"),
                    size: u64::from(PAGE) * SLOT,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
        }
        let slot = &mut self.materials[index];
        let textures = slot
            .desc
            .textures
            .map(|texture| texture.and_then(|id| self.textures.get(id)));
        let generations = (
            textures.map(|texture| texture.map_or(0, |texture| texture.generation + 1)),
            self.sampler_generation,
        );
        if slot.generations == Some(generations) && slot.group.is_some() {
            return;
        }
        let offset = u64::from(index as u32 % PAGE) * SLOT;
        let desc = &slot.desc;
        let (opaque_from, blend_to) = thresholds(desc);
        let mut features = desc.features;
        // without their texture these would show nonsense
        for (feature, role) in [
            (Features::NORMAL, Role::Normal),
            (Features::DETAIL, Role::Detail),
            (Features::GLOSS, Role::Gloss),
            (Features::REFLECTION, Role::Extra),
        ] {
            if features.has(Features::PBR) && feature == Features::DETAIL && features.has(Features::PARALLAX)
            {
                continue;
            }
            if features.has(feature) && textures[role as usize].is_none_or(|texture| texture.failed()) {
                features.0 &= !(feature.0
                    | if feature == Features::NORMAL {
                        Features::PARALLAX.0
                    } else {
                        0
                    });
            }
        }
        let data = MaterialData {
            features: features.0,
            opaque_from,
            blend_to,
            reflection: desc.reflection,
            relief: desc.relief.to_array(),
            special: desc.special.to_array(),
            glossiness: desc.glossiness,
            effects: desc.effects.to_array(),
        };
        self.gpu
            .queue
            .write_buffer(&self.pages[page as usize], offset, bytemuck::bytes_of(&data));
        slot.sent = features;

        let physical = features.has(Features::PBR);
        let view = |role: Role| {
            let texture = textures[role as usize];
            let waiting = match role {
                Role::Gloss if physical => &self.yellow,
                Role::Mask if physical => &self.red,
                Role::Diffuse if features.has(Features::COLOURED) => &self.white,
                Role::Diffuse => &self.grey,
                Role::Normal | Role::Detail => &self.flat,
                Role::Gloss | Role::Mask => &self.white,
                Role::Extra => &self.black,
            };
            texture.and_then(|texture| texture.view()).unwrap_or(waiting)
        };
        let traits = textures[0].map(|texture| texture.traits).unwrap_or_default();
        let sampler = &self.samplers[usize::from(traits.clamp_u) + 2 * usize::from(traits.clamp_v)];
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &self.pages[page as usize],
                offset,
                size: wgpu::BufferSize::new(size_of::<MaterialData>() as u64),
            }),
        }];
        entries.extend(Role::ALL.iter().map(|&role| wgpu::BindGroupEntry {
            binding: role as u32 + 1,
            resource: wgpu::BindingResource::TextureView(view(role)),
        }));
        entries.push(wgpu::BindGroupEntry {
            binding: 7,
            resource: wgpu::BindingResource::Sampler(sampler),
        });
        entries.push(wgpu::BindGroupEntry {
            binding: 8,
            resource: wgpu::BindingResource::Sampler(&self.samplers[0]),
        });
        slot.group = Some(self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("material"),
            layout: &self.layout,
            entries: &entries,
        }));
        slot.generations = Some(generations);
    }

    pub(crate) fn set_anisotropy(&mut self, anisotropy: u16) {
        if self.anisotropy == anisotropy {
            return;
        }
        self.anisotropy = anisotropy;
        self.sampler_generation += 1;
        self.samplers = (0..4)
            .map(|index| {
                let mode = |clamp: bool| {
                    if clamp {
                        wgpu::AddressMode::ClampToEdge
                    } else {
                        wgpu::AddressMode::Repeat
                    }
                };
                self.gpu.device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("surface"),
                    address_mode_u: mode(index & 1 != 0),
                    address_mode_v: mode(index & 2 != 0),
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    mipmap_filter: wgpu::MipmapFilterMode::Linear,
                    anisotropy_clamp: anisotropy,
                    ..wgpu::SamplerDescriptor::default()
                })
            })
            .collect();
    }
}

/// Pixels under the first are left out among the opaque things, pixels over the second among the translucent ones.
fn thresholds(desc: &MaterialDesc) -> (f32, f32) {
    match desc.opacity {
        // a surface with a threshold which is drawn twice: its opaque texels were drawn before
        Some(given) => (given, if given > 0.0 { given } else { 2.0 }),
        // whatever the alpha of its texture, an opaque thing is cut at a half when its material says nothing
        None => (0.5, 2.0),
    }
}

fn look_of(desc: &MaterialDesc, textures: &Textures) -> MaterialLook {
    let two_sided = desc.features.has(Features::TWO_SIDED);
    let moves = desc.features.has(Features::VERTEX_ANIMATION);
    let texture = desc.textures[Role::Diffuse as usize].and_then(|id| textures.get(id));
    if desc.features.has(Features::COLOURED) && texture.is_none() {
        return MaterialLook {
            ready: true,
            translucent: false,
            cut_out: false,
            holes: false,
            two_sided,
            moves,
            shadow_rank: desc.shadow_rank,
            water: false,
            features: desc.features,
        };
    }
    let has_alpha = texture.is_some_and(|texture| texture.has_alpha);
    let wiped = desc.features.has(Features::WIPED);
    let water = desc.features.has(Features::WATER);
    let opacity = desc.opacity.unwrap_or(if has_alpha { 0.0 } else { 0.5 });
    MaterialLook {
        // before its texture is there a thing isn't drawn at all: a grey one would be worse than none
        ready: texture.is_none_or(|texture| texture.view().is_some() || texture.failed()),
        translucent: opacity == 0.0 || wiped || water,
        // with an opacity of nothing in its file all of it would be solid
        cut_out: desc.opacity.is_none() && has_alpha && desc.features.has(Features::CUT_OUT),
        // what gives way to blades of grass is left out pixel by pixel, which only things with holes are
        holes: desc.features.has(Features::BEYOND_BLADES)
            || desc.opacity.is_none_or(|given| given > 0.0)
                && !desc.features.has(Features::WHOLE)
                && texture.is_none_or(|texture| texture.holes),
        two_sided,
        moves,
        shadow_rank: desc.shadow_rank,
        water,
        features: desc.features,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_opacity_decides_how_a_surface_is_drawn() {
        let textures = Textures::default();
        let glass = MaterialDesc {
            opacity: Some(0.0),
            ..MaterialDesc::default()
        };
        let fence = MaterialDesc {
            opacity: Some(0.4),
            ..MaterialDesc::default()
        };
        assert!(look_of(&glass, &textures).translucent);
        let look = look_of(&fence, &textures);
        assert!(!look.translucent && look.holes && look.ready, "{look:?}");
        let roof = MaterialDesc {
            features: Features::WHOLE,
            ..fence.clone()
        };
        assert!(
            !look_of(&roof, &textures).holes,
            "the holes are elsewhere in the texture"
        );
        assert_eq!(thresholds(&fence), (0.4, 0.4));
        assert_eq!(thresholds(&glass), (0.0, 2.0));
        assert_eq!(thresholds(&MaterialDesc::default()), (0.5, 2.0));
    }
}

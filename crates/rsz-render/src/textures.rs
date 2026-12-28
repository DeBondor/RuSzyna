// SPDX-License-Identifier: MPL-2.0
//! The textures on the card. They arrive over several frames, the smallest levels first, so that something is seen at once and no
//! frame waits; those not seen for the longest go when the memory runs out.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use rsz_texture::{ColorSpace, GpuCaps, PixelFormat, Shape, Texture, TextureName, Traits};

use crate::gpu::Gpu;
use crate::ids::TextureId;
use crate::material::Role;
use crate::memory::Full;

/// Levels up to this size go before the larger ones of all textures.
const SMALL_LEVEL: usize = 64 << 10;
/// Textures with a side longer than this are made smaller when there is not enough memory.
const SHRINKABLE: u32 = 512;
/// A thing not seen for so many frames may go.
pub(crate) const FORGOTTEN: u64 = 90;
/// So many bytes go to the card at a time at most, so that the clock is looked at often enough.
pub(crate) const PART: u64 = 1 << 20;

/// A texture made ready for the card. That takes a while for large ones, so it is best done on another thread.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedTexture {
    texture: Texture,
    /// Some texels are cut out by the alpha test.
    holes: bool,
    /// Some texels let something through.
    translucent: bool,
}

/// Why a texture can't be drawn with.
#[derive(Debug, thiserror::Error)]
pub enum BadTexture {
    /// It could not be decoded.
    #[error("the texture can't be decoded: {0}")]
    Decoding(#[from] rsz_texture::Error),
    /// Only flat pictures go on surfaces.
    #[error("a cube map can't be laid on a surface")]
    Cube,
}

impl PreparedTexture {
    /// Makes `texture` ready: as it is, if the card takes compressed textures ([`Resources::compressed`]) and it is one with sides of
    /// whole blocks, else decoded. The colour space comes with the [`Request`].
    ///
    /// [`Resources::compressed`]: crate::Resources::compressed
    /// [`Request`]: crate::Request
    pub fn new(texture: Texture, compressed: bool, colour: ColorSpace) -> Result<Self, BadTexture> {
        if texture.info().shape != Shape::Flat {
            return Err(BadTexture::Cube);
        }
        let holes = !texture.passes_alpha_test();
        let translucent = texture.info().has_alpha;
        let texture = texture.for_gpu(
            GpuCaps {
                compressed,
                unaligned: false,
            },
            colour,
        )?;
        Ok(Self {
            texture,
            holes,
            translucent,
        })
    }

    /// A picture of one colour, for what is made in code.
    pub fn plain(rgba: [u8; 4]) -> Self {
        Self::of_rgba(1, 1, rgba.to_vec()).unwrap_or_else(|| Self {
            texture: Texture::stub(),
            holes: false,
            translucent: false,
        })
    }

    /// A picture made in code, the bottom row first. `None` when the number of bytes is wrong.
    pub fn of_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        let translucent = rgba.as_chunks::<4>().0.iter().any(|texel| texel[3] < 255);
        let texture = Texture::from_rgba8(width, height, rgba, ColorSpace::Srgb).ok()?;
        let holes = !texture.passes_alpha_test();
        Some(Self {
            texture,
            holes,
            translucent,
        })
    }
}

/// What a texture is up to.
#[derive(Debug, Default)]
enum State {
    /// Nobody gave it yet, or it was sent away.
    #[default]
    Absent,
    /// The levels from `next` down to 0 are still to be sent; of `next` the first `row` rows are there.
    Arriving {
        source: Arc<Texture>,
        skipped: u32,
        next: u32,
        row: u32,
    },
    /// All of it is there.
    Whole,
    /// It can't be had.
    Failed,
    /// It is drawn here and never leaves.
    Canvas,
}

#[derive(Debug)]
pub(crate) struct Slot {
    name: Arc<str>,
    colour: ColorSpace,
    pub traits: Traits,
    state: State,
    texture: Option<wgpu::Texture>,
    view: Option<wgpu::TextureView>,
    /// Changes with the view.
    pub generation: u32,
    bytes: u64,
    /// It is to be drawn translucent.
    pub has_alpha: bool,
    /// Parts of it are cut out.
    pub holes: bool,
    asked: bool,
    seen: u64,
    distance: f32,
}

impl Slot {
    /// The levels which are there.
    pub fn view(&self) -> Option<&wgpu::TextureView> {
        self.view.as_ref()
    }

    /// It will not come.
    pub fn failed(&self) -> bool {
        matches!(self.state, State::Failed)
    }
}

/// The textures.
#[derive(Debug, Default)]
pub(crate) struct Textures {
    slots: Vec<Slot>,
    named: HashMap<(Arc<str>, ColorSpace), TextureId>,
    arriving: Vec<TextureId>,
    /// Canvases whose smaller levels are out of date.
    pub stale: Vec<TextureId>,
    /// Canvases other threads may paint, each with the word that one has.
    brushes: Vec<(TextureId, Arc<AtomicBool>)>,
    pub bytes: u64,
    /// More than the budget was wanted: new textures come without their largest levels.
    pub tight: bool,
}

/// What came of sending a part of a texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sent {
    /// It went, and there is more of it.
    More,
    /// It went, and that was the last one.
    All,
    /// There is nothing to send of it now.
    Nothing,
}

fn slot(name: Arc<str>, colour: ColorSpace, traits: Traits) -> Slot {
    Slot {
        name,
        colour,
        traits,
        state: State::Absent,
        texture: None,
        view: None,
        generation: 0,
        bytes: 0,
        has_alpha: false,
        holes: false,
        asked: false,
        seen: 0,
        distance: f32::INFINITY,
    }
}

impl Textures {
    /// The texture of a name. The same file read as colours and as numbers is two textures.
    pub fn named(&mut self, name: &str, role: Role) -> TextureId {
        let colour = if role.is_colour() {
            ColorSpace::Srgb
        } else {
            ColorSpace::Linear
        };
        // "a.dds", "A" and "a:st" are the same file; how it repeats is a part of its name
        let traits = TextureName::parse(name).map_or_else(Traits::default, |parsed| parsed.traits);
        let key: Arc<str> = name.into();
        if let Some(&id) = self.named.get(&(Arc::clone(&key), colour)) {
            return id;
        }
        let id = self.push(slot(Arc::clone(&key), colour, traits));
        self.named.insert((key, colour), id);
        id
    }

    fn push(&mut self, slot: Slot) -> TextureId {
        self.slots.push(slot);
        TextureId(self.slots.len() as u32 - 1)
    }

    pub fn get(&self, id: TextureId) -> Option<&Slot> {
        self.slots.get(id.index())
    }

    pub fn name(&self, id: TextureId) -> Option<(Arc<str>, ColorSpace)> {
        self.get(id).map(|slot| (Arc::clone(&slot.name), slot.colour))
    }

    /// The texture is used by a picture.
    pub fn see(&mut self, id: TextureId, frame: u64, distance: f32) {
        if let Some(slot) = self.slots.get_mut(id.index()) {
            slot.distance = if slot.seen == frame {
                slot.distance.min(distance)
            } else {
                distance
            };
            slot.seen = frame;
        }
    }

    /// Textures seen lately which nobody was asked for yet, with their distance.
    pub fn wanted(&mut self, frame: u64) -> Vec<(TextureId, Arc<str>, f32)> {
        let mut wanted = Vec::new();
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if matches!(slot.state, State::Absent) && !slot.asked && slot.seen + 1 >= frame && slot.seen > 0 {
                slot.asked = true;
                wanted.push((TextureId(index as u32), Arc::clone(&slot.name), slot.distance));
            }
        }
        wanted
    }

    /// The texels of a texture. On a full card it isn't to go before anybody could see it, in the next frame.
    pub fn supply(&mut self, id: TextureId, prepared: PreparedTexture, frame: u64) {
        let Some(slot) = self.slots.get_mut(id.index()) else {
            return;
        };
        if matches!(slot.state, State::Canvas) {
            return;
        }
        Self::drop_card_copy(slot, &mut self.bytes);
        self.arriving.retain(|other| *other != id);
        slot.asked = true;
        slot.seen = slot.seen.max(frame);
        let PreparedTexture {
            texture: source,
            holes,
            translucent,
        } = prepared;
        let info = *source.info();
        slot.has_alpha = translucent;
        slot.holes = holes;
        let skipped = u32::from(self.tight && !slot.traits.raw && can_begin_at(&source, 1));
        slot.state = State::Arriving {
            source: Arc::new(source),
            skipped,
            next: info.levels - 1 - skipped,
            row: 0,
        };
        slot.generation += 1;
        self.arriving.push(id);
    }

    pub fn fail(&mut self, id: TextureId) {
        if let Some(slot) = self.slots.get_mut(id.index())
            && !matches!(slot.state, State::Canvas)
        {
            Self::drop_card_copy(slot, &mut self.bytes);
            slot.state = State::Failed;
            slot.generation += 1;
        }
        self.arriving.retain(|other| *other != id);
    }

    /// A texture which is drawn here.
    pub fn canvas(&mut self, gpu: &Gpu, width: u32, height: u32) -> TextureId {
        let most = gpu.device.limits().max_texture_dimension_2d.min(4096);
        let (width, height) = (width.clamp(1, most), height.clamp(1, most));
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("canvas"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: width.max(height).ilog2() + 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_DST,
            ..crate::targets::TEXTURE
        });
        let mut slot = slot(
            "canvas".into(),
            ColorSpace::Srgb,
            Traits {
                clamp_u: true,
                clamp_v: true,
                ..Traits::default()
            },
        );
        slot.view = Some(texture.create_view(&wgpu::TextureViewDescriptor::default()));
        slot.bytes = u64::from(width) * u64::from(height) * 16 / 3;
        slot.texture = Some(texture);
        slot.state = State::Canvas;
        self.bytes += slot.bytes;
        let id = self.push(slot);
        // wgpu clears it: black, but not opaque
        self.stale.push(id);
        id
    }

    /// The texture of a canvas.
    pub fn canvas_of(&self, id: TextureId) -> Option<&wgpu::Texture> {
        self.get(id)
            .filter(|slot| matches!(slot.state, State::Canvas))
            .and_then(|slot| slot.texture.as_ref())
    }

    /// Puts texels into a canvas, the top row first.
    pub fn paint(&mut self, gpu: &Gpu, id: TextureId, rgba: &[u8]) -> bool {
        let done = self
            .canvas_of(id)
            .is_some_and(|texture| fill_canvas(&gpu.queue, texture, rgba));
        if done {
            self.stale.push(id);
        }
        done
    }

    /// What paints a canvas from other threads.
    pub fn brush(&mut self, gpu: &Gpu, id: TextureId) -> Option<CanvasBrush> {
        let texture = self.canvas_of(id)?.clone();
        let known = self.brushes.iter().find(|(other, _)| *other == id);
        let painted = known.map(|(_, painted)| Arc::clone(painted)).unwrap_or_else(|| {
            let painted = Arc::new(AtomicBool::new(false));
            self.brushes.push((id, Arc::clone(&painted)));
            painted
        });
        Some(CanvasBrush {
            queue: gpu.queue.clone(),
            texture,
            painted,
        })
    }

    /// Finds the canvases other threads have painted since the last frame: their smaller levels are old.
    pub fn look_at_brushes(&mut self) {
        for (id, painted) in &self.brushes {
            if painted.swap(false, Ordering::AcqRel) {
                self.stale.push(*id);
            }
        }
        // the renderer holds the last of them
        self.brushes
            .retain(|(_, painted)| Arc::strong_count(painted) > 1 || painted.load(Ordering::Acquire));
    }

    /// Sends what waits, at most `budget` bytes, and nothing more after `until`, but for one part, or a slow computer would never get any.
    /// Returns how many bytes were sent, and whether the card has no room for the next texture.
    pub fn upload(&mut self, gpu: &Gpu, budget: u64, until: Option<Instant>) -> (u64, Result<(), Full>) {
        if self.arriving.is_empty() {
            return (0, Ok(()));
        }
        let slots = &self.slots;
        self.arriving
            .sort_by(|a, b| slots[a.index()].distance.total_cmp(&slots[b.index()].distance));
        let mut left = budget as usize;
        let arriving = std::mem::take(&mut self.arriving);
        let mut room = Ok(());
        'sending: for small in [true, false] {
            for &id in &arriving {
                let slot = &mut self.slots[id.index()];
                loop {
                    if left == 0 {
                        break 'sending;
                    }
                    let sent = match Self::step(gpu, slot, small, &mut left, &mut self.bytes) {
                        Ok(sent) => sent,
                        Err(full) => {
                            room = Err(full);
                            break 'sending;
                        }
                    };
                    if sent != Sent::Nothing && until.is_some_and(|until| Instant::now() >= until) {
                        break 'sending;
                    }
                    if sent != Sent::More {
                        break;
                    }
                }
            }
        }
        self.arriving = arriving
            .into_iter()
            .filter(|id| matches!(self.slots[id.index()].state, State::Arriving { .. }))
            .collect();
        (budget - left as u64, room)
    }

    /// Whether anything waits to be sent.
    pub fn busy(&self) -> bool {
        !self.arriving.is_empty()
    }

    /// Sends the next level of a texture or a part of it. With no room for it on the card nothing is sent, and it comes in half the size the
    /// next time.
    fn step(
        gpu: &Gpu,
        slot: &mut Slot,
        small: bool,
        left: &mut usize,
        total: &mut u64,
    ) -> Result<Sent, Full> {
        let State::Arriving {
            source,
            skipped,
            next,
            row,
        } = &mut slot.state
        else {
            return Ok(Sent::Nothing);
        };
        let first = *skipped;
        let Some(level) = source.level(0, *next + first) else {
            slot.state = State::Failed;
            return Ok(Sent::Nothing);
        };
        if small && level.data.len() > SMALL_LEVEL {
            return Ok(Sent::Nothing);
        }
        let info = source.info();
        let texture = match &slot.texture {
            Some(texture) => texture,
            None => {
                let size = wgpu::Extent3d {
                    width: (info.width >> first).max(1),
                    height: (info.height >> first).max(1),
                    depth_or_array_layers: 1,
                };
                let bytes: u64 = (first..info.levels)
                    .filter_map(|level| source.levels().get(level as usize))
                    .map(|level| level.bytes.len() as u64)
                    .sum();
                let make = |device: &wgpu::Device| {
                    device.create_texture(&wgpu::TextureDescriptor {
                        label: Some(&slot.name),
                        size,
                        mip_level_count: info.levels - first,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: format_of(info.format, slot.colour),
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        ..crate::targets::TEXTURE
                    })
                };
                let made = match gpu.may_hold(*total + bytes).and_then(|()| gpu.roomy(make)) {
                    Ok(made) => made,
                    Err(full) => {
                        if !slot.traits.raw && *next > 0 && can_begin_at(source, first + 1) {
                            (*skipped, *next) = (first + 1, *next - 1);
                        }
                        return Err(full);
                    }
                };
                slot.bytes = bytes;
                *total += bytes;
                slot.texture.insert(made)
            }
        };
        let side = info.format.block_side();
        let per_row = level.bytes_per_row as usize;
        // a whole level, or as many of its rows as fit
        let part = (*left).min(PART as usize);
        let rows = (part / per_row.max(1)).clamp(1, (level.rows - *row) as usize) as u32;
        let start = *row as usize * per_row;
        let end = start + rows as usize * per_row;
        let Some(data) = level.data.get(start..end) else {
            slot.state = State::Failed;
            return Ok(Sent::Nothing);
        };
        // on its way there it needs room, too
        gpu.roomy(|_| {
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: *next,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: *row * side,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(level.bytes_per_row),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: level.width.next_multiple_of(side),
                    height: if side == 1 { rows } else { rows * side },
                    depth_or_array_layers: 1,
                },
            );
        })?;
        *left = left.saturating_sub(data.len());
        *row += rows;
        if *row < level.rows {
            return Ok(Sent::More);
        }
        slot.view = Some(texture.create_view(&wgpu::TextureViewDescriptor {
            base_mip_level: *next,
            ..wgpu::TextureViewDescriptor::default()
        }));
        slot.generation += 1;
        if *next == 0 {
            slot.state = State::Whole;
            return Ok(Sent::All);
        }
        *next -= 1;
        *row = 0;
        Ok(Sent::More)
    }

    /// The textures which weren't seen for `since` frames and may go, with the frame they were last seen in and their bytes.
    pub fn forgotten(&self, frame: u64, since: u64) -> impl Iterator<Item = (TextureId, u64, u64)> + '_ {
        self.slots.iter().enumerate().filter_map(move |(index, slot)| {
            let there = slot.texture.is_some() && !matches!(slot.state, State::Canvas);
            (there && slot.seen + since < frame).then_some((TextureId(index as u32), slot.seen, slot.bytes))
        })
    }

    /// Sends a texture away. It is asked for again when it is seen.
    pub fn evict(&mut self, id: TextureId) {
        if let Some(slot) = self.slots.get_mut(id.index()) {
            Self::drop_card_copy(slot, &mut self.bytes);
            slot.state = State::Absent;
            slot.asked = false;
            slot.generation += 1;
        }
        self.arriving.retain(|other| *other != id);
    }

    fn drop_card_copy(slot: &mut Slot, total: &mut u64) {
        *total = total.saturating_sub(slot.bytes);
        slot.bytes = 0;
        slot.view = None;
        slot.texture = None;
    }
}

/// Whether a texture can come without its first levels: it is large, and compressed levels can only begin where the size is a whole number of
/// blocks.
fn can_begin_at(texture: &Texture, level: u32) -> bool {
    let info = texture.info();
    let side = info.format.block_side();
    let at = |size: u32, level: u32| (size >> level).max(1);
    info.levels > level
        && at(info.width.max(info.height), level - 1) > SHRINKABLE
        && at(info.width, level).is_multiple_of(side)
        && at(info.height, level).is_multiple_of(side)
}

fn format_of(format: PixelFormat, colour: ColorSpace) -> wgpu::TextureFormat {
    use wgpu::TextureFormat as F;
    let seen = colour == ColorSpace::Srgb;
    let either = |srgb: F, linear: F| if seen { srgb } else { linear };
    match format {
        PixelFormat::Rgba8 => either(F::Rgba8UnormSrgb, F::Rgba8Unorm),
        PixelFormat::Bc1 => either(F::Bc1RgbaUnormSrgb, F::Bc1RgbaUnorm),
        PixelFormat::Bc2 => either(F::Bc2RgbaUnormSrgb, F::Bc2RgbaUnorm),
        PixelFormat::Bc3 => either(F::Bc3RgbaUnormSrgb, F::Bc3RgbaUnorm),
        PixelFormat::Bc4 => F::Bc4RUnorm,
        PixelFormat::Bc4Signed => F::Bc4RSnorm,
        PixelFormat::Bc5 => F::Bc5RgUnorm,
        PixelFormat::Bc5Signed => F::Bc5RgSnorm,
        PixelFormat::Bc6h => F::Bc6hRgbUfloat,
        PixelFormat::Bc6hSigned => F::Bc6hRgbFloat,
        PixelFormat::Bc7 => either(F::Bc7RgbaUnormSrgb, F::Bc7RgbaUnorm),
    }
}

/// Paints a canvas from any thread: [`Resources::brush`](crate::Resources::brush).
#[derive(Clone, Debug)]
pub struct CanvasBrush {
    queue: wgpu::Queue,
    texture: wgpu::Texture,
    painted: Arc<AtomicBool>,
}

impl CanvasBrush {
    /// Fills the canvas with texels: sRGB with opacity, the top row first. The next frame shows them. False, and nothing happens, when their
    /// number is wrong. The rows are turned and copied here, in the thread of the caller.
    pub fn paint(&self, rgba: &[u8]) -> bool {
        let done = fill_canvas(&self.queue, &self.texture, rgba);
        if done {
            self.painted.store(true, Ordering::Release);
        }
        done
    }

    /// Width and height of the canvas.
    pub fn size(&self) -> (u32, u32) {
        (self.texture.width(), self.texture.height())
    }
}

/// Writes texels, the top row first, into the first level of a canvas, whose first row is the bottom one.
fn fill_canvas(queue: &wgpu::Queue, texture: &wgpu::Texture, rgba: &[u8]) -> bool {
    let (width, height) = (texture.width(), texture.height());
    let row = width as usize * 4;
    if rgba.len() != row * height as usize {
        return false;
    }
    let mut turned = Vec::with_capacity(rgba.len());
    for line in rgba.chunks_exact(row).rev() {
        turned.extend_from_slice(line);
    }
    queue.write_texture(
        texture.as_image_copy(),
        &turned,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(row as u32),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    true
}

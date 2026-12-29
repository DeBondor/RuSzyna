// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/vulkan14/vulkan14weather.cpp,
// rendering/common/weatherstate.cpp
//! The pictures of the clouds: over the view, around the camera for reflections, and their shade on the ground.

use glam::{DVec2, DVec3, UVec4, Vec2, Vec3, Vec4};

use crate::effects::Setup;
use crate::gpu::Gpu;
use crate::targets::COLOUR;

use super::SkyVolumeSettings;
use super::data::Task;
use super::kernels::{BLEND, Doing, MARCH, SHADE, Tasked, Use, light, written};

const FAR: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
/// The map around the camera has the size of the map of the sky for reflections.
const AROUND: (u32, u32) = (256, 128);
/// The map around the camera and that of the shade are made in so many frames, a band in each.
const BANDS: u32 = 8;
/// Samples through a layer for the shade.
const SHADE_STEPS: f32 = 8.0;
/// Share of a frame in the picture, with all pixels made in each and with one of four.
const BLENDED: f32 = 0.15;
const BLENDED_OF_FOUR: f32 = 0.08;
/// The order the pixels of a block are made in: each as far as can be from the one before.
const TURNS: [(u32, u32); 4] = [(0, 0), (1, 1), (1, 0), (0, 1)];
/// A level of the pyramid with squares of 16 pixels; with the squares around it holds what an edge uncovers in a frame.
const PYRAMID_LEVEL: u32 = 3;

/// The clouds of the view.
#[derive(Debug)]
pub(super) struct Clouds {
    march: Tasked,
    around: Tasked,
    blend: Tasked,
    pub shade: Shade,
    /// The size of the pictures, and the pictures: of this frame with the distances, and blended, now and before.
    view: Option<Pictures>,
    pub map: wgpu::TextureView,
    /// The map around the camera has something in all of its bands.
    map_made: bool,
    /// The band of it which comes next.
    band: u32,
}

#[derive(Debug)]
struct Pictures {
    size: (u32, u32),
    new: wgpu::TextureView,
    far: wgpu::TextureView,
    blended: [wgpu::TextureView; 2],
    current: usize,
    /// Frames blended into them.
    history: u32,
}

/// What a frame gives to the clouds of the view.
pub(super) struct Now<'n> {
    pub task: Task,
    pub number: u64,
    pub cut: bool,
    /// The view turned by a good part of itself since the last frame.
    pub turned: bool,
    pub pyramid: Option<&'n wgpu::TextureView>,
    pub shown: (u32, u32),
}

impl Pictures {
    fn new(gpu: &Gpu, size: (u32, u32)) -> Self {
        let whole = [size.0, size.1, 1];
        let two = wgpu::TextureDimension::D2;
        Self {
            size,
            new: light(gpu, "new clouds", whole, false),
            far: written(gpu, "distance of the clouds", whole, two, FAR, 1)
                .create_view(&wgpu::TextureViewDescriptor::default()),
            blended: ["clouds", "last clouds"].map(|label| light(gpu, label, whole, false)),
            current: 0,
            history: 0,
        }
    }
}

fn groups(width: u32, height: u32) -> [u32; 3] {
    [width.div_ceil(8), height.div_ceil(8), 1]
}

impl Clouds {
    pub fn new(setup: &Setup<'_>) -> Self {
        let (gpu, layouts) = (setup.gpu, setup.layouts);
        let write = Use::WriteFlat(COLOUR);
        Self {
            march: Tasked::new(gpu, layouts, &MARCH, "march_view", &[write, Use::WriteFlat(FAR)]),
            around: Tasked::new(gpu, layouts, &MARCH, "march_around", &[write]),
            blend: Tasked::new(
                gpu,
                layouts,
                &BLEND,
                "blend",
                &[Use::Flat, Use::Exact, Use::Flat, write],
            ),
            shade: Shade::new(setup),
            view: None,
            map: light(gpu, "clouds around", [AROUND.0, AROUND.1, 1], false),
            map_made: false,
            band: 0,
        }
    }

    /// Whether there is a map around the camera.
    pub fn has_map(&self) -> bool {
        self.map_made
    }

    /// The clouds over the view, once they are made.
    pub fn view(&self) -> Option<&wgpu::TextureView> {
        self.view
            .as_ref()
            .filter(|view| view.history > 0)
            .map(|view| &view.blended[view.current])
    }

    /// There were none in the last frame.
    pub fn forget(&mut self) {
        if let Some(view) = &mut self.view {
            view.history = 0;
        }
        self.map_made = false;
        self.shade.shown = None;
    }

    /// Works on the map around the camera: a band, or all of it.
    pub fn look_around(&mut self, to: &mut Doing<'_, '_>, mut task: Task, cut: bool) {
        let (width, height) = AROUND;
        let whole = cut || !self.map_made;
        let rows = height / BANDS;
        let band = self.band;
        self.band = (band + 1) % BANDS;
        task.size = UVec4::new(width, height, 1, 0);
        // it is seen blurred: fewer samples
        task.quality.x = (task.quality.x * 0.5).max(24.0);
        task.quality.y = (task.quality.y - 1.0).max(2.0);
        task.quality.w = 0.0;
        task.part = UVec4::ZERO;
        if !whole {
            task.part.y = band * rows;
        }
        let height = if whole { height } else { rows };
        self.around
            .run(to, &task, None, &[&self.map], groups(width, height));
        self.map_made = true;
    }

    /// Makes the clouds over the view.
    pub fn look(&mut self, to: &mut Doing<'_, '_>, now: &Now<'_>, settings: &SkyVolumeSettings) {
        let part = |side: u32| side.div_ceil(settings.cloud_divisor).max(1);
        let size = (part(now.shown.0), part(now.shown.1));
        if self.view.as_ref().is_none_or(|view| view.size != size) {
            // the old ones go first
            self.view = None;
        }
        let view = self.view.get_or_insert_with(|| Pictures::new(to.gpu, size));
        if now.cut {
            view.history = 0;
        }
        let blended = view.history > 0;
        let mut task = now.task;
        task.size = UVec4::new(size.0, size.1, 1, (now.number % 4096) as u32);
        // a quarter of the pixels in a frame, but not where most of the picture is new. The first frames after a cut count alike, or
        // the grain of the very first one would be seen for long
        let first = 1.0 / (view.history + 1) as f32;
        let (stride, turn, share) = if settings.cloud_interleave && first < BLENDED && !now.turned {
            (2, TURNS[(now.number % 4) as usize], BLENDED_OF_FOUR)
        } else {
            (1, (0, 0), first.max(BLENDED))
        };
        // what is hidden is only left out when there is something to keep in its place
        let level = now.pyramid.filter(|_| blended).map_or(0, |pyramid| {
            PYRAMID_LEVEL.min(pyramid.texture().mip_level_count() - 1) + 1
        });
        task.part = UVec4::new(stride, turn.0, turn.1, level);
        task.share.w = share;
        self.march.run(
            to,
            &task,
            now.pyramid,
            &[&view.new, &view.far],
            groups(size.0.div_ceil(stride), size.1.div_ceil(stride)),
        );
        let next = 1 - view.current;
        self.blend.run(
            to,
            &task,
            None,
            &[
                &view.new,
                &view.far,
                &view.blended[view.current],
                &view.blended[next],
            ],
            groups(size.0, size.1),
        );
        view.current = next;
        view.history = (view.history + 1).min(1000);
    }
}

/// What the shade of a frame goes by.
#[derive(Clone, Copy, Debug)]
pub(super) struct Above {
    /// Towards the sun or the moon.
    pub sun: Vec3,
    /// Place of the camera in the world.
    pub camera: DVec3,
    /// How far the wind has carried the clouds.
    pub carried: DVec2,
    /// Width of the land the map holds.
    pub range: f32,
    /// The clouds of the last frame were others.
    pub cut: bool,
}

/// Where a map of the shade lies.
#[derive(Clone, Copy, Debug)]
struct Place {
    /// Its middle, along `x` and `z` of the world.
    centre: DVec2,
    /// How far the wind had carried the clouds.
    carried: DVec2,
}

/// The shade of the clouds on the ground around the camera. It is made over some frames, in a second map while the first is in
/// use: the clouds move slowly, and the map is moved with them.
#[derive(Debug)]
pub(super) struct Shade {
    kernel: Tasked,
    side: u32,
    /// The map in use and the one being made.
    maps: [wgpu::TextureView; 2],
    current: usize,
    shown: Option<Place>,
    making: Option<(Place, Box<Task>, u32)>,
}

impl Shade {
    fn new(setup: &Setup<'_>) -> Self {
        let side = setup.settings.sky_volume.cloud_shade.max(8);
        Self {
            kernel: Tasked::new(
                setup.gpu,
                setup.layouts,
                &SHADE,
                "make_shade",
                &[Use::WriteFlat(COLOUR)],
            ),
            side,
            maps: Self::maps(setup.gpu, side),
            current: 0,
            shown: None,
            making: None,
        }
    }

    fn maps(gpu: &Gpu, side: u32) -> [wgpu::TextureView; 2] {
        ["shade of the clouds", "next shade of the clouds"]
            .map(|label| light(gpu, label, [side, side, 1], false))
    }

    /// Another size.
    pub fn set(&mut self, gpu: &Gpu, side: u32) {
        let side = side.max(8);
        if self.side != side {
            self.side = side;
            self.maps = Self::maps(gpu, side);
            self.shown = None;
        }
    }

    /// The map in use.
    pub fn map(&self) -> &wgpu::TextureView {
        &self.maps[self.current]
    }

    /// Where the map in use lies from the camera, once there is one: the third and the fourth number are 1 / its width and 1.
    fn place(&self, camera: DVec3, carried: DVec2, range: f32) -> Option<Vec4> {
        let shown = self.shown?;
        let offset = shown.centre + (carried - shown.carried) - DVec2::new(camera.x, camera.z);
        // the camera or the clouds have jumped
        (offset.abs().max_element() < f64::from(range) * 0.25)
            .then(|| offset.as_vec2().extend(1.0 / range).extend(1.0))
    }

    /// Where the map in use lies, if it is of the sky of the frame.
    pub fn there(&self, above: &Above) -> Option<Vec4> {
        self.place(above.camera, above.carried, above.range)
            .filter(|_| !above.cut)
    }

    /// Goes on with the map, with `task` holding the sky of this frame. Returns where the one in use lies.
    pub fn work(&mut self, to: &mut Doing<'_, '_>, task: &Task, above: &Above) -> Vec4 {
        let Above {
            sun,
            camera,
            carried,
            range,
            ..
        } = *above;
        let known = self.there(above);
        let whole = known.is_none();
        let rows = self.side.div_ceil(BANDS * 8) * 8;
        if whole {
            self.making = None;
        }
        let (place, mut now, band) = self.making.take().unwrap_or_else(|| {
            let here = DVec2::new(camera.x, camera.z);
            let texel = f64::from(range) / f64::from(self.side);
            let place = Place {
                centre: (here / texel).round() * texel,
                carried,
            };
            let mut now = Box::new(*task);
            now.size = UVec4::new(self.side, self.side, 1, 0);
            now.part = UVec4::ZERO;
            now.quality = sun.extend(SHADE_STEPS);
            let offset: Vec2 = (place.centre - here).as_vec2();
            now.air.shade_place = offset.extend(1.0 / range).extend(0.0);
            (place, now, 0)
        });
        now.part.y = band * rows;
        let next = 1 - self.current;
        let height = if whole { self.side } else { rows };
        self.kernel
            .run(to, &now, None, &[&self.maps[next]], groups(self.side, height));
        if whole || (band + 1) * rows >= self.side {
            self.current = next;
            self.shown = Some(place);
        } else {
            self.making = Some((place, now, band + 1));
        }
        self.place(camera, carried, range).or(known).unwrap_or(Vec4::ZERO)
    }
}

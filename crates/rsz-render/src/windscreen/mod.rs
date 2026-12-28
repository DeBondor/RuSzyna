// SPDX-License-Identifier: MPL-2.0
//! What is on the glass of a cab: water which runs, wipers, mist, snow, frost, dirt.
//!
//! The application finds the panes of glass of the cab the player sits in ([`Panes::find`]) and tells in each frame how the cab moves and
//! where its wipers are ([`WetCab`]). The card keeps the drops and the cover of the panes from frame to frame ([`water`]), and every surface
//! with [`Features::WIPED`](crate::material::Features::WIPED) near one of the panes shows them, from inside and from outside, for the water is found by
//! its place and not by the coordinates of a texture. Glass of other vehicles has the plain drops of `shaders/windscreen/plain.wgsl`.

mod forces;
pub mod panes;
#[cfg(test)]
mod tests;
mod water;

use glam::{DMat3, DMat4, Mat3, Mat4, Vec3};
use rsz_model::{Model, SubmodelId};

use crate::effects::slots::{Slot, Uniform, uniform_buffer};
use crate::effects::{Effect, Look, Needs, Setup, Slots, Switches, Work};
use crate::gpu::Gpu;
use crate::material::{Features, MaterialDesc};
use crate::settings::{Quality, Settings};
use crate::shaders::Program;

use panes::MOST_PANES;
pub use panes::{Glass, Pane, Panes, is_glass, split_glass};
use water::Water;

/// What is on the glass of a cab.
#[derive(Clone, Debug, PartialEq)]
pub struct WindscreenSettings {
    /// Water runs and wipers wipe. Without it drops stand on the glass when it rains, and nothing more.
    pub water: bool,
    /// Drops at a time.
    pub drops: u32,
    /// Texels of the pictures on a metre of glass, if all panes find room.
    pub detail: f32,
    /// Width of these pictures, texels.
    pub picture: u32,
}

impl WindscreenSettings {
    /// Those of a level of quality.
    pub fn of(quality: Quality) -> Self {
        let (water, drops, detail, picture) = match quality {
            Quality::Low => (false, 8_192, 500.0, 1024),
            Quality::Medium => (true, 12_288, 600.0, 1024),
            Quality::High => (true, 24_576, 1000.0, 2048),
            Quality::Ultra => (true, 49_152, 1300.0, 3072),
        };
        Self {
            water,
            drops,
            detail,
            picture,
        }
    }

    /// Drops stand on the glass when it rains, and nothing more.
    pub fn nothing() -> Self {
        Self::of(Quality::Low)
    }

    /// With each number in the range the effects take.
    pub(crate) fn checked(self) -> Self {
        Self {
            drops: self.drops.clamp(1024, 131_072),
            detail: if self.detail.is_finite() {
                self.detail.clamp(100.0, 3000.0)
            } else {
                1000.0
            },
            picture: self.picture.clamp(512, 4096).next_multiple_of(64),
            ..self
        }
    }
}

impl Default for WindscreenSettings {
    fn default() -> Self {
        Self::of(Quality::default())
    }
}

/// The blade of a wiper: the line it touches the glass at, in the frame of the model of the cab, metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blade {
    /// One end.
    pub from: Vec3,
    /// The other end.
    pub to: Vec3,
}

impl Blade {
    /// The blade of a submodel, posed as `pose` says ([`Model::pose`]): the long axis of its box. `to_cab` goes from the frame of the
    /// model to that of the cab. `None` if there is nothing long in it.
    pub fn of(model: &Model, pose: &[Mat4], blade: SubmodelId, to_cab: &Mat4) -> Option<Self> {
        let vertices = model.get(blade)?.geometry()?.vertices();
        let bounds = rsz_model::Aabb::around(vertices.iter().map(|vertex| vertex.position))?;
        let (middle, size) = (bounds.centre(), bounds.size());
        let axis = size.max_position();
        let mut half = Vec3::ZERO;
        half[axis] = size[axis] * 0.5;
        let place = *to_cab * *pose.get(blade.index())?;
        let found = Self {
            from: place.transform_point3(middle - half),
            to: place.transform_point3(middle + half),
        };
        (found.from.is_finite() && found.to.is_finite() && found.from.distance(found.to) > 0.1)
            .then_some(found)
    }
}

/// The cab whose glass gets wet.
#[derive(Clone, Copy, Debug)]
pub struct WetCab<'a> {
    /// From the frame of the model of the cab, in which its panes are, to the world.
    pub transform: DMat4,
    /// Its glass. The same as long as it is the same cab.
    pub panes: &'a Panes,
    /// How fast it goes in the world, m/s.
    pub velocity: Vec3,
    /// Temperature of the air, degrees Celsius.
    pub temperature: f32,
    /// How much warmer than the air the glass is while the cab stands: about 3 in a heated cab, 0 in a cold one, 10 with the blower on.
    pub warmth: f32,
    /// Share of the rain and snow that is kept away: 1 in a tunnel or a hall.
    pub shelter: f32,
    /// How dirty glass gets where no wiper goes, 0 to 1.
    pub dirt: f32,
    /// How much frost there is when it is cold, 0 to 1.
    pub frost: f32,
    /// Breath on the inside of cold glass, 0 to 1.
    pub breath: f32,
    /// How far each wiper is along its way, 0 to 1, by the channels of [`Pane::mask`].
    pub wipers: [Option<f32>; 4],
    /// Up to four blades, always in the same order, for panes without a mask.
    pub blades: &'a [Blade],
}

impl<'a> WetCab<'a> {
    /// A clean cab which stands in mild air without wipers.
    pub fn new(transform: DMat4, panes: &'a Panes) -> Self {
        Self {
            transform,
            panes,
            velocity: Vec3::ZERO,
            temperature: 10.0,
            warmth: 3.0,
            shelter: 0.0,
            dirt: 0.0,
            frost: 0.0,
            breath: 0.0,
            wipers: [None; 4],
            blades: &[],
        }
    }

    /// The axes of the cab in the world.
    fn axes(&self) -> Option<Mat3> {
        let axes = DMat3::from_mat4(self.transform);
        let axes = [axes.x_axis, axes.y_axis, axes.z_axis].map(|axis| axis.try_normalize());
        let [Some(x), Some(y), Some(z)] = axes else {
            return None;
        };
        self.transform
            .is_finite()
            .then(|| DMat3::from_cols(x, y, z).as_mat3())
    }
}

/// What the application says about it in a frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct WindscreenInput<'a> {
    /// The cab the player sits in, or last sat in.
    pub cab: Option<WetCab<'a>>,
}

impl MaterialDesc {
    /// The same for a pane of glass no material was made for: rain, snow and dirt lie on it. Give it to the glass of the cab
    /// ([`is_glass`]), and to that of its body ([`split_glass`]), which is seen from outside.
    pub fn with_weather(mut self) -> Self {
        // the bodies of many vehicles have only the frames of their windows, so the glass of the cab is what is seen from outside too
        self.features = self.features | Features::WIPED | Features::TWO_SIDED;
        self.special.x = self.special.x.max(120.0);
        // all of it is drawn with the translucent things
        self.opacity = Some(0.0);
        self
    }
}

/// `PanePlace` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct PanePlace {
    centre_bent: [f32; 4],
    right_half: [f32; 4],
    up_half: [f32; 4],
    out: [f32; 4],
    corner: [f32; 4],
}

/// `GlassData` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct GlassData {
    rows: [[f32; 4]; 3],
    size: [f32; 4],
    more: [f32; 4],
    panes: [PanePlace; MOST_PANES],
}

/// Seconds the water of a cab is kept after the application stopped speaking of it.
const KEPT: f32 = 20.0;

/// The effects.
#[derive(Debug, Default)]
pub(crate) struct Windscreen {
    data: Option<wgpu::Buffer>,
    water: Option<Water>,
    /// Seconds since there was a cab.
    away: f32,
    shown: bool,
    /// Something is on the glass, and what is behind it is seen through that.
    sees_through: bool,
    /// The driver can't make the programs of the water.
    crashed: bool,
    /// What a test looks at.
    #[cfg(test)]
    watch: Option<std::sync::Arc<tests::Watch>>,
}

impl Windscreen {
    /// Whether the picture without the transparent things is read in this frame: that is what drops, frost and breath show.
    pub(crate) fn sees_through(&self) -> bool {
        self.sees_through
    }

    /// Whether the driver crashed on the water programs and they were left out.
    pub(crate) fn is_crashed(&self) -> bool {
        self.crashed
    }

    /// Allows the water programs to be tried again.
    pub(crate) fn retry(&mut self) {
        self.crashed = false;
    }
}

impl Effect for Windscreen {
    fn name(&self) -> &'static str {
        "windscreen"
    }

    fn needs(&self, gpu: &Gpu, settings: &Settings) -> Needs {
        if !settings.windscreen.water || !gpu.takes_effects() {
            return Needs::default();
        }
        Needs {
            // what is seen through the drops, and whether that is the cab itself
            depth: true,
            copy: settings.sharp_copies,
            copy_levels: true,
            switches: Switches::GLASS,
            ..Needs::default()
        }
    }

    fn set(&mut self, setup: &Setup<'_>) {
        if !setup.settings.windscreen.water || !setup.gpu.takes_effects() {
            *self = Self::default();
        } else if self.data.is_none() {
            self.data = Some(uniform_buffer::<GlassData>(setup.gpu, "glass"));
        }
    }

    fn on(&self, _: &Look<'_>) -> bool {
        self.data.is_some()
    }

    fn prepare(&mut self, work: &mut Work<'_, '_>) {
        let look = work.scene.look;
        let settings = &look.settings.windscreen;
        self.sees_through = false;
        let Some(buffer) = &self.data else { return };
        let cab = look
            .frame
            .windscreen
            .cab
            .as_ref()
            .filter(|cab| !cab.panes.is_empty());
        let Some((cab, axes)) = cab.and_then(|cab| Some((cab, cab.axes()?))) else {
            self.away += look.elapsed;
            if self.away > KEPT {
                self.water = None;
            }
            if std::mem::take(&mut self.shown) {
                let nothing: GlassData = bytemuck::Zeroable::zeroed();
                look.gpu
                    .queue
                    .write_buffer(buffer, 0, bytemuck::bytes_of(&nothing));
            }
            return;
        };
        self.away = 0.0;
        self.shown = true;
        if !self
            .water
            .as_ref()
            .is_some_and(|water| water.fits(cab.panes, settings))
        {
            self.water = None;
        }
        if self.water.is_none() && !self.crashed {
            // the original's driver crashed on just these programs, whenever a cab was loaded
            let key = || crate::guard::key("windscreen", "water");
            self.water = look
                .gpu
                .guarded(key, || Water::new(look.gpu, cab.panes, settings));
            self.crashed = self.water.is_none();
        }
        let Some(water) = &mut self.water else { return };
        water.step(work, cab, axes);
        #[cfg(test)]
        if let Some(watch) = &self.watch {
            watch.look(&water.drops, water.cover());
        }

        let origin = (cab.transform.w_axis.truncate() - look.camera.position).as_vec3();
        let row = |axis: Vec3| axis.extend(-axis.dot(origin)).to_array();
        let mut data: GlassData = bytemuck::Zeroable::zeroed();
        data.rows = [row(axes.x_axis), row(axes.y_axis), row(axes.z_axis)];
        let [width, height] = water.atlas.size.map(|side| side as f32);
        let panes = cab.panes.list();
        data.size = [
            width,
            height,
            water.atlas.scale,
            panes.len().min(MOST_PANES) as f32,
        ];
        let breath = if cab.breath.is_finite() {
            cab.breath.clamp(0.0, 1.0)
        } else {
            0.0
        };
        data.more = [
            breath,
            f32::from(u8::from(water.covered(cab))),
            water::how_far(look),
            water::PATTERN_SIDE as f32,
        ];
        self.sees_through = data.more[0] > 0.0 || data.more[1] > 0.0;
        for ((entry, pane), corner) in data.panes.iter_mut().zip(panes).zip(&water.atlas.corners) {
            *entry = PanePlace {
                centre_bent: pane.centre.extend(pane.bent).to_array(),
                right_half: pane.right.extend(pane.half.x).to_array(),
                up_half: pane.up.extend(pane.half.y).to_array(),
                out: pane.out.extend(0.0).to_array(),
                corner: [corner[0] as f32, corner[1] as f32, 0.0, 0.0],
            };
        }
        look.gpu.queue.write_buffer(buffer, 0, bytemuck::bytes_of(&data));
    }

    fn bind<'a>(&'a self, slots: &mut Slots<'a>) {
        if let Some(buffer) = &self.data {
            slots.uniform(Uniform::Windscreen, buffer);
        }
        if let Some(water) = &self.water {
            slots.picture(Slot::GlassMaps, &water.maps);
        }
    }
}

/// The programs of this effect.
pub(crate) const PROGRAMS: &[Program] = &[
    water::WATER,
    water::COVER,
    water::DROPS,
    water::PATTERN,
    water::BAKE,
];

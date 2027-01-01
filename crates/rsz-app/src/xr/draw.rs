// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/opengl46/opengl46renderer.cpp, vr/openvr_imp.cpp
//! The pictures of a headset: both eyes with the interface in the room, and the left one in the window.

use rsz_core::Pose;
use rsz_core::glam::Vec4;
use rsz_render::{EyeInput, Panel, Renderer, Stats, Target};
use rsz_xr::{Eye, EyeTargets, XrError};

use super::Worn;
use super::room::{SIZE, beam};
use crate::play::Play;
use crate::play::eyes::BothEyes;
use crate::ui::canvas::Canvas;
use crate::ui::paint::Painter;

/// The interface is drawn with these colours.
const SHEET: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// What is drawn here before it goes to the headset.
pub(super) struct Pictures {
    sheet: wgpu::TextureView,
    left: wgpu::TextureView,
    format: wgpu::TextureFormat,
    size: (u32, u32),
}

fn picture(
    renderer: &Renderer,
    label: &str,
    size: (u32, u32),
    format: wgpu::TextureFormat,
) -> wgpu::TextureView {
    let texture = renderer.gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size.0.max(1),
            height: size.1.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// What the eyes are shown.
pub enum View<'p> {
    /// The world.
    World(&'p mut Play),
    /// The world is drawn so that it gets ready, but nobody sees it yet.
    Behind(&'p mut Play),
    /// Nothing but the interface.
    Nothing,
}

/// What a picture is drawn with.
pub struct Brushes<'b> {
    /// For the world.
    pub renderer: &'b mut Renderer,
    /// For the interface.
    pub painter: &'b mut Painter,
    /// The interface, which was put together for a picture of [`SIZE`].
    pub canvas: &'b mut Canvas,
}

/// Both eyes were drawn.
#[derive(Clone, Copy, Debug)]
pub struct Drawn {
    /// What the renderer tells of the world, if it was drawn.
    pub stats: Option<Stats>,
}

impl Worn {
    /// Draws what the eyes see in the frame which was begun, and the left one into the window too. `None` if the headset takes no picture
    /// now: then the window has what it has without one.
    pub fn draw(
        &mut self,
        brushes: Brushes<'_>,
        view: View<'_>,
        window: Option<&Target<'_>>,
        seconds: f64,
    ) -> Result<Option<Drawn>, XrError> {
        let Some(frame) = self.frame.filter(|_| self.shows) else {
            return Ok(None);
        };
        let Some(targets) = self.headset.acquire_targets()? else {
            return Ok(None);
        };
        self.know_hidden();
        let Brushes {
            renderer,
            painter,
            canvas,
        } = brushes;
        self.fit(renderer, &targets);
        let Some(pictures) = &self.pictures else {
            return Ok(None);
        };

        let has_sheet = !canvas.quads.is_empty();
        if has_sheet {
            // the letters are written over what the last interface was drawn from
            renderer.settle();
            let sheet = Target {
                view: &pictures.sheet,
                format: SHEET,
                size: SIZE,
            };
            let gpu = renderer.gpu.clone();
            let nothing = Some(wgpu::Color::TRANSPARENT);
            if let Some(commands) = painter.draw(&gpu, canvas, &sheet, nothing) {
                renderer.hand_in(commands);
            }
        }
        let (seat, near, met) = match &view {
            View::World(play) | View::Behind(play) => (play.seat(), play.nearest(), play.picked_distance()),
            View::Nothing => (Pose::IDENTITY, Play::NEAREST.0, None),
        };
        let mut panels = Vec::with_capacity(3);
        if has_sheet {
            panels.push(Panel {
                corners: self.sheet().corners(&seat),
                picture: Some(&pictures.sheet),
                colour: Vec4::ONE,
            });
        }
        if let Some(ray) = &self.beam {
            let eye = seat.to_parent(frame.head.position);
            let (beam, count) = beam(&ray.in_world(&seat), self.to_sheet.or(met), eye);
            panels.extend_from_slice(&beam[..count]);
        }
        let inputs = [0, 1].map(|eye| EyeInput {
            hidden: &self.hidden[eye],
            panels: &panels,
        });
        let both = BothEyes {
            cameras: frame.eye_cameras(&seat, near),
            inputs,
            left: Target {
                view: &pictures.left,
                format: pictures.format,
                size: pictures.size,
            },
            right: targets.target(Eye::Right),
        };
        let is_seen = matches!(view, View::World(_));
        let stats = match view {
            View::World(play) | View::Behind(play) => Some(play.draw_eyes(renderer, &both, seconds)),
            View::Nothing => None,
        };
        if !is_seen {
            for (target, eye) in [(&both.left, 0), (&both.right, 1)] {
                renderer.show_panels(&both.cameras[eye], &both.inputs[eye], target);
            }
        }
        renderer.show_in(&pictures.left, pictures.size, &targets.target(Eye::Left));
        if let Some(window) = window {
            renderer.show_in(&pictures.left, pictures.size, window);
        }
        // the headset takes its pictures back when the frame ends, so all of it has to be with the card
        renderer.settle();
        Ok(Some(Drawn { stats }))
    }

    /// Shows the last picture of the left eye in another one.
    pub fn show_last(&self, renderer: &mut Renderer, target: &Target<'_>) {
        if let Some(pictures) = &self.pictures {
            renderer.show_in(&pictures.left, pictures.size, target);
        }
    }

    /// The size of the picture of an eye, pixels.
    pub fn eye_size(&self) -> Option<(u32, u32)> {
        self.pictures.as_ref().map(|pictures| pictures.size)
    }

    fn fit(&mut self, renderer: &Renderer, targets: &EyeTargets) {
        let (format, size) = (targets.format, targets.sizes[0]);
        let fits = |pictures: &Pictures| (pictures.format, pictures.size) == (format, size);
        if !self.pictures.as_ref().is_some_and(fits) {
            self.pictures = Some(Pictures {
                sheet: picture(renderer, "interface in the room", SIZE, SHEET),
                left: picture(renderer, "left eye", size, format),
                format,
                size,
            });
        }
    }

    /// The corners of the parts which are never seen. The runtime may find others at any time.
    fn know_hidden(&mut self) {
        for eye in Eye::BOTH {
            let corners = &mut self.hidden[eye.index()];
            corners.clear();
            if let Some(mesh) = self.headset.hidden_area_mesh(eye) {
                let found = mesh
                    .indices
                    .iter()
                    .map(|index| mesh.vertices.get(*index as usize));
                corners.extend(found.map_while(|corner| corner.copied()));
            }
        }
    }
}

// SPDX-License-Identifier: MPL-2.0
//! The way of the frames to the card, while the next one is prepared or not.

use super::{Renderer, Target};
use crate::camera::{Camera, View};
use crate::capture::{CaptureError, Offscreen};
use crate::eyes::EyeInput;

/// The frames given to the card before it is waited for: a window has two on their way.
const MOST_AHEAD: usize = 3;

impl Renderer {
    /// Whether the frames are given to the card on another thread while what follows them is prepared, or before [`Renderer::render`] ends.
    /// Whoever wants to read what was drawn, or gives the card something of their own which has to follow it, needs [`Renderer::settle`] then.
    pub fn set_overlap(&mut self, on: bool) {
        if on != self.finisher.is_to_overlap() {
            self.settle();
            self.finisher.overlap(on);
        }
    }

    /// What was drawn into a target.
    pub fn read(&mut self, target: &Offscreen) -> Result<rsz_texture::Image, CaptureError> {
        self.settle();
        target.read(&self.gpu)
    }

    /// Waits until all which was drawn has been given to the card, and shown if it was to be ([`Renderer::show`]).
    pub fn settle(&mut self) {
        self.join();
        if self.finisher.overlaps() {
            self.timers.sent(&self.gpu.queue);
        }
    }

    /// The same within a frame, whose times are not all there yet.
    pub(super) fn join(&mut self) {
        let given = self.finisher.wait();
        self.given.extend(given);
    }

    /// Gives the card commands of somebody else after all which was drawn.
    pub fn hand_in(&mut self, commands: wgpu::CommandEncoder) {
        let queue = self.gpu.queue.clone();
        self.finisher.after(move || {
            queue.submit([commands.finish()]);
        });
    }

    /// Shows a picture of the size `size` in another one, as large as it has to be to cover it: the left eye of a headset in the window.
    pub fn show_in(&mut self, from: &wgpu::TextureView, size: (u32, u32), target: &Target<'_>) {
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        self.eyes.show(&self.gpu, &mut encoder, (from, size), target);
        self.hand_in(encoder);
    }

    /// Draws nothing but what stands in the room before the eye of a headset, on black: the world isn't there yet.
    pub fn show_panels(&mut self, camera: &Camera, eye: &EyeInput<'_>, target: &Target<'_>) {
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("empty room"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..wgpu::RenderPassDescriptor::default()
        }));
        let camera = camera.checked();
        let size = (target.size.0.max(1), target.size.1.max(1));
        let view = View::new(&camera, camera.aspect_in(size), glam::Vec2::ZERO);
        let from = (camera.position, &view.steady_clip);
        self.eyes
            .panels(&self.gpu, &mut encoder, eye.panels, from, target);
        self.hand_in(encoder);
    }

    /// Shows the picture of a window after all which was drawn into it has gone to the card.
    pub fn show(&mut self, texture: wgpu::SurfaceTexture) {
        let queue = self.gpu.queue.clone();
        self.finisher.after(move || queue.present(texture));
    }

    /// Waits until the card has begun the last frame, so that the next one doesn't stand in a queue: whatever it is made of may be asked for
    /// that much later. The card never stands still for it, but the processor can't prepare the next frame while the last one is given away.
    pub fn catch_up(&mut self) {
        self.settle();
        self.wait_for(1);
    }

    /// Waits until the card has done all frames but the last few. A window does so by itself; pictures without one would be given to the
    /// card faster than it draws them, and what each brings to it stays in memory until then.
    pub(super) fn wait_for_card(&mut self) {
        self.wait_for(MOST_AHEAD - 1);
    }

    fn wait_for(&mut self, left: usize) {
        while self.given.len() > left {
            let wait = wgpu::PollType::Wait {
                submission_index: self.given.pop_front(),
                timeout: Some(std::time::Duration::from_secs(2)),
            };
            if let Err(error) = self.gpu.device.poll(wait) {
                // a lost card is found by who owns it
                tracing::debug!(%error, "the card doesn't get done");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use glam::{DVec3, Vec2};

    use crate::common::*;
    use crate::frame::{Frame, Instance, Lamp};
    use crate::gpu::Gpu;
    use crate::settings::{AntiAliasing, Settings};

    /// Things of many models and colours, behind each other and behind glass, with shadows. They move, so that every frame has other numbers.
    fn pictures(gpu: &Gpu, settings: Settings, overlap: bool, halves_from: usize) -> Vec<Picture> {
        let mut stage = Stage::on(gpu, (160, 120), settings);
        stage.renderer.halves_from = halves_from;
        let models: Vec<_> = (0..24_u8)
            .map(|number| {
                let glass = if number.is_multiple_of(4) { 120 } else { 255 };
                let half = Vec2::new(0.3 + 0.02 * f32::from(number), 0.5);
                stage.plate(half, [number * 10, 250 - number * 9, 90, glass])
            })
            .collect();
        stage.renderer.set_overlap(overlap);
        let lamp = Lamp::headlight(DVec3::new(0.0, 3.0, 0.0), glam::Vec3::Z, glam::Vec3::ONE, 60.0);
        let frame = |stage: &mut Stage, number: u32| {
            let instances: Vec<Instance> = (0..120_u32)
                .map(|place| {
                    let (column, row) = (f64::from(place % 12), f64::from(place / 12));
                    let along = f64::from(number) * 0.05;
                    let place_at = at(
                        column - 5.5 + along,
                        row * 0.7 - 3.0,
                        8.0 + row * 1.3 + column * 0.1,
                    );
                    thing(
                        u64::from(place),
                        models[place as usize * 7 % models.len()],
                        place_at,
                    )
                })
                .collect();
            stage.draw(&Frame {
                camera: north(),
                sky: noon(),
                instances: &instances,
                lamps: &[lamp],
                cut: number == 0,
                ..Frame::default()
            });
        };
        for number in 0..4 {
            frame(&mut stage, number);
        }
        let mut pictures = Vec::new();
        for number in 4..8 {
            // some follow each other at once, and only the last of them is looked at
            frame(&mut stage, number * 3);
            frame(&mut stage, number * 3 + 1);
            stage.renderer.settle();
            pictures.push(stage.read());
        }
        pictures
    }

    #[test]
    fn frames_which_overlap_or_come_in_halves_look_the_same() {
        let Some(gpu) = gpu() else { return };
        let plain = Settings {
            anti_aliasing: AntiAliasing::None,
            ..plain_settings()
        };
        let rich = Settings {
            anti_aliasing: AntiAliasing::Samples(4),
            surface_targets: true,
            picture: Settings::default().picture,
            ..plain_settings()
        };
        for settings in [plain, rich] {
            let whole = pictures(&gpu, settings.clone(), false, usize::MAX);
            assert!(whole[0].difference(&whole[3]) > 50, "the things move");
            for (overlap, halves_from) in [(true, usize::MAX), (false, 2), (true, 2)] {
                let others = pictures(&gpu, settings.clone(), overlap, halves_from);
                for (number, (one, other)) in whole.iter().zip(&others).enumerate() {
                    assert_eq!(one.difference(other), 0, "{number}, {overlap}, {halves_from}");
                }
            }
        }
    }
}

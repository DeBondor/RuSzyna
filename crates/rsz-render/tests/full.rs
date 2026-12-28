// SPDX-License-Identifier: MPL-2.0
//! A card with room for only a few of the textures there are, as a full one has. What wgpu itself says of a full card is tested in
//! `src/memory.rs`.

mod common;

use common::*;
use glam::Vec2;
use rsz_render::material::{MaterialDesc, Role};
use rsz_render::*;

const MB: u64 = 1 << 20;

/// Large textures come one after the other, and the settings allow for all of them.
#[test]
fn a_full_card_gets_fewer_textures_and_the_pictures_go_on() {
    // 18 of the textures with their smaller levels, or 2, which is less than is tried to be kept at least
    for room in [400 * MB, 60 * MB] {
        let options = GpuOptions {
            room: Some(room),
            ..GpuOptions::default()
        };
        let Ok(gpu) = Gpu::headless(&options) else { return };
        let settings = Settings {
            memory_budget: 64 << 30,
            ..plain_settings()
        };
        let mut stage = Stage::on(&gpu, (64, 64), settings);
        let side = 2048_u32;
        let (mut was_full, mut most) = (0, 0);
        for number in 0..30_u32 {
            let name = format!("large {number}");
            let texture = stage.renderer.resources.texture(&name, Role::Diffuse);
            let material = stage
                .renderer
                .resources
                .material(MaterialDesc::of_texture(texture));
            let model = stage.model(&name, plate(Vec2::splat(9.0)), material);
            let instances = [thing(1, model, at(0.0, 0.0, 10.0))];
            for _ in 0..80 {
                stage.draw(&Frame {
                    camera: north(),
                    sky: noon(),
                    instances: &instances,
                    ..Frame::default()
                });
                for request in stage.renderer.resources.take_requests() {
                    if let Wanted::Texture(id, _) = request.wanted {
                        let texels = (0..side * side).flat_map(|_| [30, 200, 30, 255]).collect();
                        let prepared = PreparedTexture::of_rgba(side, side, texels).expect("a texture");
                        stage.renderer.resources.supply_texture(id, prepared);
                    }
                }
                was_full += u32::from(stage.renderer.resources.take_full());
                let holdings = stage.renderer.resources.holdings();
                most = most.max(holdings.texture_bytes);
                if !holdings.busy && is_green(stage.read().middle()) {
                    break;
                }
            }
            let middle = stage.read().middle();
            assert!(
                is_green(middle),
                "room {room}: texture {number} isn't seen: {middle:?}"
            );
        }
        let limit = stage.renderer.resources.limit().map(|limit| limit / MB);
        println!(
            "room for {} MB: full {was_full} times, at most {} MB held, the limit {limit:?} MB",
            room / MB,
            most / MB
        );
        assert!(was_full > 0 && most <= room, "{was_full} times, {most} bytes");
        assert!(limit.is_some_and(|limit| limit < 400), "{limit:?}");
        assert!(was_full < 30, "it learns from it: {was_full} times");
    }
}

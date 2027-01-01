// SPDX-License-Identifier: MPL-2.0
//! Fireworks: src/fireworks.

mod common;

use common::*;
use glam::{DVec3, Vec2};
use rsz_render::fireworks::{Shell, ShellKind};
use rsz_render::*;

/// 300 m ahead, half a second after the burst.
fn shell(kind: ShellKind) -> Shell {
    Shell {
        origin: DVec3::new(0.0, -100.0, 300.0),
        seed: 7,
        kind,
        rise: 2.0,
        height: 100.0,
        radius: 60.0,
        age: 2.5,
    }
}

fn frame<'a>(shells: &'a [Shell]) -> Frame<'a> {
    Frame {
        camera: north(),
        sky: night(),
        cut: true,
        fireworks: shells,
        ..Frame::default()
    }
}

#[test]
fn a_shell_rises_bursts_and_burns_out() {
    let Some(mut stage) = Stage::new((320, 180), plain_settings()) else {
        return;
    };
    // before a wall behind it, as the stars twinkle
    let wall = stage.plate(Vec2::new(4000.0, 4000.0), [0, 0, 0, 255]);
    let walls = [thing(1, wall, at(0.0, 0.0, 600.0))];
    let dark = stage.shoot(&Frame {
        instances: &walls,
        ..frame(&[])
    });
    let mut at = |age: f32| {
        let shells = [Shell {
            age,
            ..shell(ShellKind::Peony)
        }];
        let picture = stage.shoot(&Frame {
            instances: &walls,
            ..frame(&shells)
        });
        picture.save(&format!("fireworks-{age}"));
        picture.changed(&dark, 8)
    };
    let (rising, burst, gone) = (at(1.0), at(2.5), at(6.5));
    println!("pixels changed: rising {rising}, burst {burst}, gone {gone}");
    assert!(rising > 0 && burst > 20 * rising, "{rising} {burst}");
    assert_eq!(gone, 0);
    // nothing of it stays once there is none
    let after = stage.shoot(&Frame {
        instances: &walls,
        ..frame(&[])
    });
    assert_eq!(after.changed(&dark, 1), 0);
}

#[test]
fn every_kind_bursts_in_its_own_way_and_behind_what_stands_before_it() {
    let Some(mut stage) = Stage::new((320, 180), plain_settings()) else {
        return;
    };
    let dark = stage.shoot(&frame(&[]));
    let kinds = [
        ShellKind::Peony,
        ShellKind::Chrysanthemum,
        ShellKind::Willow,
        ShellKind::Ring,
        ShellKind::Crackle,
        ShellKind::Palm,
    ];
    let pictures = kinds.map(|kind| {
        let picture = stage.shoot(&frame(&[shell(kind)]));
        picture.save(&format!("fireworks-{kind:?}"));
        assert!(picture.changed(&dark, 8) > 100, "{kind:?}");
        picture
    });
    for (number, one) in pictures.iter().enumerate() {
        for other in &pictures[number + 1..] {
            assert!(one.changed(other, 8) > 50);
        }
    }
    let wall = stage.plate(Vec2::new(200.0, 200.0), [0, 0, 0, 255]);
    let walls = [thing(1, wall, at(0.0, 0.0, 50.0))];
    let hidden = Frame {
        instances: &walls,
        ..frame(&[])
    };
    let wall = stage.shoot(&hidden);
    let shells = [shell(ShellKind::Peony)];
    let behind = stage.shoot(&Frame {
        fireworks: &shells,
        ..hidden
    });
    assert_eq!(behind.changed(&wall, 2), 0);
}

#[test]
#[ignore = "it measures and checks nothing; run it alone"]
fn what_they_cost() {
    let Some(mut stage) = Stage::new((1920, 1080), plain_settings()) else {
        return;
    };
    if !stage.renderer.measure(true) {
        println!("SKIPPED, the card has no clock");
        return;
    }
    // as many as there are at most, each at another moment
    let all: Vec<_> = (0..128)
        .map(|number| Shell {
            origin: DVec3::new(
                f64::from(number % 16) * 40.0 - 300.0,
                -60.0,
                300.0 + f64::from(number / 16) * 200.0,
            ),
            seed: number,
            age: (number as f32 * 0.37) % 8.0,
            ..shell(ShellKind::Peony)
        })
        .collect();
    for count in [0, 1, 20, 128, 0] {
        let shown = Frame {
            cut: false,
            ..frame(&all[..count])
        };
        let (mut sum, mut measured, mut last) = (0.0, 0, 0);
        for number in 0..180 {
            stage.draw(&shown);
            let _ = stage.renderer.gpu.device.poll(wgpu::PollType::Poll);
            let times = stage.renderer.times().filter(|times| times.frame > last);
            if let Some(times) = times {
                last = times.frame;
                // the first ones belong to what was drawn before
                if number > 60 {
                    (sum, measured) = (sum + times.whole, measured + 1);
                }
            }
        }
        println!(
            "{count} shells: {:.3} ms of the card",
            sum / measured.max(1) as f32
        );
    }
}

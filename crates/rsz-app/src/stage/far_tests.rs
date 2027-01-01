// SPDX-License-Identifier: MPL-2.0
use std::fmt::Write;
use std::time::{Duration, Instant};

use super::*;
use crate::content::files::mount;
use crate::content::{Watch, Wish};

/// A content with level ground of 12 by 12 squares of a kilometre, half of it of another material.
fn content(folder: &std::path::Path) -> Arc<Content> {
    let mut text = String::new();
    for x in 0..12 {
        let material = if x < 6 { "trawa" } else { "piasek" };
        for z in 0..12 {
            let [x0, z0, x1, z1] = [x - 6, z - 6, x - 5, z - 5].map(|side| side * 1000);
            let _ = writeln!(
                text,
                "node -1 0 none triangles {material}\n\
                 {x0} 5 {z0} 0 1 0 0 0 end {x0} 5 {z1} 0 1 0 0 1 end {x1} 5 {z0} 0 1 0 1 0 end\n\
                 {x1} 5 {z0} 0 1 0 1 0 end {x0} 5 {z1} 0 1 0 0 1 end {x1} 5 {z1} 0 1 0 1 1 endtri"
            );
        }
    }
    std::fs::create_dir_all(folder.join("scenery")).expect("a folder");
    std::fs::write(folder.join("scenery/pole_ter.scm"), text).expect("a file");
    std::fs::write(
        folder.join("scenery/pole.scn"),
        "FirstInit\ninclude pole_ter.scm end\n",
    )
    .expect("a file");
    read(folder)
}

/// Updates and makes until nothing is asked for any more.
fn settle(far: &mut Far, around: &Around<'_>) {
    let start = Instant::now();
    let mut calm = 0;
    while calm < 8 {
        assert!(start.elapsed().as_secs() < 60, "it never settles");
        let tasks = far.update(around, false);
        calm = if tasks.is_empty() && !far.is_coming() {
            calm + 1
        } else {
            0
        };
        for task in &tasks {
            let made = make(task, far.soil());
            far.put(made);
        }
        if tasks.is_empty() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// The middles of the parts which are drawn, and whether each lies under near ground.
fn shown(far: &Far) -> Vec<(DVec3, bool)> {
    let of_tile = |tile: &FarTile| {
        let (ground, shown, under) = (Arc::clone(&tile.ground), tile.shown, tile.under);
        let parts = ground.parts.iter().enumerate();
        parts
            .filter(|(number, _)| shown >> number & 1 == 1)
            .map(|(number, part)| (part.centre, under >> number & 1 == 1))
            .collect::<Vec<_>>()
    };
    far.tiles().iter().flat_map(of_tile).collect()
}

#[test]
fn it_goes_around_the_near_ground_and_comes_and_goes_with_the_wish() {
    let folder = tempfile::tempdir().expect("a folder");
    let content = content(folder.path());
    let own = tempfile::tempdir().expect("a folder of the player");
    let kept = UserDir::open(own.path(), &[]).expect("a folder of the player");
    // only who has a card can name materials
    let Ok(gpu) = rsz_render::Gpu::headless(&rsz_render::GpuOptions::default()) else {
        eprintln!("skipped: there is no graphics card");
        return;
    };
    let mut renderer = rsz_render::Renderer::new(&gpu, rsz_render::Settings::of(rsz_render::Quality::Low));
    let material = renderer
        .resources
        .material(rsz_render::material::MaterialDesc::default());
    let materials = vec![material; content.ground.surfaces.len()];
    let mut far = Far::default();
    let drawn =
        |reach: i32| move |plot: Plot| (-reach..reach).contains(&plot.0) && (-reach..reach).contains(&plot.1);
    let (near, nothing) = (drawn(3), drawn(0));
    let eye = DVec3::new(10.0, 50.0, 10.0);
    let around = Around {
        eye,
        reach: 3000.0,
        is_drawn: &near,
        has_heights: &|_| true,
    };
    far.want(false, &content, &materials, Some(&kept));
    assert!(!far.is_awake() && far.update(&around, false).is_empty());
    assert!(
        !own.path().join(FOLDER).exists(),
        "nobody wants it, nobody makes it"
    );

    far.want(true, &content, &materials, Some(&kept));
    assert!(far.is_awake() && far.is_coming());
    settle(&mut far, &around);
    let parts = shown(&far);
    let farthest = |part: &(DVec3, bool)| part.0.x.abs().max(part.0.z.abs());
    assert!(parts.iter().any(|part| farthest(part) > 5000.0), "up to the end");
    for part in &parts {
        // the squares of near ground begin at 0, and those at its edge have far ground under them
        let at = farthest(part);
        assert!(at > 2000.0, "{at}: well inside of the near ground there is none");
        assert_eq!(part.1, at < 3000.0, "{at}");
    }
    assert!(parts.iter().any(|part| part.1));

    // near ground which isn't drawn yet has far ground in its place
    let bare = Around {
        is_drawn: &nothing,
        ..around
    };
    settle(&mut far, &bare);
    let parts = shown(&far);
    assert!(parts.iter().any(|part| farthest(part) < 1000.0));
    assert!(parts.iter().all(|part| !part.1), "nothing lies over it");

    // standing still gives nothing to do
    let versions: Vec<_> = far.tiles().iter().map(|tile| (tile.id, tile.version)).collect();
    for _ in 0..20 {
        assert!(far.update(&bare, false).is_empty());
    }
    assert_eq!(
        versions,
        far.tiles()
            .iter()
            .map(|tile| (tile.id, tile.version))
            .collect::<Vec<_>>()
    );

    far.want(false, &content, &materials, Some(&kept));
    assert!(!far.is_awake() && far.tiles().is_empty());
}

#[test]
fn without_a_folder_or_without_terrain_there_is_none() {
    let folder = tempfile::tempdir().expect("a folder");
    let whole = content(folder.path());
    let mut far = Far::default();
    far.want(true, &whole, &[], None);
    assert!(!far.is_awake() && !far.is_coming());

    std::fs::write(folder.path().join("scenery/pole_ter.scm"), "").expect("a file");
    let empty = read(folder.path());
    let own = tempfile::tempdir().expect("a folder of the player");
    let kept = UserDir::open(own.path(), &[]).expect("a folder of the player");
    let mut far = Far::default();
    far.want(true, &empty, &[], Some(&kept));
    let around = Around {
        eye: DVec3::ZERO,
        reach: 3000.0,
        is_drawn: &|_| false,
        has_heights: &|_| true,
    };
    let start = Instant::now();
    while far.is_coming() {
        assert!(start.elapsed().as_secs() < 60, "it never ends");
        far.update(&around, false);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!far.is_awake() && far.tiles().is_empty());
}

fn read(folder: &std::path::Path) -> Arc<Content> {
    let files = mount(folder, None, None, false).expect("its files");
    let wish = Wish {
        scenery: "pole.scn".into(),
        ..Wish::default()
    };
    Arc::new(Content::load(files, &wish, &Watch::default()).expect("it can be read"))
}

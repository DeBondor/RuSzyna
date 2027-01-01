// SPDX-License-Identifier: MPL-2.0
//! Generated trees in a small scenery made here: those it names, and those in the place of its old flat ones. The pictures need a graphics
//! card; without one that test passes with a word.

use std::path::Path;
use std::time::{Duration, Instant};

use rsz_app::camera::Bookmark;
use rsz_app::content::files::mount;
use rsz_app::content::footing::scenery_model;
use rsz_app::content::models::solid_triangles;
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::game::{Begin, Game, Progress, Setup};
use rsz_app::world::running::RunningMaker;
use rsz_core::glam::DVec3;
use rsz_input::InputConfig;
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{Quality, Settings};
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};
use rsz_scenery::Item;
use rsz_texture::Image;
use rsz_trees::{TreeOptions, classic_placement};
use rsz_vfs::UserDir;

const SCENERY: &str = "gaj.scn";
const OAK: &str = "treegenx/dab_szypulkowy_h12_o_v1";

/// A meadow with an oak the scenery names, a post, two old flat trees and a dead trunk, which is none.
fn meadow(folder: &Path) {
    let scenery = folder.join("scenery");
    std::fs::create_dir_all(scenery.join("tree")).expect("a folder");
    std::fs::create_dir_all(folder.join("textures/l61_plants")).expect("a folder");
    let ground = "node -1 0 ground triangles material ambient: 200 200 200 diffuse: 200 200 200 specular: 0 0 0 \
        endmaterial none\n\
        -300 0 -300 0 1 0 0 0 end -300 0 300 0 1 0 0 1 end 300 0 -300 0 1 0 1 0 end\n\
        300 0 -300 0 1 0 1 0 end -300 0 300 0 1 0 0 1 end 300 0 300 0 1 0 1 1 endtri\n";
    let text = format!(
        "camera 0 1.7 -40 0 0 0 0 endcamera\nFirstInit\n{ground}\
         node -1 0 oak model -12 0 0 30 {OAK} none endmodel\n\
         include tree.inc l61_plants/brzoza01 0 0 0.0 15 10 4 end\n\
         node -1 0 post model 3 0 0 0 bits/post none endmodel\n\
         include;TreeSmall.inc;l61_plants\\brzoza01;12;0;0.0;90;8;3;end\n\
         include tree.inc l61_plants/pien_suchy 24 0 0 0 6 2 end\n"
    );
    std::fs::write(scenery.join(SCENERY), text).expect("a file");
    let flat = "origin (p2) (p3) (p4)\nrotate 0 (p5) 0\n\
        node -1 0 none triangles material ambient: 255 255 255 diffuse: 255 255 255 specular: 0 0 0 \
        endmaterial (p1)\n\
        (p7) (p6) 0 0 0 -1 0 1 end (p7) 0 0 0 0 -1 0 0 end -(p7) (p6) 0 0 0 -1 1 1 end\n\
        -(p7) 0 0 0 0 -1 1 0 end -(p7) (p6) 0 0 0 -1 1 1 end (p7) 0 0 0 0 -1 0 0 endtri\n\
        rotate 0 0 0\nendorigin\n";
    for name in ["tree.inc", "treesmall.inc"] {
        std::fs::write(scenery.join(name), flat).expect("a file");
    }
}

fn load(folder: &Path, kept: Option<&UserDir>, trees: TreeOptions) -> Content {
    let files = mount(folder, None, None, false).expect("its files");
    let wish = Wish {
        scenery: SCENERY.into(),
        time: Some((12, 0)),
        kept: kept.cloned(),
        ..Wish::default()
    };
    Content::load_with(files, &wish, &trees, &Watch::default()).expect("it can be read")
}

fn options(classic: bool) -> TreeOptions {
    TreeOptions {
        share: 0.3,
        season: Some(rsz_trees::Season::Summer),
        classic,
        ..TreeOptions::default()
    }
}

fn paths(content: &Content) -> Vec<Option<&str>> {
    content
        .places
        .models
        .iter()
        .map(|model| model.path.as_deref())
        .collect()
}

#[test]
fn a_scenery_gets_the_trees_it_names_and_those_for_flat_ones_when_asked() {
    let folder = tempfile::tempdir().expect("a folder");
    meadow(folder.path());
    let own = tempfile::tempdir().expect("a folder of the player");
    let kept = UserDir::open(own.path(), &[folder.path()]).expect("a folder of the player");

    let plain = load(folder.path(), Some(&kept), options(false));
    assert_eq!(paths(&plain), [Some(OAK), None], "the post isn't there");
    assert_eq!(plain.places.missing, ["bits/post"]);
    let triangles = plain.ground.triangles();

    for round in ["made", "from the cache"] {
        let with = load(folder.path(), Some(&kept), options(true));
        let paths = paths(&with);
        assert_eq!(paths.len(), 4, "{round}");
        // the numbers of what the scenery has itself stay, for events and other players go by them
        assert_eq!(paths[..2], [Some(OAK), None], "{round}");
        let parameters = ["l61_plants/brzoza01", "0", "0", "0.0", "15", "10"].map(str::to_owned);
        let (placed, turn) =
            classic_placement("tree.inc", &parameters, &Default::default()).expect("a birch");
        assert_eq!(paths[2], Some(placed.model.model().as_str()), "{round}");
        let transform = with.places.models[2].transform;
        let ahead = transform.transform_vector3(DVec3::Z);
        let turned = ahead.x.atan2(ahead.z).to_degrees().rem_euclid(360.0);
        assert!((turned - f64::from(turn)).abs() < 0.1, "{turned} {turn}");
        assert!((transform.y_axis.length() - f64::from(placed.scale.y)).abs() < 1e-3);
        assert_eq!(with.places.models[3].farthest, 300.0, "a small one");
        assert_eq!(
            with.places.models[3].transform.w_axis.truncate(),
            DVec3::new(12.0, 0.0, 0.0)
        );
        // two flat trees have gone, the dead trunk stays
        assert_eq!(triangles - with.ground.triangles(), 4, "{round}");
        let named = |entry: &rsz_scenery::Entry| matches!(&entry.item, Item::Model(_));
        assert_eq!(with.entries.iter().filter(|entry| named(entry)).count(), 2);
        assert!(
            with.places.models[0].reach > 6.0,
            "{}",
            with.places.models[0].reach
        );

        let oak = scenery_model(&with, OAK, "textures/").expect("an oak");
        let looks = oak.grown.as_ref().expect("it is a generated one");
        assert!(looks.values().all(|look| look.wind && !look.translucent));
        let solid = solid_triangles(&oak, &with.materials, None);
        assert!((4..200).contains(&solid.len()), "a trunk: {}", solid.len());
        let wide = solid
            .iter()
            .flat_map(|(corners, _)| corners)
            .map(|corner| corner.x.abs());
        assert!(wide.fold(0.0, f32::max) < 1.0, "without the branches");
    }
    let season = std::fs::read_dir(own.path().join("trees/treegenx")).expect("the trees are kept");
    assert_eq!(season.count(), 1, "one time of the year");
    assert!(!folder.path().join("models").exists(), "nothing goes to the game");
}

/// `tree.t3d` and `tree_small.t3d` with the picture of a tree, and beside them what has to stay: grass on the same model, one with a name, and
/// another model with such a picture.
#[test]
fn flat_trees_placed_as_models_are_grown_when_asked() {
    let folder = tempfile::tempdir().expect("a folder");
    meadow(folder.path());
    let text = "FirstInit\n\
        node -1 0 none model 5 0 7 20 tree.t3d l61_plants/drzewo1024a endmodel\n\
        node 400 0 none model 9 0 7 0 tree_small.t3d l61_plants/drzewo1024o endmodel\n\
        node -1 0 none model 15 0 7 0 tree.t3d plants/trava3 endmodel\n\
        node -1 0 asked model 20 0 7 0 tree.t3d l61_plants/drzewo1024a endmodel\n\
        node -1 0 none model 25 0 7 0 dom.t3d l61_plants/drzewo1024a endmodel\n";
    std::fs::write(folder.path().join("scenery").join(SCENERY), text).expect("a file");
    let plain = load(folder.path(), None, options(true));
    assert_eq!(
        paths(&plain),
        [None; 5],
        "the flat trees of includes alone are another setting"
    );
    let wanted = TreeOptions {
        classic_models: true,
        ..options(false)
    };
    let with = load(folder.path(), None, wanted);
    let found = paths(&with);
    assert!(
        found[0].is_some_and(|path| path.contains("brzoza_brodawkowata")),
        "{found:?}"
    );
    assert!(
        found[1].is_some_and(|path| path.contains("swierk_pospolity")),
        "{found:?}"
    );
    assert_eq!(found[2..], [None; 3]);
    assert_eq!(
        with.entries, plain.entries,
        "what the scenery says stays as it is"
    );
    let tree = &with.places.models[1];
    assert_eq!(
        (tree.farthest, tree.transform.w_axis.truncate()),
        (400.0, DVec3::new(9.0, 0.0, 7.0))
    );
}

struct Seat {
    gpu: Gpu,
    game: Game,
    target: Offscreen,
}

fn sit(folder: &Path, home: &Path, change: impl Fn(&mut Settings)) -> Option<Seat> {
    let gpu = Gpu::headless(&GpuOptions::default())
        .inspect_err(|error| eprintln!("nothing is drawn: {error}"))
        .ok()?;
    let mut settings = Settings::default();
    settings.graphics.quality = Quality::Low;
    change(&mut settings);
    let setup = Setup {
        settings,
        settings_dir: None,
        lent: Vec::new(),
        keys: InputConfig::default(),
        safe_mode: SafeMode::Off,
        cache: None,
        pictures: None,
        system_language: Some("en_GB".into()),
        sound: false,
        threaded: false,
    };
    let root = folder.to_owned();
    let begin = Begin {
        files: Box::new(move || mount(&root, None, None, false)),
        wish: Wish {
            scenery: SCENERY.into(),
            time: Some((12, 0)),
            date: Some(rsz_weather::Date {
                year: 2026,
                month: 6,
                day: 21,
            }),
            weather: Some(rsz_weather::Choice::Preset(Some(rsz_weather::Kind::Fair))),
            kept: Some(UserDir::open(home, &[folder]).expect("a folder of the player")),
            ..Wish::default()
        },
        maker: Box::new(RunningMaker {
            on_foot: true,
            ..RunningMaker::default()
        }),
        live_weather: false,
    };
    let mut game = Game::new(&gpu, setup, begin).expect("a game");
    let target = Offscreen::new(&gpu, 640, 360);
    let start = Instant::now();
    while game.progress() == Some(Progress::Loading) {
        game.frame(&target.target(), 1.0 / 60.0, &[]);
        std::thread::sleep(Duration::from_millis(2));
        assert!(start.elapsed().as_secs() < 120, "the loading never ends");
    }
    assert_eq!(game.progress(), Some(Progress::Playing), "{:?}", game.fault());
    Some(Seat { gpu, game, target })
}

impl Seat {
    /// From the south, with the oak on one side and the two birches on the other, once all of it is there.
    fn picture(&mut self, name: &str) -> Image {
        let play = self.game.play().expect("it is played");
        play.look_from(Bookmark {
            position: DVec3::new(0.0, 5.0, -26.0),
            yaw: 0.0,
            pitch: 0.0,
        });
        let mut calm = 0;
        for _ in 0..4000 {
            self.game.frame(&self.target.target(), 1.0 / 60.0, &[]);
            let waiting = self.game.play().expect("it is played").stage.progress().1;
            let busy = self.game.renderer().resources.holdings().busy;
            calm = if waiting == 0 && !busy { calm + 1 } else { 0 };
            if calm > 8 {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        self.game.picture_into(&self.target, false);
        let image = self.target.read(&self.gpu).expect("the picture");
        if let Some(folder) = std::env::var_os("RSZ_APP_PICTURES") {
            let file = Path::new(&folder).join(format!("trees-{name}.png"));
            std::fs::write(file, image.to_png().expect("a png")).expect("a file");
        }
        image
    }
}

/// How many pixels of a part of the picture are of leaves: more green than anything else. The parts are shares of the width.
fn green(image: &Image, from: f32, to: f32) -> usize {
    let (width, texels) = (image.width as usize, image.rgba.as_chunks::<4>().0);
    let columns = (from * width as f32) as usize..(to * width as f32) as usize;
    let is_leaf = |[r, g, b, _]: &[u8; 4]| i32::from(*g) > i32::from(*b) + 12 && g > r;
    let inside = texels
        .iter()
        .enumerate()
        .filter(|(at, _)| columns.contains(&(at % width)));
    inside.filter(|(_, texel)| is_leaf(texel)).count()
}

#[test]
fn the_game_draws_them_and_replaces_flat_ones_only_when_the_player_wants_it() {
    let folder = tempfile::tempdir().expect("a folder");
    meadow(folder.path());
    let home = tempfile::tempdir().expect("a folder of the player");
    let shot = |name: &str, change: &dyn Fn(&mut Settings)| {
        let mut seat = sit(folder.path(), home.path(), change)?;
        Some(seat.picture(name))
    };
    let Some(plain) = shot("plain", &|_| {}) else {
        return;
    };
    let with = shot("for-flat", &|settings| settings.graphics.trees_for_flat = true).expect("a card");
    let bare = shot("winter", &|settings| {
        settings.graphics.tree_season = rsz_launcher_core::settings::TreeSeason::Winter;
    })
    .expect("a card");
    // +x is on the left when one looks along +z
    let sides = [&plain, &with, &bare].map(|image| [green(image, 0.0, 0.55), green(image, 0.55, 1.0)]);
    println!("green pixels on the side of the birches and on that of the oak: {sides:?}");
    let [plain, with, bare] = sides;
    assert!(plain[1] > 1500, "the oak: {plain:?}");
    assert!(plain[0] < 50 && with[0] > 1000, "the birches: {plain:?} {with:?}");
    assert!(with[1].abs_diff(plain[1]) < plain[1] / 5, "the oak is as it was");
    assert!(bare[1] < plain[1] / 3, "in winter it has few leaves: {bare:?}");
}

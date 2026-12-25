// SPDX-License-Identifier: MPL-2.0
//! Pictures without a window, from places given on the command line. Every frame is a sixtieth of a second, so the pictures come out
//! the same each time.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use rsz_core::glam::{DVec3, Vec2};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::text::Message;
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};

use crate::camera::Bookmark;
use crate::game::{Event, Game, Progress};
use crate::screens::Menu;
use crate::settings::wishes::Wishes;
use crate::shell::args::{Args, CameraArg, InputArg, ScreenArg, Size};
use crate::shell::guard::CardGuard;
use crate::shell::start;
use crate::text::{plain, say};

const FRAME: f64 = 1.0 / 60.0;
/// A loading which takes longer than this is given up, seconds.
const LONGEST: f64 = 900.0;
/// Frames drawn at most while the surroundings of a camera come.
const MOST_FRAMES: u32 = 4000;

/// The file for the picture of a camera.
fn file_for(path: &Path, number: usize, count: usize) -> PathBuf {
    if count <= 1 {
        return path.to_owned();
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let ending = path.extension().unwrap_or("png".as_ref()).to_string_lossy();
    path.with_file_name(format!("{stem}-{}.{ending}", number + 1))
}

fn save(gpu: &Gpu, target: &Offscreen, path: &Path) -> Result<(), Message> {
    let image = target.read(gpu).map_err(|error| plain(error.to_string()))?;
    let png = image.to_png().map_err(|error| plain(error.to_string()))?;
    std::fs::write(path, png).map_err(|error| plain(format!("{}: {error}", path.display())))?;
    println!("{}", path.display());
    Ok(())
}

/// Draws the pictures.
pub fn run(args: &Args, folders: Option<&Folders>) -> Result<(), Message> {
    let frames = args.headless_frames.unwrap_or(1).clamp(1, 100_000);
    let path = args.screenshot.clone().ok_or_else(|| plain("--screenshot"))?;
    let logs = folders.and_then(|folders| folders.logs().ok());
    let guard = CardGuard::new(logs, start::BUILD);
    let options = GpuOptions {
        guard: Some(Arc::clone(&guard) as Arc<dyn rsz_render::DriverGuard>),
        ..GpuOptions::default()
    };
    let gpu = Gpu::headless(&options).map_err(|error| plain(error.to_string()))?;
    guard.bind(&gpu);
    println!("{}", gpu.name());
    let mut setup = start::setup(&args.game, folders);
    (setup.sound, setup.threaded, setup.settings_dir) = (false, false, None);
    for (id, value) in [
        ("graphics.quality", &args.quality),
        ("general.language", &args.language),
    ] {
        if let Some(value) = value {
            let set = setup.settings.set(id, &value.as_str().into());
            set.map_err(|failure| failure.message)?;
        }
    }
    for set in &args.set {
        // some are asked for as the scenery is read; those this doesn't know are of a part of the game and are set in it later
        let _ = setup.settings.set(&set.id, &set.value);
    }
    let begun = Instant::now();
    let begin = start::begin(&args.game, folders, &setup.settings)?;
    let mut game = Game::new(&gpu, setup, begin)?;
    game.set_guard(guard);
    for set in args.set.iter().filter(|set| Wishes::has(&set.id)) {
        game.set_entry(&set.id, &set.value);
    }
    game.set_ways(start::ways(&args.game, folders));
    if args.programs
        && let Some(folders) = folders
    {
        game.let_programs_in(folders.settings.clone());
    }
    if let Some(Size(x, y)) = args.pointer {
        game.event(Event::Pointer(Vec2::new(x as f32, y as f32)));
    }
    let target = Offscreen::new(&gpu, args.size.0, args.size.1);
    let shows = args.interface || args.screen.is_some();
    while game.progress() == Some(Progress::Loading) {
        game.frame(&target.target(), FRAME, &[]);
        if args.screen == Some(ScreenArg::Loading) && begun.elapsed().as_secs_f64() > args.advance {
            return save(&gpu, &target, &path);
        }
        if begun.elapsed().as_secs_f64() > LONGEST {
            return Err(plain("the loading takes too long"));
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    if game.progress().is_none() {
        return Err(game.fault().cloned().unwrap_or_else(|| say("fault.broken")));
    }
    println!("loaded in {:.2} s", begun.elapsed().as_secs_f64());
    if let Some(play) = game.play() {
        for (stage, seconds) in &play.stage.content().report.seconds {
            println!("  {stage:?}: {seconds:.2} s");
        }
        if let Some(view) = args.view {
            play.camera.set_view(view.into());
        }
    }
    for setting in &args.set {
        game.set_entry(&setting.id, &setting.value);
    }
    // the drive is recorded as one with a window is, and what is shown is asked for before the time passes
    game.frame(&target.target(), FRAME, &[]);
    if args.autopilot
        && let Some(play) = game.play()
    {
        let enable = rsz_input::Command::AiDriverEnable;
        for phase in [rsz_input::Phase::Press, rsz_input::Phase::Release] {
            play.act(crate::world::Act::Input(rsz_input::InputEvent::new(
                enable, phase,
            )));
        }
    }
    if args.torch {
        game.event(Event::Key(rsz_input::Key::F, true));
        game.event(Event::Key(rsz_input::Key::F, false));
    }
    if let Some(CameraArg(place)) = args.stand
        && let Some(play) = game.play()
    {
        play.go_to(place.position, place.yaw);
    }
    let mut left = args.advance.clamp(0.0, 36_000.0);
    while left > 0.0 {
        let mut shared = false;
        if let Some(play) = game.play() {
            play.pass(left.min(0.2));
            shared = play.scene().session.is_some();
        }
        if shared {
            // the others go by the clock on the wall
            std::thread::sleep(std::time::Duration::from_secs_f64(left.min(0.2)));
        }
        left -= 0.2;
    }
    if let Some(menu) = args.screen.and_then(ScreenArg::menu) {
        game.open(menu);
        wait_for_map(&mut game, &target, menu);
    }
    for input in &args.input {
        give(&mut game, &target, input);
    }
    game.renderer().measure(true);
    let count = args.camera.len().max(1);
    for number in 0..count {
        if let Some(camera) = args.camera.get(number)
            && let Some(play) = game.play()
        {
            play.look_from(camera.0);
        }
        settle(&mut game, &target);
        if let Some(play) = game.play() {
            let place = play.shot().position;
            println!("  from {:.1},{:.1},{:.1}", place.x, place.y, place.z);
            let weather = &play.scene().weather;
            println!(
                "  {:.2} h, clouds {:.2}, rain {:.2}, snow {:.2} and {:.2} m, wet {:.2}, {:.0} degrees, sight {:.0} m",
                weather.seconds / 3600.0,
                weather.overcast,
                weather.rain,
                weather.snow,
                weather.snow_depth,
                weather.wetness,
                weather.temperature,
                weather.visibility
            );
        }
        let (mut times, mut pictures) = (Vec::new(), Vec::new());
        let mut card = CardTimes::default();
        let from = game.play().map(|play| play.camera.here());
        for number in 0..frames {
            if let Some(from) = from.filter(|_| args.fly != 0.0) {
                fly(&mut game, from, args.fly * FRAME * f64::from(number));
            }
            let start = Instant::now();
            game.frame(&target.target(), FRAME, &[]);
            times.push(start.elapsed().as_secs_f64() * 1000.0);
            // in a window the world is stepped on a thread of its own
            let (stage, drawing) = game.play().map_or((0.0, 0.0), |play| play.costs());
            pictures.push((stage + drawing) * 1000.0);
            card.add(game.renderer().times());
            if args.fly != 0.0 {
                // the threads which bring what comes nearer have as long as they have in a window
                let left = FRAME - start.elapsed().as_secs_f64();
                std::thread::sleep(std::time::Duration::from_secs_f64(left.max(0.0)));
            }
        }
        // the last frame comes again, with the interface or without it
        game.picture_into(&target, shows);
        save(&gpu, &target, &file_for(&path, number, count))?;
        tell(&mut game, &mut times, &mut card);
        let worst = pictures.iter().copied().fold(0.0, f64::max);
        let long = pictures.iter().filter(|time| **time > 25.0).count();
        println!(
            "  without the steps of the world a picture took {worst:.1} ms at most, {long} more than 25 ms"
        );
    }
    Ok(())
}

/// Does what a player would.
fn give(game: &mut Game, target: &Offscreen, input: &InputArg) {
    let frame = |game: &mut Game| game.frame(&target.target(), FRAME, &[]);
    match input {
        InputArg::Key(key) => {
            for pressed in [true, false] {
                game.event(Event::Key(*key, pressed));
                frame(game);
            }
        }
        InputArg::Click(x, y) => {
            game.event(Event::Pointer(Vec2::new(*x, *y)));
            for pressed in [true, false] {
                game.event(Event::Key(rsz_input::Key::MouseLeft, pressed));
                frame(game);
            }
        }
        InputArg::Wheel(notches) => game.event(Event::Wheel(*notches)),
        InputArg::Look(x, y) => game.event(Event::Mouse(*x, *y)),
        InputArg::Type(text) => game.event(Event::Text(text.clone())),
        InputArg::Wait(seconds) => {
            for _ in 0..(seconds / FRAME) as u32 {
                frame(game);
            }
        }
    }
    // what a window opened is worked out and drawn
    for _ in 0..15 {
        frame(game);
    }
}

/// The map is made on a thread of its own.
fn wait_for_map(game: &mut Game, target: &Offscreen, menu: Menu) {
    let begun = Instant::now();
    while menu == Menu::Map && begun.elapsed().as_secs_f64() < 60.0 {
        game.frame(&target.target(), FRAME, &[]);
        if game.play().is_some_and(|play| play.scene().facts.map.is_some()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Draws until everything the camera sees is there.
fn settle(game: &mut Game, target: &Offscreen) {
    let mut calm = 0;
    for _ in 0..MOST_FRAMES {
        game.frame(&target.target(), FRAME, &[]);
        let waiting = game.play().map_or(0, |play| play.stage.progress().1);
        let busy = game.renderer().resources.holdings().busy || game.stats().uploaded > 0;
        calm = if waiting == 0 && !busy { calm + 1 } else { 0 };
        if calm > 12 {
            return;
        }
        if waiting > 0 {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    println!("the surroundings weren't there in time");
}

/// Puts the camera so far ahead of a place, metres.
fn fly(game: &mut Game, from: Bookmark, way: f64) {
    if let Some(play) = game.play() {
        let ahead = DVec3::new(from.yaw.sin(), 0.0, from.yaw.cos());
        let position = from.position + ahead * way;
        play.camera.go_to(Bookmark { position, ..from });
    }
}

fn tell(game: &mut Game, times: &mut [f64], card: &mut CardTimes) {
    times.sort_by(f64::total_cmp);
    let late = times.iter().filter(|time| **time > FRAME * 1000.0).count();
    if late > 0 {
        println!(
            "  {late} of {} frames took longer than a sixtieth of a second",
            times.len()
        );
    }
    let median = times.get(times.len() / 2).copied().unwrap_or_default();
    let worst = times.last().copied().unwrap_or_default();
    let holdings = game.renderer().resources.holdings();
    let (card, passes) = card.medians();
    let counts = game.stats().counts;
    let (stage, drawing) = game.play().map_or((0.0, 0.0), |play| play.costs());
    println!(
        "  processor {median:.1} ms (worst {worst:.1}; stage {:.1}, drawing {:.1}), card {card:.1} ms, {} things, {} draws, {:.1} M triangles, {} MB on the card",
        stage * 1000.0,
        drawing * 1000.0,
        counts.seen,
        counts.draws,
        counts.triangles as f64 / 1e6,
        (holdings.texture_bytes + holdings.model_bytes) >> 20
    );
    let passes: Vec<String> = passes
        .iter()
        .filter(|(_, time)| *time >= 0.02)
        .map(|(name, time)| format!("{name} {time:.2}"))
        .collect();
    println!("  passes: {}", passes.join(", "));
}

/// The times of the card in the frames of a camera.
#[derive(Default)]
struct CardTimes {
    whole: Vec<f32>,
    passes: std::collections::BTreeMap<&'static str, Vec<f32>>,
}

impl CardTimes {
    fn add(&mut self, times: Option<&rsz_render::Times>) {
        let Some(times) = times else { return };
        self.whole.push(times.whole);
        for pass in &times.passes {
            self.passes.entry(pass.name).or_default().push(pass.milliseconds);
        }
    }

    /// The middle one of the whole frames, and of each pass, the longest first.
    fn medians(&mut self) -> (f32, Vec<(&'static str, f32)>) {
        let count = self.whole.len();
        let middle = |times: &mut Vec<f32>| {
            // a pass which isn't in every frame took no time in the others
            times.resize(times.len().max(count), 0.0);
            times.sort_by(f32::total_cmp);
            times.get(times.len() / 2).copied().unwrap_or_default()
        };
        let whole = middle(&mut self.whole);
        let mut passes: Vec<_> = self
            .passes
            .iter_mut()
            .map(|(name, times)| (*name, middle(times)))
            .collect();
        passes.sort_by(|a, b| b.1.total_cmp(&a.1));
        (whole, passes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_camera_has_a_file_of_its_own() {
        let path = Path::new("out/walk.png");
        assert_eq!(file_for(path, 0, 1), path);
        assert_eq!(file_for(path, 1, 3), Path::new("out/walk-2.png"));
        assert_eq!(file_for(Path::new("walk"), 0, 2), Path::new("walk-1.png"));
    }
}

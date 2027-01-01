// SPDX-License-Identifier: MPL-2.0
//! Pictures without a window, from places given on the command line. Every frame is a sixtieth of a second, or what `--frame-rate` says, so
//! the pictures come out the same each time.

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
use crate::shell::card_times::CardTimes;
use crate::shell::guard::CardGuard;
use crate::shell::part_times::{PartTimes, Spread};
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

fn save(game: &mut Game, target: &Offscreen, path: &Path) -> Result<(), Message> {
    let image = game.renderer().read(target);
    let image = image.map_err(|error| plain(error.to_string()))?;
    let png = image.to_png().map_err(|error| plain(error.to_string()))?;
    std::fs::write(path, png).map_err(|error| plain(format!("{}: {error}", path.display())))?;
    println!("{}", path.display());
    Ok(())
}

/// The diagnostic channel and the script of input, where the program was built with them and they were asked for.
struct Tools {
    #[cfg(feature = "diagnostics")]
    diagnostics: Option<super::diagnostics::Diagnostics>,
    #[cfg(feature = "diagnostics")]
    size: [u32; 2],
}

#[cfg(feature = "diagnostics")]
impl Tools {
    fn open(args: &Args, folders: Option<&Folders>) -> Result<Self, Message> {
        Ok(Self {
            diagnostics: super::diagnostics::Diagnostics::open(args, folders)?,
            size: [args.size.0, args.size.1],
        })
    }

    fn are_there(&self) -> bool {
        self.diagnostics.is_some()
    }

    /// Their turn before a frame, that of the script only when it `may_play`. True when the game is over then.
    fn end_it(&mut self, game: &mut Game, may_play: bool) -> bool {
        let Some(diagnostics) = &mut self.diagnostics else {
            return false;
        };
        diagnostics.pump(game, self.size, self.size, may_play);
        game.take_wants().quit
    }
}

#[cfg(not(feature = "diagnostics"))]
impl Tools {
    fn open(_: &Args, _: Option<&Folders>) -> Result<Self, Message> {
        Ok(Self {})
    }

    fn are_there(&self) -> bool {
        false
    }

    fn end_it(&mut self, _: &mut Game, _: bool) -> bool {
        false
    }
}

/// Draws the pictures.
pub fn run(args: &Args, folders: Option<&Folders>) -> Result<(), Message> {
    let frames = args.headless_frames.unwrap_or(1).clamp(1, 100_000);
    let mut tools = Tools::open(args, folders)?;
    let path = args.screenshot.as_deref();
    if path.is_none() && !tools.are_there() {
        return Err(plain(
            "--headless-frames needs --screenshot, --diagnostics-port or --input-script",
        ));
    }
    let logs = folders.and_then(|folders| folders.logs().ok());
    let guard = CardGuard::new(logs, start::BUILD);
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
    let options = GpuOptions {
        guard: Some(Arc::clone(&guard) as Arc<dyn rsz_render::DriverGuard>),
        rays: setup.settings.graphics.ray_tracing,
        ..GpuOptions::default()
    };
    let gpu = Gpu::headless(&options).map_err(|error| plain(error.to_string()))?;
    guard.bind(&gpu);
    println!("{}", gpu.name());
    let begun = Instant::now();
    let begin = start::begin(&args.game, folders, &setup.settings)?;
    let mut game = Game::new(&gpu, setup, begin)?;
    game.take_postcards();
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
        if tools.end_it(&mut game, false) {
            return Ok(());
        }
        game.frame(&target.target(), FRAME, &[]);
        if args.screen == Some(ScreenArg::Loading)
            && begun.elapsed().as_secs_f64() > args.advance
            && let Some(path) = path
        {
            return save(&mut game, &target, path);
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
    // as in a window without VSync
    game.renderer().set_overlap(true);
    let pace = 1.0 / args.frame_rate.clamp(1.0, 10_000.0);
    let count = args.camera.len().max(1);
    for number in 0..count {
        if let Some(camera) = args.camera.get(number)
            && let Some(play) = game.play()
        {
            play.look_from(camera.0);
        }
        if !settle(&mut game, &target, &mut tools) {
            return Ok(());
        }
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
        let (mut card, mut parts) = (CardTimes::default(), PartTimes::default());
        let from = game.play().map(|play| play.camera.here());
        for number in 0..frames {
            if tools.end_it(&mut game, true) {
                return Ok(());
            }
            if let Some(from) = from.filter(|_| args.fly != 0.0) {
                fly(&mut game, from, args.fly * pace * f64::from(number));
            }
            let start = Instant::now();
            game.frame(&target.target(), pace, &[]);
            times.push(start.elapsed().as_secs_f64() * 1000.0);
            // in a window the world is stepped on a thread of its own
            let (stage, drawing) = game.play().map_or((0.0, 0.0), |play| play.costs());
            pictures.push((stage + drawing) * 1000.0);
            card.add(game.renderer().times());
            parts.add(game.measured());
            if args.fly != 0.0 || tools.are_there() {
                // the threads which bring what comes nearer have as long as they have in a window
                let left = pace - start.elapsed().as_secs_f64();
                std::thread::sleep(std::time::Duration::from_secs_f64(left.max(0.0)));
            }
        }
        if let Some(path) = path {
            // the last frame comes again, with the interface or without it
            game.picture_into(&target, shows);
            save(&mut game, &target, &file_for(path, number, count))?;
        }
        tell(&mut game, &mut times, &mut card, &parts);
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
        InputArg::Keys(keys) => {
            let down = keys.iter().map(|key| (*key, true));
            for (key, pressed) in down.chain(keys.iter().rev().map(|key| (*key, false))) {
                game.event(Event::Key(key, pressed));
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

/// Draws until everything the camera sees is there. False when a tool ended the game meanwhile.
fn settle(game: &mut Game, target: &Offscreen, tools: &mut Tools) -> bool {
    let mut calm = 0;
    for _ in 0..MOST_FRAMES {
        if tools.end_it(game, false) {
            return false;
        }
        game.frame(&target.target(), FRAME, &[]);
        let waiting = game.play().map_or(0, |play| {
            play.stage.progress().1 + usize::from(play.stage.waits_for_far_ground())
        });
        let busy = game.renderer().resources.holdings().busy || game.stats().uploaded > 0;
        calm = if waiting == 0 && !busy { calm + 1 } else { 0 };
        if calm > 12 {
            // no frame is drawn meanwhile, or the world would be older by as long as the driver takes
            while game.renderer().is_preparing() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            return true;
        }
        if waiting > 0 {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    println!("the surroundings weren't there in time");
    true
}

/// Puts the camera so far ahead of a place, metres.
fn fly(game: &mut Game, from: Bookmark, way: f64) {
    if let Some(play) = game.play() {
        let ahead = DVec3::new(from.yaw.sin(), 0.0, from.yaw.cos());
        let position = from.position + ahead * way;
        play.camera.go_to(Bookmark { position, ..from });
    }
}

fn tell(game: &mut Game, times: &mut [f64], card: &mut CardTimes, parts: &PartTimes) {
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
    let (card, passes) = card.tell();
    let counts = game.stats().counts;
    let [stage, drawing, both, waiting] =
        [&parts.stage, &parts.drawing, &parts.both, &parts.waiting].map(|times| Spread::of(times));
    println!(
        "  processor {median:.1} ms (worst {worst:.1}), card {card:.2} ms, {} things, {} draws, {:.1} M triangles, {} MB on the card",
        counts.seen,
        counts.draws,
        counts.triangles as f64 / 1e6,
        (holdings.texture_bytes + holdings.model_bytes) >> 20
    );
    println!("  passes: {passes}");
    println!(
        "  without waiting: stage {stage}, drawing {drawing}, both {both}; waiting for the card {waiting}"
    );
    println!("  parts: {}", parts.tell());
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

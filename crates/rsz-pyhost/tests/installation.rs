// SPDX-License-Identifier: MPL-2.0
//! Every screen and every sign which the vehicles of a real installation name, drawn with the values of a usual
//! journey. Run it so: `cargo test --release -p rsz-pyhost --test installation -- --ignored --nocapture
//! --test-threads 1`
//!
//! With `RSZ_PICTURES` naming a folder the pictures are kept there, many on a sheet.

#[path = "common/cab.rs"]
mod cab;
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use cab::Train;
use rayon::prelude::*;
use rsz_pyhost::content::{Kind, Refusal};
use rsz_pyhost::signs::{MadeTexture, SignOwner, destination_texture};
use rsz_pyhost::{
    Content, KeptFiles, Limits, LogLine, Picture, Refresh, ScreenId, ScreenRequest, ScreenState, Screens,
    Settings, Timing, Values,
};
use rsz_text::{Diagnostics, FileBytes, Files};
use rsz_vehicle_def::fiz::{FizDef, read_fiz};
use rsz_vehicle_def::mmd::{Mmd, Vehicle, read_mmd};
use rsz_vehicle_def::screens::{Language, script_path};
use rsz_vfs::{Layer, LayerSource, Vfs};

/// Pictures of every screen, the first and those after it, which are what counts in the game. `RSZ_TIMES` asks for
/// others.
const PICTURES: u32 = 8;
/// The seconds of the game from one to the next, long enough that a screen has started before the last one.
const STEP: u32 = 5;

struct Disk(PathBuf);

impl Files for Disk {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        std::fs::read(self.0.join(path)).map(FileBytes::new)
    }
}

/// The vehicles of the installation by the folder, with a `/` after it, and the type.
fn vehicles(root: &Path) -> Vec<(String, String, Mmd)> {
    let mut found = Vec::new();
    for entry in walkdir::WalkDir::new(root.join("dynamic"))
        .into_iter()
        .filter_map(Result::ok)
    {
        let path = entry
            .path()
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if let Some((folder, name)) = path.rsplit_once('/')
            && let Some(type_name) = name.len().checked_sub(4).and_then(|at| name.split_at_checked(at))
            && type_name.1.eq_ignore_ascii_case(".mmd")
        {
            found.push((format!("{folder}/"), type_name.0.to_owned()));
        }
    }
    found.sort();
    let disk = Disk(root.to_owned());
    found
        .into_par_iter()
        .filter_map(|(folder, type_name)| {
            let faults = Diagnostics::default();
            let fiz = read_fiz(&disk, &folder, &format!("{type_name}.fiz"), &faults)
                .unwrap_or_else(|_| FizDef::default());
            let vehicle = Vehicle {
                name: "test-001",
                type_name: &type_name,
                skin: "none",
                fiz: &fiz,
            };
            let mmd = read_mmd(&disk, &folder, &vehicle, None, &faults).ok()?;
            Some((folder, type_name, mmd))
        })
        .collect()
}

/// A script and what it gets of its own.
type Order = (String, Vec<(String, String)>);

/// The screens of the cabs of every vehicle which has some.
fn cabs(vehicles: &[(String, String, Mmd)]) -> Vec<(String, BTreeSet<Order>)> {
    let mut cabs = Vec::new();
    for (folder, type_name, mmd) in vehicles {
        let screens = [&mmd.cabs.front, &mmd.cabs.middle, &mmd.cabs.rear]
            .into_iter()
            .flatten();
        let screens = screens.flat_map(|cab| &cab.screens).map(|def| &def.screen);
        let orders: BTreeSet<Order> = screens
            .filter(|screen| screen.language == Language::Python)
            .map(|screen| {
                (
                    script_path(folder, &screen.script).expect("a script outside of the game"),
                    screen.parameters.clone(),
                )
            })
            .collect();
        if !orders.is_empty() {
            cabs.push((format!("{folder}{type_name}"), orders));
        }
    }
    cabs
}

/// So few vehicles that every one of the wanted screens is in one of them, each with all its screens: they need each
/// other.
fn covering(cabs: &[(String, BTreeSet<Order>)], wanted: &BTreeSet<Order>) -> Vec<Group> {
    let mut left = wanted.clone();
    let mut chosen = Vec::new();
    while let Some((owner, orders)) = cabs
        .iter()
        .max_by_key(|(_, orders)| orders.intersection(&left).count())
    {
        let before = left.len();
        left.retain(|order| !orders.contains(order));
        if left.len() == before {
            break;
        }
        let orders = orders
            .iter()
            .map(|order| (order.clone(), Values::of_parameters(&order.1)));
        chosen.push((owner.clone(), orders.collect()));
    }
    chosen
}

fn signs(vehicles: &[(String, String, Mmd)]) -> (BTreeMap<String, usize>, usize) {
    let (mut orders, mut naming) = (BTreeMap::new(), 0);
    for (_, type_name, mmd) in vehicles {
        let sign = &mmd.internal.destination_sign;
        naming += usize::from(
            sign.scripts
                .iter()
                .any(|script| script.language == Language::Python),
        );
        let owner = SignOwner {
            name: "test-001",
            type_name,
            driven_from: "test-001",
            train: Some("4321"),
        };
        if let Some(name) = destination_texture(&owner, Some(sign), "4321", "Olszyny", |_| None) {
            *orders.entry(name).or_default() += 1;
        }
    }
    (orders, naming)
}

/// What came of one screen.
struct Outcome {
    order: Order,
    state: ScreenState,
    timing: Timing,
    picture: Option<Picture>,
}

/// What came of all of them.
struct Outcomes {
    screens: Vec<Outcome>,
    log: Vec<LogLine>,
    memory: Vec<u64>,
    losses: u32,
    wall: Duration,
}

/// The game with an installation, and with hosts for so many screens at once.
fn game(root: &Path, content: impl Content + 'static, hosts: usize) -> Screens {
    let settings = Settings {
        hosts,
        most_at_once: usize::MAX,
        // it is loaded beside other work here, and one bad script must not take the others with it
        limits: Limits {
            restarts: 100,
            load: Duration::from_secs(60),
            ..Limits::default()
        },
        ..common::settings(root.to_owned())
    };
    Screens::new(settings, Arc::new(content), KeptFiles::in_memory())
}

fn content(root: &Path) -> Vfs {
    Vfs::new(vec![Arc::new(
        Layer::scan(LayerSource::installation(root)).unwrap(),
    )])
    .unwrap()
}

/// The screens of one owner: the script with its parameters, and the values made of them.
type Group = (String, Vec<(Order, Values)>);

/// Draws every one so many times. As many groups as there are hosts are there at once: a player has one cab.
fn draw(screens: &Screens, groups: Vec<Group>, times: u32, values: impl Fn(u32) -> Values) -> Outcomes {
    let begin = Instant::now();
    let mut waiting: BTreeMap<ScreenId, (String, Order, u32)> = BTreeMap::new();
    let mut outcomes = Outcomes {
        screens: Vec::new(),
        log: Vec::new(),
        memory: Vec::new(),
        losses: 0,
        wall: Duration::ZERO,
    };
    let hosts = screens.status().len();
    let mut groups = groups.into_iter();
    let mut there: BTreeMap<String, usize> = BTreeMap::new();
    loop {
        while there.len() < hosts
            && let Some((owner, orders)) = groups.next()
        {
            for (order, parameters) in orders {
                let id = screens.add(ScreenRequest {
                    script: order.0.clone(),
                    parameters,
                    owner: owner.clone(),
                    refresh: Refresh::Every(Duration::ZERO),
                    priority: 1.0,
                });
                waiting.insert(id, (owner.clone(), order, 0));
                *there.entry(owner.clone()).or_default() += 1;
            }
        }
        if waiting.is_empty() {
            break;
        }
        assert!(
            begin.elapsed() < Duration::from_secs(900),
            "{} screens are not finished",
            waiting.len()
        );
        // far enough on that only work in progress keeps a screen from being due
        let due = screens.due(Instant::now() + Duration::from_secs(3600));
        let dark = |id: &ScreenId| matches!(screens.state(*id), Some(ScreenState::Dark(_)));
        let mut finished: Vec<ScreenId> = waiting.keys().copied().filter(dark).collect();
        for id in due {
            let Some((_, _, drawn)) = waiting.get_mut(&id) else {
                continue;
            };
            if *drawn < times {
                screens.submit(id, Arc::new(values(*drawn)), Instant::now());
                *drawn += 1;
            } else {
                finished.push(id);
            }
        }
        for id in finished {
            let Some((owner, order, _)) = waiting.remove(&id) else {
                continue;
            };
            let (state, timing) = (screens.state(id).unwrap(), screens.timing(id).unwrap());
            outcomes.screens.push(Outcome {
                order,
                state,
                timing,
                picture: screens.picture(id),
            });
            screens.remove(id);
            let left = there.get_mut(&owner).unwrap();
            *left -= 1;
            if *left == 0 {
                there.remove(&owner);
            }
        }
        outcomes.log.extend(screens.take_log());
        std::thread::sleep(Duration::from_millis(1));
    }
    outcomes.wall = begin.elapsed();
    for host in screens.status() {
        outcomes.memory.push(host.usage.memory_peak >> 20);
        outcomes.losses += host.losses;
    }
    outcomes.screens.sort_by(|a, b| a.order.cmp(&b.order));
    outcomes
}

fn milliseconds(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

/// The one below which such a share of them is.
fn share(sorted: &[Duration], share: f64) -> f64 {
    sorted
        .get(((sorted.len() as f64 - 1.0) * share).round() as usize)
        .copied()
        .map_or(0.0, milliseconds)
}

impl Outcomes {
    fn drawn(&self) -> usize {
        self.screens
            .iter()
            .filter(|outcome| outcome.state == ScreenState::Live)
            .count()
    }

    fn print(&self, what: &str) {
        println!(
            "{what}: {} of {} draw, in {:.1} s",
            self.drawn(),
            self.screens.len(),
            self.wall.as_secs_f64()
        );
        println!(
            "  most memory of the processes {:?} MiB, lost {} times",
            self.memory, self.losses
        );
        let live = || {
            self.screens
                .iter()
                .filter(|outcome| outcome.state == ScreenState::Live)
        };
        let mut first: Vec<Duration> = live().map(|outcome| outcome.timing.first).collect();
        let mut others: Vec<Duration> = live().filter_map(|outcome| outcome.timing.mean()).collect();
        first.sort();
        others.sort();
        for (name, times) in [("first picture", &first), ("others", &others)] {
            let [half, most, all] = [0.5, 0.95, 1.0].map(|part| share(times, part));
            println!("  {name}: half within {half:.1} ms, 95 % within {most:.1} ms, all within {all:.1} ms");
        }
        let mut slowest: Vec<&Outcome> = live().collect();
        slowest.sort_by_key(|outcome| std::cmp::Reverse(outcome.timing.mean()));
        for outcome in slowest.iter().take(5) {
            let mean = outcome.timing.mean().map_or(0.0, milliseconds);
            println!(
                "    {} {mean:.1} ms {:?}",
                outcome.order.0,
                outcome.picture.as_ref().map(|p| (p.width(), p.height()))
            );
        }
        let mut reasons: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for outcome in &self.screens {
            let reason = match &outcome.state {
                ScreenState::Live => continue,
                ScreenState::Failing(reason) => reason.clone(),
                other => format!("{other:?}"),
            };
            reasons.entry(reason).or_default().push(&outcome.order.0);
        }
        for (reason, scripts) in &reasons {
            println!("  {} fail: {reason}\n    {}", scripts.len(), scripts.join(", "));
        }
        let mut said: BTreeMap<(bool, &str), BTreeSet<&str>> = BTreeMap::new();
        for line in &self.log {
            said.entry((line.fault, &line.text))
                .or_default()
                .insert(&line.script);
        }
        for ((fault, text), scripts) in said.iter().take(40) {
            println!(
                "  {} {} scripts: {text}",
                if *fault { "fault of" } else { "said by" },
                scripts.len()
            );
        }
    }

    /// Puts the pictures on sheets, for somebody to look at.
    fn keep(&self, name: &str) {
        let Some(folder) = std::env::var_os("RSZ_PICTURES").map(PathBuf::from) else {
            return;
        };
        std::fs::create_dir_all(&folder).unwrap();
        const CELL: u32 = 256;
        const ACROSS: usize = 6;
        const DOWN: usize = 5;
        let drawn: Vec<&Outcome> = self
            .screens
            .iter()
            .filter(|outcome| outcome.picture.is_some())
            .collect();
        let mut index = String::new();
        for (number, sheet) in drawn.chunks(ACROSS * DOWN).enumerate() {
            let mut paper = image::RgbaImage::from_pixel(
                CELL * ACROSS as u32,
                CELL * DOWN as u32,
                image::Rgba([90, 0, 90, 255]),
            );
            for (place, outcome) in sheet.iter().enumerate() {
                let picture = outcome.picture.as_ref().unwrap();
                let whole =
                    image::RgbaImage::from_raw(picture.width(), picture.height(), picture.to_vec()).unwrap();
                let small = image::DynamicImage::from(whole).resize(
                    CELL - 6,
                    CELL - 6,
                    image::imageops::FilterType::Triangle,
                );
                let (x, y) = (place % ACROSS, place / ACROSS);
                image::imageops::overlay(
                    &mut paper,
                    &small.to_rgba8(),
                    x as i64 * i64::from(CELL),
                    y as i64 * i64::from(CELL),
                );
                index += &format!(
                    "{name}-{number} {y}/{x} {} {}x{}\n",
                    outcome.order.0,
                    picture.width(),
                    picture.height()
                );
            }
            paper.save(folder.join(format!("{name}-{number}.png"))).unwrap();
        }
        std::fs::write(folder.join(format!("{name}.txt")), index).unwrap();
    }
}

/// The size and the time of every file, to show that nothing was touched.
fn everything_in(root: &Path) -> BTreeMap<PathBuf, (u64, Option<SystemTime>)> {
    let folders = [
        "dynamic",
        "scripts",
        "python",
        "python64",
        "textures",
        "scenery",
        "fonts",
        "kilometry",
    ];
    folders
        .into_par_iter()
        .flat_map_iter(|folder| {
            walkdir::WalkDir::new(root.join(folder))
                .into_iter()
                .filter_map(Result::ok)
        })
        .filter_map(|entry| {
            let data = entry.metadata().ok()?;
            Some((entry.into_path(), (data.len(), data.modified().ok())))
        })
        .collect()
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_screen_and_every_sign_is_drawn() {
    let Some(root) = common::installation() else {
        return;
    };
    let before = everything_in(&root);
    let vehicles = vehicles(&root);
    let cabs = cabs(&vehicles);
    let all: BTreeSet<Order> = cabs.iter().flat_map(|(_, orders)| orders.clone()).collect();
    let (signs, naming_signs) = signs(&vehicles);
    println!(
        "{} vehicles; {} name a screen, {} different ones; {naming_signs} name a sign, {} different ones",
        vehicles.len(),
        cabs.len(),
        all.len(),
        signs.len()
    );
    let hosts = std::thread::available_parallelism()
        .map_or(2, |cores| cores.get() / 3)
        .clamp(1, 6);
    let content = content(&root);
    let times = std::env::var("RSZ_TIMES")
        .ok()
        .and_then(|times| times.parse().ok())
        .unwrap_or(PICTURES);

    // those which don't draw when their first picture is asked for so many seconds after the scenery began
    let failing = |begin: u32| {
        // one that fails in the first train is tried in the others: which it is written for isn't said anywhere
        let mut left: BTreeMap<Order, String> =
            all.iter().map(|order| (order.clone(), String::new())).collect();
        for train in [Train::Pairs, Train::Threes, Train::AllMotors] {
            let moments: Vec<Values> = (0..times)
                .map(|second| cab::values(train, begin + second * STEP))
                .collect();
            let screens = game(&root, content.clone(), hosts);
            let drawn = draw(
                &screens,
                covering(&cabs, &left.keys().cloned().collect()),
                times,
                |second| moments[second as usize].clone(),
            );
            drawn.print(&format!(
                "cabs with their screens, {train:?}, from second {begin}"
            ));
            drawn.keep(&format!("cab-{train:?}-{begin}"));
            for outcome in &drawn.screens {
                match &outcome.state {
                    ScreenState::Live => {
                        left.remove(&outcome.order);
                    }
                    other => {
                        left.entry(outcome.order.clone())
                            .and_modify(|reason| *reason = format!("{other:?}"));
                    }
                }
            }
        }
        println!(
            "{} of {} different screens draw in one of these trains; not: {left:?}",
            all.len() - left.len(),
            all.len()
        );
        // a few scripts of every installation have faults of their own
        assert!(left.len() * 20 <= all.len(), "too many screens don't draw");
        left
    };
    let at_the_start = failing(0);
    // a cab one comes into while the train is long under way: the clock begins at second 30, and a screen takes the 45 seconds it shows
    // then for the time since it was switched on
    let under_way = failing(15);
    let only_then: Vec<_> = under_way
        .iter()
        .filter(|(order, _)| !at_the_start.contains_key(*order))
        // what they never kept is missing; a mirror without its picture and a text which runs off its end are faults of their own, which
        // come and go
        .filter(|(_, reason)| reason.contains("AttributeError"))
        .collect();
    assert!(
        only_then.is_empty(),
        "they stay dark in a train under way: {only_then:?}"
    );

    let journey = cab::journey();
    let screens = game(&root, content, hosts);
    let of = |name: &str| MadeTexture::parse(name).expect("a sign of Python");
    let sign = |name: &String| {
        (
            name.clone(),
            vec![((of(name).script, Vec::new()), of(name).values(Some(&journey)))],
        )
    };
    let orders = signs.keys().map(sign).collect();
    let of_signs = draw(&screens, orders, PICTURES, |_| Values::default());
    of_signs.print("signs");
    of_signs.keep("sign");
    assert_eq!((of_signs.drawn(), of_signs.losses), (signs.len(), 0));
    drop(screens);

    let after = everything_in(&root);
    assert_eq!(
        before.len(),
        after.len(),
        "the installation has other files than before"
    );
    assert!(before == after, "a file of the installation was changed");
    println!("{} files of the installation are as before", after.len());
}

/// The files of the game, and one script of the test beside them.
struct WithScript(Vfs, &'static str);

impl Content for WithScript {
    fn read(&self, path: &str, limit: u64) -> Result<Vec<u8>, Refusal> {
        if path == "scripts/rsz_trial.py" {
            Ok(self.1.as_bytes().to_vec())
        } else {
            Content::read(&self.0, path, limit)
        }
    }

    fn look(&self, path: &str) -> Option<Kind> {
        if path == "scripts/rsz_trial.py" {
            Some(Kind::File(self.1.len() as u64))
        } else {
            self.0.look(path)
        }
    }

    fn names(&self, folder: &str) -> Result<Vec<String>, Refusal> {
        self.0.names(folder)
    }
}

/// Runs a script of the test, which fails when something isn't as it should be, and shows what it says.
fn try_out(script: &'static str) {
    let Some(root) = common::installation() else {
        return;
    };
    let screens = game(&root, WithScript(content(&root), script), 1);
    let outcomes = draw(
        &screens,
        vec![(
            String::new(),
            vec![(("scripts/rsz_trial".to_owned(), Vec::new()), Values::default())],
        )],
        1,
        |_| Values::default(),
    );
    for line in &outcomes.log {
        println!("  {}", line.text);
    }
    assert_eq!(outcomes.screens[0].state, ScreenState::Live);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn our_base_class_draws_what_that_of_the_original_does() {
    try_out(include_str!("scripts/base_class.py"));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_quick_glow_of_a_sign_is_the_slow_one() {
    try_out(include_str!("scripts/glow.py"));
}

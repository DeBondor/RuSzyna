// SPDX-License-Identifier: MPL-2.0
//! The map from the click to the simulation and back: a route is chosen with the mouse, set, seen locked, and taken back, by a player alone
//! and by a guest of a session with the right for it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::Parser;
use rsz_core::glam::DVec3;
use rsz_launcher_core::folders::Folders;
use rsz_map::{ObstacleMark, RouteState};
use rsz_net::roles::{Permission, Role as Player};
use rsz_sim::signals::{Instruction, RouteOrder};
use rsz_sim::{Action, Refusal};

use super::card::{Press, Row, action_of};
use super::*;
use crate::content::files::{mount, own_world};
use crate::content::{Content, Watch, Wish};
use crate::session::SessionAct;
use crate::session::trial::Trial;
use crate::shell::{args::Args, start};
use crate::ui::UiInput;
use crate::world::runner::{Order as ToWorld, Runner};
use crate::world::running::RunningMaker;
use crate::world::running::facts::Wanted;
use crate::world::scene::Scene;
use crate::world::{Act, Pace, WorldMaker};

const WINDOW: Vec2 = Vec2::new(1280.0, 720.0);
const MAP: Wanted = Wanted {
    aid: false,
    ahead: false,
    steps: false,
    service: false,
    map: true,
    trains: false,
    hands: false,
    conductor: false,
    log: false,
    panel: None,
    debug: None,
};

#[test]
fn without_a_map_the_window_says_so_and_can_be_left() {
    let mut ui = Ui::default();
    let input = UiInput {
        keys: vec![NavKey::Escape],
        ..Default::default()
    };
    ui.begin(Vec2::new(1280.0, 720.0), input, 0.0);
    let shown = Shown {
        facts: None,
        panels: &Panels::default(),
        on_foot: true,
        foot: 720.0,
    };
    assert_eq!(show(&mut ui, &mut State::default(), &shown), Some(Ask::Back));
    assert!(!ui.canvas.quads.is_empty());
}

/// Whoever has a world with a map.
trait Playing {
    fn scene(&self) -> Arc<Scene>;
    fn act(&mut self, act: Act);
    fn go(&mut self);
}

impl Playing for Runner {
    fn scene(&self) -> Arc<Scene> {
        Arc::clone(Runner::scene(self))
    }

    fn act(&mut self, act: Act) {
        self.order(ToWorld::Act(act));
    }

    fn go(&mut self) {
        self.advance(0.05, &mut Vec::new());
    }
}

impl Playing for Trial {
    fn scene(&self) -> Arc<Scene> {
        Arc::clone(Trial::scene(self))
    }

    fn act(&mut self, act: Act) {
        Trial::act(self, act);
    }

    fn go(&mut self) {
        Trial::go(self, 0.05);
    }
}

/// The window of the map before a player, with a mouse. It speaks English.
struct Window {
    ui: Ui,
    state: State,
}

impl Default for Window {
    fn default() -> Self {
        let mut ui = Ui::default();
        ui.set_look(rsz_launcher_core::text::Language::English, 1.0, 1.0);
        Self {
            ui,
            state: State::default(),
        }
    }
}

impl Window {
    fn frame(&mut self, player: &impl Playing, input: UiInput) -> Option<Ask> {
        let scene = player.scene();
        self.ui.begin(WINDOW, input, 0.05);
        let shown = Shown {
            facts: scene.facts.map.as_ref(),
            panels: &Panels::default(),
            on_foot: true,
            foot: WINDOW.y,
        };
        let ask = show(&mut self.ui, &mut self.state, &shown);
        self.ui.end();
        ask
    }

    /// The window is drawn, and what is asked for is done, until something is so.
    fn until(&mut self, player: &mut impl Playing, what: &str, done: impl Fn(&MapFacts) -> bool) {
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_secs(60) {
            let ask = self.frame(player, UiInput::default());
            assert_eq!(ask, None);
            if player.scene().facts.map.as_deref().is_some_and(&done) {
                return;
            }
            player.go();
        }
        let facts = player.scene().facts.map.clone();
        panic!(
            "{what}: {:?} {:?}",
            facts.as_ref().map(|facts| (facts.may, facts.route)),
            facts.map(|facts| facts.moment.dispatched().clone())
        );
    }

    /// Looks at a place of the plan and clicks it with the mouse.
    fn click(&mut self, player: &impl Playing, at: DVec2) {
        let area = self.state.area.expect("it was drawn");
        self.state.view = Some(View::new(at, 0.3, [area.width(), area.height()]));
        let pointer = Some(area.centre());
        for (pressed, released) in [(true, false), (false, true)] {
            let input = UiInput {
                pointer,
                pressed,
                held: pressed,
                released,
                ..UiInput::default()
            };
            assert_eq!(self.frame(player, input), None);
        }
    }

    /// Presses a button of the card by its words, and returns what was asked for.
    fn press(&mut self, player: &impl Playing, text: &str) -> Option<Ask> {
        let scene = player.scene();
        let facts = scene.facts.map.as_ref().expect("the map");
        let card = card::made(&self.ui, &mut self.state, facts, CARD - 32.0).expect("a card");
        let mut all = card.rows.iter().enumerate().flat_map(|(number, row)| {
            let buttons = match row {
                Row::Buttons(buttons) => buttons.as_slice(),
                _ => &[],
            };
            let named = |(column, button): (usize, &card::Button)| {
                (button.text == text).then_some(Id::of(("map order", number, column)))
            };
            buttons.iter().enumerate().filter_map(named).collect::<Vec<_>>()
        });
        let id = all.next().unwrap_or_else(|| panic!("no {text}: {card:#?}"));
        self.frame(player, UiInput::default());
        self.ui.focus(id);
        let input = UiInput {
            keys: vec![NavKey::Enter],
            ..UiInput::default()
        };
        self.frame(player, input)
    }

    /// The same, and does what was asked for.
    fn order(&mut self, player: &mut impl Playing, text: &str) {
        let ask = self.press(player, text);
        let Some(Ask::Do { action, afar: true }) = ask else {
            panic!("{text}: {ask:?}");
        };
        let action = Box::new(action);
        player.act(Act::Do { action, afar: true });
    }
}

fn signal(facts: &MapFacts, name: &str) -> (MemCellId, DVec2) {
    let mut all = facts.book.map.signals().iter();
    let own = all.find(|signal| &*signal.name == name).expect("it is there");
    (own.cell, plan(own.position))
}

/// From a click on a signal to a route which is locked, and back.
fn sets_a_route_and_takes_it_back(player: &mut impl Playing) {
    let mut window = Window::default();
    player.act(Act::Watch(MAP));
    window.until(player, "the map", |_| true);
    let facts = player.scene().facts.map.clone().expect("the map");
    let ((from, here), (to, there)) = (signal(&facts, "te_b_a"), signal(&facts, "te_b_tm1"));
    window.click(player, here);
    assert_eq!(window.press(player, "Route from here"), None);
    // the start itself is no end of it, and nothing is asked of the simulation
    window.click(player, here);
    let fault = window.state.route.as_ref().and_then(|route| route.fault.clone());
    assert_eq!(fault.expect("a reason").key, "map.route.same_signal");
    assert_eq!(facts.book.asked().route, None);
    window.click(player, there);
    let ends = (from, RouteEnd::Signal(to));
    assert_eq!(facts.book.asked().route, Some(ends));
    window.until(player, "its way", |facts| {
        facts.route.is_some_and(|route| route.ends == ends)
    });
    let known = player.scene().facts.map.clone().expect("the map");
    let ways = known.route.expect("it was there").ways;
    assert!(ways.iter().any(|way| way.refused.is_none()), "{ways:?}");
    assert!(ways[0].way.is_some_and(|(length, _)| length > 10.0));
    let proposed = known.moment.dispatched().proposed.clone().expect("it is drawn");
    assert!(proposed.allowed && !proposed.parts.is_empty());

    let kind = usize::from(ways[0].refused.is_some());
    window.order(player, ["Set for a train", "Set for shunting"][kind]);
    window.until(player, "a locked route", |facts| {
        let routes = &facts.moment.dispatched().routes;
        routes.iter().any(|route| route.state == RouteState::Set)
    });
    let known = player.scene().facts.map.clone().expect("the map");
    let routes = &known.moment.dispatched().routes;
    assert_eq!((routes[0].from, routes[0].shunting), (from, kind == 1));
    assert!(known.route.is_none(), "nothing is being chosen any more");
    // the signal follows: a guest hears of it by another message than of the route
    window.until(player, "a cleared signal", |facts| {
        let live = facts.book.live(&facts.moment);
        !live
            .aspect(&facts.book.map.signals()[place_in(facts, from)])
            .is_stop()
    });

    // its card names it
    let number = routes[0].number;
    window.order(player, &format!("Take back route {number}"));
    window.until(player, "no route", |facts| {
        facts.moment.dispatched().routes.is_empty()
    });
}

fn place_in(facts: &MapFacts, cell: MemCellId) -> usize {
    let mut all = facts.book.map.signals().iter();
    all.position(|signal| signal.cell == cell).expect("it is there")
}

/// Our own small world, with a player on foot.
fn alone() -> Runner {
    let files = mount(&own_world().expect("our own world"), None, None, false).expect("its files");
    let wish = Wish {
        scenery: "testowo_jazda.scn".into(),
        seed: 1,
        ..Wish::default()
    };
    let content = Arc::new(Content::load(files, &wish, &Watch::default()).expect("it can be read"));
    let made = Box::new(RunningMaker::default())
        .make(&content, &Watch::default())
        .expect("a world");
    Runner::new(made.world, made.start)
}

#[test]
fn a_player_alone_sets_a_route_from_the_map() {
    let mut runner = alone();
    sets_a_route_and_takes_it_back(&mut runner);

    // also while the time stands the way is looked for at once
    runner.order(ToWorld::Pace(Pace {
        paused: true,
        speed: 1.0,
    }));
    let mut window = Window::default();
    window.until(&mut runner, "the map", |_| true);
    let facts = Runner::scene(&runner).facts.map.clone().expect("the map");
    let time = Runner::scene(&runner).time;
    let ((_, here), (_, there)) = (signal(&facts, "te_b_a"), signal(&facts, "te_b_tm1"));
    window.click(&runner, here);
    window.press(&runner, "Route from here");
    window.click(&runner, there);
    window.until(&mut runner, "its way", |facts| facts.route.is_some());
    assert_eq!(Runner::scene(&runner).time, time);
    // Escape gives the route up first, and closes the window then
    let escape = || UiInput {
        keys: vec![NavKey::Escape],
        ..UiInput::default()
    };
    assert_eq!(window.frame(&runner, escape()), None);
    assert!(window.state.route.is_none());
    assert_eq!(window.frame(&runner, escape()), Some(Ask::Back));
}

#[test]
fn an_instructor_works_lamps_trains_and_obstacles() {
    let mut runner = alone();
    let mut window = Window::default();
    Playing::act(&mut runner, Act::Watch(MAP));
    window.until(&mut runner, "the map", |facts| facts.tools.instructs);
    let facts = Runner::scene(&runner).facts.map.clone().expect("the map");
    assert!(facts.moment.dispatched().obstacles.is_empty());
    assert!(Runner::scene(&runner).obstacles.is_empty());

    // a lamp of a signal, alone
    window.click(&runner, signal(&facts, "te_b_a").1);
    window.until(&mut runner, "its lamps", |facts| !facts.tools.lamps.is_empty());
    let facts = Runner::scene(&runner).facts.map.clone().expect("the map");
    let (model, lamps) = facts.tools.lamps[0].clone();
    let order = facts.book.map.lamp_orders(model, &lamps).remove(0);
    window.order(&mut runner, &order.label.render(rsz_map::Language::English));
    window.until(&mut runner, "another lamp", |facts| {
        facts.tools.lamps.first().is_some_and(|now| now.1[0] != lamps[0])
    });

    // the driver of a train
    let vehicles = facts.moment.vehicles();
    let train = vehicles
        .iter()
        .find(|vehicle| vehicle.label.is_some())
        .expect("a train");
    let id = train.id;
    window.click(&runner, plan(train.position));
    window.until(&mut runner, "its driver", |facts| {
        facts.tools.train.is_some_and(|train| train.0 == id)
    });
    window.order(&mut runner, "Pc6");
    window.until(&mut runner, "the signal of the train", |facts| {
        facts.tools.train == Some((id, rsz_sim::signals::TrainSignal::Pc6))
    });
    let ask = window.press(&runner, "Send to the driver");
    let command = rsz_sim::signals::COMMANDS[0].to_owned();
    let expected = Action::Instruct(Instruction::Command {
        vehicle: id,
        text: command,
        values: [0.0; 2],
    });
    assert_eq!(
        ask,
        Some(Ask::Do {
            action: expected,
            afar: true
        })
    );

    // an obstacle: our world has no file of them, so it is put down as the card would do it
    let track = facts.book.scenery.network.find("te_t1_3330").expect("a track");
    let path = rsz_track::MapPath { track, path: 0 };
    let line = facts.book.map.line(path).expect("its line");
    let at = facts
        .book
        .map
        .on_rail(&facts.book.scenery.network, path, line[0])
        .expect("a place");
    let action = Box::new(Action::Instruct(Instruction::Obstacle {
        name: "Car".into(),
        model: "node -1 0 none model 0 0 0 0 testowo/naped.t3d none endmodel".into(),
        position: at,
    }));
    Playing::act(&mut runner, Act::Do { action, afar: true });
    window.until(&mut runner, "the obstacle", |facts| {
        !facts.moment.dispatched().obstacles.is_empty()
    });
    let seen = Runner::scene(&runner).obstacles.clone();
    let place = seen[0].place.as_ref().expect("its model is there");
    assert!(place.path.is_some() && place.transform.transform_point3(DVec3::ZERO).distance(at) < 1e-6);
    // the same as long as it stands there
    Playing::go(&mut runner);
    assert!(Arc::ptr_eq(&seen, &Runner::scene(&runner).obstacles));
    window.click(&runner, plan(at));
    window.order(&mut runner, "Take it away");
    window.until(&mut runner, "no obstacle", |facts| {
        facts.moment.dispatched().obstacles.is_empty()
    });
    assert!(Runner::scene(&runner).obstacles.is_empty());
}

/// Facts with somebody else's rights and tools.
fn as_seen_by(facts: &Arc<MapFacts>, change: impl FnOnce(&mut MapFacts)) -> Arc<MapFacts> {
    let mut facts = MapFacts::clone(facts);
    change(&mut facts);
    Arc::new(facts)
}

#[test]
fn the_card_offers_what_one_may_and_says_why_not() {
    let mut runner = alone();
    let mut window = Window::default();
    Playing::act(&mut runner, Act::Watch(MAP));
    window.until(&mut runner, "the map", |_| true);
    let facts = Runner::scene(&runner).facts.map.clone().expect("the map");
    let (from, here) = signal(&facts, "te_b_a");
    window.click(&runner, here);
    let words = |window: &mut Window, facts: &Arc<MapFacts>| {
        let card = card::made(&window.ui, &mut window.state, facts, 268.0).expect("a card");
        let (mut texts, mut buttons) = (Vec::new(), Vec::new());
        for row in card.rows {
            match row {
                Row::Words(text, _) => texts.push(text),
                Row::Buttons(all) => buttons.extend(all.into_iter().map(|button| button.text)),
                Row::Obstacles | Row::Commands | Row::Numbers => buttons.push("a row".into()),
            }
        }
        (texts, buttons)
    };
    // a passenger has nothing to press, and reads why
    let passenger = as_seen_by(&facts, |facts| {
        facts.may = Player::Passenger.permissions();
        facts.tools = Default::default();
    });
    let (texts, buttons) = words(&mut window, &passenger);
    assert!(buttons.is_empty(), "{buttons:?}");
    assert!(
        texts.iter().any(|text| text.starts_with("Your role")),
        "{texts:?}"
    );
    // a dispatcher sets routes and has none of the tools
    let dispatcher = as_seen_by(&facts, |facts| {
        facts.may = Player::Dispatcher.permissions();
        facts.tools = Default::default();
    });
    let (_, buttons) = words(&mut window, &dispatcher);
    assert!(buttons.contains(&"Route from here".to_owned()));
    assert!(
        !buttons.iter().any(|text| text.starts_with("Lamp")),
        "{buttons:?}"
    );

    // why a route can't be set, for each kind or for both
    let to = RouteEnd::Signal(signal(&facts, "te_b_tm1").0);
    window.state.route = Some(Choosing {
        from,
        to: Some(to),
        fault: None,
    });
    let refused = |train, shunting| {
        as_seen_by(&facts, |facts| {
            let way = |refused| crate::world::running::facts::map::dispatch::WayFact {
                way: Some((1234.0, 2)),
                refused,
            };
            facts.route = Some(crate::world::running::facts::map::dispatch::RouteFact {
                ends: (from, to),
                ways: [way(train), way(shunting)],
            });
        })
    };
    let taken = Some(Refusal::Occupied);
    let (texts, buttons) = words(&mut window, &refused(taken, None));
    assert_eq!(texts[0], "1.2 km, switches to the branch: 2");
    assert!(texts[1].starts_with("Train: ") && texts.len() == 2, "{texts:?}");
    assert_eq!(buttons, ["Set for shunting", "Don't set"]);
    let (texts, buttons) = words(&mut window, &refused(taken, taken));
    assert!(texts[1].starts_with("It can't be set: "), "{texts:?}");
    assert_eq!(buttons, ["Don't set"]);
    let (texts, _) = words(&mut window, &facts);
    assert_eq!(texts, ["Looking for a way…"]);
    // who loses the right gives the route up
    words(&mut window, &passenger);
    assert!(window.state.route.is_none());

    // an obstacle of the installation is put onto the rails, and only an instructor takes one away
    let track = facts.book.scenery.network.find("te_t1_3330").expect("a track");
    let path = rsz_track::MapPath { track, path: 0 };
    let line = facts.book.map.line(path).expect("its line").to_vec();
    window.state.picked = Some((Thing::Track(path), line[0].lerp(line[1], 0.5)));
    let (texts, _) = words(&mut window, &facts);
    assert!(
        texts.iter().any(|text| text.contains("obstaclebank.txt")),
        "{texts:?}"
    );
    let with_bank = as_seen_by(&facts, |facts| {
        facts.tools.obstacles = Arc::new(vec![("Car".into(), "a model".into())]);
    });
    let card = card::made(&window.ui, &mut window.state, &with_bank, 268.0).expect("a card");
    let put = card.rows.iter().find_map(|row| match row {
        Row::Buttons(buttons) => buttons[0].press.clone(),
        _ => None,
    });
    let Some(Press::Do(Action::Instruct(Instruction::Obstacle { name, position, .. }))) = put else {
        panic!("{card:#?}");
    };
    assert_eq!(name, "Car");
    assert!(plan(position).distance(line[0].lerp(line[1], 0.5)) < 0.5);
    let mark = ObstacleMark {
        number: 4,
        name: "Car".into(),
        position,
        hit: false,
    };
    let there = |instructs| {
        as_seen_by(&facts, |facts| {
            facts.tools.instructs = instructs;
            facts.moment = std::mem::take(&mut facts.moment).with(rsz_map::Dispatched {
                obstacles: vec![mark.clone()],
                ..Default::default()
            });
        })
    };
    window.state.picked = Some((Thing::Obstacle(4), plan(position)));
    assert_eq!(words(&mut window, &there(true)).1, ["Take it away"]);
    assert!(words(&mut window, &there(false)).1.is_empty());
}

#[test]
fn an_order_becomes_the_action_which_does_it() {
    let (from, to) = (MemCellId(3), RouteEnd::Track(rsz_core::TrackId(8)));
    let action = action_of(&rsz_map::Order::set_route(true, from, to));
    assert_eq!(
        action,
        Some(Action::Route(RouteOrder::Set {
            kind: rsz_sim::signals::RouteKind::Shunting,
            from,
            to: rsz_sim::signals::RouteGoal::Track(rsz_core::TrackId(8)),
            via: None,
        }))
    );
}

/// A game by its command line, in a folder of its own.
fn game(home: &std::path::Path, name: &str, line: &[&str]) -> Trial {
    let folders = Folders::at(&home.join(name)).expect("its folders");
    let words = ["ruszyna-game", "--player", name];
    let args = Args::try_parse_from(words.iter().chain(line)).expect("a line");
    let settings = start::settings_of(Some(&folders));
    let begin = start::begin(&args.game, Some(&folders), &settings).expect("a beginning");
    let cache = Folders::at(&home.join("forms")).expect("a folder").cache;
    Trial::new(name, begin, Some(cache)).expect("a game")
}

#[test]
fn a_guest_sets_a_route_once_they_may() {
    let home = tempfile::tempdir().expect("a folder");
    let file = home.path().join("link");
    let (folder, written) = (home.path().to_owned(), file.clone());
    let host = move || {
        let line = [
            "--host",
            "--reach",
            "localhost",
            "--scenery",
            "testowo_jazda.scn",
            "--on-foot",
        ];
        let mut host = game(&folder, "Host", &line);
        host.act(Act::Watch(MAP));
        let script = format!("write {}\npeople 1 90\ngrant 60\ngrant 60", written.display());
        host.play(&script).expect("the guest came and asked");
        let routes = |trial: &Trial| {
            let map = trial.scene().facts.map.as_ref();
            map.map_or(0, |map| map.moment.dispatched().routes.len())
        };
        let may = |trial: &Trial| {
            let map = trial.scene().facts.map.as_ref();
            map.map(|map| (map.may.has(Permission::Signals), map.tools.instructs))
        };
        host.until(60.0, "its map", |trial| may(trial).is_some())
            .expect("a map");
        assert_eq!(may(&host), Some((true, true)), "the host may all of it");
        host.until(60.0, "the route of the guest", |trial| routes(trial) == 1)
            .expect("a route");
        host.until(60.0, "it was taken back", |trial| routes(trial) == 0)
            .expect("none");
        host.play("hear done 60\nwait 0.5").expect("the guest is done");
    };
    let thread = std::thread::Builder::new().stack_size(16 << 20);
    let host = thread.spawn(host).expect("a thread");
    let until = Instant::now() + Duration::from_secs(120);
    let link = loop {
        match std::fs::read_to_string(&file) {
            Ok(link) if link.starts_with("ruszyna://") => break link,
            _ => assert!(
                Instant::now() < until && !host.is_finished(),
                "the host doesn't open"
            ),
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut guest = game(home.path(), "Guest", &["--join", &link]);
    guest.play("people 1 30").expect("the host is there");
    guest.act(Act::Watch(MAP));
    let may = |trial: &Trial| {
        let map = trial.scene().facts.map.as_ref();
        map.map(|map| (map.may.has(Permission::Signals), map.tools.instructs))
    };
    guest
        .until(60.0, "the map", |trial| may(trial).is_some())
        .expect("a map");
    // as they came in they may not, and the host refuses one who asks all the same
    assert_eq!(may(&guest), Some((false, false)));
    let facts = guest.scene().facts.map.clone().expect("the map");
    let order = RouteOrder::Set {
        kind: rsz_sim::signals::RouteKind::Train,
        from: signal(&facts, "te_b_a").0,
        to: rsz_sim::signals::RouteGoal::Signal(signal(&facts, "te_b_tm1").0),
        via: None,
    };
    let action = Box::new(Action::Route(order));
    guest.act(Act::Do { action, afar: true });
    guest
        .until(20.0, "a refusal", |trial| {
            trial.said.iter().any(|(key, _)| key == "sim.refused.not_allowed")
        })
        .expect("a refusal");
    // a moderator and a dispatcher may, but neither has the tools of the instructor
    for role in [Player::Moderator, Player::Dispatcher] {
        guest.act(Act::Session(SessionAct::AskRole(role)));
        guest
            .until(60.0, "the role", |trial| {
                let given =
                    |session: &crate::session::SessionScene| session.permissions == role.permissions();
                trial.session().is_some_and(given) && may(trial) == Some((true, false))
            })
            .expect("the role");
    }
    sets_a_route_and_takes_it_back(&mut guest);
    guest.play("say done\nwait 0.5\nleave").expect("they leave");
    host.join().expect("the host saw it all");
}

/// What the thread of the world does for the map, and for an obstacle which is put down. Run by hand:
/// `cargo test -p rsz-app --lib screens::map::tests::how_long -- --ignored --nocapture`.
#[test]
#[ignore = "measures"]
fn how_long_it_takes() {
    let mut runner = alone();
    let mean = |runner: &mut Runner| {
        let clock = Instant::now();
        for _ in 0..600 {
            Playing::go(runner);
        }
        clock.elapsed().as_secs_f64() * 1000.0 / 600.0
    };
    let closed = mean(&mut runner);
    let mut window = Window::default();
    Playing::act(&mut runner, Act::Watch(MAP));
    window.until(&mut runner, "the map", |_| true);
    let open = mean(&mut runner);
    let facts = Runner::scene(&runner).facts.map.clone().expect("the map");
    let ends = [signal(&facts, "te_b_a").0, signal(&facts, "te_b_tm1").0];
    facts.book.ask(Asked {
        route: Some((ends[0], RouteEnd::Signal(ends[1]))),
        thing: None,
    });
    let choosing = mean(&mut runner);
    eprintln!(
        "0.05 s of the world: {closed:.3} ms, with the map {open:.3} ms, and with a route chosen {choosing:.3} ms"
    );
    let obstacle = rsz_sim::signals::Obstacle {
        number: 1,
        name: "Car".into(),
        model: "node -1 0 none model 0 0 0 0 testowo/naped.t3d none endmodel".into(),
        position: DVec3::ZERO,
        hit: false,
    };
    let clock = Instant::now();
    let place = obstacle.place(&facts.book.scenery.files);
    eprintln!(
        "the model of an obstacle: {:.3} ms",
        clock.elapsed().as_secs_f64() * 1000.0
    );
    assert!(place.is_some());
}

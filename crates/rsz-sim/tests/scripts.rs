// SPDX-License-Identifier: MPL-2.0
//! What the Lua scripts of a scenery may take of a running simulation.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::{Happening, Rules, Saved, Simulation};
use rsz_vfs::{Layer, LayerSource, Vfs};

const TRACK: &str = "node -1 0 tor1 track normal 100 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
     0 0 0 0  0 0 0  0 0 0  0 0 100 0  0 endtrack\n";

/// A scenery with this script.
fn scenery(name: &str, script: &str) -> Arc<Content> {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("scripts-{name}"));
    // of an earlier run
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("scenery")).expect("a folder for tests");
    let main = format!("time 10:00 6:00 19:30 endtime\n{TRACK}lua test.lua\nFirstInit\n");
    for (file, text) in [("made.scn", main.as_str()), ("test.lua", script)] {
        std::fs::write(root.join("scenery").join(file), text).expect("it can be written");
    }
    let content = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/testowo");
    let layer = Layer::scan(LayerSource::installation(content)).expect("the content is there");
    let above = Layer::scan(LayerSource::addon("made", root)).expect("it was just written");
    let files = Vfs::new(vec![Arc::new(layer), Arc::new(above)]).expect("two layers");
    let wish = Wish {
        scenery: "made.scn".into(),
        ground: GroundDetail::None,
        vehicle_models: false,
        ..Wish::default()
    };
    Content::load(files, &wish, &Watch::new()).expect("it can be read")
}

/// What the scripts wrote since the last time: the lines of `print`, and the errors.
fn told(simulation: &mut Simulation) -> (Vec<String>, Vec<String>) {
    let (mut lines, mut errors) = (Vec::new(), Vec::new());
    for happening in simulation.take_happenings() {
        if let Happening::Script { error, text } = happening {
            if error { &mut errors } else { &mut lines }.push(text);
        }
    }
    (lines, errors)
}

/// Counts the warnings about scripts.
struct Warnings(Arc<AtomicU32>);

impl tracing::Subscriber for Warnings {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        *metadata.level() == tracing::Level::WARN && metadata.target().ends_with("::scripts")
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, _: &tracing::Event<'_>) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

/// An event which sets itself off for a time long past, and works for a while each time, with three others.
const GREEDY: &str = "local ev = eu07.events
    runs = 0
    local greedy
    greedy = ev.event_create('greedy', 1, 0, function()
        runs = runs + 1
        for i = 1, 300000 do end
        ev.event_dispatch(greedy, nil, -1000)
    end)
    ev.event_dispatch(greedy)
    for i = 1, 3 do
        local other = ev.event_create('other' .. i, 1, 0, function() print(i .. ' after ' .. runs) end)
        ev.event_dispatch(other, nil, i / 1000)
    end";

#[test]
fn an_event_which_never_ends_leaves_time_for_the_step_and_the_others() {
    let warnings = Arc::new(AtomicU32::new(0));
    let _guard = tracing::subscriber::set_default(Warnings(Arc::clone(&warnings)));
    let mut simulation = Simulation::new(&scenery("greedy", GREEDY), Rules::default());
    let mut lines = Vec::new();
    // the events come after a second, 50 steps
    for _ in 0..60 {
        simulation.step();
        let (more, errors) = told(&mut simulation);
        assert_eq!(errors, [""; 0]);
        lines.extend(more);
    }
    let order: Vec<_> = lines.iter().filter_map(|line| line.split(' ').next()).collect();
    assert_eq!(order, ["1", "2", "3"], "each once, in the order of their times");
    // a step takes 5 million instructions at most, and once so many are done
    let runs = lines[0]
        .rsplit(' ')
        .next()
        .and_then(|runs| runs.parse::<u32>().ok());
    assert!(
        runs.is_some_and(|runs| runs <= 2 * (5_000_000 / 300_000 + 1)),
        "{lines:?}"
    );
    assert_eq!(warnings.load(Ordering::Relaxed), 1);

    // a game saved in the middle of it goes on
    let bytes = simulation
        .save()
        .and_then(|saved| saved.to_bytes())
        .expect("it can be saved");
    let saved = Saved::from_bytes(&bytes).expect("and read");
    let mut again = Simulation::restore(simulation.content(), &saved).expect("and gone on from");
    again.step();
}

#[test]
fn trainsets_which_wait_have_a_limit() {
    // many short ones, and fewer whose texts are long
    for (name, text, count) in [("many", "'x'", 5000), ("long", "('x'):rep(65000)", 1000)] {
        let script = format!("for i = 1, {count} do eu07.events.spawn_trainset({text}) end");
        let mut simulation = Simulation::new(&scenery(name, &script), Rules::default());
        let (_, errors) = told(&mut simulation);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(
            errors[0].starts_with("spawn_trainset: some are left out"),
            "{errors:?}"
        );
    }
}

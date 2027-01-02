// SPDX-License-Identifier: MPL-2.0
//! Responses as text, for the command line and for logs.

use super::{
    DriveView, Event, ProfileView, RecordResponse, Response, SceneryView, SettingsView, State, TrainView,
};
use crate::addons::{AddonCheck, AddonsView, PlanView, RelationKind};
use crate::classic::ClassicPlan;
use crate::devices::DevicesView;
use crate::diagnosis::Diagnosis;
use crate::find::Found;
use crate::play::Ended;
use crate::program::ProgramState;
use crate::saves::SaveKind;
use crate::settings::Setting;
use crate::system::size;
use crate::text::{Language, Level, Message, Notice, Value, say};
use crate::train::Car;

/// Lines of text in one language.
struct Page {
    language: Language,
    text: String,
}

impl Page {
    fn line(&mut self, line: impl AsRef<str>) {
        self.text.push_str(line.as_ref().trim_end());
        self.text.push('\n');
    }

    fn if_none<T>(&mut self, list: &[T]) {
        if list.is_empty() {
            self.say(say!("show.nothing"));
        }
    }

    fn say(&mut self, message: Message) {
        let text = message.text(self.language).to_owned();
        self.line(text);
    }

    fn of(&self, message: &Message) -> String {
        message.text(self.language).to_owned()
    }

    fn notices(&mut self, notices: &[Notice]) {
        for notice in notices {
            self.notice("", notice);
        }
    }

    fn notice(&mut self, indent: &str, notice: &Notice) {
        let mark = match notice.level {
            Level::Note => "[i]",
            Level::Warning => "[!]",
            Level::Fault => "[X]",
        };
        let text = notice.message.text(self.language).to_owned();
        self.line(format!("{indent}{mark} {text}"));
    }

    fn list<T: AsRef<str>>(&mut self, heading: Message, items: &[T]) {
        if !items.is_empty() {
            self.say(heading);
            for item in items.iter().take(20) {
                self.line(format!("  {}", item.as_ref()));
            }
            if items.len() > 20 {
                self.say(say!("show.more", count = items.len() - 20));
            }
        }
    }
}

fn tonnes(kilograms: f64) -> Value {
    Value::Decimal(kilograms / 1000.0, 1)
}

/// A response as text in this language. Everything a person needs is in it, and more is in its JSON.
pub fn show(response: &Response, language: Language) -> String {
    let mut page = Page {
        language,
        text: String::new(),
    };
    let out = &mut page;
    match response {
        Response::State(state) => show_state(state, out),
        Response::Texts(texts) => texts
            .iter()
            .for_each(|text| out.line(format!("{} = {}", text.key, text.text(language)))),
        Response::Games(games) if games.is_empty() => out.say(say!("error.no_game")),
        Response::Games(games) => games.iter().for_each(|game| show_game(game, out)),
        Response::Library(library) => {
            out.say(say!(
                "show.library",
                sceneries = library.sceneries,
                trains = library.drivable,
                vehicles = library.vehicles,
                skins = library.skins,
                time = library.milliseconds
            ));
            for kind in &library.kinds {
                out.line(format!("  {}: {}", kind.name.text(language), kind.count));
            }
            out.notices(&library.notices);
        }
        Response::Duties(duties) => {
            out.if_none(duties);
            for duty in duties {
                let (hour, minute) = duty.departs.unwrap_or_default();
                let route = duty.route.as_ref().map(|(from, to)| format!("{from} - {to}"));
                let about = || {
                    duty.about
                        .text(language)
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .to_owned()
                };
                out.line(format!(
                    "{hour:02}:{minute:02}  {:<10} {:<28} {}",
                    duty.number.as_deref().unwrap_or("-"),
                    duty.scenery,
                    route.unwrap_or_else(about)
                ));
            }
        }
        Response::Portrait(portrait) => out.line(portrait.file.to_string_lossy()),
        Response::Photos(photos) => {
            out.if_none(photos);
            for photo in photos {
                out.line(&photo.path);
            }
        }
        Response::Sceneries(rows) => {
            out.if_none(rows);
            for row in rows {
                out.line(format!(
                    "{:<32} {:>4}  {}",
                    row.file,
                    row.drivable,
                    row.title.text(language)
                ));
            }
        }
        Response::Scenery(scenery) => show_scenery(scenery, out),
        Response::Timetable(timetable) => {
            out.line(format!(
                "{} {}: {} - {}",
                timetable.category, timetable.train, timetable.from.written, timetable.to.written
            ));
            for stop in &timetable.stops {
                let clock = |clock: Option<rsz_scenery::timetable::Clock>| {
                    clock
                        .map(|clock| format!("{:02}:{:04.1}", clock.hour, clock.minute))
                        .unwrap_or_default()
                };
                let (arrival, departure) = (clock(stop.arrival), clock(stop.departure));
                out.line(format!(
                    "{:>8.3}  {arrival:>7}  {departure:>7}  {}",
                    stop.km, stop.station.written
                ));
            }
        }
        Response::Document(document) => match &document.text {
            Some(text) => out.line(text),
            None => out.line(document.file.display().to_string()),
        },
        Response::Vehicles(found) => {
            for hit in &found.hits {
                out.line(format!("{:<36} {:<28} {}", hit.id, hit.skin.name, hit.skin.group));
            }
            out.say(say!("show.found", shown = found.hits.len(), total = found.total));
        }
        Response::VehicleSeries(series) => series.iter().for_each(|series| {
            out.line(format!(
                "{:<24} {:>5}  {}",
                series.name, series.count, series.example.id
            ))
        }),
        Response::Vehicle(vehicle) => {
            out.line(&vehicle.id);
            if let Some(facts) = &vehicle.facts {
                out.say(say!(
                    "show.facts",
                    mass = tonnes(facts.mass),
                    length = Value::Decimal(facts.length, 1),
                    speed = Value::Decimal(facts.max_speed, 0),
                    power = Value::Decimal(facts.power, 0)
                ));
                if !facts.loads.is_empty() {
                    let most = Value::Decimal(facts.max_load.into(), 0);
                    out.say(say!("show.loads", loads = facts.loads.join(", "), most = most));
                }
            }
            out.list(
                say!("show.skins"),
                &vehicle.skins.iter().map(|skin| &skin.name).collect::<Vec<_>>(),
            );
        }
        Response::File(path) => out.line(path.display().to_string()),
        Response::Train(train) => show_train(train, out),
        Response::TrainRoom(room) => {
            out.line(room.map_or_else(|| "-".to_owned(), |room| format!("{room:.0} m")))
        }
        Response::SavedTrains(trains) => {
            out.if_none(trains);
            for train in trains {
                out.line(format!(
                    "{:<28} {:>3}  {}",
                    train.id,
                    train.cars.len(),
                    train.name
                ));
            }
        }
        Response::Saves(saves) => {
            out.if_none(saves);
            for save in saves {
                let header = &save.header;
                let name = match header.kind {
                    _ if !header.name.is_empty() => Message::plain(&header.name),
                    SaveKind::Automatic => say!("show.automatic"),
                    SaveKind::ByHand => say!("show.unnamed"),
                };
                out.say(say!(
                    "show.save",
                    id = &save.id,
                    name = name,
                    scenery = &header.scenery,
                    time = header.time.unwrap_or_default().to_string(),
                    km = Value::Decimal(header.kilometres, 1)
                ));
                save.fault.iter().for_each(|fault| out.notice("  ", fault));
            }
        }
        Response::Addons(addons) => show_addons(addons, out),
        Response::Plan(plan) => show_plan(plan, out),
        Response::Check(check) => show_check(check, out),
        Response::Ended(None) => out.say(say!("show.runs_on")),
        Response::Ended(Some(ended)) => show_ended(ended, out),
        Response::Checked(notices) => {
            if notices.is_empty() {
                out.say(say!("show.ready"));
            }
            out.notices(notices);
        }
        Response::CommandLine(words) => {
            let quoted = words.iter().map(|word| {
                if word.contains([' ', '"']) {
                    format!("{word:?}")
                } else {
                    word.clone()
                }
            });
            out.line(quoted.collect::<Vec<_>>().join(" "));
        }
        Response::ClassicPlan(plan) => show_classic_plan(plan, out),
        Response::ClassicUndone { undone, message } => {
            out.say(message.clone());
            undone.left.iter().for_each(|path| out.line(format!("  {path}")));
            if let Some(folder) = &undone.left_folder {
                out.say(say!("show.left_folder", path = folder.display()));
            }
        }
        Response::Settings(view) => show_settings(view, out),
        Response::FoundSettings(settings) => settings.iter().for_each(|setting| show_setting(setting, out)),
        Response::Imported(imported) => {
            out.say(say!(
                "show.imported",
                count = imported.settings.len(),
                files = imported.files.join(", ")
            ));
            imported
                .settings
                .iter()
                .for_each(|id| out.line(format!("  {id}")));
            out.notices(&imported.notices);
        }
        Response::Program(view) => {
            let state = match view.state {
                ProgramState::Loose => say!("show.program.loose"),
                ProgramState::Portable => say!("show.program.portable"),
                ProgramState::Installed => say!("show.program.installed"),
            };
            out.say(say!(
                "show.program",
                version = &view.version,
                state = state,
                path = view.folder.display()
            ));
            if let Some(previous) = &view.previous {
                out.say(say!("show.program.previous", version = previous));
            }
            out.notices(&view.notices);
        }
        Response::Update(update) => out.say(say!(
            "show.update",
            version = &update.version,
            commit = &update.commit,
            size = size(update.bytes)
        )),
        Response::Updates(view) => match (&view.offer, view.checked) {
            (Some(offer), _) => {
                out.say(say!(
                    "show.updates.offer",
                    version = &offer.version,
                    size = size(offer.bytes),
                    here = &view.version,
                    page = &offer.page
                ));
                if offer.ready {
                    out.say(say!("show.updates.ready"));
                }
            }
            (None, Some(_)) => out.say(say!("show.updates.newest", version = &view.version)),
            (None, None) => out.say(say!("show.updates.unknown", version = &view.version)),
        },
        Response::Removed(message) => out.say(message.clone()),
        Response::Devices(view) => show_devices(view, out),
        Response::Pressed(None) => out.say(say!("show.nothing")),
        Response::Pressed(Some(press)) => {
            out.line(format!("{}: {}", press.device, press.name.text(language)))
        }
        Response::Keys(keys) => {
            for row in &keys.rows {
                let labels = row
                    .keys
                    .iter()
                    .map(|key| key.label.text(language))
                    .collect::<Vec<_>>()
                    .join(", ");
                out.line(format!(
                    "{:<28} {:<24} {}",
                    row.action,
                    labels,
                    row.name.text(language)
                ));
            }
            for collision in &keys.collisions {
                let actions = collision
                    .actions
                    .iter()
                    .map(|action| action.text(language))
                    .collect::<Vec<_>>()
                    .join(", ");
                let key = collision.key.label.clone();
                let message = say!("show.collision", key = key, actions = actions);
                out.notice(
                    "",
                    &Notice {
                        level: Level::Warning,
                        message,
                    },
                );
            }
        }
        Response::Profile(profile) => show_profile(profile, out),
        Response::Servers { servers, notices } => {
            if notices.is_empty() {
                out.if_none(servers);
            }
            for server in servers {
                out.line(format!("{}  {}", server.invitation, server.name));
            }
            out.notices(notices);
        }
        Response::Session { comparison, .. } => {
            comparison.lines(language).iter().for_each(|line| out.line(line))
        }
        Response::Hardware(view) => {
            view.hardware
                .lines()
                .iter()
                .for_each(|line| out.line(line.trim_start_matches("hardware: ")));
            out.say(view.reason.clone());
            out.notices(&view.notices);
        }
        Response::Diagnosis(diagnosis) => show_diagnosis(diagnosis, out),
        Response::Report(text) => out.line(text),
        Response::Log(None) => out.say(say!("show.no_log")),
        Response::Log(Some(log)) => {
            log.lines.iter().for_each(|line| out.line(line));
            out.list(say!("show.errors", count = log.errors.len()), &log.errors);
        }
    }
    page.text
}

/// The answer to a request about drives, recordings or crashes, as text.
pub fn show_record(response: &RecordResponse, language: Language) -> String {
    let mut page = Page {
        language,
        text: String::new(),
    };
    let out = &mut page;
    match response {
        RecordResponse::Drive(drive) => show_drive(drive, out),
        RecordResponse::Rules(rules) => {
            for (number, rule) in rules.iter().enumerate() {
                out.line(format!("{:>2}. {}", number + 1, rule.text(language)));
            }
        }
        RecordResponse::File(path) => out.line(path.display().to_string()),
        RecordResponse::Recordings(view) => {
            out.if_none(&view.recordings);
            for one in &view.recordings {
                let drive = one.drive.as_deref().unwrap_or("-");
                out.line(format!(
                    "  {}  {:>9}  {drive:<12}  {}",
                    one.began,
                    size(one.bytes),
                    one.name
                ));
            }
            out.say(say!(
                "show.recordings",
                count = view.recordings.len(),
                size = size(view.bytes),
                most = view.most,
                most_size = size(view.most_bytes)
            ));
        }
        RecordResponse::Crashes(crashes) => {
            out.if_none(crashes);
            for one in crashes {
                let what = match (&one.note, one.code) {
                    (Some(note), _) => note.message.lines().next().unwrap_or_default().to_owned(),
                    (None, Some(code)) => format!("0x{:08X}", code as u32),
                    (None, None) => format!("{:?}", one.mark.phase),
                };
                out.line(format!("  {}  {}  {what}", one.id, crate::date::stamp(one.at)));
            }
        }
        RecordResponse::Text(text) => out.line(text),
    }
    page.text
}

fn show_drive(drive: &DriveView, out: &mut Page) {
    let log = &drive.details.log;
    out.line(format!("{}  {}", log.scenery, log.trains.join(", ")));
    let km = Value::Decimal(log.kilometres, 1);
    let speed = Value::Decimal(log.top_speed_kmh.into(), 0);
    let minutes = (log.moving_seconds / 60.0).round() as u64;
    out.say(say!("show.drive", km = km, minutes = minutes, speed = speed));
    match drive.details.score {
        Some(score) => out.say(say!("show.mark", score = Value::Decimal(score, 0))),
        None => out.say(say!("show.no_mark")),
    }
    let language = out.language;
    for lost in &drive.details.lost {
        let points = say!("plain", text = Value::Decimal(-lost.points, 1));
        out.line(format!(
            "  {:>6}  {}",
            points.text(language),
            lost.rule.text(language)
        ));
    }
    for event in &drive.details.events {
        let second = event.second_of_day.rem_euclid(86_400.0) as u32;
        let km = say!("plain", text = Value::Decimal(event.km, 1));
        out.line(format!(
            "  {:02}:{:02}:{:02}  {:>7} km  {}",
            second / 3600,
            second / 60 % 60,
            second % 60,
            km.text(language),
            event.text.text(language)
        ));
    }
}

/// An event in a line.
pub fn show_event(event: &Event, language: Language) -> String {
    match event {
        Event::Progress {
            text,
            done,
            total: total @ 1..,
            item,
        } if *done > 0 => {
            format!(
                "{} {} %  {item}",
                text.text(language),
                done.saturating_mul(100) / total
            )
        }
        Event::Progress { text, item, .. } => format!("{} {item}", text.text(language)),
        Event::Started { process, notices } => {
            let mut page = Page {
                language,
                text: String::new(),
            };
            page.say(say!("show.started", process = *process));
            page.notices(notices);
            page.text.trim_end().to_owned()
        }
        Event::Invitation(invitation) => {
            let code = invitation.code.clone().unwrap_or_else(|| "-".to_owned());
            say!("show.invitation", code = code, link = &invitation.link)
                .text(language)
                .to_owned()
        }
        Event::HostAsked {} => say!("show.host_asked").text(language).to_owned(),
    }
}

fn show_state(state: &State, out: &mut Page) {
    out.line(format!("RuSzyna {}", state.version));
    match &state.game {
        Some(game) => show_game(&game.found, out),
        None => out.say(say!("error.no_game")),
    }
    if !state.can_play {
        out.notice(
            "",
            &Notice {
                level: Level::Fault,
                message: say!("play.no_program"),
            },
        );
    }
    if !state.player.name.is_empty() {
        out.say(say!("show.player", name = &state.player.name));
    }
    out.say(say!("show.home", path = state.home.display()));
    if let Some(crash) = &state.crash {
        out.say(say!("show.crash", message = &crash.message, place = &crash.place));
    }
    if state.safe_mode != crate::run::SafeMode::Off {
        out.say(say!("show.safe_mode", word = state.safe_mode.word()));
    }
    out.notices(&state.notices);
}

fn show_game(found: &Found, out: &mut Page) {
    let unknown = out.of(&say!("show.unknown"));
    let version = found.check.version.line().unwrap_or(unknown);
    out.say(say!(
        "show.game",
        path = found.root.display(),
        version = version,
        sceneries = found.check.sceneries
    ));
    for finding in &found.check.findings {
        out.notice("  ", finding);
    }
}

fn show_scenery(scenery: &SceneryView, out: &mut Page) {
    let language = out.language;
    out.line(format!("{} ({})", scenery.title.text(language), scenery.file));
    out.line(scenery.description.text(language));
    if let Some(addon) = &scenery.addon {
        out.say(say!("show.from_addon", id = addon));
    }
    for document in &scenery.documents {
        out.line(format!("  {}  {}", document.path, document.label));
    }
    for (number, row) in scenery
        .trains
        .iter()
        .enumerate()
        .filter(|(_, row)| row.train.drivable)
    {
        let name = row.train.timetable.clone().unwrap_or_else(|| "-".to_owned());
        let figures = say!(
            "show.train",
            number = number + 1,
            name = name,
            vehicles = row.train.cars.len(),
            mass = tonnes(row.mass + row.load),
            length = Value::Decimal(row.length, 0)
        );
        out.say(figures);
        for line in row
            .train
            .description
            .text(language)
            .lines()
            .chain(row.train.task.text(language).lines())
        {
            out.line(format!("     {line}"));
        }
        if row.unknown > 0 {
            let message = say!("show.unknown_vehicles", count = row.unknown);
            out.notice(
                "     ",
                &Notice {
                    level: Level::Warning,
                    message,
                },
            );
        }
    }
    let others = scenery.trains.iter().filter(|row| !row.train.drivable).count();
    if others > 0 {
        out.say(say!("show.other_trains", count = others));
    }
}

fn car_line(car: &Car) -> String {
    let load = car
        .load
        .as_ref()
        .map(|load| format!("  {} {}", load.count, load.kind))
        .unwrap_or_default();
    let turned = if car.turned { " <" } else { "" };
    format!(
        "{} ({}/{} {}){turned}{load}",
        car.name,
        car.folder,
        car.model,
        car.skin.as_deref().unwrap_or("none")
    )
}

fn show_train(train: &TrainView, out: &mut Page) {
    let report = &train.report;
    for (place, car) in train.cars.iter().enumerate() {
        out.line(format!("{:>3}. {}", place + 1, car_line(car)));
        for notice in report.cars.get(place).into_iter().flat_map(|car| &car.notices) {
            out.notice("     ", notice);
        }
        for notice in report
            .joints
            .get(place)
            .into_iter()
            .flat_map(|joint| &joint.notices)
        {
            out.notice("     ", notice);
        }
    }
    out.say(say!(
        "show.figures",
        mass = tonnes(report.mass),
        load = tonnes(report.load),
        length = Value::Decimal(report.length, 1),
        speed = report
            .max_speed
            .map_or_else(|| Value::from("-"), |speed| Value::Decimal(speed, 0)),
        power = Value::Decimal(report.power, 0)
    ));
    out.notices(&report.notices);
}

fn show_devices(view: &DevicesView, out: &mut Page) {
    let on = |on: bool| if on { say!("show.on") } else { say!("show.off") };
    for pad in &view.pads {
        let name = match &pad.device {
            Some(name) => Message::plain(name),
            None => say!("show.other_pads"),
        };
        match (&pad.device, pad.connected) {
            (None, _) => out.say(name),
            (_, true) => out.say(say!("show.pad", name = name, state = say!("show.connected"))),
            (_, false) => out.say(say!("show.pad", name = name, state = say!("show.not_connected"))),
        }
        for row in pad.buttons.iter().filter(|row| row.action.is_some()) {
            let does = row.action.iter().map(|action| action.name.text(out.language));
            let does = does.collect::<String>();
            out.line(format!(
                "    {:<14} {:<32} {does}",
                row.button,
                row.name.text(out.language)
            ));
        }
        for row in &pad.axes {
            let with = row
                .with
                .iter()
                .map(|with| format!(" + {}", with.text(out.language)));
            let name = row.name.text(out.language).to_owned() + &with.collect::<String>();
            out.line(format!(
                "    {:<14} {name:<50} {}",
                row.axis,
                row.does.text(out.language)
            ));
        }
    }
    let (desk, head, motion) = (&view.desk, &view.head, &view.motion);
    let port = if desk.port.is_empty() { "-" } else { &desk.port };
    out.say(say!(
        "show.desk",
        state = on(desk.enabled),
        port = port,
        baud = desk.baud
    ));
    let port = head.port.map_or_else(|| "-".to_owned(), |port| port.to_string());
    out.say(say!("show.head", state = on(head.enabled), port = port));
    let address = if motion.address.is_empty() {
        "-"
    } else {
        &motion.address
    };
    out.say(say!(
        "show.motion",
        state = on(motion.enabled),
        address = address,
        port = motion.port
    ));
    out.notices(&view.notices);
}

fn show_addons(view: &AddonsView, out: &mut Page) {
    if view.addons.is_empty() {
        out.say(say!("show.no_addons"));
    }
    for addon in &view.addons {
        let mark = if addon.enabled { "+" } else { "-" };
        out.line(format!(
            "{mark} {:<28} {:<10} {} ({})",
            addon.id,
            addon.version,
            addon.name,
            size(addon.size)
        ));
        for notice in &addon.notices {
            out.notice("    ", notice);
        }
    }
    if view.hidden + view.harmless > 0 {
        out.say(say!(
            "show.overlaps",
            hidden = view.hidden,
            harmless = view.harmless
        ));
        for overlap in view
            .overlaps
            .iter()
            .filter(|overlap| !overlap.same && !overlap.merged)
            .take(10)
        {
            out.line(format!("  {}: {}", overlap.path, overlap.addons.join(" < ")));
        }
    }
    out.notices(&view.notices);
}

fn show_plan(plan: &PlanView, out: &mut Page) {
    let relation = match plan.relation {
        RelationKind::New => say!("relation.new"),
        RelationKind::Update => say!(
            "relation.update",
            from = plan.installed.clone().unwrap_or_default()
        ),
        RelationKind::Same => say!("relation.same"),
        RelationKind::Downgrade => say!(
            "relation.downgrade",
            from = plan.installed.clone().unwrap_or_default()
        ),
    };
    let name = format!("{} {}", plan.name, plan.version);
    out.line(format!("{} ({}): {}", name.trim(), plan.id, out.of(&relation)));
    let kinds: Vec<String> = plan.kinds.iter().map(|kind| out.of(kind)).collect();
    out.say(say!(
        "show.plan",
        kinds = kinds.join(", "),
        files = plan.files,
        size = size(plan.size)
    ));
    out.list(say!("show.sceneries"), &plan.sceneries);
    out.list(say!("show.vehicles"), &plan.vehicles);
    out.list(say!("show.roots"), &plan.roots);
    let conflicts: Vec<String> = plan
        .conflicts
        .iter()
        .filter(|conflict| !conflict.merged)
        .map(|conflict| {
            format!(
                "{} < {}",
                conflict.path,
                conflict.addon.as_deref().unwrap_or("MaSzyna")
            )
        })
        .collect();
    out.list(say!("show.conflicts", count = plan.conflict_count), &conflicts);
    for script in plan.scripts.iter().filter(|script| !script.in_game) {
        out.say(say!(
            "show.script",
            path = &script.path,
            language = &script.language,
            size = script.size
        ));
        for line in script.text.iter().flat_map(|text| text.lines()) {
            out.line(format!(
                "    | {}",
                line.replace(|letter: char| letter.is_control() && letter != '\t', "?")
            ));
        }
    }
    if plan.asks_for_scripts {
        out.say(say!("show.script_consent", mark = &plan.scripts_seen));
    }
    out.notices(&plan.notices);
    if plan.more_notices > 0 {
        out.say(say!("show.more", count = plan.more_notices));
    }
}

fn show_check(check: &AddonCheck, out: &mut Page) {
    for file in &check.files {
        out.notice("", file);
    }
    for group in &check.faults {
        out.notice(
            "",
            &Notice {
                level: group.level,
                message: group.title.clone(),
            },
        );
        for place in group.places.iter().take(3) {
            let detail = match out.of(&place.said) {
                detail if detail.is_empty() => detail,
                detail => format!(" [{detail}]"),
            };
            let line = if place.line > 0 {
                format!(":{}", place.line)
            } else {
                String::new()
            };
            out.line(format!("      {}{line}{detail}", place.file));
        }
        if group.count > 3 {
            out.say(say!("show.more", count = group.count - 3));
        }
        let repair = out.of(&group.repair);
        out.line(format!("      -> {repair}"));
    }
    if check.fault_count > check.faults.len() {
        out.say(say!("show.more", count = check.fault_count - check.faults.len()));
    }
    out.notice("", &check.summary);
}

fn show_ended(ended: &Ended, out: &mut Page) {
    if !ended.failed {
        out.say(say!("show.ended", minutes = ended.seconds / 60));
    }
    out.notices(&ended.notices);
    if let Some(crash) = &ended.crash {
        out.say(say!("show.crash", message = &crash.message, place = &crash.place));
    }
    if ended.safe_mode != crate::run::SafeMode::Off {
        out.say(say!("show.safe_mode", word = ended.safe_mode.word()));
    }
}

fn show_classic_plan(plan: &ClassicPlan, out: &mut Page) {
    if plan.up_to_date {
        out.say(say!("show.classic_done", count = plan.addons.len()));
        return;
    }
    out.say(say!(
        "show.classic_plan",
        added = plan.added,
        replaced = plan.replaced,
        size = size(plan.bytes)
    ));
    out.list(say!("show.merged"), &plan.merged);
    out.list(say!("show.scripts"), &plan.scripts);
    out.notices(&plan.notices);
    out.say(say!("show.consent", path = plan.game.display()));
}

fn show_setting(setting: &Setting, out: &mut Page) {
    let changed = if setting.value == setting.usual { " " } else { "*" };
    // null stands for "by the quality"
    let value = if setting.value.is_null() {
        out.of(&say!("show.by_quality"))
    } else {
        setting.value.to_string()
    };
    let name = out.of(&setting.name);
    out.line(format!("{changed} {:<32} {:<14} {name}", setting.id, value));
}

fn show_settings(view: &SettingsView, out: &mut Page) {
    for section in &view.sections {
        out.say(section.name.clone());
        section
            .settings
            .iter()
            .for_each(|setting| show_setting(setting, out));
    }
    out.say(view.reason.clone());
    out.notices(&view.notices);
}

fn show_profile(profile: &ProfileView, out: &mut Page) {
    if !profile.player.name.is_empty() {
        out.say(say!("show.player", name = &profile.player.name));
    }
    let sums = &profile.statistics;
    let time = format!("{}:{:02}", sums.seconds / 3600, sums.seconds / 60 % 60);
    out.say(say!(
        "export.sum",
        drives = sums.drives,
        kilometres = Value::Decimal(sums.kilometres, 1),
        time = time
    ));
    for series in &sums.series {
        let level = out.of(&series.qualification.message());
        let score = Value::Decimal(series.score, 0);
        out.say(say!(
            "show.series",
            name = &series.name,
            level = level,
            km = Value::Decimal(series.kilometres, 1),
            score = score
        ));
        if let Some(next) = series.next {
            out.say(say!(
                "show.next_level",
                level = next.message(),
                km = Value::Decimal(series.kilometres_left, 1),
                drives = series.drives_left,
                score = Value::Decimal(series.score_needed, 0)
            ));
        }
    }
    for row in profile.drives.iter().take(20) {
        let drive = &row.drive;
        let series = drive
            .vehicle
            .as_ref()
            .map(|vehicle| vehicle.series.as_str())
            .unwrap_or_default();
        let length = drive
            .kilometres
            .map(|length| format!("{length:.1} km"))
            .unwrap_or_default();
        let score = row.score.map(|score| format!("{score:.0}")).unwrap_or_default();
        let began = crate::date::stamp(drive.began);
        out.line(format!(
            "  {}  {began}  {:<24} {series:<8} {length:>10} {score:>4}",
            drive.id, drive.scenery
        ));
    }
}

fn show_diagnosis(diagnosis: &Diagnosis, out: &mut Page) {
    if diagnosis.findings.is_empty() {
        out.say(say!("addons.check_good"));
    }
    for finding in &diagnosis.findings {
        out.notice("", &finding.notice);
        if let Some(offer) = &finding.repair {
            let word = serde_json::to_value(&offer.repair).unwrap_or_default();
            let word = |name: &str| {
                word.get(name)
                    .and_then(|word| word.as_str())
                    .unwrap_or_default()
                    .to_owned()
            };
            let command = format!("ruszyna repair {} {}", word("action"), word("id"));
            out.say(say!(
                "show.repair",
                text = offer.text.clone(),
                command = command.trim_end()
            ));
        }
    }
    if let Some(crash) = &diagnosis.crash {
        out.say(say!("show.crash", message = &crash.message, place = &crash.place));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_in_both_languages() {
        let notice = Notice {
            level: Level::Warning,
            message: say!("train.empty"),
        };
        let response = Response::Servers {
            servers: Vec::new(),
            notices: vec![notice],
        };
        let (pl, en) = (
            show(&response, Language::Polish),
            show(&response, Language::English),
        );
        assert!(pl.starts_with("[!] ") && en.starts_with("[!] ") && pl != en);
        let event = Event::Progress {
            text: say!("work.unpacking"),
            done: 1,
            total: 4,
            item: "a.dds".to_owned(),
        };
        assert_eq!(show_event(&event, Language::English), "Unpacking 25 %  a.dds");
        assert_eq!(show(&Response::Ended(None), Language::English).lines().count(), 1);
    }
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (drivingaid_panel) in what it tells
//! What a driver goes by, small in the lower right corner: the speed with the limit, what comes next, what is wrong, and where a handle
//! is that was just moved. The cab has the rest. The player chooses which parts there are, and may have the handles and the pressures as
//! rows too.

use rsz_core::glam::Vec2;
use rsz_launcher_core::text::{Language, Message};

use crate::screens::levers::{self, Moved};
use crate::screens::line::{self, What};
use crate::screens::panels::{Amount, Panels};
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::motion::MOVE;
use crate::ui::{Id, Role, Ui, palette};
use crate::world::running::facts::Facts;
use crate::world::running::facts::aid::AidFacts;
use crate::world::scene::DrivingScene;

/// So far from the edges of the picture everything stands, pixels at a scale of 1.
pub const MARGIN: f32 = 28.0;
/// Nothing in the corner is wider than this.
pub const WIDTH: f32 = 230.0;
/// The speed is told of as too high from so much over the limit on, km/h: nobody holds it to the tenth.
const OVER: f64 = 2.0;
/// How a train with a brake which isn't the best one slows down, m/s², and how long until its brakes hold, seconds.
const BRAKING: f64 = 0.4;
const UNTIL_BRAKED: f64 = 8.0;
/// How far a distance may tremble without its figures going to and fro, metres.
const PLAY: f64 = 0.3;

/// A number as the language writes it.
pub fn number(language: Language, value: f64, digits: usize) -> String {
    // a zero has no sign
    let value = if value.abs() < 0.5 * 10_f64.powi(-(digits as i32)) {
        0.0
    } else {
        value
    };
    let text = format!("{value:.digits$}").replace('-', "−");
    match language {
        Language::Polish => text.replace('.', ","),
        Language::English => text,
    }
}

/// A distance as one reads it: metres, and kilometres from one on.
pub fn distance(language: Language, metres: f64) -> String {
    if metres >= 1000.0 {
        format!("{} km", number(language, metres / 1000.0, 1))
    } else if metres >= 100.0 {
        // to the nearest 10 m, or the number would never stand still
        format!("{:.0} m", (metres / 10.0).round() * 10.0)
    } else {
        format!("{metres:.0} m")
    }
}

/// A label of the map in both languages.
pub fn label(label: &rsz_map::Label) -> Message {
    Message {
        key: label.key.to_owned(),
        pl: label.render(rsz_map::Language::Polish),
        en: label.render(rsz_map::Language::English),
    }
}

/// How the speed is against the limits.
fn speed_colour(driving: &DrivingScene) -> u32 {
    let speed = driving.speed.abs();
    let is_over = driving.limit.is_some_and(|limit| speed > limit + OVER);
    let is_soon = driving.next.is_some_and(|(next, away)| {
        let (now, then) = (speed / 3.6, next.max(0.0) / 3.6);
        let needed = now * UNTIL_BRAKED + (now * now - then * then) / (2.0 * BRAKING);
        now > then && away < needed
    });
    match (is_over, is_soon) {
        (true, _) => palette::STOP,
        (_, true) => palette::CAUTION,
        _ => palette::INK,
    }
}

/// The keys of what is wrong now, the most urgent first.
fn alarms(panels: &Panels, driving: &DrivingScene, aid: Option<&AidFacts>) -> Vec<&'static str> {
    let has = |of: fn(&AidFacts) -> bool| panels.alarms && aid.is_some_and(of);
    let has_no_leave = panels.ahead && driving.limit.is_some_and(|limit| limit < 1.0);
    [
        (has(|aid| aid.braked), "aid.alarm_braked"),
        (has(|aid| aid.vigilance), "aid.alarm_vigilance"),
        (has(|aid| aid.cab_signal), "aid.alarm_shp"),
        (has(|aid| aid.slips), "aid.alarm_slips"),
        (has_no_leave, "drive.stop"),
    ]
    .into_iter()
    .filter_map(|(on, key)| on.then_some(key))
    .collect()
}

/// What the corner is made of.
pub struct Shown<'s> {
    /// Which parts the player wants.
    pub panels: &'s Panels,
    /// The numbers of who drives.
    pub driving: &'s DrivingScene,
    /// What is known of the vehicle and of the line.
    pub facts: &'s Facts,
    /// The second of the world the picture shows.
    pub moment: f64,
    /// The handle which was moved last.
    pub moved: &'s Moved,
    /// Where it ends at the right, pixels.
    pub right: f32,
}

/// Draws the corner: the speed at its foot, over it what comes next, what is wrong, and the handle which was just moved. Returns how high
/// it reaches, or nothing if it isn't there.
pub fn show(ui: &mut Ui, shown: &Shown<'_>) -> Option<f32> {
    let (panels, driving, right) = (shown.panels, shown.driving, shown.right);
    if panels.aid == Amount::Off {
        return None;
    }
    let is_full = panels.aid == Amount::Full;
    let aid = shown.facts.aid.as_deref();
    let foot = ui.canvas.whole().max.y - ui.px(MARGIN);

    // the limit which holds now stands with the unit, small, and the figures before them
    let mut unit = ui.tr("drive.unit");
    if let Some(limit) = driving.limit.filter(|limit| *limit >= 1.0) {
        unit = format!("{limit:.0} {unit}");
    }
    let x = right
        - ui.write_at(
            Vec2::new(right, foot),
            Role::DATA,
            palette::INK,
            Align::Right,
            &unit,
        )
        - ui.px(7.0);
    let speed = number(ui.language(), driving.speed.abs().floor(), 0);
    let code = speed_colour(driving);
    ui.write_at(Vec2::new(x, foot), Role::SPEED, code, Align::Right, &speed);
    let mut top = foot - ui.capitals(Role::SPEED) - ui.px(10.0);

    if is_full {
        for (name, value) in levers::rows(ui, panels, driving, aid).iter().rev() {
            let name = ui.tr(name);
            top = slim(ui, right, top, None, &name, value);
        }
        top -= ui.px(6.0);
    }
    if let Some(facts) = shown.facts.ahead.as_deref().filter(|_| panels.ahead) {
        let coming = line::coming(
            &line::Shown {
                facts,
                moment: shown.moment,
                speed: driving.speed.abs(),
                vehicle: panels.obstacle,
            },
            if is_full { 3 } else { 2 },
        );
        // the nearest one is the lowest, next to the speed
        for (place, thing) in coming.iter().enumerate() {
            let words = match &thing.what {
                What::Word(key) => ui.tr(key),
                What::Limit(speed) => format!("{speed:.0}"),
                What::Station(name) => name.clone(),
            };
            let at = ui.motion.steady(Id::of(("ahead", place, &words)), thing.at, PLAY);
            let away = distance(ui.language(), at);
            let lamp = thing
                .lamp
                .map(|(code, blinks)| (code, if blinks && !ui.blink() { 0.0 } else { 1.0 }));
            top = if is_full {
                slim(ui, right, top, lamp, &words, &away)
            } else {
                next(ui, right, top, lamp, &words, &away)
            };
        }
    }
    let high = ui.px(Role::CONTROL.line);
    let wrong = alarms(panels, driving, aid).into_iter().next();
    if let Some(key) = wrong {
        let text = ui.tr(key);
        let part = ui.motion.appeared(Id::of(("alarm", key)), MOVE);
        said(ui, right, top - high, &text, None, part);
        top -= high + ui.px(2.0);
    } else if let Some(seconds) = aid.and_then(|aid| aid.exchange).filter(|_| panels.obstacle) {
        let text = format!("{} {seconds:.0} s", ui.tr("aid.exchange"));
        said(ui, right, top - high, &text, None, 1.0);
        top -= high + ui.px(2.0);
    }
    if let Some((name, left)) = shown.moved.now().filter(|_| !is_full && panels.levers) {
        let all = levers::handles(ui, driving, aid);
        if let Some((_, sign)) = all.iter().find(|(own, _)| *own == name) {
            let text = ui.tr(name);
            let part = ui.motion.appeared(Id::of(("moved", name)), MOVE);
            let part = part.min((left / f64::from(MOVE)).clamp(0.0, 1.0) as f32);
            said(ui, right, top - high, &text, Some(sign), part);
            top -= high + ui.px(2.0);
        }
    }
    Some(top)
}

/// Words which end at the right in a row at `top`, with something important after them.
fn said(ui: &mut Ui, right: f32, top: f32, text: &str, sign: Option<&str>, part: f32) {
    let (role, strong) = (Role::CONTROL, Role::DATA.strong());
    let high = ui.px(role.line);
    let mut row = Rect::new(right - ui.px(WIDTH - 20.0), top, ui.px(WIDTH - 20.0), high);
    let ink = colour(palette::INK, part);
    if let Some(sign) = sign {
        let own = ui.width(strong, sign).ceil() + 1.0;
        let place = row.cut_right(own);
        ui.write_in(place, strong, ink, Align::Right, sign);
        row.cut_right(ui.px(8.0));
    }
    let role = if sign.is_none() { role.strong() } else { role };
    ui.write_in(row, role, ink, Align::Right, text);
}

/// One line for what comes next: its lamp, what it is, how far. Its foot is at `foot`; returns its top.
fn next(ui: &mut Ui, right: f32, foot: f32, lamp: Option<(u32, f32)>, words: &str, away: &str) -> f32 {
    let high = ui.px(Role::CONTROL.line);
    let mut row = Rect::new(right - ui.px(WIDTH), foot - high, ui.px(WIDTH), high);
    let place = row.cut_right(ui.width(Role::DATA.strong(), away).ceil() + 1.0);
    ui.write(place, Role::DATA.strong(), palette::INK, Align::Right, away);
    row.cut_right(ui.px(8.0));
    let role = Role::CONTROL.strong();
    ui.write(row, role, palette::INK, Align::Right, words);
    if let Some((code, lit)) = lamp {
        let at = Vec2::new(row.max.x - ui.width(role, words) - ui.px(11.0), row.centre().y);
        ui.lamp(at, ui.px(4.5), code, lit);
    }
    foot - high - ui.px(2.0)
}

/// A slim row: a name at the left, what it says at the right. Its foot is at `foot`; returns its top.
fn slim(ui: &mut Ui, right: f32, foot: f32, lamp: Option<(u32, f32)>, name: &str, value: &str) -> f32 {
    let role = Role::NOTE;
    let data = Role {
        size: role.size,
        line: role.line,
        ..Role::DATA.strong()
    };
    let high = ui.px(role.line);
    let mut row = Rect::new(right - ui.px(WIDTH), foot - high, ui.px(WIDTH), high);
    let place = row.cut_right(ui.width(data, value).ceil() + 1.0);
    ui.write(place, data, palette::INK, Align::Right, value);
    row.cut_right(ui.px(8.0));
    if let Some((code, lit)) = lamp {
        let place = row.cut_left(ui.px(14.0));
        ui.lamp(
            Vec2::new(place.min.x + ui.px(4.0), place.centre().y),
            ui.px(3.5),
            code,
            lit,
        );
    }
    let name = ui
        .canvas
        .fonts
        .fit(name, ui.px(role.size), role.face, row.width());
    ui.write(row, role, palette::INK, Align::Left, &name);
    foot - high
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::UiInput;
    use crate::world::running::facts::ahead::{AheadFacts, Step};
    use std::sync::Arc;

    fn moment() -> (DrivingScene, Facts) {
        let driving = DrivingScene {
            speed: 43.7,
            limit: Some(60.0),
            next: Some((0.0, 1234.0)),
            pressures: [5.0, 0.0, 8.123],
            brake_positions: Some([-1.0, 6.0, 0.0]),
            ..DrivingScene::default()
        };
        let aid = AidFacts {
            grade: Some(-5.0),
            obstacle: Some(42.25),
            voltage: Some(3312.0),
            current: Some(0.0),
            force: Some(-12.4),
            battery: 110.0,
            vigilance: true,
            ..AidFacts::default()
        };
        let ahead = AheadFacts {
            reach: 4000.0,
            limits: vec![Step {
                at: 0.0,
                speed: Some(60.0),
            }],
            vehicle: Some(42.0),
            ..AheadFacts::default()
        };
        let facts = Facts {
            aid: Some(Arc::new(aid)),
            ahead: Some(Arc::new(ahead)),
            ..Facts::default()
        };
        (driving, facts)
    }

    fn drawn(panels: &Panels, driving: &DrivingScene, facts: &Facts) -> usize {
        let mut ui = Ui::default();
        for _ in 0..40 {
            ui.begin(Vec2::new(1280.0, 800.0), UiInput::default(), 0.02);
            let shown = Shown {
                panels,
                driving,
                facts,
                moment: 0.0,
                moved: &Moved::default(),
                right: 1252.0,
            };
            show(&mut ui, &shown);
            ui.end();
        }
        assert!(ui.canvas.cut.is_empty(), "{:?}", ui.canvas.cut);
        ui.canvas.quads.len()
    }

    #[test]
    fn the_speed_warns_in_time() {
        let (mut driving, _) = moment();
        assert_eq!(speed_colour(&driving), palette::INK);
        // 12 m/s are gone within 184 m, and the brakes need their time
        driving.next = Some((0.0, 250.0));
        assert_eq!(speed_colour(&driving), palette::CAUTION);
        driving.next = Some((60.0, 10.0));
        assert_eq!(speed_colour(&driving), palette::INK);
        driving.limit = Some(40.0);
        assert_eq!(speed_colour(&driving), palette::STOP);
        driving.speed = 41.0;
        assert_eq!(speed_colour(&driving), palette::INK);
    }

    #[test]
    fn what_is_wrong_comes_with_the_worst_first() {
        let (mut driving, _) = moment();
        driving.limit = Some(0.0);
        let aid = AidFacts {
            slips: true,
            braked: true,
            ..AidFacts::default()
        };
        let keys = |panels: &Panels| alarms(panels, &driving, Some(&aid));
        let mut panels = Panels::default();
        assert_eq!(
            keys(&panels),
            ["aid.alarm_braked", "aid.alarm_slips", "drive.stop"]
        );
        panels.alarms = false;
        assert_eq!(keys(&panels), ["drive.stop"]);
    }

    #[test]
    fn each_part_can_be_switched_off() {
        use crate::screens::pages::Page;
        let (driving, facts) = moment();
        let count = |panels: &Panels| drawn(panels, &driving, &facts);
        let every = Panels {
            engine: true,
            aid: Amount::Full,
            ..Panels::default()
        };
        let all = count(&every);
        for id in [
            "ahead",
            "grade",
            "levers",
            "pressures",
            "engine",
            "obstacle",
            "alarms",
        ] {
            // with the engine there is no room for all of them
            let mut panels = Panels {
                engine: id == "engine",
                ..every.clone()
            };
            let all = count(&panels);
            assert!(panels.set(&format!("panels.{id}"), &false.into()));
            assert!(count(&panels) < all, "{id}");
        }
        let of = |aid| Panels { aid, ..every.clone() };
        let short = count(&of(Amount::Short));
        assert!(short > 0 && short < all);
        assert_eq!(count(&of(Amount::Off)), 0);
    }

    #[test]
    fn numbers_as_the_languages_write_them() {
        assert_eq!(number(Language::Polish, 3.456, 2), "3,46");
        assert_eq!(number(Language::English, -0.04, 1), "0.0");
        assert_eq!(number(Language::English, -7.0, 0), "−7");
        assert_eq!(distance(Language::English, 97.4), "97 m");
        assert_eq!(distance(Language::Polish, 3450.0), "3,5 km");
    }
}

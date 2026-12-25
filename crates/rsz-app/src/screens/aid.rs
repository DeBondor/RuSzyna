// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (drivingaid_panel) in what it tells
//! The driving aid: the numbers a driver goes by, in the lower right corner. The player chooses which parts there are.

use rsz_core::glam::{Vec2, Vec4};
use rsz_launcher_core::text::{Language, Message};
use rsz_map::Aspect;

use crate::screens::panels::{Amount, Panels};
use crate::text::{say, say_with};
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::{SMALL, TEXT, Ui, palette};
use crate::world::running::facts::aid::AidFacts;
use crate::world::scene::DrivingScene;

/// The width of the panel at a scale of 1.
pub const WIDTH: f32 = 316.0;

/// A line of the panel.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Line {
    /// A name on the left and its value on the right.
    Value(Message, String, u32),
    /// A sentence over the whole width.
    Word(Message, u32),
    /// A little room between two groups.
    Gap,
}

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

fn aspect_colour(aspect: Aspect) -> u32 {
    match aspect {
        Aspect::Go { to_stop: true, .. } => palette::CAUTION,
        Aspect::Crossing { speed: Some(_) } => palette::CAUTION,
        Aspect::Unknown => palette::FAINT,
        aspect if aspect.is_stop() => palette::STOP,
        _ => palette::CLEAR,
    }
}

/// The lines under the speed, the most important ones first.
pub(super) fn lines(
    panels: &Panels,
    driving: &DrivingScene,
    aid: Option<&AidFacts>,
    language: Language,
) -> Vec<Line> {
    let full = panels.aid == Amount::Full;
    let num = |value: f64, digits| number(language, value, digits);
    let mut lines = Vec::new();
    let group = |lines: &mut Vec<Line>, new: Vec<Line>| {
        if !new.is_empty() {
            if !lines.is_empty() {
                lines.push(Line::Gap);
            }
            lines.extend(new);
        }
    };
    let mut ahead = Vec::new();
    if panels.ahead {
        if driving.limit.is_some_and(|limit| limit < 1.0) {
            ahead.push(Line::Word(say("drive.stop"), palette::STOP));
        }
        if let Some((speed, metres)) = driving.next {
            let away = distance(language, metres);
            ahead.push(if speed < 1.0 {
                Line::Value(say("aid.stop_in"), away, palette::STOP)
            } else {
                let speed = format!("{speed:.0}");
                Line::Value(say_with("aid.next", &[("speed", &speed)]), away, palette::CAUTION)
            });
        }
        if let Some(signal) = aid.and_then(|aid| aid.signal).filter(|_| full) {
            ahead.push(Line::Value(
                say("aid.signal"),
                distance(language, signal.distance),
                palette::INK,
            ));
            ahead.push(Line::Word(
                label(&signal.aspect.label()),
                aspect_colour(signal.aspect),
            ));
        }
    }
    if let Some(aid) = aid.filter(|_| panels.obstacle) {
        if let Some(metres) = aid.obstacle {
            let away = if metres < 100.0 {
                format!("{} m", num(metres, 1))
            } else {
                distance(language, metres)
            };
            ahead.push(Line::Value(say("aid.obstacle"), away, palette::CAUTION));
        }
        if let Some(seconds) = aid.exchange {
            ahead.push(Line::Value(
                say("aid.exchange"),
                format!("{seconds:.0} s"),
                palette::INK,
            ));
        }
    }
    if let Some(grade) = aid.and_then(|aid| aid.grade).filter(|_| panels.grade && full) {
        let arrow = if grade > 0.0 { "↑" } else { "↓" };
        let value = format!("{arrow} {} ‰", num(grade.abs(), 1));
        ahead.push(Line::Value(say("aid.grade"), value, palette::INK));
    }
    group(&mut lines, ahead);
    if !full {
        return lines;
    }
    if panels.levers {
        let direction = say(match driving.direction {
            1.. => "drive.forward",
            0 => "drive.neutral",
            _ => "drive.backward",
        });
        let direction = direction.text(language).to_owned();
        let [main, second] = driving.throttle;
        let mut throttle = format!("{main} / {second}").replace('-', "−");
        if aid.is_some_and(|aid| aid.holds_speed) {
            throttle.push_str(" T");
        }
        let mut levers = vec![
            Line::Value(say("aid.direction"), direction, palette::INK),
            Line::Value(say("aid.throttle"), throttle, palette::INK),
            Line::Value(say("aid.brake"), num(driving.brake, 1), palette::INK),
        ];
        if let Some(brake) = driving.independent_brake {
            levers.push(Line::Value(say("aid.independent"), num(brake, 0), palette::INK));
        }
        if let Some(percent) = aid.and_then(|aid| aid.dynamic_brake) {
            levers.push(Line::Value(
                say("aid.dynamic_brake"),
                format!("{percent} %"),
                palette::INK,
            ));
        }
        group(&mut lines, levers);
    }
    if panels.pressures {
        let bar = |pressure: f64| format!("{} bar", num(pressure, 2));
        let [pipe, cylinders, main] = driving.pressures;
        let pressures = [
            ("aid.pipe", pipe),
            ("aid.cylinders", cylinders),
            ("aid.main_reservoir", main),
        ];
        let pressures = pressures.map(|(key, pressure)| Line::Value(say(key), bar(pressure), palette::INK));
        group(&mut lines, pressures.to_vec());
    }
    if let Some(aid) = aid.filter(|_| panels.engine) {
        let mut engine = Vec::new();
        if let Some(volts) = aid.voltage {
            engine.push(Line::Value(
                say("aid.voltage"),
                format!("{} V", num(volts, 0)),
                palette::INK,
            ));
        }
        if let Some(amperes) = aid.current {
            engine.push(Line::Value(
                say("aid.current"),
                format!("{} A", num(amperes, 0)),
                palette::INK,
            ));
        }
        if let Some(force) = aid.force {
            engine.push(Line::Value(
                say("aid.force"),
                format!("{} kN", num(force, 0)),
                palette::INK,
            ));
        }
        engine.push(Line::Value(
            say("aid.battery"),
            format!("{} V", num(aid.battery, 0)),
            palette::INK,
        ));
        group(&mut lines, engine);
    }
    lines
}

/// The alarms which are on.
fn alarms(aid: &AidFacts) -> Vec<&'static str> {
    let all = [
        (aid.vigilance, "aid.alarm_vigilance"),
        (aid.cab_signal, "aid.alarm_shp"),
        (aid.braked, "aid.alarm_braked"),
        (aid.slips, "aid.alarm_slips"),
    ];
    all.into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, key)| key)
        .collect()
}

/// Draws the panel. Returns the rectangle it takes.
pub fn show(ui: &mut Ui, panels: &Panels, driving: &DrivingScene, aid: Option<&AidFacts>) -> Option<Rect> {
    if panels.aid == Amount::Off {
        return None;
    }
    let whole = ui.canvas.whole();
    let (margin, pad) = (ui.px(18.0), ui.px(14.0));
    let (big, small) = (ui.px(TEXT) * 2.5, ui.px(SMALL));
    let width = ui.px(WIDTH);
    let inner = width - pad * 2.0;
    let language = ui.language();
    let (step, gap) = (small * 1.42, small * 0.55);
    // a sentence may need more than one row
    let mut rows: Vec<(Line, Vec<String>)> = Vec::new();
    for line in lines(panels, driving, aid, language) {
        let texts = match &line {
            Line::Word(word, _) => {
                let word = ui.say(word).to_owned();
                ui.canvas.fonts.wrap(&word, small, Weight::Bold, inner)
            }
            _ => Vec::new(),
        };
        rows.push((line, texts));
    }
    let height_of = |(line, texts): &(Line, Vec<String>)| match line {
        Line::Value(..) => step,
        Line::Word(..) => step * texts.len() as f32,
        Line::Gap => gap,
    };
    let alarms = aid.filter(|_| panels.alarms).map(alarms).unwrap_or_default();
    let chip = ui.px(26.0);
    let chips = if alarms.is_empty() {
        0.0
    } else {
        (chip + gap) * alarms.len().div_ceil(2) as f32
    };
    // on a low screen the last lines, which matter least, have to go
    let most = whole.height() - margin * 2.0 - big * 1.05 - chips - pad * 2.0;
    while rows.iter().map(height_of).sum::<f32>() > most && rows.pop().is_some() {}
    if matches!(rows.last(), Some((Line::Gap, _))) {
        rows.pop();
    }
    let body: f32 = rows.iter().map(height_of).sum();
    let height = big * 1.05 + body + chips + pad * 2.0;
    let rect = Rect::new(
        whole.max.x - margin - width,
        whole.max.y - margin - height,
        width,
        height,
    );
    ui.sheet(rect);
    let left = rect.min.x + pad;
    let foot = rect.min.y + pad + big * 0.78;
    let speed = number(language, driving.speed.floor().max(0.0), 0);
    let too_fast = driving
        .limit
        .is_some_and(|limit| driving.speed > limit + 5.0 && limit > 0.0);
    let ink = if too_fast { palette::STOP } else { palette::INK };
    let wide = ui.canvas.text(
        Vec2::new(left, foot),
        big,
        Weight::Bold,
        colour(ink, 1.0),
        Align::Left,
        &speed,
    );
    let unit = ui.tr("drive.unit");
    ui.canvas.text(
        Vec2::new(left + wide + ui.px(8.0), foot),
        small,
        Weight::Regular,
        colour(palette::FAINT, 1.0),
        Align::Left,
        &unit,
    );
    if let Some(limit) = driving.limit.filter(|_| panels.ahead) {
        limit_sign(ui, rect, pad, big, limit);
    }
    let mut y = rect.min.y + pad + big * 1.05;
    for (line, texts) in &rows {
        match line {
            Line::Gap => {
                let rule = Rect::new(left, y + gap * 0.5, inner, ui.px(1.0).max(1.0));
                ui.canvas.rect(rule, 0.0, colour(palette::RULE, 0.8));
                y += gap;
            }
            Line::Value(name, value, code) => {
                let row = Rect::new(left, y, inner, step);
                let taken = ui.canvas.fonts.width(value, small, Weight::Bold);
                let mut room = row;
                room.cut_right(taken + ui.px(10.0));
                let name = ui.say(name).to_owned();
                ui.canvas.text_in(
                    room,
                    small,
                    Weight::Regular,
                    colour(palette::FAINT, 1.0),
                    Align::Left,
                    &name,
                );
                ui.canvas
                    .text_in(row, small, Weight::Bold, colour(*code, 1.0), Align::Right, value);
                y += step;
            }
            Line::Word(_, code) => {
                for text in texts {
                    let row = Rect::new(left, y, inner, step);
                    ui.canvas
                        .text_in(row, small, Weight::Bold, colour(*code, 1.0), Align::Left, text);
                    y += step;
                }
            }
        }
    }
    let half = (inner - gap) * 0.5;
    for (place, key) in alarms.iter().enumerate() {
        let x = left + (half + gap) * (place % 2) as f32;
        let top = y + gap + (chip + gap) * (place / 2) as f32;
        let rect = Rect::new(x, top, half, chip);
        // it blinks, as the lamp in the cab does
        let lit = ui.time().fract() < 0.5;
        let (ground, ink) = if lit {
            (palette::STOP, palette::ON_ACCENT)
        } else {
            (palette::RAISED, palette::STOP)
        };
        ui.canvas.rect(rect, ui.px(5.0), colour(ground, 1.0));
        let text = ui.tr(key);
        ui.canvas.text_in(
            rect.shrunk(ui.px(4.0)),
            small,
            Weight::Bold,
            colour(ink, 1.0),
            Align::Centre,
            &text,
        );
    }
    Some(rect)
}

/// The speed allowed now, as the board beside the track.
fn limit_sign(ui: &mut Ui, rect: Rect, pad: f32, big: f32, limit: f64) {
    let text = format!("{limit:.0}");
    let side = big * 0.95;
    let sign = Rect::new(rect.max.x - pad - side, rect.min.y + pad * 0.9, side, side);
    let ground = if limit < 1.0 {
        palette::STOP
    } else {
        palette::ACCENT
    };
    ui.canvas.rect(sign, side * 0.5, colour(ground, 1.0));
    ui.canvas
        .rect(sign.shrunk(ui.px(3.5)), side, Vec4::new(0.98, 0.97, 0.93, 1.0));
    let size = side * if text.len() > 2 { 0.40 } else { 0.50 };
    ui.canvas.text_in(
        sign,
        size,
        Weight::Bold,
        colour(palette::ON_ACCENT, 1.0),
        Align::Centre,
        &text,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::running::facts::aid::SignalAhead;
    use rsz_core::glam::Vec2;

    fn read(lines: &[Line]) -> Vec<String> {
        let text = |line: &Line| match line {
            Line::Value(name, value, _) => format!("{} {value}", name.pl),
            Line::Word(word, _) => word.pl.clone(),
            Line::Gap => "-".to_owned(),
        };
        lines.iter().map(text).collect()
    }

    fn moment() -> (DrivingScene, AidFacts) {
        let driving = DrivingScene {
            speed: 43.7,
            limit: Some(40.0),
            next: Some((0.0, 1234.0)),
            pressures: [5.0, 0.0, 8.123],
            ..DrivingScene::default()
        };
        let aid = AidFacts {
            grade: Some(-5.0),
            signal: Some(SignalAhead {
                distance: 643.0,
                aspect: Aspect::Go {
                    speed: Some(40.0),
                    to_stop: true,
                },
            }),
            obstacle: Some(42.25),
            voltage: Some(3312.0),
            current: Some(0.0),
            force: Some(-12.4),
            battery: 110.0,
            vigilance: true,
            ..AidFacts::default()
        };
        (driving, aid)
    }

    #[test]
    fn a_driver_reads_of_what_is_ahead() {
        let (mut driving, aid) = moment();
        let panels = Panels::default();
        let of = |driving: &DrivingScene| read(&lines(&panels, driving, Some(&aid), Language::Polish));
        let lines = of(&driving);
        assert_eq!(
            lines[..6],
            [
                "Stój za 1,2 km",
                "Następny sygnał 640 m",
                "Jazda 40 km/h, następny wskazuje Stój",
                "Pojazd przed pociągiem 42,2 m",
                "Pochylenie ↓ 5,0 ‰",
                "-"
            ]
        );
        assert!(lines.contains(&"Siła pociągowa −12 kN".to_owned()), "{lines:?}");
        assert!(lines.contains(&"Prąd silników 0 A".to_owned()));
        (driving.limit, driving.next) = (Some(0.0), Some((60.0, 95.0)));
        assert_eq!(
            of(&driving)[..2],
            ["Stój: nie ma zgody na jazdę", "Potem 60 km/h 95 m"]
        );
    }

    #[test]
    fn each_part_can_be_switched_off() {
        use crate::screens::pages::Page;
        let (driving, aid) = moment();
        let count = |panels: &Panels| lines(panels, &driving, Some(&aid), Language::English).len();
        let all = count(&Panels::default());
        for id in ["ahead", "grade", "levers", "pressures", "engine", "obstacle"] {
            let mut panels = Panels::default();
            assert!(panels.set(&format!("panels.{id}"), &false.into()));
            assert!(count(&panels) < all, "{id}");
        }
        let short = Panels {
            aid: Amount::Short,
            ..Panels::default()
        };
        assert_eq!(count(&short), 2);
        let mut ui = Ui::default();
        ui.begin(Vec2::new(1280.0, 720.0), Default::default(), 0.0);
        let off = Panels {
            aid: Amount::Off,
            ..Panels::default()
        };
        assert!(show(&mut ui, &off, &driving, Some(&aid)).is_none());
        let rect = show(&mut ui, &Panels::default(), &driving, Some(&aid)).expect("it is shown");
        assert!(rect.min.y > 0.0 && rect.max.x < 1280.0);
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

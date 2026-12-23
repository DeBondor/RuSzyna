// SPDX-License-Identifier: MPL-2.0
//! What lies over the picture while one plays: the mark in the middle, what can be used, the name of the thing looked at, words to
//! the player, and the times of the frames.

use rsz_core::glam::{Vec2, Vec4};
use rsz_launcher_core::text::Message;

use crate::camera::View;
use crate::text::{say, say_with};
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::{SMALL, TEXT, Ui, palette};
use crate::world::scene::{DrivingScene, Looked, Usable};

/// Seconds a word stays.
const TOAST: f64 = 5.0;
/// How many are shown at a time.
const TOASTS: usize = 5;

/// A word to the player.
#[derive(Clone, Debug)]
struct Toast {
    text: Message,
    left: f64,
    spoken: bool,
}

/// The words which are shown now.
#[derive(Clone, Debug, Default)]
pub struct Toasts(Vec<Toast>);

impl Toasts {
    /// Adds a word. The same one again only stays longer.
    pub fn say(&mut self, text: Message) {
        self.add(text, false);
    }

    /// Adds something which is spoken.
    pub fn caption(&mut self, text: String) {
        self.add(Message::plain(text), true);
    }

    fn add(&mut self, text: Message, spoken: bool) {
        let left = if spoken {
            // as long as one reads
            TOAST.max(text.pl.chars().count() as f64 * 0.075)
        } else {
            TOAST
        };
        if let Some(same) = self.0.iter_mut().find(|toast| toast.text == text) {
            same.left = left;
            return;
        }
        self.0.push(Toast { text, left, spoken });
        let excess = self.0.len().saturating_sub(TOASTS);
        self.0.drain(..excess);
    }

    /// Lets time pass.
    pub fn pass(&mut self, seconds: f64) {
        for toast in &mut self.0 {
            toast.left -= seconds;
        }
        self.0.retain(|toast| toast.left > 0.0);
    }

    /// Whether nothing is shown.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// What is shown of a moment.
pub struct Hud<'h> {
    /// How one looks.
    pub view: View,
    /// What can be used now, with the keys for it.
    pub usable: Option<(Usable, String)>,
    /// The pointer is there to click with, so the middle of the picture needs no mark.
    pub pointer: bool,
    /// What is looked at.
    pub looked: Option<&'h Looked>,
    /// The keys which matter now, with the keys of their texts.
    pub hints: Vec<(String, &'static str)>,
    /// Lines of numbers in the corner.
    pub numbers: Vec<String>,
    /// The panel of who drives.
    pub driving: Option<Driving<'h>>,
}

/// The panel of who drives.
pub struct Driving<'h> {
    /// The numbers and the advice.
    pub panel: &'h DrivingScene,
    /// The key for what is to be done next.
    pub key: Option<String>,
    /// The advice is shown.
    pub advises: bool,
}

/// A row of text with a shadow, readable over anything.
fn bright(ui: &mut Ui, at: Vec2, size: f32, weight: Weight, code: u32, align: Align, text: &str) -> f32 {
    let off = ui.px(1.2);
    for (x, y) in [(off, off), (-off * 0.6, off * 0.6), (0.0, -off * 0.6)] {
        ui.canvas.text(
            at + Vec2::new(x, y),
            size,
            weight,
            Vec4::new(0.0, 0.0, 0.0, 0.55),
            align,
            text,
        );
    }
    ui.canvas.text(at, size, weight, colour(code, 1.0), align, text)
}

/// Draws it.
pub fn show(ui: &mut Ui, hud: &Hud<'_>, toasts: &Toasts) {
    let whole = ui.canvas.whole();
    let centre = whole.centre();
    if hud.view == View::Eyes && !hud.pointer {
        ui.canvas.disc(centre, ui.px(3.4), Vec4::new(0.0, 0.0, 0.0, 0.45));
        ui.canvas.disc(centre, ui.px(2.0), colour(palette::INK, 0.9));
    }
    if let Some((usable, keys)) = &hud.usable {
        let text = ui.tr(match usable {
            Usable::Seat => "use.sit",
            Usable::StandUp => "use.stand",
            Usable::Door { open: true } => "use.close",
            Usable::Door { open: false } => "use.open",
        });
        let at = Vec2::new(centre.x + ui.px(22.0), centre.y + ui.px(14.0));
        ui.key_hint(at, keys, &text);
    }
    if let Some(looked) = hud.looked {
        let size = ui.px(TEXT);
        let small = ui.px(SMALL);
        let y = whole.max.y - ui.px(74.0) - looked.facts.len() as f32 * small * 1.35;
        let name = ui.say(&looked.name).to_owned();
        let facts: Vec<String> = looked.facts.iter().map(|fact| ui.say(fact).to_owned()).collect();
        let fonts = &ui.canvas.fonts;
        let widest = facts
            .iter()
            .map(|fact| fonts.width(fact, small, Weight::Regular))
            .fold(fonts.width(&name, size * 1.12, Weight::Bold), f32::max);
        let pad = ui.px(12.0);
        let top = y - size * 1.12 - pad * 0.5;
        let foot = y + small * 1.45 * facts.len() as f32 + pad;
        let ground = Rect::new(centre.x - widest * 0.5 - pad, top, widest + pad * 2.0, foot - top);
        ui.canvas.rect(ground, ui.px(8.0), colour(palette::PAPER, 0.5));
        bright(
            ui,
            Vec2::new(centre.x, y),
            size * 1.12,
            Weight::Bold,
            palette::INK,
            Align::Centre,
            &name,
        );
        for (number, fact) in facts.iter().enumerate() {
            let at = Vec2::new(centre.x, y + small * 1.45 * (number + 1) as f32);
            bright(ui, at, small, Weight::Regular, palette::INK, Align::Centre, fact);
        }
    }
    let margin = ui.px(18.0);
    let mut x = whole.min.x + margin;
    for (keys, text) in &hud.hints {
        let text = ui.tr(text);
        let at = Vec2::new(x, whole.max.y - margin - ui.px(24.0));
        x += ui.key_hint(at, keys, &text) + ui.px(18.0);
    }
    if let Some(driving) = &hud.driving {
        panel(ui, driving.panel);
        if driving.advises {
            advice(ui, driving);
        }
    }
    let size = ui.px(SMALL);
    for (number, line) in hud.numbers.iter().enumerate() {
        let at = Vec2::new(whole.max.x - margin, margin + size * (1.0 + 1.35 * number as f32));
        bright(ui, at, size, Weight::Regular, palette::INK, Align::Right, line);
    }
    words(ui, toasts);
}

/// The lines of the panel under the speed, the first of them the most important one.
fn lines_of(driving: &DrivingScene) -> Vec<Message> {
    let mut lines = Vec::new();
    match driving.limit {
        Some(limit) if limit < 1.0 => lines.push(say("drive.stop")),
        Some(limit) => lines.push(say_with("drive.limit", &[("speed", &format!("{limit:.0}"))])),
        None => {}
    }
    if let Some((speed, distance)) = driving.next {
        // to the nearest 10 m, or the number would never stand still
        let distance = format!("{:.0}", (distance / 10.0).round() * 10.0);
        lines.push(if speed < 1.0 {
            say_with("drive.stop_in", &[("distance", &distance)])
        } else {
            let speed = format!("{speed:.0}");
            say_with("drive.next", &[("speed", &speed), ("distance", &distance)])
        });
    }
    lines.push(say(match driving.direction {
        1.. => "drive.forward",
        0 => "drive.neutral",
        _ => "drive.backward",
    }));
    let [main, second] = driving.throttle.map(|number| number.to_string());
    lines.push(say_with(
        "drive.throttle",
        &[("main", &main), ("second", &second)],
    ));
    lines.push(say_with(
        "drive.brake",
        &[("brake", &format!("{:.1}", driving.brake))],
    ));
    if let Some(brake) = driving.independent_brake {
        lines.push(say_with(
            "drive.independent",
            &[("brake", &format!("{brake:.0}"))],
        ));
    }
    let pressure = |pressure: f64| format!("{pressure:.1}");
    lines.push(say_with(
        "drive.pipe",
        &[("pressure", &pressure(driving.pressures[0]))],
    ));
    lines.push(say_with(
        "drive.cylinder",
        &[("pressure", &pressure(driving.pressures[1]))],
    ));
    lines
}

/// The numbers a driver goes by, in the lower right corner.
fn panel(ui: &mut Ui, driving: &DrivingScene) {
    let whole = ui.canvas.whole();
    let (margin, pad) = (ui.px(18.0), ui.px(14.0));
    let (big, small) = (ui.px(TEXT) * 2.4, ui.px(SMALL));
    let lines: Vec<String> = lines_of(driving)
        .iter()
        .map(|line| ui.say(line).to_owned())
        .collect();
    let step = small * 1.45;
    let height = big + step * lines.len() as f32 + pad * 2.0;
    let width = ui.px(250.0);
    let corner = Vec2::new(whole.max.x - margin - width, whole.max.y - margin - height);
    ui.canvas.rect(
        Rect::new(corner.x, corner.y, width, height),
        ui.px(8.0),
        colour(palette::PAPER, 0.62),
    );
    let speed = format!("{:.0}", driving.speed);
    let foot = corner.y + pad + big * 0.8;
    let left = corner.x + pad;
    let wide = bright(
        ui,
        Vec2::new(left, foot),
        big,
        Weight::Bold,
        palette::INK,
        Align::Left,
        &speed,
    );
    let unit = ui.tr("drive.unit");
    bright(
        ui,
        Vec2::new(left + wide + ui.px(8.0), foot),
        small,
        Weight::Regular,
        palette::INK,
        Align::Left,
        &unit,
    );
    for (number, line) in lines.iter().enumerate() {
        let at = Vec2::new(left, corner.y + pad + big + step * (number as f32 + 0.85));
        bright(ui, at, small, Weight::Regular, palette::INK, Align::Left, line);
    }
}

/// What to do next and the key for it, in the upper left corner.
fn advice(ui: &mut Ui, driving: &Driving<'_>) {
    let Some(advice) = &driving.panel.advice else {
        return;
    };
    let whole = ui.canvas.whole();
    let (margin, pad) = (ui.px(18.0), ui.px(14.0));
    let (size, small) = (ui.px(TEXT), ui.px(SMALL));
    let widest = ui.px(330.0);
    let title = ui.tr("drive.next_step");
    let name = ui.say(&advice.name).to_owned();
    let mut rest = vec![ui.say(&advice.why).to_owned()];
    rest.extend(
        advice
            .obstacles
            .iter()
            .map(|obstacle| ui.say(obstacle).to_owned()),
    );
    let names = ui.canvas.fonts.wrap(&name, size, Weight::Bold, widest);
    let rows: Vec<String> = rest
        .iter()
        .flat_map(|text| ui.canvas.fonts.wrap(text, small, Weight::Regular, widest))
        .collect();
    let (step, row) = (size * 1.35, small * 1.45);
    let hint = ui.px(34.0);
    let height = row + step * names.len() as f32 + row * rows.len() as f32 + hint + pad * 2.0;
    let ground = Rect::new(margin, margin, widest + pad * 2.0, height);
    ui.canvas.rect(ground, ui.px(8.0), colour(palette::PAPER, 0.72));
    let mark = Rect::new(margin, margin + pad, ui.px(3.0), height - pad * 2.0);
    ui.canvas.rect(mark, ui.px(1.5), colour(palette::ACCENT, 1.0));
    let left = margin + pad;
    let mut y = margin + pad + small * 0.85;
    let mut write = |ui: &mut Ui, step: f32, size: f32, weight, code, text: &str| {
        ui.canvas.text(
            Vec2::new(left, y),
            size,
            weight,
            colour(code, 1.0),
            Align::Left,
            text,
        );
        y += step;
    };
    write(ui, step, small, Weight::Regular, palette::ACCENT, &title);
    for text in &names {
        write(ui, step, size, Weight::Bold, palette::INK, text);
    }
    for text in &rows {
        write(ui, row, small, Weight::Regular, palette::INK, text);
    }
    let at = Vec2::new(left, whole.min.y + margin + height - pad - ui.px(24.0));
    match (&driving.key, advice.command) {
        (Some(key), Some((_, held))) => {
            let what = ui.tr(if held { "drive.hold" } else { "drive.press" });
            ui.key_hint(at, key, &what);
        }
        _ => {
            let wait = ui.tr("drive.wait");
            let at = at + Vec2::new(0.0, small * 1.2);
            ui.canvas.text(
                at,
                small,
                Weight::Regular,
                colour(palette::INK, 0.8),
                Align::Left,
                &wait,
            );
        }
    }
}

fn words(ui: &mut Ui, toasts: &Toasts) {
    let whole = ui.canvas.whole();
    let size = ui.px(TEXT);
    let mut top = ui.px(18.0);
    let mut foot = whole.max.y - ui.px(120.0);
    let widest = ui.px(620.0).min(whole.width() * 0.8);
    for toast in &toasts.0 {
        let text = ui.say(&toast.text).to_owned();
        let rows = ui.canvas.fonts.wrap(&text, size, Weight::Regular, widest);
        let line = ui.canvas.fonts.line(size);
        let width = rows
            .iter()
            .map(|row| ui.canvas.fonts.width(row, size, Weight::Regular))
            .fold(0.0, f32::max);
        let pad = ui.px(12.0);
        let height = line * rows.len() as f32 + pad * 1.2;
        let y = if toast.spoken { foot - height } else { top };
        let rect = Rect::new(whole.centre().x - width * 0.5 - pad, y, width + pad * 2.0, height);
        let seen = (toast.left * 2.0).clamp(0.0, 1.0) as f32;
        ui.canvas
            .rect(rect, ui.px(7.0), colour(palette::PAPER, 0.78 * seen));
        if !toast.spoken {
            let mark = Rect::new(rect.min.x, rect.min.y + pad * 0.6, ui.px(3.0), height - pad * 1.2);
            ui.canvas.rect(mark, ui.px(1.5), colour(palette::ACCENT, seen));
        }
        for (number, row) in rows.iter().enumerate() {
            let at = Vec2::new(
                rect.centre().x,
                y + pad * 0.6 + size * 0.95 + line * number as f32,
            );
            ui.canvas.text(
                at,
                size,
                Weight::Regular,
                colour(palette::INK, seen),
                Align::Centre,
                row,
            );
        }
        if toast.spoken {
            foot -= height + ui.px(8.0);
        } else {
            top += height + ui.px(8.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::plain;

    #[test]
    fn words_go_away_and_the_same_one_is_not_said_twice() {
        let mut toasts = Toasts::default();
        toasts.say(plain("a"));
        toasts.pass(4.0);
        toasts.say(plain("a"));
        assert_eq!(toasts.0.len(), 1);
        toasts.pass(4.0);
        assert!(!toasts.is_empty());
        toasts.pass(1.5);
        assert!(toasts.is_empty());
        for number in 0..20 {
            toasts.say(plain(number.to_string()));
        }
        assert_eq!(toasts.0.len(), TOASTS);
        assert_eq!(toasts.0[0].text.en, "15");
    }

    #[test]
    fn a_driver_reads_of_the_limits() {
        let mut driving = DrivingScene {
            limit: Some(40.0),
            next: Some((0.0, 1234.0)),
            ..DrivingScene::default()
        };
        let read = |driving: &DrivingScene| -> Vec<String> {
            lines_of(driving).into_iter().map(|line| line.pl).collect()
        };
        let lines = read(&driving);
        assert_eq!(lines[..3], ["Dozwolone 40", "Stój za 1230 m", "Bez kierunku"]);
        (driving.limit, driving.next) = (Some(0.0), None);
        assert_eq!(read(&driving)[0], "Stój: nie ma zgody na jazdę");
        driving.limit = None;
        assert_eq!(read(&driving)[0], "Bez kierunku");
    }

    #[test]
    fn what_is_spoken_stays_as_long_as_one_reads_it() {
        let mut toasts = Toasts::default();
        toasts.caption("a".repeat(200));
        toasts.pass(14.0);
        assert!(!toasts.is_empty());
    }
}

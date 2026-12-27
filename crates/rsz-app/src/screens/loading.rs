// SPDX-License-Identifier: MPL-2.0
//! While a scenery is read: the same photograph, name and train as in the launcher, with the rail running under it, and below the rail how
//! far it has got. When the world is there the photograph opens into it.

use rsz_core::glam::{Vec2, Vec4};

use crate::content::Progress;
use crate::loader::Preview;
use crate::screens::Ask;
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::motion::{GLIDE, MOVE, TRAVEL};
use crate::ui::widgets::Look;
use crate::ui::{Id, NavKey, PAD, ROW, Role, Ui, palette};

/// Where the words begin, pixels at a scale of 1, as in the launcher.
const LEFT: f32 = 64.0;
/// The front of the train is so far from the right edge.
const FRONT: f32 = 64.0;
/// The room over the rail for the train, metres.
const TRAIN: f32 = 5.2;
/// Where the place which matters on the photograph is to be, as shares of its room: right of the words, and over where it becomes the
/// ground.
const SIGHT: Vec2 = Vec2::new(0.62, 0.40);
/// How much larger than its room the photograph may be for that.
const NEARER: f32 = 1.2;
/// The line which says how far it is lies so far under the rail, pixels at a scale of 1.
const LINE: f32 = 32.0;
/// The rail runs at this speed, metres a second, and gets there in about so many seconds.
const CRUISE: f64 = 34.0;
const STARTS: f64 = 0.8;
/// So far the train goes while the photograph opens, metres, and so much larger the photograph gets.
const LEAVES: f32 = 70.0;
const OPENS: f32 = 0.05;

/// What of the preview the card has.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pictures {
    /// The width of the photograph by its height.
    pub photo: Option<f32>,
    /// The train is there.
    pub train: bool,
}

/// The heights of the page, pixels.
struct Layout {
    /// The top of the rail.
    rail: f32,
    /// Where the photograph has become the ground.
    foot: f32,
    /// A metre of the train.
    metre: f32,
}

/// All of it stands at the foot of the window, and the photograph has the rest.
fn layout(ui: &Ui) -> Layout {
    let whole = ui.canvas.whole();
    let metre = (whole.width() / ui.scale() / 98.0).clamp(11.0, 21.0) * ui.scale();
    let rail = whole.max.y - ui.px(LINE + 12.0 + ROW + 36.0);
    Layout {
        rail: rail.round(),
        foot: rail - TRAIN * metre * 0.3,
        metre,
    }
}

/// Draws the photograph so that it covers its room, with the place which matters as near to where it is looked at as it can be.
fn photograph(ui: &mut Ui, room: Rect, aspect: f32, focus: Vec2, larger: f32, opacity: f32) {
    let (width, height) = (room.width(), room.height());
    // of a photograph one pixel high
    let least = (width / aspect).max(height);
    let wanted = width * SIGHT.x / (focus.x.max(0.2) * aspect);
    let high = wanted.clamp(least, least * NEARER) * (1.0 + larger);
    let size = Vec2::new(high * aspect, high);
    let seen = Vec2::new(width, height) / size;
    // the middle of what is seen, so that the place which matters comes to where it is to be
    let middle = focus - (SIGHT - 0.5) * seen;
    ui.canvas.photo(
        room,
        aspect,
        middle,
        high / least,
        Vec4::new(1.0, 1.0, 1.0, opacity),
    );
}

/// The photograph with the ground growing over it from below and behind the words.
fn view(ui: &mut Ui, preview: &Preview, pictures: Pictures, at: &Layout, larger: f32, opacity: f32) {
    let whole = ui.canvas.whole();
    let ground = colour(palette::GROUND, opacity);
    let below = Rect {
        min: Vec2::new(0.0, at.foot.floor()),
        max: whole.max,
    };
    let Some((photo, aspect)) = preview.photo.as_ref().zip(pictures.photo) else {
        ui.canvas.rect(whole, 0.0, ground);
        return;
    };
    let room = Rect {
        min: Vec2::ZERO,
        max: Vec2::new(whole.max.x, below.min.y),
    };
    photograph(ui, room, aspect, Vec2::from(photo.focus), larger, opacity);
    let high = room.height() * 0.62;
    let mut veil = room;
    let veil = veil.cut_bottom(high);
    ui.canvas.soft(veil, [0.0, high, 0.0, 0.0], ground);
    ui.canvas.rect(below, 0.0, ground);
}

/// The train on its rail, `gone` metres on from where it stands. The rail has run for `ran` metres under it.
fn train(ui: &mut Ui, preview: &Preview, at: &Layout, (gone, ran): (f32, f64), opacity: f32) {
    let whole = ui.canvas.whole();
    let thin = ui.px(2.0).max(1.0);
    let gap = (0.6 * at.metre).max(5.0);
    let shift = (ran * f64::from(at.metre)).rem_euclid(f64::from(gap)) as f32;
    let mut x = -shift;
    while x < whole.max.x {
        let sleeper = Rect::new(x, at.rail + thin * 1.5, gap * 0.42, thin);
        ui.canvas.rect(sleeper, 0.0, colour(palette::LINE, opacity));
        x += gap;
    }
    let rail = Rect::new(0.0, at.rail, whole.max.x, thin);
    ui.canvas.rect(rail, 0.0, colour(palette::QUIET, opacity));
    let Some(strip) = &preview.train else {
        return;
    };
    let scale = at.metre / strip.metre;
    let front = whole.max.x - ui.px(FRONT) + gone * at.metre;
    let place = Rect::new(
        front - strip.front * scale,
        at.rail - (strip.image.height as f32 - strip.rail) * scale,
        strip.image.width as f32 * scale,
        strip.image.height as f32 * scale,
    );
    ui.canvas.train(place, Vec4::new(1.0, 1.0, 1.0, opacity));
}

/// The screen.
pub fn show(ui: &mut Ui, preview: &Preview, progress: &Progress, pictures: Pictures) -> Option<Ask> {
    let whole = ui.canvas.whole();
    let at = layout(ui);
    ui.canvas.rect(whole, 0.0, colour(palette::GROUND, 1.0));
    // the pictures are found a moment after the name
    let seen = pictures.photo.is_some();
    let part = ui.motion.there(Id::of("loading photo"), seen, GLIDE);
    let larger = if ui.motion.is_still() {
        0.0
    } else {
        0.03 * (1.0 - part)
    };
    if part > 0.0 {
        view(ui, preview, pictures, &at, larger, part);
    }
    let left = ui.px(LEFT).min(whole.width() * 0.05);
    let part = ui.motion.there(Id::of("loading train"), pictures.train, GLIDE);
    if part > 0.0 {
        let time = ui.time();
        let ran = if ui.motion.is_still() {
            0.0
        } else {
            CRUISE * (time - STARTS * (1.0 - rsz_core::math::exp(-time / STARTS)))
        };
        train(ui, preview, &at, (0.0, ran), part);
    }

    // the name stands on the photograph, over the train
    let role = Role::BOARD;
    let room = whole.width() - left * 2.0;
    let mut rows = ui.canvas.fonts.wrap(
        &preview.title,
        ui.px(role.size),
        role.face,
        room.min(ui.px(760.0)),
    );
    if rows.len() > 2 {
        rows.truncate(2);
        if let Some(last) = rows.last_mut() {
            last.push('…');
        }
    }
    let high = ui.px(role.line);
    // without a train the name comes down to the line
    let above = ui.motion.to(
        Id::of("loading name"),
        if preview.train.is_some() {
            TRAIN * at.metre
        } else {
            0.0
        },
        GLIDE,
    );
    let lead = Role::LEAD;
    let mut top = at.rail - above - ui.px(20.0 + lead.line + 4.0) - high * rows.len() as f32;
    for row in &rows {
        let row = ui.canvas.fonts.fit(row, ui.px(role.size), role.face, room);
        let place = Rect::new(left, top, room, high);
        ui.write(place, role, palette::INK, Align::Left, &row);
        top += high;
    }
    // it is found a moment after the name
    if !preview.about.is_empty() {
        let part = ui.motion.appeared(Id::of("loading about"), MOVE);
        let place = Rect::new(left, top + ui.px(4.0), room, ui.px(lead.line));
        let about = ui
            .canvas
            .fonts
            .fit(&preview.about, ui.px(lead.size), lead.face, room);
        ui.write_in(place, lead, colour(palette::SOFT, part), Align::Left, &about);
    }

    // how far it is: a line under the rail, and what is read now
    let mut below = Rect {
        min: Vec2::new(left, at.rail + ui.px(LINE)),
        max: Vec2::new(whole.max.x - left, whole.max.y),
    };
    let line = below.cut_top(ui.px(2.0).max(1.0).round());
    ui.canvas.rect(line, 0.0, colour(palette::CHOSEN, 1.0));
    // it goes on in steps as something is done, and the line gets there gently
    let share = ui.motion.to(Id::of("loading share"), progress.share, GLIDE);
    let mut done = line;
    done.max.x = line.min.x + line.width() * share.clamp(0.0, 1.0);
    ui.canvas.rect(done, 0.0, colour(palette::INK, 1.0));
    below.cut_top(ui.px(10.0));
    let mut row = below.cut_top(ui.px(ROW));
    let text = ui.tr("loading.cancel");
    let button = row.cut_right(ui.button_width(&text) - ui.px(PAD));
    // its words end where the line does
    let button = Rect {
        max: Vec2::new(button.max.x + ui.px(PAD), button.max.y),
        ..button
    };
    let stopped =
        ui.button(Id::of("cancel loading"), button, &text, Look::Quiet) || ui.take_key(NavKey::Escape);
    row.cut_right(ui.px(16.0));
    let stage = ui.tr(progress.stage.key());
    let part = ui.motion.appeared(Id::of(("stage", progress.stage.key())), MOVE);
    ui.write_in(
        row,
        Role::CONTROL,
        colour(palette::SOFT, part),
        Align::Left,
        &stage,
    );
    stopped.then_some(Ask::StopLoading)
}

/// The photograph opens into the world: it comes nearer and goes, and the train leaves. Gives whether there is still something of it to be
/// seen.
pub fn opens(ui: &mut Ui, preview: &Preview, pictures: Pictures) -> bool {
    let part = ui.motion.appeared(Id::of("the world opens"), TRAVEL);
    if part >= 1.0 {
        return false;
    }
    let at = layout(ui);
    let is_still = ui.motion.is_still();
    let larger = if is_still { 0.0 } else { OPENS * part };
    view(ui, preview, pictures, &at, larger, 1.0 - part);
    if pictures.train {
        let gone = if is_still { 0.0 } else { LEAVES * part * part };
        train(ui, preview, &at, (gone, f64::from(gone)), 1.0 - part);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loader::{Photo, Strip};
    use rsz_texture::Image;
    use std::sync::Arc;

    fn preview() -> Preview {
        let image = |width, height| {
            Arc::new(Image {
                width,
                height,
                rgba: Vec::new(),
            })
        };
        Preview {
            title: "Testowo".into(),
            about: "101 · TEK4-007 · 10:15".into(),
            photo: Some(Photo {
                image: image(1920, 1080),
                focus: [0.5, 0.6],
            }),
            train: Some(Strip {
                image: image(600, 60),
                metre: 13.0,
                rail: 3.0,
                front: 596.0,
            }),
        }
    }

    const PICTURES: Pictures = Pictures {
        photo: Some(16.0 / 9.0),
        train: true,
    };

    #[test]
    fn the_screen_shows_and_can_be_left() {
        for (preview, pictures) in [(preview(), PICTURES), (Preview::default(), Pictures::default())] {
            let mut ui = Ui::default();
            let input = crate::ui::UiInput {
                keys: vec![NavKey::Escape],
                ..Default::default()
            };
            ui.begin(Vec2::new(1280.0, 720.0), input, 0.0);
            ui.motion.arrive();
            let ask = show(&mut ui, &preview, &Progress::default(), pictures);
            assert!(ui.canvas.quads.len() > 10 && ui.canvas.cut.is_empty());
            ui.end();
            assert_eq!(ask, Some(Ask::StopLoading));
        }
    }

    #[test]
    fn the_photograph_covers_its_room_whatever_its_shape() {
        for size in [
            Vec2::new(1280.0, 800.0),
            Vec2::new(3440.0, 1440.0),
            Vec2::new(700.0, 900.0),
        ] {
            for aspect in [0.7, 1.78, 3.0] {
                let mut ui = Ui::default();
                ui.begin(size, Default::default(), 0.0);
                let room = Rect::new(0.0, 0.0, size.x, size.y * 0.7);
                photograph(&mut ui, room, aspect, Vec2::new(0.1, 0.9), 0.03, 1.0);
                let [left, top, right, foot] = ui.canvas.quads[0].uv;
                assert!(left >= 0.0 && top >= 0.0 && right <= 1.0 && foot <= 1.0);
                // and isn't pulled out of its shape
                let seen = (right - left) * aspect / (foot - top);
                let own = room.width() / room.height();
                assert!((seen / own - 1.0).abs() < 1e-3, "{size} {aspect}: {seen} {own}");
            }
        }
    }

    #[test]
    fn it_opens_into_the_world_and_is_gone() {
        let (mut ui, preview) = (Ui::default(), preview());
        let mut pictures = 0;
        loop {
            ui.begin(Vec2::new(1280.0, 720.0), Default::default(), 1.0 / 60.0);
            let goes_on = opens(&mut ui, &preview, PICTURES);
            ui.end();
            if !goes_on {
                break;
            }
            pictures += 1;
            assert!(pictures < 100, "it never ends");
        }
        assert!(pictures > 20, "{pictures}");
    }
}

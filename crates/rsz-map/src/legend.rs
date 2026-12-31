// SPDX-License-Identifier: MPL-2.0
//! What the signs of the map mean, drawn as they are on it.

use rsz_core::glam::Vec2;

use crate::dispatch::RouteLook;
use crate::draw::{AHEAD_DASH, DEAD_DASH, OCCUPIED_WIDTH, SET_WIDTH, TRACK_WIDTH, WIRE_WIDTH};
use crate::shapes::{Align, Role, Shape, Sheet};
use crate::signals::Aspect;
use crate::text::{Label, Language};

/// The legend, a column of so many pixels in height for a line of text. Gives the shapes and the size it needs.
pub fn legend(language: Language, line: f32) -> (Vec<Shape>, [f32; 2]) {
    let lines: [(&str, Role, f32, Option<[f32; 2]>); 6] = [
        ("map.legend.free", Role::Track, TRACK_WIDTH, None),
        ("map.legend.set", Role::Set, SET_WIDTH, None),
        ("map.legend.occupied", Role::Occupied, OCCUPIED_WIDTH, None),
        ("map.legend.ahead", Role::Ahead, SET_WIDTH, Some(AHEAD_DASH)),
        ("map.legend.wire", Role::Wire, WIRE_WIDTH, None),
        (
            "map.legend.dead_wire",
            Role::DeadWire,
            WIRE_WIDTH,
            Some(DEAD_DASH),
        ),
    ];
    let signals = [
        ("map.legend.stop", Aspect::Stop),
        (
            "map.legend.go",
            Aspect::Go {
                speed: None,
                to_stop: false,
            },
        ),
        (
            "map.legend.go_to_stop",
            Aspect::Go {
                speed: None,
                to_stop: true,
            },
        ),
        ("map.legend.shunting", Aspect::Shunting),
    ];
    let routes = [("map.legend.route", false), ("map.legend.route_shunting", true)];
    let count = lines.len() + routes.len() + signals.len() + 2;
    let size = [17.0 * line, line * (count as f32 + 0.5)];
    let mut sheet = Sheet::new(size);
    let mut row = 0.0;
    let mut next = |sheet: &mut Sheet, key: &'static str| {
        row += 1.0;
        let y = line * (row - 0.25);
        let text = Label::new(key).render(language);
        sheet.text(
            text,
            Vec2::new(3.0 * line, y),
            0.75 * line,
            Align::Left,
            Role::Ink,
        );
        y
    };
    for (key, role, width, dash) in lines {
        let y = next(&mut sheet, key);
        sheet.line(
            [Vec2::new(0.4 * line, y), Vec2::new(2.6 * line, y)],
            role,
            width,
            dash,
        );
    }
    for (key, shunting) in routes {
        let y = next(&mut sheet, key);
        let look = RouteLook::Locked {
            shunting,
            cleared: true,
        };
        sheet.route(
            &[0.4, 2.6].map(|x| Vec2::new(x * line, y)),
            look,
            (line / 21.0).clamp(0.6, 2.0),
        );
    }
    for (key, aspect) in signals {
        let y = next(&mut sheet, key);
        sheet.signal(Vec2::new(1.5 * line, y), Vec2::X, aspect, 0.55 * line);
    }
    let y = next(&mut sheet, "map.legend.obstacle");
    sheet.obstacle(Vec2::new(1.5 * line, y), false, 0.38 * line);
    let y = next(&mut sheet, "map.legend.platform");
    let corner = |x: f32, up: f32| Vec2::new(x * line, y + up * line);
    sheet.area(
        [
            corner(0.4, -0.25),
            corner(2.6, -0.25),
            corner(2.6, 0.25),
            corner(0.4, 0.25),
        ],
        Role::Platform,
    );
    (sheet.shapes, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_of_it_has_a_text() {
        let texts = |language| -> Vec<String> {
            let (shapes, _) = legend(language, 16.0);
            let text = |shape| match shape {
                Shape::Text { text, .. } => Some(text),
                _ => None,
            };
            shapes.into_iter().filter_map(text).collect()
        };
        let (polish, english) = (texts(Language::Polish), texts(Language::English));
        assert_eq!((polish.len(), english.len()), (14, 14));
        assert!(
            polish
                .iter()
                .zip(&english)
                .all(|(polish, english)| polish != english && !english.contains("legend"))
        );
    }
}

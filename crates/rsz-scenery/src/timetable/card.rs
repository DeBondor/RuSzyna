// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/timetablecard.cpp
//! The drawing of a timetable, as the SKSRJ generator makes it, to be shown as it is.

use serde::{Deserialize, Serialize};

/// What is drawn. Measures are in points, from the top left corner of the page to the right and down.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    /// A line.
    Line {
        /// The ends.
        ends: [[f32; 2]; 2],
        /// How wide it is.
        width: f32,
    },
    /// A filled rectangle.
    Rectangle {
        /// Two opposite corners.
        corners: [[f32; 2]; 2],
    },
    /// A filled convex polygon.
    Polygon {
        /// The corners.
        points: Vec<[f32; 2]>,
    },
    /// A text.
    Text {
        /// The left end of the line it stands on.
        start: [f32; 2],
        /// How long it is. The size of the letters follows from it.
        width: f32,
        /// In bold letters.
        bold: bool,
        /// It is a time of the timetable, `HH:MM`.
        clock: bool,
        /// The text.
        text: String,
    },
}

/// Something drawn on a page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CardElement {
    /// What.
    pub shape: Shape,
    /// Its colour on white paper.
    pub colour: [u8; 3],
}

/// A page of a card.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CardPage {
    /// Its width.
    pub width: f32,
    /// Its height.
    pub height: f32,
    /// The height of the part at its top which stays while the page scrolls.
    pub header: f32,
    /// What is on it, drawn in this order.
    pub elements: Vec<CardElement>,
}

/// A card of a timetable.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Card {
    /// The pages, one under another.
    pub pages: Vec<CardPage>,
    /// Where each stop of the timetable is on the first page: the top and the bottom of its row. The two are the same for
    /// one the card leaves out.
    pub rows: Vec<[f32; 2]>,
}

impl Card {
    /// Moves the times on the card.
    pub(super) fn move_by(&mut self, minutes: i32) {
        for element in self.pages.iter_mut().flat_map(|page| &mut page.elements) {
            if let Shape::Text {
                clock: true, text, ..
            } = &mut element.shape
                && let Some(moved) = moved_clock(text, minutes)
            {
                *text = moved;
            }
        }
    }
}

/// `HH:MM` moved round the clock. Nothing for another text.
fn moved_clock(text: &str, minutes: i32) -> Option<String> {
    let [
        h1 @ b'0'..=b'9',
        h2 @ b'0'..=b'9',
        b':',
        m1 @ b'0'..=b'9',
        m2 @ b'0'..=b'9',
    ] = text.as_bytes()
    else {
        return None;
    };
    let number = |tens: &u8, ones: &u8| i64::from(tens - b'0') * 10 + i64::from(ones - b'0');
    let time = (number(h1, h2) * 60 + number(m1, m2) + i64::from(minutes)).rem_euclid(24 * 60);
    Some(format!("{:02}:{:02}", time / 60, time % 60))
}

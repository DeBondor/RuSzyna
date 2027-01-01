// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/Globals.cpp, rendering/common/passprojection.cpp
//! What stands in windows of its own: views of the world on other monitors, and the screens of a cab. The entries have the words of
//! `extraviewport` and `python.viewport` in an `eu07.ini`, in the same order, with `;` between them.

use std::fmt::{self, Display, Formatter};

/// The most entries of one list.
pub const MOST: usize = 8;
/// The most bytes of one list.
pub(super) const LONGEST: usize = 4096;
/// The monitor whose name stands for the window of the game.
const MAIN: &str = "MAIN";
/// The monitor whose name stands for a window which can be moved.
const WINDOW: &str = "window";
/// The largest side of a picture, pixels.
const LARGEST: u32 = 16_384;
/// No screen is farther from the eyes than this, metres.
const FAR: f64 = 100.0;
/// An edge or a distance shorter than this is none, metres.
const NEAR: f64 = 0.001;
/// How far two edges of a screen may be from a right angle, as the cosine.
const SKEW: f64 = 0.05;

/// A view of the world on a monitor.
#[derive(Clone, Debug, PartialEq)]
pub struct ExtraView {
    /// The monitor, by the name the log of the game tells. Nothing: the window of the game is this view.
    pub monitor: Option<String>,
    /// The size of its picture, pixels. 0 for that of the monitor.
    pub size: (u32, u32),
    /// How far is drawn, against the window of the game.
    pub range: f64,
    /// Where the screen stands.
    pub screen: ScreenPlace,
}

/// Where a screen stands before the eyes, metres: `x` to the right of the camera, `y` up, and ahead is below zero in `z`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenPlace {
    /// Its lower left corner.
    pub lower_left: [f64; 3],
    /// Its lower right corner.
    pub lower_right: [f64; 3],
    /// Its upper left corner.
    pub upper_left: [f64; 3],
    /// The eye.
    pub eye: [f64; 3],
}

/// A screen of a cab in a window of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenView {
    /// The script of the screen, as the `.mmd` of the vehicle has it.
    pub surface: String,
    /// The monitor it fills. Nothing: it is a window which can be moved.
    pub monitor: Option<String>,
    /// The size of the window, pixels.
    pub size: (u32, u32),
    /// Which part of the screen is shown: a place in the window, 0 to 1 from the left and from the bottom, is the place
    /// `(place + offset) / scale` of the screen.
    pub offset: [f64; 2],
    /// See `offset`.
    pub scale: [f64; 2],
}

fn minus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

impl ScreenPlace {
    /// Whether something can be seen through it: it is a rectangle, and the eye is before it.
    pub fn is_usable(&self) -> bool {
        let all = [self.lower_left, self.lower_right, self.upper_left, self.eye];
        if !all.iter().flatten().all(|number| number.abs() <= FAR) {
            return false;
        }
        let right = minus(self.lower_right, self.lower_left);
        let up = minus(self.upper_left, self.lower_left);
        let (wide, high) = (dot(right, right).sqrt(), dot(up, up).sqrt());
        if wide < NEAR || high < NEAR || dot(right, up).abs() > SKEW * wide * high {
            return false;
        }
        let out = cross(right, up);
        let before = dot(minus(self.eye, self.lower_left), out) / dot(out, out).sqrt();
        before >= NEAR
    }
}

fn number(word: &str) -> Option<f64> {
    word.parse().ok().filter(|number: &f64| number.is_finite())
}

/// A side of a window. The original takes a number with a point, too.
fn side(word: &str) -> Option<u32> {
    let side = number(word)?;
    (0.0..=f64::from(LARGEST)).contains(&side).then_some(side as u32)
}

fn name(word: &str) -> Option<String> {
    (!word.chars().any(|letter| letter.is_control() || letter == ';')).then(|| word.to_owned())
}

impl ExtraView {
    /// From the words of an entry, as they stand behind `extraviewport`.
    pub fn read(words: &[&str]) -> Option<Self> {
        let [monitor, wide, high, range, places @ ..] = words else {
            return None;
        };
        let places: Vec<f64> = places.iter().map(|word| number(word)).collect::<Option<_>>()?;
        let corner = |from: usize| -> [f64; 3] { [places[from], places[from + 1], places[from + 2]] };
        if places.len() != 12 {
            return None;
        }
        let screen = ScreenPlace {
            lower_left: corner(0),
            lower_right: corner(3),
            upper_left: corner(6),
            eye: corner(9),
        };
        let range = number(range).filter(|range| (0.01..=10.0).contains(range))?;
        screen.is_usable().then_some(Self {
            monitor: match *monitor {
                MAIN => None,
                monitor => Some(name(monitor)?),
            },
            size: (side(wide)?, side(high)?),
            range,
            screen,
        })
    }
}

impl Display for ExtraView {
    fn fmt(&self, to: &mut Formatter<'_>) -> fmt::Result {
        let monitor = self.monitor.as_deref().unwrap_or(MAIN);
        write!(to, "{monitor} {} {} {}", self.size.0, self.size.1, self.range)?;
        let screen = &self.screen;
        for number in [
            screen.lower_left,
            screen.lower_right,
            screen.upper_left,
            screen.eye,
        ]
        .iter()
        .flatten()
        {
            write!(to, " {number}")?;
        }
        Ok(())
    }
}

impl ScreenView {
    /// From the words of an entry, as they stand behind `python.viewport`.
    pub fn read(words: &[&str]) -> Option<Self> {
        let [surface, monitor, wide, high, places @ ..] = words else {
            return None;
        };
        let places: Vec<f64> = places.iter().map(|word| number(word)).collect::<Option<_>>()?;
        let [x, y, across, along] = places[..] else {
            return None;
        };
        let size = (side(wide)?, side(high)?);
        // a part which is turned over or has no size shows nothing
        let usable = [across, along].iter().all(|scale| (0.01..=100.0).contains(scale))
            && [x, y].iter().all(|offset| offset.abs() <= 100.0)
            && size.0 > 0
            && size.1 > 0;
        usable.then_some(Self {
            surface: name(surface)?,
            monitor: match *monitor {
                WINDOW => None,
                monitor => Some(name(monitor)?),
            },
            size,
            offset: [x, y],
            scale: [across, along],
        })
    }

    /// Where a place in the window, 0 to 1 from its left upper corner, is on the screen: 0 to 1 from the left and from the bottom, as its
    /// script has it. Nothing beside the screen.
    pub fn on_screen(&self, place: [f32; 2]) -> Option<[f32; 2]> {
        let part = |place: f64, axis: usize| (place + self.offset[axis]) / self.scale[axis];
        let (x, y) = (part(f64::from(place[0]), 0), part(1.0 - f64::from(place[1]), 1));
        let inside = (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y);
        inside.then_some([x as f32, y as f32])
    }
}

impl Display for ScreenView {
    fn fmt(&self, to: &mut Formatter<'_>) -> fmt::Result {
        let monitor = self.monitor.as_deref().unwrap_or(WINDOW);
        let ([x, y], [across, along]) = (self.offset, self.scale);
        write!(
            to,
            "{} {monitor} {} {} {x} {y} {across} {along}",
            self.surface, self.size.0, self.size.1
        )
    }
}

/// The entries of a list. The error is the one which can't be read.
fn entries<T>(text: &str, read: impl Fn(&[&str]) -> Option<T>) -> Result<Vec<T>, String> {
    let mut found = Vec::new();
    for entry in text.split([';', '\n']) {
        let words: Vec<&str> = entry.split_whitespace().collect();
        if words.is_empty() {
            continue;
        }
        let read = (found.len() < MOST && text.len() <= LONGEST).then(|| read(&words));
        found.push(read.flatten().ok_or_else(|| words.join(" "))?);
    }
    Ok(found)
}

/// The views of the world of a list.
///
/// # Errors
///
/// The entry which can't be read.
pub fn extra_views(text: &str) -> Result<Vec<ExtraView>, String> {
    entries(text, ExtraView::read)
}

/// The screens of cabs of a list.
///
/// # Errors
///
/// The entry which can't be read.
pub fn screen_views(text: &str) -> Result<Vec<ScreenView>, String> {
    entries(text, ScreenView::read)
}

/// The entries as the list holds them.
pub(super) fn listed<T: Display>(entries: &[T]) -> String {
    let entries: Vec<String> = entries.iter().map(T::to_string).collect();
    entries.join("; ")
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const LEFT: &str =
        r"\\.\DISPLAY2:-1920,0 1920 1080 0.5 -1.5 -0.3 0.2 -0.5 -0.3 -0.7 -1.5 0.3 0.2 0 0.05 0";

    #[test]
    fn an_entry_has_all_sixteen_words_of_the_original() {
        let views = extra_views(&format!(" {LEFT} ;; MAIN 0 0 1 -1 -1 -1 1 -1 -1 -1 1 -1 0 0 0")).unwrap();
        assert_eq!(views.len(), 2);
        assert_eq!(views[0].monitor.as_deref(), Some(r"\\.\DISPLAY2:-1920,0"));
        assert_eq!((views[0].size, views[0].range), ((1920, 1080), 0.5));
        assert_eq!(views[0].screen.lower_left, [-1.5, -0.3, 0.2]);
        assert_eq!(views[0].screen.lower_right, [-0.5, -0.3, -0.7]);
        assert_eq!(views[0].screen.upper_left, [-1.5, 0.3, 0.2]);
        assert_eq!(views[0].screen.eye, [0.0, 0.05, 0.0]);
        assert_eq!(views[1].monitor, None, "the window of the game");
        assert_eq!(extra_views(&listed(&views)).unwrap(), views);
    }

    #[test]
    fn a_screen_nobody_can_look_through_is_told_by_its_words() {
        for wrong in [
            // a word short, and one too many
            "A 0 0 1 -1 -1 -1 1 -1 -1 -1 1 -1 0 0",
            "A 0 0 1 -1 -1 -1 1 -1 -1 -1 1 -1 0 0 0 0",
            // the eye behind it, and in it
            "A 0 0 1 -1 -1 -1 1 -1 -1 -1 1 -1 0 0 -2",
            "A 0 0 1 -1 -1 -1 1 -1 -1 -1 1 -1 0 0 -1",
            // no width, no height, no right angle
            "A 0 0 1 -1 -1 -1 -1 -1 -1 -1 1 -1 0 0 0",
            "A 0 0 1 -1 -1 -1 1 -1 -1 -1 -1 -1 0 0 0",
            "A 0 0 1 -1 -1 -1 1 -1 -1 1 1 -1 0 0 0",
            // no numbers
            "A 0 0 1 NaN -1 -1 1 -1 -1 -1 1 -1 0 0 0",
            "A 0 0 0 -1 -1 -1 1 -1 -1 -1 1 -1 0 0 0",
            "A -5 0 1 -1 -1 -1 1 -1 -1 -1 1 -1 0 0 0",
        ] {
            assert_eq!(extra_views(&format!("{LEFT}; {wrong}")), Err(wrong.to_owned()));
        }
        let many = [LEFT; MOST + 1].join(";");
        assert!(extra_views(&many).is_err());
    }

    #[test]
    fn a_screen_of_a_cab_is_shown_in_part_and_touched_where_it_is_seen() {
        let text = "ekran_ep09 window 640 480 0 0 1 1; pfd A:0,0 800 600 0.5 0 2 1";
        let screens = screen_views(text).unwrap();
        assert_eq!(listed(&screens), text);
        assert_eq!(
            (screens[0].monitor.as_deref(), screens[1].monitor.as_deref()),
            (None, Some("A:0,0"))
        );
        assert_eq!(screens[0].on_screen([0.25, 0.75]), Some([0.25, 0.25]));
        // from a quarter of the screen to three quarters
        assert_eq!(screens[1].on_screen([0.0, 0.5]), Some([0.25, 0.5]));
        assert_eq!(screens[1].on_screen([1.0, 0.0]), Some([0.75, 1.0]));
        let beside = screen_views("a window 1 1 0.5 0 1 1").unwrap();
        assert_eq!(beside[0].on_screen([0.75, 0.5]), None);
        for wrong in [
            "a window 640 480 0 0 1",
            "a window 0 480 0 0 1 1",
            "a window 9 9 0 0 0 1",
        ] {
            assert_eq!(screen_views(wrong), Err(wrong.to_owned()));
        }
    }

    proptest! {
        #[test]
        fn nothing_written_there_stops_the_game(text in "[A-Z0-9 .;\\-e]{0,200}") {
            for list in [extra_views(&text).map(|all| listed(&all)), screen_views(&text).map(|all| listed(&all))]
                .into_iter()
                .flatten()
            {
                prop_assert!(extra_views(&list).is_ok() || screen_views(&list).is_ok());
            }
        }

        #[test]
        fn what_is_written_is_read_again(
            numbers in proptest::collection::vec(-3.0..3.0_f64, 12),
            size in (0..5000_u32, 0..5000_u32),
            range in 0.01..10.0_f64,
        ) {
            let words: Vec<String> = numbers.iter().map(f64::to_string).collect();
            let text = format!("B {} {} {range} {}", size.0, size.1, words.join(" "));
            if let Ok(views) = extra_views(&text) {
                prop_assert_eq!(listed(&views), text);
                prop_assert!(views[0].screen.is_usable());
            }
        }
    }
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/worldsourcesignal.cpp (ReadSignal), world/worldsourcerecord.cpp (PlainNumber)
//! Signals written as statements, `node ... signal ... endsignal`, which the newer MaSzyna has beside the signals made of templates
//! (its `docs/signalling.md`):
//!
//! ```text
//! node <max range> <min range> <name> signal <x> <y> <z> <heading> kind <kind> [system <name>] [place <entry|exit>]
//!   [lamps <letters>] [stripes <letters>] [arms <count>] [traits <trait>...] [speeds <km/h>...] [speedplate <km/h>] [distance <m>]
//!   [refersto <signal>] [tells <signal>]... [model <part> <model instance>]...
//!   [aspect <name|dark> [cell <command> <value> <value>] [lights <value>...]]... endsignal
//! ```
//!
//! The properties may come in any order, each but `tells`, `model` and `aspect` once. One with a fault is refused as a whole.

use rsz_core::glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::Node;
use crate::input::shown;
use crate::place::Place;

/// The signalling systems there are (`signalling::Find`).
const SYSTEMS: [&str; 1] = ["pl.ie1"];
/// The name of the dark signal among the aspects, whose own name is empty.
const DARK: &str = "dark";

/// What a signal is (`signalling::SignalKind`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// `main`: of an entry, an exit, a route or a block worked by hand.
    #[default]
    Main,
    /// `block`: of the automatic block.
    Block,
    /// `distant`: a warning disc.
    Distant,
    /// `repeater`.
    Repeater,
    /// `shunting`: a shunting disc.
    Shunting,
    /// `crossing`: the warning disc of a level crossing.
    Crossing,
    /// `blocking`: a disc which closes a track.
    Blocking,
    /// `hump`: the disc at a hump.
    Hump,
}

const KINDS: [(&str, Kind); 8] = [
    ("main", Kind::Main),
    ("block", Kind::Block),
    ("distant", Kind::Distant),
    ("repeater", Kind::Repeater),
    ("shunting", Kind::Shunting),
    ("crossing", Kind::Crossing),
    ("blocking", Kind::Blocking),
    ("hump", Kind::Hump),
];

/// Where a main signal stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Standing {
    /// `entry`: an entry or a route signal.
    Entry,
    /// `exit`: an exit signal.
    Exit,
}

/// What the head of a signal has besides its lamps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trait {
    /// `lastautomatic`: the last one of the automatic block before an entry signal.
    LastAutomatic,
    /// `fouraspects`: of the automatic block with four aspects.
    FourAspects,
    /// `shunting`: it gives the shunting signals too.
    Shunting,
    /// `freightmaypass`: a freight train may pass it at stop.
    FreightMayPass,
    /// `lefttrack`: with the indicator of the track of the other direction.
    LeftTrack,
    /// `independent`: it doesn't tell what the next signal shows.
    Independent,
    /// `cancelled`: out of use.
    Cancelled,
    /// `shortblock`.
    ShortBlock,
    /// `shortblockafternext`.
    ShortBlockAfterNext,
}

const TRAITS: [(&str, Trait); 9] = [
    ("lastautomatic", Trait::LastAutomatic),
    ("fouraspects", Trait::FourAspects),
    ("shunting", Trait::Shunting),
    ("freightmaypass", Trait::FreightMayPass),
    ("lefttrack", Trait::LeftTrack),
    ("independent", Trait::Independent),
    ("cancelled", Trait::Cancelled),
    ("shortblock", Trait::ShortBlock),
    ("shortblockafternext", Trait::ShortBlockAfterNext),
];

/// What of a signal a model shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Part {
    /// `lamps`.
    Lamps,
    /// `stripes`: the light stripes.
    Stripes,
    /// `lefttrack`: the indicator of the track of the other direction (W24).
    LeftTrack,
}

const PARTS: [(&str, Part); 3] = [
    ("lamps", Part::Lamps),
    ("stripes", Part::Stripes),
    ("lefttrack", Part::LeftTrack),
];

/// What a signal writes and lights in its own way for an aspect.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Own {
    /// The aspect as written, empty for the dark signal.
    pub aspect: String,
    /// The command of its memory cell with both values.
    pub cell: Option<(String, [f64; 2])>,
    /// The lamps as the event `lights` writes them. Empty: those of the aspect.
    pub lights: Vec<i32>,
}

/// A signal as its statement gives it. Names of things are in lower case, as names are compared.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Signal {
    /// Its name; the ranges mean nothing here.
    pub node: Node,
    /// Where it stands, in the world.
    pub position: DVec3,
    /// The way it faces, degrees.
    pub heading: f64,
    /// The signalling system.
    pub system: String,
    /// What it is.
    pub kind: Kind,
    /// Where a main signal stands, if it is told.
    pub place: Option<Standing>,
    /// The lamps from the top, by the letters of the system.
    pub lamps: String,
    /// The light stripes under them.
    pub stripes: String,
    /// The arms of a semaphore, or of a disc one less than its positions.
    pub arms: i32,
    /// What the head has besides its lamps.
    pub traits: Vec<Trait>,
    /// The speeds its indicator can show, km/h.
    pub speeds: Vec<i32>,
    /// The speed of an indicator which is a plate, km/h.
    pub speed_plate: Option<i32>,
    /// From a warning disc to what it warns of, metres. None: as far as usual.
    pub distance: Option<f64>,
    /// The next signal, or the one a disc tells of.
    pub refers_to: Option<String>,
    /// The warning discs and the repeaters it tells what it shows.
    pub tells: Vec<String>,
    /// The models it lights, by the names of their instances.
    pub models: Vec<(Part, String)>,
    /// What it does in its own way, each aspect once.
    pub own: Vec<Own>,
}

/// The words of a statement, taken one by one.
struct Words<'a>(&'a [String]);

impl Words<'_> {
    fn next_is(&mut self, word: &str) -> bool {
        let is_next = self.0.first().is_some_and(|next| next.eq_ignore_ascii_case(word));
        if is_next {
            self.0 = &self.0[1..];
        }
        is_next
    }

    /// The next word if it can be read as wanted, else it stays.
    fn take<T>(&mut self, read: impl FnOnce(&str) -> Option<T>) -> Option<T> {
        let (next, rest) = self.0.split_first()?;
        let value = read(next)?;
        self.0 = rest;
        Some(value)
    }

    fn text(&mut self) -> Option<String> {
        self.take(|word| Some(word.to_owned()))
    }

    fn name(&mut self) -> Option<String> {
        self.take(|word| Some(word.to_ascii_lowercase()))
    }

    fn real(&mut self) -> Option<f64> {
        self.take(real)
    }

    fn whole(&mut self) -> Option<i32> {
        self.take(whole)
    }

    fn choice<T: Copy>(&mut self, choices: &[(&str, T)]) -> Option<T> {
        let chosen = |word: &str| choices.iter().find(|(name, _)| word.eq_ignore_ascii_case(name));
        self.take(|word| chosen(word).map(|(_, value)| *value))
    }

    /// As many as there are, one at least.
    fn several<T>(&mut self, mut take: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let values: Vec<T> = std::iter::from_fn(|| take(self)).collect();
        (!values.is_empty()).then_some(values)
    }
}

/// The whole word as a number. One past the range, or so small that not every library reads it alike, is none.
fn real(word: &str) -> Option<f64> {
    let is_plain = word
        .bytes()
        .all(|byte| byte.is_ascii_digit() || b"+-.eE".contains(&byte));
    let number: f64 = word.parse().ok().filter(|_| is_plain)?;
    (number == 0.0 || number.is_normal()).then_some(number)
}

fn whole(word: &str) -> Option<i32> {
    let number = real(word)?;
    (number.abs() <= f64::from(i32::MAX) && number == number.trunc()).then_some(number as i32)
}

impl Signal {
    /// Reads the words after `signal` up to `endsignal`, which isn't among them. The fault of one which can't be read.
    pub(crate) fn read(node: Node, place: &Place, words: &[String]) -> Result<Self, String> {
        let mut words = Words(words);
        let mut numbers = [0.0; 4];
        for (number, what) in numbers.iter_mut().zip(["x", "y", "z", "heading"]) {
            *number = words.real().ok_or_else(|| match words.0.first() {
                Some(word) => format!("the {what} is \"{}\", not a number", shown(word)),
                None => "not a signal with its place and heading".to_owned(),
            })?;
        }
        let [x, y, z, heading] = numbers;
        let mut signal = Self {
            node,
            position: place.point(DVec3::new(x, y, z)),
            heading: heading + f64::from(place.rotation().y),
            system: SYSTEMS[0].to_owned(),
            kind: Kind::default(),
            place: None,
            lamps: String::new(),
            stripes: String::new(),
            arms: 0,
            traits: Vec::new(),
            speeds: Vec::new(),
            speed_plate: None,
            distance: None,
            refers_to: None,
            tells: Vec::new(),
            models: Vec::new(),
            own: Vec::new(),
        };
        let mut given: Vec<String> = Vec::new();
        // as written, for `dark` and `Dark` are told apart here
        let mut told: Vec<String> = Vec::new();
        while let Some(word) = words.name() {
            let is_repeated = matches!(&*word, "tells" | "model" | "aspect");
            if !is_repeated && given.contains(&word) {
                return Err(format!("the property {word} twice"));
            }
            match signal.property(&word, &mut words, &mut told) {
                None => return Err(format!("an unknown property \"{}\"", shown(&word))),
                Some(Ok(true)) => {}
                Some(Ok(false)) => return Err(format!("the property {word} without its value")),
                Some(Err(fault)) => return Err(fault),
            }
            given.push(word);
        }
        if !given.iter().any(|word| word == "kind") {
            return Err("the field kind has to have a value".to_owned());
        }
        Ok(signal)
    }

    /// Takes the value of a property: false where it has none. None for a word which is no property.
    fn property(
        &mut self,
        word: &str,
        words: &mut Words<'_>,
        told: &mut Vec<String>,
    ) -> Option<Result<bool, String>> {
        /// Puts a value in its place; false without one.
        fn put<T>(into: &mut T, value: Option<T>) -> bool {
            value.map(|value| *into = value).is_some()
        }
        fn put_some<T>(into: &mut Option<T>, value: Option<T>) -> bool {
            *into = value;
            into.is_some()
        }
        Some(Ok(match word {
            "kind" => put(&mut self.kind, words.choice(&KINDS)),
            "system" => {
                let is_given = put(&mut self.system, words.name());
                if is_given && !SYSTEMS.contains(&&*self.system) {
                    return Some(Err(format!(
                        "an unknown signalling system \"{}\"",
                        shown(&self.system)
                    )));
                }
                is_given
            }
            "place" => match words.text() {
                None => false,
                Some(place) => {
                    self.place = match &*place.to_ascii_lowercase() {
                        "entry" => Some(Standing::Entry),
                        "exit" => Some(Standing::Exit),
                        // a parameter left out where a template is placed
                        "none" => None,
                        _ => {
                            return Some(Err(format!(
                                "an unknown place \"{}\", neither entry nor exit",
                                shown(&place)
                            )));
                        }
                    };
                    true
                }
            },
            "lamps" => put(&mut self.lamps, words.name()),
            "stripes" => put(&mut self.stripes, words.name()),
            "arms" => put(&mut self.arms, words.whole()),
            "traits" => put(&mut self.traits, words.several(|words| words.choice(&TRAITS))),
            "speeds" => put(&mut self.speeds, words.several(Words::whole)),
            "speedplate" => put_some(&mut self.speed_plate, words.whole()),
            "distance" => put_some(&mut self.distance, words.real()),
            "refersto" => put_some(&mut self.refers_to, words.name()),
            "tells" => words.name().map(|name| self.tells.push(name)).is_some(),
            "model" => {
                let model = words.choice(&PARTS).zip(words.name());
                model.map(|model| self.models.push(model)).is_some()
            }
            "aspect" => match aspect(words) {
                None => false,
                Some(own) => return Some(self.take_own(own, told).map(|()| true)),
            },
            _ => return None,
        }))
    }

    fn take_own(&mut self, mut own: Own, told: &mut Vec<String>) -> Result<(), String> {
        if own.cell.is_none() && own.lights.is_empty() {
            return Err("an aspect with neither its cell nor its lights".to_owned());
        }
        if told.contains(&own.aspect) {
            return Err(format!("the aspect {} twice", shown(&own.aspect)));
        }
        told.push(own.aspect.clone());
        if own.aspect.eq_ignore_ascii_case(DARK) {
            own.aspect.clear();
        }
        match self.own.iter_mut().find(|known| known.aspect == own.aspect) {
            Some(known) => {
                known.cell = own.cell.or(known.cell.take());
                known.lights = own.lights;
            }
            None => self.own.push(own),
        }
        Ok(())
    }
}

/// `<name> [cell <command> <value> <value>] [lights <value>...]`.
fn aspect(words: &mut Words<'_>) -> Option<Own> {
    let mut own = Own {
        aspect: words.text()?,
        ..Own::default()
    };
    if words.next_is("cell") {
        own.cell = Some((words.text()?, [words.real()?, words.real()?]));
    }
    if words.next_is("lights") {
        own.lights = words.several(Words::whole)?;
    }
    Some(own)
}

/// The cases of `tests/unit/test_world_source_signal.cpp`.
#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn read(text: &str) -> Result<Signal, String> {
        let words: Vec<String> = text.split_ascii_whitespace().map(str::to_owned).collect();
        Signal::read(Node::default(), &Place::default(), &words)
    }

    #[test]
    fn the_properties_may_come_in_any_order() {
        let signal = read(
            "1 2 3 45 refersto B Traits independent lefttrack speeds 40 60 tells ToA lamps ZPCPB kind main tells RepA \
             speedplate 80 aspect Sz cell SetVelocity 20 0 lights 0 0 0 0 2 aspect dark lights 0",
        )
        .expect("it can be read");
        assert_eq!(signal.position, DVec3::new(1.0, 2.0, 3.0));
        assert_eq!((signal.heading, &*signal.system), (45.0, "pl.ie1"));
        assert_eq!(signal.refers_to.as_deref(), Some("b"));
        assert_eq!(signal.tells, ["toa", "repa"]);
        assert_eq!((signal.kind, &*signal.lamps), (Kind::Main, "zpcpb"));
        assert_eq!(signal.traits, [Trait::Independent, Trait::LeftTrack]);
        assert_eq!((signal.place, signal.distance), (None, None));
        assert_eq!((signal.speeds, signal.speed_plate), (vec![40, 60], Some(80)));
        let [sz, dark] = &signal.own[..] else {
            panic!("{:?}", signal.own);
        };
        assert_eq!((&*sz.aspect, &*sz.lights), ("Sz", &[0, 0, 0, 0, 2][..]));
        assert_eq!(sz.cell, Some(("SetVelocity".to_owned(), [20.0, 0.0])));
        assert_eq!((&*dark.aspect, &dark.cell, &*dark.lights), ("", &None, &[0][..]));
    }

    #[test]
    fn every_property_is_read() {
        let signal = read(
            "10.5 0 -3 90 kind distant system PL.IE1 stripes Z arms 2 distance 700 model lamps A model stripes As \
             model lefttrack Aw24 aspect S1 lights 1 -1",
        )
        .expect("it can be read");
        assert_eq!((signal.kind, signal.arms), (Kind::Distant, 2));
        assert_eq!((&*signal.stripes, signal.distance), ("z", Some(700.0)));
        let models = [
            (Part::Lamps, "a"),
            (Part::Stripes, "as"),
            (Part::LeftTrack, "aw24"),
        ];
        assert_eq!(signal.models, models.map(|(part, name)| (part, name.to_owned())));
        assert_eq!(signal.own[0].lights, [1, -1]);
        for (word, kind) in KINDS {
            assert_eq!(
                read(&format!("0 0 0 0 kind {word}")).map(|signal| signal.kind),
                Ok(kind)
            );
        }
        for (word, own) in TRAITS {
            let traits = read(&format!("0 0 0 0 kind main traits {word}")).map(|signal| signal.traits);
            assert_eq!(traits, Ok(vec![own]));
        }
    }

    #[test]
    fn one_which_cant_be_read_is_refused() {
        for words in [
            "0 0 0 0 lamps zc",
            "0 0 0 0 kind mast",
            "0 0 0 0 kind",
            "0 0 0 kind main",
            "0 0 0",
            "0 0 0 0 kind main kind main",
            "0 0 0 0 kind main arms 1.5",
            "0 0 0 0 kind main speeds",
            "0 0 0 0 kind main speeds 3000000000",
            "0 0 0 0 kind main speedplate (p3)",
            "0 0 0 0 kind main traits (p3)",
            "0 0 0 0 kind main refersto",
            "0 0 0 0 kind main place",
            "0 0 0 0 kind main tells",
            "0 0 0 0 kind main next B",
            "0 0 0 0 kind main system xx",
            "0 0 0 0 kind main aspect Sz",
            "0 0 0 0 kind main model A",
            "0 0 0 0 kind main model lamps",
            "0 0 0 0 kind main aspect Sz cell SetVelocity 20",
            "0 0 0 0 kind main aspect Sz lights 1 aspect Sz lights 2",
            "0 0 0 0 kind main place platform",
            "0 0 1e999 0 kind main",
            "0 0 1e-320 0 kind main",
            "0 0 nan 0 kind main",
        ] {
            assert!(read(words).is_err(), "{words}");
        }
    }

    #[test]
    fn a_main_signal_tells_where_it_stands() {
        for (word, place) in [
            ("Entry", Some(Standing::Entry)),
            ("exit", Some(Standing::Exit)),
            ("none", None),
        ] {
            let signal = read(&format!("0 0 0 0 kind main place {word}"));
            assert_eq!(signal.map(|signal| signal.place), Ok(place), "{word}");
        }
    }

    proptest! {
        #[test]
        fn any_words_are_read_or_refused(words in proptest::collection::vec(
            "(kind|main|aspect|dark|cell|lights|model|lamps|tells|traits|shunting|speeds|place|[-+]?[0-9]{1,12}|[a-zż]{0,4})", 0..24,
        )) {
            let _ = Signal::read(Node::default(), &Place::default(), &words);
        }
    }
}

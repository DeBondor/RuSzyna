// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/destinations.cpp
//! Where a vehicle goes, as its sign shows it, and what is said about it to the passengers.
//!
//! The sign is a texture from the folder of the vehicle, or one drawn by a script. Here is only what to ask for; whoever has
//! the files finds out whether it is there.

use rsz_model::{Model, Skin, SubmodelId, Surface};
use rsz_physics::VehicleState;
use rsz_vehicle_def::screens::{DestinationSign, Language, Sharing, SignScript};
use serde::{Deserialize, Serialize};

/// The name of a train without a timetable. It is written so in the files.
const NO_TRAIN: &str = "none";

/// The sign on the model of a vehicle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sign {
    /// Its submodel: the one with the fourth of the replaceable textures.
    pub submodel: SubmodelId,
    /// It shines, so it is dark without voltage. One without a light is a board, which stays till it is changed.
    pub has_light: bool,
}

impl Sign {
    /// The sign of a model, if it has one.
    pub fn find(model: &Model) -> Option<Self> {
        let fourth = Skin::numbered(4)?;
        // the original looks at the one after it before the ones below it, which only counts for a model with two signs
        let (submodel, sign) = model
            .iter()
            .find(|(_, submodel)| submodel.surface == Surface::Skin(fourth))?;
        Some(Self {
            submodel,
            has_light: sign.self_illumination != -1.0,
        })
    }

    /// What it shows. `driven` is whether the vehicle is in a train with a driver.
    pub fn shows(&self, destination: &Destination, state: &VehicleState, driven: bool) -> Showing {
        let voltage = &state.electrics.low_voltage;
        let powered = voltage.power_24v || voltage.power_110v;
        Showing {
            destination: destination.up && (!self.has_light || (powered && driven)),
            lit: self.has_light && powered,
        }
    }
}

/// What a sign shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Showing {
    /// The destination, otherwise the texture of the sign switched off.
    pub destination: bool,
    /// It shines.
    pub lit: bool,
}

/// Where a vehicle goes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Destination {
    /// The station.
    pub station: String,
    /// The number of the train.
    pub train: String,
    /// The sign has something to show.
    pub up: bool,
}

impl Destination {
    /// Another train, or another station.
    pub fn set(&mut self, station: &str, train: &str) {
        *self = Self {
            station: station.to_owned(),
            train: train.to_owned(),
            up: true,
        };
    }

    /// The train is over. A board stays up till somebody changes it.
    pub fn clear(&mut self, sign: Option<Sign>) {
        if sign.is_some_and(|sign| sign.has_light) {
            self.up = false;
        }
    }

    /// The names of the textures to try in the folder of the vehicle, the first which is there counts: of the train, then of
    /// the station, each of them for its type first. One which starts with `make:` isn't a file, but asks for a script.
    pub fn textures(&self, type_name: &str) -> Vec<String> {
        let mut names = Vec::new();
        for text in [&self.train, &self.station] {
            if text.starts_with("make:") {
                names.push(text.clone());
            } else if !text.is_empty() {
                let plain = plain_letters(text);
                names.push(format!("{plain}@{type_name}").to_lowercase());
                names.push(plain.to_lowercase());
            }
        }
        names
    }

    /// The script which draws the sign when there is no texture. `runs` tells which languages there is something to run with;
    /// one of its own is before that of the original. Nothing for a train without a timetable.
    pub fn script<'s>(
        &self,
        signs: &'s DestinationSign,
        runs: impl Fn(Language) -> bool,
    ) -> Option<&'s SignScript> {
        if self.train == NO_TRAIN {
            return None;
        }
        [Language::Lua, Language::Wasm, Language::Python]
            .into_iter()
            .find_map(|language| {
                signs
                    .scripts
                    .iter()
                    .find(|script| script.language == language && runs(language))
            })
    }
}

/// Which vehicle a picture is drawn for.
#[derive(Clone, Copy, Debug)]
pub struct Drawn<'a> {
    /// The name of the vehicle.
    pub name: &'a str,
    /// Its type.
    pub type_name: &'a str,
    /// The name of the vehicle whose driver has the timetable: carriages of two trains may have the same name.
    pub driver: &'a str,
    /// The name of the train.
    pub train: &'a str,
}

/// What the script is asked with: the parameters after its name. The vehicles with the same ones share a picture.
pub fn request(script: &SignScript, drawn: &Drawn<'_>) -> String {
    let mut request = format!("$timetable={}&_id1={}", drawn.driver, drawn.train);
    match script.sharing {
        Sharing::All => {}
        Sharing::None => request += &format!("&_id2={}", drawn.name),
        Sharing::Type => request += &format!("&_id2={}", drawn.type_name),
    }
    for (key, value) in &script.parameters {
        request += &format!("&{key}={value}");
    }
    request
}

/// A letter for each character of the upper half of windows-1250.
const PLAIN: &[u8; 128] = b"E?,?\"_++?%S<STZZ?`'\"\".--??s>stzz ^^L$A|S^CS<--RZo\xB1,l'uP.,as>L\"lz\
RAAAALCCCEEEEIIDDNNOOOOxRUUUUYTBraaaalccceeeeiiddnnoooo-ruuuuyt?";

/// A text without the marks on its letters, as the names of files have it (`Bezogonkow`).
pub fn plain_letters(text: &str) -> String {
    let bytes = rsz_text::encode_1250(text);
    let plain = |byte: u8| match byte {
        0..0x20 => b' ',
        0x20..0x80 => byte,
        _ => PLAIN[usize::from(byte - 0x80)],
    };
    // the one character which stays past the plain ones is the sign for plus or minus
    bytes.into_iter().map(|byte| char::from(plain(byte))).collect()
}

/// Something said to the passengers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Announcement {
    /// The train comes near a stop.
    Approaching,
    /// It is at a stop.
    Current,
    /// The next stop; the destination follows.
    Next,
    /// Where the train goes.
    Destination,
}

/// A sound of an announcement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Spoken {
    /// The chime before it.
    Chime,
    /// What is said.
    Text(Announcement),
    /// The name of the stop: the next one, this one or the last one.
    StopOf(Announcement),
}

/// The sounds of an announcement one after another. `said` tells which the vehicle has, `named` for which the timetable has the
/// name of the stop; one without either is left out.
pub fn announce(
    what: Announcement,
    chime: bool,
    said: impl Fn(Announcement) -> bool,
    named: impl Fn(Announcement) -> bool,
) -> Vec<Spoken> {
    let mut queue = Vec::new();
    let mut chime = chime;
    let follow_up = (what == Announcement::Next).then_some(Announcement::Destination);
    for what in [Some(what), follow_up].into_iter().flatten() {
        if said(what) && named(what) {
            if std::mem::take(&mut chime) {
                queue.push(Spoken::Chime);
            }
            queue.extend([Spoken::Text(what), Spoken::StopOf(what)]);
        }
    }
    queue
}

#[cfg(test)]
mod tests {
    use rsz_model::{Kind, Submodel};
    use rsz_physics::rig::Rig;

    use super::*;

    #[test]
    fn the_marks_of_the_letters_go() {
        assert_eq!(
            plain_letters("Świętochłowice-Żabią Łódź"),
            "Swietochlowice-Zabia Lodz"
        );
        assert_eq!(plain_letters("Český Těšín\tž"), "Cesky Tesin z");
        assert_eq!(PLAIN.iter().filter(|byte| !byte.is_ascii()).count(), 1);
        let mut destination = Destination::default();
        destination.set("Kędzierzyn-Koźle", "R4517");
        let expected = ["r4517@en57", "r4517", "kedzierzyn-kozle@en57", "kedzierzyn-kozle"];
        assert_eq!(destination.textures("EN57"), expected);
        destination.set("make:sign.py?a=1", "");
        assert_eq!(destination.textures("EN57"), ["make:sign.py?a=1"]);
    }

    fn sign(lit: bool) -> Sign {
        let mut model = Model::default();
        model.add(None, Submodel::new("body", Kind::Group));
        assert_eq!(Sign::find(&model), None);
        let mut submodel = Submodel::new("sign", Kind::Group);
        submodel.surface = Surface::Skin(Skin::numbered(4).expect("there are four"));
        submodel.self_illumination = if lit { 2.0 } else { -1.0 };
        model.add(None, submodel);
        Sign::find(&model).expect("it has one")
    }

    #[test]
    fn a_board_stays_and_a_sign_with_a_light_needs_voltage_and_a_driver() {
        let mut rig = Rig::new();
        let id = rig.wagon("coach");
        let mut destination = Destination::default();
        let mut see = |sign: Sign, destination: &Destination, power: bool, driven: bool| {
            rig.vehicle_mut(id).state.electrics.low_voltage.power_24v = power;
            let showing = sign.shows(destination, rig.state(id), driven);
            (showing.destination, showing.lit)
        };
        let (board, lamp) = (sign(false), sign(true));
        assert_eq!(see(board, &destination, true, true), (false, false));
        destination.set("Opole", "1");
        assert_eq!(see(board, &destination, false, false), (true, false));
        assert_eq!(see(lamp, &destination, false, true), (false, false));
        assert_eq!(see(lamp, &destination, true, false), (false, true));
        assert_eq!(see(lamp, &destination, true, true), (true, true));
        destination.clear(Some(board));
        assert!(destination.up);
        destination.clear(Some(lamp));
        assert_eq!(see(lamp, &destination, true, true), (false, true));
    }

    #[test]
    fn a_script_draws_the_sign_of_a_train_with_a_timetable() {
        let script = |language, sharing| SignScript {
            language,
            script: "scripts/sign".into(),
            sharing,
            parameters: vec![("size".into(), "2".into())],
            ..SignScript::default()
        };
        let signs = DestinationSign {
            scripts: vec![
                script(Language::Python, Sharing::Type),
                script(Language::Lua, Sharing::None),
            ],
            background: None,
        };
        let mut destination = Destination::default();
        destination.set("Opole", "none");
        assert_eq!(destination.script(&signs, |_| true), None);
        destination.set("Opole", "4517");
        let language =
            |runs: fn(Language) -> bool| destination.script(&signs, runs).map(|script| script.language);
        assert_eq!(language(|_| true), Some(Language::Lua));
        assert_eq!(
            language(|language| language == Language::Python),
            Some(Language::Python)
        );
        assert_eq!(language(|_| false), None);
        let drawn = Drawn {
            name: "coach 2",
            type_name: "111a",
            driver: "EP07-1",
            train: "4517",
        };
        assert_eq!(
            request(&signs.scripts[1], &drawn),
            "$timetable=EP07-1&_id1=4517&_id2=coach 2&size=2"
        );
        assert_eq!(
            request(&signs.scripts[0], &drawn),
            "$timetable=EP07-1&_id1=4517&_id2=111a&size=2"
        );
    }

    #[test]
    fn the_destination_is_said_after_the_next_stop_with_one_chime() {
        use Announcement::{Approaching, Destination, Next};
        use Spoken::{Chime, StopOf, Text};
        let all = |_| true;
        let full = [
            Chime,
            Text(Next),
            StopOf(Next),
            Text(Destination),
            StopOf(Destination),
        ];
        assert_eq!(announce(Next, true, all, all), full);
        assert_eq!(
            announce(Next, true, |what| what != Next, all),
            [Chime, Text(Destination), StopOf(Destination)]
        );
        assert_eq!(
            announce(Approaching, false, all, all),
            [Text(Approaching), StopOf(Approaching)]
        );
        assert_eq!(announce(Approaching, true, all, |_| false), []);
    }
}

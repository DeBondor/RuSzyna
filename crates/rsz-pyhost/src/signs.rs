// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/destinations.cpp, utilities/dictionary.cpp, model/Texture.cpp
//! Textures made by a script, named `make:<script>?<parameters>`, and the signs with the destination, which are most
//! of them.

use rsz_scenery::timetable::station_ascii;
use rsz_vehicle_def::screens::{DestinationSign, Language, Sharing, is_inside};

use crate::screens::{Refresh, ScreenRequest};
use crate::state::{Journey, set_timetable};
use crate::values::Values;

/// What the name of a texture made by a script begins with.
const SCHEME: &str = "make:";
/// The name of the parameter which asks for the timetable of a vehicle.
const TIMETABLE: &str = "$timetable";
/// A train without a number, and a sign without a picture.
const NONE: &str = "none";

/// A texture a Python script makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MadeTexture {
    /// The path of the script from the folder of the game, without `.py`, in lower case.
    pub script: String,
    /// What it is given: names in lower case with their values, in the order they stand.
    parameters: Vec<(String, String)>,
}

impl MadeTexture {
    /// Takes the name of a texture apart. Nothing when it isn't one a Python script makes, or when its script would
    /// be outside of the folder of the game. Before it is made, a texture is a grey of 2 x 2 pixels, `C0C0C0`.
    pub fn parse(name: &str) -> Option<Self> {
        let name = name.strip_prefix(SCHEME)?.trim_start_matches(['/', '\\']);
        // the original takes what stands before the first `?` and after the last one
        let (script, parameters) = match (name.split_once('?'), name.rsplit_once('?')) {
            (Some((script, _)), Some((_, parameters))) => (script, parameters),
            _ => (name, ""),
        };
        let script = script.to_lowercase();
        if script.ends_with(".lua") || script.ends_with(".wasm") || !is_inside(&script) {
            return None;
        }
        let parameters = parameters
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| {
                let (key, value) = pair.split_once('=').unwrap_or((pair, pair));
                (key.to_lowercase(), value.to_owned())
            })
            .collect();
        Some(Self { script, parameters })
    }

    /// The vehicle whose timetable the script is given.
    pub fn timetable_of(&self) -> Option<&str> {
        self.parameters
            .iter()
            .rev()
            .find(|(key, _)| key == TIMETABLE)
            .map(|(_, vehicle)| vehicle.as_str())
    }

    /// The values the script gets; `journey` is the timetable of [`timetable_of`](Self::timetable_of), when that
    /// vehicle is there and somebody drives it.
    pub fn values(&self, journey: Option<&Journey>) -> Values {
        let mut values = Values::default();
        for (key, value) in &self.parameters {
            // of two values the later one counts, so the place of the timetable among them matters
            match (key.starts_with('$'), journey) {
                (true, Some(journey)) if key == TIMETABLE => set_timetable(&mut values, journey),
                (true, _) => {}
                (false, _) => values.set(key.as_str(), value.as_str()),
            }
        }
        values
    }

    /// The picture to order: once, and with the values given when it is due.
    pub fn request(&self, priority: f32) -> ScreenRequest {
        ScreenRequest {
            script: self.script.clone(),
            parameters: Values::default(),
            // one renderer makes the signs of all vehicles, as in the original
            owner: String::new(),
            refresh: Refresh::Once,
            priority,
        }
    }
}

/// A vehicle which has a sign.
#[derive(Clone, Copy, Debug)]
pub struct SignOwner<'a> {
    /// Its name.
    pub name: &'a str,
    /// Its type.
    pub type_name: &'a str,
    /// The vehicle whose driver has the timetable: the locomotive, or this one.
    pub driven_from: &'a str,
    /// The number of the train that driver has; nothing without a driver.
    pub train: Option<&'a str>,
}

/// The name of the texture for the sign of a vehicle whose train goes to `station` with the number `train`. Nothing:
/// the sign stays blank.
///
/// `find` looks for a texture of that name in the folder of the vehicle and gives the name to load it by. A vehicle
/// with four textures of its own skin keeps them, and is not to be asked for.
pub fn destination_texture(
    owner: &SignOwner,
    sign: Option<&DestinationSign>,
    train: &str,
    station: &str,
    find: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    let given = [train, station]
        .into_iter()
        .filter(|name| !name.is_empty())
        .find_map(|name| {
            if name.starts_with(SCHEME) {
                return Some(name.to_owned());
            }
            let name = station_ascii(name);
            find(&format!("{name}@{}", owner.type_name).to_lowercase()).or_else(|| find(&name.to_lowercase()))
        });
    if given.is_some() {
        return given;
    }
    let script = sign?
        .scripts
        .iter()
        .find(|script| script.language == Language::Python)?;
    if train == NONE || script.script.is_empty() {
        // a timetable which is empty or broken
        return None;
    }
    let mut name = format!(
        "{SCHEME}{}?{TIMETABLE}={}&_id1={}",
        script.script,
        owner.driven_from,
        owner.train.unwrap_or(NONE)
    );
    match script.sharing {
        Sharing::All => {}
        Sharing::None => name.push_str(&format!("&_id2={}", owner.name)),
        Sharing::Type => name.push_str(&format!("&_id2={}", owner.type_name)),
    }
    for (key, value) in &script.parameters {
        name.push_str(&format!("&{key}={value}"));
    }
    Some(name)
}

/// Whether a sign shows its destination now, or its blank background. One without a light is a board, and stays until
/// somebody changes it. One with a light needs the low voltage, and somebody who drives the train: it is dark on
/// carriages left on a siding.
pub fn shows_destination(has_light: bool, has_low_voltage: bool, has_driver: bool) -> bool {
    !has_light || has_low_voltage && has_driver
}

#[cfg(test)]
mod tests {
    use rsz_vehicle_def::screens::SignScript;

    use super::*;
    use crate::values::Value;

    fn sign(sharing: Sharing) -> DestinationSign {
        let script = SignScript {
            language: Language::Python,
            script: "dynamic/pkp/a/board".to_owned(),
            sharing,
            parameters: vec![("tex".to_owned(), "Red".to_owned())],
            ..SignScript::default()
        };
        DestinationSign {
            scripts: vec![script],
            background: None,
        }
    }

    const OWNER: SignOwner = SignOwner {
        name: "wagon 7",
        type_name: "111A",
        driven_from: "ep07-001",
        train: Some("1234"),
    };

    #[test]
    fn a_name_is_taken_apart_as_in_the_original() {
        let made =
            MadeTexture::parse("make:/Scripts/Board?$timetable=ep07-001&_ID1=1234&Tex=Red&flag").unwrap();
        assert_eq!(made.script, "scripts/board");
        assert_eq!(made.timetable_of(), Some("ep07-001"));
        let values = made.values(None);
        let text = |name: &str| values.get(name).cloned();
        assert_eq!(text("_id1"), Some(Value::from("1234")));
        assert_eq!(text("tex"), Some(Value::from("Red")));
        assert_eq!(text("flag"), Some(Value::from("flag")));
        assert_eq!(values.len(), 3);
        assert_eq!(
            MadeTexture::parse("make:a?x=1?y=2")
                .unwrap()
                .values(None)
                .get("y"),
            Some(&Value::from("2"))
        );
        assert_eq!(MadeTexture::parse("make:a").unwrap().values(None).len(), 0);
        for name in [
            "textures/a",
            "make:a.lua?x",
            "make:b.wasm",
            "make:../a?x",
            "make:c:/a",
            "make:",
            "make:?x",
        ] {
            assert_eq!(MadeTexture::parse(name), None, "{name}");
        }
    }

    #[test]
    fn the_timetable_stands_where_its_parameter_does() {
        let mut journey = Journey::default();
        journey.timetable.train = "of the timetable".to_owned();
        let of = |name: &str| {
            MadeTexture::parse(name)
                .unwrap()
                .values(Some(&journey))
                .get("trainnumber")
                .cloned()
        };
        assert_eq!(
            of("make:a?trainnumber=1&$timetable=x"),
            Some(Value::from("of the timetable"))
        );
        assert_eq!(of("make:a?$timetable=x&trainnumber=1"), Some(Value::from("1")));
    }

    #[test]
    fn a_painted_board_goes_before_a_script() {
        let sign = sign(Sharing::All);
        let found = |names: &'static [&'static str]| {
            destination_texture(&OWNER, Some(&sign), "1234", "Łódź Kaliska", |name| {
                names.contains(&name).then(|| format!("found {name}"))
            })
            .unwrap()
        };
        assert_eq!(found(&["1234", "lodz kaliska"]), "found 1234");
        assert_eq!(
            found(&["lodz kaliska", "lodz kaliska@111a"]),
            "found lodz kaliska@111a"
        );
        assert_eq!(found(&["lodz kaliska"]), "found lodz kaliska");
        assert_eq!(
            found(&[]),
            "make:dynamic/pkp/a/board?$timetable=ep07-001&_id1=1234&tex=Red"
        );
        let given = destination_texture(&OWNER, None, "make:x?a=1", "", |_| None);
        assert_eq!(given.as_deref(), Some("make:x?a=1"));
    }

    #[test]
    fn a_script_draws_for_as_many_vehicles_as_it_says() {
        let of = |sharing| destination_texture(&OWNER, Some(&sign(sharing)), "1234", "", |_| None).unwrap();
        assert!(of(Sharing::None).contains("&_id1=1234&_id2=wagon 7&tex=Red"));
        assert!(of(Sharing::Type).contains("&_id2=111A&"));
        assert_eq!(
            destination_texture(&OWNER, Some(&sign(Sharing::All)), NONE, "", |_| None),
            None
        );
        assert_eq!(destination_texture(&OWNER, None, "1234", "x", |_| None), None);
        let alone = SignOwner { train: None, ..OWNER };
        let name = destination_texture(&alone, Some(&sign(Sharing::All)), "1", "", |_| None).unwrap();
        assert!(name.contains("&_id1=none"));
    }

    proptest::proptest! {
        #[test]
        fn no_name_leads_out_of_the_game(name in "(make:)?[a-zA-Z0-9./\\\\:?&=$ą ]{0,40}") {
            let Some(made) = MadeTexture::parse(&name) else { return Ok(()) };
            proptest::prop_assert!(is_inside(&made.script));
            let values = made.values(Some(&Journey::default()));
            proptest::prop_assert!(values.len() <= name.matches('&').count() + 1 + 16);
            made.request(1.0);
        }
    }

    #[test]
    fn a_lit_sign_needs_power_and_a_driver() {
        assert!(shows_destination(false, false, false));
        assert!(shows_destination(true, true, true));
        assert!(!shows_destination(true, false, true));
        assert!(!shows_destination(true, true, false));
    }
}

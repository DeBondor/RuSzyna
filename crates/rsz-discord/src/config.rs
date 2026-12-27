// SPDX-License-Identifier: MPL-2.0
//! `discord.toml` among the content of RuSzyna: the number of our application at Discord, where the buttons lead, and which vehicles
//! have a picture there. So a link or a picture is changed without another program.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::activity::{Button, is_page};

/// The name of the file.
pub const FILE: &str = "discord.toml";
/// A larger one is none of ours.
const LARGEST: u64 = 256 * 1024;

/// A button on the profile, in both languages.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Link {
    /// What stands on it in Polish.
    pub pl: String,
    /// What stands on it in English.
    pub en: String,
    /// The page it opens.
    pub page: String,
}

/// The picture of a kind of vehicle.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Art {
    /// Its name among the pictures of the application.
    pub picture: String,
    /// A page about the vehicle.
    pub page: Option<String>,
}

/// What the file says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// The number of the application. Without one nothing is shown.
    pub application: String,
    /// The picture for all without one of their own.
    pub logo: String,
    /// The picture of an invitation.
    pub cover: String,
    /// The buttons.
    pub buttons: Vec<Link>,
    /// The vehicles, by what their names begin with: `EU07`.
    pub vehicles: BTreeMap<String, Art>,
}

impl Config {
    /// Reads the text of the file. A page which isn't one of `https` is a fault, for a click of somebody else leads there.
    pub fn read(text: &str) -> Result<Self, String> {
        let read: Self = toml::from_str(text).map_err(|error| error.to_string())?;
        let is_number = (15..=22).contains(&read.application.len())
            && read.application.bytes().all(|byte| byte.is_ascii_digit());
        if !read.application.is_empty() && !is_number {
            return Err("application: the number of an application at Discord was expected".to_owned());
        }
        let pages = read.buttons.iter().map(|button| &button.page);
        let pages = pages.chain(read.vehicles.values().filter_map(|art| art.page.as_ref()));
        match pages.into_iter().find(|page| !is_page(page, 256)) {
            Some(page) => Err(format!("{page}: a page beginning with https:// was expected")),
            None => Ok(read),
        }
    }

    /// Reads the file in a folder.
    pub fn load(folder: &Path) -> Result<Self, String> {
        let path = folder.join(FILE);
        let told = |error: std::io::Error| format!("{}: {error}", path.display());
        if std::fs::metadata(&path).map_err(told)?.len() > LARGEST {
            return Err(format!("{}: larger than {LARGEST} bytes", path.display()));
        }
        let text = std::fs::read_to_string(&path).map_err(told)?;
        Self::read(&text).map_err(|error| format!("{}: {error}", path.display()))
    }

    /// The folder `content` of RuSzyna: beside the program, or in the sources it was built from.
    pub fn folder() -> Option<PathBuf> {
        let program = std::env::current_exe().ok()?;
        let beside = program.ancestors().skip(1).take(4);
        let sources = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().skip(1).take(2);
        beside
            .chain(sources)
            .map(|folder| folder.join("content"))
            .find(|folder| folder.join(FILE).is_file())
    }

    /// The buttons with what stands on them in the language of the player.
    pub fn buttons(&self, polish: bool) -> Vec<Button> {
        let buttons = self.buttons.iter().map(|button| Button {
            label: if polish { &button.pl } else { &button.en }.clone(),
            link: button.page.clone(),
        });
        buttons.collect()
    }

    /// The picture for a vehicle by its name, `EU07-1042` or `eu07-1042a`: the longest beginning which is known.
    pub fn art(&self, name: &str) -> Option<&Art> {
        let name = plain(name);
        let known = self.vehicles.iter().filter(|(kind, _)| {
            let kind = plain(kind);
            // `EN57` is no beginning of `EN571`, but `45WE` is one of `45WE-001`
            let rest = name.strip_prefix(&kind);
            let goes_on = rest.is_some_and(|rest| {
                let is_digit = |letter: Option<char>| letter.is_some_and(|letter| letter.is_ascii_digit());
                !(is_digit(kind.chars().last()) && is_digit(rest.chars().next()))
            });
            goes_on && !kind.is_empty()
        });
        known.max_by_key(|(kind, _)| kind.len()).map(|(_, art)| art)
    }
}

/// A name with small letters and without what is written now one way and now another.
fn plain(name: &str) -> String {
    name.chars()
        .filter(|letter| !letter.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = r#"
        application = "123456789012345678"
        logo = "ruszyna"
        cover = "cover"

        [[buttons]]
        pl = "Strona"
        en = "Page"
        page = "https://example.org/"

        [vehicles]
        EU07 = { picture = "eu07", page = "https://example.org/eu07" }
        EU07A = { picture = "eu07a" }
        45WE = { picture = "45we" }
    "#;

    #[test]
    fn a_vehicle_is_known_by_the_beginning_of_its_name() {
        let config = Config::read(TEXT).expect("no fault");
        let picture = |name: &str| config.art(name).map(|art| art.picture.as_str());
        assert_eq!(picture("EU07-1042"), Some("eu07"));
        assert_eq!(picture("eu07a-001"), Some("eu07a"));
        assert_eq!(picture("45WE-005"), Some("45we"));
        assert_eq!(picture("EU07"), Some("eu07"));
        assert_eq!(picture("EU071"), None);
        assert_eq!(picture("SM42-100"), None);
        assert_eq!(picture(""), None);
    }

    #[test]
    fn what_is_wrong_is_told() {
        for (text, expected) in [
            ("application = \"RuSzyna\"", "application"),
            ("application = \"123456789012345678\"\nsecret = \"x\"", "secret"),
            ("[[buttons]]\npage = \"http://example.org\"", "https://"),
            (
                "[vehicles]\nEU07 = { picture = \"x\", page = \"javascript:x\" }",
                "https://",
            ),
            ("[", "expected"),
        ] {
            let fault = Config::read(text).expect_err(text);
            assert!(fault.contains(expected), "{fault}");
        }
        assert_eq!(Config::read("").expect("nothing is no fault"), Config::default());
    }

    #[test]
    fn the_file_of_the_program_is_well() {
        let folder = Config::folder().expect("content/discord.toml is in the repository");
        let config = Config::load(&folder).expect("no fault");
        assert!(!config.logo.is_empty() && !config.vehicles.is_empty());
        for (kind, art) in &config.vehicles {
            let is_name =
                |letter: char| letter.is_ascii_lowercase() || letter.is_ascii_digit() || letter == '_';
            assert!(
                art.picture.chars().all(is_name) && !art.picture.is_empty(),
                "{kind}"
            );
        }
    }

    proptest::proptest! {
        #[test]
        fn any_text_can_be_read(text in "(application|logo|\\[vehicles\\]|[=\"\\[\\]{}a-zA-Z0-9 \n.:/-]){0,60}", name in ".{0,12}") {
            if let Ok(config) = Config::read(&text) {
                config.art(&name);
            }
        }
    }
}

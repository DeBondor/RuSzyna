// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): launcher/textures_scanner.cpp, launcher/textures_scanner.h
//! The `textures.txt` databases: which skins there are for which vehicles, with their pictures and authors.
//!
//! Each folder of vehicles may have such a file, of these lines, each with what the skin is about after `//`:
//!
//! - `!=e,picture` the kind of the vehicles first named below it;
//! - `skin.mat=vehicle,group,picture//v1,name,...` a skin, for one vehicle or for more with a `=` before each;
//! - `@vehicle=1` it can be driven;
//! - `*vehicle=3,other` what is coupled to what;
//! - `**vehicle=previous,from-to` how the skin of a vehicle follows from that of the one before it;
//! - `^3` from here on every three skins belong together, as the vehicles of a multiple unit.
//!
//! The kind holds to the end of its file. In the original it goes on into the next one, in whatever order the files are found.

use std::collections::{BTreeMap, BTreeSet};

use rsz_text::{Diagnostics, Location, Message, Severity, decode, leading_i64};
use serde::{Deserialize, Serialize};

use crate::macros::data;

/// What a vehicle on a line takes besides its texts, against [`TexturesReader::left`].
const ENTRY: usize = 64;
/// The most a file may take.
const MOST: usize = 1 << 26;

/// What a vehicle is, as the launcher sorts them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[allow(missing_docs)] // the names say it
pub enum VehicleKind {
    ElectricLocomotive,
    DieselLocomotive,
    SteamLocomotive,
    Railcar,
    ElectricMultipleUnit,
    /// A vehicle for works on the track.
    Utility,
    Draisine,
    Tram,
    /// A coach for people.
    Coach,
    /// A wagon for goods.
    Carriage,
    Truck,
    Bus,
    Car,
    Human,
    Animal,
    /// The file doesn't say, or says something nobody knows.
    #[default]
    Unknown,
}

impl VehicleKind {
    /// The kind a letter after `!=` stands for.
    pub fn from_letter(letter: char) -> Self {
        match letter {
            'e' => Self::ElectricLocomotive,
            's' => Self::DieselLocomotive,
            'p' => Self::SteamLocomotive,
            'a' => Self::Railcar,
            'z' => Self::ElectricMultipleUnit,
            'r' => Self::Utility,
            'd' => Self::Draisine,
            't' => Self::Tram,
            'c' => Self::Truck,
            'b' => Self::Bus,
            'o' => Self::Car,
            'h' => Self::Human,
            'f' => Self::Animal,
            // The letters painted on the carriages, and a star for the coaches of all classes. In the original they are one kind, and
            // the star is none.
            '*' | 'A' | 'B' | 'D' | 'W' => Self::Coach,
            'A'..='Z' => Self::Carriage,
            _ => Self::Unknown,
        }
    }
}

data! {
    /// What a skin shows and who made it. Any of the texts may be empty or `?`.
    pub struct SkinInfo {
        /// The number or the name of the vehicle.
        pub name: String,
        /// The mark of its owner.
        pub short_id: String,
        /// Where it is stationed.
        pub location: String,
        /// The day of its last revision, usually as `dd.mm.yyyy`.
        pub revision_date: String,
        /// The year of that day.
        pub revision_year: Option<i32>,
        /// Who did the revision.
        pub revision_company: String,
        /// Who made the texture.
        pub texture_author: String,
        /// Who took the photos it is made from.
        pub photo_author: String,
        /// All of it in lower case, with a letter and a `:` before each field, for the search of the launcher:
        /// `n:name:i:short_id:d:location:r:date:c:company:t:author:p:author`, where a space is written `_`.
        pub search: String,
    }

    /// Where a skin stands among those which belong together.
    pub struct Part {
        /// The number of the whole within its file.
        pub whole: u32,
        /// Its place in there, from the front.
        pub place: u8,
    }

    /// A skin of a vehicle.
    pub struct Skin {
        /// Its name as a scenery gives it, in lower case and without an ending.
        pub name: String,
        /// The group of vehicles it belongs to; it may be empty.
        pub group: String,
        /// The name of its picture, if it has one: see [`picture_file`].
        pub picture: Option<String>,
        /// What the file says about it.
        pub info: Option<SkinInfo>,
        /// The whole it is a part of, as that of a multiple unit. Nothing for a vehicle on its own.
        pub part: Option<Part>,
    }

    /// Behind which vehicle this one may be coupled, and how.
    pub struct CouplingRule {
        /// The vehicle to couple, as a key of [`VehicleDatabase::vehicles`].
        pub vehicle: String,
        /// The bits of the coupling.
        pub coupling: i32,
    }

    /// How the skin of a vehicle follows from the skin of the one it is coupled behind.
    pub struct SkinRule {
        /// The vehicle before it, as a key of [`VehicleDatabase::vehicles`].
        pub previous: String,
        /// The part of the name to replace, and what to put there.
        pub replace: Vec<(String, String)>,
    }

    /// A vehicle of the database.
    pub struct VehicleEntry {
        /// Its folder, empty or with a `/` at the end.
        pub folder: String,
        /// Its type in lower case, which is the name of its `.fiz` and `.mmd`.
        pub type_name: String,
        /// What it is.
        pub kind: VehicleKind,
        /// Whether it can be driven. Nothing if no file says.
        pub controllable: Option<bool>,
        /// Its skins.
        pub skins: Vec<Skin>,
        /// What may be coupled to it.
        pub coupling_rules: Vec<CouplingRule>,
        /// How its skin is found from that of the vehicle before it.
        pub skin_rules: Vec<SkinRule>,
    }

    /// The vehicles of one or more `textures.txt`.
    pub struct VehicleDatabase {
        /// By the folder and the type, both in lower case.
        pub vehicles: BTreeMap<String, VehicleEntry>,
        /// The names of the pictures of the kinds: see [`picture_file`].
        pub kind_pictures: BTreeMap<VehicleKind, String>,
    }
}

/// The file of a picture named in a `textures.txt`.
pub fn picture_file(name: &str) -> String {
    format!("textures/mini/{}.bmp", name.to_ascii_lowercase())
}

impl VehicleDatabase {
    /// The vehicle of the type in the folder, which is empty or ends with `/`.
    pub fn vehicle(&self, folder: &str, type_name: &str) -> Option<&VehicleEntry> {
        self.vehicles.get(&key(folder, type_name))
    }

    /// The groups and the vehicles with a skin in each, as keys of [`Self::vehicles`]. The name of a group is also that of
    /// its picture.
    pub fn groups(&self) -> BTreeMap<&str, BTreeSet<&str>> {
        let mut groups: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for (key, vehicle) in &self.vehicles {
            for skin in &vehicle.skins {
                groups.entry(&skin.group).or_default().insert(key);
            }
        }
        groups
    }

    /// Adds what another database has and this one lacks. So add-ons which each bring a `textures.txt` for the same folder
    /// don't hide the skins of one another; where both have a skin of a name for a vehicle, those of this one stay.
    pub fn merge(&mut self, other: Self) {
        for (key, theirs) in other.vehicles {
            let Some(ours) = self.vehicles.get_mut(&key) else {
                self.vehicles.insert(key, theirs);
                continue;
            };
            if ours.kind == VehicleKind::Unknown {
                ours.kind = theirs.kind;
            }
            ours.controllable = ours.controllable.or(theirs.controllable);
            let known: BTreeSet<String> = ours.skins.iter().map(|skin| skin.name.clone()).collect();
            ours.skins.extend(
                theirs
                    .skins
                    .into_iter()
                    .filter(|skin| !known.contains(&skin.name)),
            );
            let known: BTreeSet<String> = ours
                .coupling_rules
                .iter()
                .map(|rule| rule.vehicle.clone())
                .collect();
            ours.coupling_rules.extend(
                theirs
                    .coupling_rules
                    .into_iter()
                    .filter(|rule| !known.contains(&rule.vehicle)),
            );
            let known: BTreeSet<String> = ours.skin_rules.iter().map(|rule| rule.previous.clone()).collect();
            ours.skin_rules.extend(
                theirs
                    .skin_rules
                    .into_iter()
                    .filter(|rule| !known.contains(&rule.previous)),
            );
        }
        for (kind, picture) in other.kind_pictures {
            self.kind_pictures.entry(kind).or_insert(picture);
        }
    }
}

fn key(folder: &str, type_name: &str) -> String {
    format!("{folder}{type_name}").to_ascii_lowercase()
}

/// Reads the content of the `textures.txt` of a folder, which is empty or ends with `/`.
///
/// A line may be for any number of vehicles, and each of them gets all it says. So that a small file can't fill the memory, what comes
/// after far more than a file of its size has to say is left out.
pub fn read_textures(folder: &str, content: &[u8], diagnostics: &Diagnostics) -> VehicleDatabase {
    let mut reader = TexturesReader {
        folder,
        kind: VehicleKind::Unknown,
        database: VehicleDatabase::default(),
        diagnostics,
        at: Location::new(format!("{folder}textures.txt"), 0),
        together: 1,
        next: Part::default(),
        left: content.len().saturating_mul(16).saturating_add(1 << 16).min(MOST),
    };
    let content = content.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(content);
    for line in content.split(|byte| *byte == b'\n') {
        reader.at.line = reader.at.line.saturating_add(1);
        // the return at the end counts, as in the original, which passes over the marks
        if line.len() >= 3 || line.starts_with(b"^") {
            let read = reader.line(&decode(line.strip_suffix(b"\r").unwrap_or(line)));
            if read.is_none() {
                reader.warn("the lines are for too many vehicles; the rest of the file is left out");
                break;
            }
        }
    }
    reader.database
}

struct TexturesReader<'r> {
    folder: &'r str,
    kind: VehicleKind,
    database: VehicleDatabase,
    diagnostics: &'r Diagnostics,
    at: Location,
    /// So many skins belong together from here on.
    together: u8,
    /// The part the next skin is.
    next: Part,
    /// How many bytes the entries may still take together, [`ENTRY`] and the texts each has for itself.
    left: usize,
}

/// The parts between the separators; nothing after the last one is no part.
fn parts(text: &str, separator: char) -> impl Iterator<Item = &str> {
    text.split_terminator(separator)
}

impl TexturesReader<'_> {
    fn warn(&self, message: impl Into<String>) {
        self.diagnostics
            .report(Severity::Warning, self.at.clone(), message);
    }

    /// `None` when the entries take too much.
    fn line(&mut self, line: &str) -> Option<()> {
        let (content, info) = match line.find("//") {
            Some(start) => (line.get(..start).unwrap_or_default(), line.get(start..)),
            None => (line, None),
        };
        let mut values = parts(content, '=').peekable();
        let target = values.next().unwrap_or_default();
        if values.peek().is_none() {
            if let Some(count) = content.strip_prefix('^') {
                self.together(count);
                return Some(());
            }
            // `$a` and so on are marks for older programs
            if !content.trim().is_empty() && !content.starts_with('$') {
                self.warn(format!(
                    "expected `skin=vehicle,group,picture`, found `{content}`; passed over"
                ));
            }
            return Some(());
        }
        // what is said about a skin is kept twice, once for the search
        let shared = ENTRY + target.len() + 2 * info.map_or(0, str::len);
        let info = info.map(|text| self.info(text));
        let part = (!content.starts_with(['!', '@', '*']))
            .then(|| self.part())
            .flatten();
        while let Some(value) = values.next() {
            self.left = self.left.checked_sub(shared + value.len())?;
            if values.peek().is_some() && value.ends_with(['!', '@', '*']) {
                self.warn(format!("a line end is missing after `{value}`"));
            }
            let value = value.strip_suffix(' ').unwrap_or(value);
            if content.starts_with('!') {
                self.kind(value);
            } else if let Some(vehicle) = target.strip_prefix("**") {
                self.skin_rule(vehicle, value);
            } else if let Some(vehicle) = target.strip_prefix('*') {
                self.coupling_rule(vehicle, value);
            } else if let Some(vehicle) = target.strip_prefix('@') {
                if let Some(vehicle) = self.vehicle(vehicle) {
                    vehicle.controllable = Some(value.starts_with('1'));
                }
            } else {
                self.skin(target, value, info.as_ref(), part.clone());
            }
        }
        Some(())
    }

    /// `^3`: so many skins belong together, until another number comes.
    fn together(&mut self, count: &str) {
        if self.next.place > 0 {
            self.next = Part {
                whole: self.next.whole.saturating_add(1),
                place: 0,
            };
        }
        self.together = leading_i64(count)
            .and_then(|(count, _)| u8::try_from(count).ok())
            .unwrap_or(1);
    }

    /// Which part of a whole the skin of this line is.
    fn part(&mut self) -> Option<Part> {
        if self.together < 2 {
            return None;
        }
        let part = self.next.clone();
        self.next.place += 1;
        if self.next.place >= self.together {
            self.next = Part {
                whole: part.whole.saturating_add(1),
                place: 0,
            };
        }
        Some(part)
    }

    /// The vehicle of that type, made if it is new. Nothing without a name.
    fn vehicle(&mut self, name: &str) -> Option<&mut VehicleEntry> {
        let type_name = name
            .replace('\\', "/")
            .trim_start_matches('/')
            .to_ascii_lowercase();
        if type_name.is_empty() {
            self.warn("expected the name of a vehicle; the entry is left out");
            return None;
        }
        let entry = self.database.vehicles.entry(key(self.folder, &type_name));
        Some(entry.or_insert_with(|| VehicleEntry {
            folder: self.folder.to_owned(),
            type_name,
            kind: self.kind,
            ..VehicleEntry::default()
        }))
    }

    fn kind(&mut self, value: &str) {
        let mut values = parts(value, ',');
        self.kind = VehicleKind::Unknown;
        let Some(letter) = values.next().and_then(|word| word.chars().next()) else {
            return;
        };
        self.kind = VehicleKind::from_letter(letter);
        if self.kind == VehicleKind::Unknown {
            let message =
                Message::new("vehicle.no-kind", "`{letter}` is no kind of vehicles").with("letter", letter);
            self.diagnostics.tell(Severity::Warning, self.at.clone(), message);
        }
        let picture = values.next().unwrap_or_default();
        if !picture.is_empty() {
            self.database
                .kind_pictures
                .entry(self.kind)
                .or_insert_with(|| picture.to_owned());
        }
    }

    fn skin(&mut self, target: &str, value: &str, info: Option<&SkinInfo>, part: Option<Part>) {
        let mut values = parts(value, ',');
        let mut next = || values.next().unwrap_or_default();
        let (vehicle, group, picture) = (next(), next(), next());
        let picture = [picture, group].into_iter().find(|name| !name.is_empty());
        let skin = Skin {
            name: without_ending(&target.to_ascii_lowercase()).to_owned(),
            group: group.to_owned(),
            picture: picture.map(str::to_owned),
            info: info.cloned(),
            part,
        };
        if let Some(vehicle) = self.vehicle(vehicle) {
            vehicle.skins.push(skin);
        }
    }

    fn coupling_rule(&mut self, target: &str, value: &str) {
        let Some(vehicle) = self.vehicle(target) else {
            return;
        };
        let vehicle = key(&vehicle.folder, &vehicle.type_name);
        if value == "?" {
            return;
        }
        // the letter which may follow the number and what stands after the vehicle are for older programs
        let coupling = leading_i64(value).and_then(|(number, _)| i32::try_from(number).ok());
        let connected = value.split(',').nth(1).unwrap_or_default();
        let (Some(coupling), false) = (coupling, connected.is_empty()) else {
            self.warn(format!(
                "expected a coupling and a vehicle, found `{value}`; the rule is left out"
            ));
            return;
        };
        if let Some(connected) = self.vehicle(connected) {
            connected.coupling_rules.push(CouplingRule { vehicle, coupling });
        }
    }

    fn skin_rule(&mut self, target: &str, value: &str) {
        let mut values = parts(value, ',');
        let previous = values.next().unwrap_or_default();
        let replace: Vec<_> = values
            .take_while(|rule| *rule != "-")
            .map(|rule| {
                let mut words = rule.split('-');
                let mut next = || words.next().unwrap_or_default().to_owned();
                (next(), next())
            })
            .collect();
        if self.vehicle(target).is_none() || replace.is_empty() {
            return;
        }
        let Some(previous) = self.vehicle(previous) else {
            return;
        };
        let previous = key(&previous.folder, &previous.type_name);
        if let Some(vehicle) = self.vehicle(target) {
            vehicle.skin_rules.push(SkinRule { previous, replace });
        }
    }

    /// `//v1,name,...`; the fields after the eighth are lost, as in the original.
    fn info(&self, text: &str) -> SkinInfo {
        let mut values = text.split(',');
        values.next(); // the version
        let fields = [(); 7].map(|()| values.next().unwrap_or_default());
        if values.any(|field| !field.trim().is_empty()) {
            self.diagnostics.report(
                Severity::Info,
                self.at.clone(),
                "there is more after the author of the photos; it is lost",
            );
        }
        let [
            name,
            short_id,
            location,
            date,
            company,
            texture_author,
            photo_author,
        ] = fields;
        let spaced = |text: &str| text.replace('_', " ");
        SkinInfo {
            name: name.to_owned(),
            short_id: short_id.to_owned(),
            location: spaced(location),
            revision_date: date.to_owned(),
            revision_year: year(date),
            revision_company: spaced(company),
            texture_author: spaced(texture_author),
            photo_author: spaced(photo_author),
            search: format!(
                "n:{name}:i:{short_id}:d:{location}:r:{date}:c:{company}:t:{texture_author}:p:{photo_author}"
            )
            .to_lowercase(),
        }
    }
}

/// The year of `dd.mm.yyyy`.
fn year(date: &str) -> Option<i32> {
    let year = date.splitn(3, '.').nth(2)?;
    leading_i64(year).and_then(|(year, _)| i32::try_from(year).ok())
}

/// The name without `.mat` and the like. A dot in the name of a folder and the one a name begins with aren't an ending.
fn without_ending(name: &str) -> &str {
    let start = name.rfind(['/', '\\']).map_or(0, |slash| slash + 1);
    match name.rfind('.') {
        Some(dot) if dot > start && name.rfind("..").is_none_or(|dots| dot != dots + 1) => {
            name.get(..dot).unwrap_or(name)
        }
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const FOLDER: &str = "dynamic/rail/fox/";

    fn read(text: &str) -> (VehicleDatabase, Vec<String>) {
        let diagnostics = Diagnostics::default();
        let database = read_textures(FOLDER, text.as_bytes(), &diagnostics);
        (
            database,
            diagnostics.list().iter().map(ToString::to_string).collect(),
        )
    }

    #[test]
    fn a_skin_has_its_vehicle_group_picture_and_authors() {
        let text = "!fox=e,Fox,more\r\nFox-001.MAT=Fox1,FOX,Fox-001//v1,Fox-001,RSZ,Old_Town,02.05.2019,The_Works,Jan_K,Ola_M\r\n";
        let (database, faults) = read(text);
        assert!(faults.is_empty(), "{faults:?}");
        let fox = database.vehicle(FOLDER, "FOX1").unwrap();
        assert_eq!((fox.type_name.as_str(), fox.folder.as_str()), ("fox1", FOLDER));
        assert_eq!(
            (fox.kind, fox.controllable),
            (VehicleKind::ElectricLocomotive, None)
        );
        let skin = &fox.skins[0];
        assert_eq!((skin.name.as_str(), skin.group.as_str()), ("fox-001", "FOX"));
        assert_eq!(
            picture_file(skin.picture.as_deref().unwrap()),
            "textures/mini/fox-001.bmp"
        );
        let info = skin.info.as_ref().unwrap();
        assert_eq!(
            (info.location.as_str(), info.revision_company.as_str()),
            ("Old Town", "The Works")
        );
        assert_eq!(
            (info.texture_author.as_str(), info.photo_author.as_str()),
            ("Jan K", "Ola M")
        );
        assert_eq!(info.revision_year, Some(2019));
        assert_eq!(
            info.search,
            "n:fox-001:i:rsz:d:old_town:r:02.05.2019:c:the_works:t:jan_k:p:ola_m"
        );
        assert_eq!(database.kind_pictures[&VehicleKind::ElectricLocomotive], "Fox");
        assert_eq!(
            database.groups()["FOX"],
            BTreeSet::from(["dynamic/rail/fox/fox1"])
        );
    }

    #[test]
    fn a_skin_may_be_for_many_vehicles_and_have_no_picture_of_its_own() {
        let (database, faults) = read("NONE=fox1,fox =fox2,fox=fox3\n");
        assert!(faults.is_empty(), "{faults:?}");
        let picture = |name: &str| database.vehicle(FOLDER, name).unwrap().skins[0].picture.clone();
        assert_eq!(
            [picture("fox1"), picture("fox2"), picture("fox3")],
            [Some("fox".into()), Some("fox".into()), None]
        );
    }

    #[test]
    fn a_line_is_not_copied_without_end() {
        let many = "=a,b".repeat(20_000);
        let long = "x".repeat(20_000);
        let skins = |database: &VehicleDatabase| {
            let of = |vehicle: &VehicleEntry| vehicle.skins.len() + vehicle.coupling_rules.len();
            database.vehicles.values().map(of).sum::<usize>()
        };
        // what is said about a skin, its name, and the vehicle of a rule all go to each of the many
        let lines = [
            format!("skin{many}//v1,{long}"),
            format!("{long}{many}"),
            format!("*{long}{}", "=3,a".repeat(20_000)),
        ];
        for line in lines {
            let (database, faults) = read(&format!("{line}\nlast=a,b\n"));
            assert_eq!(faults.len(), 1, "{faults:?}");
            assert!(
                faults[0].contains(":1: warning: the lines are for too many vehicles"),
                "{}",
                faults[0]
            );
            let taken = skins(&database) * long.len();
            assert!(taken > 0 && taken < 20 * line.len(), "{taken} of {}", line.len());
        }
        // short lines for some vehicles each are no matter
        let line =
            "skin=a,b=c,d=e,f=g,h//v1,name,short,place,01.01.2020,company,author,photos\n@a=1\n*a=3,c\n";
        let (database, faults) = read(&line.repeat(5000));
        assert!(faults.is_empty(), "{faults:?}");
        assert_eq!(skins(&database), 5 * 5000);
    }

    #[test]
    fn the_skins_of_a_unit_belong_together() {
        let text = "one=a,x\n^2\n1a=a,x\n1b=b,x\n@a=1\n2a=a,x\n2b=b,x\n3a=a,x\n^1\nfour=a,x\n^300\nfive=a,x\n^2\n6a=a,x\n";
        let (database, faults) = read(text);
        assert!(faults.is_empty(), "{faults:?}");
        let parts = |name: &str| -> Vec<(String, Option<(u32, u8)>)> {
            let skins = &database.vehicle(FOLDER, name).unwrap().skins;
            let part = |skin: &Skin| skin.part.as_ref().map(|part| (part.whole, part.place));
            skins.iter().map(|skin| (skin.name.clone(), part(skin))).collect()
        };
        let named = |name: &str, part| (name.to_owned(), part);
        assert_eq!(
            parts("a"),
            [
                named("one", None),
                named("1a", Some((0, 0))),
                named("2a", Some((1, 0))),
                named("3a", Some((2, 0))),
                named("four", None),
                named("five", None),
                // the third one lacks its second part, and this one isn't it
                named("6a", Some((3, 0))),
            ]
        );
        assert_eq!(parts("b"), [named("1b", Some((0, 1))), named("2b", Some((1, 1)))]);
    }

    #[test]
    fn the_kind_is_that_of_the_last_group_before_the_vehicle() {
        let (database, faults) = read("a=one,x\n!b=B,x\nb=two,x\n!c=w,x\nc=three,x\nd=two,x\n");
        assert_eq!(
            faults,
            ["dynamic/rail/fox/textures.txt:4: warning: `w` is no kind of vehicles"]
        );
        let kind = |name: &str| database.vehicle(FOLDER, name).unwrap().kind;
        assert_eq!(
            [kind("one"), kind("two"), kind("three")],
            [VehicleKind::Unknown, VehicleKind::Coach, VehicleKind::Unknown]
        );
    }

    #[test]
    fn rules_join_the_vehicles() {
        let (database, faults) =
            read("@A=1\n@B=0\n*A=55C,B,ACTIVE,AUTO\n*C=?\n**B=A,A-B,x-y,-,p-q\n**C=A,-\n*D=0\n");
        assert_eq!(faults.len(), 1, "{faults:?}");
        let entry = |name: &str| database.vehicle(FOLDER, name).unwrap();
        assert_eq!(
            (entry("a").controllable, entry("b").controllable),
            (Some(true), Some(false))
        );
        let a = format!("{FOLDER}a");
        assert_eq!(
            entry("b").coupling_rules,
            [CouplingRule {
                vehicle: a.clone(),
                coupling: 55
            }]
        );
        let replace = [("A", "B"), ("x", "y")]
            .map(|(from, to)| (from.to_owned(), to.to_owned()))
            .to_vec();
        assert_eq!(entry("b").skin_rules, [SkinRule { previous: a, replace }]);
        assert!(entry("c").skin_rules.is_empty() && entry("c").coupling_rules.is_empty());
    }

    #[test]
    fn marks_and_comments_are_quiet_and_broken_lines_are_told() {
        let (database, faults) = read("$a\r\n^2\r\n//v1,x\n\n  \nno vehicle\nskin=\nskin=,x\nfox=A,B!=s,1\n");
        assert_eq!(faults.len(), 4, "{faults:?}");
        assert_eq!(database.vehicles.len(), 2, "{database:?}");
    }

    #[test]
    fn text_may_be_in_either_code_page() {
        let read = |line: &[u8]| {
            let database = read_textures("", line, &Diagnostics::default());
            database.vehicles["a"].skins[0].info.clone().unwrap().location
        };
        assert_eq!(read(b"x=a,b//v1,n,i,\xA3\xF3d\x9F"), "Łódź");
        assert_eq!(read("x=a,b//v1,n,i,Łódź".as_bytes()), "Łódź");
    }

    #[test]
    fn years_are_read_from_the_dates_which_have_one() {
        assert_eq!(
            ["01.02.2003", "?", "", "2003", "1.2.03 r", "1.2.x"].map(year),
            [Some(2003), None, None, None, Some(3), None]
        );
    }

    #[test]
    fn endings_are_cut_as_in_the_original() {
        let names = [
            "fox.mat",
            "fox.v2/skin",
            "fox.v2/skin.dds",
            ".hidden",
            "..",
            "../fox",
            "plain",
        ];
        assert_eq!(
            names.map(without_ending),
            [
                "fox",
                "fox.v2/skin",
                "fox.v2/skin",
                ".hidden",
                "..",
                "../fox",
                "plain"
            ]
        );
    }

    #[test]
    fn databases_of_add_ons_are_put_together() {
        let (mut ours, _) = read("one=fox,G,ours\none=fox,H\n@fox=1\n");
        let (theirs, _) = read("!g=e,p\none=fox,G,theirs\ntwo=fox,G\n@fox=0\nthree=wolf,W\n");
        ours.merge(theirs);
        let fox = ours.vehicle(FOLDER, "fox").unwrap();
        let skins: Vec<_> = fox
            .skins
            .iter()
            .map(|skin| (skin.name.as_str(), skin.picture.as_deref().unwrap()))
            .collect();
        assert_eq!(skins, [("one", "ours"), ("one", "H"), ("two", "G")]);
        assert_eq!(
            (fox.kind, fox.controllable),
            (VehicleKind::ElectricLocomotive, Some(true))
        );
        assert!(ours.vehicle(FOLDER, "wolf").is_some());
        assert_eq!(ours.kind_pictures[&VehicleKind::ElectricLocomotive], "p");
    }

    proptest! {
        #[test]
        fn garbage_does_no_harm(content in prop::collection::vec(any::<u8>(), 0..400)) {
            read_textures("", &content, &Diagnostics::default());
        }

        #[test]
        fn likely_garbage_does_no_harm(content in "([!@*=,/a.\\\\ \n-]|\\*\\*|//v1,|55|ł){0,80}") {
            let database = read_textures("x/", content.as_bytes(), &Diagnostics::default());
            for (key, vehicle) in &database.vehicles {
                prop_assert_eq!(key, &super::key(&vehicle.folder, &vehicle.type_name));
            }
        }
    }
}

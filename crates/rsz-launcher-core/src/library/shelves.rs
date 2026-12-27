// SPDX-License-Identifier: MPL-2.0
//! The vehicles as somebody who puts a train together looks for them: by series, and what belongs together as one.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::search::Search;
use super::vehicles::{SkinEntry, VehicleType};
use super::{Part, VehicleKind};
use crate::text::plain;

/// What to look for among the vehicles. Everything left out fits all.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VehicleQuery {
    /// Words, as [`Search`] takes them.
    pub search: String,
    /// Only of these kinds.
    pub kinds: Vec<VehicleKind>,
    /// Only of this class.
    pub group: Option<String>,
    /// Only of this series, as [`VehicleSeries::name`] gives it.
    pub series: Option<String>,
    /// Only of this add-on.
    pub addon: Option<String>,
    /// Only those one can drive.
    pub drivable: bool,
    /// Only those which go by rail and have a definition: no cars, bicycles and people.
    pub on_rails: bool,
    /// How many to leave out from the beginning.
    pub skip: usize,
    /// The most to give; 0 for 100.
    pub limit: usize,
}

/// A vehicle which comes with another one, as the trailer of a multiple unit.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitPart {
    /// Its vehicle.
    pub id: String,
    /// The folder of the vehicle in `dynamic/`.
    #[serde(default)]
    pub folder: String,
    /// The definition of the vehicle.
    #[serde(default)]
    pub model: String,
    /// The skin.
    pub skin: String,
}

/// A skin which fits a query, with those it belongs together with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VehicleHit {
    /// Its vehicle.
    pub id: String,
    /// The folder of the vehicle in `dynamic/`.
    pub folder: String,
    /// The definition of the vehicle.
    pub model: String,
    /// What the vehicle is.
    pub kind: VehicleKind,
    /// The skin.
    pub skin: SkinEntry,
    /// What stands behind it, as the other vehicles of a multiple unit.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rest: Vec<UnitPart>,
}

/// Some of the skins which fit, and how many there are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VehiclePage {
    /// All which fit, also those not given here.
    pub total: usize,
    /// Those asked for, by kind, series and name; those with the words in their series and their name come first.
    pub hits: Vec<VehicleHit>,
}

/// Vehicles of one series.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VehicleSeries {
    /// What it is called, as `EP07`.
    pub name: String,
    /// What its vehicles are.
    pub kind: VehicleKind,
    /// So many there are. A multiple unit is one.
    pub count: usize,
    /// One of them, to show the series by.
    pub example: VehicleHit,
}

type Painted<'v> = (&'v VehicleType, &'v SkinEntry);

/// A vehicle with a skin, or several which belong together, from the front.
struct Whole<'v> {
    first: Painted<'v>,
    rest: Vec<Painted<'v>>,
    series: String,
}

impl<'v> Whole<'v> {
    fn new(first: Painted<'v>, rest: Vec<Painted<'v>>) -> Self {
        let mut whole = Self {
            first,
            rest,
            series: String::new(),
        };
        whole.series = whole.name_of_series();
        whole
    }

    fn parts(&self) -> impl Iterator<Item = Painted<'v>> {
        std::iter::once(self.first).chain(self.rest.iter().copied())
    }

    /// The class the skin is listed under. The vehicles of a unit are of classes like `EN57-RA` and `EN57-S`: what they have in
    /// common is the series. Without a class it's the folder, which is named by the series and a version.
    fn name_of_series(&self) -> String {
        let class = |skin: &'v SkinEntry| skin.group.trim();
        let (vehicle, skin) = self.first;
        if class(skin).is_empty() {
            let folder = vehicle.folder.trim_end_matches('/');
            let folder = folder.rsplit('/').next().unwrap_or(folder);
            let versioned = |(_, version): &(&str, &str)| {
                !version.is_empty() && version.chars().all(|letter| letter.is_ascii_digit())
            };
            let name = folder
                .rsplit_once("_v")
                .filter(versioned)
                .map_or(folder, |(name, _)| name);
            return if name.is_empty() { &vehicle.model } else { name }.to_uppercase();
        }
        let common = self
            .rest
            .iter()
            .map(|(_, skin)| class(skin))
            .filter(|class| !class.is_empty())
            .fold(class(skin), |common, class| {
                let end = common
                    .char_indices()
                    .zip(class.chars())
                    .find(|((_, one), other)| !one.eq_ignore_ascii_case(other))
                    .map_or(common.len().min(class.len()), |((at, _), _)| at);
                common.get(..end).unwrap_or(common)
            })
            .trim_end_matches(['-', '_', ' ']);
        if common.chars().count() < 2 {
            class(skin)
        } else {
            common
        }
        .to_owned()
    }

    fn fits(&self, query: &VehicleQuery, search: &Search) -> bool {
        let any = |fits: &dyn Fn(&VehicleType, &SkinEntry) -> bool| {
            self.parts().any(|(vehicle, skin)| fits(vehicle, skin))
        };
        let same = |one: &str, wanted: &Option<String>| {
            wanted
                .as_ref()
                .is_none_or(|wanted| one.eq_ignore_ascii_case(wanted))
        };
        (query.kinds.is_empty() || any(&|vehicle, _| query.kinds.contains(&vehicle.kind)))
            && (query.addon.is_none() || any(&|vehicle, _| vehicle.addon == query.addon))
            && (!query.drivable || any(&|vehicle, _| vehicle.is_drivable()))
            && (!query.on_rails || self.parts().all(|(vehicle, _)| on_rails(vehicle)))
            && any(&|_, skin| same(&skin.group, &query.group))
            && same(&self.series, &query.series)
            && any(&|vehicle, skin| {
                let about = skin.info.as_ref();
                let texts = [
                    skin.name.as_str(),
                    &vehicle.id,
                    &skin.group,
                    &self.series,
                    about.map_or("", |info| &info.search),
                ]
                .map(plain);
                let texts = texts.each_ref().map(String::as_str);
                search.fits(&texts, about.and_then(|info| info.revision_year))
            })
    }

    /// How near it is to what was looked for: 0 where the words are in its series, 1 in its name, and 2 anywhere, as in the name of who
    /// made its texture.
    fn distance(&self, search: &Search) -> u8 {
        let series = plain(&self.series);
        let name = |(_, skin): Painted<'v>| {
            let name = skin.info.as_ref().map_or("", |info| &info.name);
            [plain(name), plain(&skin.name)]
        };
        let year = self.first.1.info.as_ref().and_then(|info| info.revision_year);
        if search.fits(&[&series], year) {
            0
        } else if self
            .parts()
            .map(name)
            .any(|[name, skin]| search.fits(&[&series, &name, &skin], year))
        {
            1
        } else {
            2
        }
    }

    /// The order of the shelves: by kind, series and name.
    fn order(&self) -> (VehicleKind, String, &'v str, &'v str) {
        let (vehicle, skin) = self.first;
        (vehicle.kind, self.series.to_lowercase(), &skin.name, &vehicle.id)
    }

    fn hit(&self) -> VehicleHit {
        let (vehicle, skin) = self.first;
        VehicleHit {
            id: vehicle.id.clone(),
            folder: vehicle.folder.clone(),
            model: vehicle.model.clone(),
            kind: vehicle.kind,
            skin: skin.clone(),
            rest: self
                .rest
                .iter()
                .map(|(vehicle, skin)| UnitPart {
                    id: vehicle.id.clone(),
                    folder: vehicle.folder.clone(),
                    model: vehicle.model.clone(),
                    skin: skin.name.clone(),
                })
                .collect(),
        }
    }
}

fn on_rails(vehicle: &VehicleType) -> bool {
    vehicle.facts.as_ref().is_some_and(|facts| facts.rail)
}

/// All there is, with what belongs together put together.
fn wholes(types: &BTreeMap<String, VehicleType>) -> Vec<Whole<'_>> {
    let mut alone = Vec::new();
    let mut together: BTreeMap<u32, Vec<(u8, Painted<'_>)>> = BTreeMap::new();
    for (vehicle, skin) in types
        .values()
        .flat_map(|vehicle| vehicle.skins.iter().map(move |skin| (vehicle, skin)))
    {
        match &skin.part {
            Some(Part { whole, place }) => together
                .entry(*whole)
                .or_default()
                .push((*place, (vehicle, skin))),
            None => alone.push(Whole::new((vehicle, skin), Vec::new())),
        }
    }
    for mut parts in together.into_values() {
        parts.sort_by_key(|(place, _)| *place);
        let mut parts = parts.into_iter().map(|(_, part)| part);
        if let Some(first) = parts.next() {
            alone.push(Whole::new(first, parts.collect()));
        }
    }
    alone
}

fn fitting<'v>(
    types: &'v BTreeMap<String, VehicleType>,
    query: &VehicleQuery,
    search: &Search,
) -> Vec<Whole<'v>> {
    let mut found: Vec<Whole<'_>> = wholes(types)
        .into_iter()
        .filter(|whole| whole.fits(query, search))
        .collect();
    found.sort_by_cached_key(Whole::order);
    found
}

/// Finds skins.
pub(super) fn find(types: &BTreeMap<String, VehicleType>, query: &VehicleQuery) -> VehiclePage {
    let search = Search::parse(&query.search);
    let mut found = fitting(types, query, &search);
    if !query.search.trim().is_empty() {
        found.sort_by_cached_key(|whole| whole.distance(&search));
    }
    let limit = if query.limit == 0 { 100 } else { query.limit };
    VehiclePage {
        total: found.len(),
        hits: found
            .iter()
            .skip(query.skip)
            .take(limit)
            .map(Whole::hit)
            .collect(),
    }
}

/// Finds series.
pub(super) fn series(types: &BTreeMap<String, VehicleType>, query: &VehicleQuery) -> Vec<VehicleSeries> {
    let found = fitting(types, query, &Search::parse(&query.search));
    let is_same = |one: &Whole<'_>, other: &Whole<'_>| {
        one.first.0.kind == other.first.0.kind && one.series.eq_ignore_ascii_case(&other.series)
    };
    found
        .chunk_by(is_same)
        .filter_map(|run| {
            // one which can be drawn and of which more is known than its name
            let good = |whole: &&Whole<'_>| whole.first.0.facts.is_some();
            let example = run
                .iter()
                .filter(good)
                .find(|whole| whole.first.1.info.is_some())
                .or_else(|| run.iter().find(good))
                .or(run.first())?;
            Some(VehicleSeries {
                name: example.series.clone(),
                kind: example.first.0.kind,
                count: run.len(),
                example: example.hit(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The name, the group, and the length of the set with the place in it.
    type Skin<'a> = (&'a str, &'a str, Option<(u32, u8)>);

    fn vehicle(id: &str, kind: VehicleKind, skins: &[Skin<'_>]) -> (String, VehicleType) {
        let (folder, model) = id.rsplit_once('/').unwrap();
        let skins = skins.iter().map(|(name, group, part)| SkinEntry {
            name: (*name).to_owned(),
            group: (*group).to_owned(),
            part: part.map(|(whole, place)| Part { whole, place }),
            ..SkinEntry::default()
        });
        let vehicle = VehicleType {
            id: id.to_owned(),
            folder: folder.to_owned(),
            model: model.to_owned(),
            kind,
            skins: skins.collect(),
            ..VehicleType::default()
        };
        (id.to_owned(), vehicle)
    }

    fn yard() -> BTreeMap<String, VehicleType> {
        use VehicleKind as K;
        BTreeMap::from([
            vehicle(
                "made/fox_v2/a",
                K::ElectricMultipleUnit,
                &[
                    ("fox-1a", "FOX-RA", Some((0, 0))),
                    ("fox-2a", "FOX-RA", Some((1, 0))),
                ],
            ),
            vehicle(
                "made/fox_v2/s",
                K::ElectricMultipleUnit,
                &[
                    ("fox-1s", "FOX-S", Some((0, 1))),
                    ("fox-2s", "FOX-S", Some((1, 1))),
                ],
            ),
            vehicle("made/hen_v1/hen", K::ElectricLocomotive, &[("hen-1", "", None)]),
            vehicle(
                "made/owl/owl",
                K::ElectricLocomotive,
                &[
                    ("owl-1", "OWL", None),
                    ("owl-2", "Owl", None),
                    ("owl-3", "OWL-3000", None),
                ],
            ),
        ])
    }

    #[test]
    fn a_unit_is_found_as_one_by_any_of_its_vehicles() {
        let yard = yard();
        let of = |search: &str| {
            let query = VehicleQuery {
                search: search.to_owned(),
                ..VehicleQuery::default()
            };
            let page = find(&yard, &query);
            let names = page.hits.into_iter().map(|hit| {
                let rest = hit.rest.into_iter().map(|section| section.skin);
                std::iter::once(hit.skin.name).chain(rest).collect::<Vec<_>>()
            });
            (page.total, names.collect::<Vec<_>>())
        };
        assert_eq!(
            of("fox-2s"),
            (1, vec![vec!["fox-2a".to_owned(), "fox-2s".to_owned()]])
        );
        assert_eq!(of("fox").0, 2);
        assert_eq!(of("").0, 6);
    }

    #[test]
    fn what_is_called_by_the_words_comes_first() {
        let mut yard = yard();
        for vehicle in yard.values_mut() {
            for skin in &mut vehicle.skins {
                let words = if skin.name == "hen-1" { "t:owl:" } else { "" };
                skin.info = Some(crate::library::SkinInfo {
                    name: if skin.name == "fox-2a" { "Night owl" } else { "" }.to_owned(),
                    search: words.to_owned(),
                    ..Default::default()
                });
            }
        }
        let query = VehicleQuery {
            search: "owl".to_owned(),
            ..VehicleQuery::default()
        };
        let mut info = yard.get_mut("made/fox_v2/a").unwrap().skins[1]
            .info
            .take()
            .unwrap();
        info.search = "n:night_owl:".to_owned();
        yard.get_mut("made/fox_v2/a").unwrap().skins[1].info = Some(info);
        let names: Vec<_> = find(&yard, &query)
            .hits
            .into_iter()
            .map(|hit| hit.skin.name)
            .collect();
        assert_eq!(names, ["owl-1", "owl-2", "owl-3", "fox-2a", "hen-1"]);
        // a series is one also when its vehicles fit by different words
        let count = |series: &VehicleSeries| (series.name.clone(), series.count);
        let series: Vec<_> = series(&yard, &query).iter().map(count).collect();
        assert_eq!(series.len(), 4, "{series:?}");
    }

    #[test]
    fn the_series_are_what_the_classes_have_in_common() {
        let series: Vec<_> = series(&yard(), &VehicleQuery::default())
            .into_iter()
            .map(|series| (series.name, series.count, series.example.rest.len()))
            .collect();
        let named = |name: &str, count, rest| (name.to_owned(), count, rest);
        assert_eq!(
            series,
            [
                named("HEN", 1, 0),
                named("OWL", 2, 0),
                named("OWL-3000", 1, 0),
                named("FOX", 2, 1),
            ]
        );
    }

    #[test]
    fn a_series_holds_its_own_vehicles_only() {
        let query = VehicleQuery {
            series: Some("owl".to_owned()),
            ..VehicleQuery::default()
        };
        assert_eq!(find(&yard(), &query).total, 2);
    }
}

// SPDX-License-Identifier: MPL-2.0
//! `ruszyna-addon.toml`, by which an author describes an add-on, and what is deduced without it.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::names::{is_slug, shown, slug};

/// The name of the description in an archive. `ruszyna.toml` is taken too.
pub const MANIFEST: &str = "ruszyna-addon.toml";
/// The other name it's looked for by.
pub(crate) const MANIFEST_ALIAS: &str = "ruszyna.toml";
/// The largest description read.
pub(crate) const MANIFEST_LIMIT: u64 = 64 << 10;

/// Another add-on which one needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dependency {
    /// Its id.
    pub id: String,
    /// The oldest version which will do; empty for any.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
}

/// What an author says of an add-on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Manifest {
    /// What tells it from others, the same in every version: small letters, digits, `-` and `_`.
    pub id: String,
    /// What the player sees.
    pub name: String,
    /// The version, in any notation; see [`compare_versions`].
    #[serde(skip_serializing_if = "String::is_empty")]
    pub version: String,
    /// Who made it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
    /// On what terms.
    #[serde(alias = "license", skip_serializing_if = "String::is_empty")]
    pub licence: String,
    /// A few sentences.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The page of the add-on, starting with `https://` or `http://`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub homepage: String,
    /// The add-ons it needs.
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "dependencies")]
    pub dependencies: Vec<Dependency>,
}

/// A dependency is a table, or a text as `"ep07-pack >= 1.2"`.
fn dependencies<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<Dependency>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either {
        Text(String),
        Table(Dependency),
    }
    let list = Vec::<Either>::deserialize(from)?;
    let dependency = |either| match either {
        Either::Table(dependency) => dependency,
        Either::Text(text) => {
            let (id, version) = text.split_once(">=").unwrap_or((&text, ""));
            Dependency {
                id: id.trim().into(),
                version: version.trim().into(),
            }
        }
    };
    Ok(list.into_iter().map(dependency).collect())
}

impl Manifest {
    /// Reads a description. An id or a name it doesn't have is left empty; the error says what is wrong and where.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut manifest: Manifest =
            toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|error| {
                let line = error.span().map(|span| {
                    let before = text.as_bytes().get(..span.start).unwrap_or_default();
                    1 + before.iter().filter(|&&b| b == b'\n').count()
                });
                let what = shown(error.message());
                line.map_or(what.clone(), |line| format!("line {line}: {what}"))
            })?;
        for text in [
            &mut manifest.name,
            &mut manifest.version,
            &mut manifest.licence,
            &mut manifest.homepage,
        ] {
            *text = shown(text.trim());
        }
        manifest.authors.truncate(50);
        for author in &mut manifest.authors {
            *author = shown(author.trim());
        }
        // lines are kept here
        let lines: Vec<_> = manifest.description.lines().take(100).map(shown).collect();
        manifest.description = lines.join("\n");
        if !["https://", "http://"]
            .iter()
            .any(|start| manifest.homepage.starts_with(start))
        {
            manifest.homepage.clear();
        }
        let id = manifest.id.trim().to_owned();
        if !id.is_empty() && !is_slug(&id) {
            manifest.id = slug(&id).ok_or_else(|| format!("id \"{}\" can't be used", shown(&id)))?;
        } else {
            manifest.id = id;
        }
        manifest.dependencies.truncate(200);
        for dependency in &mut manifest.dependencies {
            dependency.version = shown(dependency.version.trim());
            if !is_slug(&dependency.id) {
                dependency.id = slug(&dependency.id)
                    .ok_or_else(|| format!("dependency \"{}\" can't be used", shown(&dependency.id)))?;
            }
        }
        Ok(manifest)
    }
}

/// The name and the version an archive's file name tells. `EP07 pack v1.3 (2).zip` is `EP07 pack` in version `1.3`. The
/// `_v1` at the end of a vehicle's folder is a part of its name and no version.
pub(crate) fn from_file_name(name: &str) -> (String, String) {
    let lower = name.to_ascii_lowercase();
    let stem = [".zip", ".7z"]
        .iter()
        .find_map(|end| name.get(..lower.strip_suffix(end)?.len()));
    let mut stem = stem.unwrap_or(name).trim();
    // browsers number the files downloaded again
    if let Some((before, number)) = stem.rsplit_once('(')
        && let Some(number) = number.strip_suffix(')')
        && !number.is_empty()
        && number.len() < 3
        && number.bytes().all(|b| b.is_ascii_digit())
    {
        stem = before.trim_end();
    }
    let mut version = "";
    if let Some(at) = stem.rfind([' ', '_', '-', '('])
        // the hyphens of a date belong together
        && let Some(at) = date_start(stem).or(Some(at))
    {
        let word = stem[at..]
            .trim_start_matches([' ', '_', '-', '('])
            .trim_end_matches(')');
        let digits = word.strip_prefix(['v', 'V']).unwrap_or(word);
        if is_version(digits) {
            version = digits;
            stem = &stem[..at];
        }
    }
    let name = stem.trim_matches([' ', '-', '_', '.']);
    let name = if name.is_empty() { "addon" } else { name };
    (shown(&name.replace('_', " ")), version.to_owned())
}

/// Where ` 2024-05-31` starts at the end of a name.
fn date_start(stem: &str) -> Option<usize> {
    let at = stem.len().checked_sub(11)?;
    let date = stem.as_bytes().get(at..)?;
    let shape = date.iter().zip(b" 0000-00-00").all(|(&b, &shape)| match shape {
        b'0' => b.is_ascii_digit(),
        b'-' => b == b'-',
        _ => matches!(b, b' ' | b'_' | b'-'),
    });
    shape.then_some(at)
}

/// Digits with dots between them, or a date. A lone number may be that of a vehicle or a line.
fn is_version(word: &str) -> bool {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    (word.contains('.') && word.split('.').all(digits))
        || date_start(&format!(" {word}")) == Some(0)
        || (word.len() == 8 && digits(word) && (word.starts_with("20") || word.starts_with("19")))
}

/// Which of two versions is newer, whatever the notation: numbers are compared as numbers, a missing one is 0, and `beta`, `rc`
/// and their like come before the version they lead to. `1.10` is newer than `v1.9`, `2.0` than `2.0-beta`.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let (a, b) = (version_parts(a), version_parts(b));
    let end = Part::End;
    for index in 0..a.len().max(b.len()) {
        let order = a.get(index).unwrap_or(&end).cmp(b.get(index).unwrap_or(&end));
        if order != Ordering::Equal {
            return order;
        }
    }
    Ordering::Equal
}

#[derive(Debug, PartialEq, Eq)]
enum Part {
    /// `alpha` and the others, by how far they are from the version itself.
    Early(u8),
    End,
    Number(u128),
    Word(String),
}

impl Part {
    fn rank(&self) -> (u8, u128, &str) {
        match self {
            Part::Early(how) => (0, u128::from(*how), ""),
            Part::End => (1, 0, ""),
            // a 0 is the same as nothing
            Part::Number(0) => (1, 0, ""),
            Part::Word(word) => (2, 0, word),
            Part::Number(number) => (3, *number, ""),
        }
    }

    fn cmp(&self, other: &Self) -> Ordering {
        self.rank().cmp(&other.rank())
    }
}

fn version_parts(version: &str) -> Vec<Part> {
    let version = version.trim().to_lowercase();
    let mut rest = version.strip_prefix('v').unwrap_or(&version);
    let mut parts = Vec::new();
    while let Some(first) = rest.chars().next() {
        let kind = |c: char| (c.is_ascii_digit(), c.is_alphabetic());
        let end = rest.find(|c| kind(c) != kind(first)).unwrap_or(rest.len());
        let (part, after) = rest.split_at(end);
        rest = after;
        match kind(first) {
            (true, _) => parts.push(Part::Number(part.parse().unwrap_or(u128::MAX))),
            (_, true) => parts.push(match part {
                "dev" | "pre" | "test" | "wip" => Part::Early(0),
                "alpha" => Part::Early(1),
                "beta" => Part::Early(2),
                "rc" => Part::Early(3),
                word => Part::Word(word.into()),
            }),
            _ => {}
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn a_whole_description() {
        let manifest = Manifest::parse(
            r#"
            id = "ep07-pack"
            name = "EP07 — pakiet"
            version = "1.2"
            authors = ["Jan Testowy"]
            license = "CC BY-SA 4.0"
            homepage = "javascript:alert(1)"
            dependencies = ["ep07-sounds >= 1.1", { id = "Tory Łódź" }]
            something_new = 1
            "#,
        )
        .unwrap();
        assert_eq!(manifest.id, "ep07-pack");
        assert_eq!(manifest.licence, "CC BY-SA 4.0");
        assert_eq!(manifest.homepage, "");
        let dependency = |id: &str, version: &str| Dependency {
            id: id.into(),
            version: version.into(),
        };
        assert_eq!(
            manifest.dependencies,
            [dependency("ep07-sounds", "1.1"), dependency("tory-lodz", "")]
        );
        let again = Manifest::parse(&toml::to_string(&manifest).unwrap()).unwrap();
        assert_eq!(again, manifest);
    }

    #[test]
    fn a_wrong_description_says_where() {
        let error = Manifest::parse("id = \"a\"\nname = 7\n").unwrap_err();
        assert!(error.starts_with("line 2:"), "{error}");
        assert!(Manifest::parse("id = \"../..\"").is_err());
        assert!(Manifest::parse("id = \"nul\"").is_err());
        assert!(Manifest::parse(&"[".repeat(50_000)).is_err());
        assert!(Manifest::parse(&format!("id = {}", "[".repeat(50_000))).is_err());
    }

    #[test]
    fn what_a_file_name_tells() {
        for (file, name, version) in [
            ("ep07_v1.zip", "ep07 v1", ""),
            ("EP07 pack v1.3 (2).ZIP", "EP07 pack", "1.3"),
            ("Linia-053_2.0.1.7z", "Linia-053", "2.0.1"),
            ("sm42 2024-05-31.zip", "sm42", "2024-05-31"),
            ("sm42_20240531.zip", "sm42", "20240531"),
            ("wagony 401.7z", "wagony 401", ""),
            ("Łódź.zip", "Łódź", ""),
            (".zip", "addon", ""),
            ("1.2.zip", "1.2", ""),
        ] {
            assert_eq!(from_file_name(file), (name.into(), version.into()), "{file}");
        }
    }

    #[test]
    fn versions_in_order() {
        let order = [
            "1.0-alpha",
            "1.0-beta",
            "1.0-beta2",
            "1.0-rc1",
            "1.0",
            "1.0a",
            "1.0.1",
            "v1.9",
            "1.10",
            "2",
            "2024-05-31",
            "2024-06-01",
        ];
        for (i, a) in order.iter().enumerate() {
            for (j, b) in order.iter().enumerate() {
                assert_eq!(compare_versions(a, b), i.cmp(&j), "{a} {b}");
            }
        }
        assert_eq!(compare_versions("1.2", "V1.2.0"), Ordering::Equal);
        assert_eq!(compare_versions("", "0.1"), Ordering::Less);
    }

    proptest! {
        #[test]
        fn garbage_does_no_harm(a in any::<String>(), b in "[v0-9.a-c\\- ]{0,12}") {
            let _ = Manifest::parse(&a);
            let (name, _) = from_file_name(&a);
            prop_assert!(!name.is_empty());
            prop_assert_eq!(compare_versions(&a, &b), compare_versions(&b, &a).reverse());
            prop_assert_eq!(compare_versions(&b, &b), Ordering::Equal);
        }
    }
}

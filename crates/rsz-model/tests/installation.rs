// SPDX-License-Identifier: MPL-2.0
//! Reads all models and materials of the installation in `RSZ_MASZYNA_DIR` and says what is refused, what is told and why.
//!
//! `cargo test --release -p rsz-model --test installation -- --ignored --nocapture --test-threads 1`

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use rayon::prelude::*;
use rsz_model::{
    Conditions, Kind, LoadOptions, MaterialFile, Model, Season, Submodel, Surface, Weather, e3d, t3d,
};
use rsz_text::{Diagnostics, FileBytes, Files, Reader};

/// The files of the installation, whose names are the same in any case on this system.
struct Disk(PathBuf);

impl Files for Disk {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        std::fs::read(self.0.join(path)).map(FileBytes::new)
    }
}

/// The installation and its files with that extension, named from it. Nothing if there is no installation here.
fn files(extension: &str) -> Option<(Disk, Vec<String>)> {
    let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        println!("RSZ_MASZYNA_DIR isn't set, nothing is checked");
        return None;
    };
    let has_extension = |path: &Path| {
        path.extension()
            .is_some_and(|own| own.eq_ignore_ascii_case(extension))
    };
    let files = walkdir::WalkDir::new(&root)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file() && has_extension(entry.path()))
        .filter_map(|entry| {
            let path = entry.path().strip_prefix(&root).ok()?;
            Some(path.to_str()?.replace('\\', "/"))
        })
        .collect();
    Some((Disk(root), files))
}

/// How often each kind of message came, with the first which was like it. Names and numbers are the same kind.
#[derive(Default)]
struct Messages(BTreeMap<String, (usize, String)>);

impl Messages {
    fn add(&mut self, file: &str, message: &str) {
        let mut kind = String::new();
        let mut quoted = false;
        for letter in message.chars() {
            match letter {
                '"' => {
                    quoted = !quoted;
                    kind.push('"');
                }
                _ if quoted => {}
                '0'..='9' | '-' | '.' if kind.ends_with('#') => {}
                '0'..='9' | '-' => kind.push('#'),
                _ => kind.push(letter),
            }
        }
        let known = self
            .0
            .entry(kind)
            .or_insert_with(|| (0, format!("{file}: {message}")));
        known.0 += 1;
    }

    fn merge(mut self, other: Self) -> Self {
        for (kind, (count, first)) in other.0 {
            self.0.entry(kind).or_insert((0, first)).0 += count;
        }
        self
    }

    fn print(&self) {
        let mut all: Vec<_> = self.0.iter().collect();
        all.sort_by_key(|(_, (count, _))| std::cmp::Reverse(*count));
        for (kind, (count, first)) in all {
            println!("  {count} x {kind}\n      {first}");
        }
    }
}

/// What came of the files: numbers by their names, the messages and the refusals.
#[derive(Default)]
struct Outcome {
    counts: BTreeMap<&'static str, usize>,
    messages: Messages,
    refused: Vec<String>,
}

impl Outcome {
    fn count(&mut self, what: &'static str, number: usize) {
        *self.counts.entry(what).or_default() += number;
    }

    fn merge(mut self, other: Self) -> Self {
        for (what, number) in other.counts {
            self.count(what, number);
        }
        self.messages = self.messages.merge(other.messages);
        self.refused.extend(other.refused);
        self
    }

    fn told(&mut self, file: &str, diagnostics: &Diagnostics) {
        for fault in diagnostics.list() {
            self.messages
                .add(file, &format!("{:?}: {}", fault.severity, fault.message));
        }
    }

    fn model(&mut self, model: &Model) {
        self.count("submodels", model.len());
        for (_, submodel) in model.iter() {
            match &submodel.kind {
                Kind::Mesh(geometry) => {
                    self.count("vertices", geometry.vertices().len());
                    self.count("triangles", geometry.triangles().len());
                }
                Kind::Light(_) => self.count("lights", 1),
                Kind::Stars(stars) => self.count("stars", stars.len()),
                Kind::Text => self.count("texts", 1),
                Kind::Group => self.count("groups", 1),
            }
            self.count("hidden", usize::from(!submodel.visible));
            self.count("skins", usize::from(matches!(submodel.surface, Surface::Skin(_))));
        }
        let parts = model.parts(|submodel| submodel.visible && submodel.drawn_at(0.0));
        self.count("parts close by", parts.len());
        let finite = |vertex: &rsz_model::Vertex| vertex.position.is_finite() && vertex.normal.is_finite();
        let broken = parts
            .iter()
            .filter(|part| !part.geometry.vertices().iter().all(finite))
            .count();
        self.count("meshes with vertices which aren't numbers", broken);
        self.count("models without extent", usize::from(model.bounds().is_none()));
    }

    fn print(&self, title: &str, start: Instant) {
        println!("{title}, {:.1} s", start.elapsed().as_secs_f32());
        for (what, number) in &self.counts {
            println!("  {number} {what}");
        }
        self.messages.print();
        println!("  {} refused", self.refused.len());
        for refusal in &self.refused {
            println!("    {refusal}");
        }
    }
}

fn for_all(files: &[String], check: impl Fn(&str, &mut Outcome) + Sync) -> Outcome {
    files
        .par_iter()
        .fold(Outcome::default, |mut outcome, file| {
            outcome.count("files", 1);
            check(file, &mut outcome);
            outcome
        })
        .reduce(Outcome::default, Outcome::merge)
}

/// What a submodel which was written and read back has otherwise than it was.
fn difference(again: &Submodel, first: &Submodel) -> Option<String> {
    // what is worked out of the vertices, which only old files need
    let mut again = again.clone();
    again.normals = first.normals;
    if again == *first {
        return None;
    }
    if let (Kind::Mesh(again), Kind::Mesh(first)) = (&again.kind, &first.kind) {
        let mut vertices = again.vertices().iter().zip(first.vertices());
        if let Some((again, first)) = vertices.find(|(again, first)| again != first) {
            return Some(format!("{again:?}, not {first:?}"));
        }
    }
    let plain = |submodel: &Submodel| {
        let mut submodel = submodel.clone();
        submodel.kind = Kind::Group;
        format!("{submodel:?}")
    };
    Some(format!("{}\n{}", plain(&again), plain(first)))
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn binary_models() {
    let Some((disk, files)) = files("e3d") else { return };
    let start = Instant::now();
    let outcome = for_all(&files, |file, outcome| {
        let bytes = disk.open(file).unwrap();
        let diagnostics = Diagnostics::default();
        let options = LoadOptions::scenery();
        match e3d::read(bytes.as_slice(), file, &options, &diagnostics) {
            Err(error) => outcome.refused.push(format!("{file}: {error}")),
            Ok(model) => {
                outcome.count("bytes", bytes.len());
                outcome.model(&model);
                // and back, vertices and all
                let written = e3d::write(&model, e3d::Precision::Full).unwrap();
                let again = e3d::read(&written, file, &options, &Diagnostics::default()).unwrap();
                let differ = again
                    .iter()
                    .zip(model.iter())
                    .find_map(|((_, again), (_, first))| difference(again, first));
                if again.len() != model.len() || differ.is_some() {
                    outcome
                        .refused
                        .push(format!("{file}: not the same when written: {differ:?}"));
                }
            }
        }
        outcome.told(file, &diagnostics);
    });
    outcome.print("binary models", start);
    assert!(outcome.refused.is_empty());
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn text_models() {
    let Some((disk, files)) = files("t3d") else { return };
    let start = Instant::now();
    let outcome = for_all(&files, |file, outcome| {
        let diagnostics = Diagnostics::default();
        let model = t3d::read(&disk, file, &LoadOptions::scenery(), &diagnostics).unwrap();
        if model.is_empty() {
            outcome.refused.push(format!("{file}: no submodels"));
        }
        outcome.model(&model);
        outcome.told(file, &diagnostics);
    });
    outcome.print("text models", start);
    assert!(outcome.refused.len() * 50 < files.len());
}

/// Some text models have a binary one of the same name, made of them by the original. Tells how many are the same; the text may
/// have been changed since, or come from the binary one by way of another program.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn text_models_are_as_the_original_converted_them() {
    let Some((disk, files)) = files("t3d") else { return };
    let start = Instant::now();
    let outcome = for_all(&files, |file, outcome| {
        let options = LoadOptions::scenery();
        let binary = format!("{}.e3d", &file[..file.len() - 4]);
        let Ok(bytes) = disk.open(&binary) else { return };
        outcome.count("with a binary one", 1);
        let binary = e3d::read(bytes.as_slice(), &binary, &options, &Diagnostics::default()).unwrap();
        let text = t3d::read(&disk, file, &options, &Diagnostics::default()).unwrap();
        let (text, binary) = (text.parts(|_| true), binary.parts(|_| true));
        let names = |parts: &[rsz_model::Part<'_>]| {
            parts
                .iter()
                .map(|part| part.name().to_owned())
                .collect::<Vec<_>>()
        };
        if names(&text) != names(&binary) {
            outcome.refused.push(format!(
                "{file}: other submodels, {:?} and {:?}",
                names(&text),
                names(&binary)
            ));
            return;
        }
        let (mut place, mut normal, mut count) = (0.0_f32, 0.0_f32, true);
        for (text, binary) in text.iter().zip(&binary) {
            let corners = |part: &rsz_model::Part<'_>| {
                let corner = |&index: &u32| {
                    let vertex = part.geometry.vertices()[index as usize];
                    let transform = part.transform;
                    (
                        transform.transform_point3(vertex.position),
                        transform.transform_vector3(vertex.normal),
                    )
                };
                part.geometry.indices().iter().map(corner).collect::<Vec<_>>()
            };
            let (text, binary) = (corners(text), corners(binary));
            count &= text.len() == binary.len();
            for (text, binary) in text.iter().zip(&binary) {
                place = place.max(text.0.distance(binary.0));
                normal = normal.max(text.1.distance(binary.1));
            }
        }
        if count && place < 0.01 && normal < 0.02 {
            outcome.count("the same", 1);
        } else {
            let message =
                format!("{file}: same number of triangles {count}, off by {place} m, normals by {normal}");
            outcome.refused.push(message);
        }
    });
    outcome.print("text models beside binary ones", start);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn materials() {
    let Some((disk, files)) = files("mat") else { return };
    let start = Instant::now();
    let outcome = for_all(&files, |file, outcome| {
        let bytes = disk.open(file).unwrap();
        let diagnostics = Diagnostics::default();
        let material = MaterialFile::read(Reader::open(&disk, "", file, &diagnostics).unwrap());
        outcome.count("bytes", bytes.len());
        if material.is_empty() {
            outcome.refused.push(format!("{file}: nothing in it"));
        }
        outcome.count("with seasons", usize::from(material.depends_on_season()));
        outcome.count("with weathers", usize::from(material.depends_on_weather()));
        for season in [Season::Winter, Season::Spring, Season::Summer, Season::Autumn] {
            for weather in [Weather::Clear, Weather::Rain, Weather::Snow] {
                let conditions = Conditions {
                    season,
                    weather,
                    ..Conditions::default()
                };
                let resolved = material.resolve(&conditions, None);
                if (season, weather) == (Season::Summer, Weather::Clear) {
                    outcome.count("textures in summer", resolved.textures.len());
                    outcome.count("with variants", usize::from(resolved.variants() > 1));
                    outcome.count(
                        "without a texture in summer",
                        usize::from(resolved.textures.is_empty()),
                    );
                }
            }
        }
        outcome.told(file, &diagnostics);
    });
    outcome.print("materials", start);
    assert!(outcome.refused.len() * 50 < files.len());
}

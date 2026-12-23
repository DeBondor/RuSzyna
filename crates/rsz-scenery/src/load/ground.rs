// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp
//! The `terrain` directive: ground in files of its own.

use std::collections::HashSet;

use rsz_text::{Case, Diagnostics, IncludeAction, Reader};

use super::include::{TERRAIN_BINARY, TERRAIN_TEXT};
use super::{Give, Loader, ROOT};
use crate::ground::{BinaryGround, Decision, Known, Region};
use crate::input::shown;
use crate::scene::Item;

/// Files larger than that are passed over when the scenery is only looked through for what it includes.
const TOO_LARGE: u64 = 32 * 1024 * 1024;

/// The files of ground a scenery named so far.
#[derive(Default)]
pub(super) struct Named {
    /// Those of the kinds `.txtf` and `.btf`, without their extension.
    texts: HashSet<String>,
    /// The `.sbt` files in use, and those of them still to be read, at `FirstInit`.
    regions: HashSet<String>,
    waiting: Vec<(String, Region)>,
    /// Whether a text of the ground which the scenery includes is missing, once it was looked for.
    text_is_gone: Option<bool>,
}

impl Loader<'_, '_, '_, '_> {
    /// The text files the directive names are read right after it, each of them once.
    pub(super) fn terrain(&mut self) {
        let mut includes = String::new();
        for file in self.input.words_until("endterrain", Case::Lower) {
            let file = file.replace('\\', "/");
            let stem = |extension: &str| file.strip_suffix(extension).map(str::to_owned);
            if let Some(stem) = stem(TERRAIN_TEXT).or_else(|| stem(TERRAIN_BINARY)) {
                if self.ground.texts.contains(&stem) {
                    self.input
                        .warning(format!("the terrain {} is there already", shown(&stem)));
                } else if self.leave_binary_ground(&stem) {
                    // the binary one is made by the original from the text, and is read where the text is gone
                    includes += &format!("include \"{stem}{TERRAIN_TEXT}\" end ");
                    self.ground.texts.insert(stem);
                }
            } else if file.ends_with(".sbt") {
                self.give(Item::BinaryTerrain(file.as_str().into()));
                self.binary_ground(file);
            } else {
                self.input
                    .error(format!("unknown kind of a terrain file: {}", shown(&file)));
            }
        }
        if !includes.is_empty() {
            let name = format!("{} (a \"terrain\" directive)", self.at.file);
            self.position.enter(&name, &self.at);
            self.input.reader.insert_text(ROOT, &name, &includes);
        }
    }

    /// Goes back from an `.sbt` file to the text, for a file of the newer kind. False if it is too late for that.
    fn leave_binary_ground(&mut self, file: &str) -> bool {
        if !self.position.binary.get() {
            return true;
        }
        let too_late = self.initialized || self.position.skipped.get();
        if too_late {
            self.input.error(format!(
                "the terrain {} is left out, the ground comes from an .sbt file already",
                shown(file)
            ));
        } else {
            self.give_up_regions();
        }
        !too_late
    }

    fn give_up_regions(&mut self) {
        self.ground.regions.clear();
        self.ground.waiting.clear();
        self.position.binary.set(false);
    }

    /// Decides about an `.sbt` file.
    fn binary_ground(&mut self, file: String) {
        if self.options.binary_ground == BinaryGround::Never || !self.options.geometry {
            return;
        }
        let Some(files) = self.sources.large else {
            return;
        };
        if self.options.binary_ground == BinaryGround::WhereTextIsGone && !self.text_is_gone() {
            let message = format!("{} isn't read, for the text of the ground is there", shown(&file));
            self.input.info(message);
            return;
        }
        let path = format!("{ROOT}{file}");
        let region = Region::open(files, &path);
        let known = Known {
            usable: region.is_ok(),
            terrain_files: !self.ground.texts.is_empty(),
            in_use: self.ground.regions.contains(&file),
            others_in_use: !self.ground.regions.is_empty(),
            initialized: self.initialized,
            skipped: self.position.skipped.get(),
            read: self.position.read.get(),
        };
        let reason = region.as_ref().err().map(ToString::to_string).unwrap_or_default();
        let shown = shown(&file);
        match (known.decide(), region) {
            (Decision::Take, Ok(region)) => {
                self.ground.regions.insert(file);
                self.ground.waiting.push((path, region));
                self.position.binary.set(true);
                if self.initialized {
                    self.load_binary_ground();
                }
            }
            (Decision::Ignore(why), region) => {
                let more = if region.is_err() {
                    format!(": {reason}")
                } else {
                    String::new()
                };
                self.input.warning(format!("{shown} isn't read, {why}{more}"));
            }
            (Decision::BackToText, _) => {
                self.give_up_regions();
                self.input.warning(format!(
                    "{shown} can't be used, so the ground is read from the text: {reason}"
                ));
            }
            (Decision::Missing | Decision::Take, _) => {
                self.input.error(format!(
                    "{shown} can't be used, its ground will be missing: {reason}"
                ));
            }
        }
    }

    /// Reads the `.sbt` files taken so far.
    pub(super) fn load_binary_ground(&mut self) {
        for (path, mut region) in std::mem::take(&mut self.ground.waiting) {
            let output = &mut *self.output.borrow_mut();
            let mut give = Give(output.visitor);
            let read = output
                .terrain
                .take_region(&path, &mut region, &mut output.collector, &mut give);
            if let Err(error) = read {
                self.input.error(format!("{path}: {error}"));
            }
        }
    }

    /// Looks through the scenery for a text of the ground which isn't there: a file it includes with `_ter.scm` in its name.
    fn text_is_gone(&mut self) -> bool {
        if let Some(known) = self.ground.text_is_gone {
            return known;
        }
        let gone = std::cell::Cell::new(false);
        let size = |path: &str| {
            let opened = self.sources.large.map(|files| files.open_large(path));
            opened.and_then(Result::ok).map(|file| file.size())
        };
        let nowhere = Diagnostics::default();
        if let Ok(reader) = Reader::open(self.sources.files, ROOT, self.name, &nowhere) {
            let mut reader = reader.on_include(|include| {
                // templates have no ground in them
                if include.name.ends_with(".inc") || include.is_traction() {
                    return IncludeAction::Skip;
                }
                let size = size(include.path);
                if include.is_terrain() {
                    gone.set(gone.get() || size.is_none());
                    return IncludeAction::Skip;
                }
                match size {
                    Some(size) if size < TOO_LARGE => IncludeAction::Read,
                    _ => IncludeAction::Skip,
                }
            });
            while !gone.get() && reader.token().is_some() {}
        }
        *self.ground.text_is_gone.insert(gone.get())
    }
}

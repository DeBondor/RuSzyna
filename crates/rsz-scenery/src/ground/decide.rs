// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/includedsbt.cpp, simulation/simulationstateserializer.cpp
//! What becomes of an `.sbt` file a scenery names.
//!
//! Such a file has all shapes of the scenery it was made for, so the shapes in the text are passed over while one is in use.
//! The two can't be mixed: some of the ground would be there twice, or not at all.

/// What is known when the reading comes to the name of a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Known {
    /// It is there, and of a version which can be read.
    pub usable: bool,
    /// The scenery has its ground in files of the kind `.txtf` or `.btf`.
    pub terrain_files: bool,
    /// It was named before, and is in use.
    pub in_use: bool,
    /// Others are in use.
    pub others_in_use: bool,
    /// `FirstInit` was read: the files in use were loaded.
    pub initialized: bool,
    /// Something of the text was passed over for the files in use.
    pub skipped: bool,
    /// A shape was read from the text.
    pub read: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    /// It gives the shapes.
    Take,
    /// It is left out, and nothing changes.
    Ignore(&'static str),
    /// It can't be used, and neither are the others: the scenery is read from the text after all.
    BackToText,
    /// It can't be used, and what it should give will be missing.
    Missing,
}

impl Known {
    // NOTE: the original also knows a file of its own beside the scenario, which stands in for a set with one missing. There is no
    // such thing here.
    pub fn decide(self) -> Decision {
        if self.terrain_files {
            return Decision::Ignore("the scenery has its ground in .txtf files");
        }
        if self.in_use {
            return Decision::Ignore("it is in use already");
        }
        if !self.usable {
            return match (self.others_in_use, self.initialized || self.skipped) {
                (false, _) => Decision::Ignore("it can't be used"),
                (true, true) => Decision::Missing,
                (true, false) => Decision::BackToText,
            };
        }
        if self.read {
            return Decision::Ignore("shapes were read from the text before it");
        }
        Decision::Take
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A usable file met first, before any shape and before `FirstInit`.
    const FIRST: Known = Known {
        usable: true,
        terrain_files: false,
        in_use: false,
        others_in_use: false,
        initialized: false,
        skipped: false,
        read: false,
    };

    // test_included_sbt.cpp, "the decision without world.terrain"
    #[test]
    fn the_decisions_are_those_of_the_original() {
        assert_eq!(FIRST.decide(), Decision::Take);
        let ignored = |known: Known| matches!(known.decide(), Decision::Ignore(_));
        assert!(ignored(Known {
            terrain_files: true,
            ..FIRST
        }));
        assert!(ignored(Known {
            in_use: true,
            ..FIRST
        }));
        assert!(ignored(Known { read: true, ..FIRST }));
        let mut broken = Known {
            usable: false,
            ..FIRST
        };
        assert!(ignored(broken));
        broken.others_in_use = true;
        assert_eq!(broken.decide(), Decision::BackToText);
        broken.skipped = true;
        assert_eq!(broken.decide(), Decision::Missing);
        broken.skipped = false;
        broken.initialized = true;
        assert_eq!(broken.decide(), Decision::Missing);
    }
}

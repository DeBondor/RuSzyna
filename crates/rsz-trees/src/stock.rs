// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/TreeGenXModels.cpp (growAhead)
//! The trees of a scenery which is played: all of them are grown while it loads, and only the cache keeps their triangles. A tree has
//! about a megabyte of them and a scenery names some hundreds, while whoever draws them needs each model once, for the card.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rayon::prelude::*;
use rsz_core::glam::Vec3;
use rsz_text::Files;

use crate::cache::TreeCache;
use crate::pool::{MadeAs, Variant};
use crate::resolve::{
    ResolvedTree, TreeError, TreeMaterial, TreeOrigin, make_tree, species_of, tree_materials, variant_named,
};
use crate::species::Species;

/// A species with what its trees are drawn with.
#[derive(Clone, Debug)]
struct Kind {
    species: Species,
    materials: Arc<Vec<TreeMaterial>>,
}

/// What is known of a tree without its triangles.
#[derive(Clone, Debug)]
struct Known {
    variant: Variant,
    radius: f32,
    /// The tree itself, where the cache couldn't take it.
    held: Option<Arc<ResolvedTree>>,
}

/// How the making went, for the log.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StockReport {
    /// Trees which were in the cache.
    pub cached: usize,
    /// Trees which had to be grown.
    pub grown: usize,
    /// Names which gave no tree, and why.
    pub failed: Vec<(String, TreeError)>,
    /// The slips in the profiles of species, once for each species.
    pub warnings: Vec<String>,
    /// Why the cache didn't take a tree, for the first of them.
    pub not_kept: Option<String>,
}

/// The trees of one scenery, ready to be fetched from any thread.
#[derive(Clone, Debug)]
pub struct TreeStock {
    made_as: MadeAs,
    cache: Option<TreeCache>,
    kinds: HashMap<String, Kind>,
    trees: HashMap<String, Known>,
}

impl TreeStock {
    /// Makes all trees of these names which the cache doesn't have, on all processors. Names of other models are passed over. Once `stopped`
    /// says so no further tree is begun, and those left are missing.
    #[must_use]
    pub fn new(
        names: &[&str],
        made_as: MadeAs,
        profiles: Option<&(dyn Files + Sync)>,
        cache: Option<TreeCache>,
        stopped: &(dyn Fn() -> bool + Sync),
    ) -> (Self, StockReport) {
        let mut report = StockReport::default();
        let mut kinds: HashMap<String, Result<(Species, Vec<String>), TreeError>> = HashMap::new();
        let mut seen = HashSet::new();
        let mut jobs = Vec::new();
        for name in names {
            let Some((name, variant)) = variant_named(name) else {
                continue;
            };
            if !seen.insert(name.clone()) {
                continue;
            }
            let kind = kinds
                .entry(variant.species.clone())
                .or_insert_with(|| species_of(&variant, profiles.map(|files| files as &dyn Files)));
            match kind {
                Ok(_) => jobs.push((name, variant)),
                Err(error) => report.failed.push((name, error.clone())),
            }
        }
        let mut found = Vec::new();
        for (id, kind) in kinds {
            if let Ok((species, warnings)) = kind {
                report.warnings.extend(warnings);
                found.push((id, species));
            }
        }
        let kinds: HashMap<String, Kind> = found
            .into_par_iter()
            .map(|(id, species)| {
                let materials = Arc::new(tree_materials(&species, made_as));
                (id, Kind { species, materials })
            })
            .collect();
        let made: Vec<_> = jobs
            .into_par_iter()
            .filter_map(|(name, variant)| {
                let kind = kinds.get(&variant.species).filter(|_| !stopped())?;
                let tree = kind.tree(variant.clone(), made_as, cache.as_ref());
                let origin = tree.origin.clone();
                let bounds = tree.culled_bounds;
                let known = Known {
                    variant,
                    radius: farthest(bounds.min, bounds.max),
                    // it lets go of its triangles here, on this thread, so that never more of them are there than processors
                    held: (cache.is_none() || matches!(origin, TreeOrigin::NotKept(_)))
                        .then(|| Arc::new(tree)),
                };
                Some((name, known, origin))
            })
            .collect();
        let mut trees = HashMap::with_capacity(made.len());
        for (name, known, origin) in made {
            match origin {
                TreeOrigin::Cached => report.cached += 1,
                TreeOrigin::Grown => report.grown += 1,
                TreeOrigin::NotKept(why) => {
                    report.grown += 1;
                    report.not_kept.get_or_insert(why);
                }
            }
            trees.insert(name, known);
        }
        if let Some(cache) = cache.as_ref().filter(|_| report.grown > 0) {
            // a file which can't be removed is no reason to keep the trees back
            let _ = cache.tidy();
        }
        let stock = Self {
            made_as,
            cache,
            kinds,
            trees,
        };
        (stock, report)
    }

    /// The name a tree is known by here, if the name is that of one: `treegenx/dab_szypulkowy_h14_o_v2`, without its extension and the
    /// folder of the models.
    #[must_use]
    pub fn name_of(&self, name: &str) -> Option<String> {
        let (name, _) = variant_named(name)?;
        self.trees.contains_key(&name).then_some(name)
    }

    /// How far a tree reaches from where it stands, in any wind, metres.
    #[must_use]
    pub fn radius(&self, name: &str) -> Option<f32> {
        Some(self.trees.get(name)?.radius)
    }

    /// The tree of a name [`TreeStock::name_of`] gave: from the cache, which takes some milliseconds, or grown again should it be gone.
    #[must_use]
    pub fn tree(&self, name: &str) -> Option<Arc<ResolvedTree>> {
        let known = self.trees.get(name)?;
        if let Some(held) = &known.held {
            return Some(Arc::clone(held));
        }
        let kind = self.kinds.get(&known.variant.species)?;
        let tree = kind.tree(known.variant.clone(), self.made_as, self.cache.as_ref());
        Some(Arc::new(tree))
    }

    /// The species there are, by their names, with what their trees are drawn with.
    pub fn materials(&self) -> impl Iterator<Item = (&str, &[TreeMaterial])> {
        self.kinds
            .iter()
            .map(|(species, kind)| (species.as_str(), kind.materials.as_slice()))
    }

    /// What the trees of one species are drawn with.
    #[must_use]
    pub fn materials_of(&self, species: &str) -> Option<&[TreeMaterial]> {
        Some(self.kinds.get(species)?.materials.as_slice())
    }

    /// How many trees there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.trees.len()
    }

    /// Whether there is none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.trees.is_empty()
    }
}

impl Kind {
    fn tree(&self, variant: Variant, made_as: MadeAs, cache: Option<&TreeCache>) -> ResolvedTree {
        let materials = Arc::clone(&self.materials);
        make_tree(
            variant,
            self.species.clone(),
            Vec::new(),
            made_as,
            materials,
            cache,
        )
    }
}

fn farthest(least: Vec3, most: Vec3) -> f32 {
    least.abs().max(most.abs()).length()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::Season;

    const OAK: &str = "treegenx/dab_szypulkowy_h14_o_v2";
    const PINE: &str = "Models\\TreeGenX\\sosna_zwyczajna_h18_f_v1.t3d";

    fn summer() -> MadeAs {
        MadeAs {
            time: Season::Summer,
            share: 0.2,
            detailed: false,
        }
    }

    #[test]
    fn the_triangles_stay_in_the_cache_alone() {
        let folder = std::env::temp_dir().join(format!("rsz-trees-stock-{}", std::process::id()));
        let dir = rsz_vfs::UserDir::open(&folder, &[]).expect("a folder");
        let cache = || Some(TreeCache::new(dir.clone(), crate::DEFAULT_MAX_BYTES));
        let names = [OAK, PINE, OAK, "buildings/house", "treegenx/jemiola_h9_o_v1"];
        let (stock, report) = TreeStock::new(&names, summer(), None, cache(), &|| false);
        assert_eq!((report.grown, report.cached, report.not_kept), (2, 0, None));
        assert_eq!(report.failed.len(), 1, "nobody knows the mistletoe");
        assert!(stock.trees.values().all(|known| known.held.is_none()));
        let pine = stock.name_of(PINE).expect("it was made");
        assert_eq!(pine, "treegenx/sosna_zwyczajna_h18_f_v1");
        assert_eq!(stock.name_of("treegenx/jemiola_h9_o_v1"), None);

        let (again, report) = TreeStock::new(&names, summer(), None, cache(), &|| false);
        assert_eq!((report.grown, report.cached), (0, 2));
        let tree = again.tree(&pine).expect("a pine");
        assert_eq!(tree.origin, TreeOrigin::Cached);
        assert_eq!(again.radius(&pine), stock.radius(&pine));
        assert!(again.radius(&pine) > Some(15.0), "it is 18 m high");
        // the player empties the folder while they play
        std::fs::remove_dir_all(&folder).expect("the folder of the test");
        assert!(
            again
                .tree(&pine)
                .is_some_and(|tree| tree.origin != TreeOrigin::Cached)
        );
    }

    #[test]
    fn without_a_cache_the_trees_are_held() {
        let (stock, _) = TreeStock::new(&[OAK], summer(), None, None, &|| false);
        let first = stock.tree(OAK).expect("an oak");
        assert!(Arc::ptr_eq(&first, &stock.tree(OAK).expect("the same")));
        let (none, _) = TreeStock::new(&[OAK], summer(), None, None, &|| true);
        assert!(none.is_empty(), "the player has left");
    }
}

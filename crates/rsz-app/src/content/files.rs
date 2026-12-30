// SPDX-License-Identifier: MPL-2.0
//! The files a game is played from: the installation with the add-ons over it and what the launcher has changed, or the small
//! world which comes with the program.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::text::Message;
use rsz_vfs::{Layer, LayerSource, Vfs};

use crate::text::say_with;

/// The scenery of our own which is played when no other is asked for.
pub const OWN_SCENERY: &str = "testowo_spacer.scn";

fn failed(folder: &Path, error: &dyn std::fmt::Display) -> Message {
    say_with(
        "fault.files",
        &[
            ("folder", &folder.display().to_string()),
            ("reason", &error.to_string()),
        ],
    )
}

/// Puts the layers together: the game, its add-ons unless they are left out, and the overlay on top.
pub fn mount(
    game: &Path,
    overlay: Option<&Path>,
    folders: Option<&Folders>,
    addons: bool,
) -> Result<Vfs, Message> {
    let source = LayerSource::installation(game);
    let base = match folders {
        Some(folders) => {
            folders.apart_from(game).map_err(|failure| failure.message)?;
            let (layer, _) =
                rsz_vfs::open_cached(source, &folders.cache).map_err(|error| failed(game, &error))?;
            layer
        }
        None => Layer::scan(source).map_err(|error| failed(game, &error))?,
    };
    let base = Arc::new(base);
    let mut layers = vec![Arc::clone(&base)];
    if addons && let Some(folders) = folders {
        let dir = folders.addons().map_err(|failure| failure.message)?;
        match rsz_addon::read_layers(&dir) {
            Ok(sources) => {
                for source in sources {
                    // one broken add-on doesn't take the game away
                    match Layer::scan(source) {
                        Ok(layer) => layers.push(Arc::new(layer)),
                        Err(error) => tracing::warn!("an add-on is left out: {error}"),
                    }
                }
            }
            Err(error) => tracing::warn!("the add-ons are left out: {error}"),
        }
    }
    if let Some(overlay) = overlay {
        let layer =
            Layer::scan(LayerSource::addon("overlay", overlay)).map_err(|error| failed(overlay, &error))?;
        layers.push(Arc::new(layer));
    }
    Vfs::new(layers).map_err(|error| failed(game, &error))
}

/// The folder of the world of our own: beside the program, or in the sources it was built from.
pub fn own_world() -> Option<PathBuf> {
    let program = std::env::current_exe().ok();
    let beside = program
        .iter()
        .flat_map(|program| program.ancestors().skip(1).take(4));
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().skip(1).take(2);
    beside
        .chain(sources)
        .map(|folder| folder.join("content").join("testowo"))
        .find(|folder| folder.join("scenery").is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_own_world_is_there_and_has_its_scenery() {
        let world = own_world().expect("content/testowo, which is not in the repository");
        let files = mount(&world, None, None, false).expect("a view of it");
        assert!(files.find(&format!("scenery/{OWN_SCENERY}")).is_some());
    }

    #[test]
    fn an_overlay_lies_on_top() {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::create_dir_all(folder.path().join("scenery")).expect("a folder in it");
        std::fs::write(folder.path().join("scenery").join(OWN_SCENERY), "// changed").expect("a file");
        let world = own_world().expect("our own world");
        let files = mount(&world, Some(folder.path()), None, false).expect("a view");
        let text = files.read(&format!("scenery/{OWN_SCENERY}")).expect("the file");
        assert_eq!(text, b"// changed");
    }

    #[test]
    fn a_folder_which_is_not_there_is_told() {
        let failure = mount(Path::new("Z:/nowhere/at/all"), None, None, false).expect_err("no folder");
        assert!(failure.en.contains("nowhere"), "{failure:?}");
    }
}

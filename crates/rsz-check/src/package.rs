// SPDX-License-Identifier: MPL-2.0
//! Add-ons still in their archive, as authors send them out.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rsz_addon::{
    Cancel, InspectOptions, InstallOptions, Language, Reporter, Scripts, Severity as Weight, Store, inspect,
};
use rsz_text::{Location, Phrase, Severity};
use rsz_vfs::{UserDir, Vfs};

use crate::fault::{Fault, Kind};

/// Why a package can't be checked.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PackageError {
    /// It can't be read, or is refused as it would be by the launcher.
    #[error("{0}")]
    Addon(#[from] rsz_addon::Error),
    /// There is no folder to unpack it into.
    #[error("{} can't be written to: {source}", path.display())]
    Folder {
        /// The folder asked for.
        path: PathBuf,
        /// What the system said.
        source: io::Error,
    },
}

impl PackageError {
    /// What is wrong, for the player.
    pub fn text(&self, language: Language) -> String {
        match (self, language) {
            (Self::Addon(rsz_addon::Error::Refused(faults)), _) if !faults.is_empty() => {
                let texts = faults.iter().map(|fault| fault.message().text(language));
                texts.collect::<Vec<_>>().join("\n")
            }
            (Self::Addon(error), _) => error.message().text(language),
            (Self::Folder { .. }, Language::English) => self.to_string(),
            (Self::Folder { path, source }, Language::Polish) => {
                format!("Nie można pisać w folderze {}: {source}", path.display())
            }
        }
    }
}

/// An add-on of a `.zip` or a `.7z`, unpacked the way the launcher installs it, for as long as this lives.
#[derive(Debug)]
pub struct Package {
    id: String,
    folder: PathBuf,
    faults: Vec<Fault>,
    /// Deleted with all that was unpacked.
    _place: tempfile::TempDir,
}

impl Package {
    /// Unpacks the archive into a new folder in `place`. `game` is the installation: it helps to tell where the files belong.
    /// Nothing of the archive is run, and nothing is written elsewhere.
    pub fn open(
        archive: &Path,
        game: Option<&Vfs>,
        place: &Path,
        cancel: &Cancel,
    ) -> Result<Self, PackageError> {
        let cannot_write = |source| PackageError::Folder {
            path: place.to_owned(),
            source,
        };
        for layer in game.into_iter().flat_map(Vfs::layers) {
            let real = (place.canonicalize(), layer.root().canonicalize());
            if let (Ok(place), Ok(root)) = real
                && place.starts_with(root)
            {
                let reason = "it is a folder of the content";
                return Err(cannot_write(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    reason,
                )));
            }
        }
        let made = tempfile::Builder::new().prefix("rsz-check-").tempdir_in(place);
        let place = made.map_err(cannot_write)?;
        let mut watch = Reporter::new(cancel.clone(), |_: &rsz_addon::Progress<'_>| {});
        let dir = UserDir::open(place.path(), &[]).map_err(rsz_addon::Error::Vfs)?;
        let mut store = Store::open(dir)?;
        let plan = inspect(
            archive,
            &InspectOptions::default(),
            game,
            Some(&store),
            &mut watch,
        )?;
        let name = archive.file_name().unwrap_or_default().to_string_lossy();
        let at = Location::new(Arc::<str>::from(&*name), 0);
        let faults = plan
            .faults
            .iter()
            .map(|fault| {
                let message = fault.message();
                let mut told = Fault::new(Kind::Package, at.clone(), message.text(Language::English));
                if fault.severity() == Weight::Refusal {
                    told.severity = Severity::Error;
                }
                told.phrase = Some(Phrase {
                    key: message.key,
                    args: message.arguments,
                });
                told
            })
            .collect::<Vec<_>>();
        let options = InstallOptions {
            // they are only looked for, never run
            scripts: Scripts::Install,
            // a file the game has too is still one of the add-on
            skip_same_as_game: false,
            ..InstallOptions::default()
        };
        let id = store.install(&plan, &options, game, &mut watch)?.id.clone();
        let folder = store.folder(&id)?;
        Ok(Self {
            id,
            folder,
            faults,
            _place: place,
        })
    }

    /// The id the add-on would have in the launcher.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The folder with its files, which stands for that of the game.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// What was found wrong with the archive itself: programs in it, files with no place in the game and so on. They belong to
    /// the layer with this id.
    pub fn faults(&self, layer: &str) -> Vec<Fault> {
        let layer: Arc<str> = layer.into();
        let mut faults = self.faults.clone();
        for fault in &mut faults {
            fault.layer = layer.clone();
        }
        faults
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Write;

    use rsz_vfs::{Layer, LayerSource};

    use super::*;
    use crate::{Options, TextOptions, Watch, check};

    fn pack(path: &Path, files: &[(&str, &str)]) {
        let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, content) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn a_package_is_checked_without_unpacking_it_first() {
        let folder = tempfile::tempdir().unwrap();
        let archive = folder.path().join("My Yard 1.2.zip");
        pack(
            &archive,
            &[
                (
                    "Yard/scenery/yard.scn",
                    "node -1 0 h model 0 0 0 0 house none endmodel",
                ),
                ("Yard/setup.exe", "MZ"),
            ],
        );
        let place = folder.path().join("place");
        fs::create_dir(&place).unwrap();
        let package = Package::open(&archive, None, &place, &Cancel::default()).unwrap();
        assert!(package.folder().join("scenery/yard.scn").is_file());

        let layer = Layer::scan(LayerSource::addon(package.id(), package.folder())).unwrap();
        let vfs = Vfs::new(vec![Arc::new(layer)]).unwrap();
        let mut report = check(&vfs, &Options::default(), &Watch::default()).unwrap();
        report.faults.extend(package.faults(package.id()));
        let kinds: Vec<_> = report
            .faults
            .iter()
            .map(|fault| (fault.kind, fault.at.line))
            .collect();
        assert_eq!(kinds, [(Kind::MissingModel, 1), (Kind::Package, 0)]);
        let polish = report.to_text(&TextOptions::new(Language::Polish));
        let program = rsz_addon::template("addon.fault.program", Language::Polish).unwrap();
        let program = program.split('{').next().unwrap();
        assert!(polish.contains(program), "{polish}");

        drop(vfs);
        drop(package);
        assert_eq!(fs::read_dir(&place).unwrap().count(), 0);
    }

    #[test]
    fn what_is_no_package_is_refused_in_the_language_of_the_player() {
        let folder = tempfile::tempdir().unwrap();
        let open = |name: &str, place: &Path| {
            let error = Package::open(&folder.path().join(name), None, place, &Cancel::default());
            error.unwrap_err().text(Language::Polish)
        };
        fs::write(folder.path().join("a.zip"), "no archive").unwrap();
        assert!(open("a.zip", folder.path()).contains("archiwum"));
        pack(&folder.path().join("b.zip"), &[("../../b.scn", "")]);
        assert!(!open("b.zip", folder.path()).is_empty());
        assert!(open("b.zip", &folder.path().join("gone")).starts_with("Nie można pisać"));
        // the content is never written to
        let game = Layer::scan(LayerSource::installation(folder.path())).unwrap();
        let game = Vfs::new(vec![Arc::new(game)]).unwrap();
        let archive = folder.path().join("b.zip");
        let error = Package::open(&archive, Some(&game), folder.path(), &Cancel::default()).unwrap_err();
        assert!(matches!(error, PackageError::Folder { .. }), "{error}");
        // nothing is left behind
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
    }
}

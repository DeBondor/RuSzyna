// SPDX-License-Identifier: MPL-2.0
//! Checks the texture files themselves.

use std::sync::Arc;

use rsz_model::TEXTURE_EXTENSIONS;
use rsz_text::Location;
use rsz_texture::{Error, Options, describe_from, load_from};
use rsz_vfs::VfsFile;

use crate::fault::{Fault, Kind};
use crate::models::FOLDERS;
use crate::watch::Stage;
use crate::work::Work;

impl Work<'_> {
    /// Checks the textures. Gives how many there are.
    pub fn check_texture_files(&self) -> usize {
        let vfs = &self.finder.vfs;
        let files: Vec<(Arc<str>, VfsFile)> = FOLDERS
            .iter()
            .flat_map(|folder| vfs.walk(folder).into_iter().flatten())
            .filter(|file| {
                let extension = file.path();
                let extension = extension.extension().unwrap_or_default();
                (TEXTURE_EXTENSIONS.contains(&extension) || extension == "jpeg") && self.in_scope(file)
            })
            .map(|file| (file.path().as_str().into(), file))
            .collect();
        let files = self.share(files);
        self.each(
            Stage::Textures,
            &files,
            |(path, _)| path,
            |(path, file)| self.check_texture(path, file),
        )
    }

    fn check_texture(&self, path: &Arc<str>, file: &VfsFile) {
        let at = || Location::new(path.clone(), 0);
        let extension = file.path();
        let extension = extension.extension();
        let opened = match file.open() {
            Ok(opened) => opened,
            Err(error) => return self.unreadable(path, error),
        };
        let options = Options::default();
        let warnings = if self.options.pixels {
            load_from(opened, extension, &options).map(|loaded| loaded.warnings)
        } else {
            describe_from(opened, extension, &options).map(|_| Vec::new())
        };
        match warnings {
            Ok(warnings) => {
                for warning in warnings {
                    self.faults
                        .add(Fault::new(Kind::OddTexture, at(), warning.to_string()));
                }
            }
            Err(Error::Io(error)) => self.unreadable(path, error),
            Err(error) => {
                let kind = match error {
                    Error::Unsupported { .. } => Kind::UnsupportedTexture,
                    _ => Kind::BrokenTexture,
                };
                self.faults.add(Fault::new(kind, at(), error.to_string()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Game, faults_of};

    /// A texture of one block, in the format with this number.
    fn ktx2(format: u32) -> Vec<u8> {
        let mut file = b"\xabKTX 20\xbb\r\n\x1a\n".to_vec();
        let words = [format, 1, 4, 4, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        // the only level: where it is, and its two sizes
        let index = [104, 0, 16, 0, 16, 0];
        file.extend(words.iter().chain(&index).flat_map(|word| word.to_le_bytes()));
        file.extend([0; 16]);
        file
    }

    #[test]
    fn broken_and_foreign_textures_are_told() {
        let game = Game::new(&[
            ("textures/a.dds", "no picture"),
            ("textures/b.ktx2", ""),
            ("starter/c.png", ""),
        ])
        .with_bytes("textures/d.ktx2", &ktx2(145))
        .with_bytes("textures/e.ktx2", &ktx2(0));
        let faults = faults_of(&game, &[Stage::Textures]);
        let kinds: Vec<_> = faults.iter().map(|fault| (&*fault.at.file, fault.kind)).collect();
        assert_eq!(
            kinds,
            [
                ("textures/a.dds", Kind::BrokenTexture),
                ("textures/b.ktx2", Kind::BrokenTexture),
                ("textures/e.ktx2", Kind::UnsupportedTexture),
            ]
        );
    }
}

// SPDX-License-Identifier: MPL-2.0

//! The files of the text reader come from the layers.

use std::io;

use rsz_text::{FileBytes, Files};

use crate::path::VfsPath;
use crate::{Error, Vfs};

/// The path is taken as the content writes it: in any case, with `..` and slashes in front, but never out of the game.
impl Files for Vfs {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        let path = VfsPath::default()
            .resolve(path)
            .map_err(|fault| io::Error::new(io::ErrorKind::InvalidInput, fault))?;
        self.read(path.as_str()).map(FileBytes::new).map_err(|error| {
            let kind = match &error {
                Error::NotFound(_) => io::ErrorKind::NotFound,
                Error::TooLarge { .. } => io::ErrorKind::FileTooLarge,
                Error::Io { source, .. } => source.kind(),
                _ => io::ErrorKind::Other,
            };
            io::Error::new(kind, error)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use super::*;
    use crate::{Layer, LayerSource};

    #[test]
    fn the_text_reader_sees_the_layers_as_the_content_names_them() {
        let dir = tempfile::tempdir().unwrap();
        let (game, addon) = (dir.path().join("game"), dir.path().join("addon"));
        for (root, text) in [(&game, "game"), (&addon, "addon")] {
            fs::create_dir_all(root.join("scenery")).unwrap();
            fs::write(root.join("scenery/Line.inc"), text).unwrap();
        }
        fs::write(game.join("scenery/only.inc"), "below").unwrap();
        let layers = vec![
            Arc::new(Layer::scan(LayerSource::installation(&game)).unwrap()),
            Arc::new(Layer::scan(LayerSource::addon("a", &addon)).unwrap()),
        ];
        let vfs = Vfs::new(layers).unwrap();
        let read = |path: &str| Files::open(&vfs, path).map(|bytes| bytes.as_slice().to_vec());
        assert_eq!(read("scenery/line.INC").unwrap(), b"addon");
        assert_eq!(read("/scenery\\../scenery/ONLY.inc").unwrap(), b"below");
        assert_eq!(
            read("scenery/none.inc").unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert_eq!(
            read("../../secret.txt").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
}

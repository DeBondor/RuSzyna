# rsz-vfs

The files of the game as one read-only folder made of layers: the MaSzyna installation at the bottom, the add-ons above
it in the player's order. Names are found in any case and with either slash. Absolute paths, drives, `..` and the names of
Windows devices are refused. No layer can be written to; what the program writes goes to a `UserDir`.

```rust
let game = Arc::new(Layer::scan(LayerSource::installation(&maszyna))?);
let addon = Arc::new(Layer::scan(LayerSource::addon("ep07-pack", &addon_folder))?);
let vfs = Vfs::new(vec![game, addon])?;                      // bottom to top; cheap to clone, never changes

let bytes = vfs.read("dynamic/pkp/ep07_v1/ep07.mmd")?;       // whole, up to 1 GiB
let terrain = vfs.open("scenery/l107/l107_teren.sbt")?;      // Read + BufRead + Seek, read_range()
let texture = vfs.find_in(&["dynamic/pkp/ep07_v1", "", "textures"], "../textures/x", &[".dds", ".png"]);
for part in vfs.providers("dynamic/pkp/ep07_v1/textures.txt") {}  // every layer's, the visible one first
for conflict in vfs.conflicts() {}                           // conflict.visible, conflict.hidden

let user = UserDir::open(&UserLocations::of_player()?.data, &[&maszyna])?; // refuses to overlap the installation
user.write("saves/one.sav", &bytes)?;                        // the old file stays until the new one is whole
```

- **Names in the content** go through `VfsPath::resolve` (or `Vfs::find_in`), not `VfsPath::parse`: MaSzyna's files do use
  `../dynamic/...` and a leading slash. `resolve` allows both, but never out of the game folder.
- **Order of extensions counts more than that of layers**, as when an add-on is copied into the game: a `.dds` of the
  installation is found before a `.png` of an add-on.
- **Models** are looked for by extension first, then by folder: call `find_in(&["", "models"], name, &[extension])` for `.e3d`,
  then for `.t3d`. Textures and materials go by folder first, as one call of `find_in` does.
- **A view doesn't change.** `Vfs::refresh` makes a new one. `Refresh::Changed` lists only the folders the system says have
  changed; FAT and exFAT don't say, so use `Refresh::All` there.
- **Links** (also junctions) are followed in the installation, never in an add-on or a `UserDir`.
- `ruszyna.toml` at the root of an add-on isn't in the view, or every two add-ons would be in conflict.
- `disk_path()` is for messages and for libraries which open files themselves. Nothing can stop such a library from
  writing, so give it only what reads.

## Numbers

A real installation, 89 199 files in 3 525 folders (125 GB), release build, NVMe disk, listings already in the memory of
the system: whole index 135 ms (390 ms on one thread), refresh 58 ms, from the kept index 87 ms, putting layers together
5 ms, a lookup of every file 46 ms. The kept index has 2.2 MB. A large terrain streams at the speed of reading it whole or better, so there are
no memory maps. Asking the system about every file takes 10 s, which is why `VfsFile::indexed_size` exists beside `stamp`.

`cargo test -p rsz-vfs --release --test real -- --ignored --nocapture` measures it again on `RSZ_MASZYNA_DIR`.

## Missing

- Names in the code page 1250 that aren't Unicode on the disk (add-ons unpacked carelessly on Linux) are left out and
  reported as an issue. Names in decomposed Unicode, which macOS may give, are not matched with composed ones.
- The count of files asked for in another case than on the disk (`FilesInAnotherCase` of the C++) isn't kept.
- No watching of the disk: whoever changes files asks for a refresh.
- Putting `textures.txt` of several layers together is for the reader of that file; `providers` gives it all of them.

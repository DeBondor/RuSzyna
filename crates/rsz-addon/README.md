# rsz-addon

Add-ons which install by dropping an archive on the launcher. The crate looks at a `.zip` or `.7z` as people really pack them
for MaSzyna, says what is in it and where it would go, installs it into a folder of its own outside of the game, and gives
the add-ons which are switched on as layers for `rsz-vfs`. The installation of the game is only read.

```rust,no_run
use rsz_addon::{Cancel, InspectOptions, InstallOptions, Language, Progress, Reporter, Scripts, Store, inspect, mount};
use rsz_vfs::{Layer, LayerSource, UserDir, Vfs};
use std::{path::Path, sync::Arc};

fn drop_archive(maszyna: &Path, addons: &Path, archive: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let game = Arc::new(Layer::scan(LayerSource::installation(maszyna))?);
    let vfs = Vfs::new(vec![game.clone()])?;
    let mut store = Store::open(UserDir::open(addons, &[maszyna])?)?; // puts in order what a crash left

    let cancel = Cancel::default(); // a clone of it stops the work from another thread
    let mut watch = Reporter::new(cancel.clone(), |now: &Progress<'_>| println!("{} / {}", now.done, now.total));

    let plan = inspect(archive, &InspectOptions::default(), Some(&vfs), Some(&store), &mut watch)?; // writes nothing
    println!("{}: {:?}, {} files, {} bytes", plan.about.name, plan.kinds, plan.files.len(), plan.size);
    for fault in &plan.faults {
        println!("{}", fault.message().text(Language::Polish));
    }
    // the player has to see plan.scripts first: they are programs of somebody else's
    let options = InstallOptions { scripts: Scripts::Install, ..InstallOptions::default() };
    let id = store.install(&plan, &options, Some(&vfs), &mut watch)?.id.clone();

    store.move_to(&id, 0)?; // the last one is on top
    store.set_enabled(&id, true)?;
    let everything = mount(game, store.layers())?; // the game itself uses read_layers(), which locks nothing
    println!("{:?}", everything.find("textures/trawa.dds"));

    store.roll_back(&id)?; // to the version before an update
    println!("{:?}", store.verify(&id, Some(&vfs), &mut watch)?);
    store.uninstall(&id)?;
    Ok(())
}
```

## What it does

- **Finds the root** of the content below any folders around it, with either slash and any case, in the spelling the game
  has. Names are read as UTF-8, CP852 or Windows-1250. A folder of a vehicle without `dynamic/pkp` goes where the game has
  it, sceneries to `scenery`, and every guess is reported (`Fault::Guessed`). When nothing tells the place, or there are
  several versions side by side, the plan is refused until `InspectOptions::place` or `root` says which.
- **Refuses** paths which lead out, absolute paths, names of devices, links, special files, bombs by ratio, size, number and
  shared bytes, names differing by case, a file which is also a folder, encrypted and damaged archives. The bytes are counted
  while unpacking, whatever the headers said. A refusal concerns the whole archive.
- **Leaves out and reports** programs (`.exe`, `.dll`, `.bat`, `.pyc` and the like, and any file which starts as a program of
  Windows does stops the installation) and archives in the archive, which are never opened. What systems leave behind
  (`Thumbs.db`, `__MACOSX`, `__pycache__`) is dropped without a word.
- **Installs all or nothing**: unpacks beside the final place, hashes with BLAKE3, flushes, renames, then writes the state. A
  crash or a stop at any step leaves the old or the new state, and `Store::open` deletes the rest.
- **Hands the mark of the internet on** (`Zone.Identifier` of Windows): if the archive has it, so has every unpacked file but those
  of kinds only the game reads. Word then opens a document of an add-on in its protected view.
- **Keeps no file the game has exactly the same**, so an archive of the whole game shrinks to what is new in it.
  `Package::content` counts such files too, so it's equal for all players with the same add-on.
- Texts for players are keys with Polish and English templates (`Message`, `keys`, `template`).

## On the disk

```text
addons.toml              the state: order, what is on, versions; replaced in one step
addons.lock              held by the one program which has the add-ons open
<id>/<number>/files/     the layer
<id>/<number>/documents/ readmes and pictures from outside of the game's folders
<id>/<number>/files.txt  size and BLAKE3 of every file
<id>/<number>/package.toml   what addons.toml is made again of if it breaks; the add-ons are switched off then
.unpacking/              an installation which goes on
```

A state of a newer version of the format is left as it is, and `Store::open` gives `Error::NewerState`.

## ruszyna-addon.toml

Optional, at the root of the archive. `ruszyna.toml` is read too. Without it, name and version come from the name of the file.

```toml
id = "ep07-pack"            # the same in every version
name = "EP07"
version = "1.2"
authors = ["Somebody"]
licence = "CC BY-NC 4.0"
dependencies = ["ep08-sounds >= 1.0"]
```

An archive without an id is a new version of an installed add-on of the same name if they have most files in common. Else it
gets an id of its own; `InspectOptions::id` overrules this.

## Numbers

A real installation, NVMe disk, archives made by the test (`cargo test -p rsz-addon -- --ignored --nocapture` with
`RSZ_MASZYNA_DIR` set, 20 to 45 s): 77 914 names of the game in two folders around are looked at in 1 to 3 s, and all go
back to their own places. 563 MB of vehicles in 155 files install at 670 to 750 MB/s when stored and 270 to 320 MB/s when
deflated, and are removed in 0.1 s. Archives of many small files weren't measured.

## Missing

- **RAR** isn't read; the player is told to repack it.
- **Copying into today's MaSzyna** with a journal and an undo (PLAN 4.4). Everything here is for the layers of RuSzyna.
- **Archives in archives, in parts (`.7z.001`, `.z01`) and self-extracting `.exe`** are recognised and refused or left out,
  not opened. Encrypted ones can't be opened with a password.
- **Zip with LZMA, Zstandard or PPMd** gives an error. Stored, deflate, deflate64 and bzip2 work.
- **The content isn't checked**: whether a `.mmd` is right, or a texture is missing, is for `rsz-check`. A recognised
  script isn't analysed, only shown.
- **`textures.txt`** of several add-ons: conflicts in it are marked as `merged`, but the merging is for its reader, by
  `Vfs::providers`.
- **Dependencies** are checked and reported, never fetched. There's no catalogue and no signature of authors.
- **No repair of single files**: a damaged add-on is installed again from its archive.
- An add-on in use by a running game on Windows disappears at once from the list, but its files only at the next `Store::open`.
- Tested on Windows only.

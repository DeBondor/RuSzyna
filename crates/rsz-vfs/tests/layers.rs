// SPDX-License-Identifier: MPL-2.0
//! Looking for files in layers made on the disk.
mod common;

use std::fs;
use std::io::{BufRead, Read, Seek, SeekFrom};
use std::sync::Arc;

use common::{layer, link, scratch, write};
use rsz_vfs::{Error, IssueKind, Layer, LayerSource, PathFault, Refresh, Vfs, VfsFile};

fn text(file: &VfsFile) -> String {
    String::from_utf8(file.read().unwrap()).unwrap()
}

fn paths(files: impl Iterator<Item = VfsFile>) -> Vec<String> {
    files.map(|file| file.path().to_string()).collect()
}

#[test]
fn the_highest_layer_wins_and_the_others_are_told() {
    let dir = scratch();
    let base = layer(
        dir.path(),
        "maszyna",
        &["dynamic/pkp/EP07_v1/a.mat=base", "dynamic/pkp/EP07_v1/b.mat"],
    );
    let low = layer(
        dir.path(),
        "low",
        &["Dynamic/PKP/ep07_v1/A.mat=low", "ruszyna.toml"],
    );
    let high = layer(
        dir.path(),
        "high",
        &["dynamic/pkp/ep07_v1/a.MAT=high", "ruszyna.toml"],
    );
    let vfs = Vfs::new(vec![base.clone(), low.clone(), high.clone()]).unwrap();

    let file = vfs.file("DYNAMIC\\pkp/ep07_V1\\A.mat").unwrap();
    assert_eq!((text(&file).as_str(), file.layer().id()), ("high", "high"));
    assert_eq!(file.path().as_str(), "dynamic/pkp/ep07_v1/a.MAT");
    let providers = vfs.providers("dynamic/pkp/ep07_v1/a.mat");
    assert_eq!(
        providers.iter().map(text).collect::<Vec<_>>(),
        ["high", "low", "base"]
    );
    let conflicts: Vec<_> = vfs.conflicts().collect();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].visible.layer().id(), "high");
    assert_eq!(
        conflicts[0]
            .hidden
            .iter()
            .map(|file| file.layer().id())
            .collect::<Vec<_>>(),
        ["low", "maszyna"]
    );
    assert_eq!(vfs.file_count(), 2);

    // the other order, and an add-on switched off
    let turned = Vfs::new(vec![base.clone(), high, low]).unwrap();
    assert_eq!(turned.read("dynamic/pkp/ep07_v1/a.mat").unwrap(), b"low");
    let alone = Vfs::new(vec![base]).unwrap();
    assert_eq!(alone.read("dynamic/pkp/ep07_v1/a.mat").unwrap(), b"base");
    assert_eq!(alone.conflicts().count(), 0);
}

#[test]
fn layers_out_of_order_are_refused() {
    let dir = scratch();
    let (base, addon) = (layer(dir.path(), "maszyna", &[]), layer(dir.path(), "a", &[]));
    assert!(matches!(
        Vfs::new(vec![addon.clone(), base]),
        Err(Error::Layers(_))
    ));
    assert!(matches!(
        Vfs::new(vec![addon.clone(), addon]),
        Err(Error::Layers(_))
    ));
    assert!(Vfs::new(vec![]).unwrap().find("a").is_none());
    assert!(matches!(
        Layer::scan(LayerSource::addon("x", dir.path().join("none"))),
        Err(Error::Io { .. })
    ));
}

#[test]
fn a_name_without_an_extension_is_found_by_the_order_of_the_extensions() {
    let dir = scratch();
    let base = layer(
        dir.path(),
        "maszyna",
        &["textures/tabl/L101-2m.BMP", "textures/x.dds", "textures/y.v2"],
    );
    let addon = layer(dir.path(), "a", &["textures/x.png", "textures/y.v2.png"]);
    let vfs = Vfs::new(vec![base, addon]).unwrap();
    let find = |name, extensions| {
        vfs.find_with_extension(name, extensions)
            .map(|file: VfsFile| file.path().as_str().to_owned())
    };
    assert_eq!(
        find("textures/tabl/l101-2m", &[".dds", ".bmp"]).as_deref(),
        Some("textures/tabl/L101-2m.BMP")
    );
    assert_eq!(
        find("textures\\X", &["DDS", "png"]).as_deref(),
        Some("textures/x.dds")
    );
    assert_eq!(
        find("textures/x", &[".png", ".dds"]).as_deref(),
        Some("textures/x.png")
    );
    assert_eq!(
        find("textures/y.v2", &["png"]).as_deref(),
        Some("textures/y.v2.png")
    );
    assert_eq!(
        find("textures/y.v2", &["", "png"]).as_deref(),
        Some("textures/y.v2")
    );
    assert_eq!(find("textures/x", &["tga"]), None);
    assert_eq!(find("textures/x", &[]), None);
    assert_eq!(find("../textures/x", &["dds"]), None);
    assert_eq!(find("", &["dds"]), None);
}

#[test]
fn a_name_from_the_content_is_looked_for_in_each_folder() {
    let dir = scratch();
    let files = [
        "dynamic/pkp/a_v1/skin.png",
        "textures/skin.dds",
        "textures/int/w.dds",
        "dynamic/pkp/b_v1/c.dds",
    ];
    let vfs = Vfs::new(vec![layer(dir.path(), "maszyna", &files)]).unwrap();
    let folders = ["dynamic/pkp/a_v1/", "", "textures/"];
    let find = |name| {
        vfs.find_in(&folders, name, &[".dds", ".png"])
            .map(|file| file.path().to_string())
    };
    // the folder counts more than the extension
    assert_eq!(find("skin").as_deref(), Some("dynamic/pkp/a_v1/skin.png"));
    assert_eq!(find("/int/w").as_deref(), Some("textures/int/w.dds"));
    assert_eq!(
        find("../dynamic\\pkp/b_v1/c").as_deref(),
        Some("dynamic/pkp/b_v1/c.dds")
    );
    assert_eq!(find("../../../../../textures/skin"), None);
    assert_eq!(find("C:/skin"), None);
}

#[test]
fn folders_are_listed_across_the_layers() {
    let dir = scratch();
    let base = layer(
        dir.path(),
        "maszyna",
        &["scenery/b.scn", "scenery/L1/x.scm", "scenery.txt", "scenery2/n"],
    );
    let addon = layer(
        dir.path(),
        "a",
        &[
            "Scenery/A.scn",
            "Scenery/B.scn",
            "Scenery/new/y.scm",
            "Scenery/l1/a/z",
        ],
    );
    let vfs = Vfs::new(vec![base, addon]).unwrap();
    assert_eq!(
        paths(vfs.files_in("scenery/").unwrap()),
        ["Scenery/A.scn", "Scenery/B.scn"]
    );
    let folders: Vec<_> = vfs
        .folders_in("SCENERY")
        .unwrap()
        .map(|path| path.key().to_owned())
        .collect();
    assert_eq!(folders, ["scenery/l1", "scenery/new"]);
    assert_eq!(paths(vfs.files_in("").unwrap()), ["scenery.txt"]);
    assert_eq!(
        paths(vfs.walk("scenery").unwrap()),
        [
            "Scenery/A.scn",
            "Scenery/B.scn",
            "scenery/L1/x.scm",
            "Scenery/l1/a/z",
            "Scenery/new/y.scm"
        ]
    );
    assert_eq!(vfs.walk("").unwrap().count(), vfs.file_count());
    assert!(vfs.is_folder("scenery/L1/a") && !vfs.is_folder("scenery/b.scn") && vfs.is_folder(""));
    assert!(matches!(
        vfs.files_in("scenery/none").err(),
        Some(Error::NoFolder(_))
    ));
}

#[test]
fn bad_and_missing_paths_say_what_is_wrong() {
    let dir = scratch();
    let vfs = Vfs::new(vec![layer(dir.path(), "maszyna", &["a.txt"])]).unwrap();
    write(dir.path(), "outside.txt", "secret");
    for path in ["../outside.txt", "/a.txt", "C:/a.txt", "nul", "a.txt:x"] {
        assert!(matches!(vfs.file(path), Err(Error::Path(_))), "{path}");
        assert!(
            vfs.find(path).is_none() && vfs.providers(path).is_empty(),
            "{path}"
        );
    }
    let missing = vfs.read("b.txt").unwrap_err();
    assert!(missing.is_missing());
    assert_eq!(missing.to_string(), "no layer has the file \"b.txt\"");
    assert_eq!(
        vfs.file("").unwrap_err().to_string(),
        "no layer has the file \"\""
    );
}

#[test]
fn files_are_read_whole_and_in_pieces() {
    let dir = scratch();
    // all the values of a byte, and a size which isn't a multiple of any buffer
    let bytes: Vec<u8> = (0..700_001_u32)
        .map(|i| (i % 256) as u8 ^ (i / 256) as u8)
        .collect();
    fs::create_dir_all(dir.path().join("maszyna")).unwrap();
    fs::write(dir.path().join("maszyna/big.bin"), &bytes).unwrap();
    let vfs = Vfs::new(vec![layer(dir.path(), "maszyna", &["empty="])]).unwrap();
    let file = vfs.file("big.bin").unwrap();
    assert_eq!(file.indexed_size(), 700_001);
    assert_eq!(file.stamp().unwrap().size, 700_001);
    assert!(file.read().unwrap() == bytes);
    assert!(file.read_limited(700_001).is_ok());
    assert!(matches!(
        file.read_limited(700_000),
        Err(Error::TooLarge { limit: 700_000, .. })
    ));

    let mut reader = file.open().unwrap();
    let mut whole = Vec::new();
    reader.read_to_end(&mut whole).unwrap();
    assert!(whole == bytes);
    assert_eq!(reader.read_range(600_000, 100_001).unwrap(), bytes[600_000..]);
    assert_eq!(reader.read_range(5, 3).unwrap(), bytes[5..8]);
    assert_eq!(reader.read_range(700_001, 0).unwrap(), []);
    assert!(reader.read_range(600_000, 100_002).is_err());
    assert!(reader.read_range(u64::MAX, 1).is_err());
    assert!(reader.read_range(0, usize::MAX).is_err());
    reader.seek(SeekFrom::Start(9)).unwrap();
    assert_eq!(reader.fill_buf().unwrap()[0], bytes[9]);

    assert!(vfs.read("empty").unwrap().is_empty());
    assert_eq!(vfs.open("empty").unwrap().read(&mut [0; 4]).unwrap(), 0);
}

#[test]
fn a_file_deleted_or_replaced_by_a_folder_after_the_listing_is_an_error() {
    let dir = scratch();
    let vfs = Vfs::new(vec![layer(dir.path(), "maszyna", &["a", "b"])]).unwrap();
    fs::remove_file(dir.path().join("maszyna/a")).unwrap();
    fs::remove_file(dir.path().join("maszyna/b")).unwrap();
    fs::create_dir(dir.path().join("maszyna/b")).unwrap();
    assert!(vfs.read("a").unwrap_err().is_missing());
    assert!(matches!(vfs.read("b"), Err(Error::Io { .. })));
    assert!(matches!(vfs.open("b"), Err(Error::Io { .. })));
}

#[test]
fn the_same_content_is_told_from_another() {
    let dir = scratch();
    let base = layer(dir.path(), "maszyna", &["a=one", "b=one", "c=four"]);
    let addon = layer(dir.path(), "x", &["a=one", "b=two", "c=fourth"]);
    let vfs = Vfs::new(vec![base, addon]).unwrap();
    let same: Vec<_> = vfs
        .conflicts()
        .map(|c| c.visible.same_content(&c.hidden[0]).unwrap())
        .collect();
    assert_eq!(same, [true, false, false]);
}

#[test]
fn a_refresh_sees_what_changed_and_the_old_view_stays() {
    let dir = scratch();
    let old = layer(dir.path(), "maszyna", &["a/one", "b/two", "c/d/three"]);
    let root = dir.path().join("maszyna");
    let vfs = Vfs::new(vec![old.clone()]).unwrap();
    write(&root, "a/four", "4");
    write(&root, "e/f/five", "5");
    fs::remove_dir_all(root.join("c")).unwrap();
    for how in [Refresh::Changed, Refresh::All] {
        let new = vfs.refresh(how).unwrap();
        assert_eq!(
            paths(new.walk("").unwrap()),
            ["a/four", "a/one", "b/two", "e/f/five"],
            "{how:?}"
        );
    }
    assert!(vfs.find("a/four").is_none() && vfs.find("c/d/three").is_some());
}

#[test]
fn a_refresh_lists_the_changed_folders_only() {
    let dir = scratch();
    let root = dir.path().join("maszyna");
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(1000);
    let age = |path: &str| set_folder_time(&root.join(path), long_ago);
    layer(dir.path(), "maszyna", &["a/one", "b/two"]);
    ["", "a", "b"].iter().copied().for_each(age);
    let old = Layer::scan(LayerSource::installation(&root)).unwrap();
    assert_eq!(old.folders_listed(), 3);
    assert_eq!(old.refresh(Refresh::Changed).unwrap().folders_listed(), 0);
    write(&root, "a/three", "3");
    let new = old.refresh(Refresh::Changed).unwrap();
    assert_eq!((new.folders_listed(), new.file_count()), (1, 3));
    assert_eq!(old.refresh(Refresh::All).unwrap().folders_listed(), 3);
}

fn set_folder_time(path: &std::path::Path, time: std::time::SystemTime) {
    let mut options = fs::OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_WRITE_ATTRIBUTES, and FILE_FLAG_BACKUP_SEMANTICS which opening a folder takes
        options.access_mode(0x100).custom_flags(0x0200_0000);
    }
    #[cfg(not(windows))]
    options.read(true);
    options.open(path).unwrap().set_modified(time).unwrap();
}

#[test]
fn links_are_followed_in_the_installation_only_and_never_in_circles() {
    let dir = scratch();
    write(dir.path(), "elsewhere/more/x.txt", "x");
    for id in ["maszyna", "addon"] {
        write(&dir.path().join(id), "a/y.txt", "y");
        link(&dir.path().join(id).join("moved"), &dir.path().join("elsewhere"));
        link(&dir.path().join(id).join("a/up"), &dir.path().join(id));
    }
    // and a circle of two
    link(&dir.path().join("elsewhere/back"), &dir.path().join("maszyna/a"));
    link(&dir.path().join("maszyna/a/forth"), &dir.path().join("elsewhere"));

    let base = layer(dir.path(), "maszyna", &[]);
    let vfs = Vfs::new(vec![base.clone()]).unwrap();
    assert_eq!(vfs.read("moved/more/x.txt").unwrap(), b"x");
    assert!(base.file_count() < 20, "{}", base.file_count());
    assert!(
        base.issues()
            .any(|issue| issue.path == "a/up" && issue.kind == IssueKind::LinkLoop)
    );
    assert!(base.issues().all(|issue| issue.kind == IssueKind::LinkLoop));

    let addon = layer(dir.path(), "addon", &[]);
    assert_eq!(addon.file_count(), 1);
    assert_eq!(
        addon
            .issues()
            .filter(|issue| issue.kind == IssueKind::Link)
            .count(),
        2
    );
}

#[test]
fn names_no_path_can_give_are_left_out_and_told() {
    let dir = scratch();
    let root = dir.path().join("maszyna");
    write(&root, "good.txt", "");
    // Windows makes such a file only when asked past its own checks
    let real = fs::canonicalize(&root).unwrap();
    fs::write(real.join("aux.txt"), "").unwrap();
    let mut deep = real.clone();
    for _ in 0..70 {
        deep.push("d");
    }
    fs::create_dir_all(&deep).unwrap();
    let layer = layer(dir.path(), "maszyna", &[]);
    assert_eq!(layer.file_count(), 1);
    let issues: Vec<_> = layer.issues().map(|issue| &issue.kind).collect();
    assert_eq!(
        issues,
        [
            &IssueKind::Name(PathFault::Device("aux.txt".into())),
            &IssueKind::Name(PathFault::TooLong)
        ]
    );
    fs::remove_file(real.join("aux.txt")).unwrap();
}

#[test]
fn a_root_with_the_long_prefix_of_windows_works() {
    let dir = scratch();
    layer(dir.path(), "maszyna", &["a/b/c.txt"]);
    let root = fs::canonicalize(dir.path().join("maszyna")).unwrap();
    let vfs = Vfs::new(vec![Arc::new(
        Layer::scan(LayerSource::installation(root)).unwrap(),
    )])
    .unwrap();
    assert_eq!(vfs.read("a/b/c.txt").unwrap(), b"a/b/c.txt");
}

#[test]
fn excluded_folders_are_left_out() {
    let dir = scratch();
    layer(dir.path(), "maszyna", &["logs/a", "Data/logs/b", "c"]);
    let mut source = LayerSource::installation(dir.path().join("maszyna"));
    source.exclude = vec![
        "LOGS".to_owned().try_into().unwrap(),
        "data/logs/b".to_owned().try_into().unwrap(),
    ];
    let layer = Layer::scan(source).unwrap();
    assert_eq!((layer.file_count(), layer.folder_count()), (1, 3));
}

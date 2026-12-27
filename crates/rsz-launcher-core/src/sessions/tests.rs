// SPDX-License-Identifier: MPL-2.0

use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;

use proptest::prelude::*;
use rsz_net::content::Manifest;
use rsz_net::{Host, HostConfig, NetConfig, Reach};
use rsz_vfs::{Layer, LayerSource, UserDir, Vfs};

use super::*;
use crate::library::{Library, Scenery};
use crate::train::Car;

const SCENERY: &str = "//$n Try\ninclude common.scm end\ninclude (p1).inc end // include no.inc end\n\
    trainset none track 0 0\nnode -1 0 a dynamic pkp\\x skin x 0 headdriver 0 enddynamic\nendtrainset\n";

fn put(root: &Path, file: &str, content: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn game(root: &Path) {
    put(root, "scenery/try.scn", SCENERY);
    put(
        root,
        "scenery/common.scm",
        "node 1 0 t track normal endtrack\ninclude deeper.inc end",
    );
    put(
        root,
        "scenery/deeper.inc",
        "origin 0 0 0 endorigin include common.scm end",
    );
    put(root, "dynamic/pkp/x/x.fiz", "Param. M=80");
}

fn view(root: &Path, addon: Option<&Path>) -> Vfs {
    let layer = |source| Arc::new(Layer::scan(source).unwrap());
    let mut layers = vec![layer(LayerSource::installation(root))];
    layers.extend(addon.map(|addon| layer(LayerSource::addon("line", addon))));
    Vfs::new(layers).unwrap()
}

fn label() -> Vec<AddonLabel> {
    vec![AddonLabel {
        id: "line".to_owned(),
        name: "A line".to_owned(),
        version: "2".to_owned(),
    }]
}

fn offered(vfs: &Vfs, addons: &[AddonLabel]) -> Seen {
    let library = Library::load(
        vfs,
        &UserDir::open(tempfile::tempdir().unwrap().path(), &[]).unwrap(),
    );
    let scenery = library.scenery("try").unwrap();
    let content = offer(vfs, scenery, &[], "1.0", addons).unwrap();
    Seen {
        scenery: scenery.file.clone(),
        build: "0.1".to_owned(),
        content,
        players: Vec::new(),
        seconds: 0,
    }
}

fn keys(comparison: &Comparison) -> Vec<&str> {
    comparison
        .differences
        .iter()
        .map(|one| one.key.as_str())
        .collect()
}

#[test]
fn only_what_matters_is_compared() {
    let folder = tempfile::tempdir().unwrap();
    let (host, own, addon) = (
        folder.path().join("a"),
        folder.path().join("b"),
        folder.path().join("addon"),
    );
    game(&host);
    game(&own);
    let seen = offered(&view(&host, None), &label());
    // the game and the one vehicle and the scenery; the add-on isn't used
    assert_eq!(seen.content.parts.len(), 3);

    // another version of the game, another texture and an add-on which isn't used don't matter
    put(&own, "textures/a.dds", "x");
    let same = compare(&seen, &view(&own, None), "2.0", &label());
    assert!(same.same && same.message().key == "session.same", "{same:?}");

    // a file two includes away does
    put(&own, "scenery/deeper.inc", "origin 1 0 0 endorigin");
    let other = compare(&seen, &view(&own, None), "1.0", &[]);
    assert_eq!(
        (other.same, other.count, keys(&other)),
        (false, 1, vec!["net.content.changed"])
    );
    // and then the version of the game says why
    let other = compare(&seen, &view(&own, None), "2.0", &[]);
    assert_eq!(keys(&other), ["net.content.version", "net.content.changed"]);

    // the scenery and the vehicle come from an add-on which isn't here
    game(&addon);
    let empty = folder.path().join("c");
    put(&empty, "scenery/other.scn", "");
    let seen = offered(&view(&empty, Some(&addon)), &label());
    let other = compare(&seen, &view(&empty, None), "1.0", &[]);
    assert_eq!(other.missing, ["A line", "try.scn", "pkp/x/x"]);
    assert_eq!(other.lines(crate::text::Language::Polish).len(), 4);
    // the same files put into the game by hand will do
    assert!(compare(&seen, &view(&host, None), "1.0", &[]).same);
    assert_eq!(scenery_of("$try.scn"), "try.scn");
}

/// The host has put another train into the scenery: the launcher writes a copy of it which nobody else has.
#[test]
fn a_changed_train_asks_for_the_scenery_it_was_put_into() {
    let folder = tempfile::tempdir().unwrap();
    let (host, own, overlay) = (
        folder.path().join("a"),
        folder.path().join("b"),
        folder.path().join("overlay"),
    );
    game(&host);
    game(&own);
    put(&host, "dynamic/pkp/y/y.fiz", "Param. M=50");
    put(&overlay, "scenery/$try.scn", &SCENERY.replace("pkp\\x", "pkp\\y"));
    let changed = Scenery {
        file: "$try.scn".to_owned(),
        ..Scenery::default()
    };
    let cars = [Car {
        folder: "pkp/y".to_owned(),
        model: "y".to_owned(),
        ..Car::default()
    }];
    let seen = |vfs: &Vfs| Seen {
        scenery: "try.scn".to_owned(),
        build: "0.1".to_owned(),
        content: offer(vfs, &changed, &cars, "1.0", &[]).unwrap(),
        players: Vec::new(),
        seconds: 0,
    };
    let content = seen(&view(&host, Some(&overlay)));

    // only the vehicle of the new train is asked for besides
    let other = compare(&content, &view(&own, None), "1.0", &[]);
    assert_eq!(other.missing, ["pkp/y/y"], "{other:?}");
    put(&own, "dynamic/pkp/y/y.fiz", "Param. M=50");
    assert!(compare(&content, &view(&own, None), "1.0", &[]).same);

    // the scenery itself still has to be the same
    put(&own, "scenery/common.scm", "node 1 0 t track normal endtrack");
    let other = compare(&content, &view(&own, None), "1.0", &[]);
    assert_eq!(keys(&other), ["net.content.changed"]);

    // a copy kept with a saved drive, whose scenery is gone here
    fs::remove_file(host.join("scenery/try.scn")).unwrap();
    let kept = seen(&view(&host, Some(&overlay)));
    assert!(kept.content.parts.iter().any(|part| *part.name == *"try.scn"));
}

#[test]
fn a_nasty_host_asks_for_files_it_may_not_name() {
    let folder = tempfile::tempdir().unwrap();
    game(folder.path());
    let vfs = view(folder.path(), None);
    for name in ["../x", "C:/x", "..\\..\\a", "", "a/../../b", "\u{202e}"] {
        let mut seen = offered(&vfs, &[]);
        let parts = seen.content.parts.iter().cloned();
        let parts = parts.map(|part| rsz_net::content::Part {
            name: rsz_net::bounded::Line::tidy(name),
            ..part
        });
        seen.content = Manifest {
            parts: rsz_net::bounded::List::first(parts.collect()),
        };
        assert!(!compare(&seen, &vfs, "1.0", &[]).same, "{name}");
    }
}

fn here() -> NetConfig {
    NetConfig {
        reach: Reach::Localhost,
        ..NetConfig::default()
    }
}

#[test]
fn looking_at_a_session_on_this_computer() {
    let folder = tempfile::tempdir().unwrap();
    game(folder.path());
    let vfs = view(folder.path(), None);
    let config = HostConfig {
        content: offered(&vfs, &[]).content,
        scenario: "$try.scn".to_owned(),
        password: Some("open".to_owned()),
        player: Some("Mia".to_owned()),
        ..HostConfig::default()
    };
    let host = Host::open(config, here()).unwrap();
    let link = host.invitation().link();
    let look = |password: Option<&str>, go_on: &mut dyn FnMut(bool) -> bool| {
        peek(
            read_invitation(&link).unwrap(),
            "Ann",
            password.map(str::to_owned),
            here(),
            go_on,
        )
    };
    let seen = look(Some("open"), &mut |_| true).unwrap();
    assert_eq!(seen.scenery, "try.scn");
    assert_eq!(seen.players, ["Mia"], "the host, and not who only looks");
    assert!(compare(&seen, &vfs, "1.0", &[]).same);
    let refused = look(Some("wrong"), &mut |_| true).unwrap_err().message;
    assert!(
        refused.key.starts_with("net.") && refused.pl != refused.en,
        "{refused:?}"
    );
    assert_eq!(
        look(Some("open"), &mut |_| false).unwrap_err().message.key,
        "error.cancelled"
    );
    assert!(read_invitation("ruszyna://nothing").is_err());
}

#[test]
fn the_invitation_of_a_game() {
    let folder = tempfile::tempdir().unwrap();
    let logs = UserDir::open(folder.path(), &[]).unwrap();
    let one = Announcement {
        process: 7,
        code: Some("SECRET".to_owned()),
        link: "ruszyna://x".to_owned(),
    };
    announce(&logs, &one).unwrap();
    assert_eq!(announcement(&logs, 8), None);
    assert_eq!(announcement(&logs, 7), Some(one.clone()));
    assert!(!format!("{one:?}").contains("SECRET"));
    withdraw(&logs);
    withdraw(&logs);
    assert_eq!(announcement(&logs, 7), None);
}

fn link(number: u8) -> String {
    let key = format!("{number:02x}").repeat(32);
    format!("ruszyna://join/{key}?at=192.0.2.{number}:7000")
}

#[test]
fn a_list_of_servers() {
    let folder = tempfile::tempdir().unwrap();
    let servers = Servers::open(UserDir::open(folder.path(), &[]).unwrap());
    let text = format!(
        "\u{feff}# ours\n{} The first\t\n\nnonsense here\n{}\n",
        link(1),
        link(2)
    );
    let (list, wrong) = read_list(&text);
    assert_eq!((list.len(), &wrong[..]), (2, &[4][..]));
    assert_eq!((list[0].name.as_str(), list[1].name.as_str()), ("The first", ""));
    assert_eq!(servers.add(&list).unwrap(), 2);
    let renamed = Server {
        name: "Second".to_owned(),
        invitation: link(2)
            .to_uppercase()
            .replace("RUSZYNA", "ruszyna")
            .replace("AT=", "at="),
    };
    assert_eq!(servers.add(&[renamed]).unwrap(), 0);
    assert_eq!(servers.list().unwrap().0[1].name, "Second");
    assert_eq!(
        read_list(&write_list(&servers.list().unwrap().0)).0,
        servers.list().unwrap().0
    );
    servers.remove(&link(1)).unwrap();
    assert_eq!(
        servers.remove(&link(1)).unwrap_err().message.key,
        "servers.unknown"
    );
    assert!(servers.add(&[Server::default()]).is_err());
    assert_eq!(servers.list().unwrap().0.len(), 1);
}

#[test]
fn a_list_from_a_file_and_from_an_address() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("list.txt");
    fs::write(&file, link(1)).unwrap();
    assert_eq!(fetch(file.to_str().unwrap()).unwrap(), link(1));
    fs::write(&file, vec![b'#'; (1 << 20) + 1]).unwrap();
    assert_eq!(
        fetch(file.to_str().unwrap()).unwrap_err().message.key,
        "servers.too_large"
    );
    assert_eq!(fetch("no such file").unwrap_err().message.key, "servers.no_list");

    // a server of one answer, on this computer
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/list.txt", listener.local_addr().unwrap());
    let served = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut asked = Vec::new();
        while !asked.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            asked.push(byte[0]);
        }
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\n# one")
            .unwrap();
        String::from_utf8(asked).unwrap().to_lowercase()
    });
    assert_eq!(fetch(&address).unwrap(), "# one");
    let asked = served.join().unwrap();
    assert!(asked.contains("user-agent: ruszyna\r\n"), "{asked}");
}

proptest! {
    #[test]
    fn any_list_is_read(text in "\\PC*", bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
        read_list(&text);
        read_list(&String::from_utf8_lossy(&bytes));
        read_list(&format!("ruszyna://join/{text}\n{text} {text}"));
    }
}

/// How long a host waits until its session can be opened, and a player at the door.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_content_of_real_sceneries() {
    let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let cache = UserDir::open(folder.path(), &[Path::new(&root)]).unwrap();
    let (layer, _) = rsz_vfs::open_cached(LayerSource::installation(&root), &cache).unwrap();
    let vfs = Vfs::new(vec![Arc::new(layer)]).unwrap();
    let library = Library::load(&vfs, &cache);
    let most = library
        .sceneries
        .iter()
        .max_by_key(|scenery| scenery.trains.len())
        .unwrap();
    for scenery in [library.scenery("td").unwrap(), most] {
        let start = std::time::Instant::now();
        let host = offer(&vfs, scenery, &[], "build", &[]).unwrap();
        let offered = start.elapsed();
        let start = std::time::Instant::now();
        let own = answer(&host, &vfs, "another", &[]);
        println!(
            "{} with {} trains: {} parts, offered in {:.0} ms, answered in {:.0} ms",
            scenery.file,
            scenery.trains.len(),
            host.parts.len(),
            offered.as_secs_f64() * 1000.0,
            start.elapsed().as_secs_f64() * 1000.0,
        );
        assert!(host == own && host.parts.len() > 2);
    }
}

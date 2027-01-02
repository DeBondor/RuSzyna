// SPDX-License-Identifier: MPL-2.0

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::json;

use super::*;

/// A small GitHub on this computer, which also counts what it is asked for.
pub(crate) struct Hub {
    address: String,
    answers: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Hub {
    pub fn open() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let hub = Self {
            address: format!("http://{}", listener.local_addr().unwrap()),
            answers: Arc::default(),
            asked: Arc::default(),
        };
        let (answers, asked) = (hub.answers.clone(), hub.asked.clone());
        // it ends with the program of the tests
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
                let first = lines.next().unwrap_or_default();
                let head: Vec<String> = lines.take_while(|line| !line.is_empty()).collect();
                assert!(
                    head.iter()
                        .any(|line| line.eq_ignore_ascii_case("user-agent: RuSzyna")),
                    "{head:?}"
                );
                let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
                let answer = answers.lock().unwrap().get(&path).cloned();
                asked.lock().unwrap().push(path.clone());
                let (status, more, body) = match (answer, path.strip_prefix("/files/")) {
                    // as GitHub, which keeps the files elsewhere
                    (None, Some(file)) => (
                        "302 Found",
                        format!("location: /elsewhere/{file}\r\n"),
                        Vec::new(),
                    ),
                    (Some(body), _) => ("200 OK", String::new(), body),
                    (None, None) => ("404 Not Found", String::new(), Vec::new()),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\n{more}content-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                let _ = (&stream)
                    .write_all(head.as_bytes())
                    .and_then(|()| (&stream).write_all(&body));
            }
        });
        hub
    }

    pub fn source(&self) -> ReleaseSource {
        ReleaseSource {
            list: format!("{}/list", self.address),
            files: format!("{}/files", self.address),
        }
    }

    /// Publishes these packages, in the place of all before.
    pub fn publish(&self, packages: &[(&str, &Path)]) {
        let mut answers = self.answers.lock().unwrap();
        answers.clear();
        let list: Vec<_> = packages
            .iter()
            .map(|(version, package)| {
                let (name, content) = (package_name(version), std::fs::read(package).unwrap());
                let listed = release(version, content.len() as u64, &sum(&content));
                answers.insert(format!("/elsewhere/v{version}/{name}"), content);
                listed
            })
            .collect();
        answers.insert("/list".to_owned(), serde_json::to_vec(&list).unwrap());
    }

    pub fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }

    /// Puts other bytes in the place of a package, as long as it was.
    pub fn spoil(&self) {
        let mut answers = self.answers.lock().unwrap();
        for (_, content) in answers.iter_mut().filter(|(path, _)| path.starts_with("/else")) {
            content[0] ^= 1;
        }
    }
}

fn sum(content: &[u8]) -> String {
    let counted = copy(&mut &*content, &mut io::sink(), 1 << 30, &mut |_| true);
    counted.unwrap().unwrap().1
}

/// A release as GitHub lists it.
fn release(version: &str, bytes: u64, sum: &str) -> serde_json::Value {
    json!({
        "tag_name": format!("v{version}"), "name": "x", "draft": false, "prerelease": true, "body": null,
        "assets": [
            {"name": format!("{}.sha256", package_name(version)), "size": 99, "digest": null},
            {"name": package_name(version), "size": bytes, "digest": format!("sha256:{sum}"), "state": "uploaded"},
        ],
    })
}

struct World {
    at: tempfile::TempDir,
    hub: Hub,
    updates: Updates,
}

impl World {
    fn new() -> Self {
        let (at, hub) = (tempfile::tempdir().unwrap(), Hub::open());
        let dir = UserDir::open(&at.path().join("updates"), &[]).unwrap();
        let updates = Updates::new(dir, hub.source());
        Self { at, hub, updates }
    }

    fn zip(&self, version: &str) -> PathBuf {
        crate::program::tests_zip(self.at.path(), version)
    }

    fn files(&self) -> Vec<String> {
        let all = crate::store::files_below(&self.at.path().join("updates"));
        all.into_iter()
            .filter(|name| name.ends_with(".zip") || name.ends_with(".tmp"))
            .collect()
    }

    fn fetch(&self, here: &str) -> Result<()> {
        self.updates.fetch(here, &mut |_, _, _| true)
    }
}

fn key<T: std::fmt::Debug>(result: Result<T>) -> String {
    result.unwrap_err().message.key
}

#[test]
fn only_plain_numbers_are_versions() {
    for (tag, version) in [("v0.2.0", "0.2.0"), ("v1.10", "1.10"), ("v1.2.3.4", "1.2.3.4")] {
        assert_eq!(number(tag), Some(version));
    }
    for tag in [
        "0.2.0",
        "v",
        "v1",
        "v1.",
        "v.1",
        "v1..2",
        "v1.2-rc1",
        "v1.2/../..",
        "v1.2.3.4.5",
        "v1.+2",
        "nightly",
        "v1.1234567890",
    ] {
        assert_eq!(number(tag), None, "{tag}");
    }
}

#[test]
fn the_newest_release_with_a_package_for_this_computer_is_taken() {
    let good = "a".repeat(64);
    let newest = |list: &serde_json::Value| {
        let found = super::newest(list.to_string().as_bytes()).unwrap();
        found.map(|release| release.version)
    };
    let mut draft = release("9.0.0", 5, &good);
    draft["draft"] = true.into();
    let mut other_system = release("8.0.0", 5, &good);
    other_system["assets"][1]["name"] = "ruszyna-8.0.0-amiga-m68k.zip".into();
    let mut without_sum = release("7.0.0", 5, &good);
    without_sum["assets"][1]["digest"] = json!(null);
    let list = json!([
        draft,
        other_system,
        without_sum,
        release("6.0.0", 5, "no sum"),
        release("5.0.0", 0, &good),
        release("4.0.0", MOST_BYTES + 1, &good),
        release("0.9.0", 5, &good),
        // numbers, not letters; and not the order of the list
        release("0.10.0", 5, &good),
        release("0.2.0", 5, &good),
    ]);
    assert_eq!(newest(&list).as_deref(), Some("0.10.0"));
    assert_eq!(newest(&json!([])), None);
    for wrong in ["", "{}", "[1]", "<html>"] {
        assert!(super::newest(wrong.as_bytes()).is_err(), "{wrong:?}");
    }
}

#[test]
fn a_newer_version_is_found_and_fetched() {
    let world = World::new();
    let zip = world.zip("0.2.0");
    world
        .hub
        .publish(&[("0.1.0", &world.zip("0.1.0")), ("0.2.0", &zip)]);
    let updates = &world.updates;
    assert_eq!(updates.offer("0.1.0"), (None, None));
    assert_eq!(key(world.fetch("0.1.0")), "updates.none");

    updates.look(false, 10_000).unwrap();
    let (checked, offer) = updates.offer("0.1.0");
    let offer = offer.unwrap();
    assert_eq!(
        (checked, offer.version.as_str(), offer.ready),
        (Some(10_000), "0.2.0", false)
    );
    assert_eq!(offer.bytes, zip.metadata().unwrap().len());
    assert!(offer.page.ends_with("/releases/tag/v0.2.0"), "{}", offer.page);
    // whoever has it or a newer one is offered nothing
    for here in ["0.2.0", "0.3", "0.10.0"] {
        assert_eq!(updates.offer(here).1, None, "{here}");
        assert_eq!(key(world.fetch(here)), "updates.none");
        assert_eq!(key(updates.package(here)), "updates.none");
    }
    // not asked again so soon, unless the player wants it; a clock which was set back is no reason to wait
    assert_eq!(world.hub.asked(), 1);
    updates.look(false, 10_000 + FRESH - 1).unwrap();
    assert_eq!(world.hub.asked(), 1);
    updates.look(true, 10_001).unwrap();
    updates.look(false, 10_001 + FRESH).unwrap();
    updates.look(false, 5).unwrap();
    assert_eq!(world.hub.asked(), 4);

    assert_eq!(key(updates.package("0.1.0")), "updates.none");
    let mut told = Vec::new();
    let fetched = updates.fetch("0.1.0", &mut |done, total, _| {
        told.push((done, total));
        true
    });
    fetched.unwrap();
    assert_eq!(
        (told[0], *told.last().unwrap()),
        ((0, offer.bytes), (offer.bytes, offer.bytes))
    );
    assert!(updates.offer("0.1.0").1.unwrap().ready);
    let package = updates.package("0.1.0").unwrap();
    assert_eq!(std::fs::read(&package).unwrap(), std::fs::read(&zip).unwrap());
    // it isn't fetched twice
    let asked = world.hub.asked();
    world.fetch("0.1.0").unwrap();
    assert_eq!(world.hub.asked(), asked);

    // spoilt on the disk it isn't put in
    let mut content = std::fs::read(&package).unwrap();
    content[0] ^= 1;
    std::fs::write(&package, content).unwrap();
    assert_eq!(key(updates.package("0.1.0")), "updates.damaged");
    assert!(!package.exists());
}

#[test]
fn what_is_not_the_package_is_not_kept() {
    let world = World::new();
    world.hub.publish(&[("0.2.0", &world.zip("0.2.0"))]);
    world.updates.look(true, 1).unwrap();
    world.hub.spoil();
    assert_eq!(key(world.fetch("0.1.0")), "updates.damaged");
    assert_eq!(world.files(), [""; 0]);
    // stopped by the player
    world.hub.publish(&[("0.2.0", &world.zip("0.2.0"))]);
    let stopped = world.updates.fetch("0.1.0", &mut |done, _, _| done == 0);
    assert_eq!(key(stopped), "error.cancelled");
    assert_eq!(world.files(), [""; 0]);
    // whole, but of another version than its release: it would be offered for ever
    world.hub.publish(&[("0.3.0", &world.zip("0.2.0"))]);
    world.updates.look(true, 1).unwrap();
    assert_eq!(key(world.fetch("0.1.0")), "updates.damaged");
    // no package at all
    let text = world.at.path().join("x.txt");
    std::fs::write(&text, "x").unwrap();
    world.hub.publish(&[("0.4.0", &text)]);
    world.updates.look(true, 1).unwrap();
    assert_eq!(key(world.fetch("0.1.0")), "program.not_a_package");
    assert_eq!(world.files(), [""; 0]);
    // gone from there
    world.hub.publish(&[]);
    assert_eq!(key(world.fetch("0.1.0")), "updates.not_fetched");
}

#[test]
fn what_was_known_stays_when_nobody_answers() {
    let world = World::new();
    world.hub.publish(&[("0.2.0", &world.zip("0.2.0"))]);
    world.updates.look(true, 7).unwrap();
    world.hub.answers.lock().unwrap().clear();
    assert_eq!(key(world.updates.look(true, 8)), "updates.no_answer");
    let (checked, offer) = world.updates.offer("0.1.0");
    assert_eq!((checked, offer.unwrap().version), (Some(7), "0.2.0".to_owned()));
    // a damaged note is as good as none
    std::fs::write(world.at.path().join("updates").join(FILE), "{").unwrap();
    assert_eq!(world.updates.offer("0.1.0"), (None, None));
}

#[test]
fn only_one_fetches_and_nothing_old_is_left() {
    let world = World::new();
    world.hub.publish(&[("0.2.0", &world.zip("0.2.0"))]);
    world.updates.look(true, 1).unwrap();
    let other = claim(&world.updates.dir, LOCK).unwrap().unwrap();
    assert_eq!(key(world.fetch("0.1.0")), "updates.busy");
    let part = world.at.path().join("updates/ruszyna-0.1.5.zip.0.tmp");
    std::fs::write(&part, "x").unwrap();
    assert_eq!(world.updates.take_installed("0.1.0"), None);
    assert!(part.exists(), "the other one is at it");
    drop(other);
    world.fetch("0.1.0").unwrap();
    assert_eq!(world.files(), [package_name("0.2.0")]);

    // it waits until it was put in, and then it goes
    assert_eq!(world.updates.take_installed("0.1.0"), None);
    assert_eq!(world.files().len(), 1);
    world.updates.was_installed("0.2.0").unwrap();
    assert_eq!(world.updates.take_installed("0.2.0").as_deref(), Some("0.2.0"));
    assert_eq!(world.files(), [""; 0]);
    assert_eq!(world.updates.take_installed("0.2.0"), None, "it is told once");
}

#[test]
fn github_is_asked_over_https_only() {
    let usual = ReleaseSource::default();
    for address in [&usual.list, &usual.files] {
        assert!(address.starts_with("https://") && address.contains("/DeBondor/RuSzyna/releases"));
    }
}

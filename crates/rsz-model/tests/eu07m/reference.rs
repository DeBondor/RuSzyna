// SPDX-License-Identifier: MPL-2.0
//! This crate against the code of MaSzyna itself: each reads what the other wrote. `RSZ_MODEL_REFERENCE` names the program
//! `tests/cpp/build.sh` builds; the files go to the folder `work` beside it.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::Command;

use super::*;

struct Reference {
    program: PathBuf,
    work: PathBuf,
}

impl Reference {
    fn new(test: &str) -> Option<Self> {
        let program = PathBuf::from(std::env::var_os("RSZ_MODEL_REFERENCE")?);
        let work = program.with_file_name("work").join(test);
        std::fs::create_dir_all(&work).unwrap();
        Some(Self { program, work })
    }

    fn put(&self, name: &str, bytes: &[u8]) -> String {
        let path = self.path(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn path(&self, name: &str) -> String {
        self.work.join(name).to_str().unwrap().replace('\\', "/")
    }

    fn get(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.path(name)).unwrap()
    }

    fn run(&self, words: &[&str]) -> String {
        let output = Command::new(&self.program).args(words).output().unwrap();
        let faults = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{words:?}: {faults}");
        String::from_utf8(output.stdout).unwrap()
    }
}

/// All the models of the tests, with what each of them has: wide indices, wide weights and user data too.
fn examples() -> Vec<Contents> {
    let mut wide = grid().0;
    wide.indices32 = wide.indices16.drain(..).map(u32::from).collect();
    for primitive in &mut wide.primitives {
        primitive.flags |= primitive_flag::INDEX32;
    }
    let mut wide_bones = tube().0;
    let weights = wide_bones.weights.drain(..).map(|weight| WideWeightRecord {
        joints: weight.joints.map(u16::from),
        weights: weight.weights.map(|weight| u16::from(weight) * 257),
    });
    wide_bones.wide_weights = weights.collect();
    let positions = wide_bones.positions.iter();
    wide_bones.user_data = positions.map(|[x, y, z]| [*x, *y, *z, 1.0]).collect();
    let unknown = UnknownSection {
        id: FourCc(*b"XTRA"),
        data: (0..200).collect(),
    };
    let mut later = sample().0;
    later.unknown.push(unknown);
    let mut all = vec![sample().0, merged().0, grid().0, tube().0];
    all.extend([tube_with_all().0, tube_with_tracks().0, wide, wide_bones, later]);
    all
}

#[test]
#[ignore = "needs the program tests/cpp builds, in RSZ_MODEL_REFERENCE"]
fn each_side_reads_what_the_other_wrote() {
    let Some(reference) = Reference::new("rewrite") else {
        return;
    };
    let mut files = 0;
    for (number, contents) in examples().iter().enumerate() {
        for (way, packing) in all_packings().enumerate() {
            let name = format!("{number}-{way}");
            let file = reference.put(&name, &write(contents, packing));
            reference.run(&["rewrite", &file, &file]);
            for way in 0..4 {
                let theirs = reference.get(&format!("{name}.{way}"));
                let read =
                    Contents::read(&theirs, &tools()).unwrap_or_else(|fault| panic!("{name}.{way}: {fault}"));
                assert_same(&read, contents);
                files += 1;
            }
        }
    }
    println!(
        "{} files of ours read by MaSzyna, {files} of its files read by us",
        files / 4
    );
}

#[test]
#[ignore = "needs the program tests/cpp builds, in RSZ_MODEL_REFERENCE"]
fn each_side_reads_the_store_of_the_other() {
    let Some(reference) = Reference::new("share") else {
        return;
    };
    let mut blocks = 0;
    for (number, contents) in examples().iter().enumerate() {
        let name = |what: &str| format!("{number}-{what}");
        let whole = reference.put(&name("whole"), &write(contents, PLAIN));
        let theirs = [name("theirs"), name("theirs.ng3p")];
        reference.run(&[
            "share",
            &whole,
            &reference.path(&theirs[0]),
            &reference.path(&theirs[1]),
        ]);
        let store = Store::open(rsz_text::FileBytes::new(reference.get(&theirs[1]))).unwrap();
        let options = ReadOptions {
            blocks: Some(&store),
            ..tools()
        };
        let read = Contents::read(&reference.get(&theirs[0]), &options).unwrap();
        assert_same(
            &Contents {
                references: Vec::new(),
                ..read.clone()
            },
            contents,
        );
        blocks += read.references.len();

        let primitives: Vec<u32> = read
            .references
            .iter()
            .map(|reference| reference.primitive)
            .collect();
        let mut ours = contents.clone();
        let store = write_store(&refer(&mut ours, &primitives));
        assert_eq!(ours.references, read.references, "the names of the blocks");
        let store = reference.put(&name("ours.ng3p"), &store);
        let model = reference.put(&name("ours"), &write(&ours, all_packings().nth(3).unwrap()));
        reference.run(&["rewrite", &model, &model, &store]);
        // it writes the references and leaves out their geometry again
        let store = Store::open(rsz_text::FileBytes::new(reference.get(&name("ours.ng3p")))).unwrap();
        let options = ReadOptions {
            blocks: Some(&store),
            ..tools()
        };
        for way in 0..4 {
            let read = Contents::read(&reference.get(&name(&format!("ours.{way}"))), &options).unwrap();
            assert_same(&read, &ours);
        }
    }
    println!("{blocks} blocks in the stores of both");
    assert!(blocks > 0);
}

#[test]
#[ignore = "needs the program tests/cpp builds, in RSZ_MODEL_REFERENCE"]
fn damaged_files_are_judged_alike() {
    let Some(reference) = Reference::new("judge") else {
        return;
    };
    let mut random = rsz_core::Rng::named(7, "damage");
    let mut pick = |count: usize| (random.next_u64() % count as u64) as usize;
    let files: Vec<Vec<u8>> = examples()
        .iter()
        .flat_map(|contents| all_packings().map(|packing| write(contents, packing)))
        .collect();
    let mut list = String::new();
    let mut ours = Vec::new();
    for number in 0..4000 {
        let mut file = files[pick(files.len())].clone();
        // near the front, where the head and the list of the sections are, as often as anywhere
        let reach = if pick(2) == 0 {
            file.len().min(1200)
        } else {
            file.len()
        };
        for _ in 0..=pick(2) {
            let value = [pick(256) as i32, -1, pick(1 << 31) as i32][pick(3)];
            match pick(2) {
                0 => put(&mut file, pick(reach / 4) * 4, value),
                _ => file[pick(reach)] = value as u8,
            }
        }
        if pick(30) == 0 {
            file.truncate(pick(file.len()));
        }
        let options = ReadOptions {
            keep_unknown: true,
            ..ReadOptions::default()
        };
        let judged = Contents::read(&file, &options);
        ours.push(judged.map(drop).map_err(|fault| fault.to_string()));
        writeln!(list, "{}", reference.put(&number.to_string(), &file)).unwrap();
    }
    let list = reference.put("list", list.as_bytes());
    let theirs = reference.run(&["judge", &list]);
    let theirs: Vec<&str> = theirs.lines().collect();
    assert_eq!(theirs.len(), ours.len());
    let mut different = 0;
    for (number, (ours, theirs)) in ours.iter().zip(&theirs).enumerate() {
        if ours.is_ok() != (*theirs == "ok") {
            different += 1;
            println!("{number}: ours {ours:?}, theirs {theirs}");
        }
    }
    let good = ours.iter().filter(|ours| ours.is_ok()).count();
    println!(
        "{} damaged files: {good} can still be read, {different} judged differently",
        ours.len()
    );
    assert_eq!(different, 0);
}

#[test]
#[ignore = "needs the program tests/cpp builds, in RSZ_MODEL_REFERENCE"]
fn clips_and_skins_move_alike() {
    let Some(reference) = Reference::new("move") else {
        return;
    };
    let (mut worst, mut compared) = (0.0_f32, 0);
    for (name, contents) in [("all", tube_with_all().0), ("tracks", tube_with_tracks().0)] {
        let file = reference.put(name, &write(&contents, PLAIN));
        let rigged = rigged(&contents);
        let Rigged { model, rig, .. } = &rigged;
        for clip in 0..rig.clips.len() {
            for step in 0..24 {
                let time = f64::from(step) * 0.173;
                let output = format!("{name}.{clip}.{step}");
                let path = reference.path(&output);
                reference.run(&["move", &file, &clip.to_string(), &time.to_string(), &path]);
                let theirs = reference.get(&output);
                let theirs: Vec<f32> = theirs
                    .as_chunks()
                    .0
                    .iter()
                    .map(|bytes| f32::from_le_bytes(*bytes))
                    .collect();
                let mut pose = Pose::new(model);
                let clip = &rig.clips[clip];
                clip.apply(clip.time(time), 1.0, None, &mut pose, rig.rest());
                let transforms = model.pose(&Default::default(), |id| pose.motion(id));
                let mut ours = Vec::new();
                for (mesh, skin) in &rig.skins {
                    let palette = rig.skeletons[skin.skeleton].palette(*mesh, &transforms);
                    let vertices = model[*mesh].geometry().unwrap().vertices();
                    for vertex in skin_vertices(vertices, &skin.weights, &palette) {
                        ours.extend(vertex.position.to_array());
                        ours.extend(vertex.normal.to_array());
                        ours.extend(vertex.tangent.to_array());
                    }
                }
                assert_eq!(ours.len(), theirs.len());
                compared += ours.len();
                for (ours, theirs) in ours.iter().zip(&theirs) {
                    worst = worst.max((ours - theirs).abs());
                }
            }
        }
    }
    println!("{compared} numbers compared, the largest difference is {worst:e}");
    assert!(compared > 0 && worst < 1e-5, "{worst}");
}

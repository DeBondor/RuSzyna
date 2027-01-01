// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_catenary_scene_characterisation.cpp
//! The brackets and portals of a scenery put together of parts.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use rsz_core::glam::{DMat4, DVec3};
use rsz_text::MemoryFiles;

use super::scene::{build_from, whole_line};
use crate::catenary::fitted::{Asked, Fitted, Marks, ScenePart};
use crate::catenary::{Carrier, Catenary, Detail, Weather, WireShape};

/// What of a line isn't of its models yet, or not in these tests: earthings, arresters, disconnectors, low-voltage limiters, insulators in
/// the wires, what holds a chain in its middle, the cords between chains and the clamps of stitch ropes.
const LEFT: [&str; 43] = [
    "0301",
    "4420-01",
    "4430-01",
    "4520-05",
    "4520-06",
    "4520-08",
    "4570-01",
    "4590-01",
    "4720-01",
    "4910",
    "4950",
    "5120-01",
    "5180-07",
    "5440-07",
    "5570-01",
    "5630-08",
    "6120-02",
    "6120-07",
    "6120-08",
    "6130",
    "6131",
    "6132",
    "6160-08",
    "6301-01",
    "6311-01",
    "6410-05",
    "6601-01",
    "6605-01",
    "6840-01",
    "7150-01",
    "7210-01",
    "7230-01",
    "7420",
    "7430",
    "7500-02",
    "c200-59",
    "c210-59",
    "lpn-vp-o-n-01",
    "lpn-vp-p-n-01",
    "lpn-vp-p-wo-01",
    "5400",
    "5590",
    "5560",
];

const TABLES: [&str; 2] = ["traction_cantilevers.txt", "traction_supports.txt"];

fn with_stock(files: &MemoryFiles, temperature: f64, marks: Marks) -> Catenary {
    let (mut line, diagnostics) = build_from(files, temperature);
    for told in diagnostics.list() {
        println!("{told}");
    }
    line.set_marks(marks);
    line
}

/// All of a line: the brackets and the portals.
fn all_parts(line: &Catenary, temperature: f64) -> (Vec<ScenePart>, Vec<usize>) {
    let shape = WireShape::new(line, &Weather::default());
    let asked = Asked {
        temperature,
        shape: &shape,
        origin: DVec3::ZERO,
        detail: Detail::Near,
    };
    let (mut parts, mut failed) = (Vec::new(), Vec::new());
    for index in 0..line.suspensions.len() {
        for (index, fitted) in line.fitted(index, &asked) {
            match fitted {
                Some(fitted) => parts.extend(fitted.parts),
                None => failed.push(index),
            }
        }
    }
    let portals = (0..line.gantries.len()).filter_map(|index| line.fitted_gantry(index));
    parts.extend(portals.flat_map(|portal| portal.parts));
    let carriers = line.poles().carriers;
    for index in 0..line.anchors.len() {
        let puts = carriers.contains(&Carrier::Anchor(index));
        parts.extend(
            line.fitted_anchor(index, &asked, puts)
                .into_iter()
                .flat_map(|fitted| fitted.parts),
        );
    }
    (parts, failed)
}

/// The angles about X, Y and Z and the scale, as an entry of the original has them.
fn angles(at: &DMat4) -> [f64; 6] {
    let scale = [at.x_axis, at.y_axis, at.z_axis].map(|axis| axis.truncate().length());
    let [x, y, z] = [0, 1, 2].map(|axis| at.col(axis).truncate() / scale[axis]);
    let pitch = -z.y.clamp(-1.0, 1.0).asin();
    let (yaw, roll) = if pitch.cos().abs() > 1e-6 {
        (z.x.atan2(z.z), x.y.atan2(y.y))
    } else {
        ((-x.z).atan2(x.x), 0.0)
    };
    let [x, y, z] = [pitch, yaw, roll].map(f64::to_degrees);
    [x, y, z, scale[0], scale[1], scale[2]]
}

type Sums = BTreeMap<String, (usize, [f64; 6])>;

/// How many models of a kind there are in the first stage of a file of the original, with the sums of their angles and scales.
fn recorded(text: &str) -> Sums {
    let mut sums = Sums::new();
    for line in text.lines().skip(1).take_while(|line| !line.starts_with("====")) {
        let Some((kind, numbers)) = line.split_once(" :: ") else {
            continue;
        };
        let Some(rest) = kind.strip_prefix("node # # none model # # # # ") else {
            continue;
        };
        let mut words = rest.split(' ');
        let model = format!(
            "{} {}",
            words.next().unwrap().trim_end_matches(".t3d"),
            words.next().unwrap()
        );
        let numbers: Vec<f64> = numbers.split(' ').map(|word| word.parse().unwrap()).collect();
        let count = numbers[0] as usize;
        let mut values = [0.0; 6];
        values[3..].fill(count as f64);
        let scaled = kind.contains(" scale ");
        let found = &numbers[7..];
        values[..3].copy_from_slice(&found[..3]);
        if scaled {
            values[3..].copy_from_slice(&found[3..6]);
        }
        let sum = sums.entry(model).or_default();
        sum.0 += count;
        sum.1
            .iter_mut()
            .zip(values)
            .for_each(|(sum, value)| *sum += value);
    }
    sums
}

fn summed(parts: &[ScenePart]) -> Sums {
    let mut sums = Sums::new();
    for part in parts {
        let plain = |name: &str| name.replace("siec_trakcyjna/", "");
        let skin = if part.skin.is_empty() {
            "none".to_owned()
        } else {
            plain(&part.skin)
        };
        let sum = sums.entry(format!("{} {skin}", plain(&part.model))).or_default();
        sum.0 += 1;
        sum.1
            .iter_mut()
            .zip(angles(&part.at))
            .for_each(|(sum, value)| *sum += value);
    }
    sums
}

/// The sceneries the original is tested with, beside what it made of them.
#[test]
#[ignore = "needs the sources of the original"]
fn parts_are_those_of_the_original() {
    let folder =
        PathBuf::from(std::env::var_os("RSZ_CPP_DIR").unwrap()).join("tests/unit/data/catenary_scene");
    let mut different = 0;
    for name in [
        "gantries",
        "mistakes",
        "mixed-1-bare",
        "mixed-2-bare",
        "mixed-3-bare-nodes",
    ] {
        let mut files = MemoryFiles::default();
        for file in std::fs::read_dir(folder.join("catalogue")).unwrap() {
            let path = file.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            files.insert(&format!("data/{name}"), std::fs::read(&path).unwrap());
        }
        files.insert(
            "scenery/net.txt",
            std::fs::read(folder.join(format!("scenes/{name}.txt"))).unwrap(),
        );
        let line = with_stock(&files, 10.0, Marks::new());
        let (parts, failed) = all_parts(&line, 10.0);
        println!("== {name}: {} parts, not put together: {failed:?}", parts.len());
        let theirs = recorded(&std::fs::read_to_string(folder.join(format!("expected/{name}.txt"))).unwrap());
        let ours = summed(&parts);
        let keys: std::collections::BTreeSet<_> = ours.keys().chain(theirs.keys()).collect();
        for key in keys {
            let (a, b) = (
                ours.get(key).copied().unwrap_or_default(),
                theirs.get(key).copied().unwrap_or_default(),
            );
            let same = |index: usize| {
                let away = a.1[index] - b.1[index];
                let away = if index < 3 {
                    away - 360.0 * (away / 360.0).round()
                } else {
                    away
                };
                away.abs() < 0.003 * a.0 as f64 + 0.002
            };
            if a.0 == b.0 && (0..6).all(same) {
                continue;
            }
            let name = key.split(' ').next().unwrap().rsplit('/').next().unwrap();
            let is_left = LEFT.iter().any(|left| name.starts_with(left)) && a.0 < b.0;
            different += usize::from(!is_left);
            let show = |sum: (usize, [f64; 6])| format!("{} {:.2?}", sum.0, sum.1);
            println!("  {key}: {} | {}", show(a), show(b));
        }
    }
    assert_eq!(different, 0, "kinds of parts differ");
}

/// A whole scenery: how long it takes and what can't be put together.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_scenery_of_an_installation_is_put_together() {
    let root = PathBuf::from(std::env::var_os("RSZ_MASZYNA_DIR").unwrap());
    let mut files = MemoryFiles::default();
    for file in std::fs::read_dir(root.join("data")).unwrap() {
        let path = file.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with("traction_") {
            files.insert(&format!("data/{name}"), std::fs::read(&path).unwrap());
        }
    }
    let scenery = Path::new("scenery/tomaszewo/7b_trakcja_new.scm");
    files.insert("scenery/net.txt", std::fs::read(root.join(scenery)).unwrap());
    let line = with_stock(&files, 15.0, Marks::new());
    for detail in [Detail::Near, Detail::Middle] {
        let shape = WireShape::new(&line, &Weather::default());
        let started = Instant::now();
        let asked = Asked {
            temperature: 15.0,
            shape: &shape,
            origin: DVec3::ZERO,
            detail,
        };
        let (mut parts, mut failed, mut corners) = (0, BTreeMap::new(), 0);
        for index in 0..line.suspensions.len() {
            for (index, fitted) in line.fitted(index, &asked) {
                let entry = &line.suspensions[index].entry;
                let Some(fitted) = fitted else {
                    let pole = entry.pole.as_ref().map_or("", |pole| &pole.kind);
                    *failed
                        .entry((entry.card, entry.execution, pole.to_owned()))
                        .or_insert(0) += 1;
                    continue;
                };
                parts += fitted.parts.len();
                corners += fitted
                    .shapes
                    .iter()
                    .map(|shape| shape.indices.len() / 3)
                    .sum::<usize>();
            }
        }
        let portals = (0..line.gantries.len())
            .filter_map(|index| line.fitted_gantry(index))
            .count();
        println!(
            "{detail:?}: {} suspensions, {parts} parts, {corners} triangles of cords, {portals} of {} portals, {:?}; not put together: {failed:?}",
            line.suspensions.len(),
            line.gantries.len(),
            started.elapsed()
        );
        assert!(failed.is_empty());
        let started = Instant::now();
        let carriers = line.poles().carriers;
        let (mut parts, mut left) = (0, Vec::new());
        for index in 0..line.anchors.len() {
            match line.fitted_anchor(index, &asked, carriers.contains(&Carrier::Anchor(index))) {
                Some(fitted) => parts += fitted.parts.len(),
                None => left.push(&line.anchors[index].entry.head.name),
            }
        }
        println!(
            "{} anchors, {parts} parts, {:?}; left: {left:?}",
            line.anchors.len(),
            started.elapsed()
        );
        assert!(left.is_empty());
    }
    for part in TABLES {
        assert!(root.join("data").join(part).exists());
    }
}

/// A catalogue with what two brackets, a pole and a device need, made up.
fn small(text: &str, temperature: f64) -> Catenary {
    const PARTS: &str = "models net/
        part bar kind strut length 3 endpart
        part eye kind hinge endpart
        part 6201-01 kind arms point holder 1.4 0 endpart
        part 6207-12 kind arms point holder 1.4 0 endpart
        part 6217-12 kind arms point holder 1.4 0 endpart
        assembly a line l strut_mount dir -1 0 place strut l@0 l -y place strut_hinge l@0 l -y endassembly
        scheme 1124 1 assembly a role strut bar role strut_hinge eye endscheme
        scheme 1113 1 assembly a role strut bar role strut_hinge eye role arms 6201-01 endscheme
        mount M axis 0.05 0 endmount
        pole 1611-12 model net/post top 8 length 8 depth 0.2 0.4 mount_max 7.5 strut M stay M endpole";
    let mut files = MemoryFiles::default();
    files.insert("scenery/net.txt", text);
    files.insert("data/traction_cantilevers.txt", PARTS);
    files.insert(
        "data/traction_tensioners.txt",
        super::devices::DEVICES.split_once("====\n").unwrap().0,
    );
    build_from(&files, temperature).0
}

fn anchor_of(line: &Catenary, index: usize, temperature: f64, detail: Detail) -> Option<Fitted> {
    let shape = WireShape::new(line, &Weather::default());
    line.fitted_anchor(
        index,
        &Asked {
            temperature,
            shape: &shape,
            origin: DVec3::ZERO,
            detail,
        },
        true,
    )
}

/// The heights of the weights of a device, lowest first.
fn weights(fitted: &Fitted) -> Vec<f64> {
    let weights = fitted.parts.iter().filter(|part| part.model.contains("632"));
    let mut heights: Vec<f64> = weights.map(|part| part.at.w_axis.y).collect();
    heights.sort_by(f64::total_cmp);
    heights
}

/// The arms 6207 and 6208 hold two contact wires 10 cm apart, whether the card or the entry names them.
#[test]
fn some_arms_hold_the_wires_wider_apart() {
    let wide = |own: &str, kind: &str| {
        let text = whole_line(5)
            .replacen("scheme 1113 1", &format!("scheme 1113 1 {own}"), 1)
            .replace("YC120-2C", kind);
        let line = small(&text, 10.0);
        let ends = |span: usize| line.spans[span].traction.ends.map(|end| end.spread);
        (ends(1), ends(2))
    };
    assert_eq!(wide("", "YC120-2C"), ([0.0, 0.0], [0.0, 0.0]));
    // the span 1 goes from s0 to s1
    assert_eq!(
        wide("override arms 6207-12", "YC120-2C"),
        ([0.0, 0.10], [0.10, 0.0])
    );
    assert_eq!(wide("override arms 6217-12", "YC120-2C").0, [0.0, 0.0]);
    assert_eq!(
        wide("override arms 6207-12", "C95-C").0,
        [0.0, 0.0],
        "a single wire"
    );
}

#[test]
fn wires_end_at_the_clamps_of_their_device() {
    let line = small(&whole_line(5), 10.0);
    assert!(line.stock().is_some());
    for (anchor, span, end) in [(0, 0, 0), (1, line.spans.len() - 1, 1)] {
        let fitted = anchor_of(&line, anchor, 10.0, Detail::Near).unwrap();
        assert!(fitted.pole && !weights(&fitted).is_empty());
        let device = line.anchors[anchor].device.unwrap();
        let wire = &line.spans[span].traction;
        // the wires are in whole millimetres, as the original writes them
        assert!(wire.contact[end].distance(device.ends.contact) < 1e-3);
        assert!(wire.messenger[end].distance(device.ends.messenger) < 1e-3);
        // the wires go from the face of the pole to the line
        assert!(
            device.ends.contact.z.abs() > 0.0 && (device.ends.contact - device.foot).dot(device.toward) > 0.3
        );
    }
    assert!(anchor_of(&line, 0, 10.0, Detail::Far).is_none());
}

#[test]
fn the_heat_lets_the_weights_down_and_turns_the_brackets() {
    let line = small(&whole_line(5), 10.0);
    let [cold, warm] =
        [0.0, 20.0].map(|degrees| weights(&anchor_of(&line, 0, degrees, Detail::Near).unwrap())[0]);
    assert!(cold - warm > 0.02, "{cold} {warm}");
    let shape = WireShape::new(&line, &Weather::default());
    let bracket = |index: usize, temperature: f64| {
        let asked = Asked {
            temperature,
            shape: &shape,
            origin: DVec3::ZERO,
            detail: Detail::Near,
        };
        let fitted = line
            .fitted(index, &asked)
            .swap_remove(0)
            .1
            .expect("it can be put together");
        fitted
            .parts
            .iter()
            .find(|part| part.model.ends_with("bar"))
            .unwrap()
            .at
    };
    // the one which is held in the middle stays
    assert!(bracket(2, 0.0).abs_diff_eq(bracket(2, 30.0), 1e-9));
    assert!(!bracket(0, 0.0).abs_diff_eq(bracket(0, 30.0), 1e-5));
}

#[test]
fn a_line_taken_down_leaves_its_devices_as_they_fell() {
    let taken = |chain: &str, anchor: &str| {
        let text = whole_line(5).replace("power pt", &format!("power pt dismantled {chain}"));
        small(&text.replace("endanchor", &format!("{anchor} endanchor")), 10.0)
    };
    let of = |line: &Catenary| anchor_of(line, 0, 10.0, Detail::Near).unwrap();
    let whole = of(&taken("intact", ""));
    // cut, the weights slide down their guide, or lie about the pole
    let slid = weights(&of(&taken("wires", "dismantled cut")));
    let lying = weights(&of(&taken(
        "wires",
        "dismantled cut dismantled_weights scattered ground -0.5",
    )));
    assert_eq!(
        (slid.len(), lying.len()),
        (weights(&whole).len(), weights(&whole).len())
    );
    assert!(
        slid[0] < weights(&whole)[0] && lying.iter().all(|height| (*height + 0.48).abs() < 0.06),
        "{lying:?}"
    );
    let sold = of(&taken("wires", "dismantled cut dismantled_weights scrapped"));
    let bolted = |part: &&ScenePart| ["504", "post"].iter().any(|name| part.model.contains(name));
    assert_eq!(weights(&sold).len(), slid.len());
    assert_eq!(
        sold.parts.iter().filter(bolted).count(),
        sold.parts.len() - slid.len()
    );
    // without its weights it is a rope and what is bolted to the pole
    let looted = of(&taken("looted", ""));
    assert!(weights(&looted).is_empty() && looted.parts.len() > 1 && looted.parts.len() < 10);
    // the pole of the anchor itself goes with the rest where only poles stand
    assert!(of(&taken("poles", "")).parts.is_empty());
}

/// A player can do without the models of the parts: all is drawn as plain shapes then, and the wires stay where they were.
#[test]
fn without_the_parts_all_is_drawn_as_plain_shapes() {
    let mut line = small(&whole_line(5), 10.0);
    let shape = WireShape::new(&line, &Weather::default());
    let asked = Asked {
        temperature: 10.0,
        shape: &shape,
        origin: DVec3::ZERO,
        detail: Detail::Near,
    };
    let (parts, left) = all_parts(&line, 10.0);
    assert!(!parts.is_empty() && left.is_empty() && line.turns(0));
    let spans: Vec<_> = line.spans.iter().map(|span| span.traction.clone()).collect();

    line.shows_parts = false;
    for index in 0..line.suspensions.len() {
        // each has its own bracket, also where a pole carries some
        assert_eq!(line.fitted(index, &asked), [(index, None)]);
        assert!(!line.bracket(index, DVec3::ZERO, Detail::Near).is_empty());
        assert!(!line.turns(index), "what has no parts needn't be made again");
    }
    for index in 0..line.anchors.len() {
        assert_eq!(line.fitted_anchor(index, &asked, true), None);
        assert!(!line.device_shape(index, DVec3::ZERO, Detail::Near).is_empty());
    }
    assert!((0..line.gantries.len()).all(|index| line.fitted_gantry(index).is_none()));
    assert!(line.stock().is_some(), "the wires still end at the clamps");
    assert!(line.spans.iter().map(|span| &span.traction).eq(&spans));
}

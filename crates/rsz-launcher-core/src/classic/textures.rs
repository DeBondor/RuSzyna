// SPDX-License-Identifier: MPL-2.0
//! One `textures.txt` made of those of the game and of several add-ons, as a text for the original, which reads one per folder.
//!
//! Everything the lower file has stays where it is. A line of a higher one takes the place of the line about the same skin
//! of the same vehicle, or stands behind the lines with the same `!` header, whose kind of vehicle it needs.

use std::collections::{HashMap, HashSet};

use rsz_text::{decode, encode_1250};

/// A line, and the header it stands under: its number, 0 for none.
struct Line {
    header: usize,
    text: String,
}

/// Merges files of one folder, the lowest layer first.
pub(super) fn merge(files: &[Vec<u8>]) -> Vec<u8> {
    let mut headers: Vec<String> = vec![String::new()];
    let mut lines: Vec<Line> = Vec::new();
    for (number, bytes) in files.iter().enumerate() {
        let text = decode(bytes);
        let text = text.trim_start_matches('\u{feff}');
        let mut header = 0;
        let mut known: HashMap<String, usize> = HashMap::new();
        let mut whole: HashSet<String> = HashSet::new();
        for (place, line) in lines.iter().enumerate() {
            known.extend(subject(&line.text).map(|subject| (subject, place)));
            whole.insert(simple(&line.text));
        }
        let mut added: HashMap<usize, Vec<String>> = HashMap::new();
        for line in text.lines() {
            if line.starts_with('!') {
                let name = simple(line);
                header = headers
                    .iter()
                    .position(|known| *known == name)
                    .unwrap_or(headers.len());
                if header == headers.len() {
                    headers.push(name);
                }
                // the lowest file keeps each header where it stands; for the others one is enough
                if number == 0 || !lines.iter().any(|line| line.header == header) {
                    let list = added.entry(header).or_default();
                    if number == 0 {
                        lines.push(Line {
                            header,
                            text: line.to_owned(),
                        });
                    } else if list.is_empty() {
                        list.push(line.to_owned());
                    }
                }
                continue;
            }
            if number == 0 {
                lines.push(Line {
                    header,
                    text: line.to_owned(),
                });
                continue;
            }
            // marks for older programs and empty lines say nothing by themselves
            if line.trim().is_empty() || line.starts_with(['$', '^']) || !whole.insert(simple(line)) {
                continue;
            }
            match subject(line)
                .and_then(|subject| known.get(&subject))
                .and_then(|place| lines.get_mut(*place))
            {
                Some(old) => old.text = line.to_owned(),
                None => added.entry(header).or_default().push(line.to_owned()),
            }
        }
        let mut added: Vec<(usize, Vec<String>)> =
            added.into_iter().filter(|(_, list)| !list.is_empty()).collect();
        added.sort_by_key(|(header, _)| *header);
        for (header, list) in added {
            // lines without a header go before the first one, those of a new header to the end
            let place = lines
                .iter()
                .rposition(|line| line.header == header)
                .map(|last| last + 1);
            let place = place.unwrap_or(if header == 0 { 0 } else { lines.len() });
            lines.splice(place..place, list.into_iter().map(|text| Line { header, text }));
        }
    }
    let mut text = String::new();
    for line in &lines {
        text.push_str(&line.text);
        text.push_str("\r\n");
    }
    encode_1250(&text)
}

fn simple(line: &str) -> String {
    line.trim().to_lowercase()
}

/// What a line is about, if a later one about the same is to replace it: a skin with its vehicles, or whether a vehicle can
/// be driven. There may be many rules of coupling for one vehicle, so these are never replaced.
fn subject(line: &str) -> Option<String> {
    let content = line.split("//").next()?;
    let (target, values) = content.split_once('=')?;
    let target = simple(target);
    if target.starts_with('@') {
        return Some(target);
    }
    if target.is_empty() || target.starts_with(['*', '!', '$', '^']) {
        return None;
    }
    let vehicles: Vec<String> = values
        .split('=')
        .map(|value| simple(value.split(',').next().unwrap_or_default()))
        .collect();
    Some(format!("{target}={}", vehicles.join("=")))
}

#[cfg(test)]
mod tests {
    use rsz_text::Diagnostics;
    use rsz_vehicle_def::textures::{VehicleKind, read_textures};

    use super::*;

    fn merged(files: &[&str]) -> String {
        let files: Vec<Vec<u8>> = files.iter().map(|text| encode_1250(text)).collect();
        decode(&merge(&files)).replace("\r\n", "|")
    }

    #[test]
    fn a_skin_replaces_the_same_and_others_are_added_to_their_kind() {
        let game = "!=e,a\nold.mat=fox,FOX,old//v1,first\n@fox=1\n*fox=3,fox\n!=w,b\nw.mat=wagon,W,w\n";
        let addon = "$x\n!=W,b\nw2.mat=wagon,W,w2\nw.mat=wagon,W,better\n!=E,a\nnew.mat=fox,FOX,new//v1,żółty\n*fox=7,fox\n@fox=0\n";
        assert_eq!(
            merged(&[game, addon]),
            "!=e,a|old.mat=fox,FOX,old//v1,first|@fox=0|*fox=3,fox|new.mat=fox,FOX,new//v1,żółty|*fox=7,fox|!=w,b|\
             w.mat=wagon,W,better|w2.mat=wagon,W,w2|"
        );
        // the same again changes nothing
        assert_eq!(merged(&[game, addon, addon]), merged(&[game, addon]));
        assert_eq!(merged(&[game]), game.replace('\n', "|"));
    }

    #[test]
    fn a_new_kind_comes_with_its_header() {
        let text = merged(&["!=e,a\nx.mat=fox,F,x\n", "y.mat=fox,F,y\n!=s,b\nz.mat=ox,O,z\n"]);
        assert_eq!(text, "y.mat=fox,F,y|!=e,a|x.mat=fox,F,x|!=s,b|z.mat=ox,O,z|");
        let database = read_textures(
            "dynamic/made/",
            text.replace('|', "\n").as_bytes(),
            &Diagnostics::default(),
        );
        let kinds: Vec<_> = database
            .vehicles
            .values()
            .map(|vehicle| (vehicle.type_name.as_str(), vehicle.kind))
            .collect();
        assert!(
            kinds.contains(&("ox", VehicleKind::DieselLocomotive)),
            "{kinds:?}"
        );
    }

    proptest::proptest! {
        #[test]
        fn garbage_does_no_harm(files in proptest::collection::vec("([!@*$^=,a\n/ż]|//){0,60}", 0..4)) {
            let files: Vec<Vec<u8>> = files.iter().map(|text| encode_1250(text)).collect();
            let once = merge(&files);
            // nothing of the lowest one but replaced lines is lost
            if let Some(first) = files.first() {
                proptest::prop_assert!(decode(&once).lines().count() >= decode(first).lines().count());
            }
        }
    }
}

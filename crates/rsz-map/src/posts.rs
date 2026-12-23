// SPDX-License-Identifier: MPL-2.0
//! Kilometre posts, read from the models they are put together of: the digits are in the names of the models or of their skins.
//! The original doesn't have them on its map.

use rsz_core::glam::DVec3;
use rsz_scenery::Model;

use crate::scan::{Scan, ScanModel};

/// The parts of a post stand so near to each other, metres.
const TOGETHER: f64 = 1.0;
/// The most digits of a post: hundreds of kilometres and the hectometre.
const MOST_DIGITS: usize = 4;

/// A post which tells how far along the line one is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kilometre(pub u32);

impl std::fmt::Display for Kilometre {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.0 / 10, self.0 % 10)
    }
}

/// A kilometre post.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Post {
    /// Where it stands.
    pub position: DVec3,
    /// What it says, in hundreds of metres.
    pub kilometre: Kilometre,
}

/// The file of a path without its folder and its extension.
fn stem(path: &str) -> &str {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    file.rsplit_once('.')
        .map_or(file, |(stem, end)| if end.len() <= 4 { stem } else { file })
}

/// What a model tells of a post.
#[derive(Debug, PartialEq, Eq)]
enum Part {
    /// The post itself.
    Board,
    /// A digit of the number, from the highest to the lowest one.
    Digit(u32),
    /// The whole number.
    Whole(u32),
}

fn part_of(model: &Model) -> Option<Part> {
    let name = stem(&model.model);
    // km_12, km_125 and the like, with the hectometre last
    if let Some(number) = name.strip_prefix("km_") {
        let sound =
            (2..=MOST_DIGITS).contains(&number.len()) && number.bytes().all(|digit| digit.is_ascii_digit());
        return sound.then(|| number.parse().ok()).flatten().map(Part::Whole);
    }
    let is_post = ["hekto", "slupek"].iter().any(|start| name.starts_with(start));
    if !is_post {
        return None;
    }
    let digit = |text: &str| {
        text.parse::<u32>()
            .ok()
            .filter(|digit| *digit < 10 && text.len() == 1)
    };
    // slupek-7lsr: the digit 7, on the left of a board of the middle width
    if let Some(end) = name.strip_prefix("slupek-") {
        let (first, side) = end.split_at_checked(1)?;
        return match digit(first) {
            Some(found) if side.is_empty() || side.starts_with(['l', 'p', 's']) => Some(Part::Digit(found)),
            _ => Some(Part::Board),
        };
    }
    // the digit is the skin: hekto7, or hekto_cyfry/7
    let skin = model.skin.as_deref().map(|skin| stem(skin).to_ascii_lowercase());
    let number = skin
        .as_deref()
        .and_then(|skin| digit(skin.strip_prefix("hekto").unwrap_or(skin)));
    Some(number.map_or(Part::Board, Part::Digit))
}

/// The posts of a scenery. Those whose digits are painted as triangles say nothing here.
pub(crate) fn find(scan: &Scan<'_>) -> Vec<Post> {
    let mut found: Vec<Post> = Vec::new();
    let mut parts = scan
        .models
        .iter()
        .filter_map(|model| Some((model, part_of(model.model)?)))
        .peekable();
    while let Some((first, part)) = parts.next() {
        let mut digits = Vec::new();
        let mut whole = None;
        let mut add = |model: &ScanModel<'_>, part: Part| match part {
            // the digits are there once for each side
            Part::Digit(digit) if model.model.angles == first.model.angles || digits.is_empty() => {
                digits.push(digit)
            }
            Part::Whole(number) => whole = Some(number),
            _ => {}
        };
        add(first, part);
        let is_whole = |part: &Part| matches!(part, Part::Whole(_));
        let near = |(model, part): &(&ScanModel<'_>, Part)| {
            model.template == first.template
                && model.template.is_some()
                && !is_whole(part)
                && model.model.position.distance(first.model.position) < TOGETHER
        };
        while let Some((model, part)) = parts.next_if(near) {
            add(model, part);
        }
        let kilometre = whole.or_else(|| {
            let sound = (2..=MOST_DIGITS).contains(&digits.len());
            sound.then(|| digits.iter().fold(0, |number, digit| number * 10 + digit))
        });
        if let Some(kilometre) = kilometre {
            found.push(Post {
                position: first.model.position,
                kilometre: Kilometre(kilometre),
            });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::World;

    fn posts(files: &[(&str, &str)], text: &str) -> Vec<(String, f64)> {
        let world = World::with_files(files, text);
        let scan = Scan::new(&world.entries, world.events.program());
        find(&scan)
            .iter()
            .map(|post| (post.kilometre.to_string(), post.position.x))
            .collect()
    }

    #[test]
    fn posts_are_put_together_of_their_digits() {
        let by_skin = "origin (p2) (p3) (p4) rotate 0 (p5) 0
            node 300 0 none model 0 0 0 180 hekto_slupekboczny.t3d none endmodel
            node 300 0 none model 0 0 0 180 hekto3_setki_slupek.t3d hekto(p6) endmodel
            node 300 0 none model 0 0 0 180 hekto3_dziesiatki_slupek.t3d hekto(p7) endmodel
            node 300 0 none model 0 0 0 180 hekto3_jednosci_slupek.t3d hekto(p8) endmodel
            node 300 0 none model 0 0 0 180 hekto_metry_slupek.t3d hekto(p9) endmodel rotate 0 0 0 endorigin";
        let by_folder = "node 600 0 none model (p1) 0 0 0 przytorowe/slupek_hekto_nowy.t3d none endmodel
            node 600 0 none model (p1) 0 0 0 przytorowe/slupek_x_1.t3d przytorowe/hekto_cyfry/(p2) endmodel
            node 600 0 none model (p1) 0 0 0 przytorowe/slupek_cyfra_hektometr.t3d przytorowe/hekto_cyfry/(p3) endmodel";
        let by_model = "origin (p1) (p2) (p3) rotate 0 (p4) 0
            node 1000 0 none model 0 0 0 0 slupek-sredni.t3d none endmodel
            node 1000 0 none model 0 0.4 0 0 (p6) none endmodel
            node 1000 0 none model 0 0.4 0 0 (p7) none endmodel
            node 1000 0 none model 0 0 0 0 (p8) none endmodel
            rotate 0 (p5) 0
            node 1000 0 none model 0 0.4 0 0 (p6) none endmodel
            node 1000 0 none model 0 0.4 0 0 (p7) none endmodel
            node 1000 0 none model 0 0 0 0 (p8) none endmodel rotate 0 0 0 endorigin";
        let files = [("a.inc", by_skin), ("b.inc", by_folder), ("c.inc", by_model)];
        let text = "include a.inc none 10 0 0 45 2 0 7 3 end
            include b.inc 20 4 0 end
            include b.inc 21 4 1 end
            include c.inc 30 0 0 -90 90 slupek-8lsr.t3d slupek-6psr.t3d slupek-1.t3d end
            node -1 0 none model 40 0 0 0 testowo/km_05.t3d none endmodel
            node -1 0 none model 41 0 0 0 testowo/km_123.t3d none endmodel";
        let expected = [
            ("207.3", 10.0),
            ("4.0", 20.0),
            ("4.1", 21.0),
            ("86.1", 30.0),
            ("0.5", 40.0),
            ("12.3", 41.0),
        ];
        assert_eq!(
            posts(&files, text),
            expected.map(|(text, x)| (text.to_owned(), x))
        );
    }

    #[test]
    fn other_posts_say_nothing() {
        let text = "node -1 0 none model 0 0 0 0 slupek_niski.t3d none endmodel
            node -1 0 none model 0 0 0 0 km_x.t3d none endmodel
            node -1 0 none model 0 0 0 0 km_123456789012.t3d none endmodel
            node -1 0 none model 0 0 0 0 slupek-ż.t3d none endmodel
            node -1 0 none model 0 0 0 0 dom.t3d hekto1 endmodel";
        assert!(posts(&[], text).is_empty());
    }
}

// SPDX-License-Identifier: MPL-2.0
//! What the launcher had in its window when it started the game, found once more for the loading: the photograph of the kind of train which
//! is driven, and the train itself out of the side views which are kept. Both may be missing.

use std::sync::Arc;

use rsz_launcher_core::library::{Subject, photo_for, photos};
use rsz_launcher_core::portraits::{Portrait, Wish as Likeness, kept};
use rsz_launcher_core::train::Cargo;
use rsz_scenery::Vehicle;
use rsz_text::Diagnostics;
use rsz_texture::Image;
use rsz_vfs::{UserDir, Vfs};

/// The longer side of the photograph, pixels.
const PICTURE: u32 = 1920;
/// So much of a train is put together: more doesn't fit into any window of the usual shape, metres.
const LONGEST: f64 = 150.0;
/// The largest strip, pixels: a card may not take a wider one.
const WIDEST: f64 = 8192.0;
/// The largest file which is looked through for the train, bytes, and how many of those a scenery includes.
const LARGEST: u64 = 64 << 20;
const INCLUDES: usize = 400;

/// The photograph.
#[derive(Clone, Debug)]
pub struct Photo {
    /// It.
    pub image: Arc<Image>,
    /// The place on it which matters, 0 to 1 from the left and from the top.
    pub focus: [f32; 2],
}

/// The train seen from its side, its head on the right.
#[derive(Clone, Debug)]
pub struct Strip {
    /// All its vehicles, or as many as fit, on nothing.
    pub image: Arc<Image>,
    /// Pixels to a metre.
    pub metre: f32,
    /// The top of the rail is so many pixels over its foot.
    pub rail: f32,
    /// The front of the train is so many pixels from its left edge.
    pub front: f32,
}

/// The vehicles of the train somebody drives, and the place of the one they sit in.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Driven {
    /// The name of its timetable, if it has one.
    pub(super) name: Option<String>,
    cars: Vec<Vehicle>,
    led: usize,
}

/// Looks for the train with this vehicle: in the scenery itself, and in what it includes. Without a name the first train with a driver.
pub(super) fn driven(files: &Vfs, scenery: &str, vehicle: Option<&str>) -> Option<Driven> {
    let read = |name: &str| {
        let path = format!("scenery/{name}");
        let file = files.find(&path).filter(|file| file.indexed_size() <= LARGEST)?;
        let bytes = file.read_limited(LARGEST).ok()?;
        Some(rsz_scenery::read_header(&bytes, &path, &Diagnostics::default()))
    };
    let of = |trainsets: Vec<rsz_scenery::Trainset>| {
        trainsets.into_iter().find_map(|trainset| {
            let led = trainset.vehicles.iter().position(|car| match vehicle {
                Some(wanted) => {
                    let name = car.node.name.as_deref().unwrap_or_default();
                    name.eq_ignore_ascii_case(wanted)
                }
                None => ["headdriver", "reardriver"]
                    .iter()
                    .any(|word| car.driver.eq_ignore_ascii_case(word)),
            })?;
            let name = trainset.name.to_string();
            let name = name
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default()
                .trim()
                .to_owned();
            // a number is a limit of speed
            let is_name =
                !name.is_empty() && !name.eq_ignore_ascii_case("none") && name.parse::<f64>().is_err();
            Some(Driven {
                name: is_name.then_some(name),
                cars: trainset.vehicles,
                led,
            })
        })
    };
    let header = read(scenery)?;
    of(header.trainsets).or_else(|| {
        let includes = header.includes.iter().take(INCLUDES);
        includes
            .filter_map(|name| read(name))
            .find_map(|header| of(header.trainsets))
    })
}

/// The number which tells trains apart for which several photographs are as good, as the launcher counts it.
fn seed(scenery: &str) -> u64 {
    let hash = scenery.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    hash >> 7
}

/// The photograph for a train.
pub(super) fn photo(files: &Vfs, scenery: &str, driven: Option<&Driven>) -> Option<Photo> {
    let head = driven.and_then(|driven| driven.cars.get(driven.led));
    let vehicle = head.map(|car| {
        let skin = car.skin.as_deref().unwrap_or_default();
        format!("{}/{} {skin}", car.folder, car.definition)
    });
    let is_loaded = |car: &Vehicle| car.load.as_ref().is_some_and(|load| load.count > 0);
    let goods = driven.is_some_and(|driven| driven.cars.iter().any(is_loaded));
    let subject = Subject {
        vehicle: vehicle.as_deref().unwrap_or_default(),
        people: !goods && driven.is_some_and(|driven| driven.cars.len() > 1),
        goods,
        seed: seed(scenery),
        ..Subject::default()
    };
    let all = photos(files);
    let photo = photo_for(&all, subject)?;
    let file = files.find(&photo.path)?;
    let image =
        rsz_texture::thumbnail_file(&file.disk_path(), PICTURE, &rsz_texture::Options::default()).ok()?;
    let share = |part: u8| f32::from(part) / 100.0;
    Some(Photo {
        image: Arc::new(image),
        focus: [share(photo.focus.0), share(photo.focus.1)],
    })
}

/// The picture a scenery names for itself, for want of a photograph.
pub(super) fn picture(files: &Vfs, name: &str) -> Option<Photo> {
    let file = files.find(&format!("scenery/images/{}", name.trim()))?;
    let image =
        rsz_texture::thumbnail_file(&file.disk_path(), PICTURE, &rsz_texture::Options::default()).ok()?;
    Some(Photo {
        image: Arc::new(image),
        focus: [0.5, 0.5],
    })
}

/// The train as it stands in the launcher: its head on the right. Of a train which is led from its other end, that end is the head.
fn facing_right(driven: &Driven, scale: f32) -> Vec<Likeness> {
    let is_led_from_behind = driven.led > 0 && driven.led * 2 >= driven.cars.len();
    let likeness = |car: &Vehicle| Likeness {
        folder: car.folder.to_string(),
        model: car.definition.to_string(),
        skin: car.skin.as_ref().map(|skin| skin.to_string()),
        load: car.load.as_ref().map(|load| Cargo {
            kind: load.kind.to_string(),
            count: load.count,
        }),
        // the front of a vehicle is on the left of its picture
        turned: car.turned == is_led_from_behind,
        scale,
    };
    let cars = driven.cars.iter();
    if is_led_from_behind {
        cars.rev().map(likeness).collect()
    } else {
        cars.map(likeness).collect()
    }
}

/// The scales the launcher asks for in windows of the usual sizes, on screens which enlarge everything by the usual parts. Nobody tells the
/// game which one it was.
fn scales() -> Vec<f32> {
    let mut all = Vec::new();
    for width in [
        1280.0_f32, 1366.0, 1440.0, 1536.0, 1600.0, 1680.0, 1707.0, 1920.0, 2560.0,
    ] {
        for enlarged in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
            // its first page, and the one of a drive
            let first = (width / 98.0).clamp(11.0, 21.0);
            let drive = ((width - 404.0) / 82.0).clamp(10.0, 17.0);
            all.extend([first * enlarged, drive * enlarged]);
        }
    }
    all.sort_by(|a, b| b.total_cmp(a));
    all.dedup();
    all
}

/// The train out of the pictures which are kept, if all of it is there in one scale.
pub(super) fn strip(files: &Vfs, cache: &UserDir, driven: &Driven) -> Option<Strip> {
    // what the launcher changed lies over the game in a layer the pictures don't know
    let without = || {
        let (_, below) = files.layers().split_last()?;
        (!below.is_empty())
            .then(|| Vfs::new(below.to_vec()).ok())
            .flatten()
    };
    of_files(files, cache, driven).or_else(|| of_files(&without()?, cache, driven))
}

fn of_files(files: &Vfs, cache: &UserDir, driven: &Driven) -> Option<Strip> {
    let find = |wish: Likeness| kept::find(files, cache, &wish.checked().ok()?);
    scales().into_iter().find_map(|scale| {
        let mut cars = Vec::new();
        let mut long = 0.0;
        for wish in facing_right(driven, scale) {
            let portrait = find(wish)?;
            long += portrait.length;
            cars.push(portrait);
            if long > LONGEST || long * f64::from(scale) > WIDEST - 512.0 {
                break;
            }
        }
        together(&cars)
    })
}

/// Puts the vehicles on one rail, each where the one before it ends, the first at the right.
fn together(cars: &[Portrait]) -> Option<Strip> {
    let first = cars.first()?;
    let image = |car: &Portrait| {
        let most = car.width.max(car.height).max(1);
        rsz_texture::thumbnail_file(&car.file, most, &rsz_texture::Options::default()).ok()
    };
    let images: Vec<Image> = cars.iter().map(image).collect::<Option<_>>()?;
    let body = |car: &Portrait| (car.to - car.from).max(1.0);
    let long: f64 = cars.iter().map(body).sum();
    // what reaches out over the buffers of the last one and of the first
    let left = cars.last().map_or(0.0, |car| car.from.max(0.0)).ceil();
    let right = (f64::from(first.width) - first.to).max(0.0).ceil();
    let front = left + long;
    let width = (front + right).ceil();
    let rail = cars.iter().map(|car| car.rail).max()?;
    let above = cars.iter().map(|car| car.height.saturating_sub(car.rail)).max()?;
    let height = above + rail;
    if !(1.0..=WIDEST).contains(&width) || height == 0 || f64::from(height) > WIDEST {
        return None;
    }
    let mut strip = Image {
        width: width as u32,
        height,
        rgba: vec![0; width as usize * height as usize * 4],
    };
    let mut end = front;
    for (car, image) in cars.iter().zip(&images) {
        let at = (end - car.to).round() as i64;
        let top = i64::from(above) - i64::from(car.height.saturating_sub(car.rail));
        lay(&mut strip, image, at, top);
        end -= body(car);
    }
    Some(Strip {
        image: Arc::new(strip),
        metre: first.scale.max(1.0),
        rail: rail as f32,
        front: front as f32,
    })
}

/// Lays a picture over another one with its left upper corner at a place, which may lie outside.
fn lay(under: &mut Image, over: &Image, left: i64, top: i64) {
    let place = |image: &Image, x: i64, y: i64| {
        let is_in = (0..i64::from(image.width)).contains(&x) && (0..i64::from(image.height)).contains(&y);
        is_in.then(|| (y as usize * image.width as usize + x as usize) * 4)
    };
    for y in 0..i64::from(over.height) {
        for x in 0..i64::from(over.width) {
            let from = place(over, x, y).and_then(|at| over.rgba.get(at..at + 4));
            let Some(&[r, g, b, a]) = from.and_then(|pixel| pixel.first_chunk::<4>()) else {
                continue;
            };
            if a == 0 {
                continue;
            }
            let to = place(under, left + x, top + y);
            let Some(pixel) = to.and_then(|at| under.rgba.get_mut(at..at + 4)) else {
                continue;
            };
            let (own, below) = (f32::from(a) / 255.0, f32::from(pixel[3]) / 255.0);
            let both = own + below * (1.0 - own);
            for (channel, part) in pixel.iter_mut().zip([r, g, b]) {
                let mixed = f32::from(part) * own + f32::from(*channel) * below * (1.0 - own);
                *channel = (mixed / both).round() as u8;
            }
            pixel[3] = (both * 255.0).round() as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u32, height: u32, pixel: [u8; 4]) -> Image {
        Image {
            width,
            height,
            rgba: pixel.repeat(width as usize * height as usize),
        }
    }

    #[test]
    fn a_picture_lies_over_another_one_and_may_reach_out() {
        let mut under = picture(4, 2, [0, 0, 0, 0]);
        lay(&mut under, &picture(3, 3, [200, 10, 0, 255]), -1, 1);
        let opaque: Vec<bool> = under.rgba.chunks(4).map(|pixel| pixel[3] > 0).collect();
        assert_eq!(opaque, [false, false, false, false, true, true, false, false]);
        // half of it shows what is below
        lay(&mut under, &picture(1, 1, [0, 0, 0, 128]), 0, 1);
        assert_eq!(under.rgba[4 * 4 + 3], 255);
        assert!((95..=105).contains(&under.rgba[4 * 4]));
    }

    #[test]
    fn vehicles_stand_on_one_rail_buffer_to_buffer() {
        let folder = tempfile::tempdir().expect("a folder");
        let car = |name: &str, width: u32, height: u32, rail: u32, colour: [u8; 4]| {
            let file = folder.path().join(name);
            let image = picture(width, height, colour);
            std::fs::write(&file, image.to_png().expect("a picture")).expect("a file");
            Portrait {
                file,
                width,
                height,
                length: f64::from(width - 4) / 10.0,
                scale: 10.0,
                rail,
                from: 2.0,
                to: f64::from(width) - 2.0,
            }
        };
        let cars = [
            car("a.png", 24, 12, 2, [255, 0, 0, 255]),
            car("b.png", 14, 8, 2, [0, 0, 255, 255]),
        ];
        let strip = together(&cars).expect("a train");
        // two pixels at each end, and 20 and 10 between the buffers
        assert_eq!((strip.image.width, strip.image.height), (34, 12));
        assert_eq!((strip.front, strip.rail, strip.metre), (32.0, 2.0, 10.0));
        let at = |x: usize, y: usize| &strip.image.rgba[(y * 34 + x) * 4..][..3];
        assert_eq!((at(30, 11), at(3, 11)), (&[255, 0, 0][..], &[0, 0, 255][..]));
        // the second one is lower
        assert_eq!(at(3, 2), [0, 0, 0]);
        assert!(together(&[]).is_none());
    }

    #[test]
    fn a_train_led_from_its_end_is_turned_round() {
        let source = "trainset x t 0 0\nnode -1 0 A dynamic f s d 0 headdriver 3 0 enddynamic\nnode -1 0 B dynamic f s e 0 nobody 0 0 enddynamic\nendtrainset";
        let header = rsz_scenery::read_header(source.as_bytes(), "x.scn", &Diagnostics::default());
        let cars = header.trainsets.into_iter().next().expect("a train").vehicles;
        let models = |led| {
            let driven = Driven {
                name: None,
                cars: cars.clone(),
                led,
            };
            let all = facing_right(&driven, 13.0);
            let first = all.first().expect("a vehicle").clone();
            (first.model, first.turned)
        };
        assert_eq!(models(0), ("d".into(), true));
        assert_eq!(models(1), ("e".into(), false));
    }

    #[test]
    fn the_usual_window_is_among_the_scales() {
        let all = scales();
        assert!(all.iter().any(|scale| (scale - 1280.0 / 98.0).abs() < 1e-4));
        assert!(all.windows(2).all(|pair| pair[0] > pair[1]));
    }
}

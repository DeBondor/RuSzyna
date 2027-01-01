// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/screenislands.cpp, application/screensnapshot.cpp
//! Splitting displays that share one texture (such as the Vectron's diagnostic and ETCS screens), cropping and encoding their images as
//! JPEG, and resolving a phone tap to either a cab control lying over the screen or a UV touch of the screen script.

use image::codecs::jpeg::JpegEncoder;
use rsz_core::glam::{Vec2, Vec3};
use rsz_input::{Command, InputConfig};

/// Parts closer than this in UV space are one display made of several meshes.
const TOUCHING: f32 = 0.002;
/// Two displays of the same size with a gap wider than this between them are told apart (Vectron: 2 px of 2048).
const SEAM: f32 = 0.0005;
/// Anything smaller than this share of the texture is a lamp or a button, not a display.
const SMALLEST: f32 = 0.01;
/// Controls within this distance in front of a screen glass take a tap on it, metres.
pub const OVER_REACH: f32 = 0.02;
/// JPEG quality for screen snapshots sent to a phone: sharp enough for small print at ~1/10th raw size.
const JPEG_QUALITY: u8 = 85;

/// An image of a screen, RGBA, 4 bytes a pixel, from the top row down.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Row-major RGBA pixels, top row first.
    pub pixels: Vec<u8>,
}

/// A part of a texture, 0 to 1 from its top left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    /// Left edge, 0 to 1.
    pub left: f32,
    /// Top edge, 0 to 1 (top of the image is 0).
    pub top: f32,
    /// Right edge, 0 to 1.
    pub right: f32,
    /// Bottom edge, 0 to 1 (bottom of the image is 1).
    pub bottom: f32,
}

impl Default for Part {
    fn default() -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            right: 1.0,
            bottom: 1.0,
        }
    }
}

/// The pixels of a [`Part`] of an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    /// Left pixel column.
    pub left: u32,
    /// Top pixel row.
    pub top: u32,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

/// A place on the glass of a display, with the outward unit normal towards who looks at it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// Position in cab model space.
    pub place: Vec3,
    /// Unit outward normal in cab model space.
    pub outwards: Vec3,
}

/// The cab controls a tap on a place of a screen can work.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ControlsAt {
    /// The topmost control lying in front of the screen image (up to [`OVER_REACH`]).
    pub over: Option<String>,
    /// The control the screen submodel itself is, if any.
    pub screen: Option<String>,
}

fn within(a: Part, b: Part, gap: f32) -> bool {
    a.left <= b.right + gap && b.left <= a.right + gap && a.top <= b.bottom + gap && b.top <= a.bottom + gap
}

fn same_size(a: Part, b: Part) -> bool {
    ((a.right - a.left) - (b.right - b.left)).abs() <= TOUCHING
        && ((a.bottom - a.top) - (b.bottom - b.top)).abs() <= TOUCHING
}

fn adjoin(a: Part, b: Part) -> bool {
    within(a, b, SEAM)
}

fn belong(a: Part, b: Part) -> bool {
    within(a, b, TOUCHING) && !same_size(a, b)
}

fn joined(a: Part, b: Part) -> Part {
    Part {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    }
}

/// The box of a triangle moved into the first repeat of the texture (`v` from bottom up -> `top` from top down).
fn box_of(triangle: [Vec2; 3]) -> Part {
    let low = triangle[0].min(triangle[1].min(triangle[2]));
    let high = triangle[0].max(triangle[1].max(triangle[2]));
    let repeat = Vec2::new((low.x + TOUCHING).floor(), (low.y + TOUCHING).floor());
    let from = (low - repeat).clamp(Vec2::ZERO, Vec2::ONE);
    let to = (high - repeat).clamp(Vec2::ZERO, Vec2::ONE);
    Part {
        left: from.x,
        top: 1.0 - to.y,
        right: to.x,
        bottom: 1.0 - from.y,
    }
}

/// Barycentric shares along `first` and `second` from their corner to `place`; `None` when outside.
fn shares_of(first: Vec2, second: Vec2, place: Vec2) -> Option<Vec2> {
    let area = first.x * second.y - first.y * second.x;
    if area == 0.0 {
        return None;
    }
    let shares = Vec2::new(
        (place.x * second.y - place.y * second.x) / area,
        (first.x * place.y - first.y * place.x) / area,
    );
    const EDGE: f32 = 1e-4;
    if shares.x < -EDGE || shares.y < -EDGE || shares.x + shares.y > 1.0 + EDGE {
        return None;
    }
    Some(shares)
}

fn add_part(parts: &mut Vec<Part>, mut part: Part, meet: impl Fn(Part, Part) -> bool) {
    while let Some(index) = parts.iter().position(|&other| meet(part, other)) {
        part = joined(part, parts.remove(index));
    }
    parts.push(part);
}

/// Finds the distinct displays covered by `triangles` (UVs with `v` from bottom up): overlapping and touching meshes joined, specks left
/// out, ordered from top down then left to right.
pub fn find_parts(triangles: &[[Vec2; 3]]) -> Vec<Part> {
    let mut meshes = Vec::new();
    for &triangle in triangles {
        add_part(&mut meshes, box_of(triangle), adjoin);
    }
    let mut parts = Vec::new();
    for mesh in meshes {
        add_part(&mut parts, mesh, belong);
    }
    parts.retain(|part| (part.right - part.left) * (part.bottom - part.top) >= SMALLEST);
    parts.sort_by(|a, b| a.top.total_cmp(&b.top).then_with(|| a.left.total_cmp(&b.left)));
    parts
}

/// Converts a normalized [`Part`] to pixel bounds. Falls back to the whole image when the part is narrower than a pixel.
pub fn cut_of(part: Part, width: u32, height: u32) -> Cut {
    let edge = |at: f32, size: u32| -> u32 { (at * size as f32).round().clamp(0.0, size as f32) as u32 };
    let left = edge(part.left, width);
    let top = edge(part.top, height);
    let right = edge(part.right, width);
    let bottom = edge(part.bottom, height);
    let cut_w = right.saturating_sub(left);
    let cut_h = bottom.saturating_sub(top);
    if cut_w > 0 && cut_h > 0 {
        Cut {
            left,
            top,
            width: cut_w,
            height: cut_h,
        }
    } else {
        Cut {
            left: 0,
            top: 0,
            width,
            height,
        }
    }
}

/// Crops a top-down RGBA buffer to `part`.
pub fn crop_rgba(pixels: &[u8], width: u32, height: u32, part: Part) -> Image {
    let whole_row = width as usize * 4;
    if width == 0 || height == 0 || pixels.len() < whole_row * height as usize {
        return Image::default();
    }
    let cut = cut_of(part, width, height);
    let row = cut.width as usize * 4;
    let mut out = vec![0_u8; row * cut.height as usize];
    for y in 0..cut.height as usize {
        let src_start = (cut.top as usize + y) * whole_row + cut.left as usize * 4;
        let dst_start = y * row;
        out[dst_start..dst_start + row].copy_from_slice(&pixels[src_start..src_start + row]);
    }
    Image {
        width: cut.width,
        height: cut.height,
        pixels: out,
    }
}

/// Crops an [`Image`] to `part`.
pub fn crop(image: &Image, part: Part) -> Image {
    crop_rgba(&image.pixels, image.width, image.height, part)
}

/// Encodes a top-down RGBA [`Image`] to JPEG (RGB, alpha ignored as in the C++ `stbi_write_jpg_to_func`).
pub fn encode_jpeg(image: &Image) -> Result<Vec<u8>, String> {
    if image.width == 0 || image.height == 0 {
        return Err("empty screen image".to_owned());
    }
    let pixel_count = image.width as usize * image.height as usize;
    if image.pixels.len() < pixel_count * 4 {
        return Err("truncated screen image".to_owned());
    }
    let mut rgb = Vec::with_capacity(pixel_count * 3);
    for rgba in image.pixels[..pixel_count * 4].as_chunks::<4>().0 {
        rgb.extend_from_slice(&rgba[..3]);
    }
    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY);
    encoder
        .encode(&rgb, image.width, image.height, image::ExtendedColorType::Rgb8)
        .map_err(|error| error.to_string())?;
    Ok(out)
}

/// Converts a tap `(x, y)` (0 to 1 from top-left of `part`) into texture UV coordinates (`v` from bottom up).
pub fn place(part: Part, x: f32, y: f32) -> Vec2 {
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    Vec2::new(
        lerp(part.left, part.right, x),
        1.0 - lerp(part.top, part.bottom, y),
    )
}

/// Where the triangle with `corners` and `uvs` shows the texture coordinates `texture` (0 to 1). `None` if not covered.
pub fn spot_of(corners: [Vec3; 3], uvs: [Vec2; 3], texture: Vec2) -> Option<Spot> {
    let low = uvs[0].min(uvs[1].min(uvs[2]));
    let repeat = Vec2::new((low.x + TOUCHING).floor(), (low.y + TOUCHING).floor());
    let at = texture + repeat - uvs[0];
    let shares = shares_of(uvs[1] - uvs[0], uvs[2] - uvs[0], at)?;
    let first = corners[1] - corners[0];
    let second = corners[2] - corners[0];
    let outwards = first.cross(second);
    let size = outwards.length();
    if size <= 0.0 {
        return None;
    }
    Some(Spot {
        place: corners[0] + first * shares.x + second * shares.y,
        outwards: outwards / size,
    })
}

/// How far over `spot` the triangle `corners` lies, when it is within `reach` in front of the display and faces the same way.
pub fn over(spot: Spot, corners: [Vec3; 3], reach: f32) -> Option<f32> {
    let first = corners[1] - corners[0];
    let second = corners[2] - corners[0];
    let normal = first.cross(second);
    let facing = normal.dot(spot.outwards);
    if facing <= 0.0 {
        return None;
    }
    let distance = normal.dot(corners[0] - spot.place) / facing;
    if distance <= 0.0 || distance > reach {
        return None;
    }
    let axis = if spot.outwards.y.abs() < 0.9 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let across = spot.outwards.cross(axis).normalize();
    let along = spot.outwards.cross(across);
    let seen = |way: Vec3| Vec2::new(way.dot(across), way.dot(along));
    shares_of(seen(first), seen(second), seen(spot.place - corners[0]))?;
    Some(distance)
}

/// The command a short tap on a cab control gives: that of the left mouse button, also where the player bound another to it. Continuous
/// slider `*Set` commands return `None`.
pub fn click_command(config: &InputConfig, control: &str) -> Option<Command> {
    let command = config.cab_control(control)?[0]?;
    match command {
        Command::JointControllerSet
        | Command::MasterControllerSet
        | Command::SecondControllerSet
        | Command::DynamicBrakeControllerSet
        | Command::TrainBrakeSet
        | Command::IndependentBrakeSet => None,
        other => Some(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add_quad(triangles: &mut Vec<[Vec2; 3]>, low: Vec2, high: Vec2) {
        let upper = [low, Vec2::new(high.x, low.y), high];
        let lower = [low, high, Vec2::new(low.x, high.y)];
        triangles.push(upper);
        triangles.push(lower);
    }

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn separate_monitors_are_told_apart_from_top_down_specks_left_out() {
        // Ported from tests/unit/test_screen_islands.cpp
        let mut triangles = Vec::new();
        add_quad(&mut triangles, Vec2::new(0.0, 0.1), Vec2::new(0.5, 0.4));
        // One monitor in two halves, in the second repeat of the texture.
        add_quad(&mut triangles, Vec2::new(1.0, 0.6), Vec2::new(1.25, 0.9));
        add_quad(&mut triangles, Vec2::new(1.25, 0.6), Vec2::new(1.5, 0.9));
        add_quad(&mut triangles, Vec2::new(0.9, 0.9), Vec2::new(0.92, 0.92));
        let parts = find_parts(&triangles);
        assert_eq!(parts.len(), 2);
        assert!(approx(parts[0].top, 0.1));
        assert!(approx(parts[0].bottom, 0.4));
        assert!(approx(parts[0].right, 0.5));
        assert!(approx(parts[1].top, 0.6));
    }

    #[test]
    fn two_displays_of_same_size_close_to_each_other_are_told_apart() {
        // Ported from tests/unit/test_screen_islands.cpp (Vectron pyrenderer, 2 px gap of 2048)
        let mut triangles = Vec::new();
        add_quad(&mut triangles, Vec2::new(0.0005, 0.4132), Vec2::new(0.391, 0.999));
        add_quad(
            &mut triangles,
            Vec2::new(0.3922, 0.4134),
            Vec2::new(0.7825, 0.9988),
        );
        let parts = find_parts(&triangles);
        assert_eq!(parts.len(), 2);
        assert!(approx(parts[0].right, 0.391));
        assert!(approx(parts[1].left, 0.3922));
        assert!(approx(parts[1].right, 0.7825));
    }

    #[test]
    fn parts_of_different_sizes_with_such_a_gap_are_one_display() {
        // Ported from tests/unit/test_screen_islands.cpp (log book cover okladka)
        let mut triangles = Vec::new();
        add_quad(&mut triangles, Vec2::new(0.0, 0.3074), Vec2::new(1.0, 1.0));
        add_quad(&mut triangles, Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.3055));
        let parts = find_parts(&triangles);
        assert_eq!(parts.len(), 1);
        assert!(approx(parts[0].top, 0.0));
        assert!(approx(parts[0].bottom, 1.0));
    }

    #[test]
    fn image_is_cut_to_its_part() {
        // Ported from tests/unit/test_screen_islands.cpp
        let mut image = Image {
            width: 4,
            height: 2,
            pixels: vec![0; 32],
        };
        image.pixels[(4 + 2) * 4] = 7;
        let cut = crop(
            &image,
            Part {
                left: 0.5,
                top: 0.5,
                right: 1.0,
                bottom: 1.0,
            },
        );
        assert_eq!((cut.width, cut.height), (2, 1));
        assert_eq!(cut.pixels[0], 7);
    }

    #[test]
    fn place_on_monitor_is_uv_with_v_from_bottom() {
        // Ported from tests/unit/test_screen_islands.cpp
        let part = Part {
            left: 0.5,
            top: 0.25,
            right: 1.0,
            bottom: 0.75,
        };
        let corner = place(part, 0.0, 0.0);
        assert!(approx(corner.x, 0.5) && approx(corner.y, 0.75));
        let inside = place(part, 0.5, 1.0);
        assert!(approx(inside.x, 0.75) && approx(inside.y, 0.25));
    }

    fn glass() -> ([[Vec3; 3]; 2], [[Vec2; 3]; 2]) {
        (
            [
                [
                    Vec3::new(0.0, 0.0, 1.0),
                    Vec3::new(0.4, 0.0, 1.0),
                    Vec3::new(0.4, 0.2, 1.0),
                ],
                [
                    Vec3::new(0.0, 0.0, 1.0),
                    Vec3::new(0.4, 0.2, 1.0),
                    Vec3::new(0.0, 0.2, 1.0),
                ],
            ],
            [
                [Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0)],
                [Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0), Vec2::new(0.0, 1.0)],
            ],
        )
    }

    fn button_at(z: f32) -> [Vec3; 3] {
        [
            Vec3::new(0.28, 0.04, z),
            Vec3::new(0.32, 0.04, z),
            Vec3::new(0.30, 0.08, z),
        ]
    }

    #[test]
    fn place_of_image_is_found_on_glass_with_way_out() {
        // Ported from tests/unit/test_screen_islands.cpp
        let (glass, image) = glass();
        let spot = spot_of(glass[0], image[0], Vec2::new(0.75, 0.25)).expect("spot");
        assert!(approx(spot.place.x, 0.3));
        assert!(approx(spot.place.y, 0.05));
        assert!(approx(spot.place.z, 1.0));
        assert!(approx(spot.outwards.z, 1.0));
        assert!(spot_of(glass[1], image[1], Vec2::new(0.75, 0.25)).is_none());

        for repeat in [Vec2::new(2.0, 1.0), Vec2::new(-1.0, -3.0)] {
            let moved = image[0].map(|c| c + repeat);
            let same = spot_of(glass[0], moved, Vec2::new(0.75, 0.25)).expect("repeat");
            assert!(approx(same.place.x, 0.3));
        }

        let point = [Vec2::splat(0.5); 3];
        assert!(spot_of(glass[0], point, Vec2::splat(0.5)).is_none());
        let nowhere = [Vec3::ONE; 3];
        assert!(spot_of(nowhere, image[0], Vec2::new(0.75, 0.25)).is_none());
    }

    #[test]
    fn only_what_lies_over_spot_close_and_facing_out_is_over_it() {
        // Ported from tests/unit/test_screen_islands.cpp
        let (glass, image) = glass();
        let spot = spot_of(glass[0], image[0], Vec2::new(0.75, 0.25)).expect("spot");
        let dist = over(spot, button_at(1.0003), OVER_REACH).expect("over");
        assert!((dist - 0.0003).abs() < 1e-5, "{dist}");

        assert!(over(spot, button_at(0.9997), OVER_REACH).is_none());
        assert!(over(spot, button_at(1.05), OVER_REACH).is_none());

        let beside = spot_of(glass[0], image[0], Vec2::new(0.9, 0.25)).expect("beside");
        assert!(over(beside, button_at(1.0003), OVER_REACH).is_none());

        let mut turned = button_at(1.0003);
        turned.swap(0, 1);
        assert!(over(spot, turned, OVER_REACH).is_none());

        let edge = [
            Vec3::new(0.3, 0.0, 1.0),
            Vec3::new(0.3, 0.1, 1.0),
            Vec3::new(0.3, 0.05, 1.1),
        ];
        assert!(over(spot, edge, OVER_REACH).is_none());
    }

    #[test]
    fn click_command_allows_buttons_and_refuses_sliders() {
        let mut config = InputConfig::default();
        let of = click_command;
        assert_eq!(of(&config, "battery_sw:"), Some(Command::BatteryToggle));
        assert_eq!(of(&config, "universal0"), Some(Command::GenericToggle0));
        assert_eq!(of(&config, "mainctrl:"), None);
        assert_eq!(of(&config, "brakectrl"), None);
        assert_eq!(of(&config, "unknown_thing"), None);

        // what the player bound to the mouse holds for the phone, too
        let own = [Some(Command::GenericToggle1), None];
        config.cab_controls.insert("battery_sw".to_owned(), own);
        config.cab_controls.insert("universal0".to_owned(), [None, None]);
        assert_eq!(of(&config, "battery_sw:"), Some(Command::GenericToggle1));
        assert_eq!(of(&config, "universal0"), None);
    }

    #[test]
    fn encode_jpeg_produces_valid_jpeg_header() {
        let image = Image {
            width: 8,
            height: 8,
            pixels: vec![128; 8 * 8 * 4],
        };
        let bytes = encode_jpeg(&image).expect("jpeg");
        assert!(bytes.starts_with(&[0xff, 0xd8, 0xff]));
        assert!(bytes.ends_with(&[0xff, 0xd9]));
    }
}

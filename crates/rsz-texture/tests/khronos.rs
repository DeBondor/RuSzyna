// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_ktx2.cpp
//! Files of Khronos, all written here: the cases of the original, thumbnails, and what a hostile file may try.

use proptest::prelude::*;
use rsz_texture::*;
use ruzstd::encoding::{CompressionLevel, compress_to_vec};

/// A file made for a test: the levels are stored the smallest first, after the header, the index and the key and value
/// data, as the tools write them.
#[derive(Clone)]
struct Ktx2 {
    format: u32,
    width: u32,
    height: u32,
    depth: u32,
    layers: u32,
    faces: u32,
    scheme: u32,
    /// The value of `KTXorientation`; no key when empty.
    orientation: &'static str,
    /// The data stored of each level, the largest first.
    levels: Vec<Vec<u8>>,
    /// The sizes of the levels unpacked.
    unpacked: Vec<u64>,
    /// Moves the levels in the index, for a broken file.
    shift: u64,
}

impl Ktx2 {
    fn new(format: u32, width: u32, height: u32, levels: Vec<Vec<u8>>) -> Self {
        Self {
            format,
            width,
            height,
            depth: 0,
            layers: 0,
            faces: 1,
            scheme: 0,
            orientation: "",
            unpacked: levels.iter().map(|level| level.len() as u64).collect(),
            levels,
            shift: 0,
        }
    }

    /// The same levels packed with zstd.
    fn packed(mut self) -> Self {
        self.scheme = 2;
        for level in &mut self.levels {
            *level = compress_to_vec(level.as_slice(), CompressionLevel::Fastest);
        }
        self
    }

    fn write(&self) -> Vec<u8> {
        let mut keys = Vec::new();
        // a key nobody asks for stands before the one which is
        for (key, value) in [("KTXwriter", "a test"), ("KTXorientation", self.orientation)] {
            if value.is_empty() || self.orientation.is_empty() {
                continue;
            }
            let entry = format!("{key}\0{value}\0");
            keys.extend((entry.len() as u32).to_le_bytes());
            keys.extend(entry.bytes());
            keys.resize(keys.len().next_multiple_of(4), 0);
        }
        let start = 80 + 24 * self.levels.len();
        let mut at = (start + keys.len()) as u64;
        let mut starts = vec![0; self.levels.len()];
        for (place, level) in starts.iter_mut().zip(&self.levels).rev() {
            *place = at.wrapping_add(self.shift);
            at += level.len() as u64;
        }
        let mut file = b"\xabKTX 20\xbb\r\n\x1a\n".to_vec();
        for word in [
            self.format,
            1,
            self.width,
            self.height,
            self.depth,
            self.layers,
            self.faces,
            self.levels.len() as u32,
            self.scheme,
            0,
            0,
            if keys.is_empty() { 0 } else { start as u32 },
            keys.len() as u32,
            0,
            0,
            0,
            0,
        ] {
            file.extend(word.to_le_bytes());
        }
        for ((start, level), unpacked) in starts.iter().zip(&self.levels).zip(&self.unpacked) {
            for number in [*start, level.len() as u64, *unpacked] {
                file.extend(number.to_le_bytes());
            }
        }
        file.extend(keys);
        for level in self.levels.iter().rev() {
            file.extend(level);
        }
        file
    }
}

/// Data of a running count, different in each level.
fn counting(size: usize, start: u8) -> Vec<u8> {
    (0..size).map(|index| start.wrapping_add(index as u8)).collect()
}

/// A 16x16 image with its levels down to a block.
fn bc7_file() -> Ktx2 {
    Ktx2::new(
        145,
        16,
        16,
        vec![counting(16 * 16, 0), counting(4 * 16, 1), counting(16, 2)],
    )
}

/// Loads and checks that the description is that of the texture loaded.
fn load_whole(file: &[u8], options: &Options) -> Loaded {
    let loaded = load(file, None, options).unwrap();
    assert_eq!(describe(file, None, options).unwrap(), *loaded.texture.info());
    assert_eq!(
        loaded.texture.info().data_bytes(),
        loaded.texture.data().len() as u64
    );
    loaded
}

fn refused(file: &[u8]) -> Error {
    let options = Options::default();
    describe(file, Some("ktx2"), &options).expect_err("described");
    load(file, Some("ktx2"), &options).expect_err("loaded")
}

#[test]
fn a_bc7_file_and_its_levels() {
    let mut file = bc7_file();
    file.format = 146;
    let loaded = load_whole(&file.write(), &Options::default());
    let info = loaded.texture.info();
    assert_eq!(
        (info.container, info.format, info.width, info.height, info.levels),
        (Container::Ktx2, PixelFormat::Bc7, 16, 16, 3)
    );
    assert!(info.declared_srgb);
    assert_eq!(loaded.texture.data(), file.levels.concat());
    assert_eq!(loaded.warnings, []);
    // the levels past those too large for the game
    let options = Options {
        max_size: 8,
        ..Options::default()
    };
    let small = load_whole(&file.write(), &options);
    assert_eq!((small.texture.info().width, small.texture.info().levels), (8, 2));
    assert_eq!(small.texture.data(), file.levels[1..].concat());
}

#[test]
fn levels_packed_with_zstd() {
    let plain = vec![
        counting(32, 10),
        counting(8, 20),
        counting(8, 30),
        counting(8, 40),
    ];
    let file = Ktx2::new(133, 8, 8, plain.clone()).packed().write();
    let loaded = load_whole(&file, &Options::default());
    let info = loaded.texture.info();
    assert_eq!((info.format, info.declared_srgb), (PixelFormat::Bc1, false));
    assert_eq!(loaded.texture.data(), plain.concat());

    // two frames with a skipped one between them are one level, as for the library of zstd
    let level = counting(256, 3);
    let mut packed = compress_to_vec(&level[..100], CompressionLevel::Fastest);
    packed.extend([0x50, 0x2a, 0x4d, 0x18, 3, 0, 0, 0, 1, 2, 3]);
    packed.extend(compress_to_vec(&level[100..], CompressionLevel::Uncompressed));
    let mut frames = Ktx2::new(145, 16, 16, vec![packed]);
    (frames.scheme, frames.unpacked) = (2, vec![256]);
    let loaded = load_whole(&frames.write(), &Options::default());
    assert_eq!(loaded.texture.data(), level);
}

#[test]
fn a_level_which_does_not_unpack() {
    let mut file = Ktx2::new(141, 4, 4, vec![vec![0x55; 16]]);
    file.scheme = 2;
    let error = load(&file.write(), None, &Options::default()).unwrap_err();
    assert!(error.to_string().contains("can't be unpacked"), "{error}");
    // more or less in it than the index says
    for size in [15, 17] {
        file.levels = vec![compress_to_vec(
            counting(size, 0).as_slice(),
            CompressionLevel::Fastest,
        )];
        let error = load(&file.write(), None, &Options::default()).unwrap_err();
        assert!(
            matches!(
                error,
                Error::BadHeader {
                    container: Container::Ktx2,
                    ..
                }
            ),
            "{error}"
        );
    }
}

#[test]
fn the_formats() {
    use PixelFormat::*;
    for (number, format, srgb) in [
        (37, Rgba8, false),
        (43, Rgba8, true),
        (44, Rgba8, false),
        (50, Rgba8, true),
        (131, Bc1, false),
        (132, Bc1, true),
        (133, Bc1, false),
        (134, Bc1, true),
        (135, Bc2, false),
        (136, Bc2, true),
        (137, Bc3, false),
        (138, Bc3, true),
        (139, Bc4, false),
        (140, Bc4Signed, false),
        (141, Bc5, false),
        (142, Bc5Signed, false),
        (143, Bc6h, false),
        (144, Bc6hSigned, false),
        (145, Bc7, false),
        (146, Bc7, true),
    ] {
        let data = counting(format.level_bytes(4, 4) as usize, 0);
        let file = Ktx2::new(number, 4, 4, vec![data.clone()]).write();
        let options = Options {
            generate_mips: false,
            ..Options::default()
        };
        let loaded = load_whole(&file, &options);
        let info = loaded.texture.info();
        assert_eq!((info.format, info.declared_srgb), (format, srgb), "{number}");
        let expected = if matches!(number, 44 | 50) {
            [2, 1, 0, 3]
        } else {
            [0, 1, 2, 3]
        };
        assert_eq!(loaded.texture.data()[..4], expected, "{number}");
        // plain texels get the levels they lack
        let whole = load_whole(&file, &Options::default());
        assert_eq!(whole.texture.info().levels, if format == Rgba8 { 3 } else { 1 });
    }
}

#[test]
fn files_which_cannot_be_taken() {
    let broken = |change: fn(&mut Ktx2)| {
        let mut file = bc7_file();
        change(&mut file);
        refused(&file.write()).to_string()
    };
    let mut other = bc7_file().write();
    other[5] = b'1';
    assert!(matches!(refused(&other), Error::NotRecognised(_)));
    assert!(matches!(
        refused(&bc7_file().write()[..40]),
        Error::HeaderCutShort(Container::Ktx2)
    ));
    assert!(matches!(
        refused(&bc7_file().write()[..100]),
        Error::HeaderCutShort(Container::Ktx2)
    ));
    assert!(broken(|file| (file.format, file.scheme) = (0, 1)).contains("basis universal"));
    assert!(broken(|file| file.format = 0).contains("basis universal"));
    assert!(broken(|file| file.scheme = 1).contains("BasisLZ"));
    assert!(broken(|file| file.scheme = 3).contains("supercompression 3"));
    assert!(broken(|file| file.format = 147).contains("Vulkan format 147"));
    assert!(broken(|file| file.faces = 6).contains("cube map"));
    assert!(broken(|file| file.layers = 2).contains("array"));
    assert!(broken(|file| file.depth = 4).contains("volume"));
    assert!(broken(|file| file.height = 0).contains("16x0"));
    assert!(broken(|file| file.shift = 1000).contains("past the end"));
    assert!(broken(|file| file.shift = u64::MAX - 1000).contains("past the end"));
    assert!(broken(|file| file.levels[1].truncate(32)).contains("need 64 bytes"));
    // a packed level of another size than that of its texels
    assert!(broken(|file| (file.scheme, file.unpacked) = (2, vec![256, 64, 32])).contains("need 16 bytes"));
    assert!(broken(|file| file.levels = vec![vec![0; 256]; 33]).contains("33 mip levels"));
}

/// What small files can ask of the memory is known from their headers.
#[test]
fn packed_files_which_would_fill_the_memory() {
    // 60000x60000 of a colour, which zstd packs into next to nothing
    let mut bomb = Ktx2::new(146, 60_000, 60_000, vec![vec![0x28, 0xb5, 0x2f, 0xfd, 0, 0]]);
    (bomb.scheme, bomb.unpacked) = (2, vec![3_600_000_000]);
    let options = Options {
        max_size: u32::MAX,
        ..Options::default()
    };
    let error = load(&bomb.write(), None, &options).unwrap_err();
    assert!(matches!(error, Error::TooLarge { .. }), "{error}");
    assert!(thumbnail(&bomb.write(), None, 64, &options).is_err());
    // a frame which wants a window of a terabyte for sixteen bytes
    bomb = Ktx2::new(145, 4, 4, vec![vec![0x28, 0xb5, 0x2f, 0xfd, 0, 0xf0, 1, 0, 0]]);
    (bomb.scheme, bomb.unpacked) = (2, vec![16]);
    let error = load(&bomb.write(), None, &options).unwrap_err();
    assert!(error.to_string().to_lowercase().contains("window"), "{error}");
    // a level packed into more than it is
    bomb.levels = vec![vec![0; 100_000]];
    let error = load(&bomb.write(), None, &options).unwrap_err();
    assert!(
        error.to_string().contains("100000 bytes packed for 16"),
        "{error}"
    );
    // the largest numbers there are
    let mut huge = Ktx2::new(37, u32::MAX, u32::MAX, vec![vec![0; 64]]);
    for scheme in [0, 2] {
        huge.scheme = scheme;
        huge.unpacked = vec![u64::MAX];
        refused(&huge.write());
    }
}

#[test]
fn more_levels_than_the_image_has() {
    let file = Ktx2::new(145, 4, 4, vec![vec![0; 16]; 9]).write();
    let loaded = load_whole(&file, &Options::default());
    assert_eq!(loaded.texture.info().levels, 3);
    assert_eq!(
        loaded.warnings,
        [Warning::TooManyLevels {
            declared: 9,
            possible: 3
        }]
    );
}

/// Two rows of blocks: the first stored is red, the second blue.
fn red_over_blue(orientation: &'static str) -> Ktx2 {
    let red = [0x00, 0xf8, 0, 0, 0, 0, 0, 0];
    let blue = [0x1f, 0, 0, 0, 0, 0, 0, 0];
    Ktx2 {
        orientation,
        ..Ktx2::new(131, 4, 8, vec![[red, blue].concat()])
    }
}

#[test]
fn the_first_row_is_where_the_file_says() {
    let first = |orientation, dds_top_first| {
        let options = Options {
            dds_top_first,
            ..Options::default()
        };
        let file = red_over_blue(orientation).write();
        let data = load_whole(&file, &options).texture.into_data();
        // and the picture for people is always the right way up
        let top = thumbnail(&file, None, 8, &options).unwrap().rgba[..4].to_vec();
        let red_below = data[1] == 0xf8;
        assert_eq!(top == [255, 0, 0, 255], !red_below);
        red_below
    };
    // "rd": the row stored first is the top one, and goes to the end
    assert!(!first("rd", false) && !first("rd", true));
    assert!(first("ru", false) && first("ru", true));
    // one which doesn't say it goes by the option, as the dds files
    assert!(first("", false) && !first("", true));
    assert!(first("r", false) && first("xyz", false));
}

#[test]
fn rows_of_the_blocks_are_turned_too() {
    let mut file = Ktx2::new(
        131,
        4,
        8,
        vec![vec![
            0x11, 0x11, 0x22, 0x22, 0, 1, 2, 3, 0x33, 0x33, 0x44, 0x44, 0x10, 0x11, 0x12, 0x13,
        ]],
    );
    file.orientation = "rd";
    let turned = [
        0x33, 0x33, 0x44, 0x44, 0x13, 0x12, 0x11, 0x10, 0x11, 0x11, 0x22, 0x22, 3, 2, 1, 0,
    ];
    assert_eq!(
        load_whole(&file.write(), &Options::default()).texture.data(),
        turned
    );
    // of a level of two rows only those are swapped
    file = Ktx2::new(133, 2, 2, vec![vec![0x11, 0x11, 0x22, 0x22, 0, 1, 2, 3]]);
    file.orientation = "rd";
    let low = load_whole(&file.write(), &Options::default());
    assert_eq!(low.texture.data(), [0x11, 0x11, 0x22, 0x22, 1, 0, 2, 3]);
    // plain texels
    let rows: Vec<u8> = (1..7).flat_map(|value| [value; 4]).collect();
    file = Ktx2::new(37, 2, 3, vec![rows]);
    file.orientation = "rd";
    let plain = load_whole(&file.write(), &Options::default());
    let expected: Vec<u8> = [5, 6, 3, 4, 1, 2].iter().flat_map(|value| [*value; 4]).collect();
    assert_eq!(plain.texture.data()[..24], expected);
}

/// The alpha of bc2 to bc5, as the original turns it: a block of four rows of indices of 12 bits, 1 to 4.
#[test]
fn channels_are_turned() {
    let channel = [0xffu8, 0, 1, 0x20, 0, 3, 0x40, 0];
    let turned = [0xffu8, 0, 4, 0x30, 0, 2, 0x10, 0];
    let colour = [0x11u8, 0x11, 0x22, 0x22, 0, 1, 2, 3];
    let colour_turned = [0x11u8, 0x11, 0x22, 0x22, 3, 2, 1, 0];
    let explicit = [1u8, 0x10, 2, 0x20, 3, 0x30, 4, 0x40];
    let explicit_turned = [4u8, 0x40, 3, 0x30, 2, 0x20, 1, 0x10];
    for (format, stored, expected) in [
        (139, channel.to_vec(), turned.to_vec()),
        (137, [channel, colour].concat(), [turned, colour_turned].concat()),
        (
            135,
            [explicit, colour].concat(),
            [explicit_turned, colour_turned].concat(),
        ),
        (141, [channel, channel].concat(), [turned, turned].concat()),
    ] {
        let mut file = Ktx2::new(format, 4, 4, vec![stored]);
        file.orientation = "rd";
        let loaded = load_whole(&file.write(), &Options::default());
        assert_eq!(loaded.texture.data(), expected, "{format}");
    }
}

/// Mode 6 of BC7, a flat colour of 7 bits a channel.
fn bc7_flat([r, g, b, a]: [u128; 4]) -> [u8; 16] {
    let mut bits = 1 << 6;
    for (channel, value) in [r, g, b, a].into_iter().enumerate() {
        bits |= (value | value << 7) << (7 + channel * 14);
    }
    bits |= 3 << 63;
    bits.to_le_bytes()
}

#[test]
fn bc7_with_the_top_row_first() {
    let (red, blue) = (bc7_flat([127, 0, 0, 127]), bc7_flat([0, 0, 127, 127]));
    let mut file = Ktx2::new(146, 4, 8, vec![[red, blue].concat()]);
    file.orientation = "rd";
    // the blocks can't be turned over: taken as stored, with a warning, as in the original
    let loaded = load_whole(&file.write(), &Options::default());
    assert_eq!(loaded.warnings, [Warning::CannotFlip(PixelFormat::Bc7)]);
    assert_eq!(loaded.texture.data(), file.levels[0]);
    assert!(!loaded.texture.info().has_alpha);
    // but a thumbnail is the right way up, and so is a texture which has to be decoded
    let small = thumbnail(&file.write(), None, 8, &Options::default()).unwrap();
    assert_eq!(small.rgba[..4], [255, 1, 1, 255]);
    let options = Options {
        max_size: 4,
        ..Options::default()
    };
    let decoded = load_whole(&file.write(), &options);
    assert_eq!(decoded.warnings, [Warning::ScaledDown { width: 4, height: 8 }]);
    assert_eq!(decoded.texture.data()[..4], [1, 1, 255, 255]);
    // translucent blocks are found also when packed
    let glass = Ktx2::new(145, 4, 4, vec![bc7_flat([9, 9, 9, 50]).to_vec()]).packed();
    assert!(
        load_whole(&glass.write(), &Options::default())
            .texture
            .info()
            .has_alpha
    );
}

/// Mode 11 of BC6H, both ends of the three channels at the same 10 bits; 495 is the white of a screen, 693 is 64 times it.
fn bc6h_flat(ends: [u128; 3]) -> [u8; 16] {
    (0..6)
        .fold(3u128, |bits, end| bits | ends[end % 3] << (5 + end * 10))
        .to_le_bytes()
}

#[test]
fn thumbnails_of_hdr_pictures() {
    let (sun, grass) = (bc6h_flat([693; 3]), bc6h_flat([0, 462, 0]));
    let mut file = Ktx2::new(143, 4, 8, vec![[sun, grass].concat()]);
    file.orientation = "rd";
    for file in [file.write(), file.clone().packed().write()] {
        let small = thumbnail(&file, None, 8, &Options::default()).unwrap();
        assert_eq!(small.rgba[..4], [255; 4]);
        let [r, g, b, a] = *small.rgba.last_chunk().unwrap();
        assert!(r == 0 && b == 0 && a == 255 && (140..188).contains(&g), "{g}");
        // the card gets the blocks as they are
        let loaded = load_whole(&file, &Options::default());
        assert_eq!(loaded.texture.info().format, PixelFormat::Bc6h);
        // and a card without the format a picture with the light cut off
        let decoded = loaded.texture.decoded(ColorSpace::Srgb).unwrap();
        assert_eq!(decoded.info().levels, 4);
        assert_eq!(decoded.data()[..4], [255; 4]);
        assert_eq!(decoded.data()[16 * 4..17 * 4], [0, 188, 0, 255]);
    }
}

/// A file of the first format, with the levels each after its size.
fn ktx(format: u32, width: u32, height: u32, orientation: &str, levels: &[Vec<u8>]) -> Vec<u8> {
    let mut keys = Vec::new();
    if !orientation.is_empty() {
        let entry = format!("KTXorientation\0{orientation}\0");
        keys.extend((entry.len() as u32).to_le_bytes());
        keys.extend(entry.bytes());
        keys.resize(keys.len().next_multiple_of(4), 0);
    }
    let mut file = b"\xabKTX 11\xbb\r\n\x1a\n".to_vec();
    for word in [
        0x0403_0201,
        0,
        1,
        0,
        format,
        0x1908,
        width,
        height,
        0,
        0,
        1,
        levels.len() as u32,
        keys.len() as u32,
    ] {
        file.extend(word.to_le_bytes());
    }
    file.extend(keys);
    for level in levels {
        file.extend((level.len() as u32).to_le_bytes());
        file.extend(level);
        file.resize(file.len().next_multiple_of(4), 0);
    }
    file
}

#[test]
fn etc2_of_the_first_format() {
    // the individual kind: both halves of 15, 8, 0 of 15, brightened by 2; the alpha of 128 without modifiers
    let block = [128u8, 0, 0, 0, 0, 0, 0, 0, 0xff, 0x88, 0, 0, 0, 0, 0, 0];
    let dark = [255u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let levels = [
        [block, dark].concat(),
        block.to_vec(),
        block.to_vec(),
        block.to_vec(),
    ];
    let file = ktx(0x9278, 4, 8, "", &levels);
    let loaded = load_whole(&file, &Options::default());
    let info = loaded.texture.info();
    assert_eq!(
        (info.container, info.format, info.levels, info.has_alpha),
        (Container::Ktx, PixelFormat::Rgba8, 4, true)
    );
    assert_eq!(loaded.texture.data()[..4], [255, 138, 2, 128]);
    assert_eq!(loaded.texture.data()[7 * 16..][..4], [2, 2, 2, 255]);
    // turned over where the file says so
    let turned = load_whole(&ktx(0x9278, 4, 8, "S=r,T=d", &levels), &Options::default());
    assert_eq!(turned.texture.data()[..4], [2, 2, 2, 255]);
    let small = load_whole(
        &file,
        &Options {
            max_size: 4,
            ..Options::default()
        },
    );
    assert_eq!((small.texture.info().height, small.texture.info().levels), (4, 3));
    let picture = thumbnail(&file, None, 8, &Options::default()).unwrap();
    assert_eq!(picture.rgba[..4], [2, 2, 2, 255]);

    assert!(
        refused(&ktx(0x83f0, 4, 8, "", &levels))
            .to_string()
            .contains("0x83f0")
    );
    assert!(matches!(
        refused(&ktx(0x9278, 4, 16, "", &levels)),
        Error::DataCutShort { needed: 64, .. }
    ));
    assert!(matches!(
        refused(&file[..file.len() - 8]),
        Error::DataCutShort { .. }
    ));
}

/// Whatever the file is, the functions agree with each other and don't panic.
fn check(file: &[u8], options: &Options) {
    let described = describe(file, None, options);
    if let Ok(loaded) = load(file, None, options) {
        assert_eq!(described.unwrap(), *loaded.texture.info());
        loaded.texture.passes_alpha_test();
        let _ = loaded.texture.decoded(options.color).unwrap();
    }
    let _ = thumbnail(file, None, 16, options);
}

fn options() -> impl Strategy<Value = Options> {
    (1u32..100, any::<bool>(), any::<bool>()).prop_map(|(max_size, dds_top_first, generate_mips)| Options {
        max_size,
        dds_top_first,
        generate_mips,
        max_pixels: 1 << 16,
        ..Options::default()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn garbage(
        second in any::<bool>(),
        rest in prop::collection::vec(any::<u8>(), 0..400),
        options in options(),
    ) {
        let start: &[u8] = if second { b"\xabKTX 20\xbb\r\n\x1a\n" } else { b"\xabKTX 11\xbb\r\n\x1a\n" };
        check(&[start, &rest].concat(), &options);
    }

    /// Files right in all but the bytes changed.
    #[test]
    fn damaged_files(
        format in prop::sample::select(vec![37u32, 50, 131, 135, 137, 140, 141, 143, 144, 146]),
        width in 1u32..40,
        height in 1u32..40,
        count in 1u32..8,
        packed in any::<bool>(),
        orientation in prop::sample::select(vec!["", "rd", "ru"]),
        changes in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..4),
        cut in prop::option::of(any::<prop::sample::Index>()),
        options in options(),
    ) {
        let bytes = |level: u32| {
            let (width, height) = ((width >> level).max(1), (height >> level).max(1));
            let blocks = (width.div_ceil(4) * height.div_ceil(4)) as usize;
            match format {
                37 | 50 => (width * height * 4) as usize,
                131 | 140 => blocks * 8,
                _ => blocks * 16,
            }
        };
        let levels = (0..count).map(|level| counting(bytes(level), level as u8)).collect();
        let mut file = Ktx2::new(format, width, height, levels);
        file.orientation = orientation;
        let file = if packed { file.packed() } else { file };
        let mut file = file.write();
        prop_assert!(load(&file, None, &options).is_ok());
        for (at, value) in changes {
            let at = at.index(file.len());
            file[at] = value;
        }
        if let Some(cut) = cut {
            file.truncate(cut.index(file.len()));
        }
        check(&file, &options);
    }

    #[test]
    fn files_of_the_first_format(
        format in prop::sample::select(vec![0x8d64u32, 0x9274, 0x9277, 0x9278]),
        width in 1u32..40,
        height in 1u32..40,
        levels in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..1700), 1..4),
        options in options(),
    ) {
        check(&ktx(format, width, height, "S=r,T=d", &levels), &options);
    }
}

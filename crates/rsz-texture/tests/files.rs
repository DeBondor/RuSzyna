// SPDX-License-Identifier: MPL-2.0
//! Whole files, all written here.

use proptest::prelude::*;
use rsz_texture::*;

const RED: [u8; 8] = [0x00, 0xf8, 0, 0, 0, 0, 0, 0];
const BLUE: [u8; 8] = [0x1f, 0, 0, 0, 0, 0, 0, 0];

/// The header of a dds file.
struct Dds {
    width: u32,
    height: u32,
    levels: u32,
    /// Flags, code, bits and masks.
    format: [u32; 7],
    faces: u32,
    extended: Option<[u32; 5]>,
}

impl Dds {
    fn code(code: &[u8; 4], width: u32, height: u32, levels: u32) -> Self {
        let format = [4, u32::from_le_bytes(*code), 0, 0, 0, 0, 0];
        Self {
            width,
            height,
            levels,
            format,
            faces: 0,
            extended: None,
        }
    }

    fn dxgi(format: u32, width: u32, height: u32, levels: u32) -> Self {
        Self {
            extended: Some([format, 3, 0, 1, 0]),
            ..Self::code(b"DX10", width, height, levels)
        }
    }

    fn with(&self, data: &[u8]) -> Vec<u8> {
        let mut words = vec![124, 0x1007, self.height, self.width, 0, 0, self.levels];
        words.extend([0; 11]);
        words.push(32);
        words.extend(self.format);
        words.extend([0x1000, self.faces, 0, 0, 0]);
        words.extend(self.extended.iter().flatten());
        let mut file = b"DDS ".to_vec();
        file.extend(words.iter().flat_map(|word| word.to_le_bytes()));
        file.extend_from_slice(data);
        file
    }
}

/// Loads and checks that the description is that of the texture loaded.
fn load_dds(file: &[u8], options: &Options) -> Loaded {
    let loaded = load(file, Some("dds"), options).unwrap();
    assert_eq!(
        describe(file, Some("dds"), options).unwrap(),
        *loaded.texture.info()
    );
    assert_eq!(
        loaded.texture.info().data_bytes(),
        loaded.texture.data().len() as u64
    );
    loaded
}

#[test]
fn compressed_blocks_stay_as_they_are() {
    for (code, format, block, has_alpha) in [
        (b"DXT1", PixelFormat::Bc1, 8, false),
        (b"DXT3", PixelFormat::Bc2, 16, true),
        (b"DXT5", PixelFormat::Bc3, 16, true),
        (b"ATI1", PixelFormat::Bc4, 8, false),
        (b"BC4U", PixelFormat::Bc4, 8, false),
        (b"BC4S", PixelFormat::Bc4Signed, 8, false),
        (b"ATI2", PixelFormat::Bc5, 16, false),
        (b"BC5S", PixelFormat::Bc5Signed, 16, false),
    ] {
        // 8x4, 4x2, 2x1, 1x1
        let data: Vec<u8> = (0..5 * block).map(|byte| byte as u8).collect();
        let loaded = load_dds(&Dds::code(code, 8, 4, 4).with(&data), &Options::default());
        let info = loaded.texture.info();
        assert_eq!((info.format, info.levels, info.has_alpha), (format, 4, has_alpha));
        assert_eq!(loaded.texture.data(), data);
        assert_eq!(loaded.warnings, []);
        let last = loaded.texture.level(0, 3).unwrap();
        assert_eq!(
            (last.width, last.height, last.bytes_per_row, last.rows),
            (1, 1, block as u32, 1)
        );
        assert_eq!(last.data, &data[4 * block..]);
    }
}

#[test]
fn extended_formats() {
    for (number, format, srgb) in [
        (71, PixelFormat::Bc1, false),
        (72, PixelFormat::Bc1, true),
        (74, PixelFormat::Bc2, false),
        (78, PixelFormat::Bc3, true),
        (80, PixelFormat::Bc4, false),
        (81, PixelFormat::Bc4Signed, false),
        (83, PixelFormat::Bc5, false),
        (84, PixelFormat::Bc5Signed, false),
        (95, PixelFormat::Bc6h, false),
        (96, PixelFormat::Bc6hSigned, false),
        (97, PixelFormat::Bc7, false),
        (98, PixelFormat::Bc7, false),
        (99, PixelFormat::Bc7, true),
    ] {
        let data = vec![1; format.block_bytes() as usize];
        let loaded = load_dds(&Dds::dxgi(number, 4, 4, 1).with(&data), &Options::default());
        let info = loaded.texture.info();
        assert_eq!((info.format, info.declared_srgb, info.levels), (format, srgb, 1));
        assert_eq!(loaded.texture.data(), data);
    }
    for (number, texel, expected) in [
        (28, &[1u8, 2, 3, 4][..], [1, 2, 3, 4]),
        (87, &[1, 2, 3, 4], [3, 2, 1, 4]),
        (88, &[1, 2, 3, 4], [3, 2, 1, 255]),
        (61, &[9], [9, 0, 0, 255]),
        (49, &[9, 8], [9, 8, 0, 255]),
        (65, &[9], [0, 0, 0, 9]),
        (85, &[0, 0xf8], [255, 0, 0, 255]),
        (86, &[0, 0x7c], [255, 0, 0, 0]),
        (115, &[0x34, 0x12], [0x22, 0x33, 0x44, 0x11]),
        (24, &[0xff, 3, 0, 0], [255, 0, 0, 0]),
        // halves: 1, 0.5 of linear light, 0, 1
        (10, &[0, 0x3c, 0, 0x38, 0, 0, 0, 0x3c], [255, 188, 0, 255]),
    ] {
        let loaded = load_dds(&Dds::dxgi(number, 1, 1, 1).with(texel), &Options::default());
        assert_eq!(loaded.texture.data(), expected, "{number}");
    }
    let refused = |dds: Dds| {
        load(&dds.with(&[0; 64]), None, &Options::default())
            .unwrap_err()
            .to_string()
    };
    assert!(refused(Dds::dxgi(3, 1, 1, 1)).contains("DXGI format 3"));
    assert!(
        refused(Dds {
            extended: Some([98, 3, 0, 2, 0]),
            ..Dds::dxgi(98, 4, 4, 1)
        })
        .contains("array")
    );
    assert!(
        refused(Dds {
            extended: Some([98, 4, 0, 1, 0]),
            ..Dds::dxgi(98, 4, 4, 1)
        })
        .contains("volume")
    );
    assert!(refused(Dds::code(b"PVRT", 4, 4, 1)).contains("PVRT"));
}

#[test]
fn alpha_of_bc7_is_looked_for() {
    // mode 6: alpha ends in the bits 49 to 62
    let opaque = (1u128 << 6 | 0x3fff << 49).to_le_bytes();
    let translucent = (1u128 << 6 | 0x7f << 49).to_le_bytes();
    let has_alpha = |blocks: &[u8], mode: u32| {
        let dds = Dds {
            extended: Some([98, 3, 0, 1, mode]),
            ..Dds::dxgi(98, 8, 4, 1)
        };
        load_dds(&dds.with(blocks), &Options::default())
            .texture
            .info()
            .has_alpha
    };
    assert!(!has_alpha(&opaque.repeat(2), 0));
    assert!(has_alpha(&[opaque, translucent].concat(), 0));
    // the header knows
    assert!(!has_alpha(&translucent.repeat(2), 3));
    assert!(has_alpha(&opaque.repeat(2), 1));
    // the level of 256x256 is looked at, not the largest: 128x128 blocks, then 64x64
    let mut data = translucent.repeat(128 * 128);
    data.extend(opaque.repeat(64 * 64));
    let info = describe(&Dds::dxgi(98, 512, 512, 2).with(&data), None, &Options::default()).unwrap();
    assert!(!info.has_alpha);
}

#[test]
fn plain_texels_get_mip_levels() {
    let bgra = [0x41, 0, 32, 0xff_0000, 0xff00, 0xff, 0xff00_0000];
    let dds = Dds {
        format: bgra,
        ..Dds::code(&[0; 4], 4, 2, 0)
    };
    let loaded = load_dds(&dds.with(&[1, 2, 3, 4].repeat(8)), &Options::default());
    let info = loaded.texture.info();
    assert_eq!(
        (info.format, info.levels, info.has_alpha),
        (PixelFormat::Rgba8, 3, true)
    );
    assert_eq!(loaded.texture.data(), [3, 2, 1, 4].repeat(8 + 2 + 1));
    let options = Options {
        generate_mips: false,
        ..Options::default()
    };
    assert_eq!(
        load_dds(&dds.with(&[1, 2, 3, 4].repeat(8)), &options)
            .texture
            .info()
            .levels,
        1
    );
    // levels of the file are kept
    let dds = Dds { levels: 2, ..dds };
    let data = [[1, 2, 3, 4].repeat(8), [5, 6, 7, 8].repeat(2)].concat();
    let loaded = load_dds(&dds.with(&data), &Options::default());
    assert_eq!(loaded.texture.level(0, 1).unwrap().data, [7, 6, 5, 8].repeat(2));
    assert_eq!(loaded.texture.info().levels, 2);
    // grey, with alpha and without
    let grey = Dds {
        format: [0x2_0000, 0, 8, 0xff, 0, 0, 0],
        ..Dds::code(&[0; 4], 1, 1, 1)
    };
    assert_eq!(
        load_dds(&grey.with(&[7]), &Options::default()).texture.data(),
        [7, 7, 7, 255]
    );
    let grey = Dds {
        format: [0x2_0001, 0, 16, 0xff, 0, 0, 0xff00],
        ..grey
    };
    assert_eq!(
        load_dds(&grey.with(&[7, 8]), &Options::default()).texture.data(),
        [7, 7, 7, 8]
    );
}

#[test]
fn a_chain_cut_short_or_too_long() {
    let data = RED.repeat(4 + 1 + 1);
    let loaded = load_dds(&Dds::code(b"DXT1", 8, 8, 4).with(&data), &Options::default());
    assert_eq!(loaded.texture.info().levels, 3);
    assert_eq!(loaded.warnings, [Warning::LevelsMissing { declared: 4, held: 3 }]);
    let loaded = load_dds(
        &Dds::code(b"DXT1", 8, 8, 40).with(&RED.repeat(50)),
        &Options::default(),
    );
    assert_eq!(loaded.texture.info().levels, 4);
    assert_eq!(
        loaded.warnings,
        [Warning::TooManyLevels {
            declared: 40,
            possible: 4
        }]
    );
    let error = load(
        &Dds::code(b"DXT1", 8, 8, 4).with(&RED.repeat(3)),
        None,
        &Options::default(),
    )
    .unwrap_err();
    assert!(
        matches!(
            error,
            Error::DataCutShort {
                needed: 32,
                found: 24,
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn large_levels_are_skipped() {
    let data = [RED.repeat(4 * 2), BLUE.repeat(2), BLUE.repeat(2)].concat();
    let options = Options {
        max_size: 8,
        ..Options::default()
    };
    let loaded = load_dds(&Dds::code(b"DXT1", 16, 8, 3).with(&data), &options);
    let info = loaded.texture.info();
    assert_eq!((info.width, info.height, info.levels), (8, 4, 2));
    assert_eq!((info.stored_width, info.stored_height), (16, 8));
    assert_eq!(loaded.texture.data(), BLUE.repeat(3));
    // no level fits: the last one is scaled down
    let options = Options {
        max_size: 2,
        ..Options::default()
    };
    let loaded = load_dds(&Dds::code(b"DXT1", 16, 8, 2).with(&data), &options);
    let info = loaded.texture.info();
    assert_eq!(
        (info.format, info.width, info.height, info.levels),
        (PixelFormat::Rgba8, 2, 1, 2)
    );
    assert_eq!(loaded.texture.data(), [0, 0, 255, 255].repeat(3));
    assert_eq!(loaded.warnings, [Warning::ScaledDown { width: 8, height: 4 }]);
}

#[test]
fn cube_maps() {
    // two levels for each face, the faces told apart by their first byte
    let data: Vec<u8> = (0..6u8)
        .flat_map(|face| [[face; 8], [face + 10; 8]].concat())
        .collect();
    let legacy = Dds {
        faces: 0xfe00,
        ..Dds::code(b"DXT1", 4, 4, 2)
    };
    let extended = Dds {
        extended: Some([71, 3, 4, 1, 0]),
        ..Dds::dxgi(71, 4, 4, 2)
    };
    for dds in [legacy, extended] {
        let options = Options {
            dds_top_first: true,
            ..Options::default()
        };
        let texture = load_dds(&dds.with(&data), &options).texture;
        assert_eq!(texture.info().shape, Shape::Cube);
        assert_eq!(texture.data(), data);
        for face in 0..6 {
            assert_eq!(texture.level(face, 1).unwrap().data, [face as u8 + 10; 8]);
        }
        assert!(texture.level(6, 0).is_none());
        // the first level left out of every face
        let texture = load_dds(
            &dds.with(&data),
            &Options {
                max_size: 2,
                ..options.clone()
            },
        )
        .texture;
        assert_eq!(
            texture.data(),
            (10..16u8).flat_map(|face| [face; 8]).collect::<Vec<_>>()
        );
        let decoded = texture.decoded(ColorSpace::Srgb).unwrap();
        assert_eq!(
            (decoded.info().levels, decoded.data().len()),
            (2, 6 * (4 + 1) * 4)
        );
        assert!(load(&dds.with(&data[..95]), None, &options).is_err());
    }
    let partial = Dds {
        faces: 0x0600,
        ..Dds::code(b"DXT1", 4, 4, 2)
    };
    assert!(load(&partial.with(&data), None, &Options::default()).is_err());
}

#[test]
fn top_first_dds_files_are_turned_over() {
    let options = Options {
        dds_top_first: true,
        ..Options::default()
    };
    let data = [RED, BLUE, BLUE].concat();
    let loaded = load_dds(&Dds::code(b"DXT1", 4, 8, 2).with(&data), &options);
    assert_eq!(loaded.texture.data(), [BLUE, RED, BLUE].concat());
    let loaded = load_dds(&Dds::dxgi(98, 4, 4, 1).with(&[2; 16]), &options);
    assert_eq!(loaded.warnings, [Warning::CannotFlip(PixelFormat::Bc7)]);
    let plain = load_dds(&Dds::dxgi(28, 1, 2, 1).with(&[1, 1, 1, 1, 2, 2, 2, 2]), &options);
    assert_eq!(plain.texture.level(0, 0).unwrap().data, [2, 2, 2, 2, 1, 1, 1, 1]);
}

/// The same picture (top row red, bottom row green and blue) in every kind of file has the same data.
#[test]
fn every_kind_of_file_begins_with_the_bottom_row() {
    let (red, green, blue) = ([255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]);
    let top_first = [red, red, green, blue].concat();
    let bottom_first = [green, blue, red, red].concat();
    let png = Image {
        width: 2,
        height: 2,
        rgba: top_first.clone(),
    }
    .to_png()
    .unwrap();
    let bgr = |texels: &[u8]| -> Vec<u8> { texels.chunks(4).flat_map(|t| [t[2], t[1], t[0]]).collect() };

    let mut tga = vec![0u8; 18];
    (tga[2], tga[12], tga[14], tga[16]) = (2, 2, 2, 24);
    let mut tga_top = tga.clone();
    tga_top[17] = 0x20;
    tga.extend(bgr(&bottom_first));
    tga_top.extend(bgr(&top_first));

    let mut tex = b"RGBA\x02\0\0\0\x02\0\0\0".to_vec();
    tex.extend(&bottom_first);

    for (extension, file, has_alpha) in [
        ("png", png, true),
        ("tga", tga, false),
        ("tga", tga_top, false),
        ("tex", tex, true),
    ] {
        let options = Options::default();
        let loaded = load(&file, Some(extension), &options).unwrap();
        assert_eq!(loaded.warnings, []);
        assert_eq!(
            loaded.texture.level(0, 0).unwrap().data,
            bottom_first,
            "{extension}"
        );
        assert_eq!(loaded.texture.info().levels, 2);
        assert_eq!(loaded.texture.info().has_alpha, has_alpha);
        assert_eq!(
            describe(&file, Some(extension), &options).unwrap(),
            *loaded.texture.info()
        );
        // and for people the top row comes first
        assert_eq!(
            thumbnail(&file, Some(extension), 64, &options).unwrap().rgba,
            top_first
        );
    }
}

fn png(width: u32, height: u32, texels: &[u8], color: image::ExtendedColorType) -> Vec<u8> {
    use image::ImageEncoder;
    let mut file = Vec::new();
    image::codecs::png::PngEncoder::new(&mut file)
        .write_image(texels, width, height, color)
        .unwrap();
    file
}

#[test]
fn channels_of_png_files() {
    use image::ExtendedColorType::*;
    let options = Options::default();
    for (texels, color, expected, has_alpha) in [
        (&[7u8, 8, 9][..], Rgb8, [7, 8, 9, 255], false),
        (&[7, 8, 9, 10], Rgba8, [7, 8, 9, 10], true),
        (&[7], L8, [7, 7, 7, 255], false),
        // as in the original, grey pictures are opaque
        (&[7, 100], La8, [7, 7, 7, 255], false),
    ] {
        let texture = load(&png(1, 1, texels, color), Some("png"), &options)
            .unwrap()
            .texture;
        assert_eq!(
            (texture.data(), texture.info().has_alpha),
            (&expected[..], has_alpha)
        );
    }
}

#[test]
fn jpg_files() {
    let mut file = Vec::new();
    let texels: Vec<u8> = (0..32)
        .flat_map(|y| [if y < 16 { [250u8, 0, 0] } else { [0, 0, 250] }; 32])
        .flatten()
        .collect();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 95)
        .encode(&texels, 32, 32, image::ExtendedColorType::Rgb8)
        .unwrap();
    // the extension lies, as it does in some add-ons
    let texture = load(&file, Some("bmp"), &Options::default()).unwrap().texture;
    assert_eq!(
        (texture.info().container, texture.info().levels),
        (Container::Jpeg, 6)
    );
    assert!(
        texture.data()[2] > 230 && texture.data()[0] < 20,
        "blue is at the bottom: {:?}",
        &texture.data()[..4]
    );
    assert_eq!(
        describe(&file, None, &Options::default()).unwrap(),
        *texture.info()
    );
}

#[test]
fn large_images_are_scaled_down_unless_raw() {
    let file = png(64, 16, &[50; 64 * 16 * 3], image::ExtendedColorType::Rgb8);
    let options = Options {
        max_size: 16,
        ..Options::default()
    };
    let loaded = load(&file, None, &options).unwrap();
    let info = loaded.texture.info();
    assert_eq!(
        (info.width, info.height, info.levels, info.stored_width),
        (16, 4, 5, 64)
    );
    assert_eq!(
        loaded.warnings,
        [Warning::ScaledDown {
            width: 64,
            height: 16
        }]
    );
    assert_eq!(describe(&file, None, &options).unwrap(), *info);
    let raw = options.with_traits(TextureName::parse("a.png:r").unwrap().traits);
    assert_eq!(load(&file, None, &raw).unwrap().texture.info().width, 64);
}

#[test]
fn thumbnails() {
    // the level of 32x32 is blue, the larger one red; the blocks of the bottom rows come first
    let data = [RED.repeat(16 * 16), BLUE.repeat(8 * 4), RED.repeat(8 * 4)].concat();
    let file = Dds::code(b"DXT1", 64, 64, 2).with(&data);
    let small = thumbnail(&file, Some("dds"), 32, &Options::default()).unwrap();
    assert_eq!((small.width, small.height), (32, 32));
    assert_eq!(small.rgba[..4], [255, 0, 0, 255]);
    assert_eq!(small.rgba[32 * 31 * 4..][..4], [0, 0, 255, 255]);
    let smaller = thumbnail(&file, Some("dds"), 10, &Options::default()).unwrap();
    assert_eq!((smaller.width, smaller.height), (10, 10));
    assert_eq!(smaller.rgba[..4], [255, 0, 0, 255]);
    // one of more than asked for isn't enlarged
    assert_eq!(
        thumbnail(&file, Some("dds"), 1000, &Options::default())
            .unwrap()
            .width,
        64
    );
    // BC6H of a reserved mode is black
    let hdr = thumbnail(
        &Dds::dxgi(95, 4, 4, 1).with(&[0x13; 16]),
        None,
        32,
        &Options::default(),
    );
    assert_eq!(hdr.unwrap().rgba, [0, 0, 0, 255].repeat(16));
    let cube = Dds {
        faces: 0xfe00,
        ..Dds::code(b"DXT1", 4, 4, 1)
    };
    let first = thumbnail(
        &cube.with(&[RED, BLUE, BLUE, BLUE, BLUE, BLUE].concat()),
        None,
        32,
        &Options::default(),
    );
    assert_eq!(first.unwrap().rgba, [255, 0, 0, 255].repeat(16));
}

/// Small files which claim to be huge are refused with an error, not with an attempt to take the memory.
#[test]
fn hostile_sizes() {
    let huge = u32::MAX;
    let options = Options {
        max_size: u32::MAX,
        max_pixels: u64::MAX,
        ..Options::default()
    };
    let mut files = vec![
        Dds::code(b"DXT1", huge, huge, 32).with(&[0; 64]),
        Dds::dxgi(98, huge, huge, huge).with(&[0; 64]),
        Dds::dxgi(28, huge, huge, 1).with(&[0; 64]),
        Dds {
            faces: 0xfe00,
            ..Dds::code(b"DXT5", huge, huge, 1)
        }
        .with(&[0; 64]),
        [b"RGBA".to_vec(), vec![255; 8], vec![0; 64]].concat(),
    ];
    for kind in [2, 10] {
        let mut tga = vec![0u8; 100];
        tga[2] = kind;
        tga[12..16].fill(255);
        tga[16] = 32;
        files.push(tga);
    }
    let mut bitmap = b"BM\0\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0".to_vec();
    bitmap.extend([255, 255, 255, 0x7f, 255, 255, 255, 0x7f, 1, 0, 32, 0]);
    bitmap.extend([0; 90]);
    files.push(bitmap);
    let mut picture = png(1, 1, &[0; 3], image::ExtendedColorType::Rgb8);
    picture[16..24].copy_from_slice(&[0x7f, 255, 255, 255, 0x7f, 255, 255, 255]);
    files.push(picture);
    for (index, file) in files.iter().enumerate() {
        let extension = if file.starts_with(b"RGBA") { "tex" } else { "tga" };
        for options in [&options, &Options::default()] {
            load(file, Some(extension), options).expect_err(&format!("file {index}"));
            thumbnail(file, Some(extension), 64, options).expect_err(&format!("file {index}"));
        }
    }
    // a true but large picture against the limit
    let file = png(300, 300, &[0; 300 * 300], image::ExtendedColorType::L8);
    let error = load(
        &file,
        None,
        &Options {
            max_pixels: 1000,
            ..Options::default()
        },
    )
    .unwrap_err();
    assert!(matches!(error, Error::TooLarge { limit: 1000, .. }), "{error}");
}

#[test]
fn errors_name_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("broken.dds");
    std::fs::write(&path, b"no texture").unwrap();
    let error = load_file(&path, &Options::default()).unwrap_err();
    assert!(error.to_string().contains("broken.dds"), "{error}");
    assert!(matches!(error.source, Error::NotRecognised(_)));
    std::fs::write(&path, b"DDS abc").unwrap();
    assert!(matches!(
        describe_file(&path, &Options::default()).unwrap_err().source,
        Error::HeaderCutShort(_)
    ));
    std::fs::write(&path, Dds::code(b"DXT1", 4, 4, 1).with(&RED)).unwrap();
    assert_eq!(thumbnail_file(&path, 8, &Options::default()).unwrap().width, 4);
    assert!(matches!(
        load_file(&folder.path().join("none.dds"), &Options::default())
            .unwrap_err()
            .source,
        Error::Io(_)
    ));
}

/// Whatever the file is, the functions agree with each other and don't panic.
fn check(file: &[u8], extension: &str, options: &Options) {
    let described = describe(file, Some(extension), options);
    if let Ok(loaded) = load(file, Some(extension), options) {
        let texture = loaded.texture;
        assert_eq!(described.unwrap(), *texture.info());
        texture.passes_alpha_test();
        for layer in 0..texture.info().shape.layers() {
            for level in 0..texture.info().levels {
                assert!(texture.level(layer, level).is_some());
                let _ = texture.decode(layer, level).unwrap();
            }
        }
        let _ = texture.decoded(options.color);
    }
    let _ = thumbnail(file, Some(extension), 16, options);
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
        start in prop::sample::select(vec![&b""[..], b"DDS ", b"BM", b"\x89PNG\r\n\x1a\n", b"\xff\xd8\xff", b"RGB ", b"RGBA"]),
        rest in prop::collection::vec(any::<u8>(), 0..400),
        extension in prop::sample::select(vec!["dds", "tga", "png", "bmp", "jpg", "tex", ""]),
        options in options(),
    ) {
        check(&[start, &rest].concat(), extension, &options);
    }

    #[test]
    fn dds_files(
        width in 0u32..70,
        height in 0u32..70,
        levels in 0u32..9,
        code in prop::sample::select(vec![b"DXT1", b"DXT3", b"DXT5", b"ATI1", b"BC4S", b"ATI2", b"BC5S", b"DX10"]),
        number in prop_oneof![60u32..100, prop::sample::select(vec![24u32, 28, 49, 115, 191])],
        flags in prop::sample::select(vec![0u32, 4]),
        mode in 0u32..5,
        faces in prop::sample::select(vec![0u32, 0xfe00]),
        data in prop::collection::vec(any::<u8>(), 0..12000),
        options in options(),
    ) {
        let extended = (code == b"DX10").then_some([number, 3, flags, 1, mode]);
        let dds = Dds { faces, extended, ..Dds::code(code, width, height, levels) };
        check(&dds.with(&data), "dds", &options);
    }

    #[test]
    fn headers_of_the_others(
        head in prop::collection::vec(any::<u8>(), 18),
        kind in prop::sample::select(vec![1u8, 2, 3, 9, 10, 11]),
        bits in prop::sample::select(vec![4u8, 8, 8, 15, 16, 24, 32]),
        size in (0u8..40, 0u8..40),
        bitmap in any::<bool>(),
        header in prop::sample::select(vec![12u32, 40, 56, 108, 124]),
        compression in prop::sample::select(vec![0u32, 0, 1, 2, 3]),
        data in prop::collection::vec(any::<u8>(), 0..6000),
        options in options(),
    ) {
        let mut file = head;
        if bitmap {
            file.clear();
            file.extend(b"BM");
            file.extend([0; 8]);
            file.extend((14 + header + 80).to_le_bytes());
            file.extend(header.to_le_bytes());
            if header == 12 {
                file.extend([size.0, 0, size.1, 0, 1, 0, bits, 0]);
            } else {
                file.extend([size.0, 0, 0, 0, size.1, 0, 0, 0, 1, 0, bits, 0]);
                file.extend(compression.to_le_bytes());
                file.extend([0; 20]);
                file.extend([0, 0xf8, 0, 0, 0xe0, 7, 0, 0, 0x1f, 0, 0, 0]);
            }
        } else {
            file[1] &= 1;
            file[2] = kind;
            file[5] = 0;
            file[6] = 0;
            file[12..16].copy_from_slice(&[size.0, 0, size.1, 0]);
            file[16] = bits;
        }
        file.extend(data);
        check(&file, "tga", &options);
    }
}

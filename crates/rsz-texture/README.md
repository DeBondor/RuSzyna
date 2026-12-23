# rsz-texture

Reads the textures of the game into data a graphics card takes directly: `.dds`, `.ktx2`, `.ktx`, `.tga`, `.png`, `.jpg`, `.bmp` and the
old `.tex`. It follows `model/Texture.cpp` of the original in what is accepted, how pictures are oriented and which are
translucent.

```rust
use rsz_texture::{ColorSpace, GpuCaps, Options, load_file, thumbnail_file};

let loaded = load_file(path, &Options { max_size: 8192, ..Options::default() })?;
for warning in &loaded.warnings { /* tell the author of the add-on */ }
// wgpu wants compressed textures of whole blocks: the few others are decoded
let texture = loaded.texture.for_gpu(GpuCaps { compressed: true, unaligned: false }, ColorSpace::Srgb)?;
// texture.info(): format, size, levels, cube or flat, has_alpha
// texture.data(): all levels, TextureDataOrder::LayerMajor of wgpu

let png = thumbnail_file(path, 256, &Options::default())?.to_png()?; // for the launcher, the top row first
```

- **Orientation.** The data begins with the bottom row of the picture, which is `v = 0` of the models. Upload it as it is
  and use the coordinates of the models as they are, also with wgpu. Only `Image`s from `thumbnail` begin with the top row.
- **KTX2:** the levels as they are or packed with zstd, BC1 to BC7 and plain RGBA and BGRA. The file says itself whether its
  first row is the top one; one which doesn't goes by `Options::dds_top_first`. Of `.ktx` only ETC1 and ETC2 are read, as in
  the original, and always decoded, since graphics cards of computers don't take them.
- **Formats.** BC1 to BC7 stay compressed, the rest becomes RGBA8. sRGB or linear is the choice of the material
  (`Options::color` matters only to generated levels); BC4, BC5 and BC6H are always linear.
- **Mip levels** of the file are used; plain texels without any get a chain, averaged in linear light. A compressed texture
  with one level stays so; `Texture::decoded` gives it a chain as RGBA8.
- **Light beyond white** (BC6H, floating point): cut off at white when decoded to RGBA8. A thumbnail draws the brightness in
  instead, so that the brightest place of the picture becomes white.
- **Headers only:** `describe`, `describe_file`. The result equals the `info()` of the loaded texture.
- **Names:** `TextureName::parse` takes `path/skin.bmp:st|other` apart; `EXTENSIONS` is the order files are looked for in.
- **Damaged files:** an image of which at least a half is there is shown with a warning, any other is an error. Sizes are
  compared with the length of the file, and with `Options::max_pixels`, before memory is taken. A level packed with zstd is
  unpacked into the size its image needs and not a byte more, however much its frame promises; a frame may ask for a window no
  larger than the level (or 8 MB). A `.ktx2` with any level missing or wrong is refused, as in the original.

`cargo run -p rsz-texture --example thumbnail -- skin.dds small.png 256` describes a file and makes a picture of it.

## Differences from the original

- More is accepted: BC4, BC5, BC6H, plain texels (also of 16 and 32 bits a channel) and cube maps in `.dds`; run length
  encoded `.bmp`; 15/16 bit, grey and colour-mapped `.tga`; a mip count of 0 (taken as 1). The kind of a file is told by its
  content, so a png named `.dds` loads.
- A compressed texture with no level within `max_size` is decoded and scaled down instead of being refused. PNG, JPG and BMP
  are scaled down as well, not only TGA.
- BC6H and BC7 with the top row first can't be turned over and are taken as stored, with a warning, as in the original; but a
  thumbnail, and a texture decoded to be scaled down, is the right way up.
- With `dds_top_first` levels of a single row of blocks are turned over too (the original leaves them).

## Tests

`cargo test -p rsz-texture`; the decoders are compared with the crates `bcdec_rs` and `texture2ddecoder` on random blocks.
`tests/khronos.rs` has the cases of `test_ktx2.cpp` and what a hostile file may try. On the installed game:
`cargo test --release -p rsz-texture --test installation -- --ignored --nocapture`.

## Missing

- Basis universal in `.ktx2` (BasisLZ and UASTC), zlib, arrays, volumes and cube maps of it: refused, as in the original. No
  `.ktx2` made by another program was at hand: all those of the tests are written by the tests.
- Of `.dds`: arrays, volumes, cube maps without all the faces, the YUV and the signed plain layouts.
- Right-to-left `.tga` are read as left-to-right, as in the original.
- Compressing: textures which have to be decoded take 4 to 8 times the memory.
- Sharpening for the trait `#` (it is only reported), streaming and the cache of textures: the matter of the renderer.

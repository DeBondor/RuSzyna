// SPDX-License-Identifier: MPL-2.0
//! Describes a texture and writes a small picture of it: `thumbnail skin.dds small.png 256`.

use std::error::Error;
use std::path::Path;

use rsz_texture::{Options, describe_file, thumbnail_file};

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [from, to, side] = arguments.as_slice() else {
        return Err("usage: thumbnail <texture> <png> <longest side>".into());
    };
    let options = Options::default();
    println!("{:#?}", describe_file(Path::new(from), &options)?);
    std::fs::write(
        to,
        thumbnail_file(Path::new(from), side.parse()?, &options)?.to_png()?,
    )?;
    Ok(())
}

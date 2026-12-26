// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/material.cpp
//! Reads `.mat` files.

use std::io;

use rsz_core::glam::{Vec2, Vec4};
use rsz_text::{Breaks, Case, Diagnostics, Files, FromToken, Parsed, Reader, Severity, leading_f64};

use super::{Condition, Entry, MaterialFile, Season, Slot, Weather, search_paths};

/// A comma can be a part of a name, so it doesn't separate.
const KEYS: Breaks = Breaks::new(b"\n\r\t ;[]");
const REST_OF_LINE: Breaks = Breaks::new(b"\n\r\t;");

/// How deep blocks may lie in one another. A season in a weather is all that makes sense.
const MAX_DEPTH: usize = 8;
/// The textures and the parameters a material has room for.
const TEXTURES: i64 = 8;
const PARAMS: i64 = 3;

impl MaterialFile {
    /// Reads a file, by its path with the extension.
    pub fn open(files: &dyn Files, path: &str, diagnostics: &Diagnostics) -> io::Result<Self> {
        Ok(Self::read(Reader::open(files, "", path, diagnostics)?))
    }

    /// Looks for the `.mat` file of a material where the original does, and reads it: `folder` is that of the model with a slash
    /// at the end, `name` one from [`material_name`](crate::material_name). Gives also the path without the extension, which
    /// tells materials apart. `None` if there is no file: then the name is that of a texture.
    pub fn find(
        files: &dyn Files,
        folder: &str,
        name: &str,
        diagnostics: &Diagnostics,
    ) -> io::Result<Option<(String, Self)>> {
        for path in search_paths(folder, name) {
            match Self::open(files, &format!("{path}.mat"), diagnostics) {
                Ok(file) => return Ok(Some((path, file))),
                // a name no file can have, as `wall:st` with the letters of a texture, isn't that of one
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::InvalidInput
                    ) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(None)
    }

    /// Reads a material from a reader made by the caller.
    pub fn read(mut reader: Reader<'_>) -> Self {
        let mut file = Self::default();
        let end = read_entries(&mut reader, &mut file.entries, &mut file.any, 0);
        if end == End::Bracket {
            // as in the original, which takes it for the end of the file
            let message = "a \"}\" without a \"{\"; all after it is left out";
            reader.report(Severity::Warning, message);
        }
        file
    }
}

/// What ended a block.
#[derive(PartialEq, Eq)]
enum End {
    Bracket,
    Text,
}

fn read_entries(reader: &mut Reader<'_>, entries: &mut Vec<Entry>, any: &mut bool, depth: usize) -> End {
    loop {
        let key = match reader
            .token_with(&KEYS, Case::Lower)
            .map(|token| token.text.to_owned())
        {
            None => return End::Text,
            Some(key) if key == "}" => return End::Bracket,
            Some(key) => key,
        };
        *any = true;
        if let Some(condition) = condition(&key) {
            let block = reader.token().is_some_and(|token| token.text == "{");
            if !block {
                reader.report(Severity::Error, format!("expected \"{{\" after \"{key}\""));
            } else if depth == MAX_DEPTH {
                reader.report(
                    Severity::Error,
                    format!("blocks more than {MAX_DEPTH} deep, left out"),
                );
                skip_block(reader);
            } else {
                let mut block = Vec::new();
                if read_entries(reader, &mut block, any, depth + 1) == End::Text {
                    reader.report(
                        Severity::Warning,
                        format!("the block of \"{key}\" has no closing \"}}\""),
                    );
                }
                entries.push(Entry::Block(condition, block));
            }
            continue;
        }
        if let Some(entry) = read_entry(reader, &key) {
            entries.extend(entry);
            continue;
        }
        if reader.token().is_some_and(|token| token.text == "{") {
            // of the parts for something else only that for clouds is known, and never used
            if key != "cloudy:" {
                reader.report(
                    Severity::Warning,
                    format!("the block of \"{key}\", which isn't known, is left out"),
                );
            }
            skip_block(reader);
        } else {
            reader.report(
                Severity::Warning,
                format!("\"{key}\" isn't known, left out with its value"),
            );
        }
    }
}

/// Passes over a block of keys, each with one value, or a block in its place.
fn skip_block(reader: &mut Reader<'_>) {
    let mut depth = 1;
    while depth > 0 {
        match reader
            .token_with(&KEYS, Case::Lower)
            .map(|token| token.text == "}")
        {
            None => return,
            Some(true) => depth -= 1,
            Some(false) => depth += u32::from(reader.token().is_some_and(|token| token.text == "{")),
        }
    }
}

fn condition(key: &str) -> Option<Condition> {
    Some(match key {
        "winter:" => Condition::Season(Season::Winter),
        "spring:" => Condition::Season(Season::Spring),
        "summer:" => Condition::Season(Season::Summer),
        "autumn:" => Condition::Season(Season::Autumn),
        "clear:" => Condition::Weather(Weather::Clear),
        "scattered:" => Condition::Weather(Weather::Scattered),
        "broken:" => Condition::Weather(Weather::Broken),
        "overcast:" => Condition::Weather(Weather::Overcast),
        "rain:" => Condition::Weather(Weather::Rain),
        "snow:" => Condition::Weather(Weather::Snow),
        _ => return None,
    })
}

/// Reads the value of a key. `None` if the key isn't known, and nothing in it if the value makes no sense.
fn read_entry(reader: &mut Reader<'_>, key: &str) -> Option<Option<Entry>> {
    if let Some(place) = key.strip_prefix("texture") {
        let (plain, variants) = match place.split_once("_variants") {
            Some((start, end)) => (format!("{start}{end}"), true),
            None => (place.to_owned(), false),
        };
        let slot = slot(reader, &plain, TEXTURES)?;
        let names = reader.names(&Breaks::WORDS);
        if names.is_empty() {
            reader.report(Severity::Error, format!("no texture is given for \"{key}\""));
            return Some(None);
        }
        let entry = if variants {
            Entry::TextureVariants
        } else {
            Entry::Texture
        };
        return Some(slot.map(|slot| entry(slot, names)));
    }
    if let Some(place) = key.strip_prefix("param") {
        let slot = slot(reader, place, PARAMS)?;
        let value = numbers(reader, key);
        return Some(slot.map(|slot| Entry::Param(slot, value)));
    }
    Some(match key {
        "shader:" => {
            let names = reader.names(&Breaks::WORDS);
            (!names.is_empty()).then_some(Entry::Shader(names))
        }
        "opacity:" => choices(reader, key).map(Entry::Opacity),
        "selfillum:" => choices(reader, key).map(Entry::SelfIllumination),
        "glossiness:" => choices(reader, key).map(Entry::Glossiness),
        "shadow_rank:" => choices(reader, key).map(Entry::ShadowRank),
        "size:" => {
            let [x, y] = [(); 2].map(|()| reader.read::<f32>("the size of the texture"));
            x.zip(y).map(|(x, y)| Entry::Size(Vec2::new(x, y)))
        }
        _ => return None,
    })
}

/// The slot by what follows `texture` or `param` in a key: a number from 1, or a name between `_` and `:`. `None` if it is neither;
/// a number which is out of range is reported and there is no slot.
fn slot(reader: &Reader<'_>, place: &str, count: i64) -> Option<Option<Slot>> {
    if let Some(name) = place.strip_prefix('_') {
        let name = name.strip_suffix(':').filter(|name| !name.is_empty())?;
        return Some(Some(Slot::Named(name.to_owned())));
    }
    let digits = place.bytes().take_while(u8::is_ascii_digit).count();
    // more digits than any number of a slot has are out of range too
    let number = match &place[..digits] {
        "" => return None,
        digits => digits.parse::<i64>().unwrap_or(i64::MAX),
    };
    if (1..=count).contains(&number) {
        return Some(Some(Slot::Number(number as u8 - 1)));
    }
    let message = format!("the number of the slot \"{place}\" isn't from 1 to {count}, left out");
    reader.report(Severity::Error, message);
    Some(None)
}

/// Up to four numbers, to the end of the line. Those which are missing are 0.
fn numbers(reader: &mut Reader<'_>, key: &str) -> Vec4 {
    let mut values = [0.0; 4];
    let line = reader
        .token_with(&REST_OF_LINE, Case::Lower)
        .map(|token| token.text.to_owned());
    let mut rest = line.as_deref().unwrap_or_default().trim();
    for value in &mut values {
        // as a stream reads them, the numbers may touch
        let Some((number, after)) = leading_f64(rest) else {
            break;
        };
        *value = number as f32;
        rest = after.trim_start();
    }
    if !rest.is_empty() || line.is_none() {
        reader.report(
            Severity::Warning,
            format!("expected up to four numbers for \"{key}\", found \"{rest}\""),
        );
    }
    Vec4::from_array(values)
}

/// A number, or several in brackets.
fn choices(reader: &mut Reader<'_>, key: &str) -> Option<Vec<f32>> {
    let mut values = Vec::new();
    for name in reader.names(&Breaks::WORDS) {
        match f32::from_token(&name) {
            Parsed::Exact(value) | Parsed::Loose(value) => values.push(value),
            Parsed::Bad => {}
        }
    }
    if values.is_empty() {
        reader.report(
            Severity::Error,
            format!("expected a number for \"{key}\", left out"),
        );
        return None;
    }
    Some(values)
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/worldsourceprefab.cpp
//! The templates (`.inc` files) packages keep: each is stored once, and every use of it is a small record.

use rsz_text::Files;

use super::binary::{Fields, Kind, unpack};
use super::hash::Fnv;
use super::{Error, SOURCE, open};

/// A use of a template in a run: the include directive taken apart so that it can be put together byte by byte.
pub(super) struct Instance<'f> {
    pub definition: u64,
    pub file: &'f [u8],
    parameters: Vec<&'f [u8]>,
    /// The comments of the editor ahead of the directive.
    marks: &'f [u8],
    /// What is between the words of the directive. Empty for one space each.
    separators: Vec<&'f [u8]>,
}

impl<'f> Instance<'f> {
    pub fn read(fields: &mut Fields<'f>) -> Result<Self, Error> {
        const SEPARATORS: u8 = 1;
        let definition = fields.u64()?;
        let file = fields.text()?;
        let parameters = fields.list(Fields::text)?;
        let marks = fields.text()?;
        let separators = match fields.u8()? & SEPARATORS {
            0 => Vec::new(),
            _ => fields.many(parameters.len() as u64 + 2, Fields::text)?,
        };
        Ok(Self {
            definition,
            file,
            parameters,
            marks,
            separators,
        })
    }

    pub fn write_directive(&self, text: &mut Vec<u8>) {
        text.extend(self.marks);
        text.extend(b"include");
        let words = [self.file].into_iter().chain(self.parameters.iter().copied());
        for (number, word) in words.chain([&b"end"[..]]).enumerate() {
            text.extend(self.separators.get(number).copied().unwrap_or(b" "));
            text.extend(word);
        }
    }
}

/// What a statement of a template is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatementKind {
    /// Tracks, events, memory cells: what has a meaning.
    Logic,
    /// Models, triangles and lines: what is only seen.
    Geometry,
    /// `origin`, `rotate` and the like.
    Transformation,
    /// Another template.
    Include,
}

/// A statement of a template, as whoever made the definition saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statement {
    /// Its kind.
    pub kind: StatementKind,
    /// Its keyword, or the type of a node.
    pub keyword: String,
    /// The name of a node or of an event, or the included file, as written: it may have parameters in it.
    pub name: String,
}

/// The definition of a template: its text, and what is in it. It is known by a number made of its text and of the
/// definitions of the templates it includes, so a definition never changes; a changed template has another one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Template {
    /// The highest number of a parameter.
    pub parameters: u32,
    /// Where the text has its parameters: the offset of each `(p`, and the number of the parameter.
    pub places: Vec<(u64, u32)>,
    /// What it is made of.
    pub statements: Vec<Statement>,
    /// The templates it includes, as the directives name them, with the numbers of their definitions.
    pub nested: Vec<(String, u64)>,
    /// It ends with another rotation than none, which then holds in the file which includes it.
    pub leaves_rotation: bool,
    /// The text of the file.
    pub text: Vec<u8>,
}

impl Template {
    /// Where the definition is, from the folder of the game.
    pub fn path(definition: u64) -> String {
        format!("{SOURCE}prefabs/{definition:016x}.eu07")
    }

    /// Reads the definition of the number.
    pub fn read(files: &dyn Files, definition: u64) -> Result<Self, Error> {
        let path = Self::path(definition);
        Self::parse(open(files, &path)?.as_slice(), definition).map_err(|source| source.of(path))
    }

    /// Reads the file of a definition, which has to be the one of the number.
    pub fn parse(bytes: &[u8], definition: u64) -> Result<Self, Error> {
        let (_, fields) = unpack(bytes, Kind::Template)?;
        let mut fields = Fields(&fields);
        let template = Self {
            parameters: fields.u32()?,
            places: fields.list(|fields| Ok((fields.u64()?, fields.u32()?)))?,
            statements: fields.list(|fields| {
                Ok(Statement {
                    kind: match fields.u8()? {
                        0 => StatementKind::Geometry,
                        1 => StatementKind::Logic,
                        2 => StatementKind::Transformation,
                        3 => StatementKind::Include,
                        _ => return Err(Error::Fields),
                    },
                    keyword: fields.name()?,
                    name: fields.name()?,
                })
            })?,
            nested: fields.list(|fields| Ok((fields.name()?, fields.u64()?)))?,
            leaves_rotation: fields.flag()?,
            text: fields.text()?.to_vec(),
        };
        fields.end()?;
        if template.number() != definition {
            return Err(Error::OtherTemplate);
        }
        Ok(template)
    }

    /// The number it is known by.
    pub fn number(&self) -> u64 {
        let hash = Fnv::default().bytes(&self.text);
        self.nested
            .iter()
            .fold(hash, |hash, (_, nested)| hash.number(*nested))
            .0
    }
}

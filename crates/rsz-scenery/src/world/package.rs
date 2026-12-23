// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/worldsource.cpp
//! A package: the text of a map of a scenery, cut by its regions.

use std::collections::{BTreeMap, HashSet};
use std::fmt;

use memchr::memmem;
use rsz_text::{Files, decode};

use super::binary::{Fields, Kind, WITH_INSTANCES, is_binary, unpack};
use super::hash::Stamp;
use super::template::Instance;
use super::{Error, open};

const PACKAGE: &str = "package.eu07";
/// The text a package of the text form stands for.
const STANDS_FOR: &str = "stands_for.scm";
/// The newest version of the text form. 3 has no origin and no scale.
const NEWEST_TEXT: u32 = 4;
/// Begins the line ahead of a run in the text form: its number, and the file of the map it is from.
const RUN_MARK: &[u8] = b"//$x ";

/// A part of a package, by a square of the world. What the squares are doesn't matter to the reading: the runs have their
/// order in the package.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Region {
    /// It has models nothing refers to, and not the tracks, the events and so on.
    pub surroundings: bool,
    /// The square. 0 for what isn't at any place.
    pub number: u64,
}

impl Region {
    /// The path of its file in the folder of the package.
    pub fn path(self, binary: bool) -> String {
        let extension = if binary { "eu07" } else { "scm" };
        match self {
            Self {
                surroundings: true,
                number,
            } => format!("surroundings/{number:016x}.{extension}"),
            Self { number: 0, .. } => format!("logic/package.{extension}"),
            Self { number, .. } => format!("logic/{number:016x}.{extension}"),
        }
    }

    fn from_path(path: &str) -> Option<Self> {
        let (folder, file) = path.split_once('/')?;
        let number = file
            .get(..16)
            .and_then(|digits| u64::from_str_radix(digits, 16).ok());
        let region = Self {
            surroundings: folder == "surroundings",
            number: number.unwrap_or(0),
        };
        [false, true]
            .into_iter()
            .any(|binary| region.path(binary) == path)
            .then_some(region)
    }
}

impl fmt::Display for Region {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.path(true).trim_end_matches(".eu07"))
    }
}

/// What a package says about itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Header {
    /// Of the format: 3 and 4 are of the text form, 5 and 6 of the binary one.
    pub version: u32,
    /// The part of the text of a scenario the package stands for: its include directives from the first one to the end of
    /// the last one.
    pub stands_for: Vec<u8>,
    /// The hash of the files and of the settings it was made with.
    pub source: u64,
    /// The rotation the scenario has ahead of the includes, in degrees about the axes.
    pub rotation: [f32; 3],
    /// The sum of the `origin` blocks the includes are in, if they are in any.
    pub origin: Option<[f64; 3]>,
    /// The product of the `scale` blocks they are in, if they are in any.
    pub scale: Option<[f32; 3]>,
    /// The files the map was read from, templates too, by their paths from the folder of the game.
    pub files: Vec<String>,
    /// The stamps of the files, in the same order.
    pub stamps: Vec<Stamp>,
    /// Those of the files whose statements the package holds.
    pub layers: Vec<String>,
    /// The regions it is cut into.
    pub regions: Vec<Region>,
    /// How many runs all of them have together.
    pub runs: u64,
}

impl Header {
    /// Reads the header of the package in the folder.
    pub fn read(files: &dyn Files, folder: &str) -> Result<Self, Error> {
        let mut header = Self::parse(open(files, &format!("{folder}/{PACKAGE}"))?.as_slice())?;
        if !header.is_binary() {
            header.stands_for = open(files, &format!("{folder}/{STANDS_FOR}"))?
                .as_slice()
                .to_vec();
        }
        Ok(header)
    }

    /// Reads the file `package.eu07`. In the text form `stands_for` is a file of its own and stays empty.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        if is_binary(bytes) {
            let (version, fields) = unpack(bytes, Kind::Package)?;
            return Self::from_fields(version, Fields(&fields));
        }
        Self::from_lines(bytes)
    }

    /// Whether the package is in the binary form.
    pub fn is_binary(&self) -> bool {
        self.version > NEWEST_TEXT
    }

    fn from_fields(version: u32, mut fields: Fields<'_>) -> Result<Self, Error> {
        if fields.u8()? != 0 {
            return Err(Error::Body);
        }
        let (source, runs) = (fields.u64()?, fields.u64()?);
        let rotation = fields.floats()?;
        let (has_origin, origin) = (fields.flag()?, fields.doubles()?);
        let (has_scale, scale) = (fields.flag()?, fields.floats()?);
        // the key of the packages of the first days, by which the original knew them again
        fields.u64()?;
        let header = Self {
            version,
            source,
            runs,
            rotation,
            origin: has_origin.then_some(origin),
            scale: has_scale.then_some(scale),
            stands_for: fields.text()?.to_vec(),
            files: fields.list(Fields::name)?,
            layers: fields.list(Fields::name)?,
            regions: fields.list(|fields| {
                Ok(Region {
                    surroundings: fields.flag()?,
                    number: fields.u64()?,
                })
            })?,
            stamps: fields.list(|fields| {
                Ok(Stamp {
                    size: fields.u64()?,
                    time: fields.u64()?,
                    content: fields.u64()?,
                })
            })?,
        };
        fields.end()?;
        Ok(header)
    }

    fn from_lines(text: &[u8]) -> Result<Self, Error> {
        let mut header = Self::default();
        let mut rotation = None;
        let hex = |digits: &str| u64::from_str_radix(digits, 16).ok();
        // whatever follows a number is passed over, as in the original
        let leading = |value: &str, radix| {
            let end = value.find(|c: char| !c.is_digit(radix)).unwrap_or(value.len());
            u64::from_str_radix(&value[..end], radix).ok()
        };
        for line in text.split(|byte| *byte == b'\n') {
            // each on its own, as the names may be in either encoding
            let line = decode(line.strip_suffix(b"\r").unwrap_or(line));
            let Some((key, value)) = line.split_once(' ').filter(|_| !line.starts_with("//")) else {
                continue;
            };
            match key {
                "version" => {
                    let version =
                        leading(value, 10).map(|version| u32::try_from(version).unwrap_or(u32::MAX));
                    header.version = version.unwrap_or(0);
                }
                "source" => header.source = leading(value, 16).unwrap_or(0),
                "runs" => header.runs = leading(value, 10).unwrap_or(0),
                "file" => header.files.push(value.to_owned()),
                "layer" => header.layers.push(value.to_owned()),
                "region" => {
                    let region =
                        Region::from_path(value).ok_or_else(|| Error::RegionName(value.to_owned()))?;
                    header.regions.push(region);
                }
                "stamp" => {
                    let mut numbers = value.split(' ').map(hex);
                    let stamp = [(); 4].map(|()| numbers.next());
                    if let [Some(Some(size)), Some(Some(time)), Some(Some(content)), None] = stamp {
                        header.stamps.push(Stamp { size, time, content });
                    }
                }
                "rotation" => rotation = three(value),
                "origin" => header.origin = three(value),
                "scale" => header.scale = three(value),
                _ => {}
            }
        }
        if header.version > NEWEST_TEXT {
            return Err(Error::Newer {
                version: header.version,
                known: NEWEST_TEXT,
            });
        }
        match rotation {
            Some(rotation) if header.version >= NEWEST_TEXT - 1 => {
                header.rotation = rotation;
                Ok(header)
            }
            _ => Err(Error::UnknownVersion(header.version)),
        }
    }
}

/// Three numbers with one space between them.
fn three<T: std::str::FromStr>(text: &str) -> Option<[T; 3]> {
    let numbers: Vec<T> = text.split(' ').map(str::parse).collect::<Result<_, _>>().ok()?;
    numbers.try_into().ok()
}

impl Fields<'_> {
    /// Things with their number ahead of them.
    pub(super) fn list<T>(
        &mut self,
        read: impl FnMut(&mut Self) -> Result<T, Error>,
    ) -> Result<Vec<T>, Error> {
        let count = self.u32()?;
        self.many(count.into(), read)
    }
}

/// Statements one after another, all of one region and of one file, with what moves them written out around them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    /// Where it is kept.
    pub region: Region,
    /// The file of the map it was read from, by its path from the folder of the game. Empty for what the scenario brings
    /// itself.
    pub layer: String,
    /// The text, in the encoding of that file.
    pub text: Vec<u8>,
}

/// The definition a file is to be read from when it isn't there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateUse {
    /// The template, as the include directives name it, from the folder of the sceneries.
    pub file: String,
    /// The number of its definition, see [`Template`](super::Template).
    pub definition: u64,
}

/// A whole package.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Package {
    /// What it says about itself.
    pub header: Header,
    /// Its text in pieces, in their order.
    pub runs: Vec<Run>,
    /// The templates it uses whose definitions are kept beside it, each with every definition it has here.
    pub templates: Vec<TemplateUse>,
}

/// What the regions of a package have given so far.
struct Regions {
    binary: bool,
    /// The runs by their places in the package.
    runs: BTreeMap<u64, Run>,
    templates: Vec<TemplateUse>,
    /// The names and the definitions which are in the list.
    known: HashSet<(Vec<u8>, u64)>,
}

impl Package {
    /// Reads the package in the folder with all its regions.
    pub fn read(files: &dyn Files, folder: &str) -> Result<Self, Error> {
        let header = Header::read(files, folder)?;
        let mut regions = Regions {
            binary: header.is_binary(),
            runs: BTreeMap::new(),
            templates: Vec::new(),
            known: HashSet::new(),
        };
        for region in &header.regions {
            let path = format!("{folder}/{}", region.path(regions.binary));
            let bytes = open(files, &path)?;
            regions
                .read(*region, bytes.as_slice())
                .map_err(|source| source.of(path))?;
        }
        let mut runs = Vec::with_capacity(regions.runs.len());
        for (number, run) in regions.runs {
            if number != runs.len() as u64 {
                return Err(Error::MissingRun(runs.len() as u64));
            }
            runs.push(run);
        }
        if header.runs > runs.len() as u64 {
            return Err(Error::MissingRun(runs.len() as u64));
        }
        Ok(Self {
            header,
            runs,
            templates: regions.templates,
        })
    }

    /// The text to be read in place of what the package stands for.
    pub fn text(&self) -> Vec<u8> {
        let size = self.runs.iter().map(|run| run.text.len()).sum();
        let mut text = Vec::with_capacity(size);
        for run in &self.runs {
            text.extend(&run.text);
        }
        text
    }
}

impl Regions {
    fn add(&mut self, number: u64, run: Run) -> Result<(), Error> {
        match self.runs.insert(number, run) {
            Some(_) => Err(Error::TwiceRun(number)),
            None => Ok(()),
        }
    }

    fn read(&mut self, region: Region, bytes: &[u8]) -> Result<(), Error> {
        if !self.binary {
            return runs_of_text(region, bytes, &mut |number, run| self.add(number, run));
        }
        let (version, fields) = unpack(bytes, Kind::Region)?;
        let mut fields = Fields(&fields);
        let found = Region {
            surroundings: fields.flag()?,
            number: fields.u64()?,
        };
        if found != region {
            return Err(Error::OtherRegion(found));
        }
        for _ in 0..fields.u64()? {
            let number = fields.u64()?;
            let layer = fields.name()?;
            let text = match version {
                WITH_INSTANCES.. => self.pieces(&mut fields)?,
                _ => fields.text()?.to_vec(),
            };
            self.add(number, Run { region, layer, text })?;
        }
        fields.end()
    }

    /// The text of a run which is made of texts and of uses of templates. Every use gives back the directive it was made of.
    fn pieces(&mut self, fields: &mut Fields<'_>) -> Result<Vec<u8>, Error> {
        let mut text = Vec::new();
        for _ in 0..fields.u64()? {
            if !fields.flag()? {
                text.extend(fields.text()?);
                continue;
            }
            let instance = Instance::read(fields)?;
            instance.write_directive(&mut text);
            if self.known.insert((instance.file.to_vec(), instance.definition)) {
                self.templates.push(TemplateUse {
                    file: decode(instance.file).into_owned(),
                    definition: instance.definition,
                });
            }
        }
        Ok(text)
    }
}

/// Cuts the text of a region file at its marks.
fn runs_of_text(
    region: Region,
    text: &[u8],
    add: &mut dyn FnMut(u64, Run) -> Result<(), Error>,
) -> Result<(), Error> {
    let marks = memmem::find_iter(text, RUN_MARK).filter(|at| *at == 0 || text[at - 1] == b'\n');
    let mut marks = marks.peekable();
    while let Some(mark) = marks.next() {
        let line = &text[mark + RUN_MARK.len()..];
        let length = memchr::memchr(b'\n', line).ok_or(Error::RunMark)?;
        let (line, _) = line.split_at(length);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let digits = line.iter().take_while(|byte| byte.is_ascii_digit()).count();
        let (number, layer) = line.split_at(digits);
        let number = std::str::from_utf8(number)
            .ok()
            .and_then(|number| number.parse().ok());
        let layer = layer.strip_prefix(b" ").unwrap_or_default();
        let end = marks.peek().copied().unwrap_or(text.len());
        let run = Run {
            region,
            layer: decode(layer).into_owned(),
            text: text[mark + RUN_MARK.len() + length + 1..end].to_vec(),
        };
        add(number.ok_or(Error::RunMark)?, run)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINES: &str = "// the source of a map\r\nversion 4\nbody plane\nsource 00ff\nruns 2\nrotation 0 -90.5 1e-3\n\
        origin 100 0.1 -7\nscale 2 1 1\nfile scenery/a map.scm\nlayer scenery/a map.scm\nlater something\n\
        region logic/package.scm\nregion logic/00000000000000ab.scm\nregion surroundings/00000000000000ab.scm\n\
        stamp a b c\nstamp a b\nstamp a b c d\nstamp a  b\nkey 5\n";

    #[test]
    fn package_file_of_the_text_form_is_read() {
        let header = Header::parse(LINES.as_bytes()).unwrap();
        assert_eq!((header.version, header.source, header.runs), (4, 255, 2));
        assert_eq!(header.rotation, [0.0, -90.5, 0.001]);
        assert_eq!(header.origin, Some([100.0, 0.1, -7.0]));
        assert_eq!(header.scale, Some([2.0, 1.0, 1.0]));
        assert_eq!(
            (&*header.files, &*header.layers),
            (&["scenery/a map.scm".to_owned()][..], &*header.files)
        );
        let names: Vec<String> = header.regions.iter().map(|region| region.path(false)).collect();
        assert_eq!(
            names,
            [
                "logic/package.scm",
                "logic/00000000000000ab.scm",
                "surroundings/00000000000000ab.scm"
            ]
        );
        let stamp = Stamp {
            size: 10,
            time: 11,
            content: 12,
        };
        assert_eq!(
            header.stamps,
            [stamp],
            "a stamp which isn't three numbers is left out"
        );
    }

    #[test]
    fn package_files_of_other_versions_are_refused() {
        let with = |from: &str, to: &str| {
            Header::parse(LINES.replace(from, to).as_bytes())
                .unwrap_err()
                .to_string()
        };
        assert!(with("version 4", "version 5").contains("of the version 5, newer than"));
        assert!(with("version 4", "version 2").contains("an unknown version, 2"));
        assert!(with("version 4", "").contains("an unknown version, 0"));
        assert!(with("rotation 0 -90.5", "rotation 0  -90.5").contains("an unknown version"));
        assert!(
            with("logic/package.scm", "../package.scm").contains("no region is named \"../package.scm\"")
        );
        assert!(with("logic/00000000000000ab", "logic/ab").contains("no region is named"));
    }

    fn cut(text: &str) -> Result<Vec<(u64, String, String)>, Error> {
        let mut found = Vec::new();
        runs_of_text(Region::default(), text.as_bytes(), &mut |number, run| {
            found.push((number, run.layer, String::from_utf8(run.text).unwrap()));
            Ok(())
        })?;
        Ok(found)
    }

    #[test]
    fn runs_begin_at_marks_which_begin_lines() {
        let run = |number, layer: &str, text: &str| (number, layer.to_owned(), text.to_owned());
        let found = cut("//$x 0 scenery/a map.scm\r\none //$x 5\n//$x 12\n\n//$x 3\n").unwrap();
        assert_eq!(
            found,
            [
                run(0, "scenery/a map.scm", "one //$x 5\n"),
                run(12, "", "\n"),
                run(3, "", "")
            ]
        );
        assert_eq!(cut("no marks\n").unwrap(), []);
        for broken in ["//$x 1", "//$x \n", "//$x a\n", "//$x 99999999999999999999\n"] {
            assert!(matches!(cut(broken), Err(Error::RunMark)), "{broken}");
        }
    }
}

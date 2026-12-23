// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/scenarioindex.cpp
//! The index of a scenario whose files are packed: `scenery/source/<name>.scenario.eu07`, a text of lines with their fields
//! parted by tabs. A launcher lists the trains of such a scenario from it, without opening the packages.

/// The version of the format this reads.
const VERSION: u32 = 1;

/// What an index holds that a launcher shows. Which files are in packages is passed over.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Index {
    /// The name of the scenario, as `td.scn`.
    pub scenario: String,
    /// The `//$` comments: the line and what follows the `$`.
    pub marks: Vec<(u32, String)>,
    /// `time`, `atmo` and `config` of the scenario, with their ends.
    pub statements: Vec<(u32, String)>,
    /// Its trainsets and those of the files it includes.
    pub trainsets: Vec<IndexTrainset>,
    /// Those files, whole.
    pub texts: Vec<(String, Vec<u8>)>,
}

/// A trainset.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct IndexTrainset {
    pub file: String,
    pub lines: (u32, u32),
    pub name: String,
    pub track: String,
    pub offset: f32,
    pub velocity: f32,
    pub reversed: bool,
    pub description: Option<String>,
    pub vehicles: Vec<IndexVehicle>,
}

/// A vehicle of a trainset, in the words of the scenario.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct IndexVehicle {
    pub name: String,
    pub folder: String,
    pub skin: String,
    pub definition: String,
    pub offset: f32,
    pub driver: String,
    pub coupling: i32,
    pub parameters: String,
    pub load_count: i32,
    pub load_kind: String,
}

/// Reads an index. The error says the line and what is wrong with it.
pub(super) fn parse(bytes: &[u8]) -> Result<Index, String> {
    let mut reader = Reader {
        rest: bytes,
        line: 0,
        index: Index::default(),
    };
    while !reader.rest.is_empty() {
        let line = reader.next_line();
        let text = rsz_text::decode(line);
        reader.read(&text)?;
    }
    Ok(reader.index)
}

struct Reader<'b> {
    rest: &'b [u8],
    line: u32,
    index: Index,
}

impl<'b> Reader<'b> {
    fn next_line(&mut self) -> &'b [u8] {
        let end = self
            .rest
            .iter()
            .position(|byte| *byte == b'\n')
            .unwrap_or(self.rest.len());
        let (line, rest) = self.rest.split_at(end);
        self.rest = rest.get(1..).unwrap_or_default();
        self.line += 1;
        line
    }

    fn fault(&self, what: &str) -> String {
        format!("line {}: {what}", self.line)
    }

    fn read(&mut self, line: &str) -> Result<(), String> {
        if line.is_empty() || line.starts_with("//") {
            return Ok(());
        }
        // at most so many fields: the last one takes the rest, tabs included
        let fields = |count: usize| line.splitn(count, '\t').collect::<Vec<_>>();
        let last = || line.split_once('\t').map_or(line, |(_, rest)| rest).to_owned();
        match line.split('\t').next().unwrap_or_default() {
            "version" => {
                let version: u32 = last().parse().map_err(|_| self.fault("a bad version"))?;
                if version > VERSION {
                    return Err(format!(
                        "the index is of version {version}, newer than this program reads ({VERSION})"
                    ));
                }
            }
            "scenario" => self.index.scenario = last(),
            key @ ("mark" | "statement") => {
                let [_, number, text] = fields(3)[..] else {
                    return Err(self.fault("a mark or a statement of three fields was expected"));
                };
                let number = number.parse().map_err(|_| self.fault("a bad number of a line"))?;
                let list = if key == "mark" {
                    &mut self.index.marks
                } else {
                    &mut self.index.statements
                };
                list.push((number, text.to_owned()));
            }
            "description" => {
                let trainset = self.index.trainsets.last_mut();
                trainset
                    .ok_or_else(|| format!("line {}: a description of no trainset", self.line))?
                    .description = Some(last());
            }
            "trainset" => {
                let trainset = trainset(&fields(9)).ok_or_else(|| self.fault("a bad trainset"))?;
                self.index.trainsets.push(trainset);
            }
            "vehicle" => {
                let vehicle = vehicle(&fields(11)).ok_or_else(|| self.fault("a bad vehicle"))?;
                let trainset = self.index.trainsets.last_mut();
                trainset
                    .ok_or_else(|| format!("line {}: a vehicle of no trainset", self.line))?
                    .vehicles
                    .push(vehicle);
            }
            "text" => {
                let bad = || self.fault("a bad text");
                let [_, file, size] = fields(3)[..] else {
                    return Err(bad());
                };
                let size: usize = size.parse().map_err(|_| bad())?;
                let (text, rest) = self.rest.split_at_checked(size).ok_or_else(bad)?;
                self.index.texts.push((file.to_owned(), text.to_vec()));
                self.line += text.iter().filter(|byte| **byte == b'\n').count() as u32;
                self.rest = rest.strip_prefix(b"\n").unwrap_or(rest);
            }
            // which files are packed, and keys of later versions of the same format
            _ => {}
        }
        Ok(())
    }
}

fn trainset(fields: &[&str]) -> Option<IndexTrainset> {
    let [_, file, first, last, name, track, offset, velocity, reversed] = fields[..] else {
        return None;
    };
    Some(IndexTrainset {
        file: file.to_owned(),
        lines: (first.parse().ok()?, last.parse().ok()?),
        name: name.to_owned(),
        track: track.to_owned(),
        offset: offset.parse().ok()?,
        velocity: velocity.parse().ok()?,
        reversed: match reversed {
            "0" => false,
            "1" => true,
            _ => return None,
        },
        description: None,
        vehicles: Vec::new(),
    })
}

fn vehicle(fields: &[&str]) -> Option<IndexVehicle> {
    let [
        _,
        name,
        folder,
        skin,
        definition,
        offset,
        driver,
        coupling,
        parameters,
        load_count,
        load_kind,
    ] = fields[..]
    else {
        return None;
    };
    Some(IndexVehicle {
        name: name.to_owned(),
        folder: folder.to_owned(),
        skin: skin.to_owned(),
        definition: definition.to_owned(),
        offset: offset.parse().ok()?,
        driver: driver.to_owned(),
        coupling: coupling.parse().ok()?,
        parameters: parameters.to_owned(),
        load_count: load_count.parse().ok()?,
        load_kind: load_kind.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const TEXT: &str = "// the index of a scenario of MaSzyna for the starters\n\
        version\t1\nscenario\ttest.scn\nmark\t1\tn Test scenario\nmark\t16\to The train of the player\n\
        statement\t8\ttime 10:30 06:00 16:30 endtime\nheld\tmaps/track.scm\nstoredfiles\t0\n\
        trainset\ttest.scn\t15\t18\town_train\ttrack_a\t12.5\t30\t0\ndescription\tThe train of the player\n\
        vehicle\tLoco1\tpkp/EP07\tep07-1.dds\tEP07\t0\theaddriver\t3\tab\t0\tnone\n\
        trainset\tmaps/consists.scm\t2\t6\tdecor1\ttrack_b\t0\t0\t1\n\
        vehicle\tWagon2\tpkp\\wagon\tnone\twagon\t1.5\tnobody\t0\tx\t10\tcoal\n\
        text\tmaps/consists.scm\t12\none\ntwo\nthr\n\nfuture\tsomething\n";

    /// tests/unit/test_scenario_index.cpp: "the index of a scenario lists its trainsets..."
    #[test]
    fn an_index_is_read() {
        let index = parse(TEXT.as_bytes()).unwrap();
        assert_eq!(index.scenario, "test.scn");
        assert_eq!(index.marks[0], (1, "n Test scenario".to_owned()));
        assert_eq!(
            index.statements,
            [(8, "time 10:30 06:00 16:30 endtime".to_owned())]
        );
        assert_eq!(
            index.texts,
            [("maps/consists.scm".to_owned(), b"one\ntwo\nthr\n".to_vec())]
        );
        let [own, decoration] = &index.trainsets[..] else {
            panic!("{index:?}");
        };
        assert_eq!(
            (own.file.as_str(), own.lines, own.offset, own.velocity),
            ("test.scn", (15, 18), 12.5, 30.0)
        );
        assert_eq!(own.description.as_deref(), Some("The train of the player"));
        let loco = &own.vehicles[0];
        assert_eq!(
            (loco.name.as_str(), loco.definition.as_str(), loco.coupling),
            ("Loco1", "EP07", 3)
        );
        assert_eq!(
            (loco.parameters.as_str(), loco.load_kind.as_str()),
            ("ab", "none")
        );
        assert!(decoration.reversed);
        assert_eq!(
            (decoration.vehicles[0].load_count, decoration.vehicles[0].offset),
            (10, 1.5)
        );
    }

    /// tests/unit/test_scenario_index.cpp: "...a later key passed over and a newer version refused"
    #[test]
    fn versions_and_faults() {
        assert!(parse(b"version\t1\nscenario\ttest.scn\nfuture\tsomething\n").is_ok());
        assert_eq!(
            parse(b"version\t2\nscenario\ttest.scn\n").unwrap_err(),
            "the index is of version 2, newer than this program reads (1)"
        );
        assert!(
            parse(b"version\t1\ntext\tmaps/a.scm\t100\nshort\n")
                .unwrap_err()
                .starts_with("line 2")
        );
        assert!(parse(b"vehicle\ta\tb\n").unwrap_err().starts_with("line 1"));
        assert!(parse(b"description\ta\n").is_err());
    }

    proptest! {
        #[test]
        fn anything_can_be_read(from in 0..TEXT.len(), noise in "[\t\na-z0-9]{0,20}") {
            let mut bytes = TEXT.as_bytes().to_vec();
            bytes.splice(from..from, noise.bytes());
            let _ = parse(&bytes);
            let _ = parse(&bytes[from..]);
        }
    }
}

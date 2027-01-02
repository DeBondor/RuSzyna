// SPDX-License-Identifier: MPL-2.0
//! `licenses`: whose the files are. The rules are in AGENTS.md, "Sources and licences".

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use crate::workspace::{Result, Workspace};

const SPDX: &str = "SPDX-License-Identifier: MPL-2.0";
/// The licence of code of others which may go into ours. Its text is in the file, or in the one it names; `dist` gives it on.
const TAKEN_OVER: &str = "SPDX-License-Identifier: MIT";
/// What its authors gave to everybody. It may be shortened code, so nothing else is asked of it.
const GIVEN_AWAY: &str = "SPDX-License-Identifier: Unlicense";
const PORTED: &str = "Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): ";
/// Kinds of files that only a MaSzyna installation or an add-on has.
const GAME_FILES: [&str; 6] = ["e3d", "dds", "t3d", "scm", "fiz", "mmd"];
/// Folders whose files were written for RuSzyna, whatever their kind.
const OWN_FILES: [&str; 2] = ["fixtures", "content"];
/// Folders that are not a part of the repository, see .gitignore.
const SKIPPED: [&str; 3] = [".git", "target", "node_modules"];
/// How a line of comment starts in the languages whose files must have a header.
const COMMENTS: [(&str, &str); 11] = [
    ("rs", "//"),
    ("wgsl", "//"),
    ("ts", "//"),
    ("tsx", "//"),
    ("js", "//"),
    ("c", "//"),
    ("h", "//"),
    ("py", "#"),
    ("sh", "#"),
    ("ps1", "#"),
    ("lua", "--"),
];
/// What a file of the C++ repository may end with. Tests and tools are ported too.
const ORIGINS: [&str; 16] = [
    "cpp", "h", "hpp", "inl", "c", "cc", "mm", "py", "lua", "glsl", "vert", "frag", "comp", "hlsl", "md",
    "json",
];
/// Longer files are read up to here; a header is at the top, and a mention further down is not worth more.
const MAX_BYTES: u64 = 4 << 20;

/// What was found.
#[derive(Debug, Default)]
pub struct Report {
    pub files: usize,
    pub errors: Vec<String>,
    pub notes: Vec<String>,
}

impl Report {
    pub fn text(&self) -> String {
        let errors = self.errors.iter().map(|e| format!("error: {e}\n"));
        errors
            .chain(self.notes.iter().map(|n| format!("note: {n}\n")))
            .collect()
    }

    pub fn summary(&self) -> String {
        format!(
            "{} files, {} errors, {} notes",
            self.files,
            self.errors.len(),
            self.notes.len()
        )
    }
}

/// The command.
pub fn run(workspace: &Workspace) -> Result<bool> {
    let report = scan(workspace)?;
    print!("{}", report.text());
    println!("{}", report.summary());
    Ok(report.errors.is_empty())
}

/// Looks through the repository, and through the C++ for the files named as origins if `RSZ_CPP_DIR` is there.
pub fn scan(workspace: &Workspace) -> Result<Report> {
    let cpp = std::env::var_os("RSZ_CPP_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_dir());
    scan_with(&workspace.root, cpp.as_deref())
}

fn scan_with(root: &Path, cpp: Option<&Path>) -> Result<Report> {
    let mut files = Vec::new();
    collect(root, Path::new(""), &mut files)?;
    files.sort();
    let mut report = Report {
        files: files.len(),
        ..Report::default()
    };
    for file in &files {
        look_at(root, file, cpp, &mut report)?;
    }
    Ok(report)
}

/// The files under `root`, with paths relative to it. Links are not followed.
fn collect(root: &Path, dir: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    let here = root.join(dir);
    let fault = |e: std::io::Error| format!("{}: {e}", here.display());
    for entry in fs::read_dir(&here).map_err(fault)? {
        let entry = entry.map_err(fault)?;
        let kind = entry.file_type().map_err(fault)?;
        let path = dir.join(entry.file_name());
        if kind.is_dir() {
            let name = entry.file_name();
            let top_dist = path == Path::new("dist") || path == Path::new("data/maszyna");
            if !top_dist && !SKIPPED.iter().any(|s| name == *s) {
                collect(root, &path, files)?;
            }
        } else if kind.is_file() {
            files.push(path);
        }
    }
    Ok(())
}

fn look_at(root: &Path, file: &Path, cpp: Option<&Path>, report: &mut Report) -> Result<()> {
    // the same on every system
    let name = file.to_string_lossy().replace('\\', "/");
    let own = file.parent().is_some_and(|dir| {
        dir.components()
            .any(|c| OWN_FILES.iter().any(|o| c.as_os_str() == *o))
    });
    if own {
        return Ok(());
    }
    let extension = file
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if GAME_FILES.contains(&extension.as_str()) {
        report.errors.push(format!(
            "{name}: a .{extension} file belongs to a MaSzyna installation and must not be here; \
             one written for RuSzyna goes to a folder named fixtures or content"
        ));
        return Ok(());
    }
    let Some((_, comment)) = COMMENTS.iter().find(|(e, _)| *e == extension) else {
        return Ok(());
    };
    let lines = read_lines(&root.join(file))?;
    look_at_header(&name, comment, &lines, cpp, report);
    Ok(())
}

fn read_lines(path: &Path) -> Result<Vec<String>> {
    let fault = |e: std::io::Error| format!("{}: {e}", path.display());
    let reader = BufReader::new(fs::File::open(path).map_err(fault)?.take(MAX_BYTES));
    let lines = reader
        .split(b'\n')
        .map(|l| l.map(|l| String::from_utf8_lossy(&l).trim_end().to_owned()));
    lines.collect::<std::io::Result<_>>().map_err(fault)
}

fn look_at_header(name: &str, comment: &str, lines: &[String], cpp: Option<&Path>, report: &mut Report) {
    // the line which says what runs a script has to be the first
    let start = usize::from(
        lines
            .first()
            .is_some_and(|l| l.starts_with("#!") && !l.starts_with("#![")),
    );
    let spdx = format!("{comment} {SPDX}");
    // code of somebody else keeps its own licence, when the comment at the top says whose it is
    let taken_over = lines.get(start) == Some(&format!("{comment} {TAKEN_OVER}"))
        && lines[start..]
            .iter()
            .map_while(|l| l.strip_prefix(comment))
            .any(|l| l.contains("Copyright (C) ") || l.contains("Copyright (c) "));
    let given_away = lines.get(start) == Some(&format!("{comment} {GIVEN_AWAY}"));
    if lines.get(start) != Some(&spdx) && !taken_over && !given_away {
        report
            .errors
            .push(format!("{name}:{}: expected `{spdx}`", start + 1));
    }
    // elsewhere than on its line it would be overlooked by a reader, so it does not count
    let claim = lines.iter().position(|l| {
        l.strip_prefix(comment).is_some_and(|text| {
            text.trim_start()
                .to_ascii_lowercase()
                .starts_with("ported from maszyna")
        })
    });
    let Some(at) = claim else {
        if let Some((line, origin)) = first_mention(lines, comment) {
            report.notes.push(format!(
                "{name}:{line}: mentions {origin}; if the logic of the file comes from there, \
                 its second line has to be `{comment} {PORTED}{origin}`"
            ));
        }
        return;
    };
    let expected = format!("{comment} {PORTED}");
    let Some(first) = lines[at].strip_prefix(&expected).filter(|_| at == start + 1) else {
        report.errors.push(format!(
            "{name}:{}: expected `{expected}<path>` on line {}",
            at + 1,
            start + 2
        ));
        return;
    };
    // a long list goes on in the following lines of the same comment, but not in the documentation
    let more = lines[at + 1..].iter().map_while(|l| {
        let text = l.strip_prefix(comment)?;
        (text.starts_with(' ')).then_some(text)
    });
    let origins: Vec<_> = std::iter::once(first).chain(more).flat_map(paths_in).collect();
    if origins.is_empty() {
        report.errors.push(format!(
            "{name}:{}: names no file of the C++, such as physics/brakes.cpp",
            at + 1
        ));
    }
    if let Some(cpp) = cpp {
        for origin in origins.iter().filter(|o| !cpp.join(o).is_file()) {
            report
                .errors
                .push(format!("{name}:{}: there is no {origin} in the C++", at + 1));
        }
    }
}

/// The words of a text that look like files of the C++ repository.
fn paths_in(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || "_-./+".contains(c)))
        .map(|word| word.trim_matches('.'))
        .filter(|word| {
            word.rsplit_once('.').is_some_and(|(stem, extension)| {
                !stem.is_empty()
                    && !word.starts_with('/')
                    && !word.contains("..")
                    && ORIGINS.contains(&extension)
                    // others write files of settings and the like, which are told of by their name alone
                    && (extension != "json" || word.contains('/'))
            })
        })
}

/// The first C++ file with a folder named in a comment, and the number of its line.
fn first_mention<'a>(lines: &'a [String], comment: &str) -> Option<(usize, &'a str)> {
    lines.iter().enumerate().find_map(|(i, line)| {
        let text = line.trim_start().strip_prefix(comment)?;
        let origin =
            paths_in(text).find(|p| p.contains('/') && (p.ends_with(".cpp") || p.ends_with(".h")))?;
        Some((i + 1, origin))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const HEADER: &str = "// SPDX-License-Identifier: MPL-2.0\n";

    /// Files with their contents, in a folder of their own.
    fn repository(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        dir
    }

    fn errors(files: &[(&str, &str)]) -> Vec<String> {
        scan_with(repository(files).path(), None).unwrap().errors
    }

    #[test]
    fn good_files_pass() {
        let ported = format!("{HEADER}// {PORTED}physics/brakes.cpp, physics/brakes.h\n//! Brakes.\n");
        let list = format!("{HEADER}// {PORTED}physics/a.cpp,\n// physics/b.cpp\n");
        let found = errors(&[
            ("crates/a/src/lib.rs", HEADER),
            (
                "crates/a/src/windows.rs",
                "// SPDX-License-Identifier: MPL-2.0\r\n//! Lines of Windows.\r\n",
            ),
            ("crates/a/src/brakes.rs", &ported),
            ("crates/a/src/list.rs", &list),
            ("tools/run.sh", "#!/bin/sh\n# SPDX-License-Identifier: MPL-2.0\n"),
            ("docs/PLAN.md", "text"),
        ]);
        assert_eq!(found, Vec::<String>::new());
    }

    #[test]
    fn a_missing_or_displaced_header_is_an_error() {
        for text in [
            "",
            "//! Docs.\n",
            "\n// SPDX-License-Identifier: MPL-2.0\n",
            "// SPDX-License-Identifier: MIT\n",
        ] {
            assert_eq!(errors(&[("a.rs", text)]).len(), 1, "{text:?}");
        }
    }

    #[test]
    fn what_was_given_to_everybody_needs_no_more_than_its_line() {
        let dir = repository(&[(
            "crates/a/given.min.js",
            "// SPDX-License-Identifier: Unlicense\n/* by A. Nobody */\n",
        )]);
        assert_eq!(scan_with(dir.path(), None).unwrap().errors, [""; 0]);
    }

    #[test]
    fn a_part_in_another_language_is_an_origin_too() {
        let words = |text| paths_in(text).collect::<Vec<_>>();
        assert_eq!(
            words("rendering/vulkan14/vulkan14metalfx.mm"),
            ["rendering/vulkan14/vulkan14metalfx.mm"]
        );
        assert_eq!(
            words("openvrconfig/openvr_actions.json, no file"),
            ["openvrconfig/openvr_actions.json"]
        );
        assert!(words("writes crash.json").is_empty());
    }

    #[test]
    fn code_of_others_keeps_its_licence_and_names_them() {
        let mit = "// SPDX-License-Identifier: MIT\n// Ported from a library.\n";
        assert!(errors(&[("a.rs", &format!("{mit}// Copyright (C) 2024 Somebody\n"))]).is_empty());
        // not named, or named only in the code
        for text in [
            mit.to_owned(),
            format!("{mit}fn a() {{}}\n// Copyright (C) 2024 Somebody\n"),
        ] {
            assert_eq!(errors(&[("a.rs", &text)]).len(), 1, "{text}");
        }
    }

    #[test]
    fn a_wrong_origin_is_an_error() {
        for line in [
            format!("// {PORTED}\n"),
            format!("// {PORTED}the brakes\n"),
            "// Ported from MaSzyna: physics/brakes.cpp\n".to_owned(),
            format!("//! Docs first.\n// {PORTED}physics/brakes.cpp\n"),
        ] {
            assert_eq!(
                errors(&[("a.rs", &format!("{HEADER}{line}"))]).len(),
                1,
                "{line:?}"
            );
        }
    }

    #[test]
    fn origins_are_looked_up_in_the_sources() {
        let cpp = repository(&[("physics/brakes.cpp", "")]);
        let text = format!("{HEADER}// {PORTED}physics/brakes.cpp, physics/breaks.cpp\n");
        let own = repository(&[("a.rs", &text)]);
        let report = scan_with(own.path(), Some(cpp.path())).unwrap();
        assert_eq!(
            report.errors,
            ["a.rs:2: there is no physics/breaks.cpp in the C++"]
        );
    }

    #[test]
    fn a_mention_of_the_sources_is_only_a_note() {
        let text = format!("{HEADER}//! Docs.\nfn f() {{\n    // as in physics/brakes.cpp:120\n}}\n");
        let report = scan_with(repository(&[("a.rs", &text)]).path(), None).unwrap();
        assert!(report.errors.is_empty());
        assert_eq!(report.notes.len(), 1);
        assert!(
            report.notes[0].starts_with("a.rs:4: mentions physics/brakes.cpp"),
            "{:?}",
            report.notes
        );
    }

    #[test]
    fn files_of_the_game_are_found_whatever_their_case() {
        let found = errors(&[
            ("data/loco.E3D", ""),
            ("a/b.fiz", ""),
            ("a/b.mmd", ""),
            ("a/c.dds", ""),
            ("a/c.t3d", ""),
            ("a/c.scm", ""),
            ("a/fixtures.fiz", ""),
        ]);
        assert_eq!(found.len(), 7, "{found:?}");
    }

    #[test]
    fn own_files_and_ignored_folders_are_left_alone() {
        let found = errors(&[
            ("crates/a/tests/fixtures/deep/box.fiz", ""),
            ("content/scenery/test.scm", ""),
            ("target/a.rs", ""),
            ("crates/a/target/a.dds", ""),
            ("dist/a.dds", ""),
            ("data/maszyna/a.dds", ""),
        ]);
        assert_eq!(found, Vec::<String>::new());
        assert_eq!(errors(&[("crates/dist/a.dds", "")]).len(), 1);
    }

    proptest! {
        #[test]
        fn any_text_can_be_looked_at(lines in proptest::collection::vec(".{0,80}", 0..12), header in any::<bool>()) {
            let mut lines = lines;
            if header {
                lines.insert(0, format!("// {PORTED}"));
                lines.insert(0, format!("// {SPDX}"));
            }
            look_at_header("a.rs", "//", &lines, None, &mut Report::default());
        }
    }
}

// SPDX-License-Identifier: MPL-2.0
//! Putting in add-ons: from the file which was dropped to the finished installation, step by step.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use rsz_launcher_core::addons::{AddonView, Archive, PlanView, RelationKind, ScriptChoice};
use rsz_launcher_core::text::Message;

use crate::desk::Progress;

/// The endings of archives which are looked at. The core says of the others why they don't work.
const ARCHIVES: [&str; 2] = ["zip", "7z"];
/// Archives in a form which isn't read; they are worth a word of their own.
const PACKED_OTHERWISE: [&str; 6] = ["rar", "exe", "tar", "gz", "xz", "001"];

/// What was dropped.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dropped {
    /// Archives which can be looked at.
    pub archives: Vec<PathBuf>,
    /// Archives of another kind.
    pub packed_otherwise: usize,
    /// Everything else.
    pub others: usize,
}

/// Sorts what was dropped.
pub fn dropped(paths: &[PathBuf]) -> Dropped {
    let mut sorted = Dropped::default();
    for path in paths {
        let ending = path
            .extension()
            .and_then(|ending| ending.to_str())
            .unwrap_or_default();
        let is = |known: &[&str]| known.iter().any(|one| ending.eq_ignore_ascii_case(one));
        if is(&ARCHIVES) {
            sorted.archives.push(path.clone());
        } else if is(&PACKED_OTHERWISE) {
            sorted.packed_otherwise += 1;
        } else {
            sorted.others += 1;
        }
    }
    sorted
}

/// Where the installation is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Step {
    /// Nothing is being put in.
    #[default]
    Idle,
    /// The archive is being looked at.
    Looking(Option<Progress>),
    /// The archive holds several add-ons, and one has to be chosen.
    Choosing(Box<PlanView>),
    /// It is known what would be done, and the player decides.
    Asking(Box<PlanView>),
    /// It is being done.
    Installing(Box<PlanView>, Option<Progress>),
    /// It doesn't work.
    Failed(Message),
}

/// The way of the archives into the game, one after another.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Flow {
    /// The one it is about.
    pub archive: Archive,
    /// Where it is.
    pub step: Step,
    /// Those which come after it.
    pub waiting: VecDeque<PathBuf>,
    /// The player has looked at the scripts and wants them.
    pub scripts: bool,
}

impl Flow {
    /// Adds archives. Gives the one to look at now, if none is being worked on.
    pub fn add(&mut self, archives: impl IntoIterator<Item = PathBuf>) -> Option<Archive> {
        self.waiting.extend(archives);
        // one which failed has been read about, and gives way
        if matches!(self.step, Step::Idle | Step::Failed(_)) {
            self.go_on()
        } else {
            None
        }
    }

    /// Goes on to the next archive, if there is any.
    pub fn go_on(&mut self) -> Option<Archive> {
        self.scripts = false;
        match self.waiting.pop_front() {
            Some(path) => {
                self.archive = Archive {
                    path,
                    ..Archive::default()
                };
                self.step = Step::Looking(None);
                Some(self.archive.clone())
            }
            None => {
                self.archive = Archive::default();
                self.step = Step::Idle;
                None
            }
        }
    }

    /// Takes in what the archive holds.
    pub fn planned(&mut self, plan: Result<PlanView, Message>) {
        self.step = match plan {
            Ok(plan) if !plan.roots.is_empty() && self.archive.root.is_none() => {
                Step::Choosing(Box::new(plan))
            }
            Ok(plan) => Step::Asking(Box::new(plan)),
            Err(message) => Step::Failed(message),
        };
    }

    /// Chooses one of several add-ons in the archive, which is then looked at again.
    pub fn choose(&mut self, root: &str) -> Archive {
        self.archive.root = Some(root.to_owned());
        self.step = Step::Looking(None);
        self.archive.clone()
    }

    /// Looks at the same archive again, after the player has said more about it.
    pub fn again(&mut self, change: impl FnOnce(&mut Archive)) -> Archive {
        change(&mut self.archive);
        self.scripts = false;
        self.step = Step::Looking(None);
        self.archive.clone()
    }

    /// Takes in how far it is.
    pub fn progress(&mut self, now: Option<Progress>) {
        match &mut self.step {
            Step::Looking(progress) | Step::Installing(_, progress) => *progress = now,
            _ => {}
        }
    }

    /// Whether the player can say yes.
    pub fn can_install(&self) -> bool {
        matches!(&self.step, Step::Asking(plan) if plan.installable)
    }

    /// Begins the installation. Scripts go in only when the player has said so, and then exactly those which were shown.
    pub fn install(&mut self) -> Option<(Archive, ScriptChoice)> {
        if !self.can_install() {
            return None;
        }
        let Step::Asking(plan) = std::mem::take(&mut self.step) else {
            return None;
        };
        let scripts = match (plan.asks_for_scripts, self.scripts) {
            (false, _) => ScriptChoice::Ask,
            (true, false) => ScriptChoice::LeaveOut,
            (true, true) => ScriptChoice::Install {
                seen: plan.scripts_seen.clone(),
            },
        };
        self.step = Step::Installing(plan, None);
        Some((self.archive.clone(), scripts))
    }

    /// Whether something is being worked on, so that the window shows it in place of the list.
    pub fn is_open(&self) -> bool {
        self.step != Step::Idle
    }
}

/// How an installation is undone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// The add-on.
    pub id: String,
    /// Its name.
    pub name: String,
    /// There was another version of it, which is still there.
    pub other_before: bool,
}

impl Installed {
    /// What was installed by this plan.
    pub fn of(plan: &PlanView) -> Self {
        Self {
            id: plan.id.clone(),
            name: plan.name.clone(),
            other_before: plan.relation != RelationKind::New,
        }
    }
}

/// The name of a file for the player.
pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// The order of the add-ons after one has moved up or down. The last of the list is the one on top, whose files hide those of
/// the others.
pub fn moved(addons: &[AddonView], id: &str, up: bool) -> Option<Vec<String>> {
    let mut ids: Vec<String> = addons.iter().map(|addon| addon.id.clone()).collect();
    let from = ids.iter().position(|known| known == id)?;
    let to = if up { from + 1 } else { from.checked_sub(1)? };
    if to >= ids.len() {
        return None;
    }
    ids.swap(from, to);
    Some(ids)
}

/// The key of the sentence which says what the archive is to what is there.
pub fn relation(kind: RelationKind) -> &'static str {
    match kind {
        RelationKind::New => "addons.new",
        RelationKind::Update => "addons.update",
        RelationKind::Same => "addons.same",
        RelationKind::Downgrade => "addons.downgrade",
    }
}

#[cfg(test)]
mod tests {
    use rsz_launcher_core::addons::ScriptView;

    use super::*;

    fn plan() -> PlanView {
        PlanView {
            installable: true,
            ..PlanView::default()
        }
    }

    #[test]
    fn dropped_files_are_sorted() {
        let paths = ["a.zip", "B.ZIP", "c.7z", "d.rar", "e.txt", "folder", "f.exe"].map(PathBuf::from);
        let sorted = dropped(&paths);
        assert_eq!(sorted.archives.len(), 3);
        assert_eq!((sorted.packed_otherwise, sorted.others), (2, 2));
    }

    #[test]
    fn archives_go_in_one_after_another() {
        let mut flow = Flow::default();
        let first = flow.add(["a.zip", "b.zip"].map(PathBuf::from)).unwrap();
        assert_eq!(first.path, PathBuf::from("a.zip"));
        assert!(
            flow.add([PathBuf::from("c.zip")]).is_none(),
            "one is being looked at"
        );
        assert!(!flow.can_install());
        flow.planned(Ok(plan()));
        let (archive, scripts) = flow.install().unwrap();
        assert_eq!(
            (archive.path, scripts),
            (PathBuf::from("a.zip"), ScriptChoice::Ask)
        );
        assert!(flow.install().is_none(), "it is being installed");
        assert_eq!(flow.go_on().unwrap().path, PathBuf::from("b.zip"));
        flow.planned(Err(Message::plain("broken")));
        assert!(flow.is_open());
        assert_eq!(flow.go_on().unwrap().path, PathBuf::from("c.zip"));
        assert_eq!(flow.go_on(), None);
        assert!(!flow.is_open());
    }

    #[test]
    fn a_failed_one_gives_way() {
        let mut flow = Flow::default();
        flow.add([PathBuf::from("a.zip")]);
        flow.planned(Err(Message::plain("broken")));
        assert!(flow.add([PathBuf::from("b.zip")]).is_some());
    }

    #[test]
    fn scripts_go_in_only_when_they_were_seen() {
        let with_scripts = PlanView {
            asks_for_scripts: true,
            scripts_seen: "mark".to_owned(),
            scripts: vec![ScriptView::default()],
            ..plan()
        };
        let mut flow = Flow::default();
        flow.add([PathBuf::from("a.zip")]);
        flow.planned(Ok(with_scripts.clone()));
        assert_eq!(flow.install().unwrap().1, ScriptChoice::LeaveOut);

        flow.add([PathBuf::from("a.zip")]);
        flow.go_on();
        flow.planned(Ok(with_scripts));
        flow.scripts = true;
        let seen = "mark".to_owned();
        assert_eq!(flow.install().unwrap().1, ScriptChoice::Install { seen });
        flow.go_on();
        assert!(!flow.scripts, "the next archive is asked about anew");
    }

    #[test]
    fn one_of_several_is_chosen() {
        let several = PlanView {
            roots: vec!["one".to_owned(), "two".to_owned()],
            ..plan()
        };
        let mut flow = Flow::default();
        flow.add([PathBuf::from("a.zip")]);
        flow.planned(Ok(several));
        assert!(matches!(flow.step, Step::Choosing(_)));
        assert!(!flow.can_install());
        assert_eq!(flow.choose("two").root.as_deref(), Some("two"));
        flow.planned(Ok(plan()));
        assert!(flow.can_install());
        // one which can't be installed isn't
        flow.step = Step::Asking(Box::default());
        assert!(flow.install().is_none());
        assert!(matches!(flow.step, Step::Asking(_)));
    }

    #[test]
    fn one_is_looked_at_again_with_more_told() {
        let mut flow = Flow::default();
        flow.add([PathBuf::from("a.zip")]);
        flow.planned(Ok(plan()));
        flow.scripts = true;
        let archive = flow.again(|archive| archive.place = Some("textures".to_owned()));
        assert_eq!(
            (archive.path, archive.place),
            (PathBuf::from("a.zip"), Some("textures".to_owned()))
        );
        assert!(matches!(flow.step, Step::Looking(None)));
        assert!(!flow.scripts, "other files may bring other scripts");
    }

    #[test]
    fn what_was_there_before_can_come_back() {
        let update = PlanView {
            id: "a".to_owned(),
            name: "A".to_owned(),
            relation: RelationKind::Update,
            ..plan()
        };
        let installed = Installed::of(&update);
        assert_eq!((installed.id.as_str(), installed.name.as_str()), ("a", "A"));
        assert!(installed.other_before);
        assert!(!Installed::of(&plan()).other_before);
    }

    #[test]
    fn add_ons_change_places() {
        let addons = ["a", "b", "c"].map(|id| AddonView {
            id: id.to_owned(),
            ..AddonView::default()
        });
        assert_eq!(moved(&addons, "b", true).unwrap(), ["a", "c", "b"]);
        assert_eq!(moved(&addons, "b", false).unwrap(), ["b", "a", "c"]);
        assert_eq!(moved(&addons, "c", true), None);
        assert_eq!(moved(&addons, "a", false), None);
        assert_eq!(moved(&addons, "x", false), None);
    }
}

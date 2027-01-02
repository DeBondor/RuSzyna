// SPDX-License-Identifier: MPL-2.0
//! Requests about RuSzyna itself: installing, updating, removing.

use std::fs::File;
use std::path::Path;

use super::{Asker, Launcher, Request, Response, lock};
use crate::classic::Undone;
use crate::program::{Places, Program, ProgramView, Removed};
use crate::run::is_playing;
use crate::store::claim;
use crate::text::{Message, Result, say};

/// Whether this RuSzyna may change its own files now.
enum Claim {
    /// Yes, as long as this is kept. Without a file where none can be made.
    Held(#[allow(dead_code)] Option<File>),
    /// Another window or a command line is at it.
    Taken,
}

impl Claim {
    /// How the program is. A change which was cut short is undone by this, but not one which another RuSzyna is making right now.
    fn view(&self, program: &Program) -> Result<ProgramView> {
        match self {
            Self::Held(_) => program.view(),
            Self::Taken => program.seen(),
        }
    }
}

impl Launcher {
    fn claim(&self) -> Claim {
        let cache = &self.folders.cache;
        // after a removal with all files of the player their folder isn't made again
        if !cache.root().is_dir() {
            return Claim::Held(None);
        }
        match claim(cache, "program.lock") {
            Ok(Some(file)) => Claim::Held(Some(file)),
            Ok(None) => Claim::Taken,
            // a disk which can't do this is no reason never to update
            Err(_) => Claim::Held(None),
        }
    }

    pub(super) fn own_program(&self) -> Result<Program> {
        let places = self.options.program_places.clone();
        let places = places.unwrap_or_else(Places::of_this_computer);
        match &self.options.program_folder {
            Some(folder) => Ok(Program::at(folder, places)),
            None => Program::of_this_one(places),
        }
    }

    /// Registers the links anew which an earlier version told the system of so that a link could bring options along. For the start of
    /// the launcher.
    pub fn mend_links(&self) -> Result<()> {
        let program = self.own_program()?;
        let _one_at_a_time = lock(&self.changing);
        program.mend_links()
    }

    /// Puts the folder of the original back as it was. If the game was moved and the player hasn't said where to, it is looked for where
    /// games usually are; the journal tells whether one is it.
    pub(super) fn put_back_classic(&self, game: &Path) -> Result<Undone> {
        let is_gone = |undone: &Result<Undone>| matches!(undone, Err(failure) if failure.message.key == "classic.game_gone");
        let undone = self.classic(game)?.undo();
        if !is_gone(&undone) || game.is_dir() {
            return undone;
        }
        for found in self.find() {
            let moved = self.classic(&found.root)?.undo();
            if !is_gone(&moved) {
                return moved;
            }
        }
        undone
    }

    pub(super) fn program_request(&self, request: &Request, asker: Asker<'_>) -> Result<Response> {
        let program = self.own_program()?;
        let _one_at_a_time = lock(&self.changing);
        let claim = self.claim();
        if let Request::DiscordLink { application, opens } = request {
            // it touches no file of the program, so a game may run
            program.opens_from_discord(application, *opens)?;
            return Ok(Response::Program(Box::new(claim.view(&program)?)));
        }
        let looks = matches!(request, Request::Program {} | Request::InspectUpdate { .. });
        if !looks && is_playing(&self.folders.logs()?) {
            return Err(say!("program.playing").into());
        }
        if !looks && matches!(claim, Claim::Taken) {
            return Err(say!("program.busy").into());
        }
        let before = claim.view(&program)?;
        // a program which runs can't be replaced
        let _hold = (!looks).then(|| self.painter.hold());
        let pace = asker.pace();
        let mut go_on = |done, total, item: &str| {
            pace.progress(say!("work.installing"), done, total, item);
            asker.go_on()
        };
        match request {
            Request::InstallProgram { from, to, desktop } => {
                let to = to.as_deref();
                if let (Some(to), Some(game)) = (to, self.remembered()?.game) {
                    // nothing is written into the folder of the game, whoever asks for it
                    rsz_vfs::UserDir::open(to, &[&game])
                        .map_err(|_| say!("error.in_game", path = to.display()))?;
                }
                let new = program.install(from.as_deref(), to, *desktop, &mut go_on)?;
                return Ok(Response::Program(Box::new(new.view()?)));
            }
            Request::InspectUpdate { path } => return Ok(Response::Update(program.look_at(path)?)),
            Request::UpdateProgram { path } => program.update(path, &mut go_on)?,
            Request::InstallUpdate {} => {
                let updates = self.updates()?;
                let package = updates.package(&before.version)?;
                program.update(&package, &mut go_on)?;
                // the next start tells of it, and deletes the package. That it can't be noted is no reason to call the update a failure
                let _ = updates.was_installed(&program.seen()?.version);
            }
            Request::RollBackProgram {} => program.roll_back()?,
            Request::RemoveProgram { player_files } => {
                return self.remove_program(&program, *player_files, claim);
            }
            _ => return Ok(Response::Program(Box::new(before))),
        }
        let now = program.view()?;
        // the change is made, whether this can be noted or not
        let _ = self.version_changed(&before.version, &now.version);
        Ok(Response::Program(Box::new(now)))
    }

    fn remove_program(&self, program: &Program, player_files: bool, claim: Claim) -> Result<Response> {
        let folder = program.view()?.folder;
        // the journal of the changes in the folder of the original is among the files of the player, and nobody else can undo them
        if let Some(game) = self.remembered()?.game {
            let classic = self.classic(&game)?;
            if classic.applied()?.is_some() || classic.is_changed() {
                self.put_back_classic(&game)?;
            }
        }
        let removed = program.remove()?;
        // its file is one of those of the player
        drop(claim);
        if player_files {
            for dir in [&self.folders.cache, &self.folders.settings, &self.folders.data] {
                let root = dir.root();
                if root.exists() {
                    std::fs::remove_dir_all(root).map_err(crate::text::io_failure(root))?;
                }
                // `RuSzyna` above them, when it is empty now
                if let Some(above) = root.parent() {
                    let _ = std::fs::remove_dir(above);
                }
            }
        }
        Ok(Response::Removed(farewell(&folder, &removed)))
    }
}

/// What the player hears when RuSzyna is gone, with all that isn't.
pub(super) fn farewell(folder: &Path, removed: &Removed) -> Message {
    let aside: Vec<_> = (removed.aside.iter())
        .map(|path| path.display().to_string())
        .collect();
    let (left, aside) = (removed.left, aside.join(", "));
    match (left, aside.is_empty()) {
        (0, true) => say!("program.removed"),
        (0, false) => say!("program.aside", programs = aside),
        (_, true) => say!("program.left", path = folder.display(), count = left),
        (_, false) => say!(
            "program.left_and_aside",
            path = folder.display(),
            count = left,
            programs = aside
        ),
    }
}

// SPDX-License-Identifier: MPL-2.0
//! Requests about newer versions of RuSzyna: whether there is one, and fetching it. Putting it in is a change of the program.

use super::{Asker, FILE, Launcher, Request, Response, lock};
use crate::program::{ProgramState, ProgramView};
use crate::store::write_json;
use crate::system::drivers::compare_versions;
use crate::text::{Result, say};
use crate::updates::{UpdateWay, Updates, UpdatesView};

/// How a newer version gets to a program which is here like this.
fn way(program: &ProgramView) -> UpdateWay {
    let in_bundle = || program.folder.ends_with("Contents/MacOS");
    match program.state {
        ProgramState::Installed | ProgramState::Portable => UpdateWay::Here,
        ProgramState::Loose if cfg!(target_os = "macos") && in_bundle() => UpdateWay::Page,
        ProgramState::Loose => UpdateWay::None,
    }
}

impl Launcher {
    /// What was heard of newer versions and fetched of them.
    pub(super) fn updates(&self) -> Result<Updates> {
        let folder = self.folders.cache.subfolder("updates")?;
        Ok(Updates::new(folder, self.options.releases.clone()))
    }

    pub(super) fn updates_request(&self, request: &Request, asker: Asker<'_>) -> Result<Response> {
        let (program, updates) = (self.own_program()?.seen()?, self.updates()?);
        let (here, way) = (program.version.as_str(), way(&program));
        let mut installed = None;
        match request {
            Request::LookForUpdate { again } => updates.look(*again, crate::date::now())?,
            Request::FetchUpdate {} => {
                match (way, updates.offer(here).1) {
                    (UpdateWay::Here, _) | (_, None) => {}
                    (UpdateWay::Page, Some(offer)) => {
                        return Err(say!("updates.by_hand", page = offer.page).into());
                    }
                    (UpdateWay::None, _) => return Err(say!("program.not_released").into()),
                }
                let pace = asker.pace();
                updates.fetch(here, &mut |done, total, item| {
                    pace.progress(say!("work.fetching_update"), done, total, item);
                    asker.go_on()
                })?;
            }
            _ => installed = updates.take_installed(here),
        }
        let (checked, mut offer) = updates.offer(here);
        if let Some(offer) = &mut offer {
            let _one_at_a_time = lock(&self.changing);
            let declined = self.remembered()?.declined_update;
            offer.declined =
                declined.is_some_and(|declined| compare_versions(&offer.version, &declined).is_le());
        }
        Ok(Response::Updates(Box::new(UpdatesView {
            version: program.version,
            way,
            checked,
            offer,
            installed,
        })))
    }

    /// Remembers what a change of the program says of newer versions: whoever goes back from one doesn't want it put in again.
    /// `changing` is held by who calls this.
    pub(super) fn version_changed(&self, before: &str, now: &str) -> Result<()> {
        let mut remembered = self.remembered()?;
        let declined = compare_versions(now, before).is_lt().then(|| before.to_owned());
        if remembered.declined_update != declined {
            remembered.declined_update = declined;
            write_json(&self.folders.settings, FILE, &remembered)?;
        }
        Ok(())
    }
}

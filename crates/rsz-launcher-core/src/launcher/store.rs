// SPDX-License-Identifier: MPL-2.0
//! Requests about add-ons.

use std::time::{Duration, Instant};

use rsz_addon::{Reporter, Stage, Store};
use rsz_vfs::UserDir;

use super::{Asker, Launcher, Pace, Request, Response, lock};
use crate::addons::{self, AddonsView, Archive, ScriptChoice};
use crate::text::{Message, Result, say};

/// How long to wait for somebody else who has the add-ons open.
const PATIENCE: Duration = Duration::from_secs(2);

fn stage_name(stage: Stage) -> Message {
    match stage {
        Stage::Inspecting => say!("work.inspecting"),
        Stage::Unpacking => say!("work.unpacking"),
        Stage::Finishing => say!("work.finishing"),
        Stage::Verifying => say!("work.verifying"),
    }
}

fn check_name(stage: &str) -> Message {
    match stage {
        "vehicles" => say!("work.checking_vehicles"),
        "models" => say!("work.checking_models"),
        "sceneries" => say!("work.checking_sceneries"),
        "tracks" => say!("work.checking_tracks"),
        "materials" => say!("work.checking_materials"),
        "textures" => say!("work.checking_textures"),
        _ => say!("work.verifying"),
    }
}

fn told<'p>(asker: Asker<'p>, pace: &'p Pace<'_>) -> Reporter<impl FnMut(&rsz_addon::Progress<'_>) + 'p> {
    Reporter::new(asker.cancel.clone(), move |now: &rsz_addon::Progress<'_>| {
        pace.progress(stage_name(now.stage), now.done, now.total, now.file);
    })
}

impl Launcher {
    /// Opens the add-ons for one action. Between the actions they are free for others, as for the command line beside a window.
    pub(super) fn with_store<T>(&self, act: impl FnOnce(&mut Store) -> Result<T>) -> Result<T> {
        let root = self.folders.addons()?;
        // without a game there is nothing to keep out of
        let game = self.found()?.map(|found| found.root);
        let protected: Vec<&std::path::Path> = game.as_deref().into_iter().collect();
        let began = Instant::now();
        let mut store = loop {
            match Store::open(UserDir::open(root.root(), &protected)?) {
                Err(rsz_addon::Error::Busy) if began.elapsed() < PATIENCE => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                Err(rsz_addon::Error::Busy) => return Err(say!("error.busy").into()),
                opened => break opened?,
            }
        };
        act(&mut store)
    }

    pub(super) fn change_addons(&self, request: &Request) -> Result<Response> {
        self.with_store(|store| {
            match request {
                Request::EnableAddon { id, enabled } => store.set_enabled(id, *enabled)?,
                Request::OrderAddons { ids } => {
                    store.set_order(&ids.iter().map(String::as_str).collect::<Vec<_>>())?
                }
                Request::UninstallAddon { id } => store.uninstall(id)?,
                Request::RollBackAddon {
                    id,
                    number: Some(number),
                } => {
                    store.use_package(id, *number)?;
                }
                Request::RollBackAddon { id, number: None } => {
                    store.roll_back(id)?;
                }
                Request::DropOldAddon { id } => store.drop_others(id)?,
                _ => {}
            }
            Ok(Response::Addons(Box::new(AddonsView::new(store)?)))
        })
    }

    pub(super) fn inspect_addon(&self, archive: &Archive, asker: Asker<'_>) -> Result<Response> {
        let content = self.content(false)?;
        let pace = asker.pace();
        self.with_store(|store| {
            let plan = addons::inspect(archive, &content.base, store, &mut told(asker, &pace))?;
            Ok(Response::Plan(Box::new(plan)))
        })
    }

    pub(super) fn install_addon(
        &self,
        archive: &Archive,
        scripts: &ScriptChoice,
        asker: Asker<'_>,
    ) -> Result<Response> {
        let content = self.content(false)?;
        let pace = asker.pace();
        self.with_store(|store| {
            addons::install(archive, scripts, &content.base, store, &mut told(asker, &pace))?;
            Ok(Response::Addons(Box::new(AddonsView::new(store)?)))
        })
    }

    pub(super) fn check_addon(&self, id: Option<&str>, asker: Asker<'_>) -> Result<Response> {
        let content = self.content(false)?;
        let pace = asker.pace();
        let progress =
            |stage: &str, done, total, item: &str| pace.progress(check_name(stage), done, total, item);
        self.with_store(|store| {
            let found = addons::check(id, &content.vfs, &content.base, store, asker.cancel, &progress)?;
            Ok(Response::Check(Box::new(found)))
        })
    }

    /// Forgets the lists, as after the folder of the game was changed.
    pub(super) fn forget_content(&self) {
        *lock(&self.content) = None;
    }
}

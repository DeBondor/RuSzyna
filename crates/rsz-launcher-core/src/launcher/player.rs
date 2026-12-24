// SPDX-License-Identifier: MPL-2.0
//! Requests about settings, keys, the player and the servers.

use std::path::Path;

use super::{DriveRow, HardwareView, Launcher, ProfileView, Request, Response, SettingsView, lock};
use crate::date::Date;
use crate::devices::{self, DeviceChange};
use crate::profile::{self, Drives, ExportFormat, export, statistics};
use crate::saves::Saves;
use crate::sessions::{Servers, fetch, read_list, write_list};
use crate::settings::keys::{self, KeyChange, Place};
use crate::settings::{self, Settings, realism, sections, set_realism, suggested_quality};
use crate::text::{Level, Notice, Result, say};

impl Launcher {
    fn settings_view(&self, settings: &Settings) -> Response {
        let (suggested, reason) = suggested_quality(self.hardware());
        Response::Settings(Box::new(SettingsView {
            sections: sections(settings),
            realism: realism(settings),
            suggested,
            reason,
            notices: std::mem::take(&mut *lock(&self.notices)),
        }))
    }

    pub(super) fn change_settings(&self, request: &Request) -> Result<Response> {
        let _one_at_a_time = lock(&self.changing);
        let mut settings = self.settings()?;
        match request {
            Request::ChangeSetting { id, value } => settings.set(id, value)?,
            Request::ResetSetting { id } => settings.reset(id.as_deref())?,
            Request::SetRealism { realism } => set_realism(&mut settings, *realism),
            Request::SuggestSettings {} => settings.graphics.quality = suggested_quality(self.hardware()).0,
            _ => return Ok(self.settings_view(&settings)),
        }
        settings.save(&self.folders.settings)?;
        Ok(self.settings_view(&settings))
    }

    pub(super) fn import_settings(&self) -> Result<Response> {
        let (root, _) = self.game()?;
        let _one_at_a_time = lock(&self.changing);
        let dir = &self.folders.settings;
        let mut settings = self.settings()?;
        let (mut input, _) = keys::load(dir)?;
        let imported = settings::import(&root, &mut settings, &mut input)?;
        settings.save(dir)?;
        keys::save(dir, &input)?;
        Ok(Response::Imported(imported))
    }

    pub(super) fn keys(&self, place: Place, search: &str, change: Option<&KeyChange>) -> Result<Response> {
        let _one_at_a_time = lock(&self.changing);
        let (mut config, notices) = keys::load(&self.folders.settings)?;
        lock(&self.notices).extend(notices);
        if let Some(change) = change {
            keys::change(&mut config, place, change)?;
            keys::save(&self.folders.settings, &config)?;
        }
        Ok(Response::Keys(Box::new(keys::keys(&config, place, search))))
    }

    pub(super) fn devices(&self, place: Place, change: Option<&DeviceChange>) -> Result<Response> {
        let _one_at_a_time = lock(&self.changing);
        let (mut config, notices) = keys::load(&self.folders.settings)?;
        if let Some(change) = change {
            devices::change(&mut config, place, change)?;
            keys::save(&self.folders.settings, &config)?;
        }
        let mut view = devices::devices(&config, &self.options.devices, place);
        view.notices.splice(0..0, notices);
        Ok(Response::Devices(Box::new(view)))
    }

    pub(super) fn saves(&self, request: &Request) -> Result<Response> {
        let saves = Saves::open(self.folders.saves()?);
        let _one_at_a_time = lock(&self.changing);
        match request {
            Request::RenameSave { id, name } => saves.rename(id, name)?,
            Request::RemoveSave { id } => saves.remove(id)?,
            _ => {}
        }
        Ok(Response::Saves(saves.list()?))
    }

    pub(super) fn change_profile(&self, request: &Request) -> Result<Response> {
        let dir = self.folders.profile()?;
        let _one_at_a_time = lock(&self.changing);
        let log = Drives::open(dir.clone());
        match request {
            Request::SetName { name } => profile::set_name(&dir, name)?,
            Request::SetAvatar { path } => profile::set_avatar(&dir, path.as_deref())?,
            Request::RemoveDrive { id } => log.remove(id.as_deref())?,
            _ => {}
        }
        let (player, notice) = profile::load(&dir)?;
        lock(&self.notices).extend(notice);
        let drives = log.list()?;
        let statistics = statistics(&drives);
        let rows = drives.into_iter().rev().map(|drive| DriveRow {
            score: drive.score(),
            drive,
        });
        Ok(Response::Profile(Box::new(ProfileView {
            player,
            statistics,
            drives: rows.collect(),
        })))
    }

    pub(super) fn export_drives(&self, to: &Path, format: ExportFormat, with_name: bool) -> Result<Response> {
        let dir = self.folders.profile()?;
        let (player, _) = profile::load(&dir)?;
        let drives = Drives::open(dir).list()?;
        let name = with_name.then_some(player.name.as_str());
        self.write_for_player(to, export(&drives, name, format, self.language()).as_bytes())
    }

    pub(super) fn change_servers(&self, request: &Request) -> Result<Response> {
        let servers = Servers::open(self.folders.profile()?);
        let mut notices = Vec::new();
        // an address may take long to answer, and others needn't wait for it
        let list = match request {
            Request::ImportServers { from } => {
                let (list, wrong) = read_list(&fetch(from)?);
                if !wrong.is_empty() {
                    let lines = wrong
                        .iter()
                        .take(20)
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", ");
                    notices.push(Notice {
                        level: Level::Warning,
                        message: say!("servers.wrong_lines", lines = lines),
                    });
                }
                list
            }
            Request::AddServer(server) => vec![server.clone()],
            _ => Vec::new(),
        };
        let _one_at_a_time = lock(&self.changing);
        if let Request::RemoveServer { invitation } = request {
            servers.remove(invitation)?;
        } else if !list.is_empty() {
            let new = servers.add(&list)?;
            notices.push(Notice {
                level: Level::Note,
                message: say!("servers.added", count = new),
            });
        }
        let (servers, notice) = servers.list()?;
        notices.extend(notice);
        Ok(Response::Servers { servers, notices })
    }

    pub(super) fn export_servers(&self, to: &Path) -> Result<Response> {
        let (servers, _) = Servers::open(self.folders.profile()?).list()?;
        self.write_for_player(to, write_list(&servers).as_bytes())
    }

    pub(super) fn hardware_view(&self) -> Response {
        let hardware = self.hardware().clone();
        let (suggested, reason) = suggested_quality(&hardware);
        let mut notices = self.driver_notices();
        notices.extend(hardware.notices(Date::of(crate::date::now())));
        Response::Hardware(Box::new(HardwareView {
            hardware,
            notices,
            suggested,
            reason,
        }))
    }
}

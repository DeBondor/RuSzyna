// SPDX-License-Identifier: MPL-2.0
//! What a game does for a session with others and for the saved drives.

use std::sync::Arc;

use rsz_input::{Action, Command, InputEvent, Phase, PlayerAction};
use rsz_launcher_core::saves::SaveKind;
use rsz_net::roles::Permission;
use rsz_render::capture::Offscreen;

use super::{Game, State};
use crate::play::Play;
use crate::screens::Menu;
use crate::session::SessionAct;
use crate::session::saving::SaveWish;
use crate::text::say;
use crate::world::Act;

/// The width of the picture of a drive, pixels.
const PICTURE: u32 = 480;

impl Game {
    pub(super) fn session_act(&mut self, act: SessionAct) {
        if let State::Playing(play) = &mut self.state {
            play.act(Act::Session(act));
        }
    }

    /// The keys to speak, to write and to save. True when it was one of them.
    pub(super) fn session_key(&mut self, event: &InputEvent) -> bool {
        let pressed = event.phase == Phase::Press;
        match event.action {
            Action::Player(PlayerAction::PushToTalk) => {
                if !pressed {
                    if event.phase == Phase::Release {
                        self.speech.hold(false);
                    }
                } else if self.session().is_some() {
                    if self.settings.sound.microphone {
                        self.speech.hold(true);
                    } else {
                        // nothing is heard before the player has said so
                        self.open(Menu::Microphone);
                    }
                }
            }
            Action::Player(PlayerAction::Chat) => {
                if pressed && self.session().is_some() && self.menus.is_empty() {
                    self.open(Menu::Chat);
                }
            }
            Action::Command(Command::SnapshotSave) => {
                if pressed {
                    self.save_drive(String::new(), SaveKind::ByHand);
                }
            }
            _ => return false,
        }
        true
    }

    /// Goes on with the voice of the player, and saves the drive when it is time. `seconds` are those which were played.
    pub(super) fn keep(&mut self, play: &mut Play, seconds: f64) {
        if !self.menus.is_empty() {
            self.speech.hold(false);
        }
        let session = play.scene().session.clone();
        let may_speak = session.as_ref().is_some_and(|session| {
            let muted = session.player(session.me).is_some_and(|me| me.muted);
            session.may(Permission::Voice) && !muted
        });
        let way = session.as_ref().and_then(|session| session.voice_way);
        let allowed = self.settings.sound.microphone && may_speak;
        for voice in self.speech.update(way, allowed) {
            play.act(Act::Session(SessionAct::Speak(voice)));
        }
        let ours = session.is_none_or(|session| session.leads);
        let every = f64::from(self.settings.general.autosave_minutes) * 60.0;
        self.unsaved += seconds;
        if every > 0.0 && self.unsaved >= every {
            self.unsaved = 0.0;
            if ours && self.ways.saves.is_some() {
                play.act(Act::Save(SaveWish {
                    name: String::new(),
                    kind: SaveKind::Automatic,
                    picture: None,
                    keep: self.settings.general.autosaves_kept as usize,
                }));
            }
        }
    }

    /// Has the drive saved, with a small picture of what is seen now.
    pub(super) fn save_drive(&mut self, name: String, kind: SaveKind) {
        let picture = self.small_picture();
        let State::Playing(play) = &mut self.state else {
            return;
        };
        self.unsaved = 0.0;
        play.act(Act::Save(SaveWish {
            name,
            kind,
            picture,
            keep: self.settings.general.autosaves_kept as usize,
        }));
    }

    fn small_picture(&mut self) -> Option<Arc<Vec<u8>>> {
        let (width, height) = self.size;
        if width == 0 || height == 0 {
            return None;
        }
        let gpu = self.renderer.gpu.clone();
        let offscreen = Offscreen::new(&gpu, width, height);
        self.picture_into(&offscreen, false);
        let image = offscreen
            .read(&gpu)
            .map_err(|error| tracing::warn!("no picture of the drive: {error}"))
            .ok()?;
        let png = shrink(&image, PICTURE).to_png();
        png.map(Arc::new)
            .map_err(|error| tracing::warn!("no picture of the drive: {error}"))
            .ok()
    }

    /// A word about saving came: the player may be waiting for it to leave.
    pub(super) fn follow_saving(&mut self, key: &str) {
        let done = key == "save.done";
        if !self.leaves || !(done || key.starts_with("save.")) {
            return;
        }
        self.leaves = false;
        if done {
            self.saved_and_over = true;
        } else {
            // the reason is to be read
            self.close_menu();
        }
    }

    pub(super) fn list_drives(&mut self) {
        let listed = self.ways.saves.as_ref().map(|saves| saves.list());
        self.session_state.drives = match listed {
            Some(Ok(drives)) => drives,
            Some(Err(failure)) => {
                self.toasts.say(failure.message);
                Vec::new()
            }
            None => Vec::new(),
        };
    }

    pub(super) fn delete_drive(&mut self, id: &str) {
        if let Some(saves) = &self.ways.saves {
            match saves.remove(id) {
                Ok(()) => self.toasts.say(say("saves.deleted")),
                Err(failure) => self.toasts.say(failure.message),
            }
        }
        self.list_drives();
    }
}

/// A picture made smaller, each of its points the mean of those it stands for.
fn shrink(image: &rsz_texture::Image, width: u32) -> rsz_texture::Image {
    let by = (image.width / width.max(1)).max(1);
    if by == 1 {
        return image.clone();
    }
    let (wide, high) = (image.width / by, image.height / by);
    let mut rgba = Vec::with_capacity((wide * high * 4) as usize);
    for y in 0..high {
        for x in 0..wide {
            let mut sum = [0_u32; 4];
            for inner in 0..by * by {
                let (column, row) = (x * by + inner % by, y * by + inner / by);
                let at = ((row * image.width + column) * 4) as usize;
                for (sum, part) in sum.iter_mut().zip(image.rgba.get(at..at + 4).unwrap_or(&[0; 4])) {
                    *sum += u32::from(*part);
                }
            }
            rgba.extend(sum.map(|sum| (sum / (by * by)) as u8));
        }
    }
    rsz_texture::Image {
        width: wide,
        height: high,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_smaller_picture_has_the_mean_of_its_points() {
        let rgba = (0..8 * 4)
            .flat_map(|n| [if n % 2 == 0 { 0 } else { 200 }, 10, 20, 255])
            .collect();
        let small = shrink(
            &rsz_texture::Image {
                width: 8,
                height: 4,
                rgba,
            },
            4,
        );
        assert_eq!((small.width, small.height), (4, 2));
        assert!(small.rgba.chunks(4).all(|point| point == [100, 10, 20, 255]));
    }
}

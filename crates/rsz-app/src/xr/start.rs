// SPDX-License-Identifier: MPL-2.0
//! How the game comes by a headset, and what the player is told when there is none.
//!
//! The runtime of the headset has a say in which graphics card draws and how its device is made, so it is asked before the card is opened.
//! Nothing of this is touched unless the player switched the headset on.

use std::sync::Arc;

use rsz_launcher_core::settings::Settings;
use rsz_launcher_core::text::Message;
use rsz_render::{DeviceMaker, Gpu};
use rsz_xr::{Headset, HeadsetSystem, OpenXrHeadset, UnavailableReason};

use crate::text::{say, say_with_message};

/// A headset which was looked for and is waiting for its graphics device, or why there is none.
#[derive(Debug)]
pub struct Looked(Result<Arc<HeadsetSystem>, UnavailableReason>);

/// Looks for a headset, if the player wants one. Otherwise nothing is loaded and nobody is asked.
pub fn look(settings: &Settings) -> Option<Looked> {
    settings.graphics.headset.then(|| {
        let found = HeadsetSystem::find().map(Arc::new);
        match &found {
            Ok(system) => tracing::info!("a headset: {:?}", system.info()),
            Err(reason) => tracing::warn!("no headset: {reason}"),
        }
        Looked(found)
    })
}

impl Looked {
    /// What has to make the graphics device. `None` if anybody may.
    pub fn maker(&self) -> Option<Arc<dyn DeviceMaker>> {
        let system = self.0.as_ref().ok()?;
        Some(Arc::clone(system) as Arc<dyn DeviceMaker>)
    }

    /// Begins with the headset on a graphics device, which should have been made by [`Looked::maker`].
    pub fn open(self, gpu: &Gpu) -> Result<Box<dyn Headset>, Message> {
        let opened = self.0.and_then(|system| OpenXrHeadset::open(&system, gpu));
        match opened {
            Ok(headset) => Ok(Box::new(headset)),
            Err(reason) => {
                tracing::warn!("the headset isn't used: {reason}");
                Err(why(&reason))
            }
        }
    }
}

/// What the player is told when there is no headset. What the runtime said stands in the log.
pub fn why(reason: &UnavailableReason) -> Message {
    let reason = say(match reason {
        UnavailableReason::LoaderNotFound { .. } | UnavailableReason::RuntimeNotFound(_) => {
            "headset.no_runtime"
        }
        UnavailableReason::NoHeadset(_) | UnavailableReason::Disabled => "headset.none",
        UnavailableReason::UnsupportedGraphics { .. } => "headset.graphics",
    });
    say_with_message("say.no_headset", "reason", &reason)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_is_asked_while_it_is_switched_off() {
        assert!(!Settings::default().graphics.headset, "off at first");
        assert!(look(&Settings::default()).is_none());
    }

    /// On a computer without any of it.
    #[test]
    fn the_player_learns_why_there_is_none() {
        let empty = tempfile::tempdir().expect("a folder");
        let none = HeadsetSystem::find_in_dir(empty.path()).expect_err("there is no loader here");
        let looked = Looked(Err(none.clone()));
        assert!(looked.maker().is_none(), "the card is made as ever");
        let message = why(&none);
        assert!(
            message.en.contains("OpenXR") && message.pl.contains("OpenXR"),
            "{message:?}"
        );
        assert!(!message.en.contains('{') && !message.en.contains(&*empty.path().to_string_lossy()));
        let others = [
            UnavailableReason::NoHeadset("made up".into()),
            UnavailableReason::UnsupportedGraphics {
                backend: "Metal".into(),
                detail: "made up".into(),
            },
        ];
        for reason in others {
            let other = why(&reason);
            assert_ne!(other.en, message.en);
            assert!(!other.en.contains("made up"), "{other:?}");
        }
    }
}

// SPDX-License-Identifier: MPL-2.0
//! What the connected devices report right now. They are asked on a thread of their own, and only while the player looks at them.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui_kit::{App, Context, Global, Task};
use rsz_input::{GilrsPads, PadSource, PadState};

use super::Devices;

/// How long between two looks at the devices: as often as a picture is drawn.
const PAUSE: Duration = Duration::from_millis(16);

/// Opens the devices, on the thread which asks them.
type Open = Arc<dyn Fn() -> Option<Box<dyn PadSource>> + Send + Sync>;

/// Other devices than those of this computer, for tests and pictures.
pub struct PadsFrom(pub Open);

impl Global for PadsFrom {}

/// The devices as they are now, for as long as this is kept.
#[derive(Default)]
pub struct Live {
    pads: Vec<PadState>,
    running: Option<(Arc<AtomicBool>, Task<()>)>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Live {
    /// Asks no more. The thread ends with its next look.
    pub fn stop(&mut self) {
        if let Some((goes, _)) = self.running.take() {
            goes.store(false, Ordering::Relaxed);
        }
        self.pads.clear();
    }

    /// Whether the devices are being asked.
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// What a device reports. Two of the same name are told apart by nobody, so both count.
    pub fn of<'l>(&'l self, device: &str) -> impl Iterator<Item = &'l PadState> {
        let device = device.to_owned();
        self.pads.iter().filter(move |pad| pad.name == device)
    }

    /// The names of all which are there.
    fn names(&self) -> Vec<&str> {
        self.pads.iter().map(|pad| pad.name.as_str()).collect()
    }

    /// Takes a new report. Tells what is new in it.
    fn take(&mut self, pads: Vec<PadState>) -> New {
        let pressed = pads.iter().find_map(|pad| {
            let before = self.pads.iter().find(|one| one.id == pad.id)?;
            let new = pad.buttons.difference(&before.buttons).next()?;
            Some((pad.name.clone(), new.name().to_string(), u32::from(new.0)))
        });
        let names: BTreeSet<_> = pads.iter().map(|pad| pad.name.as_str()).collect();
        let others = names != self.names().into_iter().collect();
        self.pads = pads;
        New { pressed, others }
    }
}

/// What a report has brought.
#[derive(Clone, Debug, PartialEq, Eq)]
struct New {
    /// The device, the name and the number of a button which was pressed just now.
    pressed: Option<(String, String, u32)>,
    /// Something was connected or taken away.
    others: bool,
}

impl Devices {
    /// Begins to ask the devices, if nobody does yet.
    pub(super) fn go_live(&mut self, cx: &mut Context<Self>) {
        if self.live.is_running() {
            return;
        }
        let open = open(cx);
        let goes = Arc::new(AtomicBool::new(true));
        let (sender, mut reports) = mpsc::unbounded();
        let going = goes.clone();
        let thread = std::thread::Builder::new().name("pads".to_owned());
        let started = thread.spawn(move || {
            let Some(mut source) = open() else {
                return;
            };
            let mut last = Vec::new();
            while going.load(Ordering::Relaxed) {
                let now = source.pads();
                if now != last {
                    last.clone_from(&now);
                    if sender.unbounded_send(now).is_err() {
                        return;
                    }
                }
                std::thread::sleep(PAUSE);
            }
        });
        // without it the devices are there as before, only at rest
        if started.is_err() {
            return;
        }
        let first = self.live.pads.is_empty();
        let task = cx.spawn(async move |this, cx| {
            let mut first = first;
            while let Some(report) = reports.next().await {
                let gone = this.update(cx, |devices, cx| {
                    let new = devices.live.take(report);
                    // the first report tells of what was there when the page was opened
                    if new.others && !first {
                        devices.look_again(cx);
                    }
                    if let Some((device, button, number)) = new.pressed {
                        devices.pressed(&device, &button, number, cx);
                    }
                    cx.notify();
                });
                if gone.is_err() {
                    return;
                }
                first = false;
            }
        });
        self.live.running = Some((goes, task));
    }
}

/// How the devices are opened: those of the computer, if nobody has put others in their place.
fn open(cx: &App) -> Open {
    let given = cx.try_global::<PadsFrom>().map(|from| from.0.clone());
    given.unwrap_or_else(|| Arc::new(|| Some(Box::new(GilrsPads::new().ok()?) as Box<dyn PadSource>)))
}

#[cfg(test)]
mod tests {
    use rsz_input::PadButton;
    use rsz_launcher_core::devices::invented_pad;

    use super::*;

    #[test]
    fn a_report_tells_of_a_press_once_and_of_what_was_connected() {
        let mut live = Live::default();
        let rest = invented_pad(1, "One");
        let mut held = rest.clone();
        held.buttons.insert(PadButton::WEST);
        let new = live.take(vec![rest.clone()]);
        assert_eq!((new.pressed, new.others), (None, true));
        let new = live.take(vec![held.clone()]);
        let west = ("One".to_owned(), "west".to_owned(), u32::from(PadButton::WEST.0));
        assert_eq!((new.pressed, new.others), (Some(west), false));
        assert_eq!(live.take(vec![held.clone()]).pressed, None, "it is still held");
        assert_eq!(live.of("One").count(), 1);
        assert_eq!(live.of("Two").count(), 0);
        // one which comes with a button held was not pressed here
        let other = PadState {
            id: 2,
            name: "Two".to_owned(),
            ..held
        };
        let new = live.take(vec![rest, other]);
        assert_eq!((new.pressed, new.others), (None, true));
        live.stop();
        assert!(!live.is_running() && live.names().is_empty());
    }
}

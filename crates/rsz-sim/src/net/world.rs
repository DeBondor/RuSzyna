// SPDX-License-Identifier: MPL-2.0
//! The world of a moment for whoever joins, made ready beside the game: writing down and packing a large scenery takes longer than a
//! picture may, and the network waits as long as the game has the session.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use rsz_net::channel::ChannelId;
use rsz_net::host::HostSession;
use rsz_net::state::{PackedState, WorldState};

use super::parcel::VERSION;
use crate::sim::Simulation;

/// It has had time enough by then \[s\], and is waited for.
const PACKED_WITHIN: f64 = 2.0;

/// The world on its way to those who wait for it.
#[derive(Debug, Default)]
pub(super) struct Packing {
    /// ... and since when \[s\]. Nothing comes if it can't be made.
    coming: Option<(Receiver<PackedState>, f64)>,
    /// It is made at once and not beside the game: for a session whose clock isn't that of the wall, where a thread would be done at another
    /// moment each time.
    pub at_once: bool,
}

impl Packing {
    /// Somebody waits for the world: it is the one of this very moment, and what changes from now on follows it.
    pub fn begin(&mut self, simulation: &Simulation, session: &mut HostSession) {
        if !session.begin_world() {
            return;
        }
        let state = match simulation.state(false) {
            Ok(state) => state,
            Err(error) => {
                tracing::error!("the world can't be sent: {error}");
                return session.abandon_world();
            }
        };
        let (give, coming) = channel();
        let work = move || match state.to_bytes() {
            Ok(bytes) => {
                let world = WorldState::default().with(ChannelId::WORLD, VERSION, bytes);
                // nobody listens any more if the session is over
                let _ = give.send(world.pack());
            }
            Err(error) => tracing::error!("the world can't be sent: {error}"),
        };
        if self.at_once {
            work();
            self.coming = Some((coming, session.time()));
            return self.go_on(session);
        }
        match std::thread::Builder::new().name("rsz world".into()).spawn(work) {
            Ok(_) => self.coming = Some((coming, session.time())),
            Err(error) => {
                tracing::error!("there is no thread to make the world ready: {error}");
                session.abandon_world();
            }
        }
    }

    /// Gives the world to the session as soon as it is ready. Those who wait for one which can't be made are told so, and the next ones
    /// can still come.
    pub fn go_on(&mut self, session: &mut HostSession) {
        let Some((coming, since)) = &self.coming else {
            return;
        };
        let world = if session.time() - since > PACKED_WITHIN {
            coming.recv().ok()
        } else {
            match coming.try_recv() {
                Ok(world) => Some(world),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => None,
            }
        };
        self.coming = None;
        match world {
            Some(world) => session.finish_world(world),
            None => session.abandon_world(),
        }
    }
}

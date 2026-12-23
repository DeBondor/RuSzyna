// SPDX-License-Identifier: MPL-2.0
//! Asking the launcher without holding up the window: the work is done in the background, and its news and its answer come
//! back to the view which asked.

use std::collections::VecDeque;
use std::sync::Arc;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui_kit::{AppContext as _, Context};
use rsz_launcher_core::launcher::{Cancel, Event, RecordRequest, RecordResponse, Request, Response};
use rsz_launcher_core::text::Result;

use crate::backend::Backend;

/// Asks, and gives the answer to `done` when it is there, if the view still is.
pub fn ask<V: 'static>(
    backend: &Arc<dyn Backend>,
    request: Request,
    cx: &mut Context<V>,
    done: impl FnOnce(&mut V, Result<Response>, &mut Context<V>) + 'static,
) {
    job(backend, request, cx, |_, _, _| (), done);
}

/// Asks about what is kept of drives and of crashes. The work is stopped with what is returned.
pub fn ask_records<V: 'static>(
    backend: &Arc<dyn Backend>,
    request: RecordRequest,
    cx: &mut Context<V>,
    done: impl FnOnce(&mut V, Result<RecordResponse>, &mut Context<V>) + 'static,
) -> Cancel {
    work(
        backend,
        |backend, cancel, tell| backend.records(request, cancel, tell),
        cx,
        |_, _, _| (),
        done,
    )
}

/// Asks for something which takes a while. `told` hears how it goes. The work is stopped with what is returned, and when the
/// view is gone.
///
/// A game runs for hours in here. That is no harm: the workers of GPUI on Windows are those of the system, which makes more of
/// them when some are busy, and on the other systems there is one for each core.
pub fn job<V: 'static>(
    backend: &Arc<dyn Backend>,
    request: Request,
    cx: &mut Context<V>,
    told: impl Fn(&mut V, Event, &mut Context<V>) + 'static,
    done: impl FnOnce(&mut V, Result<Response>, &mut Context<V>) + 'static,
) -> Cancel {
    work(
        backend,
        |backend, cancel, tell| backend.handle(request, cancel, tell),
        cx,
        told,
        done,
    )
}

fn work<V: 'static, A: Send + 'static>(
    backend: &Arc<dyn Backend>,
    deed: impl FnOnce(&dyn Backend, &Cancel, &(dyn Fn(Event) + Sync)) -> Result<A> + Send + 'static,
    cx: &mut Context<V>,
    told: impl Fn(&mut V, Event, &mut Context<V>) + 'static,
    done: impl FnOnce(&mut V, Result<A>, &mut Context<V>) + 'static,
) -> Cancel {
    let cancel = Cancel::default();
    let (backend, stop) = (backend.clone(), cancel.clone());
    let (sender, mut events) = mpsc::unbounded();
    let work = cx.background_spawn({
        let cancel = cancel.clone();
        async move {
            // when nobody listens any more, the work is being stopped anyway
            let tell = move |event| drop(sender.unbounded_send(event));
            deed(&*backend, &cancel, &tell)
        }
    });
    cx.spawn(async move |this, cx| {
        while let Some(event) = events.next().await {
            if this.update(cx, |view, cx| told(view, event, cx)).is_err() {
                stop.cancel();
                return;
            }
        }
        let result = work.await;
        // a view which is gone has nobody to tell
        let _gone = this.update(cx, |view, cx| done(view, result, cx));
    })
    .detach();
    cancel
}

/// Changes which have to be made one after another. The background knows no order, and a slider which is pulled sends many of
/// them: the last one has to win.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    busy: bool,
    waiting: VecDeque<Request>,
}

impl Line {
    /// Takes in a change. Gives it back when it can be sent at once. One which waits still and is about the same is replaced.
    pub fn take(&mut self, request: Request) -> Option<Request> {
        if !self.busy {
            self.busy = true;
            return Some(request);
        }
        if let Some(last) = self
            .waiting
            .iter_mut()
            .find(|waiting| is_about_the_same(waiting, &request))
        {
            *last = request;
        } else {
            self.waiting.push_back(request);
        }
        None
    }

    /// The last change was made. Gives the next one to send.
    pub fn after(&mut self) -> Option<Request> {
        let next = self.waiting.pop_front();
        self.busy = next.is_some();
        next
    }

    /// Whether more is to be sent, so that an answer is already out of date.
    pub fn has_more(&self) -> bool {
        !self.waiting.is_empty()
    }
}

fn is_about_the_same(one: &Request, other: &Request) -> bool {
    match (one, other) {
        (Request::ChangeSetting { id, .. }, Request::ChangeSetting { id: same, .. })
        | (Request::EnableAddon { id, .. }, Request::EnableAddon { id: same, .. }) => id == same,
        (Request::OrderAddons { .. }, Request::OrderAddons { .. }) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(id: &str, value: i32) -> Request {
        Request::ChangeSetting {
            id: id.to_owned(),
            value: value.into(),
        }
    }

    #[test]
    fn the_last_change_wins() {
        let mut line = Line::default();
        assert_eq!(line.take(change("a", 1)), Some(change("a", 1)));
        assert_eq!(line.take(change("a", 2)), None);
        assert_eq!(line.take(change("b", 1)), None);
        assert_eq!(line.take(change("a", 3)), None);
        assert!(line.has_more());
        assert_eq!(line.after(), Some(change("a", 3)));
        assert_eq!(line.after(), Some(change("b", 1)));
        assert_eq!(line.after(), None);
        assert!(!line.has_more());
        assert_eq!(line.take(change("b", 2)), Some(change("b", 2)));
    }

    #[test]
    fn different_things_keep_their_order() {
        let mut line = Line::default();
        assert!(line.take(Request::Addons {}).is_some());
        let id = || "x".to_owned();
        line.take(Request::EnableAddon {
            id: id(),
            enabled: true,
        });
        line.take(Request::UninstallAddon { id: id() });
        line.take(Request::EnableAddon {
            id: id(),
            enabled: false,
        });
        assert_eq!(
            line.after(),
            Some(Request::EnableAddon {
                id: id(),
                enabled: false
            })
        );
        assert_eq!(line.after(), Some(Request::UninstallAddon { id: id() }));
    }
}

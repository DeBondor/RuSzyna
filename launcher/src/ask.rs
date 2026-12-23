// SPDX-License-Identifier: MPL-2.0
//! Asking the launcher without holding up the window: the work is done in the background, and its news and its answer come
//! back to the view which asked.

use std::sync::Arc;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui_kit::{AppContext as _, Context};
use rsz_launcher_core::launcher::{Cancel, Event, Request, Response};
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
    let cancel = Cancel::default();
    let (backend, stop) = (backend.clone(), cancel.clone());
    let (sender, mut events) = mpsc::unbounded();
    let work = cx.background_spawn({
        let cancel = cancel.clone();
        async move {
            // when nobody listens any more, the work is being stopped anyway
            let tell = move |event| drop(sender.unbounded_send(event));
            backend.handle(request, &cancel, &tell)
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

// SPDX-License-Identifier: MPL-2.0
//! The whole game with a headset for virtual reality: a made-up steam locomotive on a made-up line, and the stand-in
//! [`MockHeadset`](rsz_xr::MockHeadset) which says where the head and the hands are and keeps both pictures. No runtime of OpenXR is loaded
//! and no device is asked.
//!
//! Without a card the tests pass with a word. `RSZ_APP_PICTURES` names a folder which gets the pictures.

mod drive;
mod world;

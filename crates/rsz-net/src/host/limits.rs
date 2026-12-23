// SPDX-License-Identifier: MPL-2.0
//! How often a player may do what.

use crate::rate::RateLimit;

/// So much of each a player may do, however fast they press.
pub(super) struct Limits {
    pub chat: RateLimit,
    pub takes: RateLimit,
    pub orders: RateLimit,
    pub changes: RateLimit,
    pub couplings: RateLimit,
    pub asked: RateLimit,
    pub operations: RateLimit,
    pub signals: RateLimit,
    pub voices: RateLimit,
    pub contacts: RateLimit,
    pub notes: RateLimit,
}

impl Limits {
    pub fn new() -> Self {
        Self {
            chat: RateLimit::new(1.0, 5.0),
            takes: RateLimit::new(1.0, 4.0),
            orders: RateLimit::new(5.0, 20.0),
            changes: RateLimit::new(100.0, 500.0),
            couplings: RateLimit::new(5.0, 60.0),
            asked: RateLimit::new(50.0, 300.0),
            operations: RateLimit::new(30.0, 100.0),
            // a second one right after the first is somebody who isn't sure, more of them stop nobody who isn't stopped already
            signals: RateLimit::new(0.2, 3.0),
            voices: RateLimit::new(60.0, 120.0),
            contacts: RateLimit::new(5.0, 20.0),
            notes: RateLimit::new(50.0, 300.0),
        }
    }
}

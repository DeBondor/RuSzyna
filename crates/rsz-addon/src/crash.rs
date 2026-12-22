// SPDX-License-Identifier: MPL-2.0
//! For the tests: stops the work at any of its steps, as when the power goes off. What is on the disk stays as it is.

use std::cell::Cell;

use crate::error::{Error, Result};

/// How many steps are left until the crash.
#[derive(Debug, Default)]
pub(crate) struct Crash(Cell<Option<usize>>);

impl Crash {
    pub fn after(steps: usize) -> Self {
        Self(Cell::new(Some(steps)))
    }

    pub fn step(&self) -> Result<()> {
        match self.0.get() {
            Some(0) => return Err(Error::Damaged("crash".into())),
            Some(left) => self.0.set(Some(left - 1)),
            None => {}
        }
        Ok(())
    }

    /// Whether it has come: nothing more may be put in order then.
    pub fn has_come(&self) -> bool {
        self.0.get() == Some(0)
    }
}

// SPDX-License-Identifier: MPL-2.0
//! For the tests: lets any step of a change fail, once as a file does which another program holds, or from there on as when the power
//! goes off. What is on the disk stays as it is.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::text::{Result, io_failure};

/// Which steps fail, and what was done.
#[derive(Clone, Debug, Default)]
pub(super) struct Faults(Arc<Mutex<Plan>>);

#[derive(Debug, Default)]
struct Plan {
    fail: Vec<usize>,
    /// All steps fail from this one on.
    power_off: Option<usize>,
    done: Vec<&'static str>,
    temporary: Option<PathBuf>,
}

impl Faults {
    /// Lets the steps with these numbers fail, counted from 0.
    pub fn at(steps: &[usize]) -> Self {
        Self::of(Plan {
            fail: steps.to_vec(),
            ..Plan::default()
        })
    }

    /// Lets this step fail and all which come after it.
    pub fn power_off_at(step: usize) -> Self {
        Self::of(Plan {
            power_off: Some(step),
            ..Plan::default()
        })
    }

    /// Takes this folder for the one for temporary files. Only Windows needs one.
    #[cfg(windows)]
    pub fn with_temporary(folder: PathBuf) -> Self {
        Self::of(Plan {
            temporary: Some(folder),
            ..Plan::default()
        })
    }

    fn of(plan: Plan) -> Self {
        Self(Arc::new(Mutex::new(plan)))
    }

    pub fn step(&self, what: &'static str) -> Result<()> {
        let mut plan = self.0.lock().unwrap();
        let number = plan.done.len();
        plan.done.push(what);
        if plan.fail.contains(&number) || plan.power_off.is_some_and(|at| number >= at) {
            let error = std::io::Error::other(format!("step {number}, {what}"));
            return Err(io_failure("test".as_ref())(error));
        }
        Ok(())
    }

    /// The steps so far, those which failed among them.
    pub fn done(&self) -> Vec<&'static str> {
        self.0.lock().unwrap().done.clone()
    }

    pub fn temporary(&self) -> Option<PathBuf> {
        self.0.lock().unwrap().temporary.clone()
    }
}

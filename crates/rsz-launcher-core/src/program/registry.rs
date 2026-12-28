// SPDX-License-Identifier: MPL-2.0
//! The registry of the player, as far as RuSzyna writes to it. The unit tests of this crate get one in memory instead, so that none
//! of them can change what the computer they run on knows of an installed RuSzyna.

pub(super) use of_player::*;

#[cfg(not(test))]
mod of_player {
    use windows_registry::CURRENT_USER;

    type Done = std::result::Result<(), String>;

    fn why(error: impl std::fmt::Display) -> String {
        error.to_string()
    }

    /// A text of a key. The nameless one of a key has the name "".
    pub fn text(key: &str, name: &str) -> Option<String> {
        CURRENT_USER.open(key).ok()?.get_string(name).ok()
    }

    pub fn set_text(key: &str, name: &str, value: &str) -> Done {
        let key = CURRENT_USER.create(key).map_err(why)?;
        key.set_string(name, value).map_err(why)
    }

    pub fn set_number(key: &str, name: &str, value: u32) -> Done {
        let key = CURRENT_USER.create(key).map_err(why)?;
        key.set_u32(name, value).map_err(why)
    }

    /// The names of the keys right below one.
    pub fn below(key: &str) -> Vec<String> {
        let key = CURRENT_USER.open(key);
        let names = key.and_then(|key| key.keys().map(Iterator::collect));
        names.unwrap_or_default()
    }

    /// Removes a key with all below it.
    pub fn remove(key: &str) -> Done {
        CURRENT_USER.remove_tree(key).map_err(why)
    }
}

/// Each test has a thread of its own, and so a registry of its own.
#[cfg(test)]
mod of_player {
    use std::cell::{Cell, RefCell};
    use std::collections::{BTreeMap, BTreeSet};

    type Done = std::result::Result<(), String>;

    thread_local! {
        static KEYS: RefCell<BTreeMap<String, BTreeMap<String, String>>> = RefCell::default();
        static REFUSES: Cell<bool> = const { Cell::new(false) };
    }

    /// Lets every change fail from now on, or no longer.
    pub fn refuse(refuses: bool) {
        REFUSES.set(refuses);
    }

    fn may_change() -> Done {
        if REFUSES.get() {
            return Err("refused".to_owned());
        }
        Ok(())
    }

    pub fn text(key: &str, name: &str) -> Option<String> {
        KEYS.with_borrow(|keys| keys.get(key)?.get(name).cloned())
    }

    pub fn set_text(key: &str, name: &str, value: &str) -> Done {
        may_change()?;
        KEYS.with_borrow_mut(|keys| {
            let key = keys.entry(key.to_owned()).or_default();
            key.insert(name.to_owned(), value.to_owned());
        });
        Ok(())
    }

    pub fn set_number(key: &str, name: &str, value: u32) -> Done {
        set_text(key, name, &value.to_string())
    }

    pub fn below(key: &str) -> Vec<String> {
        let above = format!(r"{key}\");
        let names: BTreeSet<String> = KEYS.with_borrow(|keys| {
            let below = keys.keys().filter_map(|key| key.strip_prefix(&above));
            below
                .filter_map(|rest| rest.split('\\').next())
                .map(str::to_owned)
                .collect()
        });
        names.into_iter().collect()
    }

    pub fn remove(key: &str) -> Done {
        may_change()?;
        let below = format!(r"{key}\");
        KEYS.with_borrow_mut(|keys| {
            let before = keys.len();
            keys.retain(|name, _| name != key && !name.starts_with(&below));
            if keys.len() == before {
                return Err("there is no such key".to_owned());
            }
            Ok(())
        })
    }
}

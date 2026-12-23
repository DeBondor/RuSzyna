// SPDX-License-Identifier: MPL-2.0
//! The numbers of what `rsz-core` has no numbers for.

use serde::{Deserialize, Serialize};

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        pub struct $name(pub u32);

        impl $name {
            /// Its place in a table.
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }
    )*};
}

ids! {
    /// A sound placed in the scenery: which one of them, in the order of the scenery.
    SoundId,
    /// A power source of the overhead line: which one of them, in the order of the scenery.
    PowerSourceId,
    /// An event launcher: which one of them, in the order of the scenery.
    LauncherId,
    /// An insulated section or an area, in the order in which the scenery first names them.
    SectionId,
    /// A submodel of a placed model which events move.
    PartId,
}

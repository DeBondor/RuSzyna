// SPDX-License-Identifier: MPL-2.0
//! Handles of what the renderer keeps.

macro_rules! handles {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub(crate) u32);

        impl $name {
            /// Its number, from 0.
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }
    )*};
}

handles! {
    /// A texture, made with [`Resources::texture`](crate::Resources::texture).
    TextureId,
    /// A material, made with [`Resources::material`](crate::Resources::material).
    MaterialId,
    /// A model, made with [`Resources::model`](crate::Resources::model).
    ModelId,
    /// A piece of scenery which stands still, made with [`Scenery::add`](crate::Scenery::add).
    SectionId,
}

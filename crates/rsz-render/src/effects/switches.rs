// SPDX-License-Identifier: MPL-2.0
//! Which functions of the effects are compiled into the programs of the scene.

/// A set of switches. Each is a constant of the pipelines (switches.wgsl), so what is off is not there at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Switches(u32);

macro_rules! switches {
    ($($(#[$doc:meta])* $name:ident = $bit:literal,)*) => {
        #[allow(dead_code, reason = "each is there for the effect which will turn it on")]
        impl Switches {
            /// Nothing.
            pub const NONE: Self = Self(0);
            $($(#[$doc])* pub const $name: Self = Self(1 << $bit);)*
            /// All of them.
            pub const ALL: Self = Self(0 $(| 1 << $bit)*);
            /// The names of the constants in the shaders.
            const NAMES: &[(&'static str, Self)] = &[$((concat!("WITH_", stringify!($name)), Self::$name)),*];
        }
    };
}

switches! {
    /// A: `scene_occlusion`.
    OCCLUSION = 0,
    /// A: `scene_reflection`.
    REFLECTIONS = 1,
    /// C: `volume_fog`.
    AIR = 2,
    /// C: `volume_cloud_shade`.
    CLOUD_SHADE = 3,
    /// C: `volume_clouds`.
    CLOUDS = 4,
    /// E: `sway`.
    SWAY = 5,
    /// E: `track_blend`.
    TRACK = 6,
    /// F: `ground_cover`.
    GROUND = 7,
    /// F: `lake` and `lake_light`.
    LAKE = 8,
    /// G: `lamp_shade`.
    LAMP_SHADOWS = 9,
    /// G: `darkness`.
    DARKNESS = 10,
    /// G: `cab_ambient` and `cab_reflection`.
    CAB_LIGHT = 11,
    /// G: `glass`.
    GLASS = 12,
    /// `contact_of_sun` and `contact_of_lamp`.
    CONTACT = 13,
    /// `plant_shade`.
    PLANTS = 14,
    /// `on_globe`.
    GLOBE = 15,
    /// `dusty`.
    LINE_DUST = 16,
    /// `ray_reflection`.
    RAYS = 17,
}

impl Switches {
    /// Whether all of `other` are here.
    pub fn has(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// These without `other`.
    pub fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// The constants to make a pipeline of the scene with.
    pub fn constants(self) -> Vec<(&'static str, f64)> {
        Self::NAMES
            .iter()
            .filter(|(_, switch)| self.has(*switch))
            .map(|&(name, _)| (name, 1.0))
            .collect()
    }
}

impl std::ops::BitOr for Switches {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shaders::{SURFACE, parsed};

    #[test]
    fn the_shaders_have_the_same_switches() {
        let module = parsed(&SURFACE, true);
        let mut there: Vec<&str> = module
            .overrides
            .iter()
            .filter_map(|(_, constant)| constant.name.as_deref())
            .filter(|name| name.starts_with("WITH_"))
            .collect();
        let mut here: Vec<&str> = Switches::NAMES.iter().map(|(name, _)| *name).collect();
        there.sort_unstable();
        here.sort_unstable();
        assert_eq!(there, here);
        assert_eq!(Switches::ALL.constants().len(), here.len());
        assert_eq!(Switches::NONE.constants(), []);
        let two = Switches::GLASS | Switches::AIR;
        assert_eq!(two.constants(), [("WITH_AIR", 1.0), ("WITH_GLASS", 1.0)]);
    }
}

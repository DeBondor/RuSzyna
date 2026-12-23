// SPDX-License-Identifier: MPL-2.0
//! The programs of the graphics card.

macro_rules! programs {
    ($($(#[$doc:meta])* $name:ident = [$($file:literal),+];)*) => {
        $($(#[$doc])* pub(crate) const $name: &str = concat!($(include_str!(concat!("shaders/", $file, ".wgsl")), "\n"),+);)*

        /// All of them, for the checks.
        #[cfg(test)]
        pub(crate) const ALL: &[(&str, &str)] = &[$((stringify!($name), $name)),*];
    };
}

programs! {
    /// Models, people and their shadows.
    SURFACE = ["common", "agx", "light", "surface", "moving"];
    /// The sky and the stars.
    SKY = ["common", "agx", "sky"];
    /// Wires and points of light.
    LINES = ["common", "agx", "lines"];
    /// Rain and snow.
    RAIN = ["common", "agx", "light", "rain"];
    /// The beams of headlights.
    BEAM = ["common", "agx", "light", "beam"];
    /// Many samples to one.
    RESOLVE = ["resolve"];
    /// Copies, blurs, the glow.
    FILTER = ["filter"];
    /// Exposure.
    EXPOSURE = ["exposure"];
    /// Tone mapping.
    TONE = ["agx", "tone"];
    /// Temporal anti-aliasing.
    TEMPORAL = ["temporal"];
    /// Letters and rectangles.
    OVERLAY = ["overlay"];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_shaders_are_valid() {
        for (name, source) in ALL {
            let module = naga::front::wgsl::parse_str(source)
                .unwrap_or_else(|error| panic!("{name}: {}", error.emit_to_string(source)));
            let mut validator = naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::empty(),
            );
            let info = validator.validate(&module);
            assert!(
                info.is_ok(),
                "{name}: {}",
                info.err()
                    .map(|error| error.emit_to_string(source))
                    .unwrap_or_default()
            );
        }
    }
}

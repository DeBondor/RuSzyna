// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_arcing.h (settings), world/catenary_arcing.cpp (load_settings)
//! The numbers of the arcs at the pantographs, which the file `data/traction_arcing.txt` of an installation may set.

use glam::{Vec3, Vec4};
use rsz_text::{Diagnostics, Location, Severity};

/// The file with the numbers, in an installation.
pub const ARC_FILE: &str = "data/traction_arcing.txt";
/// The most lines read of it.
const MOST_LINES: usize = 10_000;

/// How arcs strike and look. A pair is from .. to, or what is always there and what the full strength adds.
#[derive(Clone, Debug, PartialEq)]
pub struct ArcSettings {
    /// Rime grows from this temperature down, and the most at `icing_peak`, degrees Celsius.
    pub icing_start: f32,
    /// See `icing_start`.
    pub icing_peak: f32,
    /// So many degrees under the peak the icing is down to `icing_cold_floor`.
    pub icing_cold_span: f32,
    /// See `icing_cold_span`.
    pub icing_cold_floor: f32,
    /// How far one sees where fog begins to count, and where it counts in full, metres.
    pub icing_fog: [f32; 2],
    /// The damp of the air without fog and rain, 0 to 1.
    pub icing_dry: f32,
    /// What the icing of a piece of wire is multiplied by, always the same for it.
    pub icing_spread: [f32; 2],
    /// Arcs in a second in full icing, at `ice_speed` and with `ice_current`.
    pub ice_rate: f32,
    /// Metres per second.
    pub ice_speed: f32,
    /// Amperes.
    pub ice_current: f32,
    /// A slower strip makes none, metres per second.
    pub ice_min_speed: f32,
    /// Seconds.
    pub ice_duration: [f32; 2],
    /// From this icing on a weak arc burns all the time, as bright as `sustain_level` in the full one, with so many sparks a second.
    pub sustain_from: f32,
    /// See `sustain_from`.
    pub sustain_level: f32,
    /// See `sustain_from`.
    pub sustain_sparks: f32,
    /// Between two sections: less current than this strikes nothing, and with `section_reference` it is the strongest, amperes.
    pub section_current: f32,
    /// See `section_current`.
    pub section_reference: f32,
    /// Seconds.
    pub section_duration: [f32; 2],
    /// The same where the strip leaves the wire, amperes.
    pub release_current: f32,
    /// See `release_current`.
    pub release_reference: f32,
    /// Seconds.
    pub release_duration: [f32; 2],
    /// The strength of the first touch: of itself,
    pub touch_base: f32,
    /// with a filter behind it,
    pub touch_filter: f32,
    /// and in full icing.
    pub touch_ice: f32,
    /// A current of so many amperes adds the most, which is 0.4.
    pub touch_current: f32,
    /// Seconds.
    pub touch_duration: [f32; 2],
    /// The colours an arc changes between, linear.
    pub arc_color: [Vec3; 2],
    /// Its least brightness while it flickers, 0 to 1.
    pub arc_flicker: f32,
    /// How strong its light is, and how far it reaches at most, metres, in the numbers of the file. The renderer takes them against the
    /// usual 10 and 40.
    pub arc_light: f32,
    /// See `arc_light`.
    pub arc_light_range: f32,
    /// How large the arc itself is, metres.
    pub arc_core_size: [f32; 2],
    /// In a second.
    pub sparks_rate: [f32; 2],
    /// To all sides, metres per second.
    pub sparks_spray: [f32; 2],
    /// The share of the speed of the vehicle they keep.
    pub sparks_carry: [f32; 2],
    /// The shortest, the longest, and what the full strength adds to that, seconds.
    pub sparks_life: [f32; 3],
    /// In a second.
    pub sparks_drag: f32,
    /// At a time.
    pub sparks_max: f32,
    /// The colours from a hot spark to one which dies, and of the arc: as seen, above 1 brighter than white, and how dense.
    pub spark_color: [Vec4; 4],
    /// See `spark_color`.
    pub core_color: Vec4,
}

impl ArcSettings {
    /// Those without a file.
    pub const USUAL: Self = Self {
        icing_start: 1.0,
        icing_peak: -3.0,
        icing_cold_span: 20.0,
        icing_cold_floor: 0.25,
        icing_fog: [2000.0, 300.0],
        icing_dry: 0.25,
        icing_spread: [0.4, 1.6],
        ice_rate: 10.0,
        ice_speed: 25.0,
        ice_current: 1000.0,
        ice_min_speed: 1.0,
        ice_duration: [0.02, 0.12],
        sustain_from: 0.45,
        sustain_level: 0.3,
        sustain_sparks: 60.0,
        section_current: 20.0,
        section_reference: 1500.0,
        section_duration: [0.05, 0.15],
        release_current: 15.0,
        release_reference: 800.0,
        release_duration: [0.12, 0.35],
        touch_base: 0.08,
        touch_filter: 0.35,
        touch_ice: 0.45,
        touch_current: 1500.0,
        touch_duration: [0.03, 0.06],
        arc_color: [Vec3::new(0.25, 0.4, 1.0), Vec3::new(0.5, 0.62, 1.0)],
        // of `rendering/common/arcflicker.h`, which the original has for the arcs of its physics; here they are the same arcs
        arc_flicker: 0.55,
        arc_light: 10.0,
        arc_light_range: 40.0,
        arc_core_size: [0.05, 0.25],
        sparks_rate: [40.0, 400.0],
        sparks_spray: [2.0, 8.0],
        sparks_carry: [0.6, 1.0],
        sparks_life: [0.2, 0.5, 0.7],
        sparks_drag: 3.5,
        sparks_max: 1500.0,
        spark_color: [
            Vec4::new(1.9, 1.8, 1.6, 0.9),
            Vec4::new(1.7, 1.2, 0.6, 0.85),
            Vec4::new(1.4, 0.7, 0.25, 0.75),
            Vec4::new(1.0, 0.35, 0.1, 0.6),
        ],
        core_color: Vec4::new(1.1, 1.5, 2.8, 0.9),
    };
}

/// [`ArcSettings::USUAL`], for those who lend it.
pub static USUAL_ARCS: ArcSettings = ArcSettings::USUAL;

impl Default for ArcSettings {
    fn default() -> Self {
        Self::USUAL
    }
}

/// A number of the file. One which isn't finite is none.
fn number(word: &str) -> Option<f32> {
    word.parse().ok().filter(|value: &f32| value.is_finite())
}

/// `#RRGGBB` or three numbers from 0 to 1, as seen; then what follows.
fn colour<'a, 'b>(words: &'a [&'b str]) -> Option<(Vec3, &'a [&'b str])> {
    let (first, rest) = words.split_first()?;
    if let Some(hex) = first.strip_prefix('#').filter(|hex| hex.len() == 6) {
        let value = u32::from_str_radix(hex, 16).ok()?;
        let parts = [16, 8, 0].map(|shift| (value >> shift & 0xff) as f32);
        return Some((Vec3::from(parts) / 255.0, rest));
    }
    let parts = Vec3::new(number(first)?, number(rest.first()?)?, number(rest.get(1)?)?);
    Some((parts, &rest[2..]))
}

fn linear(colour: Vec3) -> Vec3 {
    colour.max(Vec3::ZERO).powf(2.2)
}

impl ArcSettings {
    /// Reads the text of the file. What it doesn't say is as usual; a line which can't be read is told and left out.
    pub fn parse(text: &str, diagnostics: &Diagnostics) -> Self {
        let mut settings = Self::default();
        for (number, line) in text.lines().enumerate().take(MOST_LINES) {
            let words: Vec<&str> = line.split("//").next().unwrap_or("").split_whitespace().collect();
            let Some((key, values)) = words.split_first() else {
                continue;
            };
            if settings.take(key, values).is_none() {
                let at = Location::new(ARC_FILE, number as u32 + 1);
                let message = format!("unknown key or wrong values: \"{}\"", line.trim());
                diagnostics.report(Severity::Error, at, message);
            }
        }
        settings
    }

    fn take(&mut self, key: &str, values: &[&str]) -> Option<()> {
        let fields: &mut [f32] = match key {
            "arc_color" => {
                let (first, rest) = colour(values)?;
                self.arc_color = [linear(first), linear(colour(rest)?.0)];
                return Some(());
            }
            "core_color" | "spark_color_1" | "spark_color_2" | "spark_color_3" | "spark_color_4" => {
                let (colour, rest) = colour(values)?;
                let shown = (colour * number(rest.first()?)?).extend(number(rest.get(1)?)?);
                match key.strip_prefix("spark_color_") {
                    Some(place) => self.spark_color[place.parse::<usize>().ok()? - 1] = shown,
                    None => self.core_color = shown,
                }
                return Some(());
            }
            "icing_start" => std::slice::from_mut(&mut self.icing_start),
            "icing_peak" => std::slice::from_mut(&mut self.icing_peak),
            "icing_cold_span" => std::slice::from_mut(&mut self.icing_cold_span),
            "icing_cold_floor" => std::slice::from_mut(&mut self.icing_cold_floor),
            "icing_fog" => &mut self.icing_fog,
            "icing_dry" => std::slice::from_mut(&mut self.icing_dry),
            "icing_spread" => &mut self.icing_spread,
            "ice_rate" => std::slice::from_mut(&mut self.ice_rate),
            "ice_speed" => std::slice::from_mut(&mut self.ice_speed),
            "ice_current" => std::slice::from_mut(&mut self.ice_current),
            "ice_min_speed" => std::slice::from_mut(&mut self.ice_min_speed),
            "ice_duration" => &mut self.ice_duration,
            "sustain_from" => std::slice::from_mut(&mut self.sustain_from),
            "sustain_level" => std::slice::from_mut(&mut self.sustain_level),
            "sustain_sparks" => std::slice::from_mut(&mut self.sustain_sparks),
            "section_current" => std::slice::from_mut(&mut self.section_current),
            "section_reference" => std::slice::from_mut(&mut self.section_reference),
            "section_duration" => &mut self.section_duration,
            "release_current" => std::slice::from_mut(&mut self.release_current),
            "release_reference" => std::slice::from_mut(&mut self.release_reference),
            "release_duration" => &mut self.release_duration,
            "touch_base" => std::slice::from_mut(&mut self.touch_base),
            "touch_filter" => std::slice::from_mut(&mut self.touch_filter),
            "touch_ice" => std::slice::from_mut(&mut self.touch_ice),
            "touch_current" => std::slice::from_mut(&mut self.touch_current),
            "touch_duration" => &mut self.touch_duration,
            "arc_flicker" => std::slice::from_mut(&mut self.arc_flicker),
            "arc_light" => std::slice::from_mut(&mut self.arc_light),
            "arc_light_range" => std::slice::from_mut(&mut self.arc_light_range),
            "arc_core_size" => &mut self.arc_core_size,
            "sparks_rate" => &mut self.sparks_rate,
            "sparks_spray" => &mut self.sparks_spray,
            "sparks_carry" => &mut self.sparks_carry,
            "sparks_life" => &mut self.sparks_life,
            "sparks_drag" => std::slice::from_mut(&mut self.sparks_drag),
            "sparks_max" => std::slice::from_mut(&mut self.sparks_max),
            _ => return None,
        };
        // with a wrong one all stay as they were
        let read = values.get(..fields.len())?.iter().map(|word| number(word));
        let read: Vec<f32> = read.collect::<Option<_>>()?;
        fields.copy_from_slice(&read);
        Some(())
    }

    /// What a spark shines with from hot to dying, linear, as the card takes it.
    pub(crate) fn glow(&self) -> [[f32; 4]; 4] {
        self.spark_color.map(|colour| {
            let light = linear(colour.truncate()) * colour.w.clamp(0.0, 1.0);
            light.min(Vec3::splat(1000.0)).extend(0.0).to_array()
        })
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn read(text: &str) -> (ArcSettings, usize) {
        let diagnostics = Diagnostics::default();
        let settings = ArcSettings::parse(text, &diagnostics);
        (settings, diagnostics.take().len())
    }

    #[test]
    fn a_file_sets_what_it_names() {
        assert_eq!(read(""), (ArcSettings::USUAL, 0));
        let (settings, faults) = read(
            "// red arcs\nice_rate 3\nicing_fog 1000 100 // seen so far\nsparks_life 1 2 3\n\
             arc_color #ff0000 1 0.5 0\nspark_color_2 0.5 0.5 0.5 2 0.25\ncore_color #ffffff 3 1\n",
        );
        assert_eq!(faults, 0);
        let expected = ArcSettings {
            ice_rate: 3.0,
            icing_fog: [1000.0, 100.0],
            sparks_life: [1.0, 2.0, 3.0],
            core_color: Vec4::new(3.0, 3.0, 3.0, 1.0),
            arc_color: [Vec3::X, Vec3::new(1.0, 0.5_f32.powf(2.2), 0.0)],
            spark_color: [
                ArcSettings::USUAL.spark_color[0],
                Vec4::new(1.0, 1.0, 1.0, 0.25),
                ArcSettings::USUAL.spark_color[2],
                ArcSettings::USUAL.spark_color[3],
            ],
            ..ArcSettings::USUAL
        };
        assert_eq!(settings, expected);
    }

    #[test]
    fn a_wrong_line_is_told_and_changes_nothing() {
        let wrong = "ice_rate\nice_speed fast\nicing_fog 5\narc_color #ff0000\nspark_color_5 1 1 1 1 1\nwho 1\nsparks_max inf\n";
        assert_eq!(read(wrong), (ArcSettings::USUAL, 7));
    }

    #[test]
    fn sparks_glow_from_white_to_red() {
        let glow = ArcSettings::USUAL.glow();
        assert!((glow[0][0] - 3.7).abs() < 0.05 && glow[0][2] > 2.0);
        assert!(glow[3][0] > 5.0 * glow[3][1]);
    }

    proptest! {
        #[test]
        fn garbage_gives_sound_numbers(text in "[a-z_0-9 #.\n-]{0,200}") {
            let (settings, _) = read(&text);
            prop_assert!(settings.glow().as_flattened().iter().all(|part| part.is_finite()));
        }
    }
}

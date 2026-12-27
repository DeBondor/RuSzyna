// SPDX-License-Identifier: MPL-2.0
//! The colours: one neutral ramp whose hue comes from the scene, and the lamps of signals. `docs/DESIGN.md` says what each is for.
//!
//! The ramp is computed in OKLCH with a fixed lightness, so that the contrast never depends on the picture behind it.

use gpui_kit::{App, Global, Hsla, Rems, WindowAppearance, rems, rgb};
use rsz_launcher_core::text::Language;

/// The colour of the air of a scene: which way the greys lean, and how much.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Air {
    /// Degrees on the wheel of OKLCH: 30 is brick, 90 straw, 150 grass, 240 a clear sky.
    pub hue: f32,
    /// How much of it, 0 to 0.03. More would be a colour.
    pub chroma: f32,
}

impl Default for Air {
    fn default() -> Self {
        Self {
            hue: 250.0,
            chroma: 0.012,
        }
    }
}

impl Air {
    /// The most of a hue the greys take. Above it a contrast could suffer.
    const MOST: f32 = 0.03;

    /// Between this air and another, `part` 0 to 1, the shorter way round the wheel.
    pub fn towards(self, other: Self, part: f32) -> Self {
        let turn = (other.hue - self.hue + 540.0).rem_euclid(360.0) - 180.0;
        Self {
            hue: (self.hue + turn * part).rem_euclid(360.0),
            chroma: self.chroma + (other.chroma - self.chroma) * part,
        }
    }
}

/// The colours of the moment, as `0xRRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// The window.
    pub ground: u32,
    /// The bar of the departure, fields, and what floats.
    pub raised: u32,
    /// Under the pointer.
    pub hover: u32,
    /// The chosen row.
    pub chosen: u32,
    /// Between the rows of a table.
    pub line: u32,
    /// Text, and the main button.
    pub ink: u32,
    /// The second text.
    pub soft: u32,
    /// Captions of values, and the edges of what can be used.
    pub quiet: u32,
    /// A lamp: all is well.
    pub clear: u32,
    /// A lamp: mind this.
    pub caution: u32,
    /// A lamp: a fault, or something is lost.
    pub stop: u32,
}

/// A colour of OKLCH in the sRGB of screens. What a screen can't show is cut off at its edge.
#[allow(clippy::excessive_precision, clippy::unreadable_literal)] // the numbers of the definition
pub fn oklch(lightness: f32, chroma: f32, hue: f32) -> u32 {
    let (b, a) = hue.to_radians().sin_cos();
    let (a, b) = (a * chroma, b * chroma);
    let cube = |value: f32| value * value * value;
    let l = cube(lightness + 0.3963377774 * a + 0.2158037573 * b);
    let m = cube(lightness - 0.1055613458 * a - 0.0638541728 * b);
    let s = cube(lightness - 0.0894841775 * a - 1.2914855480 * b);
    let channel = |linear: f32| {
        let linear = linear.clamp(0.0, 1.0);
        let value = if linear <= 0.003_130_8 {
            linear * 12.92
        } else {
            1.055 * linear.powf(1.0 / 2.4) - 0.055
        };
        (value * 255.0).round() as u32
    };
    let red = channel(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s);
    let green = channel(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s);
    let blue = channel(-0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s);
    red << 16 | green << 8 | blue
}

impl Palette {
    /// The colours in this air.
    pub fn new(dark: bool, air: Air) -> Self {
        let chroma = air.chroma.clamp(0.0, Air::MOST);
        let grey = |lightness: f32| oklch(lightness, chroma, air.hue);
        // letters take less of the hue: they should look white and black
        let letters = |lightness: f32| oklch(lightness, chroma * 0.5, air.hue);
        if dark {
            Self {
                ground: grey(0.185),
                raised: grey(0.235),
                hover: grey(0.27),
                chosen: grey(0.315),
                line: grey(0.33),
                ink: letters(0.955),
                soft: letters(0.79),
                quiet: letters(0.70),
                clear: oklch(0.82, 0.17, 152.0),
                caution: oklch(0.83, 0.15, 75.0),
                stop: oklch(0.72, 0.17, 26.0),
            }
        } else {
            Self {
                ground: grey(0.96),
                raised: grey(0.99),
                hover: grey(0.93),
                chosen: grey(0.89),
                line: grey(0.86),
                ink: letters(0.215),
                soft: letters(0.41),
                quiet: letters(0.485),
                clear: oklch(0.49, 0.13, 152.0),
                caution: oklch(0.51, 0.115, 65.0),
                stop: oklch(0.50, 0.17, 27.0),
            }
        }
    }
}

/// Which theme the player wants.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, clap::ValueEnum,
)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    /// As the system has it.
    #[default]
    System,
    /// Always the dark one.
    Dark,
    /// Always the light one.
    Light,
}

impl ThemeChoice {
    /// Whether the window is dark.
    pub fn is_dark(self, system: WindowAppearance) -> bool {
        match self {
            Self::System => matches!(system, WindowAppearance::Dark | WindowAppearance::VibrantDark),
            Self::Dark => true,
            Self::Light => false,
        }
    }
}

/// How the window looks and speaks at the moment. Every part of it asks here while it is drawn.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// The colours.
    pub palette: Palette,
    /// The air they were made for.
    pub air: Air,
    /// The dark theme is on.
    pub dark: bool,
    /// The language.
    pub language: Language,
    /// How large everything is, 1 as usual.
    pub scale: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            palette: Palette::new(true, Air::default()),
            air: Air::default(),
            dark: true,
            language: Language::Polish,
            scale: 1.0,
        }
    }
}

impl Global for Look {}

/// How the window looks at the moment.
pub fn look(cx: &App) -> Look {
    cx.try_global::<Look>().copied().unwrap_or_default()
}

/// The colours of the moment.
pub fn palette(cx: &App) -> Palette {
    look(cx).palette
}

/// The ground of the button which closes the window under the mouse, as every window of Windows has it.
pub const CLOSES: u32 = 0x00c4_2b1c;

/// A colour of the palette for GPUI.
pub fn ink(colour: u32) -> Hsla {
    rgb(colour).into()
}

/// A colour of the palette which lets something through.
pub fn veil(colour: u32, opacity: f32) -> Hsla {
    ink(colour).opacity(opacity)
}

/// A length which grows with the size of the interface. All lengths go through here; `1.0` is a pixel at the usual size.
pub fn u(length: f32) -> Rems {
    rems(length / 16.0)
}

/// Sets the theme, and gives the controls of `gpui-base` its colours.
pub fn apply(look: Look, cx: &mut App) {
    use gpui_kit::base::{ScrollbarMode, ScrollbarStyles, ScrollbarTheme, Theme, ThemeAppearance};
    use gpui_kit::px;

    let palette = look.palette;
    cx.set_global(look);
    let theme = Theme::global_mut(cx);
    theme.appearance = if look.dark {
        ThemeAppearance::Dark
    } else {
        ThemeAppearance::Light
    };
    let colors = &mut theme.tokens.colors;
    colors.background = ink(palette.ground);
    colors.foreground = ink(palette.ink);
    colors.surface = ink(palette.raised);
    colors.surface_foreground = ink(palette.ink);
    colors.primary = ink(palette.ink);
    colors.primary_foreground = ink(palette.ground);
    colors.muted = ink(palette.hover);
    colors.muted_foreground = ink(palette.soft);
    colors.accent = ink(palette.hover);
    colors.accent_foreground = ink(palette.ink);
    colors.border = ink(palette.line);
    colors.input = ink(palette.quiet);
    colors.ring = ink(palette.ink);
    colors.selection = veil(palette.ink, 0.25);
    let thumb = |colour: Hsla, width: f32| {
        move |thumb: gpui_kit::base::ScrollbarThumbStyle| {
            thumb
                .bg(colour)
                .width(px(width))
                .inset(px((12.0 - width) / 2.0))
                .radius(px(width / 2.0))
        }
    };
    theme.scrollbar = ScrollbarTheme::new().with_mode(ScrollbarMode::Hover).with_styles(
        ScrollbarStyles::default()
            .track(|track| {
                track
                    .bg(veil(palette.ground, 0.0))
                    .border_color(veil(palette.ground, 0.0))
                    .width(px(12.0))
            })
            .thumb(thumb(veil(palette.quiet, 0.55), 4.0))
            .thumb_hover(thumb(ink(palette.quiet), 6.0))
            .thumb_active(thumb(ink(palette.ink), 6.0)),
    );
}

/// How well one colour can be told from another, 1 to 21, as the WCAG count it.
pub fn contrast(one: u32, other: u32) -> f64 {
    let light = |colour: u32| {
        let part = |shift: u32| {
            let value = f64::from((colour >> shift) & 0xff) / 255.0;
            if value <= 0.040_45 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
    };
    let (one, other) = (light(one), light(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrast_of_known_pairs() {
        assert!((contrast(0, 0xff_ffff) - 21.0).abs() < 1e-9);
        assert!((contrast(0x77_7777, 0xff_ffff) - 4.48).abs() < 0.01);
        assert!((contrast(0x12_3456, 0x12_3456) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn known_colours_come_out_right() {
        assert_eq!(oklch(1.0, 0.0, 0.0), 0xff_ffff);
        assert_eq!(oklch(0.0, 0.0, 0.0), 0);
        // the red, the green and the blue of a screen
        for (colour, l, c, h) in [
            (0xff_0000, 0.627_96, 0.257_68, 29.234),
            (0x00_ff00, 0.866_44, 0.294_83, 142.495),
            (0x00_00ff, 0.452_01, 0.313_21, 264.052),
        ] {
            let found = oklch(l, c, h);
            for shift in [16, 8, 0] {
                let part = |colour: u32| (colour >> shift & 0xff) as i32;
                assert!(
                    (part(found) - part(colour)).abs() <= 1,
                    "{found:06x} for {colour:06x}"
                );
            }
        }
    }

    #[test]
    fn text_is_readable_in_every_air() {
        let airs = (0..36).flat_map(|turn| {
            [0.0, 0.012, 1.0].map(|chroma| Air {
                hue: turn as f32 * 10.0,
                chroma,
            })
        });
        for (air, dark) in airs.flat_map(|air| [(air, true), (air, false)]) {
            let p = Palette::new(dark, air);
            let grounds = [
                ("ground", p.ground),
                ("raised", p.raised),
                ("hover", p.hover),
                ("chosen", p.chosen),
            ];
            for (on, ground) in grounds {
                for (what, colour) in [("ink", p.ink), ("soft", p.soft)] {
                    let found = contrast(colour, ground);
                    assert!(
                        found >= 4.5,
                        "{air:?}, dark {dark}: {what} on {on} has {found:.2}"
                    );
                }
            }
            for (on, ground) in &grounds[..3] {
                let lamps = [
                    ("clear", p.clear),
                    ("caution", p.caution),
                    ("stop", p.stop),
                    ("quiet", p.quiet),
                ];
                for (what, colour) in lamps {
                    let found = contrast(colour, *ground);
                    assert!(
                        found >= 4.5,
                        "{air:?}, dark {dark}: {what} on {on} has {found:.2}"
                    );
                }
            }
            assert!(contrast(p.quiet, p.chosen) >= 3.0);
        }
    }

    #[test]
    fn the_air_turns_the_shorter_way() {
        let (one, other) = (
            Air {
                hue: 350.0,
                chroma: 0.0,
            },
            Air {
                hue: 30.0,
                chroma: 0.02,
            },
        );
        let half = one.towards(other, 0.5);
        assert!(
            (half.hue - 10.0).abs() < 1e-3 && (half.chroma - 0.01).abs() < 1e-6,
            "{half:?}"
        );
        assert!((one.towards(other, 1.0).hue - 30.0).abs() < 1e-3);
    }

    #[test]
    fn the_system_decides_only_when_asked() {
        assert!(ThemeChoice::System.is_dark(WindowAppearance::Dark));
        assert!(!ThemeChoice::System.is_dark(WindowAppearance::Light));
        assert!(ThemeChoice::Dark.is_dark(WindowAppearance::Light));
        assert!(!ThemeChoice::Light.is_dark(WindowAppearance::VibrantDark));
    }
}

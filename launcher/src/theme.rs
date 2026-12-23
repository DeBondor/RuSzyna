// SPDX-License-Identifier: MPL-2.0
//! The colours: enamel signs, the paper of forms, the yellow of the poster with departures, and dusk.
//!
//! There is one accent, the yellow, and it says "go here". Red, orange and green are the lights of signals: they only stand
//! for how something is, never for decoration, and never alone, as not everybody can tell them apart.

use gpui_kit::{App, Global, Hsla, Rems, WindowAppearance, rems, rgb};
use rsz_launcher_core::text::Language;

/// The colours of one theme, as `0xRRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// What everything lies on.
    pub paper: u32,
    /// A form or a board on it.
    pub card: u32,
    /// A row or a control under the pointer, and the ground of what is set apart.
    pub raised: u32,
    /// Text.
    pub ink: u32,
    /// Text which matters less.
    pub faint: u32,
    /// Thin lines between rows.
    pub rule: u32,
    /// The edge of what can be used: it has to be told from its ground.
    pub edge: u32,
    /// The enamel of signs, dark in both themes.
    pub sign: u32,
    /// A row of a sign under the pointer.
    pub sign_raised: u32,
    /// The letters of a sign.
    pub on_sign: u32,
    /// Letters of a sign which matter less.
    pub on_sign_faint: u32,
    /// The accent.
    pub accent: u32,
    /// The accent under the pointer.
    pub accent_raised: u32,
    /// Text on the accent.
    pub on_accent: u32,
    /// The frame of what has the keyboard.
    pub focus: u32,
    /// A fault.
    pub stop: u32,
    /// A warning.
    pub caution: u32,
    /// All is well.
    pub clear: u32,
    /// Good to know.
    pub note: u32,
}

/// Dusk at a station.
pub const DARK: Palette = Palette {
    paper: 0x11_151a,
    card: 0x1a_2029,
    raised: 0x25_2d38,
    ink: 0xf3_edde,
    faint: 0xb6_b2a7,
    rule: 0x33_3d49,
    edge: 0x75_818f,
    sign: 0x15_2a41,
    sign_raised: 0x20_3c5a,
    on_sign: 0xf6_f1e4,
    on_sign_faint: 0xb7_c4d2,
    accent: 0xf4_c430,
    accent_raised: 0xff_d75e,
    on_accent: 0x1a_1d21,
    focus: 0xf4_c430,
    stop: 0xff_8f80,
    caution: 0xff_b45c,
    clear: 0x83_d79c,
    note: 0x92_c4f2,
};

/// A form on a desk by day.
pub const LIGHT: Palette = Palette {
    paper: 0xe9_e6db,
    card: 0xfb_faf5,
    raised: 0xf0_ede2,
    ink: 0x1b_1e22,
    faint: 0x54_5759,
    rule: 0xcf_cabb,
    edge: 0x82_7d6e,
    sign: 0x1b_3a5c,
    sign_raised: 0x2a_4f78,
    on_sign: 0xf6_f1e4,
    on_sign_faint: 0xc3_d0dd,
    accent: 0xf4_c430,
    accent_raised: 0xff_d75e,
    on_accent: 0x1a_1d21,
    focus: 0x1b_3a5c,
    stop: 0xa8_1f17,
    caution: 0x84_4600,
    clear: 0x1b_6637,
    note: 0x1c_578c,
};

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
            palette: DARK,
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
    colors.background = ink(palette.card);
    colors.foreground = ink(palette.ink);
    colors.surface = ink(palette.card);
    colors.surface_foreground = ink(palette.ink);
    colors.primary = ink(palette.accent);
    colors.primary_foreground = ink(palette.on_accent);
    colors.muted = ink(palette.raised);
    colors.muted_foreground = ink(palette.faint);
    colors.accent = ink(palette.raised);
    colors.accent_foreground = ink(palette.ink);
    colors.border = ink(palette.rule);
    colors.input = ink(palette.edge);
    colors.ring = ink(palette.focus);
    colors.selection = veil(if look.dark { palette.accent } else { palette.sign }, 0.35);
    theme.scrollbar = ScrollbarTheme::new()
        .with_mode(ScrollbarMode::Always)
        .with_styles(
            ScrollbarStyles::default()
                .track(|track| {
                    track
                        .bg(veil(palette.rule, 0.0))
                        .border_color(veil(palette.rule, 0.0))
                        .width(px(12.0))
                })
                .thumb(|thumb| {
                    thumb
                        .bg(veil(palette.edge, 0.7))
                        .width(px(6.0))
                        .inset(px(3.0))
                        .radius(px(3.0))
                })
                .thumb_hover(|thumb| {
                    thumb
                        .bg(ink(palette.edge))
                        .width(px(8.0))
                        .inset(px(2.0))
                        .radius(px(4.0))
                })
                .thumb_active(|thumb| {
                    thumb
                        .bg(ink(palette.ink))
                        .width(px(8.0))
                        .inset(px(2.0))
                        .radius(px(4.0))
                }),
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
    fn text_is_readable_in_both_themes() {
        for (name, p) in [("dark", DARK), ("light", LIGHT)] {
            // text of any size: 4.5
            for (what, text, ground) in [
                ("ink on paper", p.ink, p.paper),
                ("ink on card", p.ink, p.card),
                ("ink on raised", p.ink, p.raised),
                ("faint on paper", p.faint, p.paper),
                ("faint on card", p.faint, p.card),
                ("faint on raised", p.faint, p.raised),
                ("on sign", p.on_sign, p.sign),
                ("on raised sign", p.on_sign, p.sign_raised),
                ("faint on sign", p.on_sign_faint, p.sign),
                ("faint on raised sign", p.on_sign_faint, p.sign_raised),
                ("on accent", p.on_accent, p.accent),
                ("on raised accent", p.on_accent, p.accent_raised),
                ("stop", p.stop, p.card),
                ("stop on raised", p.stop, p.raised),
                ("stop on paper", p.stop, p.paper),
                ("caution", p.caution, p.card),
                ("caution on raised", p.caution, p.raised),
                ("caution on paper", p.caution, p.paper),
                ("clear", p.clear, p.card),
                ("clear on raised", p.clear, p.raised),
                ("clear on paper", p.clear, p.paper),
                ("note", p.note, p.card),
                ("note on raised", p.note, p.raised),
                ("note on paper", p.note, p.paper),
            ] {
                let found = contrast(text, ground);
                assert!(found >= 4.5, "{name}: {what} has a contrast of {found:.2}");
            }
            // what shows where a control is, or that it has the keyboard: 3
            for (what, line, ground) in [
                ("edge on card", p.edge, p.card),
                ("edge on paper", p.edge, p.paper),
                ("edge on raised", p.edge, p.raised),
                ("focus on card", p.focus, p.card),
                ("focus on paper", p.focus, p.paper),
                ("focus on raised", p.focus, p.raised),
                ("accent on sign", p.accent, p.sign),
            ] {
                let found = contrast(line, ground);
                assert!(found >= 3.0, "{name}: {what} has a contrast of {found:.2}");
            }
        }
    }

    #[test]
    fn the_system_decides_only_when_asked() {
        assert!(ThemeChoice::System.is_dark(WindowAppearance::Dark));
        assert!(!ThemeChoice::System.is_dark(WindowAppearance::Light));
        assert!(ThemeChoice::Dark.is_dark(WindowAppearance::Light));
        assert!(!ThemeChoice::Light.is_dark(WindowAppearance::VibrantDark));
    }
}

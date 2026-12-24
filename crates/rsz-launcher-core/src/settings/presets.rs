// SPDX-License-Identifier: MPL-2.0
//! Named sets of settings, for those who don't want to choose one by one.

use serde::{Deserialize, Serialize};

use super::{Quality, Rules, Settings};
use crate::system::{CardKind, Hardware};
use crate::text::{Message, say};

/// A named set of the rules of the drive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Realism {
    /// Engines run without a wire, rails are never slippery, nothing breaks and no animals come onto the line.
    Easy,
    /// As in MaSzyna.
    #[default]
    Usual,
    /// Couplers tear as well, rain and frost make rails slippery, switches stay damaged.
    Full,
    /// Chosen one by one.
    Own,
}

fn rules(of: Realism) -> Option<Rules> {
    let usual = Rules::default();
    match of {
        Realism::Easy => Some(Rules {
            wire_power: false,
            pantographs_break: false,
            friction: 1.25,
            couplers_break: false,
            crash_damage: false,
            derailments: false,
            animals: false,
            ..usual
        }),
        Realism::Usual => Some(usual),
        Realism::Full => Some(Rules {
            couplers_break: true,
            slippery_rails: true,
            switch_damage: true,
            ..usual
        }),
        Realism::Own => None,
    }
}

/// Which set the rules are.
pub fn realism(settings: &Settings) -> Realism {
    let named = [Realism::Easy, Realism::Usual, Realism::Full];
    named
        .into_iter()
        .find(|set| rules(*set).as_ref() == Some(&settings.realism))
        .unwrap_or(Realism::Own)
}

/// Takes the rules of a set. [`Realism::Own`] leaves them as they are.
pub fn set_realism(settings: &mut Settings, to: Realism) {
    if let Some(rules) = rules(to) {
        settings.realism = rules;
    }
}

/// The quality which suits the computer, and why.
pub fn suggested_quality(hardware: &Hardware) -> (Quality, Message) {
    const GIB: u64 = 1 << 30;
    let Some(card) = hardware.best_card() else {
        return (Quality::Medium, say!("quality.unknown"));
    };
    let name = &card.name;
    match (card.kind, card.memory) {
        (CardKind::Software, _) => (Quality::Low, say!("quality.no_card")),
        (CardKind::Integrated, _) => (Quality::Low, say!("quality.shared", card = name)),
        (_, Some(memory)) => {
            // the makers round: a card sold with 8 GB says a little less
            let quality = match memory + GIB / 4 {
                more if more >= 12 * GIB => Quality::Ultra,
                more if more >= 6 * GIB => Quality::High,
                more if more >= 3 * GIB => Quality::Medium,
                _ => Quality::Low,
            };
            (
                quality,
                say!(
                    "quality.by_memory",
                    card = name,
                    size = crate::system::size(memory)
                ),
            )
        }
        (_, None) => (Quality::Medium, say!("quality.unknown")),
    }
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/setup.cpp (initialize_gauge, initialize_button), vehicle/cab/cab.cpp (control_mapper)
//! The controls, the indicators and the lamps of the cab somebody is in.
//!
//! The original has a field for each of some 300 controls. Here they are in one list, with an index by their names for those
//! there is only one of. A control the cab hasn't got is in it as well: it can be asked for its value, and the key of a missing
//! switch still does something in many places.

use std::collections::BTreeMap;

use rsz_vehicle_def::cab::{CabDef, Control, ControlDef, Lamp as LampKind, LampDef, Shows};

use crate::gauge::{Gauge, Pose, Subject};
use crate::hands::commands_of;
use crate::lamp::Lamp;
use crate::parts::CabParts;

/// The scale of a manometer is given for 0.1 MPa, the pressures are in bar.
const PRESSURE_SCALE: f32 = 0.1;

/// The controls and the lamps of a cab.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    gauges: Vec<Gauge>,
    /// The definition of each of the gauges, by its place in the cab: for its sounds.
    definitions: Vec<Option<usize>>,
    lamps: Vec<Lamp>,
    lamp_definitions: Vec<Option<usize>>,
    singles: BTreeMap<Control, usize>,
    single_lamps: BTreeMap<LampKind, usize>,
    /// The control each submodel belongs to, by its name in small letters.
    by_submodel: BTreeMap<String, usize>,
    /// The gauges in the order they move their submodels.
    order: Vec<usize>,
}

fn is_single(shows: Shows) -> Option<Control> {
    match shows {
        Shows::Control(control) if control.is_single() => Some(control),
        _ => None,
    }
}

fn multiplier(shows: Shows) -> f32 {
    match shows {
        Shows::Control(control) if !control.is_pressure() => 1.0,
        Shows::Drive { .. } => 1.0,
        _ => PRESSURE_SCALE,
    }
}

impl Panel {
    /// A cab without anything.
    pub fn empty() -> Self {
        Self::new(None, &CabParts::default())
    }

    /// The panel of a cab.
    pub fn new(cab: Option<&CabDef>, parts: &CabParts) -> Self {
        let mut panel = Self {
            gauges: Vec::new(),
            definitions: Vec::new(),
            lamps: Vec::new(),
            lamp_definitions: Vec::new(),
            singles: BTreeMap::new(),
            single_lamps: BTreeMap::new(),
            by_submodel: BTreeMap::new(),
            order: Vec::new(),
        };
        if let Some(cab) = cab {
            for (at, definition) in cab.controls.iter().enumerate() {
                panel.add(at, definition, parts);
            }
            if cab.has_clock {
                panel.add_clock(parts);
            }
            for (at, definition) in cab.lamps.iter().enumerate() {
                panel.add_lamp(at, definition, parts);
            }
        }
        for control in Control::all().into_iter().filter(|control| control.is_single()) {
            panel.singles.entry(control).or_insert_with(|| {
                panel.gauges.push(Gauge::missing(control));
                panel.definitions.push(None);
                panel.gauges.len() - 1
            });
        }
        for lamp in LampKind::all().into_iter().filter(|lamp| lamp.is_single()) {
            panel.single_lamps.entry(lamp).or_insert_with(|| {
                panel.lamps.push(Lamp::missing(lamp));
                panel.lamp_definitions.push(None);
                panel.lamps.len() - 1
            });
        }
        panel.map_submodels();
        // several controls may have one submodel, which stands as the last of them says: those there can be many of go first in the
        // original, and the others in the order they are listed in
        panel.order = (0..panel.gauges.len()).collect();
        panel.order.sort_by_key(|at| match panel.gauges[*at].shows {
            Subject::Control(control) if control.is_single() => Some(control),
            _ => None,
        });
        panel
    }

    fn add(&mut self, at: usize, definition: &ControlDef, parts: &CabParts) {
        let (shows, scale) = (definition.shows, multiplier(definition.shows));
        let known = is_single(shows).and_then(|control| self.singles.get(&control).copied());
        let gauge = Gauge::new(shows, &definition.gauge, parts, scale);
        let Some(known) = known else {
            self.gauges.push(gauge);
            self.definitions.push(Some(at));
            if let Some(control) = is_single(shows) {
                self.singles.insert(control, self.gauges.len() - 1);
            }
            return;
        };
        let has_known = self.gauges[known].is_present();
        if definition.gauge.is_duplicate && has_known {
            self.gauges[known].add_copy(&definition.gauge, parts, scale);
            return;
        }
        // the last definition counts. The front cab is read with the controls of the rear one after its own, which have no
        // submodels here if the cabs have two models: the original loses the control then, here it stays
        if gauge.is_present() || !has_known {
            self.gauges[known] = gauge;
            self.definitions[known] = Some(at);
        }
    }

    /// The hands of the clock of the model, which the `.mmd` only names together.
    fn add_clock(&mut self, parts: &CabParts) {
        use rsz_vehicle_def::cab::{Gauge as Definition, Motion};
        let hand = |submodel: &str, positions: f32| Definition {
            submodel: submodel.to_owned(),
            motion: Motion::Rotate,
            scale: 1.0 / positions,
            ..Definition::default()
        };
        let seconds = Subject::Control(Control::ClockSeconds);
        let gauge = Gauge::new(seconds, &hand("ClockShand", 60.0), parts, 1.0);
        if gauge.is_present() && !self.singles.contains_key(&Control::ClockSeconds) {
            self.singles.insert(Control::ClockSeconds, self.gauges.len());
            self.gauges.push(gauge);
            self.definitions.push(None);
        }
        for (hand, shows) in [
            (hand("ClockMhand", 60.0), Subject::ClockMinutes),
            (hand("ClockHhand", 12.0), Subject::ClockHours),
        ] {
            let gauge = Gauge::new(shows, &hand, parts, 1.0);
            if gauge.is_present() {
                self.gauges.push(gauge);
                self.definitions.push(None);
            }
        }
    }

    fn add_lamp(&mut self, at: usize, definition: &LampDef, parts: &CabParts) {
        let kind = match definition.lamp {
            // five keys for one lamp, which tell where its power comes from
            LampKind::InstrumentLightM
            | LampKind::InstrumentLightC
            | LampKind::InstrumentLightA
            | LampKind::InstrumentLightL => LampKind::InstrumentLight,
            lamp => lamp,
        };
        let lamp = Lamp::new(kind, &definition.button, parts);
        let known = self.single_lamps.get(&kind).copied().filter(|_| kind.is_single());
        if let Some(known) = known {
            if lamp.is_present() || !self.lamps[known].is_present() {
                self.lamps[known] = lamp;
                self.lamp_definitions[known] = Some(at);
            }
            return;
        }
        if kind.is_single() {
            self.single_lamps.insert(kind, self.lamps.len());
        }
        self.lamps.push(lamp);
        self.lamp_definitions.push(Some(at));
    }

    fn map_submodels(&mut self) {
        // an indicator can't be clicked, only asked about: a control with the same submodel counts before it
        for wants_clicks in [true, false] {
            for (at, gauge) in self.gauges.iter().enumerate() {
                let Subject::Control(control) = gauge.shows else {
                    continue;
                };
                if (commands_of(control) != [None; 2]) != wants_clicks {
                    continue;
                }
                for submodel in gauge.submodels() {
                    self.by_submodel
                        .entry(submodel.to_ascii_lowercase())
                        .or_insert(at);
                }
            }
        }
    }

    /// All controls and indicators, those the cab hasn't got among them.
    pub fn gauges(&self) -> &[Gauge] {
        &self.gauges
    }

    pub(crate) fn gauges_mut(&mut self) -> &mut [Gauge] {
        &mut self.gauges
    }

    /// All lamps, those the cab hasn't got among them.
    pub fn lamps(&self) -> &[Lamp] {
        &self.lamps
    }

    pub(crate) fn lamps_mut(&mut self) -> &mut [Lamp] {
        &mut self.lamps
    }

    /// The place of the definition of a gauge among those of the cab.
    pub fn definition_of(&self, gauge: usize) -> Option<usize> {
        self.definitions.get(gauge).copied().flatten()
    }

    /// The place of the definition of a lamp among those of the cab.
    pub fn definition_of_lamp(&self, lamp: usize) -> Option<usize> {
        self.lamp_definitions.get(lamp).copied().flatten()
    }

    /// The place of a control in [`Self::gauges`]: the first of them, where there can be more.
    pub fn place_of(&self, control: Control) -> Option<usize> {
        self.singles.get(&control).copied().or_else(|| {
            self.gauges
                .iter()
                .position(|gauge| gauge.shows == Subject::Control(control))
        })
    }

    /// The place of a lamp in [`Self::lamps`].
    pub fn place_of_lamp(&self, lamp: LampKind) -> Option<usize> {
        let single = self.single_lamps.get(&lamp).copied();
        single.or_else(|| self.lamps.iter().position(|known| known.shows == lamp))
    }

    /// A control.
    pub fn gauge(&self, control: Control) -> Option<&Gauge> {
        self.place_of(control).and_then(|at| self.gauges.get(at))
    }

    /// Whether the cab names a control (`m_controlmapper.contains`).
    pub fn has(&self, control: Control) -> bool {
        self.gauge(control).is_some_and(Gauge::is_defined)
    }

    /// Whether the submodel of a control is there (`SubModel != nullptr`).
    pub fn is_present(&self, control: Control) -> bool {
        self.gauge(control).is_some_and(Gauge::is_present)
    }

    /// Whether a lamp is lit.
    pub fn is_lit(&self, lamp: LampKind) -> bool {
        self.place_of_lamp(lamp)
            .and_then(|at| self.lamps.get(at))
            .is_some_and(Lamp::is_lit)
    }

    /// The control a submodel belongs to, for a click or for a hand; or the needle, for whoever asks what it is.
    pub fn control_at(&self, submodel: &str) -> Option<Control> {
        let at = self.by_submodel.get(&submodel.to_ascii_lowercase())?;
        match self.gauges.get(*at)?.shows {
            Subject::Control(control) => Some(control),
            _ => None,
        }
    }

    /// How every submodel of the panel stands.
    pub fn poses(&self) -> impl Iterator<Item = Pose<'_>> {
        let gauges = self.order.iter().filter_map(|at| self.gauges.get(*at));
        let gauges = gauges.flat_map(Gauge::poses);
        gauges.chain(self.lamps.iter().flat_map(Lamp::poses))
    }
}

#[cfg(test)]
mod tests {
    use rsz_vehicle_def::cab::{Button, CabPlace, Gauge as Definition, Motion};

    use super::*;

    fn control(control: Control, submodel: &str, is_duplicate: bool) -> ControlDef {
        ControlDef {
            shows: Shows::Control(control),
            gauge: Definition {
                submodel: submodel.to_owned(),
                motion: Motion::Rotate,
                is_duplicate,
                ..Definition::default()
            },
            cab: CabPlace::Front,
        }
    }

    fn panel(controls: Vec<ControlDef>, names: &[&str]) -> Panel {
        let cab = CabDef {
            controls,
            ..CabDef::default()
        };
        Panel::new(Some(&cab), &CabParts::of_names(names.iter().copied()))
    }

    #[test]
    fn of_the_controls_of_one_submodel_the_same_one_as_in_the_original_moves_it() {
        let controls = vec![
            control(Control::RightLightSwitch, "lever", false),
            control(Control::LeftLightSwitch, "lever", false),
            control(Control::CabLightSwitch, "lever", false),
        ];
        let mut panel = panel(controls, &["lever"]);
        for (at, value) in [0.1, 0.2, 0.3].into_iter().enumerate() {
            panel.gauges_mut()[at].put(value);
        }
        let last = panel.poses().last().map(|pose| pose.movement);
        assert!(
            matches!(last, Some(crate::gauge::Movement::Turn(turns)) if turns < 0.15),
            "{last:?}"
        );
    }

    #[test]
    fn a_later_definition_takes_the_place_of_an_earlier_one_if_it_has_a_submodel() {
        let controls = vec![
            control(Control::BatterySwitch, "one", false),
            control(Control::BatterySwitch, "two", false),
            control(Control::BatterySwitch, "of_the_rear_cab", false),
            control(Control::BatterySwitch, "three", true),
        ];
        let panel = panel(controls, &["one", "two", "three"]);
        let battery = panel.gauge(Control::BatterySwitch).unwrap();
        assert!(battery.submodels().eq(["two", "three"]));
        assert_eq!(panel.control_at("THREE"), Some(Control::BatterySwitch));
        assert_eq!(panel.control_at("one"), None);
        assert_eq!(
            panel.definition_of(panel.place_of(Control::BatterySwitch).unwrap()),
            Some(1)
        );
    }

    #[test]
    fn a_duplicate_of_nothing_is_the_control_itself() {
        let panel = panel(vec![control(Control::MainCtrl, "lever", true)], &["lever"]);
        assert!(panel.is_present(Control::MainCtrl) && panel.has(Control::MainCtrl));
        assert!(!panel.has(Control::ScndCtrl) && panel.gauge(Control::ScndCtrl).is_some());
        // named, but not in the model
        let blind = self::panel(vec![control(Control::MainCtrl, "lever", false)], &[]);
        assert!(blind.has(Control::MainCtrl) && !blind.is_present(Control::MainCtrl));
    }

    #[test]
    fn some_can_be_there_twice_and_needles_can_be_asked_about() {
        let controls = vec![
            control(Control::CabLightSwitch, "a", false),
            control(Control::CabLightSwitch, "b", false),
            control(Control::Tachometer, "needle", false),
        ];
        let panel = panel(controls, &["a", "b", "needle"]);
        assert_eq!(panel.control_at("a"), Some(Control::CabLightSwitch));
        assert_eq!(panel.control_at("b"), Some(Control::CabLightSwitch));
        assert_eq!(panel.control_at("needle"), Some(Control::Tachometer));
        assert!(panel.is_present(Control::Tachometer));
    }

    #[test]
    fn the_light_of_the_instruments_is_one_lamp_with_five_keys() {
        let cab = CabDef {
            lamps: vec![LampDef {
                lamp: LampKind::InstrumentLightC,
                button: Button {
                    submodel: "glow".to_owned(),
                    ..Button::default()
                },
                cab: CabPlace::Front,
            }],
            ..CabDef::default()
        };
        let panel = Panel::new(Some(&cab), &CabParts::of_names(["glow_on"]));
        let at = panel.place_of_lamp(LampKind::InstrumentLight).unwrap();
        assert!(panel.lamps()[at].is_present());
        assert!(!panel.is_lit(LampKind::InstrumentLight));
    }
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/soundvariants.cpp, audio/sound.h, vehicle/DynObj.h
//! Where a sound sits in its vehicle, where the listener is, and how much the walls between them take.

use std::f64::consts::FRAC_PI_2;

/// Where a sound source is, relative to the walls of the vehicle carrying it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Placement {
    /// Equally audible inside and outside of the vehicle.
    #[default]
    General,
    /// Inside of the vehicle, muffled for a listener outside.
    Internal,
    /// In the engine compartment, muffled outside and more so in the cabs.
    Engine,
    /// On the outside, muffled for a listener inside.
    External,
    /// All around the listener outside, such as rain and wind.
    ExternalAmbient,
    /// Anywhere else; takes only the soundproofing given with the sound.
    Custom,
}

/// Where the listener is. The number of the variant is the column of the soundproofing tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum ListenerPlace {
    /// The cab at the rear end.
    RearCab = 0,
    /// The engine compartment.
    EngineCompartment = 1,
    /// The cab at the front end.
    FrontCab = 2,
    /// Looking out of the window of a cab.
    CabWindow = 3,
    /// A camera outside which follows a vehicle.
    AttachedCamera = 4,
    /// A camera on its own.
    #[default]
    FreeCamera = 5,
}

impl ListenerPlace {
    /// All the places, in the order of the columns of the soundproofing tables.
    pub const ALL: [Self; 6] = [
        Self::RearCab,
        Self::EngineCompartment,
        Self::FrontCab,
        Self::CabWindow,
        Self::AttachedCamera,
        Self::FreeCamera,
    ];

    /// The place of a listener: `window` when looking out of a cab window, `outside` for the external view, `cab` the
    /// occupied compartment (-1 rear, 0 engine, 1 front) of the vehicle the listener belongs to, if there is one.
    pub fn of(window: bool, outside: bool, cab: Option<i32>) -> Self {
        match (window, outside, cab) {
            (true, _, _) => Self::CabWindow,
            (false, true, Some(_)) => Self::AttachedCamera,
            (false, _, None) => Self::FreeCamera,
            (false, false, Some(cab)) => match cab.signum() {
                -1 => Self::RearCab,
                0 => Self::EngineCompartment,
                _ => Self::FrontCab,
            },
        }
    }

    /// The column of this place in the soundproofing tables.
    pub fn column(self) -> usize {
        self as usize
    }

    /// Whether the listener is shut in a vehicle, with the windows closed.
    pub fn enclosed(self) -> bool {
        matches!(self, Self::RearCab | Self::EngineCompartment | Self::FrontCab)
    }
}

/// How much of a sound gets through, as a factor of the amplitude, for every [`ListenerPlace`].
pub type Proofing = [f32; 6];

/// The soundproofing of a vehicle: a row for every placement of a sound, a column for every place of the listener.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProofingTable {
    /// For [`Placement::Internal`].
    pub internal: Proofing,
    /// For [`Placement::Engine`].
    pub engine: Proofing,
    /// For [`Placement::External`].
    pub external: Proofing,
    /// For [`Placement::ExternalAmbient`].
    pub external_ambient: Proofing,
    /// For [`Placement::Custom`].
    pub custom: Proofing,
}

const NONE: f32 = 1.0;
/// The square root of 0.65.
const SOME: f32 = 0.806_225_8;
/// The square root of 0.20.
const STRONG: f32 = 0.447_213_6;
/// The square root of 0.01.
const VERY_STRONG: f32 = 0.1;

impl Default for ProofingTable {
    fn default() -> Self {
        Self {
            internal: [NONE, STRONG, NONE, SOME, STRONG, STRONG],
            engine: [STRONG, NONE, STRONG, SOME, SOME, SOME],
            external: [STRONG, STRONG, STRONG, SOME, SOME, NONE],
            external_ambient: [VERY_STRONG, VERY_STRONG, VERY_STRONG, STRONG, STRONG, NONE],
            custom: [NONE; 6],
        }
    }
}

impl ProofingTable {
    /// The table with the 30 values of `soundproofing:` of a vehicle definition put in, row by row. They are shares of
    /// the sound power; -1 keeps the default value.
    pub fn with_powers(mut self, powers: &[[f32; 6]; 5]) -> Self {
        let rows = [
            &mut self.internal,
            &mut self.engine,
            &mut self.external,
            &mut self.external_ambient,
            &mut self.custom,
        ];
        for (row, values) in rows.into_iter().zip(powers) {
            for (element, power) in row.iter_mut().zip(values) {
                if *power != -1.0 {
                    *element = amplitude_of(*power);
                }
            }
        }
        self
    }

    /// How much of a sound of the given placement reaches the listener.
    pub fn factor(&self, placement: Placement, listener: ListenerPlace) -> f32 {
        let row = match placement {
            Placement::General => return NONE,
            Placement::Internal => &self.internal,
            Placement::Engine => &self.engine,
            Placement::External => &self.external,
            Placement::ExternalAmbient => &self.external_ambient,
            Placement::Custom => &self.custom,
        };
        row[listener.column()]
    }
}

/// The amplitude factor of a share of the sound power, as the data files give the soundproofing.
pub(crate) fn amplitude_of(power: f32) -> f32 {
    if power.is_finite() {
        power.clamp(0.0, 1.0).sqrt()
    } else {
        NONE
    }
}

/// Whether the inside variant of a sound is the one to hear: for a listener shut in the very vehicle which carries it.
/// The other vehicles of the train count as outside.
pub fn hears_inside_variant(place: ListenerPlace, in_owner: bool) -> bool {
    in_owner && place.enclosed()
}

/// Seconds of the crossfade between a sound and its inside variant.
pub const VARIANT_CROSSFADE: f64 = 0.3;

/// The volume of a definition `elapsed` seconds after the change of the chosen one: the chosen rises, the other falls,
/// with equal power.
pub fn crossfade_gain(chosen: bool, elapsed: f64, duration: f64) -> f32 {
    let progress = if duration > 0.0 {
        (elapsed / duration).clamp(0.0, 1.0)
    } else {
        1.0
    };
    if progress >= 1.0 {
        return if chosen { 1.0 } else { 0.0 };
    }
    let angle = progress * FRAC_PI_2;
    (if chosen { angle.sin() } else { angle.cos() }) as f32
}

/// The start of the crossfade which follows a change at `now`, the change before it having been at `previous`. A
/// crossfade still going on turns back from where it is.
pub fn crossfade_start(now: f64, previous: f64, duration: f64) -> f64 {
    let elapsed = now - previous;
    if !(0.0..duration).contains(&elapsed) {
        return now;
    }
    now - (duration - elapsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn listener_places() {
        use ListenerPlace::*;
        assert_eq!(ListenerPlace::of(false, false, Some(-1)), RearCab);
        assert_eq!(ListenerPlace::of(false, false, Some(0)), EngineCompartment);
        assert_eq!(ListenerPlace::of(false, false, Some(1)), FrontCab);
        assert_eq!(ListenerPlace::of(true, false, Some(1)), CabWindow);
        assert_eq!(ListenerPlace::of(true, true, Some(1)), CabWindow);
        assert_eq!(ListenerPlace::of(true, true, None), CabWindow);
        assert_eq!(ListenerPlace::of(false, true, Some(1)), AttachedCamera);
        assert_eq!(ListenerPlace::of(false, true, None), FreeCamera);
        assert_eq!(ListenerPlace::of(false, false, None), FreeCamera);
        for (column, place) in ListenerPlace::ALL.into_iter().enumerate() {
            assert_eq!(place.column(), column);
            assert_eq!(place.enclosed(), column < 3);
            assert_eq!(hears_inside_variant(place, true), column < 3);
            assert!(!hears_inside_variant(place, false));
        }
    }

    #[test]
    fn default_table_muffles_as_the_walls_stand() {
        let table = ProofingTable::default();
        let f = |p, l| table.factor(p, l);
        assert_eq!(f(Placement::Internal, ListenerPlace::FrontCab), 1.0);
        assert_eq!(f(Placement::External, ListenerPlace::FreeCamera), 1.0);
        assert!((f(Placement::External, ListenerPlace::FrontCab).powi(2) - 0.2).abs() < 1e-6);
        assert!((f(Placement::Engine, ListenerPlace::CabWindow).powi(2) - 0.65).abs() < 1e-6);
        assert_eq!(f(Placement::General, ListenerPlace::FrontCab), 1.0);
    }

    #[test]
    fn powers_become_amplitudes_and_minus_one_keeps_the_default() {
        let mut powers = [[-1.0; 6]; 5];
        powers[0][0] = 0.25;
        powers[2][5] = 7.0;
        let table = ProofingTable::default().with_powers(&powers);
        assert_eq!(table.internal[0], 0.5);
        assert_eq!(table.external[5], 1.0);
        assert_eq!(table.internal[1], STRONG);
    }

    #[test]
    fn crossfade_ends_exactly_and_keeps_the_power() {
        assert_eq!(crossfade_gain(true, 0.3, 0.3), 1.0);
        assert_eq!(crossfade_gain(false, 10.0, 0.3), 0.0);
        assert_eq!(crossfade_gain(true, -1.0, 0.3), 0.0);
        assert_eq!(crossfade_gain(true, 0.0, 0.0), 1.0);
        assert_eq!(crossfade_gain(false, 0.0, 0.0), 0.0);
        let (mut rising, mut falling) = (-1.0, 2.0);
        for step in 0..=30 {
            let elapsed = 0.01 * f64::from(step);
            let chosen = f64::from(crossfade_gain(true, elapsed, 0.3));
            let other = f64::from(crossfade_gain(false, elapsed, 0.3));
            assert!(close(chosen * chosen + other * other, 1.0));
            assert!(chosen >= rising && other <= falling);
            (rising, falling) = (chosen, other);
        }
        assert!(close(f64::from(crossfade_gain(true, 0.15, 0.3)), 0.5_f64.sqrt()));
    }

    #[test]
    fn crossfade_turns_back_from_where_it_is() {
        assert_eq!(crossfade_start(10.0, 9.0, 0.3), 10.0);
        assert_eq!(crossfade_start(10.0, 9.7, 0.3), 10.0);
        assert_eq!(crossfade_start(10.0, -1.0e9, 0.3), 10.0);
        for elapsed in [0.0, 0.05, 0.1, 0.15, 0.2, 0.29] {
            let now = 10.0 + elapsed;
            let a = f64::from(crossfade_gain(true, elapsed, 0.3));
            let b = f64::from(crossfade_gain(false, elapsed, 0.3));
            let second = crossfade_start(now, 10.0, 0.3);
            assert!(second <= now);
            assert!(close(f64::from(crossfade_gain(false, now - second, 0.3)), a));
            assert!(close(f64::from(crossfade_gain(true, now - second, 0.3)), b));
            let later = now + elapsed + 1e-9 - second;
            assert_eq!(crossfade_gain(true, later, 0.3), 1.0);
            assert_eq!(crossfade_gain(false, later, 0.3), 0.0);
        }
    }
}

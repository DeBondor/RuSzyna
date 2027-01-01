// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/sounds.cpp (sf_Acc), mover/brakes/brakes.cpp, mover/brakes/oerlikonest.cpp
//! The accelerator of a distributor, which lets a gulp of air out of the brake pipe as a braking begins. The original has a flag for
//! it which its valves set; the ones here set the same flag, but nobody gives it on, so it is told by what the valve does then.

use rsz_brakes::AnyDistributor;

/// The pressure in the cylinders up to which a braking begins, bar.
const FIRST_STEP: f64 = 0.25;
/// The pressure the chamber of the valve loses in a frame in which the accelerator works, bar: it falls to four fifths at most.
const GULP: f64 = 0.5;

/// Whether a valve of this kind has an accelerator which is heard: the triple valves, the DAKO ones and those of the EP brake have none.
/// The LSt has its sound, but only for a brake which first lets the pipe empty and then begins to hold: a braking never comes to it.
fn has_one(valve: &AnyDistributor) -> bool {
    match valve {
        AnyDistributor::Nest3(_)
        | AnyDistributor::Ke(_)
        | AnyDistributor::Ested(_)
        | AnyDistributor::Est(_)
        | AnyDistributor::Est3(_)
        | AnyDistributor::Est3Al2(_)
        | AnyDistributor::Est4R(_) => true,
        AnyDistributor::Plain(_)
        | AnyDistributor::West(_)
        | AnyDistributor::Lst(_)
        | AnyDistributor::Ep1(_)
        | AnyDistributor::Ep2(_)
        | AnyDistributor::Cv1(_)
        | AnyDistributor::Cv1LTr(_) => false,
    }
}

/// What is seen of a valve from frame to frame.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Watched {
    /// It holds the pressure in the cylinders.
    holds: bool,
    /// The pressure in its chamber, bar; none for a valve which stands still.
    chamber: Option<f64>,
}

impl Watched {
    /// Looks at a valve after a frame: whether its accelerator worked in it. `holds` and `cylinder`, the pressure there in bar, are as
    /// told by who moves the vehicle; `stands` that this is another machine, so that the valve here stands still.
    pub fn look(&mut self, valve: &AnyDistributor, holds: bool, cylinder: f64, stands: bool) -> bool {
        let chamber = (!stands).then(|| valve.base().chamber_pressure());
        let before = std::mem::replace(self, Self { holds, chamber });
        if !has_one(valve) {
            return false;
        }
        // a valve which stops a release begins to hold too, but with air in the cylinders
        let begins = holds && !before.holds && cylinder < FIRST_STEP;
        match chamber {
            // of a valve far away nothing more is known; one which never let go in between is missed
            None => begins,
            // it empties the chamber at once, far faster than the pipe ever falls, and may hold since the last braking
            Some(chamber) => before.chamber.is_some_and(|before| before - chamber > GULP),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_brakes::distributors::{DistributorConfig, DistributorInput, DistributorSetup, InitialState};
    use rsz_brakes::{BrakeDelays, BrakeStatus, DistributorKind, DistributorSounds, FrictionPair};

    fn valve(kind: DistributorKind) -> AnyDistributor {
        let config = DistributorConfig {
            max_pressure: 3.8,
            cylinder_radius: 0.2032,
            cylinder_stroke: 0.14,
            auxiliary_volume: 100.0,
            cylinder_count: 2,
            delays: BrakeDelays::G | BrakeDelays::P,
            friction: FrictionPair::P10Bgu,
        };
        let setup = DistributorSetup {
            config,
            size: 14,
            parameters: format!("{kind:?}"),
            tare_mass: 20_000.0,
            load_mass: 0.0,
            tare_pressure: 0.0,
            anti_slip_pressure: 0.0,
            rapid_ratio: 1.0,
            rapid_speed: 50.0,
            rapid_on_speed: 0.0,
            rapid_off_speed: 0.0,
        };
        let mut valve = AnyDistributor::new(kind, &setup);
        valve.init(&InitialState {
            pipe: 5.0,
            pipe_high: 5.0,
            pipe_low: 3.5,
            cylinder: 0.0,
            delay: BrakeDelays::P,
        });
        valve
    }

    /// How often the accelerator is heard here, and by the flag of the valve, as the pipe goes from pressure to pressure.
    fn count(kind: DistributorKind) -> [u32; 2] {
        let mut valve = valve(kind);
        let mut counts = [0; 2];
        let mut watched = Watched::default();
        let mut pipe: f64 = 5.0;
        for (wanted, seconds) in [
            (5.0, 60),
            (4.4, 20),
            (4.0, 20),
            (5.0, 120),
            (3.5, 20),
            (5.0, 120),
            (0.0, 20),
            (5.0, 200),
        ] {
            for frame in 0..seconds * 50 {
                let mut flagged = false;
                for _ in 0..2 {
                    // an emergency braking empties it no faster
                    pipe += (wanted - pipe).clamp(-0.05, 0.05);
                    valve.step(&DistributorInput {
                        pipe,
                        dt: 0.01,
                        speed: 40.0,
                    });
                    flagged |= valve
                        .base_mut()
                        .take_sounds()
                        .contains(DistributorSounds::ACCELERATOR);
                }
                let base = valve.base();
                let (holds, cylinder) = (base.status.contains(BrakeStatus::HOLD), base.cylinder_pressure());
                let heard = watched.look(&valve, holds, cylinder, false);
                assert_eq!(heard, flagged, "{kind:?} at {pipe} bar, frame {frame}");
                counts[0] += u32::from(heard);
                counts[1] += u32::from(flagged);
            }
        }
        counts
    }

    #[test]
    fn it_is_heard_when_the_valve_says_so_and_never_of_a_valve_without_one() {
        use DistributorKind as Kind;
        for kind in [
            Kind::NESt3,
            Kind::ESt3,
            Kind::ESt3AL2,
            Kind::ESt4,
            Kind::EStED,
            Kind::KE,
        ] {
            assert_eq!(count(kind), [3, 3], "{kind:?}: once for each braking");
        }
        for kind in [Kind::W, Kind::K, Kind::CV1, Kind::CV1_L_TR, Kind::EP1, Kind::EP2] {
            assert_eq!(count(kind), [0, 0], "{kind:?}");
        }
    }

    #[test]
    fn of_a_train_of_another_machine_the_beginning_of_the_braking_is_heard() {
        let est = valve(DistributorKind::NESt3);
        let mut watched = Watched::default();
        let told = [(false, 0.0), (true, 0.1), (true, 2.0), (false, 1.0), (true, 1.0)];
        let heard = told.map(|(holds, cylinder)| watched.look(&est, holds, cylinder, true));
        assert_eq!(heard, [false, true, false, false, false]);
        let mut watched = Watched::default();
        let west = valve(DistributorKind::W);
        let heard = told.map(|(holds, cylinder)| watched.look(&west, holds, cylinder, true));
        assert_eq!(heard, [false; 5]);
    }
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/railsingingmodel.cpp
//! How loud the rail sings, from the way along the rails, the speed and the load of the axles.

use std::f64::consts::FRAC_PI_2;

/// The constants of the effect.
#[derive(Clone, Debug, PartialEq)]
pub struct Tuning {
    /// km/h; up to this the wheels give no sound to the rail: the least speed CNOSSOS-EU reckons the rolling noise from.
    pub speed_silent: f64,
    /// km/h; from here on the volume follows the speed alone, between the two it comes in.
    pub speed_full: f64,
    /// km/h; the speed the source is of volume 1 at.
    pub speed_reference: f64,
    /// The most a source gives, however fast: about 250 km/h.
    pub source_cap: f64,
    /// Tonnes per axle the source is of volume 1 at.
    pub load_reference: f64,
    /// Hz; the third of an octave of the close tones the rail sings with.
    pub band_frequency: f64,
    /// The axles of the train the source is of volume 1 for: those of a locomotive. They add up as sound powers.
    pub axles_reference: f64,
    /// The most the axles of a train give, however many.
    pub axles_cap: f64,
    /// The smacks grow with the load faster than the singing, by this power more.
    pub smack_load_exponent: f64,
    /// The same for the speed.
    pub smack_speed_exponent: f64,
    /// The most the smacks give over the singing.
    pub smack_cap: f64,
    /// The share of the losses along the rails which the smacks lose: they run in the band the rail carries best.
    pub smack_loss_share: f64,
    /// Metres up to which the smacks are short.
    pub smacks_near: f64,
    /// Metres from which on the smacks are drawn out.
    pub smacks_far: f64,
    /// Metres up to which the plums come often and in full.
    pub plums_near: f64,
    /// Metres from which on the plums are rare and quiet.
    pub plums_far: f64,
    /// dB, the plums of a far train against those of a near one.
    pub plums_far_level: f64,
    /// Metres from which in the singing begins to be lost in the noise of the train.
    pub near_from: f64,
    /// Metres at which the singing isn't heard at all.
    pub near_to: f64,
    /// The rolloff factor every source has.
    pub rolloff: f64,
    /// m/s
    pub speed_of_sound: f64,
    /// dB, how much a closed cab takes of the rolling noise outside in the band of the singing.
    pub cab_loss: f64,
    /// Metres along the rails within which trains are looked for.
    pub search_distance: f64,
    /// Metres; from the search distance to here the sound comes in.
    pub fade_far: f64,
    /// dB, how far under full it comes in at the search distance.
    pub fade_depth: f64,
    /// How the coming in speeds up: its dB grow with the share of the way covered to this power.
    pub fade_power: f64,
    /// dB/m taken by the rail itself.
    pub decay_welded: f64,
    /// dB taken by each joint.
    pub loss_joint: f64,
    /// dB taken by each switch.
    pub loss_switch: f64,
    /// The volume below which nothing is played.
    pub audible: f64,
    /// The volume of the whole of the effect.
    pub volume: f64,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            speed_silent: 50.0,
            speed_full: 70.0,
            speed_reference: 100.0,
            source_cap: 3.0,
            load_reference: 20.0,
            band_frequency: 1250.0,
            axles_reference: 4.0,
            axles_cap: 2.5,
            smack_load_exponent: 0.5,
            smack_speed_exponent: 0.5,
            smack_cap: 1.5,
            smack_loss_share: 0.5,
            smacks_near: 400.0,
            smacks_far: 1500.0,
            plums_near: 100.0,
            plums_far: 800.0,
            plums_far_level: -10.0,
            near_from: 60.0,
            near_to: 20.0,
            rolloff: 1.75,
            speed_of_sound: 343.3,
            cab_loss: 20.0,
            search_distance: 2500.0,
            fade_far: 100.0,
            fade_depth: 30.0,
            fade_power: 2.0,
            decay_welded: 0.012,
            loss_joint: 0.5,
            loss_switch: 3.0,
            audible: 0.003,
            volume: 0.45,
        }
    }
}

/// The way along the rails from a train to the listener.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Way {
    /// Metres.
    pub distance: f64,
    /// The joints on the way, counted from their spacing.
    pub joints: f64,
    pub switches: u32,
}

/// A train as the rail hears it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Train {
    /// km/h
    pub speed: f64,
    /// Tonnes per axle, the mean of the train; 0 when not known.
    pub axle_load: f64,
    /// Its axles, each counted with the share the rail carries from where it runs.
    pub axles: f64,
}

/// The parts of the sound, each played on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// The hiss with the close tones near 1.3 kHz, the ring near 7.84 kHz and the rumble.
    Singing,
    /// Several of the tones swelling at once, short, of a near train; and the same drawn out, of a far one.
    SmacksNear,
    SmacksFar,
    /// Short tones falling from about 1.3 to 0.9 kHz, of a near train; and rarer, of a far one.
    PlumsNear,
    PlumsFar,
}

pub(crate) const PARTS: usize = 5;

/// The volume of every part of the sound.
pub(crate) type Heard = [f64; PARTS];

/// 0 below `from`, 1 above `to`, smooth in between.
fn smooth_step(from: f64, to: f64, value: f64) -> f64 {
    if to <= from {
        return if value >= to { 1.0 } else { 0.0 };
    }
    let x = ((value - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The amplitude of a level in dB.
pub(super) fn decibels(level: f64) -> f64 {
    (level * (std::f64::consts::LN_10 / 20.0)).exp()
}

pub(super) fn lerp(from: f64, to: f64, share: f64) -> f64 {
    from + (to - from) * share
}

/// A third of an octave of the wavelengths of the roughness, of CNOSSOS-EU, Directive (EU) 2015/996, Annex II, Appendix
/// G: the rail of an average network and a wheel braked with composite blocks (Table G-1), dB, and the contact filter of
/// a wheel of 920 mm under each of [`CONTACT_LOADS`] (Table G-2), dB.
struct Roughness {
    /// mm
    wavelength: f64,
    rail: f64,
    wheel: f64,
    contact: [f64; 3],
}

const fn roughness(wavelength: f64, rail: f64, wheel: f64, contact: [f64; 3]) -> Roughness {
    Roughness {
        wavelength,
        rail,
        wheel,
        contact,
    }
}

/// The bands the singing falls into from 36 to 360 km/h.
const ROUGHNESS: [Roughness; 11] = [
    roughness(8.0, -6.0, -6.9, [-12.6, -13.5, -14.0]),
    roughness(10.0, -5.0, -7.1, [-12.0, -12.0, -12.0]),
    roughness(12.0, -4.0, -7.3, [-8.5, -11.4, -12.5]),
    roughness(16.0, -3.0, -7.3, [-5.8, -8.5, -11.5]),
    roughness(20.0, -2.0, -7.2, [-3.8, -5.8, -9.0]),
    roughness(25.0, -1.0, -6.8, [-2.5, -3.8, -5.8]),
    roughness(31.5, 0.0, -6.3, [-1.6, -2.5, -3.7]),
    roughness(40.0, 1.0, -5.2, [-0.9, -1.6, -2.2]),
    roughness(50.0, 2.0, -4.9, [-0.5, -0.9, -1.3]),
    roughness(63.0, 3.0, -4.6, [-0.2, -0.5, -0.6]),
    roughness(80.0, 4.0, -4.3, [0.0, -0.2, -0.2]),
];
/// kN, the loads of Table G-2, taken as those of a wheel, half the load of the axle.
const CONTACT_LOADS: [f64; 3] = [25.0, 50.0, 100.0];

/// The contact filter of the band for a wheel under the given load, kN, on a logarithmic scale of the load.
fn contact_filter(band: &Roughness, wheel_load: f64) -> f64 {
    let load = wheel_load.clamp(CONTACT_LOADS[0], CONTACT_LOADS[2]);
    let lower = usize::from(load > CONTACT_LOADS[1]);
    let share = (load / CONTACT_LOADS[lower]).ln() / (CONTACT_LOADS[lower + 1] / CONTACT_LOADS[lower]).ln();
    lerp(band.contact[lower], band.contact[lower + 1], share)
}

/// The level of the rolling noise of an axle in the band of the singing, dB, as CNOSSOS-EU reckons it (2.3.7, 2.3.8): the
/// roughness of the rail and of the wheel at the wavelength the speed turns the band into, with the contact filter of
/// the load. The transfer functions drop out of a level taken against another one.
fn rolling_level(speed: f64, axle_load: f64, tuning: &Tuning) -> f64 {
    const GRAVITY: f64 = 9.81;
    let wavelength = speed / 3.6 / tuning.band_frequency * 1000.0;
    let wheel_load = 0.5 * axle_load * GRAVITY;
    let level = |band: &Roughness| {
        let sum = 10.0_f64.powf(band.rail / 10.0) + 10.0_f64.powf(band.wheel / 10.0);
        10.0 * sum.log10() + contact_filter(band, wheel_load)
    };
    // between two bands on a logarithmic scale of the wavelength
    let upper = ROUGHNESS.iter().position(|b| b.wavelength >= wavelength);
    match upper {
        Some(0) => level(&ROUGHNESS[0]),
        None => level(&ROUGHNESS[ROUGHNESS.len() - 1]),
        Some(upper) => {
            let (lower, upper) = (&ROUGHNESS[upper - 1], &ROUGHNESS[upper]);
            let share = (wavelength / lower.wavelength).ln() / (upper.wavelength / lower.wavelength).ln();
            lerp(level(lower), level(upper), share)
        }
    }
}

/// The volume of the source of as many axles as the reference has, against that of the reference speed and load.
fn source_level(train: &Train, tuning: &Tuning) -> f64 {
    let speed = train.speed.abs();
    if speed <= tuning.speed_silent {
        return 0.0;
    }
    let load = known_load(train.axle_load, tuning);
    let level = rolling_level(speed, load, tuning)
        - rolling_level(tuning.speed_reference, tuning.load_reference, tuning);
    tuning.source_cap.min(decibels(level)) * smooth_step(tuning.speed_silent, tuning.speed_full, speed)
}

fn known_load(load: f64, tuning: &Tuning) -> f64 {
    if load > 0.0 { load } else { tuning.load_reference }
}

fn axles_share(train: &Train, tuning: &Tuning) -> f64 {
    let power = train.axles.max(0.0) / tuning.axles_reference;
    tuning.axles_cap.min(power.sqrt())
}

/// The share of the sound of a train coming in from the search distance: a little at first, ever faster as it nears.
fn fade_in(distance: f64, tuning: &Tuning) -> f64 {
    if distance >= tuning.search_distance {
        return 0.0;
    }
    if distance <= tuning.fade_far {
        return 1.0;
    }
    let covered = (tuning.search_distance - distance) / (tuning.search_distance - tuning.fade_far);
    decibels(-tuning.fade_depth * (1.0 - covered.powf(tuning.fade_power)))
}

/// What a source of the train gives at the far end of the way, taking the given share of the losses.
fn heard_level(way: &Way, train: &Train, loss_share: f64, tuning: &Tuning) -> f64 {
    if way.distance > tuning.search_distance {
        return 0.0;
    }
    let loss = tuning.decay_welded * way.distance.max(0.0)
        + tuning.loss_joint * way.joints.max(0.0)
        + tuning.loss_switch * f64::from(way.switches);
    let result = tuning.volume
        * source_level(train, tuning)
        * axles_share(train, tuning)
        * 10.0_f64.powf(-loss_share * loss / 20.0)
        * fade_in(way.distance, tuning)
        * (1.0 - closeness(way.distance, tuning));
    audible(result, tuning)
}

fn audible(volume: f64, tuning: &Tuning) -> f64 {
    if volume < tuning.audible { 0.0 } else { volume }
}

/// The volume the rail by the listener sings with for the train at the far end of the way.
fn gain(way: &Way, train: &Train, tuning: &Tuning) -> f64 {
    heard_level(way, train, 1.0, tuning)
}

/// The volume of the smacks: they lose less on the way than the singing.
fn smack_gain(way: &Way, train: &Train, tuning: &Tuning) -> f64 {
    let level = heard_level(way, train, tuning.smack_loss_share, tuning);
    audible(level * smack_share(train, tuning), tuning)
}

/// How much louder than the singing the smacks are, before the way along the rails.
fn smack_share(train: &Train, tuning: &Tuning) -> f64 {
    let speed = train.speed.abs() / tuning.speed_reference;
    let load = known_load(train.axle_load, tuning) / tuning.load_reference;
    tuning
        .smack_cap
        .min(load.powf(tuning.smack_load_exponent) * speed.powf(tuning.smack_speed_exponent))
}

/// How much of the smacks are the drawn out ones of a far train: 0 near, 1 far.
fn far_share(distance: f64, tuning: &Tuning) -> f64 {
    smooth_step(tuning.smacks_near, tuning.smacks_far, distance)
}

/// How near a train is: 0 from `near_from` out, 1 from `near_to` in.
fn closeness(distance: f64, tuning: &Tuning) -> f64 {
    1.0 - smooth_step(tuning.near_to, tuning.near_from, distance)
}

/// The volume of every part of the sound the rail by the listener gives for the train at the far end of the way.
pub(crate) fn hear(way: &Way, train: &Train, tuning: &Tuning) -> Heard {
    let smacks = smack_gain(way, train, tuning);
    // the near smacks give way to the far ones, their power kept; so do the plums, which grow quieter on the way too
    let smack_turn = FRAC_PI_2 * far_share(way.distance, tuning);
    let plum_share = smooth_step(tuning.plums_near, tuning.plums_far, way.distance);
    let plums = smacks * decibels(tuning.plums_far_level * plum_share);
    let plum_turn = FRAC_PI_2 * plum_share;
    let mut heard = Heard::default();
    heard[Part::Singing as usize] = gain(way, train, tuning);
    heard[Part::SmacksNear as usize] = smacks * smack_turn.cos();
    heard[Part::SmacksFar as usize] = smacks * smack_turn.sin();
    heard[Part::PlumsNear as usize] = plums * plum_turn.cos();
    heard[Part::PlumsFar as usize] = plums * plum_turn.sin();
    heard
}

/// How many axles a train is worth to the rail by the listener: `groups` of (metres from its near end, axles), the rail
/// taking so many dB a metre.
pub(crate) fn effective_axles(groups: impl IntoIterator<Item = (f64, f64)>, loss_per_metre: f64) -> f64 {
    groups
        .into_iter()
        .map(|(distance, axles)| axles * 10.0_f64.powf(-loss_per_metre * distance.max(0.0) / 10.0))
        .sum()
}

/// The inverse distance law of the audio, clamped.
fn inverse_distance(distance: f64, reference: f64, rolloff: f64) -> f64 {
    if reference <= 0.0 {
        return 1.0;
    }
    reference / (reference + rolloff * (distance.max(reference) - reference))
}

/// The volume a source of the singing takes in a closed cab on top of what the audio applies to every sound from the
/// outside, so that the two together take `cab_loss`. The audio takes the soundproofing twice: as the volume, and as the
/// share of the reference distance the source is heard in full within.
pub(crate) fn cab_share(soundproofing: f64, distance: f64, reference: f64, tuning: &Tuning) -> f64 {
    if soundproofing <= 0.0 || reference <= 0.0 {
        return 1.0;
    }
    let applied = soundproofing * inverse_distance(distance, reference * soundproofing, tuning.rolloff)
        / inverse_distance(distance, reference, tuning.rolloff);
    (decibels(-tuning.cab_loss) / applied).min(1.0)
}

/// The trains heard from both ways: the volumes add up as sound powers.
pub(crate) fn combine(first: &Heard, second: &Heard) -> Heard {
    std::array::from_fn(|i| first[i].hypot(second[i]))
}

fn sound_power(heard: &Heard) -> f64 {
    heard.iter().map(|v| v * v).sum()
}

/// The pitch the rail is heard with by a listener moving along it at the given speed towards the way ahead, m/s. The rail
/// stands still, so only the listener's move shifts it; each way counts with the share of the sound power it gives.
pub(crate) fn listener_pitch(
    speed_ahead: f64,
    ahead: &Heard,
    behind: &Heard,
    doppler: f64,
    tuning: &Tuning,
) -> f64 {
    let (ahead, behind) = (sound_power(ahead), sound_power(behind));
    if ahead + behind <= 0.0 || tuning.speed_of_sound <= 0.0 {
        return 1.0;
    }
    let towards = speed_ahead * (ahead - behind) / (ahead + behind);
    1.0 + doppler * towards / tuning.speed_of_sound
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The distance the audio plays the rail in full within: its range of 200 m over 16.
    const REFERENCE: f64 = 12.5;

    fn welded(distance: f64) -> Way {
        Way {
            distance,
            ..Way::default()
        }
    }

    fn way(distance: f64, joints: f64, switches: u32) -> Way {
        Way {
            distance,
            joints,
            switches,
        }
    }

    fn train(speed: f64, axle_load: f64, axles: f64) -> Train {
        Train {
            speed,
            axle_load,
            axles,
        }
    }

    fn running(speed: f64) -> Train {
        train(speed, 20.0, 4.0)
    }

    fn tuning() -> Tuning {
        Tuning::default()
    }

    fn sung(way: Way, train: Train) -> f64 {
        gain(&way, &train, &tuning())
    }

    fn smacked(way: Way, train: Train) -> f64 {
        smack_gain(&way, &train, &tuning())
    }

    #[track_caller]
    fn close(value: f64, expected: f64, epsilon: f64) {
        // the relative tolerance of doctest::Approx
        let limit = epsilon * (1.0 + expected.abs());
        assert!((value - expected).abs() < limit, "{value} is not {expected}");
    }

    const EXACT: f64 = 1.2e-5;

    #[test]
    fn the_farther_the_quieter() {
        let [near, middle, far] = [200.0, 400.0, 700.0].map(|d| sung(welded(d), running(100.0)));
        assert!(near > middle && middle > far && far > 0.0);
    }

    #[test]
    fn joints_and_switches_take_a_part() {
        let plain = sung(welded(500.0), running(100.0));
        let jointed = sung(way(500.0, 5.0, 0), running(100.0));
        assert!(jointed < plain);
        assert!(sung(way(500.0, 0.0, 2), running(100.0)) < plain);
        let loss = 5.0 * tuning().loss_joint;
        close(jointed, plain * 10.0_f64.powf(-loss / 20.0), EXACT);
        // a jointed line carries the sound a much shorter way than a welded one
        assert!(sung(welded(1000.0), running(100.0)) > 0.0);
        assert_eq!(sung(way(1000.0, 40.0, 0), running(100.0)), 0.0);
        // a heavy, fast train on a welded line is heard from 2 km
        assert!(sung(welded(2000.0), train(160.0, 20.0, 40.0)) > 0.0);
        assert_eq!(sung(welded(2000.0), running(100.0)), 0.0);
    }

    #[test]
    fn a_faster_train_sings_louder_and_a_crawling_one_not_at_all() {
        for speed in [0.0, 20.0, 50.0] {
            assert_eq!(sung(welded(500.0), running(speed)), 0.0);
        }
        assert!(sung(welded(500.0), running(60.0)) > 0.0);
        assert!(sung(welded(500.0), running(80.0)) < sung(welded(500.0), running(120.0)));
        assert_eq!(
            sung(welded(500.0), running(-80.0)),
            sung(welded(500.0), running(80.0))
        );
    }

    /// dB against 4 axles of 20 t at 100 km/h.
    fn level(speed: f64, axle_load: f64) -> f64 {
        let near = welded(0.5 * tuning().fade_far);
        20.0 * (sung(near, train(speed, axle_load, 4.0)) / sung(near, running(100.0))).log10()
    }

    #[test]
    fn the_speed_gives_the_volume_as_cnossos_does() {
        close(level(160.0, 20.0), 6.38, 0.01);
        close(level(200.0, 20.0), 8.45, 0.01);
        close(level(160.0, 20.0), 30.0 * 1.6_f64.log10(), 0.06);
        close(level(60.0, 20.0), -12.3, 0.01);
        close(level(80.0, 20.0), -3.6, 0.02);
        let near = welded(0.5 * tuning().fade_far);
        let capped = sung(near, running(100.0)) * tuning().source_cap;
        close(sung(near, running(1000.0)), capped, EXACT);
    }

    #[test]
    fn a_heavier_axle_sings_a_little_quieter() {
        close(level(100.0, 12.0), 1.94, 0.01);
        close(level(100.0, 22.5), -0.07, 0.05);
        assert!(level(200.0, 12.0) - level(200.0, 20.0) < level(100.0, 12.0) - level(100.0, 20.0));
        let unknown = sung(welded(500.0), train(100.0, 0.0, 4.0));
        assert_eq!(unknown, sung(welded(500.0), running(100.0)));
    }

    #[test]
    fn every_axle_adds_as_a_sound_power() {
        let sung = |axles| sung(welded(500.0), train(100.0, 20.0, axles));
        close(sung(16.0), 2.0 * sung(4.0), EXACT);
        close(sung(1000.0), tuning().axles_cap * sung(4.0), EXACT);
        let groups = [(0.0, 4.0), (100.0, 4.0)];
        close(effective_axles(groups, 0.0), 8.0, EXACT);
        close(
            effective_axles(groups, 0.04),
            4.0 + 4.0 * 10.0_f64.powf(-0.4),
            EXACT,
        );
        assert_eq!(effective_axles([], 0.04), 0.0);
    }

    #[test]
    fn the_distance_law_is_that_of_the_audio() {
        let rolloff = tuning().rolloff;
        assert_eq!(rolloff, f64::from(crate::spatial::ROLLOFF));
        assert_eq!(tuning().speed_of_sound as f32, crate::spatial::SPEED_OF_SOUND);
        for (times, expected) in [(0.5, 1.0), (1.0, 1.0), (2.0, 1.0 / 2.75), (4.0, 1.0 / 6.25)] {
            close(
                inverse_distance(times * REFERENCE, REFERENCE, rolloff),
                expected,
                EXACT,
            );
        }
        close(inverse_distance(4.0 * REFERENCE, REFERENCE, 1.0), 0.25, EXACT);
    }

    #[test]
    fn a_closed_cab_takes_its_loss_the_soundproofing_included() {
        let strong = 0.2_f64.sqrt();
        let rolloff = tuning().rolloff;
        for times in [0.25, 0.6, 1.0, 2.0, 100.0] {
            let distance = times * REFERENCE;
            let applied = strong * inverse_distance(distance, strong * REFERENCE, rolloff)
                / inverse_distance(distance, REFERENCE, rolloff);
            close(
                cab_share(strong, distance, REFERENCE, &tuning()) * applied,
                0.1,
                EXACT,
            );
        }
        let level = |times| 20.0 * cab_share(strong, times * REFERENCE, REFERENCE, &tuning()).log10();
        close(level(0.25), -13.0, 0.01);
        close(level(1.0), -3.0, 0.02);
        close(level(1000.0), -6.0, 0.02);
        assert_eq!(cab_share(0.01, 4.0 * REFERENCE, REFERENCE, &tuning()), 1.0);
        assert_eq!(cab_share(0.0, 4.0 * REFERENCE, REFERENCE, &tuning()), 1.0);
    }

    #[test]
    fn the_smacks_grow_faster_than_the_singing() {
        let share = |speed, load| smack_share(&train(speed, load, 4.0), &tuning());
        close(share(100.0, 20.0), 1.0, EXACT);
        assert!(share(100.0, 3.5) < share(100.0, 12.0));
        assert!(share(60.0, 20.0) < share(120.0, 20.0));
        assert_eq!(share(400.0, 100.0), tuning().smack_cap);
    }

    #[test]
    fn the_smacks_of_a_far_train_are_drawn_out() {
        assert_eq!(far_share(300.0, &tuning()), 0.0);
        assert_eq!(far_share(1600.0, &tuning()), 1.0);
        let between = far_share(950.0, &tuning());
        assert!(between > 0.0 && between < 1.0);
    }

    #[test]
    fn near_the_train_nothing_is_heard() {
        let sung = |distance| sung(welded(distance), running(100.0));
        assert!(sung(60.0) > 0.0);
        assert!(sung(40.0) < sung(60.0));
        for distance in [0.0, 10.0, 15.0, 20.0] {
            let heard = hear(&welded(distance), &train(160.0, 22.5, 4.0), &tuning());
            assert_eq!(heard, Heard::default());
        }
    }

    #[test]
    fn a_moving_listener_hears_the_pitch_shifted() {
        let none = Heard::default();
        let near = hear(&welded(300.0), &running(120.0), &tuning());
        let pitch = |speed, ahead, behind, factor| listener_pitch(speed, ahead, behind, factor, &tuning());
        assert_eq!(pitch(0.0, &near, &none, 0.25), 1.0);
        assert_eq!(pitch(30.0, &none, &none, 0.25), 1.0);
        let speed = 100.0 / 3.6;
        let shift = 0.25 * speed / 343.3;
        close(pitch(speed, &near, &none, 0.25), 1.0 + shift, EXACT);
        close(pitch(-speed, &near, &none, 0.25), 1.0 - shift, EXACT);
        close(pitch(speed, &none, &near, 0.25), 1.0 - shift, EXACT);
        close(pitch(speed, &near, &none, 1.0), 1.0 + 4.0 * shift, EXACT);
        assert_eq!(pitch(speed, &near, &none, 0.0), 1.0);
        close(pitch(speed, &near, &near, 0.25), 1.0, EXACT);
        let far = hear(&welded(600.0), &running(120.0), &tuning());
        let (a, b) = (sound_power(&near), sound_power(&far));
        let share = (a - b) / (a + b);
        assert!(share > 0.0);
        close(pitch(speed, &near, &far, 0.25), 1.0 + shift * share, EXACT);
    }

    #[test]
    fn the_plums_of_a_far_train_are_quieter() {
        let near = hear(&welded(60.0), &running(120.0), &tuning());
        let far = hear(&welded(1000.0), &running(120.0), &tuning());
        assert!(near[Part::PlumsFar as usize].abs() < 1e-12);
        assert!(far[Part::PlumsNear as usize].abs() < 1e-12);
        let smacks = far[Part::SmacksNear as usize].hypot(far[Part::SmacksFar as usize]);
        close(far[Part::PlumsFar as usize], smacks * 10.0_f64.powf(-0.5), EXACT);
    }

    #[test]
    fn the_sound_comes_in_ever_faster() {
        let t = tuning();
        assert_eq!(sung(welded(2501.0), running(200.0)), 0.0);
        assert_eq!(smacked(welded(2501.0), running(200.0)), 0.0);
        let coming = smacked(welded(0.5 * (t.fade_far + t.search_distance)), running(200.0));
        assert!(coming > 0.0 && coming < smacked(welded(t.fade_far), running(200.0)));
        let level = |d| 20.0 * smacked(welded(d), train(200.0, 30.0, 4.0)).log10();
        let first = level(t.search_distance - 250.0) - level(t.search_distance - 50.0);
        let last = level(t.fade_far) - level(t.fade_far + 200.0);
        assert!(last > 2.0 * first);
        assert!(level(t.fade_far) - level(t.fade_far + 1.0) < 0.2);
    }

    #[test]
    fn the_smacks_come_out_of_the_singing_from_farther_away() {
        let ratio = |d| smacked(welded(d), running(130.0)) / sung(welded(d), running(130.0));
        assert!(ratio(90.0) > ratio(60.0));
        let t = tuning();
        let expected = 10.0_f64.powf((1.0 - t.smack_loss_share) * t.decay_welded * 30.0 / 20.0);
        close(ratio(90.0) / ratio(60.0), expected, EXACT);
        let (far, light) = (way(450.0, 0.0, 12), train(130.0, 12.0, 4.0));
        assert_eq!(sung(far, light), 0.0);
        assert!(smacked(far, light) > 0.0);
    }

    #[test]
    fn the_two_ways_add_up_as_sound_powers() {
        let both = combine(&[0.3, 0.6, 0.0, 0.0, 0.0], &[0.4, 0.8, 0.0, 0.0, 0.0]);
        close(both[0], 0.5, EXACT);
        close(both[1], 1.0, EXACT);
        assert_eq!(combine(&Heard::default(), &Heard::default())[0], 0.0);
    }
}

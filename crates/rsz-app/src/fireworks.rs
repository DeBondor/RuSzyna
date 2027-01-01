// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/fireworks.cpp, world/fireworks.h, world/fireworksschedule.h
//! The fireworks of the New Year's Eve: from 23:45 on the 31st of December slowly more and more shells go up around the player, the most
//! from 23:58 to 00:02, then fewer until 00:07. A burst is heard as late as the sound needs to come from it.
//!
//! Every machine makes its own, for nothing in the world goes by them. Outside of these minutes two numbers are compared and nothing else
//! is done.

use rsz_core::glam::DVec3;
use rsz_core::{Frame, Rng};
use rsz_render::fireworks::{Shell, ShellKind};
use rsz_weather::Date;

use crate::world::scene::Scene;

const DAY: f64 = 86_400.0;
/// The show, seconds from midnight: its first shells, the minutes with the most of them, its end.
const START: f64 = -15.0 * 60.0;
const PEAK_START: f64 = -2.0 * 60.0;
const PEAK_END: f64 = 2.0 * 60.0;
const END: f64 = 7.0 * 60.0;
/// Shells let off in a second: the first and the last ones, and the most.
const FEWEST: f64 = 0.04;
const MOST: f64 = 12.0;

/// How far from the camera shells are let off, metres.
const NEAREST: f64 = 300.0;
const FARTHEST: f64 = 2200.0;
/// The chance of a shell from a new place, and how many go from a place.
const NEW_SITE: f64 = 0.35;
const SITE_SHELLS: [f64; 2] = [2.0, 14.0];
/// Of the smallest calibre and of the largest: seconds up to the burst, its height and its radius in metres.
const RISE: [f64; 2] = [1.7, 3.4];
const HEIGHT: [f64; 2] = [70.0, 230.0];
const RADIUS: [f64; 2] = [25.0, 95.0];
/// Seconds after the burst its last sparks are gone.
const AFTERGLOW: f32 = 6.0;
const MOST_IN_AIR: usize = 128;

/// Metres a second.
const SPEED_OF_SOUND: f64 = 335.0;
/// How far a shell is heard as it goes up, metres; a burst farther than the second one is a distant one.
const LAUNCH_RANGE: f64 = 900.0;
const DISTANT_FROM: f64 = 1200.0;

/// The ball of sparks is the commonest.
const KINDS: [ShellKind; 10] = [
    ShellKind::Peony,
    ShellKind::Peony,
    ShellKind::Peony,
    ShellKind::Chrysanthemum,
    ShellKind::Chrysanthemum,
    ShellKind::Willow,
    ShellKind::Ring,
    ShellKind::Crackle,
    ShellKind::Crackle,
    ShellKind::Palm,
];

/// The moment of the show, seconds from midnight, below 0 before it. `None` outside of it.
pub fn moment_at(date: Date, seconds: f64) -> Option<f64> {
    match (date.month, date.day) {
        (12, 31) if seconds >= START + DAY => Some(seconds - DAY),
        (1, 1) if seconds < END => Some(seconds),
        _ => None,
    }
}

/// Shells let off in a second at a moment, on the average.
pub fn shells_per_second(moment: f64) -> f64 {
    if !(START..END).contains(&moment) {
        return 0.0;
    }
    // 0 at the ends of the show, 1 at its peak
    let grows = (moment - START) / (PEAK_START - START);
    let fades = (END - moment) / (END - PEAK_END);
    let share = grows.min(fades).min(1.0);
    // few of them for long, most of the growth just before the peak
    FEWEST + (MOST - FEWEST) * share.powi(3)
}

/// What is heard of a shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bang {
    /// It goes up.
    Launch,
    /// It bursts.
    Burst,
    /// It bursts into flashes.
    Crackle,
    /// It bursts far away.
    Distant,
}

/// A sound which has come to the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    /// What it is.
    pub bang: Bang,
    /// Where it comes from.
    pub place: DVec3,
}

/// A place shells are let off at, one after another.
#[derive(Clone, Copy, Debug)]
struct Site {
    place: DVec3,
    left: u32,
}

/// The show.
#[derive(Clone, Debug)]
pub struct Show {
    shells: Vec<Shell>,
    sites: Vec<Site>,
    /// Sounds on their way, with the seconds left to them.
    echoes: Vec<(Heard, f64)>,
    heard: Vec<Heard>,
    /// The next shell goes when those expected since the last one come to it.
    due: f64,
    rng: Rng,
}

impl Show {
    /// Nothing is in the air yet.
    pub fn new(seed: u64) -> Self {
        Self {
            shells: Vec::new(),
            sites: Vec::new(),
            echoes: Vec::new(),
            heard: Vec::new(),
            due: 1.0,
            rng: Rng::named(seed, "fireworks"),
        }
    }

    /// The shells in the air.
    pub fn shells(&self) -> &[Shell] {
        &self.shells
    }

    /// What has come to the ears since this was asked last.
    pub fn take_heard(&mut self) -> Vec<Heard> {
        std::mem::take(&mut self.heard)
    }

    /// Goes on by `dt` seconds of the world, seen from `camera`.
    pub fn go_on(&mut self, scene: &Scene, camera: DVec3, dt: f64) {
        let moment = moment_at(scene.weather.date, scene.weather.seconds);
        if moment.is_none() && self.shells.is_empty() && self.echoes.is_empty() {
            return;
        }
        // around the train of the player while the camera is near it
        let player = scene.player.as_ref();
        let of_train = player
            .filter(|player| matches!(player.frame, Frame::Vehicle(_)))
            .and_then(|player| scene.pose(player.frame))
            .map(|pose| pose.position)
            .filter(|train| train.distance(camera) < FARTHEST);
        self.step(moment, camera, of_train.unwrap_or(camera), dt);
    }

    fn step(&mut self, moment: Option<f64>, camera: DVec3, middle: DVec3, dt: f64) {
        for shell in &mut self.shells {
            shell.age += dt as f32;
        }
        self.shells.retain(|shell| shell.age <= shell.rise + AFTERGLOW);
        for (_, left) in &mut self.echoes {
            *left -= dt;
        }
        let come = self.echoes.extract_if(.., |(_, left)| *left <= 0.0);
        self.heard.extend(come.map(|(heard, _)| heard));
        // without anybody to play them
        self.heard.truncate(MOST_IN_AIR);
        let Some(moment) = moment else { return };
        self.due -= shells_per_second(moment) * dt;
        while self.due <= 0.0 {
            if self.shells.len() < MOST_IN_AIR {
                self.let_off(camera, middle);
            }
            // they go independently of each other
            self.due -= self.rng.unit().max(1e-6).ln();
        }
    }

    fn let_off(&mut self, camera: DVec3, middle: DVec3) {
        let rng = &mut self.rng;
        self.sites.retain(|site| {
            let distance = site.place.distance(camera);
            site.left > 0 && (0.5 * NEAREST..=FARTHEST).contains(&distance)
        });
        if self.sites.is_empty() || rng.unit() < NEW_SITE {
            let angle = rng.range(0.0, std::f64::consts::TAU);
            // evenly by the distance, so that not most of them are far away and small
            let distance = rng.range(NEAREST, FARTHEST);
            self.sites.push(Site {
                place: middle + DVec3::new(angle.cos(), 0.0, angle.sin()) * distance,
                left: rng.range(SITE_SHELLS[0], SITE_SHELLS[1]) as u32,
            });
        }
        let chosen = (rng.unit() * self.sites.len() as f64) as usize;
        let Some(site) = self.sites.get_mut(chosen) else {
            return;
        };
        site.left = site.left.saturating_sub(1);
        // small ones are commoner
        let calibre = rng.unit().powf(1.5);
        let of = |[small, large]: [f64; 2]| small + (large - small) * calibre;
        let shell = Shell {
            origin: site.place,
            seed: rng.next_u64() as u32,
            kind: KINDS[(rng.unit() * KINDS.len() as f64) as usize % KINDS.len()],
            rise: of(RISE) as f32,
            height: (of(HEIGHT) * rng.range(0.85, 1.15)) as f32,
            radius: of(RADIUS) as f32,
            age: 0.0,
        };
        self.shells.push(shell);

        let mut tell = |bang, place: DVec3, after: f64| {
            let way = place.distance(camera) / SPEED_OF_SOUND;
            self.echoes.push((Heard { bang, place }, after + way));
        };
        if shell.origin.distance(camera) < LAUNCH_RANGE {
            tell(Bang::Launch, shell.origin, 0.0);
        }
        let burst = shell.origin + DVec3::Y * f64::from(shell.height);
        let bang = if burst.distance(camera) > DISTANT_FROM {
            Bang::Distant
        } else if shell.kind == ShellKind::Crackle {
            Bang::Crackle
        } else {
            Bang::Burst
        };
        tell(bang, burst, shell.rise.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(hour: f64, minute: f64) -> f64 {
        hour * 3600.0 + minute * 60.0
    }

    fn day(month: u8, day: u8) -> Date {
        Date {
            year: 2026,
            month,
            day,
        }
    }

    // both after tests/unit/test_fireworks.cpp of the original
    #[test]
    fn only_in_the_night_of_the_new_years_eve() {
        let eve = |seconds| moment_at(day(12, 31), seconds);
        let new_year = |seconds| moment_at(day(1, 1), seconds);
        assert_eq!(eve(clock(23.0, 44.0) + 59.9), None);
        assert_eq!(eve(clock(23.0, 45.0)), Some(-900.0));
        assert_eq!(new_year(0.0), Some(0.0));
        assert_eq!(new_year(clock(0.0, 6.0) + 59.0), Some(419.0));
        assert_eq!(new_year(clock(0.0, 7.0)), None);
        // the same hours of other days, and the two days the other way round
        for (date, seconds) in [
            (day(12, 30), clock(23.0, 58.0)),
            (day(1, 2), clock(0.0, 1.0)),
            (day(1, 31), clock(23.0, 58.0)),
            (day(12, 1), clock(0.0, 1.0)),
            (day(1, 1), clock(23.0, 58.0)),
            (day(12, 31), clock(0.0, 1.0)),
        ] {
            assert_eq!(moment_at(date, seconds), None, "{date:?} {seconds}");
        }
    }

    #[test]
    fn slowly_more_the_most_around_midnight_and_fewer_after_it() {
        let at = |minutes: f64| shells_per_second(minutes * 60.0);
        assert_eq!((at(-16.0), at(7.0)), (0.0, 0.0));
        assert!((at(-15.0) - FEWEST).abs() < 1e-9);
        assert!(at(-10.0) > at(-15.0) && at(-10.0) < 0.1 * MOST);
        assert!(at(-5.0) > at(-10.0) && at(-3.0) < MOST);
        for minutes in [-2.0, 0.0, 2.0] {
            assert!((at(minutes) - MOST).abs() < 1e-9);
        }
        assert!(at(4.0) < MOST && at(6.0) < at(4.0) && at(6.0) > 0.0);
    }

    #[test]
    fn a_burst_is_heard_as_late_as_its_sound_comes() {
        let mut show = Show::new(1);
        let camera = DVec3::new(5000.0, 200.0, -700.0);
        show.let_off(camera, camera);
        let shell = show.shells()[0];
        assert!((NEAREST - 1e-6..FARTHEST).contains(&shell.origin.distance(camera)));
        assert!((1.7..=3.4).contains(&shell.rise) && (25.0..=95.0).contains(&shell.radius));
        let burst = shell.origin + DVec3::Y * f64::from(shell.height);
        let due = f64::from(shell.rise) + burst.distance(camera) / SPEED_OF_SOUND;
        show.step(None, camera, camera, due - 0.01);
        let before = show.take_heard();
        assert!(
            before.iter().all(|heard| heard.bang == Bang::Launch),
            "{before:?}"
        );
        show.step(None, camera, camera, 0.02);
        let now = show.take_heard();
        assert_eq!(now.len(), 1);
        assert_eq!(now[0].place, burst);
        assert_ne!(now[0].bang, Bang::Launch);
    }

    #[test]
    fn the_clock_of_the_scenery_lights_them_and_puts_them_out() {
        let mut scene = Scene::default();
        let mut show = Show::new(2);
        let mut after_a_minute = |date: Date, seconds: f64| {
            (scene.weather.date, scene.weather.seconds) = (date, seconds);
            (0..600).for_each(|_| show.go_on(&scene, DVec3::ZERO, 0.1));
            (show.shells().len(), show.take_heard().len())
        };
        let (shells, heard) = after_a_minute(day(12, 30), clock(23.0, 59.0));
        assert_eq!((shells, heard), (0, 0), "a day too early");
        let (shells, heard) = after_a_minute(day(12, 31), clock(23.0, 59.0));
        assert!(shells > 30 && heard > 30, "{shells} {heard}");
        let (shells, _) = after_a_minute(day(1, 1), clock(0.0, 8.0));
        assert_eq!(shells, 0);
    }

    #[test]
    fn a_minute_of_the_peak_has_hundreds_and_all_burn_out() {
        let mut show = Show::new(3);
        let camera = DVec3::ZERO;
        let (mut most, mut let_off) = (0, 0);
        for _ in 0..3600 {
            let old = show.shells().len();
            let gone = show
                .shells()
                .iter()
                .filter(|shell| shell.age + 1.0 / 60.0 > shell.rise + AFTERGLOW);
            let gone = gone.count();
            show.step(Some(0.0), camera, camera, 1.0 / 60.0);
            let_off += show.shells().len() + gone - old;
            most = most.max(show.shells().len());
        }
        // 12 a second
        assert!((600..840).contains(&let_off), "{let_off}");
        assert!(most <= MOST_IN_AIR && most > 60, "{most}");
        show.step(None, camera, camera, 20.0);
        assert!(show.shells().is_empty() && show.echoes.is_empty());
        // where the clock stands outside of the show nothing begins
        show.take_heard();
        show.step(None, camera, camera, 20.0);
        assert!(show.shells().is_empty() && show.take_heard().is_empty());
    }
}

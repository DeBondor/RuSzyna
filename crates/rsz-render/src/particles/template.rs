// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/particles.cpp, rendering/particles.h
//! What comes out of a source: how many particles, how they start and how they change. Smoke is described in the files
//! `data/smokesource_*.txt` of the content; the looks which have none are here.

use glam::Vec3;
use rsz_text::{Breaks, Case, Diagnostics, NoFiles, Reader};

/// A particle never lives longer than this, seconds, whatever its description says.
pub(crate) const LONGEST: f32 = 120.0;

/// How a number of a particle changes, and what it keeps between.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    /// In a second.
    pub step: f32,
    /// The least it gets to.
    pub min: f32,
    /// The most it gets to.
    pub max: f32,
}

impl Default for Change {
    fn default() -> Self {
        Self {
            step: 0.0,
            min: f32::MIN,
            max: f32::MAX,
        }
    }
}

/// What a particle looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    /// A soft ball of smoke, steam, dust or powdery snow.
    #[default]
    Puff,
    /// A leaf which tumbles down and stays lying.
    Leaf,
    /// Something which glows and leaves a streak. Its opacity is its heat.
    Spark,
}

/// The description of a source. Ranges are from the least to the most.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmitterTemplate {
    /// Particles in a second.
    pub spawn_rate: f32,
    /// Angle between the way they start and the axis of the source, degrees.
    pub inclination: [f32; 2],
    /// Speed at the start, metres per second.
    pub velocity: [f32; 2],
    /// Width at the start, metres.
    pub size: [f32; 2],
    /// Opacity at the start.
    pub opacity: [f32; 2],
    /// Colour in white light, linear.
    pub colour: Vec3,
    /// How the width changes.
    pub size_change: Change,
    /// How the opacity changes. A particle is gone when it gets to 0.
    pub opacity_change: Change,
    /// The speed upwards it has after a while in still air. `None`: smoke as the original had it from the first, which slows down in
    /// cold and in damp air.
    pub terminal_velocity: Option<f32>,
    /// How fast it gets to that speed: the share of the rest in a second is `1 - exp(-drag)`.
    pub drag: f32,
    /// Metres it grows by on each metre of its way.
    pub spread: f32,
    /// Seconds until it is wholly there.
    pub fade_in: f32,
    /// What it looks like. The files know puffs only.
    pub shape: Shape,
    /// What its light is multiplied by.
    pub brightness: f32,
}

impl Default for EmitterTemplate {
    /// What a file says which says nothing.
    fn default() -> Self {
        Self {
            spawn_rate: 0.0,
            inclination: [0.0; 2],
            velocity: [1.0; 2],
            size: [1.0; 2],
            opacity: [1.0; 2],
            colour: Vec3::splat(16.0 / 255.0),
            size_change: Change::default(),
            opacity_change: Change::default(),
            terminal_velocity: None,
            drag: 1.0,
            spread: 0.0,
            fade_in: 0.0,
            shape: Shape::Puff,
            brightness: 1.0,
        }
    }
}

const fn change(step: f32, min: f32, max: f32) -> Change {
    Change { step, min, max }
}

/// A puff in which only what differs has to be said.
const PUFF: EmitterTemplate = EmitterTemplate {
    spawn_rate: 40.0,
    inclination: [0.0, 15.0],
    velocity: [1.0, 2.0],
    size: [0.4, 0.8],
    opacity: [0.3, 0.6],
    colour: Vec3::splat(0.9),
    size_change: change(0.5, 0.05, 10.0),
    opacity_change: change(-0.2, 0.0, 1.0),
    terminal_velocity: Some(0.4),
    drag: 1.0,
    spread: 0.1,
    fade_in: 0.05,
    shape: Shape::Puff,
    brightness: 1.0,
};

const SPARK: EmitterTemplate = EmitterTemplate {
    spawn_rate: 150.0,
    inclination: [50.0, 95.0],
    velocity: [2.0, 6.0],
    size: [0.004, 0.009],
    opacity: [0.7, 1.0],
    opacity_change: change(-1.8, 0.0, 1.0),
    // 3.5 a second of drag against the gravity, as the sparks of the original have it
    terminal_velocity: Some(-2.8),
    drag: 3.5,
    size_change: change(0.0, 0.0, 1.0),
    spread: 0.0,
    fade_in: 0.0,
    shape: Shape::Spark,
    ..PUFF
};

/// Looks which have no file. Emitters of the application may take them as they are, with a rate, an opacity and a speed by what
/// goes on.
impl EmitterTemplate {
    /// Steam out of a chimney or a safety valve.
    pub const STEAM: Self = Self {
        spawn_rate: 45.0,
        velocity: [3.0, 6.0],
        size: [0.5, 0.9],
        opacity: [0.35, 0.6],
        colour: Vec3::splat(0.95),
        size_change: change(1.3, 0.05, 9.0),
        opacity_change: change(-0.15, 0.0, 1.0),
        terminal_velocity: Some(0.6),
        drag: 0.9,
        spread: 0.12,
        ..PUFF
    };
    /// Steam in a jet: cylinder cocks, a leaking heating hose, a whistle. Give the emitter an axis.
    pub const STEAM_JET: Self = Self {
        spawn_rate: 60.0,
        inclination: [0.0, 12.0],
        velocity: [8.0, 14.0],
        size: [0.12, 0.25],
        opacity: [0.35, 0.55],
        colour: Vec3::splat(0.95),
        size_change: change(0.9, 0.05, 3.0),
        opacity_change: change(-0.45, 0.0, 1.0),
        terminal_velocity: Some(0.3),
        drag: 2.5,
        spread: 0.15,
        ..PUFF
    };
    /// Smoke of coal. How black it is, is a matter of [`Emitter::colour`](super::Emitter::colour) and the opacity.
    pub const COAL_SMOKE: Self = Self {
        velocity: [3.0, 6.0],
        size: [0.6, 1.0],
        opacity: [0.3, 0.6],
        colour: Vec3::splat(0.09),
        size_change: change(0.9, 0.05, 14.0),
        opacity_change: change(-0.07, 0.0, 1.0),
        terminal_velocity: Some(0.8),
        drag: 0.6,
        ..PUFF
    };
    /// Glowing cinders out of the chimney of a steam locomotive.
    pub const CINDERS: Self = Self {
        spawn_rate: 25.0,
        inclination: [0.0, 20.0],
        velocity: [5.0, 11.0],
        opacity_change: change(-0.65, 0.0, 1.0),
        terminal_velocity: Some(-1.2),
        drag: 1.2,
        ..SPARK
    };
    /// Dust off the brake blocks, at a wheel.
    pub const BRAKE_DUST: Self = Self {
        spawn_rate: 14.0,
        inclination: [50.0, 90.0],
        velocity: [0.2, 0.8],
        size: [0.15, 0.3],
        opacity: [0.06, 0.16],
        colour: Vec3::new(0.27, 0.22, 0.18),
        size_change: change(0.45, 0.05, 1.8),
        opacity_change: change(-0.07, 0.0, 1.0),
        terminal_velocity: Some(-0.05),
        drag: 1.5,
        ..PUFF
    };
    /// Sparks off a wheel which is braked hard, slides, or grinds against the rail.
    pub const WHEEL_SPARKS: Self = SPARK;
    /// Leaves whirled up from the track.
    pub const LEAVES: Self = Self {
        spawn_rate: 45.0,
        inclination: [15.0, 70.0],
        velocity: [1.0, 3.2],
        size: [0.05, 0.09],
        opacity: [1.0, 1.0],
        colour: Vec3::new(0.42, 0.20, 0.05),
        size_change: change(0.0, 0.0, 1.0),
        opacity_change: change(-0.12, 0.0, 1.0),
        terminal_velocity: Some(-0.9),
        drag: 1.8,
        spread: 0.0,
        fade_in: 0.0,
        shape: Shape::Leaf,
        ..PUFF
    };
    /// Dust of dry ballast and earth behind a fast train.
    pub const TRACK_DUST: Self = Self {
        spawn_rate: 10.0,
        inclination: [55.0, 85.0],
        velocity: [0.4, 1.4],
        size: [0.5, 1.0],
        opacity: [0.05, 0.14],
        colour: Vec3::new(0.46, 0.39, 0.30),
        size_change: change(0.7, 0.05, 4.0),
        opacity_change: change(-0.02, 0.0, 1.0),
        terminal_velocity: Some(-0.03),
        drag: 0.7,
        spread: 0.2,
        fade_in: 0.3,
        ..PUFF
    };
    /// Water the wheels throw up from wet rails.
    pub const SPRAY: Self = Self {
        spawn_rate: 16.0,
        inclination: [45.0, 80.0],
        velocity: [0.6, 1.8],
        size: [0.4, 0.8],
        opacity: [0.03, 0.08],
        colour: Vec3::splat(0.85),
        size_change: change(0.8, 0.05, 2.6),
        opacity_change: change(-0.045, 0.0, 1.0),
        terminal_velocity: Some(-0.35),
        drag: 1.2,
        spread: 0.2,
        fade_in: 0.2,
        ..PUFF
    };
    /// The powder a train whirls up under and beside it (`particle_manager::insert_snow_wake`).
    pub const SNOW_POWDER: Self = Self {
        spawn_rate: 90.0,
        inclination: [60.0, 88.0],
        velocity: [0.5, 1.6],
        size: [0.5, 0.9],
        opacity: [0.035, 0.08],
        colour: Vec3::ONE,
        size_change: change(0.5, 0.05, 2.6),
        opacity_change: change(-0.03, 0.0, 1.0),
        terminal_velocity: Some(-0.05),
        drag: 0.6,
        spread: 0.25,
        fade_in: 0.3,
        // fine ice scatters more of the light than smoke does
        brightness: 1.4,
        ..PUFF
    };
    /// The cloud of snow which hangs behind a train. The original draws it as fog.
    pub const SNOW_CLOUD: Self = Self {
        spawn_rate: 7.0,
        inclination: [35.0, 75.0],
        velocity: [0.6, 1.6],
        size: [1.6, 2.6],
        opacity: [0.06, 0.12],
        size_change: change(0.55, 0.05, 7.0),
        opacity_change: change(-0.012, 0.0, 1.0),
        terminal_velocity: Some(0.06),
        fade_in: 0.8,
        ..Self::SNOW_POWDER
    };

    /// The file of a source named in a model or a scenery: `smokesource_x` is in `data/smokesource_x.txt`.
    pub fn file(name: &str) -> String {
        format!("data/{}.txt", name.to_ascii_lowercase())
    }

    /// Reads the text of such a file. What is unknown in it is left out, as the original does it; a number which isn't one is told of.
    pub fn parse(name: &str, text: &str, diagnostics: &Diagnostics) -> Self {
        let mut reader = Reader::from_text(&NoFiles, "", name, text, diagnostics).keep_includes();
        Self::read(&mut reader)
    }

    /// Reads a description up to its closing bracket or the end of the text.
    pub fn read(reader: &mut Reader<'_>) -> Self {
        let mut template = Self::default();
        let number = |reader: &mut Reader<'_>, what: &str| {
            reader
                .read_with::<f32>(&Breaks::VECTORS, what)
                .filter(|number| number.is_finite())
                .unwrap_or(0.0)
        };
        loop {
            // the opening bracket is taken for a key nobody knows
            let key = match reader.token_with(&Breaks::VECTORS, Case::Lower) {
                Some(token) if token.text != "}" => token.text.to_owned(),
                _ => break,
            };
            match key.as_str() {
                "spawn_rate:" => template.spawn_rate = number(reader, "the particles in a second"),
                "initializer:" => template.read_start(reader),
                "size_change:" => template.size_change.read(reader),
                "opacity_change:" => template.opacity_change.read(reader),
                "terminal_velocity:" => {
                    template.terminal_velocity = Some(number(reader, "the speed after a while"));
                }
                "drag:" => template.drag = number(reader, "the drag").max(0.0),
                "spread:" => template.spread = number(reader, "the spread").max(0.0),
                "fade_in:" => template.fade_in = number(reader, "the time to show up").max(0.0),
                _ => {}
            }
        }
        template.checked()
    }

    fn read_start(&mut self, reader: &mut Reader<'_>) {
        block(reader, |reader, key| {
            let (range, end) = match key {
                "min_inclination:" => (&mut self.inclination, 0),
                "max_inclination:" => (&mut self.inclination, 1),
                "min_velocity:" => (&mut self.velocity, 0),
                "max_velocity:" => (&mut self.velocity, 1),
                "min_size:" => (&mut self.size, 0),
                "max_size:" => (&mut self.size, 1),
                "min_opacity:" => (&mut self.opacity, 0),
                "max_opacity:" => (&mut self.opacity, 1),
                "color:" => {
                    let colour = reader.vec3("the colour").unwrap_or_default();
                    self.colour = (colour.as_vec3() / 255.0).clamp(Vec3::ZERO, Vec3::ONE);
                    return;
                }
                _ => return,
            };
            range[end] = reader.read_with(&Breaks::VECTORS, key).unwrap_or(0.0);
        });
    }

    /// With each number in a range the simulation can work with.
    pub(crate) fn checked(mut self) -> Self {
        let sane = |value: f32, low: f32, high: f32| {
            if value.is_nan() {
                low.max(0.0)
            } else {
                value.clamp(low, high)
            }
        };
        self.spawn_rate = sane(self.spawn_rate, 0.0, 10_000.0);
        for (range, low, high) in [
            (&mut self.inclination, -360.0, 360.0),
            (&mut self.velocity, -200.0, 200.0),
            (&mut self.size, 0.0, 500.0),
            (&mut self.opacity, 0.0, 100.0),
        ] {
            *range = range.map(|value| sane(value, low, high));
        }
        for (change, most) in [(&mut self.size_change, 500.0), (&mut self.opacity_change, 100.0)] {
            change.step = sane(change.step, -1000.0, 1000.0);
            change.min = sane(change.min, 0.0, most);
            change.max = sane(change.max, change.min, most);
        }
        self.colour = if self.colour.is_finite() {
            self.colour.clamp(Vec3::ZERO, Vec3::ONE)
        } else {
            Vec3::ZERO
        };
        self.terminal_velocity = self
            .terminal_velocity
            .map(|velocity| sane(velocity, -100.0, 100.0));
        self.drag = sane(self.drag, 0.0, 100.0);
        self.spread = sane(self.spread, 0.0, 100.0);
        self.fade_in = sane(self.fade_in, 0.0, 60.0);
        self.brightness = sane(self.brightness, 0.0, 100.0);
        self
    }

    /// How long a particle lives which starts with this opacity, seconds.
    pub fn life(&self, opacity: f32) -> f32 {
        let change = &self.opacity_change;
        let start = opacity.min(change.max);
        if start <= 0.0 {
            0.0
        } else if change.step < 0.0 && change.min <= 0.0 {
            (start / -change.step).min(LONGEST)
        } else {
            LONGEST
        }
    }

    /// The average life, seconds.
    pub fn mean_life(&self) -> f32 {
        0.5 * (self.life(self.opacity[0]) + self.life(self.opacity[1]))
    }

    /// The average of the square of the width over the life, square metres.
    pub(crate) fn mean_square(&self) -> f32 {
        const STEPS: u32 = 8;
        let life = self.mean_life();
        let start = 0.5 * (self.size[0] + self.size[1]);
        // the way it goes makes it larger too, until the drag has stopped it
        let speed = 0.5 * (self.velocity[0].abs() + self.velocity[1].abs());
        let sum: f32 = (0..STEPS)
            .map(|step| {
                let age = life * (step as f32 + 0.5) / STEPS as f32;
                let way = if self.drag > 0.01 && self.terminal_velocity.is_some() {
                    speed * (1.0 - (-self.drag * age).exp()) / self.drag
                } else {
                    speed * age
                };
                let size = start + self.size_change.step * age + self.spread * way;
                size.clamp(self.size_change.min.max(0.0), self.size_change.max)
                    .powi(2)
            })
            .sum();
        sum / STEPS as f32
    }
}

impl Change {
    fn read(&mut self, reader: &mut Reader<'_>) {
        block(reader, |reader, key| {
            let number = match key {
                "step:" => &mut self.step,
                "min:" => &mut self.min,
                "max:" => &mut self.max,
                _ => return,
            };
            *number = reader.read_with(&Breaks::VECTORS, key).unwrap_or(0.0);
        });
    }
}

/// Goes through the keys of a block in brackets. Without the opening one nothing is read but the word in its place.
fn block(reader: &mut Reader<'_>, mut take: impl FnMut(&mut Reader<'_>, &str)) {
    if reader.token().is_none_or(|token| token.text != "{") {
        return;
    }
    while let Some(key) = reader
        .token_with(&Breaks::VECTORS, Case::Lower)
        .filter(|token| token.text != "}")
        .map(|token| token.text.to_owned())
    {
        take(reader, &key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const STOVE: &str = "{
        spawn_rate: 12 // a small stove
        initializer: {
            min_inclination: 5 max_inclination: 20, min_velocity: 0.5 max_velocity: 1.5
            min_size: 0.2 max_size: 0.6 min_opacity: 0.2 max_opacity: 0.6
            Color: [ 51, 102, 510 ]
            flavour: 3
        }
        size_change: { step: 0.5 min: 0.1 max: 4.0 }
        opacity_change: { step: -0.1 min: 0.0 max: 0.5 }
        terminal_velocity: -0.5 drag: 2 spread: 0.25 fade_in: 0.3
    }
    spawn_rate: 99";

    #[test]
    fn a_description_is_read() {
        let diagnostics = Diagnostics::default();
        let stove = EmitterTemplate::parse("stove", STOVE, &diagnostics);
        assert!(diagnostics.is_empty(), "{:?}", diagnostics.list());
        assert_eq!(
            stove,
            EmitterTemplate {
                spawn_rate: 12.0,
                inclination: [5.0, 20.0],
                velocity: [0.5, 1.5],
                size: [0.2, 0.6],
                opacity: [0.2, 0.6],
                colour: Vec3::new(0.2, 0.4, 1.0),
                size_change: change(0.5, 0.1, 4.0),
                opacity_change: change(-0.1, 0.0, 0.5),
                terminal_velocity: Some(-0.5),
                drag: 2.0,
                spread: 0.25,
                fade_in: 0.3,
                ..EmitterTemplate::default()
            }
        );
        // the opacity is cut to the most at once, then goes down
        assert!((stove.life(0.2) - 2.0).abs() < 1e-5 && (stove.life(0.6) - 5.0).abs() < 1e-5);
        assert_eq!(
            EmitterTemplate::file("SmokeSource_Stove"),
            "data/smokesource_stove.txt"
        );
    }

    #[test]
    fn what_is_wrong_is_told_and_the_rest_is_read() {
        let diagnostics = Diagnostics::default();
        let text = "spawn_rate: many initializer: 5 size_change: { step: nan } opacity_change: { step: -1 }";
        let read = EmitterTemplate::parse("bad", text, &diagnostics);
        assert_eq!(read.spawn_rate, 0.0);
        assert_eq!(read.opacity_change.step, -1.0);
        assert!(!diagnostics.is_empty());
        assert!(read.size_change.step.is_finite());
    }

    #[test]
    fn a_particle_which_never_fades_does_not_live_forever() {
        let still = EmitterTemplate::default();
        assert_eq!(still.life(1.0), LONGEST);
        assert_eq!(still.life(0.0), 0.0);
        assert!((still.mean_square() - 1.0).abs() < 1e-5);
    }

    proptest! {
        #[test]
        fn garbage_gives_numbers_the_simulation_can_take(
            words in proptest::collection::vec(prop_oneof![
                Just("{".to_owned()), Just("}".to_owned()), Just("initializer:".to_owned()),
                Just("size_change:".to_owned()), Just("opacity_change:".to_owned()), Just("step:".to_owned()),
                Just("min:".to_owned()), Just("max:".to_owned()), Just("color:".to_owned()),
                Just("max_size:".to_owned()), Just("min_opacity:".to_owned()), Just("spawn_rate:".to_owned()),
                Just("terminal_velocity:".to_owned()), Just("drag:".to_owned()),
                "\\PC{0,8}", "-?[0-9]{1,45}", "nan|inf|-inf",
            ], 0..60),
        ) {
            let read = EmitterTemplate::parse("garbage", &words.join(" "), &Diagnostics::default());
            prop_assert_eq!(read.checked(), read);
            prop_assert!(read.mean_life().is_finite() && read.mean_square().is_finite());
            prop_assert!((0.0..=10_000.0).contains(&read.spawn_rate));
        }
    }
}

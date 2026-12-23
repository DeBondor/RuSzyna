// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulation.cpp (state_manager::update_scripting_interface)
//! The memory cells by which the events learn of the weather and the time, and change the weather: `__simulation.weather`,
//! `__simulation.time`, `__simulation.date` and `__simulation.metar`.

use rsz_core::MemCellId;
use rsz_scenery::Name;
use serde::{Deserialize, Serialize};

use crate::events::Events;
use crate::link::BUILT_IN;

/// What the cells tell.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Environment {
    /// The name of the weather.
    pub weather: Name,
    /// How much of the sky is clouded: 0 none, 1 all, up to 2 with rain.
    pub overcast: f64,
    /// How far one sees through the fog, metres.
    pub visibility: f64,
    /// The name of the part of the day.
    pub period: Name,
    /// The hour.
    pub hour: i32,
    /// The minute.
    pub minute: i32,
    /// The name of the season.
    pub season: Name,
    /// The day of the year.
    pub day: i32,
    /// The weather as a report (METAR). Of a weather which is changing: the one it changes to.
    pub report: Name,
}

/// What an event changed of the weather.
#[derive(Clone, Debug, PartialEq)]
pub enum EnvironmentChange {
    /// How much of the sky is clouded, 0 to 2.
    Overcast(f32),
    /// How far one sees, 10 to 25000 metres.
    Visibility(f32),
    /// A weather report, or entries of the weather section of a scenery.
    Report {
        /// The text.
        text: Name,
        /// The change takes so many seconds.
        seconds: f32,
    },
}

/// What was written into the cells last. What differs from it was written by an event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Written {
    overcast: f64,
    visibility: f64,
    report: Name,
}

impl Events {
    fn built_in(&self) -> [MemCellId; 4] {
        // the scenery may have cells of these names, and its own ones count
        BUILT_IN.map(|name| self.program.cell(name).unwrap_or(MemCellId(0)))
    }

    /// What events wrote into the cells since the environment was written into them last. To be asked at the beginning of
    /// a step, before [`Events::write_environment`].
    pub fn environment_changes(&self) -> Vec<EnvironmentChange> {
        let mut changes = Vec::new();
        let [weather, _, _, metar] = self.built_in();
        let (Some(written), Some(weather), Some(metar)) =
            (&self.state.written, self.cell(weather), self.cell(metar))
        else {
            return changes;
        };
        let [overcast, visibility] = weather.values;
        if overcast != written.overcast {
            changes.push(EnvironmentChange::Overcast((overcast as f32).clamp(0.0, 2.0)));
        }
        if visibility != written.visibility {
            changes.push(EnvironmentChange::Visibility(
                (visibility as f32).clamp(10.0, 25_000.0),
            ));
        }
        if metar.text != written.report {
            changes.push(EnvironmentChange::Report {
                text: metar.text.clone(),
                seconds: metar.values[0] as f32,
            });
        }
        changes
    }

    /// Writes the weather and the time into the cells, after the changes of the events were taken over.
    pub fn write_environment(&mut self, environment: &Environment) {
        let [weather, time, date, metar] = self.built_in();
        if self
            .cell(metar)
            .is_some_and(|cell| cell.text != environment.report)
        {
            // the numbers stay
            self.write_cell(metar, Some(&environment.report), [None; 2]);
        }
        let numbers = |one: f64, two: f64| [Some(one), Some(two)];
        self.write_cell(
            weather,
            Some(&environment.weather),
            numbers(environment.overcast, environment.visibility),
        );
        let (hour, minute) = (f64::from(environment.hour), f64::from(environment.minute));
        self.write_cell(time, Some(&environment.period), numbers(hour, minute));
        let day = f64::from(environment.day);
        self.write_cell(date, Some(&environment.season), [Some(day), None]);
        self.state.written = Some(Written {
            overcast: environment.overcast,
            visibility: environment.visibility,
            report: environment.report.clone(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Yard, start, step_to};

    #[test]
    fn events_read_the_time_and_change_the_weather() {
        let mut events = start(
            "node -1 0 log memcell 0 0 0 - 0 0 none endmemcell
             event at_night multiple 0 __simulation.time fog metar condition memcompare night 23 * endevent
             event fog updatevalues 0 __simulation.weather * * 5 endevent
             event metar updatevalues 0 __simulation.metar cavok 60 * endevent",
        );
        let mut world = Yard::default();
        let mut environment = Environment {
            weather: "clear:".into(),
            overcast: 0.25,
            visibility: 10_000.0,
            period: "day:".into(),
            hour: 12,
            report: "METAR A".into(),
            ..Environment::default()
        };
        assert!(events.environment_changes().is_empty());
        events.write_environment(&environment);
        events.launch_named(&mut world, "at_night", None);
        step_to(&mut events, &mut world, 1.0);
        assert!(events.environment_changes().is_empty());
        (environment.period, environment.hour) = ("night".into(), 23);
        events.write_environment(&environment);
        events.launch_named(&mut world, "at_night", None);
        step_to(&mut events, &mut world, 2.0);
        let changes = [
            EnvironmentChange::Visibility(10.0),
            EnvironmentChange::Report {
                text: "cavok".into(),
                seconds: 60.0,
            },
        ];
        assert_eq!(events.environment_changes(), changes);
        environment.report = "METAR B".into();
        events.write_environment(&environment);
        assert!(events.environment_changes().is_empty());
    }
}

// SPDX-License-Identifier: MPL-2.0
//! Scheduled daily restart tracker with countdown warnings.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::config::{RestartSection, parse_hm};

/// Seconds in a 24-hour day.
const DAY_SECONDS: i64 = 86_400;

/// What the restart scheduler wants the server to do right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestartAction {
    /// Nothing due yet.
    None,
    /// Broadcast a countdown warning with this many seconds left.
    Warn(u64),
    /// Perform the scheduled restart now.
    RestartNow,
}

/// Tracks configured daily restart times and countdown announcements.
#[derive(Clone, Debug)]
pub struct RestartScheduler {
    /// Next scheduled restart as Unix seconds (None if disabled).
    next_unix: Option<i64>,
    /// Sorted descending warning thresholds \[s\].
    warnings: Vec<u64>,
    /// Index of the next warning threshold to fire.
    next_warning: usize,
}

impl RestartScheduler {
    /// Creates a scheduler from `config`, computing the next restart strictly after `now_unix`.
    pub fn new(config: &RestartSection, now_unix: i64) -> Self {
        let targets: Vec<(u8, u8)> = config
            .times
            .iter()
            .filter_map(|text| parse_hm(text))
            .collect();
        let next_unix = next_restart_unix(&targets, config.utc_offset_minutes, now_unix);
        let mut warnings: Vec<u64> = config
            .warning_seconds
            .iter()
            .copied()
            .filter(|seconds| *seconds > 0)
            .collect();
        warnings.sort_unstable_by(|a, b| b.cmp(a));
        warnings.dedup();
        let mut scheduler = Self {
            next_unix,
            warnings,
            next_warning: 0,
        };
        // Skip warnings that are already in the past if a restart is imminent at boot.
        if let Some(target) = scheduler.next_unix {
            let remaining = (target - now_unix).max(0) as u64;
            while scheduler
                .warnings
                .get(scheduler.next_warning)
                .is_some_and(|threshold| *threshold > remaining)
            {
                scheduler.next_warning += 1;
            }
        }
        scheduler
    }

    /// Current Unix timestamp in seconds.
    pub fn now_unix() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or(0)
    }

    /// Seconds until the next scheduled restart, if any.
    pub fn seconds_until_restart(&self, now_unix: i64) -> Option<u64> {
        let target = self.next_unix?;
        Some((target - now_unix).max(0) as u64)
    }

    /// Checks whether a warning or the restart itself is due at `now_unix`.
    pub fn poll(&mut self, now_unix: i64) -> RestartAction {
        let Some(target) = self.next_unix else {
            return RestartAction::None;
        };
        if now_unix >= target {
            return RestartAction::RestartNow;
        }
        let remaining = (target - now_unix) as u64;
        if let Some(&threshold) = self.warnings.get(self.next_warning)
            && remaining <= threshold
        {
            self.next_warning += 1;
            return RestartAction::Warn(remaining);
        }
        RestartAction::None
    }
}

/// Computes the earliest Unix timestamp strictly after `now_unix` matching any `(hour, minute)`
/// in the timezone offset `utc_offset_minutes`.
pub fn next_restart_unix(targets: &[(u8, u8)], utc_offset_minutes: i32, now_unix: i64) -> Option<i64> {
    if targets.is_empty() {
        return None;
    }
    let offset_secs = i64::from(utc_offset_minutes) * 60;
    let local_now = now_unix.saturating_add(offset_secs);
    let local_day_start = local_now.div_euclid(DAY_SECONDS) * DAY_SECONDS;
    let mut earliest: Option<i64> = None;
    for &(hour, minute) in targets {
        let target_offset = i64::from(hour) * 3600 + i64::from(minute) * 60;
        let mut candidate_local = local_day_start + target_offset;
        if candidate_local <= local_now {
            candidate_local += DAY_SECONDS;
        }
        let candidate_unix = candidate_local - offset_secs;
        earliest = Some(earliest.map_or(candidate_unix, |best| best.min(candidate_unix)));
    }
    earliest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_next_daily_restart_and_fires_warnings_in_order() {
        // 03:50:00 UTC
        let start = 1_700_000_000 - (1_700_000_000 % DAY_SECONDS) + 3 * 3600 + 50 * 60;
        let config = RestartSection {
            times: vec!["04:00".into(), "16:00".into()],
            utc_offset_minutes: 0,
            warning_seconds: vec![300, 60, 10],
            ..RestartSection::default()
        };
        let mut scheduler = RestartScheduler::new(&config, start);
        assert_eq!(scheduler.seconds_until_restart(start), Some(600));
        assert_eq!(scheduler.poll(start + 200), RestartAction::None);
        assert_eq!(scheduler.poll(start + 300), RestartAction::Warn(300));
        assert_eq!(scheduler.poll(start + 301), RestartAction::None);
        assert_eq!(scheduler.poll(start + 540), RestartAction::Warn(60));
        assert_eq!(scheduler.poll(start + 590), RestartAction::Warn(10));
        assert_eq!(scheduler.poll(start + 600), RestartAction::RestartNow);
    }

    #[test]
    fn wraps_to_next_day_and_respects_utc_offset() {
        // 23:30 UTC -> 00:30 CET (+60m). Target 00:15 CET is tomorrow at 23:15 UTC.
        let day0 = 1_700_000_000 - (1_700_000_000 % DAY_SECONDS);
        let now = day0 + 23 * 3600 + 30 * 60;
        let next = next_restart_unix(&[(0, 15)], 60, now).unwrap();
        assert_eq!(next, day0 + DAY_SECONDS + 23 * 3600 + 15 * 60);
    }
}

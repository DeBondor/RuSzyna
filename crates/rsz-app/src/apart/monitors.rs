// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/application.cpp (find_monitor, describe_monitor)
//! The monitors of the computer, by the names the original gives them.

use super::Area;

/// A monitor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    /// Its name as the system has it.
    pub name: String,
    /// Where it is on the desktop, and how large.
    pub area: Area,
}

impl Monitor {
    /// The name the original has for it: without spaces, and with its place on the desktop, as two monitors of a kind are called alike.
    pub fn described(&self) -> String {
        let name: String = self
            .name
            .chars()
            .map(|letter| {
                if letter.is_whitespace() || letter == ';' {
                    '_'
                } else {
                    letter
                }
            })
            .collect();
        format!("{name}:{},{}", self.area.position.0, self.area.position.1)
    }
}

/// The monitor somebody wrote down. Its whole name counts first. The original calls them otherwise than the system does here, and another
/// cable may give another name: then the place on the desktop tells, and at last the name alone if only one has it.
pub fn find<'m>(monitors: &'m [Monitor], name: &str) -> Option<&'m Monitor> {
    let own = |monitor: &&Monitor| monitor.described() == name;
    if let Some(found) = monitors.iter().find(own) {
        return Some(found);
    }
    let (word, place) = name.rsplit_once(':').unwrap_or((name, ""));
    let at = |monitor: &&Monitor| {
        let described = monitor.described();
        described.rsplit_once(':').is_some_and(|(_, own)| own == place)
    };
    if let Some(found) = monitors.iter().find(at) {
        return Some(found);
    }
    let mut named = monitors.iter().filter(|monitor| {
        monitor
            .described()
            .rsplit_once(':')
            .is_some_and(|(own, _)| own == word)
    });
    let found = named.next();
    found.filter(|_| named.next().is_none())
}

/// The monitor the middle of a window is on.
pub fn of_window(monitors: &[Monitor], window: &Area) -> Option<usize> {
    let middle = |from: i32, size: u32| i64::from(from) + i64::from(size / 2);
    let x = middle(window.position.0, window.size.0);
    let y = middle(window.position.1, window.size.1);
    monitors.iter().position(|monitor| monitor.area.holds(x, y))
}

/// Whether the player could take hold of a window which stands there: its upper edge has to be on a monitor.
pub fn is_in_reach(monitors: &[Monitor], position: (i32, i32), size: (u32, u32)) -> bool {
    let (x, y) = (i64::from(position.0), i64::from(position.1));
    monitors
        .iter()
        .any(|monitor| monitor.area.holds(x + i64::from(size.0 / 2), y + 16))
}

impl Area {
    fn holds(&self, x: i64, y: i64) -> bool {
        let (left, top) = (i64::from(self.position.0), i64::from(self.position.1));
        (left..left + i64::from(self.size.0)).contains(&x) && (top..top + i64::from(self.size.1)).contains(&y)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A monitor of 1920 by 1080 pixels.
    pub fn monitor(name: &str, position: (i32, i32)) -> Monitor {
        let size = (1920, 1080);
        Monitor {
            name: name.to_owned(),
            area: Area { position, size },
        }
    }

    #[test]
    fn a_monitor_is_found_by_the_name_of_the_original() {
        let all = [
            monitor(r"\\.\DISPLAY1", (0, 0)),
            monitor("Dell U2720Q", (1920, 0)),
            monitor("Dell U2720Q", (-1920, 0)),
        ];
        assert_eq!(all[1].described(), "Dell_U2720Q:1920,0");
        let found = |name| find(&all, name).map(|monitor| monitor.area.position);
        assert_eq!(found("Dell_U2720Q:-1920,0"), Some((-1920, 0)));
        // the original has another name for the same one
        assert_eq!(found("Generic_PnP_Monitor:1920,0"), Some((1920, 0)));
        // it was moved on the desktop since
        assert_eq!(found(r"\\.\DISPLAY1:0,1080"), Some((0, 0)));
        assert_eq!(found(r"\\.\DISPLAY1"), Some((0, 0)));
        // one of two, and none at all
        assert_eq!(found("Dell_U2720Q:5,5"), None);
        assert_eq!(found("Eizo:7,7"), None);
    }

    #[test]
    fn a_window_is_where_its_middle_is() {
        let all = [monitor("A", (0, 0)), monitor("B", (1920, 0))];
        let window = |x: i32| Area {
            position: (x, 100),
            size: (800, 600),
        };
        assert_eq!(of_window(&all, &window(100)), Some(0));
        assert_eq!(of_window(&all, &window(1600)), Some(1));
        assert_eq!(of_window(&all, &window(9000)), None);
        assert!(is_in_reach(&all, (3000, 100), (800, 600)));
        assert!(
            !is_in_reach(&all[..1], (3000, 100), (800, 600)),
            "it was unplugged"
        );
        assert!(!is_in_reach(&all, (100, -400), (800, 600)), "over the edge");
        assert!(!is_in_reach(&all, (i32::MAX, i32::MIN), (u32::MAX, 5)));
    }
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/map.cpp (semaphore_window, launcher_window, track_switch_window)
//! What can be ordered from the map, and who may do it.
//!
//! An order is a wish: [`Order::change`] makes the [`WorldChange`] a client sends to the host, or a host asks of its own
//! simulation. Whether it is carried out is for the host to decide, by the permission [`Order::permission`] names.

use rsz_core::{EventId, InstanceId, MemCellId, TrackId};
use rsz_events::{Contents, Program};
use rsz_net::message::WorldChange;
use rsz_net::roles::{Permission, Permissions, Role};

use crate::dispatch::RouteEnd;
use crate::map::{Live, Map};
use crate::signals::{Aspect, Signal};
use crate::switches::{Control, ControlKind, CrossSwitch, Switch, SwitchState};
use crate::text::Label;

/// The most lamps of a model an order can set, those of `rsz-net`.
const MOST_LAMPS: usize = 32;
/// The states a lamp goes through when clicked: off, on, flashing.
const LAMP_STATES: i16 = 3;

/// What is to be done.
#[derive(Clone, Debug, PartialEq)]
pub enum Doing {
    /// Throw a switch by hand, past the logic of the scenery.
    Throw {
        /// The switch.
        track: TrackId,
        /// 0 the main path, 1 the branch.
        position: u8,
    },
    /// Set off an event of the scenery.
    Launch {
        /// The event.
        event: EventId,
        /// Seconds until it runs, as the scenery has it.
        delay: f64,
    },
    /// Set a lamp of a model, without telling the drivers of it.
    Lamps {
        /// The model.
        model: InstanceId,
        /// Which of its lamps, from 0.
        lamp: usize,
        /// All of its lamps as they are then.
        lights: Vec<i16>,
    },
    /// Set a route from a signal.
    SetRoute {
        /// For shunting, and not for a train.
        shunting: bool,
        /// The memory cell of the signal.
        from: MemCellId,
        /// Where it leads.
        to: RouteEnd,
    },
    /// Take a route back, by its number.
    TakeBack(u32),
}

/// Something which can be ordered.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    /// What is to be done.
    pub doing: Doing,
    /// What it is called on its button.
    pub label: Label,
    /// It is so already: the button is shown pressed.
    pub holds: bool,
    /// What to say before it is done.
    pub warning: Option<Label>,
    /// What a player needs for it. None: no permission is enough.
    needs: Option<Permission>,
}

impl Order {
    pub(crate) fn new(doing: Doing, label: Label) -> Self {
        let needs = match doing {
            Doing::Throw { .. } => Some(Permission::Switches),
            Doing::Launch { .. } => Some(Permission::Events),
            Doing::SetRoute { .. } | Doing::TakeBack(_) => Some(Permission::Signals),
            Doing::Lamps { .. } => None,
        };
        Self {
            doing,
            label,
            holds: false,
            warning: None,
            needs,
        }
    }

    fn launch(program: &Program, event: EventId, label: Label) -> Self {
        let delay = program
            .event_delay(event)
            .filter(|delay| delay.is_finite())
            .unwrap_or_default()
            .max(0.0);
        Self::new(Doing::Launch { event, delay }, label)
    }

    /// What a player needs for the host to do it. An event which throws a switch and does nothing else needs no more than the
    /// switch does: a shunter works it the way the scenery is made for, and its memory cells know of it. None for what only an instructor
    /// does, who leads the session: no role has it.
    pub fn permission(&self) -> Option<Permission> {
        self.needs
    }

    /// Whether a player may order it.
    pub fn is_allowed(&self, permissions: Permissions) -> bool {
        self.permission().is_some_and(|needed| permissions.has(needed))
    }

    /// The roles which may order it, unless the host has decided otherwise for a player.
    pub fn roles(&self) -> impl Iterator<Item = Role> + use<> {
        let permission = self.permission();
        ROLES
            .into_iter()
            .filter(move |role| permission.is_some_and(|needed| role.permissions().has(needed)))
    }

    /// What to send to the host. None for a route: it is no change of the world but an order to the simulation, by [`Order::doing`].
    pub fn change(&self) -> Option<WorldChange> {
        Some(match &self.doing {
            Doing::Throw { track, position } => WorldChange::Switch {
                track: *track,
                position: *position,
            },
            Doing::Launch { event, delay } => WorldChange::Event {
                event: *event,
                activator: None,
                delay: *delay,
                // the host draws
                choice: 0,
            },
            Doing::Lamps { model, lights, .. } => WorldChange::Signal {
                signal: *model,
                lights: rsz_net::bounded::List::first(lights.clone()),
            },
            Doing::SetRoute { .. } | Doing::TakeBack(_) => return None,
        })
    }
}

const ROLES: [Role; 6] = [
    Role::Passenger,
    Role::Driver,
    Role::Shunter,
    Role::Conductor,
    Role::Dispatcher,
    Role::Moderator,
];

fn path_label(position: usize) -> Label {
    Label::new(if position == 0 {
        "map.order.straight"
    } else {
        "map.order.diverge"
    })
}

fn warning(states: impl IntoIterator<Item = SwitchState>) -> Option<Label> {
    let states: Vec<SwitchState> = states.into_iter().collect();
    if states.iter().any(|state| state.occupied) {
        Some(Label::new("map.warning.occupied"))
    } else if states.iter().any(|state| state.run_through) {
        Some(Label::new("map.warning.run_through"))
    } else {
        None
    }
}

/// The orders for a switch: by the events of the scenery, which keep its logic in step, and by hand for a shunter.
pub(crate) fn of_switch(switch: &Switch, live: &Live<'_>) -> Vec<Order> {
    let state = live.switch(switch.track);
    let program = live.events.program();
    let mut orders = Vec::new();
    let mut add = |mut order: Order, position: usize| {
        order.holds = usize::from(state.set) == position;
        order.warning = if order.holds { None } else { warning([state]) };
        orders.push(order);
    };
    for (position, event) in switch.events.iter().enumerate() {
        if let Some(event) = event {
            let order = Order {
                needs: Some(Permission::Switches),
                ..Order::launch(program, *event, path_label(position))
            };
            add(order, position);
        }
    }
    for position in 0..2 {
        let doing = Doing::Throw {
            track: switch.track,
            position: position as u8,
        };
        add(Order::new(doing, path_label(position)), position);
    }
    orders
}

/// The orders for a slip switch: its ways.
pub(crate) fn of_cross(cross: &CrossSwitch, live: &Live<'_>) -> Vec<Order> {
    let states = cross.tracks.map(|track| live.switch(track));
    let order = |way: &crate::switches::CrossWay| {
        let known = way
            .sets
            .iter()
            .zip(&states)
            .filter_map(|(set, state)| Some(set.as_ref()? == &state.set));
        let known: Vec<bool> = known.collect();
        let holds = !known.is_empty() && known.iter().all(|holds| *holds);
        Order {
            holds,
            warning: if holds { None } else { warning(states) },
            ..Order::launch(
                live.events.program(),
                way.event,
                Label::new("map.order.way").with("way", way.name),
            )
        }
    };
    cross.ways.iter().map(order).collect()
}

/// The orders for a signal: what it can be made to show.
pub(crate) fn of_signal(signal: &Signal, live: &Live<'_>) -> Vec<Order> {
    let now = live.aspect(signal);
    let order = |event: &crate::signals::SignalEvent| Order {
        holds: event.shows == Some(now) && now != Aspect::Unknown,
        ..Order::launch(
            live.events.program(),
            event.event,
            Label::new("map.order.signal").with("name", &event.name),
        )
    };
    signal.events.iter().map(order).collect()
}

/// The orders for a control.
pub(crate) fn of_control(control: &Control, live: &Live<'_>) -> Vec<Order> {
    let order = |(place, event): (usize, &Option<(EventId, rsz_scenery::Name)>)| {
        let (event, name) = event.as_ref()?;
        let label = match control.kind {
            ControlKind::Switch => path_label(place),
            ControlKind::Crossing if place == 0 => Label::new("map.order.open"),
            ControlKind::Crossing => Label::new("map.order.close"),
            ControlKind::Single => Label::new("map.order.run").with("name", name),
        };
        Some(Order::launch(live.events.program(), *event, label))
    };
    control.events.iter().enumerate().filter_map(order).collect()
}

impl Map {
    /// The orders to click the lamps of a signal one by one, as an instructor does: each goes from off to on to flashing. `lights`
    /// are the states of the lamps of the model now. Drivers of the computer go by the memory cell and don't see them.
    pub fn lamp_orders(&self, model: InstanceId, lights: &[f32]) -> Vec<Order> {
        let now: Vec<i16> = lights
            .iter()
            .take(MOST_LAMPS)
            .map(|level| *level as i16)
            .collect();
        let order = |lamp: usize| {
            // one which can't be set stays as it is
            let level = now[lamp];
            if level < 0 {
                return None;
            }
            let mut lights = now.clone();
            lights[lamp] = (level + 1) % LAMP_STATES;
            let label = match lights[lamp] {
                0 => "map.order.lamp_off",
                1 => "map.order.lamp_on",
                _ => "map.order.lamp_blinks",
            };
            let label = Label::new(label).with("lamp", lamp + 1);
            Some(Order::new(Doing::Lamps { model, lamp, lights }, label))
        };
        (0..now.len()).filter_map(order).collect()
    }
}

impl Live<'_> {
    /// What a signal shows now.
    pub fn aspect(&self, signal: &Signal) -> Aspect {
        if let Some(moment) = self.moment {
            return moment.aspect(signal.cell);
        }
        self.events
            .cell(signal.cell)
            .map_or(Aspect::Unknown, |contents: &Contents| Aspect::of_cell(contents))
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::VehicleId;
    use rsz_track::Train;

    use super::*;
    use crate::testing::{LINE, World, switch};

    #[test]
    fn a_shunter_throws_a_switch_by_hand_and_by_its_own_events() {
        let mut text = switch("zw1", 0.0, 0.0);
        text += "event zw1+ switch 3 zw1 0 endevent event zw1- switch -5 zw1 1 endevent";
        let mut world = World::read(&text);
        let map = world.map();
        let orders = of_switch(&map.switches()[0], &world.live(&[]));
        assert_eq!(orders.len(), 4);
        let may = |role: Role| {
            orders
                .iter()
                .filter(|order| order.is_allowed(role.permissions()))
                .count()
        };
        assert_eq!(
            [Role::Driver, Role::Shunter, Role::Dispatcher, Role::Moderator].map(may),
            [0, 4, 4, 4]
        );
        assert_eq!(
            orders[2].roles().collect::<Vec<_>>(),
            [Role::Shunter, Role::Dispatcher, Role::Moderator]
        );
        assert_eq!(
            orders[0].roles().collect::<Vec<_>>(),
            [Role::Shunter, Role::Dispatcher, Role::Moderator]
        );
        assert_eq!(
            orders.iter().map(|order| order.holds).collect::<Vec<_>>(),
            [true, false, true, false]
        );
        let delays = |order: &Order| match order.change() {
            Some(WorldChange::Event {
                delay,
                activator: None,
                ..
            }) => delay,
            other => panic!("{other:?}"),
        };
        assert_eq!([&orders[0], &orders[1]].map(delays), [3.0, 0.0]);
        assert_eq!(
            orders[3].change(),
            Some(WorldChange::Switch {
                track: TrackId(0),
                position: 1
            })
        );
        assert!(orders.iter().all(|order| order.warning.is_none()));

        // with a vehicle on it, what would throw it says so
        world
            .network
            .add_vehicle(TrackId(0), VehicleId(1), &Train::default(), &mut Vec::new());
        let warned: Vec<_> = of_switch(&map.switches()[0], &world.live(&[]))
            .iter()
            .map(|order| order.warning.as_ref().map(|warning| warning.key))
            .collect();
        assert_eq!(
            warned,
            [
                None,
                Some("map.warning.occupied"),
                None,
                Some("map.warning.occupied")
            ]
        );
    }

    #[test]
    fn the_order_a_signal_already_shows_is_marked() {
        let mut world = World::read(LINE);
        let map = world.map();
        let signal = &map.signals()[0];
        let orders = of_signal(signal, &world.live(&[]));
        assert_eq!((orders.len(), orders[0].holds), (1, false));
        world
            .events
            .write_cell(signal.cell, None, [Some(-1.0), Some(0.0)]);
        assert!(of_signal(signal, &world.live(&[]))[0].holds);
    }

    #[test]
    fn a_lamp_goes_from_off_to_on_to_flashing() {
        let world = World::read(LINE);
        let map = world.map();
        let orders = map.lamp_orders(InstanceId(3), &[0.0, 1.0, 2.5, -1.0]);
        let states: Vec<_> = orders.iter().map(Order::change).collect();
        let lights = |lights: [i16; 4]| {
            Some(WorldChange::Signal {
                signal: InstanceId(3),
                lights: rsz_net::bounded::List::first(lights.to_vec()),
            })
        };
        assert_eq!(
            states,
            [
                lights([1, 1, 2, -1]),
                lights([0, 2, 2, -1]),
                lights([0, 1, 0, -1])
            ]
        );
        // a tool of the instructor, who has no role
        assert_eq!((orders[0].permission(), orders[0].roles().count()), (None, 0));
        assert!(!orders[0].is_allowed(Role::Moderator.permissions()));
        assert_eq!(map.lamp_orders(InstanceId(0), &[f32::NAN; 1000]).len(), 32);
    }
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/driverorders.h, vehicle/ai/orders.cpp
//! What a driver was told to do: a set of orders at a time, and the list of those which follow.

use std::fmt;

use serde::{Deserialize, Serialize};

/// The most orders a driver keeps, with the first place, which always waits (`maxorders`).
pub const MOST_ORDERS: usize = 64;

/// The orders a driver goes by at once: a temporary operation, a way of driving, or a change of the direction on top of
/// another one (`DriverOrders`). None of them: he waits for orders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Orders(pub u16);

impl Orders {
    /// Waits for orders.
    pub const WAIT: Self = Self(0);
    /// Prepares the engine.
    pub const PREPARE_ENGINE: Self = Self(1);
    /// Shuts the engine down.
    pub const RELEASE_ENGINE: Self = Self(1 << 1);
    /// Turns round; signals aren't looked at.
    pub const CHANGE_DIRECTION: Self = Self(1 << 2);
    /// Drives up to vehicles and couples them.
    pub const CONNECT: Self = Self(1 << 3);
    /// Uncouples vehicles.
    pub const DISCONNECT: Self = Self(1 << 4);
    /// Shunts.
    pub const SHUNT: Self = Self(1 << 5);
    /// Shunts pushing vehicles which aren't coupled.
    pub const LOOSE_SHUNT: Self = Self(1 << 6);
    /// Drives a train, by the signals and the timetable.
    pub const OBEY_TRAIN: Self = Self(1 << 7);
    /// Pushes another train.
    pub const BANK: Self = Self(1 << 8);
    /// Goes back to the first order of the list.
    pub const JUMP_TO_FIRST: Self = Self(1 << 9);

    /// Those which move the train (`movingOrders`).
    pub const MOVING: Self = Self::SHUNT
        .with(Self::LOOSE_SHUNT)
        .with(Self::OBEY_TRAIN)
        .with(Self::BANK)
        .with(Self::JUMP_TO_FIRST);
    /// Those of a train on the line (`trainOrders`).
    pub const TRAIN: Self = Self::OBEY_TRAIN.with(Self::BANK).with(Self::JUMP_TO_FIRST);
    /// Both kinds of shunting.
    pub const SHUNTING: Self = Self::SHUNT.with(Self::LOOSE_SHUNT);

    /// These and the others.
    pub const fn with(self, others: Self) -> Self {
        Self(self.0 | others.0)
    }

    /// These but for the others.
    pub const fn without(self, others: Self) -> Self {
        Self(self.0 & !others.0)
    }

    /// Whether all the others are among these. Nothing is always among them.
    pub const fn has(self, others: Self) -> bool {
        self.0 & others.0 == others.0
    }

    /// Whether any of the others is among these.
    pub const fn any(self, others: Self) -> bool {
        self.0 & others.0 != 0
    }

    /// Whether there are none.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The key of the text for the player which says what to do now (`OrderCurrent`). `coupling`: in the middle of
    /// coupling, which goes before a change of the direction.
    pub fn text_key(self, coupling: bool) -> &'static str {
        if self.any(Self::CHANGE_DIRECTION) && !coupling {
            return "ai.order.change_direction";
        }
        match self.without(Self::CHANGE_DIRECTION) {
            Self::WAIT => "ai.order.wait",
            Self::PREPARE_ENGINE => "ai.order.prepare_engine",
            Self::RELEASE_ENGINE => "ai.order.release_engine",
            Self::CONNECT => "ai.order.connect",
            Self::DISCONNECT => "ai.order.disconnect",
            Self::SHUNT => "ai.order.shunt",
            Self::LOOSE_SHUNT => "ai.order.loose_shunt",
            Self::OBEY_TRAIN => "ai.order.obey_train",
            Self::BANK => "ai.order.bank",
            _ => "",
        }
    }
}

/// As the logs of the original name them (`Order2Str`).
impl fmt::Display for Orders {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.any(Self::CHANGE_DIRECTION) && *self != Self::CHANGE_DIRECTION {
            // on top of another one it is done first
            return write!(
                f,
                "{} + {}",
                Self::CHANGE_DIRECTION,
                self.without(Self::CHANGE_DIRECTION)
            );
        }
        f.write_str(match *self {
            Self::WAIT => "Wait_for_orders",
            Self::PREPARE_ENGINE => "Prepare_engine",
            Self::RELEASE_ENGINE => "Release_engine",
            Self::CHANGE_DIRECTION => "Change_direction",
            Self::CONNECT => "Connect",
            Self::DISCONNECT => "Disconnect",
            Self::SHUNT => "Shunt",
            Self::LOOSE_SHUNT => "Loose_shunt",
            Self::OBEY_TRAIN => "Obey_train",
            Self::BANK => "Bank",
            Self::JUMP_TO_FIRST => "Jump_to_first_order",
            _ => "Undefined",
        })
    }
}

/// The orders of a driver one after another (`OrderList`, `OrderPos`, `OrderTop`). The place 0 always waits.
///
/// Every function which adds an order returns whether there was room for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderList {
    /// Up to the last one which isn't to wait.
    list: Vec<Orders>,
    /// The one he does now.
    position: usize,
    /// Where the next one is written.
    top: usize,
}

impl Default for OrderList {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            position: 0,
            top: 1,
        }
    }
}

impl OrderList {
    /// What is at a place.
    pub fn get(&self, index: usize) -> Orders {
        self.list.get(index).copied().unwrap_or_default()
    }

    fn set(&mut self, index: usize, orders: Orders) {
        if index >= MOST_ORDERS {
            return;
        }
        if self.list.len() <= index {
            self.list.resize(index + 1, Orders::WAIT);
        }
        self.list[index] = orders;
        while self.list.last().is_some_and(|last| last.is_empty()) {
            self.list.pop();
        }
    }

    /// The place of the current one.
    pub fn position(&self) -> usize {
        self.position
    }

    /// What he does now.
    pub fn current(&self) -> Orders {
        self.get(self.position)
    }

    /// Changes what he does now.
    pub fn set_current(&mut self, orders: Orders) {
        self.set(self.position, orders);
    }

    /// What comes after it. The list goes round.
    pub fn following(&self) -> Orders {
        self.get((self.position + 1) % MOST_ORDERS)
    }

    /// The orders from the first one to the last, for a log or a panel.
    pub fn all(&self) -> &[Orders] {
        &self.list
    }

    /// Forgets all of them (`OrdersClear`).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The order to be done next: right after the operations under way, in place of what was there (`OrderNext`).
    #[must_use]
    pub fn put_next(&mut self, orders: Orders) -> bool {
        if self.current() == orders {
            return true;
        }
        if self.position == 0 {
            self.position = 1;
        }
        self.top = self.position;
        let to_drive = orders.any(Orders::MOVING);
        while self.top < MOST_ORDERS - 1 {
            let there = self.get(self.top);
            // over all the passing operations; to another one the same operation is a place too
            if there.is_empty() || there.any(Orders::MOVING) || (!to_drive && there == orders) {
                break;
            }
            self.top += 1;
        }
        self.set(self.top, orders);
        self.top += 1;
        true
    }

    /// The order after all the others (`OrderPush`).
    #[must_use]
    pub fn push(&mut self, orders: Orders) -> bool {
        if self.position == self.top && !self.current().any(Orders::MOVING) {
            // an operation under way has to be finished first
            self.top += 1;
        }
        if self.top >= MOST_ORDERS {
            return false;
        }
        if self.get(self.top) != orders {
            self.set(self.top, orders);
            self.top += 1;
        }
        true
    }

    /// Goes on to the next one (a part of `JumpToNextOrder`).
    pub(crate) fn advance(&mut self) {
        self.position = if self.position < MOST_ORDERS - 1 {
            self.position + 1
        } else {
            0
        };
    }

    /// Goes to a place; one past the end is refused.
    pub(crate) fn go_to(&mut self, position: usize) {
        if position < MOST_ORDERS {
            self.position = position;
            self.top = self.top.max(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(list: &OrderList) -> Vec<Orders> {
        list.all().iter().skip(1).copied().collect()
    }

    #[test]
    fn the_names_are_those_of_the_logs() {
        assert_eq!(Orders::WAIT.to_string(), "Wait_for_orders");
        assert_eq!(
            Orders::SHUNT.with(Orders::CHANGE_DIRECTION).to_string(),
            "Change_direction + Shunt"
        );
        assert_eq!(Orders::SHUNT.with(Orders::CONNECT).to_string(), "Undefined");
        assert_eq!(Orders::MOVING.0, 32 + 64 + 128 + 256 + 512);
        assert_eq!(Orders::TRAIN.0, 128 + 256 + 512);
    }

    #[test]
    fn a_change_of_direction_is_told_first_but_not_while_coupling() {
        let both = Orders::CONNECT.with(Orders::CHANGE_DIRECTION);
        assert_eq!(both.text_key(false), "ai.order.change_direction");
        assert_eq!(both.text_key(true), "ai.order.connect");
    }

    #[test]
    fn a_way_of_driving_goes_behind_the_operations_under_way() {
        let mut list = OrderList::default();
        assert!(list.put_next(Orders::PREPARE_ENGINE));
        assert_eq!((list.position(), list.current()), (1, Orders::PREPARE_ENGINE));
        assert!(list.put_next(Orders::SHUNT));
        assert_eq!(all(&list), [Orders::PREPARE_ENGINE, Orders::SHUNT]);
        // another way of driving takes the place of the one before
        assert!(list.put_next(Orders::OBEY_TRAIN));
        assert_eq!(all(&list), [Orders::PREPARE_ENGINE, Orders::OBEY_TRAIN]);
        list.advance();
        // what he does already isn't put again
        assert!(list.put_next(Orders::OBEY_TRAIN));
        assert_eq!(list.position(), 2);
        assert_eq!(all(&list), [Orders::PREPARE_ENGINE, Orders::OBEY_TRAIN]);
    }

    #[test]
    fn an_operation_takes_the_place_of_driving() {
        let mut list = OrderList::default();
        assert!(list.put_next(Orders::SHUNT));
        assert!(list.put_next(Orders::CHANGE_DIRECTION));
        assert_eq!(all(&list), [Orders::CHANGE_DIRECTION]);
        assert!(list.push(Orders::DISCONNECT));
        assert_eq!(all(&list), [Orders::CHANGE_DIRECTION, Orders::DISCONNECT]);
        // the same one twice in a row is one
        assert!(list.put_next(Orders::DISCONNECT));
        assert_eq!(all(&list), [Orders::CHANGE_DIRECTION, Orders::DISCONNECT]);
    }

    #[test]
    fn a_full_list_refuses_more() {
        let mut list = OrderList::default();
        let mut taken = 0;
        for index in 0..200 {
            taken += usize::from(list.push(if index % 2 == 0 {
                Orders::SHUNT
            } else {
                Orders::OBEY_TRAIN
            }));
        }
        assert_eq!((taken, list.all().len()), (MOST_ORDERS - 1, MOST_ORDERS));
        for _ in 0..MOST_ORDERS - 1 {
            list.advance();
        }
        assert_eq!(list.position(), MOST_ORDERS - 1);
        assert_eq!(list.following(), Orders::WAIT);
        list.advance();
        assert_eq!(list.position(), 0);
    }

    #[test]
    fn the_list_kept_is_as_long_as_what_is_in_it() {
        let mut list = OrderList::default();
        assert!(list.push(Orders::SHUNT));
        list.go_to(1);
        list.set_current(Orders::WAIT);
        assert!(list.all().is_empty());
        list.clear();
        assert_eq!(list, OrderList::default());
    }
}

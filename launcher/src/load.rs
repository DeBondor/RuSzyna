// SPDX-License-Identifier: MPL-2.0
//! Something which is asked for and comes later, or doesn't.

use rsz_launcher_core::text::Message;

/// Something which is asked for.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Load<T> {
    /// It is on its way.
    #[default]
    Waiting,
    /// It is there.
    Ready(T),
    /// It didn't come.
    Failed(Message),
}

impl<T> Load<T> {
    /// What is there.
    pub fn ready(&self) -> Option<&T> {
        match self {
            Self::Ready(value) => Some(value),
            _ => None,
        }
    }

    /// What is there, to be changed.
    pub fn ready_mut(&mut self) -> Option<&mut T> {
        match self {
            Self::Ready(value) => Some(value),
            _ => None,
        }
    }

    /// It is on its way.
    pub fn is_waiting(&self) -> bool {
        matches!(self, Self::Waiting)
    }
}

impl<T> From<Result<T, Message>> for Load<T> {
    fn from(result: Result<T, Message>) -> Self {
        match result {
            Ok(value) => Self::Ready(value),
            Err(message) => Self::Failed(message),
        }
    }
}

/// Counts questions of which only the last matters, as while somebody types: an answer to an older one is thrown away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn(u64);

impl Turn {
    /// Asks anew. What comes back is given to [`Turn::is`] with the answer.
    pub fn anew(&mut self) -> Self {
        self.0 += 1;
        *self
    }

    /// Whether the answer is to the last question.
    pub fn is(self, asked: Self) -> bool {
        self == asked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_question_counts() {
        let mut turn = Turn::default();
        let first = turn.anew();
        let second = turn.anew();
        assert!(!turn.is(first));
        assert!(turn.is(second));
    }

    #[test]
    fn a_result_becomes_a_state() {
        assert_eq!(Load::from(Ok(1)).ready(), Some(&1));
        let failed: Load<i32> = Load::from(Err(Message::plain("no")));
        assert_eq!(failed, Load::Failed(Message::plain("no")));
        assert!(Load::<i32>::default().is_waiting());
    }
}

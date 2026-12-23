// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/dictionary.h, utilities/dictionary.cpp
//! What a script is given with every picture it is asked for: names with values.

use serde::{Deserialize, Serialize};

/// A value a script gets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Value {
    /// `float`
    Float(f64),
    /// `int`
    Integer(i64),
    /// `bool`
    Bool(bool),
    /// `str`
    Text(String),
    /// A list of pairs of `float`.
    Points(Vec<[f32; 2]>),
}

impl Value {
    /// The place in the order the original puts the kinds in: of two values of one name, that of the later kind
    /// counts, so a parameter of a `.mmd`, which is a text, covers a number of the vehicle.
    pub(crate) fn rank(&self) -> usize {
        match self {
            Self::Float(_) => 0,
            Self::Integer(_) => 1,
            Self::Bool(_) => 2,
            Self::Text(_) => 3,
            Self::Points(_) => 4,
        }
    }
}

macro_rules! from {
    ($($type:ty => $kind:ident $(as $as:ty)?),* $(,)?) => {$(
        impl From<$type> for Value {
            fn from(value: $type) -> Self {
                Self::$kind(value $(as $as)?)
            }
        }
    )*};
}

from! {
    f64 => Float,
    f32 => Float as f64,
    i64 => Integer,
    i32 => Integer as i64,
    u32 => Integer as i64,
    u8 => Integer as i64,
    bool => Bool,
    String => Text,
    Vec<[f32; 2]> => Points,
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

/// The values of one picture.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Values(Vec<(String, Value)>);

impl Values {
    /// The parameters of a script, as `rsz-vehicle-def` reads them: texts.
    pub fn of_parameters(parameters: &[(String, String)]) -> Self {
        Self(
            parameters
                .iter()
                .map(|(name, value)| (name.clone(), Value::Text(value.clone())))
                .collect(),
        )
    }

    /// Adds a value. One of the same name and kind given before is covered by it.
    pub fn set(&mut self, name: impl Into<String>, value: impl Into<Value>) {
        self.0.push((name.into(), value.into()));
    }

    /// The value a script finds under the name.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.0
            .iter()
            .filter(|(known, _)| known == name)
            .map(|(_, value)| value)
            .max_by_key(|value| value.rank())
    }

    /// All of them in the order they were given.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.0.iter().map(|(name, value)| (name.as_str(), value))
    }

    /// Adds those of another set after these.
    pub fn extend(&mut self, other: Values) {
        self.0.extend(other.0);
    }

    /// How many were given.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn of_two_values_the_later_counts_and_a_text_before_a_number() {
        let mut values = Values::of_parameters(&[("cab".into(), "x".into()), ("name".into(), "mine".into())]);
        values.set("cab", 1);
        values.set("name", "ep07-001");
        values.set("velocity", 40.0);
        values.set("velocity", 41.5);
        assert_eq!(values.get("cab"), Some(&Value::Text("x".into())));
        assert_eq!(values.get("name"), Some(&Value::Text("ep07-001".into())));
        assert_eq!(values.get("velocity"), Some(&Value::Float(41.5)));
        assert_eq!(values.get("nothing"), None);
        assert_eq!(values.len(), 6);
    }
}

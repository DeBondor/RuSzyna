// SPDX-License-Identifier: MPL-2.0
//! Containers with a largest size which holds while they are read, before anything is allocated for them.

use serde::de::{Error, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::marker::PhantomData;
use std::ops::Deref;

/// A list of at most `N` items. Reading a longer one fails as soon as its count is known.
#[derive(Clone, Debug, PartialEq)]
pub struct List<T, const N: usize>(Vec<T>);

impl<T, const N: usize> List<T, N> {
    /// None if there are more than `N`.
    pub fn new(items: Vec<T>) -> Option<Self> {
        (items.len() <= N).then_some(Self(items))
    }

    /// The first `N` of them.
    pub fn first(mut items: Vec<T>) -> Self {
        items.truncate(N);
        Self(items)
    }

    /// What is in it, without the limit.
    pub fn into_vec(self) -> Vec<T> {
        self.0
    }
}

impl<T, const N: usize> Default for List<T, N> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T, const N: usize> Deref for List<T, N> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.0
    }
}

impl<T: Serialize, const N: usize> Serialize for List<T, N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de, T: Deserialize<'de>, const N: usize> Deserialize<'de> for List<T, N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Items<T, const N: usize>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>, const N: usize> Visitor<'de> for Items<T, N> {
            type Value = Vec<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                write!(f, "a list of at most {N} items")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<T>, A::Error> {
                if seq.size_hint().is_some_and(|count| count > N) {
                    return Err(A::Error::custom("the list is too long"));
                }
                // grows with what really comes, not with what was announced
                let mut items = Vec::new();
                while let Some(item) = seq.next_element()? {
                    if items.len() == N {
                        return Err(A::Error::custom("the list is too long"));
                    }
                    items.push(item);
                }
                Ok(items)
            }
        }
        deserializer.deserialize_seq(Items::<T, N>(PhantomData)).map(Self)
    }
}

/// Bytes the crate doesn't look into, at most `N` of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bytes<const N: usize>(Vec<u8>);

impl<const N: usize> Bytes<N> {
    /// None if there are more than `N`.
    pub fn new(bytes: Vec<u8>) -> Option<Self> {
        (bytes.len() <= N).then_some(Self(bytes))
    }

    /// What is in it, without the limit.
    pub fn into_vec(self) -> Vec<u8> {
        self.0
    }
}

impl<const N: usize> Deref for Bytes<N> {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.0
    }
}

impl<const N: usize> Serialize for Bytes<N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(&self.0)
    }
}

impl<'de, const N: usize> Deserialize<'de> for Bytes<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Raw<const N: usize>;
        impl<const N: usize> Visitor<'_> for Raw<N> {
            type Value = Vec<u8>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                write!(f, "at most {N} bytes")
            }
            fn visit_bytes<E: Error>(self, bytes: &[u8]) -> Result<Vec<u8>, E> {
                if bytes.len() > N {
                    return Err(E::custom("too many bytes"));
                }
                Ok(bytes.to_vec())
            }
        }
        deserializer.deserialize_bytes(Raw::<N>).map(Self)
    }
}

/// A line of text fit to be shown: at most `N` bytes, without anything unseen (control characters, marks which turn the
/// direction of writing round) and without spaces at its ends. One which isn't so is refused while it's read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Line<const N: usize>(String);

impl<const N: usize> Line<N> {
    /// Makes a line of any text: what can't be in one is left out, and what is too long is cut off.
    pub fn tidy(text: &str) -> Self {
        let mut line = String::new();
        for letter in text.chars() {
            let letter = if letter.is_whitespace() { ' ' } else { letter };
            if is_unseen(letter) || (letter == ' ' && line.is_empty()) {
                continue;
            }
            if line.len() + letter.len_utf8() > N {
                break;
            }
            line.push(letter);
        }
        line.truncate(line.trim_end().len());
        Self(line)
    }

    fn is_tidy(text: &str) -> bool {
        text.len() <= N
            && !text.starts_with(' ')
            && !text.ends_with(' ')
            && text
                .chars()
                .all(|c| !is_unseen(c) && (c == ' ' || !c.is_whitespace()))
    }
}

/// Characters which nobody sees, or which make the others look like something else than they are.
fn is_unseen(letter: char) -> bool {
    letter.is_control()
        || matches!(letter, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffc}' | '\u{e0000}'..='\u{e007f}')
}

impl<const N: usize> Deref for Line<N> {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl<const N: usize> fmt::Display for Line<N> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl<const N: usize> Serialize for Line<N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de, const N: usize> Deserialize<'de> for Line<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer
            .deserialize_str(Letters::<N> { tidy: true })
            .map(Self)
    }
}

/// Any text of at most `N` bytes, for the simulation and not for the screen (the text of a memory cell).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Text<const N: usize>(String);

impl<const N: usize> Text<N> {
    /// None if it's longer than `N` bytes.
    pub fn new(text: &str) -> Option<Self> {
        (text.len() <= N).then(|| Self(text.to_owned()))
    }
}

impl<const N: usize> Deref for Text<N> {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl<const N: usize> Serialize for Text<N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de, const N: usize> Deserialize<'de> for Text<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer
            .deserialize_str(Letters::<N> { tidy: false })
            .map(Self)
    }
}

struct Letters<const N: usize> {
    tidy: bool,
}

impl<const N: usize> Visitor<'_> for Letters<N> {
    type Value = String;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "a text of at most {N} bytes")
    }
    fn visit_str<E: Error>(self, text: &str) -> Result<String, E> {
        if text.len() > N {
            return Err(E::custom("the text is too long"));
        }
        if self.tidy && !Line::<N>::is_tidy(text) {
            return Err(E::custom("the text holds what can't be shown"));
        }
        Ok(text.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_which_is_too_large_is_refused_before_the_items() {
        // the count of 2^32 items, and nothing after it
        let bytes = postcard::to_stdvec(&u32::MAX).unwrap();
        assert!(postcard::from_bytes::<List<u8, 100>>(&bytes).is_err());
        assert!(postcard::from_bytes::<Bytes<100>>(&bytes).is_err());
        assert!(postcard::from_bytes::<Line<100>>(&bytes).is_err());
        let four = postcard::to_stdvec(&vec![1_u8, 2, 3, 4]).unwrap();
        assert!(postcard::from_bytes::<List<u8, 3>>(&four).is_err());
        assert_eq!(
            &*postcard::from_bytes::<List<u8, 4>>(&four).unwrap(),
            &[1, 2, 3, 4]
        );
        assert!(postcard::from_bytes::<Bytes<3>>(&four).is_err());
        assert_eq!(&*postcard::from_bytes::<Bytes<4>>(&four).unwrap(), &[1, 2, 3, 4]);
    }

    #[test]
    fn a_line_is_fit_to_be_shown() {
        assert_eq!(
            &*Line::<20>::tidy("  Zażółć\n\u{202e}gęślą\u{7}  "),
            "Zażółć gęślą"
        );
        // cut between the letters and not within one
        assert_eq!(&*Line::<5>::tidy("aąęć"), "aąę");
        let dirty = postcard::to_stdvec("a\u{202e}b").unwrap();
        assert!(postcard::from_bytes::<Line<20>>(&dirty).is_err());
        assert!(postcard::from_bytes::<Text<20>>(&dirty).is_ok());
        let clean = postcard::to_stdvec(&Line::<20>::tidy("Stacja Łódź")).unwrap();
        assert_eq!(&*postcard::from_bytes::<Line<20>>(&clean).unwrap(), "Stacja Łódź");
    }
}

// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/AnimModel.cpp, simulation/simulationstateserializer.cpp
//! Instances of models: `node ... model`.

use rsz_core::glam::{DVec3, Vec3};
use rsz_text::Case;
use serde::{Deserialize, Serialize};

use crate::input::{Input, shown, some_name};
use crate::place::Place;
use crate::{Name, Node};

/// The most lights a model may have set; what comes after is passed over.
const MOST_LIGHTS: usize = 256;

/// A model put into the scenery.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Model {
    /// The name and the range it is visible in.
    pub node: Node,
    /// Where it is, in the world.
    pub position: DVec3,
    /// Its turn about the axes, degrees: about `z` first, then `x`, then `y`.
    pub angles: Vec3,
    /// Its size.
    pub scale: Vec3,
    /// The name of the model, in lower case. A leading `/` or `#` is kept.
    pub model: Name,
    /// The name of its skin, as written.
    pub skin: Option<Name>,
    /// The states of its lights: 0 off, 1 on, 2 flashing and so on, with the brightness in the fraction.
    pub lights: Box<[f32]>,
    /// The colours of its lights, 0 to 255; nothing where the model decides.
    pub light_colours: Box<[Option<[u8; 3]>]>,
    /// The lights go on and off gradually.
    pub light_transition: bool,
    /// It is a terrain: its squares are terrain to be drawn from any distance, placed by the model itself.
    pub terrain: bool,
}

impl Model {
    pub(crate) fn read(node: Node, place: &Place, input: &mut Input<'_>) -> Self {
        let start = input.location();
        let position = place.point(input.point("the place of a model"));
        let angle: f32 = input.value("the turn of a model");
        let terrain = node.range_min < 0.0;
        let mut model = Self {
            node,
            position,
            angles: place.rotation() + Vec3::new(0.0, angle, 0.0),
            scale: place.scale(),
            model: input.file_name("the name of a model", Case::Lower),
            skin: some_name(input.file_name("the skin of a model", Case::Kept)),
            lights: Box::default(),
            light_colours: Box::default(),
            light_transition: true,
            terrain,
        };
        // a list ends at any option, which is then looked at only by the options below it: the order is the one of the original
        while input.next() {
            if input.is("lights") {
                model.lights =
                    Self::read_list(input, |input| Some(input.value_of_word("the state of a light")));
            }
            if input.is("lightcolors") {
                model.light_colours = Self::read_list(input, |input| Some(Self::colour(input)));
            }
            if input.is("angles") {
                model.angles = input.floats("the angles of a model").into();
            }
            if input.is("scale") {
                let factor = Vec3::from(input.floats("the scale of a model"));
                if factor.min_element() > 0.0 {
                    model.scale *= factor;
                } else {
                    input.warning(format!("a model can't be scaled by {factor}, its scale stays"));
                }
            }
            if input.is("notransition") {
                model.light_transition = false;
            }
            if input.is("endmodel") {
                return model;
            }
        }
        input.missing_end(start, "endmodel");
        model
    }

    /// The values up to the next option, which is left as the word read last.
    fn read_list<T>(input: &mut Input<'_>, mut read: impl FnMut(&mut Input<'_>) -> Option<T>) -> Box<[T]> {
        let mut list = Vec::new();
        while input.next()
            && !matches!(
                input.word.as_str(),
                "endmodel" | "lights" | "lightcolors" | "angles" | "scale" | "notransition"
            )
        {
            if list.len() < MOST_LIGHTS {
                list.extend(read(input));
            }
        }
        list.into()
    }

    /// `RRGGBB`, or -1 for the colour of the model.
    fn colour(input: &mut Input<'_>) -> Option<[u8; 3]> {
        if input.is("-1") {
            return None;
        }
        let Ok(value) = i64::from_str_radix(&input.word, 16) else {
            let found = shown(&input.word);
            input.error(format!(
                "expected the colour of a light as RRGGBB, found \"{found}\""
            ));
            return None;
        };
        let [.., red, green, blue] = value.to_be_bytes();
        Some([red, green, blue])
    }
}

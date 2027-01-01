// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Event.cpp
//! Reading `event ... endevent`.

use rsz_text::{Breaks, leading_i64};

use crate::condition::Condition;
use crate::event::{
    Action, Animation, CellValues, Child, Command, DisconnectorState, Event, Parts, is_event_keyword,
};
use crate::input::{Input, shown, some_name};
use crate::place::Placement;
use crate::track_attributes::Buckle;

/// Copying takes the text and both numbers unless told otherwise.
const ALL_PARTS: i64 = 7;
/// The skins a model has.
const SKINS: i32 = 4;

/// Reads the next word; false when it belongs to every event, or at the end of the text.
fn next_parameter(input: &mut Input<'_>) -> bool {
    input.next() && !is_event_keyword(&input.word)
}

impl Event {
    /// Reads what follows `event`, `endevent` included. `None` for an event of an unknown type.
    pub(crate) fn read(placement: &Placement, input: &mut Input<'_>) -> Option<Self> {
        let start = input.location();
        let name = input.name("the name of an event");
        input.next();
        let mut kind = std::mem::take(&mut input.word);
        let Some(read) = reader_of(&kind) else {
            kind = shown(&kind);
            input.error(format!(
                "unknown type \"{kind}\" of the event \"{}\"",
                shown(&name)
            ));
            input.skip_past("endevent");
            return None;
        };
        let delay = input.value("the delay of an event");
        input.next();
        let targets = input
            .word
            .split(['|', ',', ' ', '\t', ';'])
            .filter(|target| !target.is_empty() && *target != "none")
            .map(Into::into)
            .collect();
        let mut event = Self {
            ignored: name.starts_with("none_"),
            name,
            delay,
            random_delay: 0.0,
            departure_delay: None,
            targets,
            action: read(placement, input),
        };
        if let Action::Animation(Animation::Digital { submodel, .. }) = &event.action {
            input.error(format!(
                "the event \"{}\" uses the digital animation, which isn't supported: the submodel \"{}\" won't move",
                shown(&event.name),
                shown(submodel)
            ));
        }
        event.read_end(input);
        if input.word.is_empty() {
            input.missing_end(start, "endevent");
        }
        Some(event)
    }

    /// What every event may have at its end. The word read last is the first after the parameters of its kind.
    fn read_end(&mut self, input: &mut Input<'_>) {
        while !input.is("endevent") && !input.word.is_empty() {
            match input.word.as_str() {
                "randomdelay" => self.random_delay = input.value("the random delay of an event"),
                "departuredelay" => self.departure_delay = Some(input.value("the delay after the departure")),
                other => {
                    // passed over in silence by the original: a parameter too many has no effect
                    let other = shown(other);
                    input.warning(format!(
                        "\"{other}\" at the end of the event \"{}\" has no meaning",
                        shown(&self.name)
                    ));
                }
            }
            input.next();
        }
    }
}

type ReadAction = fn(&Placement, &mut Input<'_>) -> Action;

/// What reads the parameters of the type. It leaves the word after them as the word read last.
fn reader_of(kind: &str) -> Option<ReadAction> {
    let read: ReadAction = match kind {
        "updatevalues" => |_, input| {
            let (values, condition) = read_cell_values(input);
            Action::UpdateValues { values, condition }
        },
        "addvalues" => |_, input| {
            let (values, condition) = read_cell_values(input);
            Action::AddValues { values, condition }
        },
        "copyvalues" => |_, input| read_copy(input),
        "getvalues" => |_, input| single(input, |_| Action::GetValues),
        "putvalues" => read_put_values,
        "whois" => |_, input| read_who_is(input),
        "logvalues" => |_, input| single(input, |_| Action::LogValues),
        "multiple" => |_, input| read_multiple(input),
        "switch" => |_, input| read_switch(input),
        "trackvel" => |_, input| {
            single(input, |input| {
                Action::TrackVelocity(input.value("the speed limit of a track"))
            })
        },
        "trackbuckle" => |_, input| read_buckle(input),
        "disconnector" => |_, input| single(input, read_disconnector),
        "sound" => |_, input| read_sound(input),
        "texture" => |_, input| single(input, read_texture),
        "animation" => |_, input| read_animation(input),
        "lights" => |_, input| read_lights(input),
        "voltage" => |_, input| {
            single(input, |input| {
                Action::Voltage(input.value("the voltage of a power source"))
            })
        },
        "visible" => |_, input| {
            single(input, |input| {
                Action::Visible(input.value("whether nodes are visible"))
            })
        },
        "friction" => |_, input| {
            single(input, |input| {
                Action::Friction(input.value("the friction of the tracks"))
            })
        },
        "message" => |_, input| read_message(input),
        _ => return None,
    };
    Some(read)
}

/// For the types with a fixed number of parameters.
fn single(input: &mut Input<'_>, read: impl FnOnce(&mut Input<'_>) -> Action) -> Action {
    let action = read(input);
    input.next();
    action
}

fn read_cell_values(input: &mut Input<'_>) -> (CellValues, Condition) {
    input.next_cased();
    let text = (!input.is("*")).then(|| input.name_of_word("the text for a memory cell"));
    let mut value = || {
        input.next();
        (!input.is("*")).then(|| input.value_of_word("a value for a memory cell"))
    };
    let values = CellValues {
        text,
        values: [value(), value()],
    };
    let mut condition = Condition::default();
    input.next();
    while !input.word.is_empty() && !is_event_keyword(&input.word) {
        if input.is("condition") {
            condition.read(input);
        } else {
            let found = shown(&input.word);
            input.warning(format!("unknown word \"{found}\" in an event"));
            input.next();
        }
    }
    (values, condition)
}

/// The number at the start of the word, or the usual mask.
fn mask(input: &Input<'_>) -> i64 {
    leading_i64(&input.word).map_or(ALL_PARTS, |(mask, _)| mask)
}

fn read_copy(input: &mut Input<'_>) -> Action {
    let (mut source, mut bits) = (None, ALL_PARTS);
    let mut index = 0;
    while next_parameter(input) {
        match index {
            0 => source = some_name(input.name_of_word("the memory cell to copy")),
            1 => bits = mask(input),
            _ => {}
        }
        index += 1;
    }
    Action::CopyValues {
        source,
        parts: Parts::from_bits(bits),
    }
}

fn read_who_is(input: &mut Input<'_>) -> Action {
    let mut bits = None;
    while next_parameter(input) {
        bits = bits.or_else(|| Some(mask(input)));
    }
    Action::WhoIs {
        mask: bits.unwrap_or(ALL_PARTS),
    }
}

fn read_put_values(placement: &Placement, input: &mut Input<'_>) -> Action {
    let given = input.point("the place of a command");
    let position = if placement.gives_origin_again(given) {
        // a mistake of several includes in use, as pkp/w28.inc: the command is far from where it belongs, and stays where it has
        // always been
        input.note_origin_again();
        placement.place.moved(given)
    } else {
        // turned and scaled with the include as the nodes are, as of eu07/maszyna#599
        placement.place.point(given)
    };
    input.next_cased();
    let command = Command::from_text(&input.word);
    // what follows a "#" only makes the names of the events differ
    if command == Command::PassengerStopPoint
        && let Some(end) = input.word.find('#')
    {
        input.word.truncate(end);
    }
    let text = input.name_of_word("a command");
    let mut value = || {
        input.next();
        match input.is("none") {
            true => 0.0,
            false => input.value_of_word("a value of a command"),
        }
    };
    let values = [value(), value()];
    input.next();
    Action::PutValues {
        position,
        command,
        text,
        values,
    }
}

fn read_multiple(input: &mut Input<'_>) -> Action {
    let (mut children, mut condition, mut otherwise) = (Vec::new(), Condition::default(), false);
    while next_parameter(input) {
        match input.word.as_str() {
            "condition" => {
                condition.read(input);
                break;
            }
            "else" => otherwise = !otherwise,
            word if word.starts_with("none_") => {}
            _ => children.push(Child {
                event: input.name_of_word("the name of an event"),
                otherwise,
            }),
        }
    }
    Action::Multiple {
        children,
        condition,
        has_else: otherwise,
    }
}

fn read_switch(input: &mut Input<'_>) -> Action {
    let state = input.value("the state of a switch");
    let mut optional = |what: &str| next_parameter(input).then(|| input.value_of_word(what));
    let speed = optional("the speed of the blades");
    // the word which ended the parameters stays
    let lag = speed.and_then(|_| optional("the lag of the second blade"));
    if lag.is_some() {
        input.next();
    }
    Action::Switch { state, speed, lag }
}

fn read_buckle(input: &mut Input<'_>) -> Action {
    let amplitude = input.value("the amplitude of a buckle");
    let mut values = [None; 3];
    let mut full = true;
    for value in &mut values {
        if !next_parameter(input) {
            full = false;
            break;
        }
        *value = Some(input.value_of_word("the length, the centre or the side of a buckle"));
    }
    if full {
        input.next();
    }
    let [length, centre, side] = values;
    Action::TrackBuckle(Buckle::new(Some(amplitude), length, centre, side))
}

fn read_disconnector(input: &mut Input<'_>) -> Action {
    input.next();
    Action::Disconnector(match input.word.as_str() {
        "closed" => DisconnectorState::Closed,
        "open" => DisconnectorState::Open,
        "earthed" => DisconnectorState::Earthed,
        other => {
            let other = shown(other);
            input.error(format!(
                "expected the state of a disconnector, closed, open or earthed, found \"{other}\""
            ));
            DisconnectorState::Closed
        }
    })
}

fn read_sound(input: &mut Input<'_>) -> Action {
    let mode = input.value("how to play a sound");
    let mut radio_channel = 0;
    if next_parameter(input) {
        radio_channel = input.value_of_word("the radio channel of a sound");
        input.next();
    }
    Action::Sound { mode, radio_channel }
}

fn read_texture(input: &mut Input<'_>) -> Action {
    let slot: i32 = input.value("the number of a skin");
    Action::Texture {
        // a negative number is how the models write it
        slot: slot.saturating_abs().clamp(1, SKINS) as u8,
        skin: input.name("the name of a skin"),
        cell: some_name(input.name("the memory cell of a skin")),
    }
}

fn read_animation(input: &mut Input<'_>) -> Action {
    input.next();
    let kind = std::mem::take(&mut input.word);
    let animation = match kind.as_str() {
        "clip" | "channel" => {
            // the names inside of a model tell the case of their letters
            let name = input.cased_name("the name of a clip or a channel");
            let clip = kind == "clip";
            let usual = if clip { 1.0 } else { 0.0 };
            let given = next_parameter(input);
            let value = match given {
                true => input.value_of_word("the pace of a clip or the value of a channel"),
                false => {
                    input.warning(format!(
                        "\"{kind} {}\" has no number after it, {usual} it is",
                        shown(&name)
                    ));
                    usual
                }
            };
            if given {
                input.next();
            }
            return Action::Animation(match clip {
                true => Animation::Clip { name, pace: value },
                false => Animation::Channel { name, value },
            });
        }
        "rotate" | "translate" | "digital" => {
            let submodel = input.name("the name of a submodel");
            let values = [(); 4].map(|()| input.value("a value of an animation"));
            match kind.as_str() {
                "rotate" => Animation::Rotate { submodel, values },
                "translate" => Animation::Translate { submodel, values },
                _ => Animation::Digital { submodel, values },
            }
        }
        file if file.ends_with(".vmd") => Animation::File {
            file: file.replace('\\', "/").into(),
            submodel: input.name("the name of a submodel"),
            values: [(); 4].map(|()| input.value("a value of an animation")),
        },
        other => {
            let other = shown(other);
            input.error(format!("unknown kind \"{other}\" of an animation"));
            Animation::Rotate {
                submodel: "".into(),
                values: [0.0; 4],
            }
        }
    };
    input.next();
    Action::Animation(animation)
}

fn read_lights(input: &mut Input<'_>) -> Action {
    const MOST: usize = 8;
    let mut lights = [None; MOST];
    let mut index = 0;
    while next_parameter(input) {
        match lights.get_mut(index) {
            Some(light) => *light = Some(input.value_of_word("the state of a light")),
            None if index == MOST => input.warning("an event sets 8 lights at most, the others are left out"),
            None => {}
        }
        index += 1;
    }
    Action::Lights(lights)
}

fn read_message(input: &mut Input<'_>) -> Action {
    let mut message = String::new();
    while input.next_with(&Breaks::WORDS, rsz_text::Case::Kept)
        && !is_event_keyword(&input.word.to_ascii_lowercase())
    {
        if !message.is_empty() {
            message.push(' ');
        }
        message.push_str(&input.word);
    }
    input.word.make_ascii_lowercase();
    Action::Message(message)
}

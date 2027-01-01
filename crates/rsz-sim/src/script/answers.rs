// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/lua.cpp, world/Event.cpp
//! The objects of the scenery: memory cells, models, sounds, tracks, circuits and the overhead line.

use rsz_core::glam::DVec3;
use rsz_core::{InstanceId, MemCellId, TrackId, VehicleId, WireId};
use rsz_events::{Effect, Events, Play, PowerSourceId, SceneNode, World};
use rsz_scenery::{Animation, Buckle, DisconnectorState, Side, TrackKind, Way};
use rsz_script::LauncherId;
use rsz_script::request::{Bend, Disconnector, Kind, Playing, Reply, Request, SomeValues, Told};
use rsz_track::{SectionId, SourceId};

use super::watches::Waiting;
use super::{Asked, done, one, vehicle};

/// So many submodels are moved by scripts at most, besides those the events of the scenery move.
const MOST_PARTS: usize = 1 << 14;
/// The longest text for the players \[bytes\].
const LONGEST_MESSAGE: usize = 4096;
/// A speed which brings a part to its place within a step, whatever it is. Below 0, as an angle beyond a full turn is kept then.
const AT_ONCE: f64 = -1e9;

fn place(at: DVec3) -> Reply {
    Ok(vec![at.x.into(), at.y.into(), at.z.into()])
}

/// The name as the scenery has them, but for those of files and of clips.
fn low(name: &str) -> String {
    name.to_lowercase()
}

impl Asked<'_> {
    /// The object of a name, of the kinds which are only asked for here.
    pub fn find(&self, kind: Kind, name: &str) -> Option<u32> {
        let name = low(name);
        let wires = &self.rail.wires;
        match kind {
            Kind::Model => self.events.program().model(&name).map(|model| model.0),
            Kind::Sound => {
                // the last one of the name, as an event finds it
                let mut sounds = self.rail.content.places.sounds.iter();
                let place = sounds.rposition(|sound| sound.name.as_deref() == Some(&name))?;
                u32::try_from(place).ok()
            }
            Kind::Source => wires.find_source(&name).map(|source| source.0),
            Kind::Wire => wires.find(&name).map(|wire| wire.0),
            _ => None,
        }
    }

    fn name_of(&self, kind: Kind, id: u32) -> Option<String> {
        let program = self.events.program();
        let content = &self.rail.content;
        let index = id as usize;
        let name = match kind {
            Kind::Event if self.own.has(rsz_core::EventId(id)) => {
                return self.own.name(rsz_core::EventId(id)).map(str::to_owned);
            }
            Kind::Event => program.event_name(rsz_core::EventId(id)),
            Kind::Track => self.rail.network.track(TrackId(id))?.name.as_ref(),
            Kind::Circuit => {
                let sections = self.rail.network.sections();
                return match sections.get(index) {
                    Some(section) => Some(section.name.to_string()),
                    None => self.circuits.get(index - sections.len()).cloned(),
                };
            }
            Kind::Vehicle => return Some(self.rail.vehicles.vehicle(VehicleId(id))?.name().to_owned()),
            Kind::Cell => program.cell_name(MemCellId(id)),
            Kind::Model => match content.model(InstanceId(id)) {
                Some(model) => return model.name.map(|name| name.to_string()),
                None => program.pole(InstanceId(id))?.1.name.as_ref(),
            },
            Kind::Sound => content.places.sounds.get(index)?.name.as_ref(),
            Kind::Source => self.rail.wires.sources().get(index)?.name.as_ref(),
            Kind::Wire => self.rail.wires.wire(WireId(id))?.name.as_ref(),
            Kind::Launcher => None,
        };
        name.map(ToString::to_string)
    }

    fn position_of(&self, kind: Kind, id: u32) -> Option<DVec3> {
        let content = &self.rail.content;
        match kind {
            Kind::Event | Kind::Circuit | Kind::Source => None,
            Kind::Track => Some(self.rail.network.track(TrackId(id))?.middle),
            Kind::Vehicle => Some(self.rail.vehicles.vehicle(VehicleId(id))?.state.frame.position),
            Kind::Cell => self.events.program().cell_position(MemCellId(id)),
            Kind::Model => match content.model(InstanceId(id)) {
                Some(model) => Some(model.position()),
                None => Some(self.events.program().pole(InstanceId(id))?.1.position),
            },
            Kind::Sound => Some(content.places.sounds.get(id as usize)?.position),
            Kind::Wire => {
                let [one, other] = self.rail.wires.wire(WireId(id))?.ends;
                Some((one + other) / 2.0)
            }
            Kind::Launcher => match self.work.watches.get(LauncherId(id))? {
                Waiting::Launcher(launcher) => launcher.place.map(|(place, _)| place),
                _ => None,
            },
        }
    }

    fn write_cell(&mut self, cell: MemCellId, values: &SomeValues, add: bool) -> Reply {
        let text = values.text.as_deref().map(Into::into);
        self.events
            .update_cell(self.rail, cell, text.as_ref(), values.values, add);
        done()
    }

    fn lights(&self, model: InstanceId) -> Reply {
        let content = &self.rail.content;
        let first = content.model(model);
        let pole = self.events.program().pole(model).map(|(_, pole)| pole.lights);
        let now = self.rail.objects.get(model).map(|state| state.lights);
        let lights = (0..8).map(|index| {
            let now = now.and_then(|lights| lights[index]);
            let first = first
                .as_ref()
                .and_then(|place| place.lights.get(index).copied())
                .or(pole);
            Told::Number(now.or(first).unwrap_or_default().into())
        });
        Ok(vec![Told::List(lights.collect())])
    }

    fn skin(&self, model: InstanceId, slot: u8) -> Reply {
        let index = usize::from(slot).saturating_sub(1);
        let state = self.rail.objects.get(model);
        let now = state.and_then(|state| state.skins.get(index)?.clone());
        let place = self.rail.content.model(model);
        // several skins stand in one word of the scenery
        let first = || {
            place
                .as_ref()?
                .skin
                .as_ref()?
                .split('|')
                .nth(index)
                .map(Into::into)
        };
        one(now.or_else(first).map(|skin| skin.to_string()))
    }

    fn animate(&mut self, model: InstanceId, animation: Animation) -> Reply {
        let moves = matches!(animation, Animation::Rotate { .. } | Animation::Translate { .. });
        if moves && !self.events.move_known_part(model, &animation) {
            if self.work.parts.len() >= MOST_PARTS {
                return Err(format!("the scripts move {MOST_PARTS} submodels already"));
            }
            self.work.parts.go(model, &animation);
        }
        self.rail.apply(Effect::Animate { model, animation });
        done()
    }

    fn part(&self, model: InstanceId, submodel: &str) -> Reply {
        let is_own = |part: &rsz_events::MovedPart<'_>| part.model == model && &**part.submodel == submodel;
        let mut known = self.events.moved_parts().chain(self.work.parts.iter());
        let part = known.find(is_own);
        let (angles, shift, moving) = part.map_or_else(Default::default, |part| {
            (part.angles.as_dvec3(), part.shift, part.moving)
        });
        one(Told::table([
            ("angle_x", angles.x.into()),
            ("angle_y", angles.y.into()),
            ("angle_z", angles.z.into()),
            ("shift_x", shift.x.into()),
            ("shift_y", shift.y.into()),
            ("shift_z", shift.z.into()),
            ("moving", moving.into()),
        ]))
    }

    fn channel(&self, model: InstanceId, name: &str) -> Reply {
        let state = self.rail.objects.get(model);
        let mut channels = state.iter().flat_map(|state| &state.movement.channels);
        one(channels
            .find(|(own, _)| own.eq_ignore_ascii_case(name))
            .map(|(_, value)| *value))
    }

    fn track_state(&self, track: TrackId) -> Reply {
        let state = self.rail.network.state(track);
        Ok(vec![f64::from(state.set).into(), state.run_through.into()])
    }

    fn buckle(&mut self, track: TrackId, bend: &Bend) -> Reply {
        let buckle = Buckle {
            amplitude: bend.amplitude as f32,
            length: bend.length.map(|length| length as f32),
            centre: bend.centre.map(|centre| centre as f32),
            side: bend
                .to_left
                .map(|left| if left { Side::Left } else { Side::Right }),
        };
        self.rail.apply(Effect::TrackBuckle { track, buckle });
        done()
    }

    fn disconnect(&mut self, name: &str, state: Disconnector) -> Reply {
        let content = &self.rail.content;
        let mut there = content.line.iter().flat_map(|line| &line.disconnectors);
        if !there.any(|(_, own)| own.head.name.eq_ignore_ascii_case(name)) {
            return Err(format!("there is no disconnector \"{name}\""));
        }
        self.rail.apply(Effect::Disconnector {
            name: low(name).into(),
            state: match state {
                Disconnector::Closed => DisconnectorState::Closed,
                Disconnector::Open => DisconnectorState::Open,
                Disconnector::Earthed => DisconnectorState::Earthed,
            },
        });
        done()
    }

    fn does(&mut self, effect: Effect) -> Reply {
        self.rail.apply(effect);
        done()
    }

    /// Answers what is about the scenery. Nothing: it is about vehicles.
    #[rustfmt::skip] // a table
    pub(super) fn of_scenery(&mut self, request: &Request) -> Option<Reply> {
        let network = &self.rail.network;
        Some(match request {
            Request::Name(kind, id) => one(self.name_of(*kind, *id)),
            Request::Position(kind, id) => match self.position_of(*kind, *id) {
                Some(at) => place(at),
                None => one(Told::Nil),
            },
            Request::Show(kind, id, visible) => {
                let node = match kind {
                    Kind::Model => SceneNode::Model(InstanceId(*id)),
                    Kind::Track => SceneNode::Track(TrackId(*id)),
                    Kind::Wire => SceneNode::Wire(WireId(*id)),
                    kind => return Some(Err(format!("a {} can't be hidden", kind.word()))),
                };
                self.does(Effect::Visible { node, visible: *visible })
            }

            Request::CellUpdate(cell, values) => self.write_cell(*cell, values, false),
            Request::CellAdd(cell, values) => self.write_cell(*cell, values, true),
            Request::CellSend(cell, to) => one(self.events.send_cell(self.rail, *cell, *to)),
            Request::CellLog(cell) => {
                Events::log_cell(self.events, self.rail, *cell);
                let contents = self.events.cell(*cell).cloned().unwrap_or_default();
                let name = self.name_of(Kind::Cell, cell.0).unwrap_or_default();
                let text = crate::trial::words::cell(&name, &contents.text, contents.values);
                self.rail.out.push(crate::Happening::Script { error: false, text });
                done()
            }

            Request::ModelLights(model) => self.lights(*model),
            Request::ModelSetLights(model, lights) => self.does(Effect::Lights {
                model: *model,
                lights: lights.map(|light| light.map(|light| light as f32)),
            }),
            Request::ModelSkin(model, slot) => self.skin(*model, *slot),
            Request::ModelSetSkin(model, slot, skin) => {
                self.does(Effect::Skin { model: *model, slot: *slot, skin: skin.as_str().into() })
            }
            Request::ModelIsShown(model) => {
                let state = self.rail.objects.get(*model);
                one(state.and_then(|state| state.visible).unwrap_or(true))
            }
            Request::ModelTurn(model, submodel, values) => {
                self.animate(*model, Animation::Rotate { submodel: submodel.as_str().into(), values: at_speed(*values) })
            }
            Request::ModelShift(model, submodel, [x, y, z, speed]) => {
                // a shift has no way round
                let values = [*x, *y, *z, if *speed == 0.0 { -AT_ONCE } else { speed.abs() }];
                self.animate(*model, Animation::Translate { submodel: submodel.as_str().into(), values })
            }
            Request::ModelPart(model, submodel) => self.part(*model, submodel),
            Request::ModelPlay(model, clip, pace) => {
                self.animate(*model, Animation::Clip { name: clip.as_str().into(), pace: *pace })
            }
            Request::ModelSetChannel(model, channel, value) => {
                self.animate(*model, Animation::Channel { name: channel.as_str().into(), value: *value })
            }
            Request::ModelChannel(model, channel) => self.channel(*model, channel),

            Request::Sound(sound, playing) => self.does(Effect::Sound {
                sound: rsz_events::SoundId(sound.0),
                play: match playing {
                    Playing::Stop => Play::Stop,
                    Playing::Once => Play::Once,
                    Playing::Loop => Play::Loop,
                    Playing::Radio(channel) => Play::Radio(*channel),
                },
            }),

            Request::TrackKind(track) => match network.track(*track) {
                Some(track) => Ok(vec![kind_word(track.kind).into(), way_word(track.way).into()]),
                None => one(Told::Nil),
            },
            Request::TrackVehicles(track) => {
                let vehicles = network.state(*track).vehicles.iter();
                Ok(vec![Told::List(vehicles.map(|id| vehicle(*id)).collect())])
            }
            Request::TrackLength(track) => one(network.track(*track).map(|track| track.length)),
            // below 0 there is no limit
            Request::TrackLimit(track) => one(Some(network.velocity(*track)).filter(|limit| *limit >= 0.0)),
            Request::TrackSetLimit(track, limit) => {
                self.does(Effect::TrackVelocity { track: *track, velocity: *limit as f32 })
            }
            Request::TrackState(track) => self.track_state(*track),
            Request::TrackThrow { track, state, speed, lag } => self.does(Effect::Switch {
                track: *track,
                state: *state,
                speed: speed.map(|speed| speed as f32),
                lag: lag.map(|lag| lag as f32),
            }),
            Request::TrackBuckle(track, bend) => self.buckle(*track, bend),
            Request::Friction => one(f64::from(self.rail.vehicles.settings().friction)),
            Request::SetFriction(friction) => self.does(Effect::Friction(*friction as f32)),

            Request::CircuitAxles(circuit) => one(f64::from(network.axles(SectionId(circuit.0)))),

            Request::SourceVoltage(source) => match self.rail.wires.source_state(SourceId(source.0)) {
                Some(state) => {
                    Ok(vec![state.nominal_voltage.into(), state.voltage.into(), state.is_open().into()])
                }
                None => one(Told::Nil),
            },
            Request::SourceSetVoltage(source, voltage) => {
                self.does(Effect::Voltage { source: PowerSourceId(source.0), voltage: *voltage as f32 })
            }
            Request::Disconnect(name, state) => self.disconnect(name, *state),

            Request::Message(text) => {
                let end = text.floor_char_boundary(LONGEST_MESSAGE);
                self.does(Effect::Message(text[..end].to_owned()))
            }
            _ => return None,
        })
    }
}

/// Without a speed a part is at its place at once.
fn at_speed([x, y, z, speed]: [f64; 4]) -> [f64; 4] {
    [x, y, z, if speed == 0.0 { AT_ONCE } else { speed }]
}

fn kind_word(kind: TrackKind) -> &'static str {
    match kind {
        TrackKind::Plain => "plain",
        TrackKind::Switch => "switch",
        TrackKind::Table => "turntable",
        TrackKind::Cross => "crossing",
    }
}

fn way_word(way: Way) -> &'static str {
    match way {
        Way::Rail => "rail",
        Way::Road => "road",
        Way::Water => "water",
    }
}

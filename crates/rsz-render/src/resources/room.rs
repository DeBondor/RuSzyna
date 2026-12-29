// SPDX-License-Identifier: MPL-2.0
//! What goes to the card in a frame, and what leaves it: so many bytes and so long at most, and no more is kept than there is room for.

use std::time::{Duration, Instant};

use super::{ModelBuffers, ModelSlot, ModelState, Resources};
use crate::gpu::Gpu;
use crate::ids::ModelId;
use crate::memory::Full;
use crate::settings::Settings;
use crate::textures::{FORGOTTEN, PART};

/// When the card is full, everything goes which wasn't seen for so many frames.
const LATELY: u64 = 3;
/// Then nothing is sent for so many frames: the card gives the memory back once it has drawn what is on its way.
const RESTS: u32 = 20;
/// However full the card is, so many bytes are tried to be kept on it.
const LEAST_ROOM: u64 = 64 << 20;

impl Resources {
    /// Keeps no more than so many bytes of textures and models from now on, whatever the settings say.
    pub fn keep_within(&mut self, bytes: u64) {
        let bytes = bytes.max(LEAST_ROOM);
        self.limit = Some(self.limit.map_or(bytes, |limit| limit.min(bytes)));
    }

    /// The most bytes which are kept, if the card had no room for what the settings allow.
    pub fn limit(&self) -> Option<u64> {
        self.limit
    }

    /// Whether the card was full since this was asked last. What nobody sees was sent away then, and there is a [limit](Self::limit) now.
    pub fn take_full(&mut self) -> bool {
        std::mem::take(&mut self.was_full)
    }

    /// Behind a loading screen nobody sees how long a frame takes: until this is taken back, more is sent in one than
    /// [`Settings::upload_time`] allows for.
    pub fn set_patient(&mut self, patient: bool) {
        self.patient = patient;
    }

    /// Sends what waits and makes room. Called once a frame, before anything is seen.
    pub(crate) fn begin(&mut self, settings: &Settings) -> u64 {
        self.frame += 1;
        self.set_anisotropy(settings.anisotropy);
        self.textures.look_at_brushes();
        let budget = settings.memory_budget.min(self.limit.unwrap_or(u64::MAX));
        if self.rests > 0 {
            self.rests -= 1;
            self.make_room(budget, FORGOTTEN);
            return 0;
        }
        let until = (!self.patient)
            .then(|| Duration::try_from_secs_f32(settings.upload_time).ok())
            .flatten()
            .and_then(|time| Instant::now().checked_add(time));
        let is_late = || until.is_some_and(|until| Instant::now() >= until);
        let mut room = Ok(());
        let mut left = settings.upload_bytes;
        // without its triangles nothing is seen of a thing, so they go first, but not with all of the budget
        let mut for_models = left * 2 / 3;
        self.arriving.sort_by(|a, b| {
            self.models[a.index()]
                .distance
                .total_cmp(&self.models[b.index()].distance)
        });
        let arriving = std::mem::take(&mut self.arriving);
        for id in arriving {
            let slot = &mut self.models[id.index()];
            while for_models > 0 && room.is_ok() {
                match send(&self.gpu, slot, for_models.min(PART)) {
                    Ok(0) => break,
                    Ok(sent) => {
                        for_models -= sent.min(for_models);
                        left -= sent.min(left);
                        if is_late() {
                            for_models = 0;
                        }
                    }
                    Err(full) => room = Err(full),
                }
            }
            if matches!(slot.state, ModelState::Arriving(..)) {
                self.arriving.push(id);
            }
        }
        if room.is_ok() {
            // however long the models took, a part of a texture goes in each frame, too
            let (sent, of_textures) = self.textures.upload(&self.gpu, left, until);
            left -= sent.min(left);
            room = of_textures;
        }
        match room {
            Ok(()) => self.make_room(budget, FORGOTTEN),
            Err(Full) => self.run_short(),
        }
        settings.upload_bytes - left
    }

    /// The card has no room for the next thing, though the settings allow for it: from now on less is kept.
    fn run_short(&mut self) {
        let held = self.textures.bytes + self.model_bytes;
        self.keep_within(held / 4 * 3);
        tracing::warn!(
            held = held >> 20,
            limit = self.limit.unwrap_or_default() >> 20,
            "the graphics card is full: fewer textures and models are kept (MB)"
        );
        self.was_full = true;
        self.rests = RESTS;
        // something has to go also when hardly anything is there, or the next try would fail as this one did
        self.make_room(held / 4 * 3, LATELY);
        self.textures.tight = true;
    }

    /// Sends away what wasn't seen for `since` frames, until the rest is within the budget.
    fn make_room(&mut self, budget: u64, since: u64) {
        let held = self.textures.bytes + self.model_bytes;
        // with a gap between the two, so that it doesn't switch back and forth
        self.textures.tight = if self.textures.tight {
            held * 10 > budget * 8
        } else {
            held > budget
        };
        if held <= budget {
            return;
        }
        let mut over = held - budget;
        let textures = self
            .textures
            .forgotten(self.frame, since)
            .map(|(id, seen, bytes)| (seen, bytes, Ok(id)));
        let models = self.models.iter().enumerate().filter_map(|(index, slot)| {
            let there = slot.bytes > 0 && !slot.stays && slot.seen + since < self.frame;
            there.then_some((slot.seen, slot.bytes, Err(ModelId(index as u32))))
        });
        let mut leaving: Vec<_> = textures.chain(models).collect();
        // the longest unseen first, of those the largest
        leaving.sort_by_key(|&(seen, bytes, _)| (seen, std::cmp::Reverse(bytes)));
        for (_, bytes, thing) in leaving {
            if over == 0 {
                break;
            }
            match thing {
                Ok(id) => self.textures.evict(id),
                Err(id) => {
                    let slot = &mut self.models[id.index()];
                    self.model_bytes = self.model_bytes.saturating_sub(slot.bytes);
                    slot.bytes = 0;
                    slot.asked = false;
                    slot.state = ModelState::Absent;
                    self.weights.put(id.0, Vec::new());
                    self.arriving.retain(|other| *other != id);
                }
            }
            self.evicted += 1;
            over = over.saturating_sub(bytes);
        }
    }
}

/// Sends a part of a model, at most `budget` bytes. Returns how many were sent. With no room for it on the card it waits.
fn send(gpu: &Gpu, slot: &mut ModelSlot, budget: u64) -> Result<u64, Full> {
    let ModelState::Arriving(buffers, done) = &mut slot.state else {
        return Ok(0);
    };
    let mut sent = 0;
    let vertices: &[u8] = bytemuck::cast_slice(&slot.model.vertices);
    let places: &[u8] = bytemuck::cast_slice(&slot.model.places);
    let indices: &[u8] = bytemuck::cast_slice(&slot.model.indices);
    let buffers = match buffers {
        Some(buffers) => buffers,
        None => {
            let name = &slot.name;
            let made = gpu.roomy(|device| {
                let buffer = |bytes: usize, usage| {
                    device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some(name),
                        size: bytes.max(4) as u64,
                        usage: usage | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    })
                };
                ModelBuffers {
                    vertices: buffer(vertices.len(), wgpu::BufferUsages::VERTEX),
                    places: buffer(places.len(), wgpu::BufferUsages::VERTEX),
                    indices: buffer(indices.len(), wgpu::BufferUsages::INDEX),
                }
            });
            buffers.insert(made?)
        }
    };
    let budget = (budget & !3).max(4);
    for (bytes, buffer, start) in [
        (vertices, &buffers.vertices, 0),
        (places, &buffers.places, vertices.len() as u64),
        (indices, &buffers.indices, (vertices.len() + places.len()) as u64),
    ] {
        let from = done.saturating_sub(start).min(bytes.len() as u64);
        let count = (bytes.len() as u64 - from).min(budget - sent);
        if count > 0 && *done >= start {
            let part = &bytes[from as usize..(from + count) as usize];
            // on its way there it needs room, too
            gpu.roomy(|_| gpu.queue.write_buffer(buffer, from, part))?;
            *done += count;
            sent += count;
        }
    }
    if *done >= (vertices.len() + places.len() + indices.len()) as u64 {
        slot.model.vertices = Vec::new();
        slot.model.places = Vec::new();
        slot.model.indices = Vec::new();
        if let ModelState::Arriving(Some(buffers), _) = std::mem::take(&mut slot.state) {
            slot.state = ModelState::Whole(buffers);
        }
    }
    Ok(sent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PreparedTexture;
    use crate::common::own_gpu;
    use crate::material::Role;
    use crate::settings::Quality;

    /// What sending forty large textures takes of the thread which draws, with the limit by time and without it.
    #[test]
    #[ignore = "a measurement: run it alone, with --nocapture"]
    fn how_long_a_frame_sends() {
        let Some(gpu) = own_gpu() else { return };
        let ultra = Settings::of(Quality::Ultra);
        for round in 0..3 {
            for (name, upload_time) in [("only bytes", f32::INFINITY), ("time, too", ultra.upload_time)] {
                let settings = Settings {
                    upload_time,
                    ..ultra.clone()
                };
                let mut resources = Resources::new(&gpu);
                for number in 0..40 {
                    let id = resources.texture(&format!("large {number}"), Role::Diffuse);
                    let texels = vec![200; 2048 * 2048 * 4];
                    let texture = PreparedTexture::of_rgba(2048, 2048, texels).expect("a texture");
                    resources.supply_texture(id, texture);
                }
                let mut times = Vec::new();
                while resources.holdings().busy {
                    let start = Instant::now();
                    let sent = resources.begin(&settings);
                    times.push((start.elapsed().as_secs_f64() * 1000.0, sent >> 20));
                    gpu.queue.submit([]);
                    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
                }
                times.sort_by(|a, b| a.0.total_cmp(&b.0));
                let at = |share: f64| times[((times.len() - 1) as f64 * share) as usize];
                println!(
                    "{round}, {name}: {} frames, ms and MB: median {:.2?}, one of twenty over {:.2?}, the longest {:.2?}",
                    times.len(),
                    at(0.5),
                    at(0.95),
                    at(1.0)
                );
            }
        }
    }
}

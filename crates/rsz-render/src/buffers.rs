// SPDX-License-Identifier: MPL-2.0
//! Buffers written anew in each frame.

use bytemuck::Pod;

use crate::gpu::Gpu;

/// A buffer which gets larger when it has to.
#[derive(Debug)]
pub(crate) struct Growing {
    label: &'static str,
    usage: wgpu::BufferUsages,
    pub buffer: wgpu::Buffer,
}

fn make(gpu: &Gpu, label: &str, usage: wgpu::BufferUsages, size: u64) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// A buffer with something in it. Unlike one which is mapped as it is made, one the card has no room for ends nothing.
pub(crate) fn filled(gpu: &Gpu, label: &str, usage: wgpu::BufferUsages, contents: &[u8]) -> wgpu::Buffer {
    // the card takes whole words
    let whole = contents.len() & !3;
    let buffer = make(
        gpu,
        label,
        usage,
        (contents.len() as u64).next_multiple_of(4).max(4),
    );
    if whole > 0 {
        gpu.queue.write_buffer(&buffer, 0, &contents[..whole]);
    }
    if whole < contents.len() {
        let mut last = [0; 4];
        last[..contents.len() - whole].copy_from_slice(&contents[whole..]);
        gpu.queue.write_buffer(&buffer, whole as u64, &last);
    }
    buffer
}

impl Growing {
    pub fn new(gpu: &Gpu, label: &'static str, usage: wgpu::BufferUsages) -> Self {
        // room for one of the largest things kept in any of them
        Self {
            label,
            usage,
            buffer: make(gpu, label, usage, 4096),
        }
    }

    /// Replaces what is in it. What doesn't fit the card is left out.
    pub fn write<T: Pod>(&mut self, gpu: &Gpu, things: &[T]) {
        let bytes: &[u8] = bytemuck::cast_slice(things);
        let limits = gpu.device.limits();
        let most = limits.max_buffer_size.min(limits.max_storage_buffer_binding_size) as usize & !3;
        let bytes = bytes.get(..most).unwrap_or(bytes);
        let needed = bytes.len() as u64;
        if self.buffer.size() < needed {
            let size = needed.next_power_of_two().min(most as u64);
            self.buffer = make(gpu, self.label, self.usage, size);
        }
        if !bytes.is_empty() {
            gpu.queue.write_buffer(&self.buffer, 0, bytes);
        }
    }
}

// SPDX-License-Identifier: MPL-2.0
//! What the graphics card has room for, and what becomes of the game when it has none left, or finds a fault in what it is given.
//!
//! wgpu ends the program on every error nobody takes. A game puts a [`CardFaults`] there: it goes on, and learns of it. Without one, as in
//! the tests, an error stays what it is.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::gpu::Gpu;

/// So many faults go to the log. One in a picture comes again with each.
const TOLD: u32 = 20;
/// A card says it has less than this when it has none of its own.
const LEAST_CARD: u64 = 512 << 20;

/// Something couldn't be made, for the card has no room for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Full;

impl Gpu {
    /// Makes something large. When the card has no room left it says so, and nobody else is told.
    pub(crate) fn roomy<T>(&self, make: impl FnOnce(&wgpu::Device) -> T) -> Result<T, Full> {
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let made = make(&self.device);
        // it is known at once, nothing is waited for
        match pollster::block_on(scope.pop()) {
            None => Ok(made),
            Some(_) => Err(Full),
        }
    }

    /// Whether so many bytes of textures may be on the card together ([`GpuOptions::room`](crate::GpuOptions::room)). Whether they find room
    /// there is only known once they are made.
    pub(crate) fn may_hold(&self, bytes: u64) -> Result<(), Full> {
        match self.room {
            Some(room) if bytes > room => Err(Full),
            _ => Ok(()),
        }
    }

    /// Bytes of memory of the card. `None`: it has none of its own but takes that of the computer, or doesn't tell.
    /// On a Mac it is what the system says the card can hold, for they share their memory.
    pub fn memory(&self) -> Option<u64> {
        let info = self.adapter.get_info();
        if !tells_room(info.backend, info.device_type) {
            return None;
        }
        of_card(&self.adapter, info.backend).filter(|bytes| *bytes >= LEAST_CARD)
    }
}

/// Whether what a card says of its memory is how much a game may take. One which shares that of the computer says something else, but for
/// those of Apple: the system tells what they can hold without getting slow (`recommendedMaxWorkingSetSize`).
fn tells_room(backend: wgpu::Backend, kind: wgpu::DeviceType) -> bool {
    backend == wgpu::Backend::Metal || kind == wgpu::DeviceType::DiscreteGpu
}

/// wgpu has no word for it, so the interface below it is asked. Both calls only read what the driver has told when the card was found.
#[allow(
    unsafe_code,
    reason = "wgpu tells the memory of a card nowhere but in the interface of the system"
)]
fn of_card(adapter: &wgpu::Adapter, backend: wgpu::Backend) -> Option<u64> {
    #[cfg(any(windows, target_os = "linux"))]
    if backend == wgpu::Backend::Vulkan {
        /// `VK_MEMORY_HEAP_DEVICE_LOCAL_BIT`
        const OWN: u32 = 1;
        // SAFETY: the adapter outlives what is read from it here, and nothing is changed or destroyed
        let known = unsafe {
            let raw = adapter.as_hal::<wgpu::hal::api::Vulkan>()?;
            let instance = raw.shared_instance().raw_instance();
            instance.get_physical_device_memory_properties(raw.raw_physical_device())
        };
        let count = known.memory_heap_count as usize;
        let heaps = known.memory_heaps.iter().take(count);
        // the largest one: a small second one is a window for the processor
        return heaps
            .filter(|heap| heap.flags.as_raw() & OWN != 0)
            .map(|heap| heap.size)
            .max();
    }
    #[cfg(windows)]
    if backend == wgpu::Backend::Dx12 {
        // SAFETY: as above
        let known = unsafe { adapter.as_hal::<wgpu::hal::api::Dx12>()?.as_raw().GetDesc1() };
        return known.ok().map(|known| known.DedicatedVideoMemory as u64);
    }
    #[cfg(target_vendor = "apple")]
    if backend == wgpu::Backend::Metal {
        use objc2_metal::MTLDevice;
        // SAFETY: as above
        let known = unsafe {
            adapter
                .as_hal::<wgpu::hal::api::Metal>()?
                .raw_device()
                .recommendedMaxWorkingSetSize()
        };
        return Some(known);
    }
    let _ = (adapter, backend);
    None
}

/// The errors of a graphics card nobody else takes. They no longer end the program: they go to the log, the first of them, and whoever owns
/// the card asks here whether it has run out of memory.
#[derive(Debug, Default)]
pub struct CardFaults {
    full: AtomicBool,
    count: AtomicU32,
}

impl CardFaults {
    /// Takes the errors of a card from now on.
    pub fn watch(gpu: &Gpu) -> Arc<Self> {
        let faults = Arc::new(Self::default());
        let own = Arc::clone(&faults);
        gpu.device
            .on_uncaptured_error(Arc::new(move |error: wgpu::Error| own.take(&error)));
        faults
    }

    fn take(&self, error: &wgpu::Error) {
        if matches!(error, wgpu::Error::OutOfMemory { .. }) {
            self.full.store(true, Ordering::Relaxed);
        }
        match self.count.fetch_add(1, Ordering::Relaxed) {
            number if number < TOLD => tracing::error!("the graphics card: {error}"),
            TOLD => tracing::error!("the graphics card: the further faults aren't told"),
            _ => {}
        }
    }

    /// The card was lost, as its driver says it. When it does so for want of memory, all is as after any other thing which found no room.
    pub fn lost(&self, message: &str) {
        if message.to_ascii_lowercase().contains("memory") {
            self.full.store(true, Ordering::Relaxed);
        }
    }

    /// Whether something the renderer can't do without found no room on the card, since this was asked last. What was made then is of no use,
    /// so a new [`Renderer`](crate::Renderer) is needed, with less in it.
    pub fn take_full(&self) -> bool {
        self.full.swap(false, Ordering::Relaxed)
    }

    /// How many errors there were.
    pub fn count(&self) -> u32 {
        self.count.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::own_gpu;

    const MB: u64 = 1 << 20;

    /// A device which gets only so many percent of the memory of the card. Nothing when that isn't enough for a device.
    fn with_share(share: u8) -> Option<Gpu> {
        let mut entrance = wgpu::InstanceDescriptor::new_without_display_handle();
        entrance.backends = wgpu::Backends::PRIMARY;
        entrance.memory_budget_thresholds.for_resource_creation = Some(share);
        let instance = wgpu::Instance::new(entrance);
        let request = wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        };
        let adapter = pollster::block_on(instance.request_adapter(&request)).ok()?;
        let made = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()));
        let (device, queue) = made.ok()?;
        Some(Gpu {
            instance,
            adapter,
            device,
            queue,
            ..own_gpu()?
        })
    }

    /// The system gives this device only a small part of the memory of the card: what goes beyond fails as it does on a full one.
    #[test]
    fn a_card_which_is_full_says_so_and_ends_nothing() {
        let Some(whole) = own_gpu().and_then(|gpu| gpu.memory()) else {
            println!("SKIPPED, the card doesn't tell its memory");
            return;
        };
        // the system counts what the tests beside this one hold as well: the smallest share is taken with which there is a device at all, but
        // never so much that whoever works at this computer would feel it
        let least = (300 * MB * 100).div_ceil(whole).clamp(1, 99) as u8;
        let shares = [1, 2, 4, 8].map(|times: u8| least.saturating_mul(times).min(99));
        let Some((share, gpu)) = shares
            .into_iter()
            .find_map(|share| Some((share, with_share(share)?)))
        else {
            println!("SKIPPED, the tests beside this one fill the card");
            return;
        };
        println!("the card has {} MB, {share} % of it are given", whole / MB);
        let fill = |device: &wgpu::Device| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("filling"),
                size: 32 * MB,
                usage: wgpu::BufferUsages::VERTEX,
                mapped_at_creation: false,
            })
        };
        // whoever asks for room is told, and nobody else: there is no one here to take an error, so one would end the test
        let mut kept = Vec::new();
        let full = (0..whole / (32 * MB)).find_map(|_| match gpu.roomy(fill) {
            Ok(buffer) => {
                kept.push(buffer);
                None
            }
            Err(full) => Some(full),
        });
        if full.is_none() {
            println!("SKIPPED, this driver doesn't tell wgpu what is in use");
            return;
        }
        println!("full after {} of 32 MB", kept.len());
        // what nobody asked room for goes to whoever owns the card, once. The tests beside this one may give some back meanwhile
        let faults = CardFaults::watch(&gpu);
        let mut more = Vec::new();
        while faults.count() == 0 && more.len() < 64 {
            more.push(fill(&gpu.device));
        }
        assert_eq!((faults.take_full(), faults.take_full()), (true, false));
    }

    #[test]
    fn a_card_which_takes_the_memory_of_the_computer_tells_it_only_on_a_mac() {
        use wgpu::{Backend, DeviceType};
        for backend in [Backend::Vulkan, Backend::Dx12] {
            assert!(tells_room(backend, DeviceType::DiscreteGpu));
            assert!(!tells_room(backend, DeviceType::IntegratedGpu));
        }
        assert!(tells_room(Backend::Metal, DeviceType::IntegratedGpu));
    }

    #[test]
    fn errors_go_to_the_log_and_end_nothing_once_somebody_takes_them() {
        let Some(gpu) = own_gpu() else { return };
        let wrong = || {
            gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("too large"),
                size: gpu.device.limits().max_buffer_size + 4,
                usage: wgpu::BufferUsages::VERTEX,
                mapped_at_creation: false,
            })
        };
        let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(wrong())));
        assert!(ended.is_err(), "in a test an error is still one");
        let faults = CardFaults::watch(&gpu);
        for _ in 0..100 {
            wrong();
        }
        assert_eq!((faults.count(), faults.take_full()), (100, false));
        // a driver which gives up for want of memory
        faults.lost("Out of memory");
        assert_eq!((faults.take_full(), faults.take_full()), (true, false));
        faults.lost("Device is lost");
        assert!(!faults.take_full());
    }
}

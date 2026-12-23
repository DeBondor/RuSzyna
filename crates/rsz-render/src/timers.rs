// SPDX-License-Identifier: MPL-2.0
//! How long the card works on each pass. The times are read back some frames later, and nothing waits for them.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::gpu::Gpu;

/// How long the card worked on a frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Times {
    /// Which frame it was: they are counted from 1.
    pub frame: u64,
    /// From the beginning of the first pass to the end of the last one, milliseconds.
    pub whole: f32,
    /// The passes in the order they were recorded in. Passes of the same name are added up.
    pub passes: Vec<PassTime>,
}

/// How long the card worked on a pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PassTime {
    /// What it draws or works out. Passes of the effects begin with the name of the effect.
    pub name: &'static str,
    /// Milliseconds.
    pub milliseconds: f32,
    /// It is a part of another one, whose time holds it already. The card works on several things of a pass at a time, so these times
    /// say less than the others.
    pub within: bool,
}

impl Times {
    /// Milliseconds of all passes of a name with its shares of other passes; 0 if there were none.
    pub fn of(&self, name: &str) -> f32 {
        let named = self.passes.iter().filter(|pass| pass.name == name);
        named.map(|pass| pass.milliseconds).sum()
    }
}

/// The most passes measured in a frame.
const SPANS: usize = 256;
/// Frames on their way through the card at a time.
const FRAMES: usize = 4;
/// Bytes of a time.
const TIME: u64 = 8;
const BYTES: u64 = SPANS as u64 * 2 * TIME;

#[derive(Clone, Copy, Debug)]
struct Span {
    name: &'static str,
    first: u32,
    last: Option<u32>,
    within: bool,
}

/// Begun, not yet ended.
#[must_use = "a pass which is not ended is not measured"]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mark(Option<usize>);

const FREE: u8 = 0;
const WAITING: u8 = 1;
const READY: u8 = 2;
const LOST: u8 = 3;

/// The times of a frame on their way back.
#[derive(Debug)]
struct Reading {
    buffer: wgpu::Buffer,
    state: Arc<AtomicU8>,
    frame: u64,
    spans: Vec<Span>,
}

#[derive(Debug)]
struct Clock {
    set: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    readings: Vec<Reading>,
    /// Nanoseconds of a step.
    period: f32,
    /// The clock can be read between passes, and within them.
    between: bool,
    within: bool,
}

/// Measures the passes, if it is switched on and the card has a clock.
#[derive(Debug, Default)]
pub(crate) struct Timers {
    clock: Option<Clock>,
    /// The passes of the frame being recorded; `None` when it is not measured.
    spans: RefCell<Option<Vec<Span>>>,
    /// Which of the readings the frame goes to.
    reading: usize,
    times: Option<Times>,
}

impl Timers {
    /// Switches it on or off. Returns whether it is on.
    pub fn switch(&mut self, gpu: &Gpu, on: bool) -> bool {
        if !on || !gpu.has(wgpu::Features::TIMESTAMP_QUERY) {
            *self = Self::default();
        } else if self.clock.is_none() {
            let buffer = |label, usage| {
                gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size: BYTES,
                    usage,
                    mapped_at_creation: false,
                })
            };
            self.clock = Some(Clock {
                set: gpu.device.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("times"),
                    ty: wgpu::QueryType::Timestamp,
                    count: SPANS as u32 * 2,
                }),
                resolved: buffer(
                    "times",
                    wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                ),
                readings: (0..FRAMES)
                    .map(|_| Reading {
                        buffer: buffer(
                            "times read back",
                            wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                        ),
                        state: Arc::new(AtomicU8::new(FREE)),
                        frame: 0,
                        spans: Vec::new(),
                    })
                    .collect(),
                period: gpu.queue.get_timestamp_period(),
                between: gpu.has(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS),
                within: gpu.has(wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES),
            });
        }
        self.clock.is_some()
    }

    /// The last times that came back.
    pub fn times(&self) -> Option<&Times> {
        self.times.as_ref()
    }

    /// Begins a frame. A frame is not measured while all readings are on their way.
    pub fn begin(&mut self, frame: u64) {
        let spans = self.spans.get_mut();
        *spans = None;
        let Some(clock) = &mut self.clock else { return };
        for reading in &mut clock.readings {
            match reading.state.load(Ordering::Acquire) {
                READY => {
                    if self.times.as_ref().is_none_or(|times| times.frame < reading.frame)
                        && let Ok(mapped) = reading.buffer.slice(..).get_mapped_range()
                    {
                        let steps: Vec<u64> = mapped
                            .as_chunks::<8>()
                            .0
                            .iter()
                            .map(|bytes| u64::from_le_bytes(*bytes))
                            .collect();
                        self.times = Some(add_up(reading.frame, &reading.spans, &steps, clock.period));
                    }
                    reading.buffer.unmap();
                    reading.state.store(FREE, Ordering::Release);
                }
                LOST => reading.state.store(FREE, Ordering::Release),
                _ => {}
            }
        }
        let free = clock
            .readings
            .iter()
            .position(|reading| reading.state.load(Ordering::Acquire) == FREE);
        if let Some(free) = free {
            self.reading = free;
            clock.readings[free].frame = frame;
            *spans = Some(Vec::new());
        }
    }

    fn open(&self, name: &'static str) -> Option<(usize, u32)> {
        let mut spans = self.spans.borrow_mut();
        let spans = spans.as_mut()?;
        if spans.len() >= SPANS {
            return None;
        }
        let within = spans.iter().any(|span| span.last.is_none());
        let first = spans.len() as u32 * 2;
        spans.push(Span {
            name,
            first,
            last: None,
            within,
        });
        Some((spans.len() - 1, first))
    }

    fn close(&self, mark: Mark) -> Option<u32> {
        let mut spans = self.spans.borrow_mut();
        let span = spans.as_mut()?.get_mut(mark.0?)?;
        span.last = Some(span.first + 1);
        span.last
    }

    /// Begins to measure what is recorded from here on, outside of a pass. What is begun before another one has ended is a part of it.
    pub fn start(&self, encoder: &mut wgpu::CommandEncoder, name: &'static str) -> Mark {
        let Some(clock) = &self.clock else { return Mark(None) };
        let Some((span, query)) = self.open(name) else {
            return Mark(None);
        };
        clock.read(encoder, query);
        Mark(Some(span))
    }

    /// Ends it.
    pub fn stop(&self, encoder: &mut wgpu::CommandEncoder, mark: Mark) {
        if let (Some(clock), Some(query)) = (&self.clock, self.close(mark)) {
            clock.read(encoder, query);
        }
    }

    /// Begins to measure what is drawn from here on in a pass, if the card can.
    pub fn start_within(&self, pass: &mut wgpu::RenderPass<'_>, name: &'static str) -> Mark {
        let Some(clock) = self.clock.as_ref().filter(|clock| clock.within) else {
            return Mark(None);
        };
        let Some((span, query)) = self.open(name) else {
            return Mark(None);
        };
        pass.write_timestamp(&clock.set, query);
        Mark(Some(span))
    }

    /// Ends it.
    pub fn stop_within(&self, pass: &mut wgpu::RenderPass<'_>, mark: Mark) {
        if let (Some(clock), Some(query)) = (&self.clock, self.close(mark)) {
            pass.write_timestamp(&clock.set, query);
        }
    }

    /// Ends the frame: the last commands of its encoder.
    pub fn end(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let (Some(clock), Some(spans)) = (&mut self.clock, self.spans.get_mut()) else {
            return;
        };
        let written = spans.len() as u32 * 2;
        // a clock which was never read holds no time, and asking for it is an error
        if written == 0 || spans.iter().any(|span| span.last.is_none()) {
            *self.spans.get_mut() = None;
            return;
        }
        let reading = &mut clock.readings[self.reading];
        encoder.resolve_query_set(&clock.set, 0..written, &clock.resolved, 0);
        encoder.copy_buffer_to_buffer(&clock.resolved, 0, &reading.buffer, 0, u64::from(written) * TIME);
        reading.spans.clone_from(spans);
    }

    /// Asks for the times once the frame has gone to the card.
    pub fn sent(&mut self) {
        let (Some(clock), Some(_)) = (&self.clock, self.spans.get_mut().take()) else {
            return;
        };
        let reading = &clock.readings[self.reading];
        reading.state.store(WAITING, Ordering::Release);
        let state = Arc::clone(&reading.state);
        reading
            .buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                state.store(if result.is_ok() { READY } else { LOST }, Ordering::Release);
            });
    }
}

impl Clock {
    fn read(&self, encoder: &mut wgpu::CommandEncoder, query: u32) {
        if self.between {
            encoder.write_timestamp(&self.set, query);
        } else {
            // some cards read the clock at the beginning of a pass only: an empty one will do
            encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("clock"),
                timestamp_writes: Some(wgpu::ComputePassTimestampWrites {
                    query_set: &self.set,
                    beginning_of_pass_write_index: Some(query),
                    end_of_pass_write_index: None,
                }),
            });
        }
    }
}

fn add_up(frame: u64, spans: &[Span], steps: &[u64], period: f32) -> Times {
    let time = |query: u32| steps.get(query as usize).copied().unwrap_or(0);
    let long = |from: u64, to: u64| (to.saturating_sub(from) as f64 * f64::from(period) / 1e6) as f32;
    let mut times = Times {
        frame,
        ..Times::default()
    };
    let (mut begin, mut end) = (u64::MAX, 0);
    for span in spans {
        let (first, last) = (time(span.first), time(span.last.unwrap_or(span.first)));
        (begin, end) = (begin.min(first), end.max(last));
        let milliseconds = long(first, last);
        let same = |pass: &&mut PassTime| pass.name == span.name && pass.within == span.within;
        match times.passes.iter_mut().find(same) {
            Some(pass) => pass.milliseconds += milliseconds,
            None => times.passes.push(PassTime {
                name: span.name,
                milliseconds,
                within: span.within,
            }),
        }
    }
    times.whole = long(begin, end);
    times
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_added_up_by_name() {
        let span = |name, first: u32, within| Span {
            name,
            first,
            last: Some(first + 1),
            within,
        };
        let spans = [
            span("shadows", 0, false),
            span("shadows", 2, false),
            span("scene", 4, false),
            span("glows", 6, true),
        ];
        // steps of 10 ns
        let steps = [1000, 101_000, 101_000, 151_000, 200_000, 500_000, 300_000, 310_000];
        let times = add_up(7, &spans, &steps, 10.0);
        assert_eq!(times.frame, 7);
        assert!((times.whole - 4.99).abs() < 1e-4, "{}", times.whole);
        assert!((times.of("shadows") - 1.5).abs() < 1e-4);
        assert!((times.of("scene") - 3.0).abs() < 1e-4);
        assert_eq!(
            times.passes.iter().map(|pass| pass.within).collect::<Vec<_>>(),
            [false, false, true]
        );
        assert_eq!(times.of("nothing"), 0.0);
        // a clock that jumped back gives no time below zero
        assert_eq!(add_up(1, &spans[..1], &[500, 100], 1.0).whole, 0.0);
        assert_eq!(add_up(1, &[], &[], 1.0).whole, 0.0);
    }
}

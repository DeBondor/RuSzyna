// SPDX-License-Identifier: MPL-2.0
//! How long the card works on each pass. The times are read back some frames later, and nothing waits for them.
//!
//! The times of a frame are collected at the beginning of the next one. In the commands of the same frame Vulkan on a Radeon gave
//! older times, without an error: wrong whenever two frames have not the same passes. Commands of their own between the frames
//! gave the right ones, but made a frame of 5.5 ms last 9 ms.
//!
//! Cards of Apple read the clock at the edges of a pass alone, and passes which need nothing of each other run side by side. So a pass made
//! only to read the clock is over long before the picture is. There the passes at the end of a picture, which wait for all it is made of, read the
//! clock themselves ([`Timers::ends`]), and a picture begins no sooner than the one before it has ended: the card begins one early, beside the
//! last work on the other. Nothing holds back the collecting of the times there until the last pass has written its own, so they are collected
//! only from a picture the card is done with.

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
    /// The passes in the order they were recorded in. Passes of the same name are added up. Empty while only an effect needs the time
    /// of the frame, and nobody [measures](crate::Renderer::measure).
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

/// How closely the card is timed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Detail {
    /// Not at all.
    #[default]
    Nothing,
    /// Only the whole frame, which costs next to nothing.
    Frame,
    /// Every pass. They can overlap less then, which costs the card a little.
    Passes,
}

/// The most passes measured in a frame.
const SPANS: usize = 256;
/// The name of the only span when the passes are not measured.
const FRAME: &str = "";
/// Frames on their way through the card at a time, with the one being recorded and the one not collected yet.
const FRAMES: usize = 5;
/// The same where a frame is collected only when the card is done with it, which is some frames later.
const FRAMES_DONE: usize = 8;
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
/// The frame has gone to the card.
const SENT: u8 = 1;
/// The commands which collect the times are being recorded.
const COLLECTED: u8 = 2;
/// Those have gone to the card too.
const WAITING: u8 = 3;
const READY: u8 = 4;
const LOST: u8 = 5;
/// The frame has gone to the card, and its times can't be collected before that is done with it. [`SENT`] follows.
const DRAWING: u8 = 6;

/// The times of a frame on their way back.
#[derive(Debug)]
struct Reading {
    /// Its own, or a part of one for all, so that no other frame writes there before the times are collected.
    set: wgpu::QuerySet,
    /// Where its part begins.
    from: u32,
    buffer: wgpu::Buffer,
    state: Arc<AtomicU8>,
    frame: u64,
    spans: Vec<Span>,
}

#[derive(Debug)]
struct Clock {
    resolved: wgpu::Buffer,
    readings: Vec<Reading>,
    /// Nanoseconds of a step.
    period: f32,
    /// What fills the pass which is made to read the clock between others, where it can't be read there without one.
    empty: Option<wgpu::ComputePipeline>,
    /// The clock can be read within passes.
    within: bool,
}

/// Measures the passes, if it is switched on and the card has a clock.
#[derive(Debug, Default)]
pub(crate) struct Timers {
    clock: Option<Clock>,
    detail: Detail,
    /// The passes of the frame being recorded; `None` when it is not measured.
    spans: RefCell<Option<Vec<Span>>>,
    /// When the last measured picture ended by the clock of the card, where the next one begins before that.
    ended: u64,
    /// Which of the readings the frame goes to.
    reading: usize,
    times: Option<Times>,
}

impl Timers {
    /// Switches it on or off. Returns whether it is on.
    pub fn switch(&mut self, gpu: &Gpu, detail: Detail) -> bool {
        let between = gpu.has(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);
        if detail == Detail::Nothing || !gpu.has(wgpu::Features::TIMESTAMP_QUERY) {
            *self = Self::default();
            return false;
        }
        self.detail = detail;
        if self.clock.is_none() {
            let buffer = |label, usage| {
                gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size: BYTES,
                    usage,
                    mapped_at_creation: false,
                })
            };
            let set = |count| {
                gpu.device.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("times"),
                    ty: wgpu::QueryType::Timestamp,
                    count,
                })
            };
            let each = SPANS as u32 * 2;
            // a program has some thirty of them at most on a card of Apple, however small they are, and its device is lost with one more
            let one = (!between).then(|| set(each * FRAMES_DONE as u32));
            self.clock = Some(Clock {
                resolved: buffer(
                    "times",
                    wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                ),
                readings: (0..if between { FRAMES } else { FRAMES_DONE })
                    .map(|number| Reading {
                        set: one.clone().unwrap_or_else(|| set(each)),
                        from: one.as_ref().map_or(0, |_| number as u32 * each),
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
                empty: (!between).then(|| nothing(gpu)),
                within: gpu.has(wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES),
            });
        }
        true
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
        clock.readings.sort_by_key(|reading| reading.frame);
        for reading in &mut clock.readings {
            match reading.state.load(Ordering::Acquire) {
                READY => {
                    if self
                        .times
                        .as_ref()
                        .is_none_or(|times| times.frame < reading.frame)
                        && let Ok(mapped) = reading.buffer.slice(..).get_mapped_range()
                    {
                        let steps: Vec<u64> = mapped
                            .as_chunks::<8>()
                            .0
                            .iter()
                            .map(|bytes| u64::from_le_bytes(*bytes))
                            .collect();
                        let (times, ended) =
                            add_up(reading.frame, &reading.spans, &steps, clock.period, self.ended);
                        self.times = Some(times);
                        if clock.empty.is_some() {
                            self.ended = ended;
                        }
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
        if (name == FRAME) != (self.detail == Detail::Frame) {
            return None;
        }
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

    /// The first commands of a frame: collects the times of the last one, and begins to measure the whole frame, unless its passes
    /// are measured.
    pub fn start_frame(&self, encoder: &mut wgpu::CommandEncoder) -> Mark {
        let Some(clock) = &self.clock else {
            return Mark(None);
        };
        for reading in &clock.readings {
            if reading.state.load(Ordering::Acquire) == SENT {
                let written = reading.spans.len() as u32 * 2;
                let bytes = u64::from(written) * TIME;
                encoder.resolve_query_set(
                    &reading.set,
                    reading.from..reading.from + written,
                    &clock.resolved,
                    0,
                );
                encoder.copy_buffer_to_buffer(&clock.resolved, 0, &reading.buffer, 0, bytes);
                reading.state.store(COLLECTED, Ordering::Release);
            }
        }
        self.start(encoder, FRAME)
    }

    /// Begins to measure what is recorded from here on, outside of a pass. What is begun before another one has ended is a part of it.
    pub fn start(&self, encoder: &mut wgpu::CommandEncoder, name: &'static str) -> Mark {
        let Some(clock) = &self.clock else {
            return Mark(None);
        };
        let Some((span, query)) = self.open(name) else {
            return Mark(None);
        };
        clock.read(encoder, &clock.readings[self.reading], query);
        Mark(Some(span))
    }

    /// Ends it.
    pub fn stop(&self, encoder: &mut wgpu::CommandEncoder, mark: Mark) {
        if let (Some(clock), Some(query)) = (&self.clock, self.close(mark)) {
            clock.read(encoder, &clock.readings[self.reading], query);
        }
    }

    /// For a pass at the end of a picture, or what may be one: where it has to read the clock itself for the time of the whole picture.
    pub fn ends(&self) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        let clock = self.clock.as_ref().filter(|clock| clock.empty.is_some())?;
        let mut spans = self.spans.borrow_mut();
        let spans = spans.as_mut().filter(|spans| spans.len() < SPANS)?;
        let first = spans.len() as u32 * 2;
        spans.push(Span {
            name: FRAME,
            first,
            last: Some(first + 1),
            within: false,
        });
        let reading = &clock.readings[self.reading];
        Some(wgpu::RenderPassTimestampWrites {
            query_set: &reading.set,
            beginning_of_pass_write_index: Some(reading.from + first),
            end_of_pass_write_index: Some(reading.from + first + 1),
        })
    }

    /// Begins to measure what is drawn from here on in a pass, if the card can.
    pub fn start_within(&self, pass: &mut wgpu::RenderPass<'_>, name: &'static str) -> Mark {
        let Some(clock) = self.clock.as_ref().filter(|clock| clock.within) else {
            return Mark(None);
        };
        let Some((span, query)) = self.open(name) else {
            return Mark(None);
        };
        let reading = &clock.readings[self.reading];
        pass.write_timestamp(&reading.set, reading.from + query);
        Mark(Some(span))
    }

    /// Ends it.
    pub fn stop_within(&self, pass: &mut wgpu::RenderPass<'_>, mark: Mark) {
        if let (Some(clock), Some(query)) = (&self.clock, self.close(mark)) {
            let reading = &clock.readings[self.reading];
            pass.write_timestamp(&reading.set, reading.from + query);
        }
    }

    /// The commands of the frame have gone to the card.
    pub fn sent(&mut self, queue: &wgpu::Queue) {
        let Some(clock) = &mut self.clock else { return };
        for reading in &clock.readings {
            if reading.state.load(Ordering::Acquire) == COLLECTED {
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
        // a clock which was never read holds no time
        if let Some(spans) = self.spans.get_mut().take()
            && !spans.is_empty()
            && spans.iter().all(|span| span.last.is_some())
        {
            let reading = &mut clock.readings[self.reading];
            reading.spans = spans;
            if clock.empty.is_some() {
                reading.state.store(DRAWING, Ordering::Release);
                let state = Arc::clone(&reading.state);
                queue.on_submitted_work_done(move || state.store(SENT, Ordering::Release));
            } else {
                reading.state.store(SENT, Ordering::Release);
            }
        }
    }
}

impl Clock {
    fn read(&self, encoder: &mut wgpu::CommandEncoder, reading: &Reading, query: u32) {
        let (set, query) = (&reading.set, reading.from + query);
        if let Some(empty) = &self.empty {
            // some cards read the clock at the beginning of a pass only. Apple's leave out one without any work, and its time with it
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("clock"),
                timestamp_writes: Some(wgpu::ComputePassTimestampWrites {
                    query_set: set,
                    beginning_of_pass_write_index: Some(query),
                    end_of_pass_write_index: None,
                }),
            });
            pass.set_pipeline(empty);
            pass.dispatch_workgroups(1, 1, 1);
        } else {
            encoder.write_timestamp(set, query);
        }
    }
}

/// A program which does nothing.
fn nothing(gpu: &Gpu) -> wgpu::ComputePipeline {
    let module = gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("clock"),
        source: wgpu::ShaderSource::Wgsl("@compute @workgroup_size(1) fn nothing() {}".into()),
    });
    gpu.device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("clock"),
            layout: None,
            module: &module,
            entry_point: None,
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        })
}

/// The times of a frame, and when it ended. It began no sooner than `before`.
fn add_up(frame: u64, spans: &[Span], steps: &[u64], period: f32, before: u64) -> (Times, u64) {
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
        if span.name == FRAME {
            continue;
        }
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
    times.whole = long(begin.max(before), end);
    (times, end.max(before))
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
        let steps = [
            1000, 101_000, 101_000, 151_000, 200_000, 500_000, 300_000, 310_000,
        ];
        let (times, ended) = add_up(7, &spans, &steps, 10.0, 0);
        assert_eq!(ended, 500_000);
        assert_eq!(times.frame, 7);
        assert!((times.whole - 4.99).abs() < 1e-4, "{}", times.whole);
        assert!((times.of("shadows") - 1.5).abs() < 1e-4);
        assert!((times.of("scene") - 3.0).abs() < 1e-4);
        assert_eq!(
            times.passes.iter().map(|pass| pass.within).collect::<Vec<_>>(),
            [false, false, true]
        );
        assert_eq!(times.of("nothing"), 0.0);
        // the frame is no pass
        let (times, _) = add_up(8, &[span(FRAME, 0, false)], &steps, 10.0, 0);
        assert!(
            (times.whole - 1.0).abs() < 1e-4 && times.passes.is_empty(),
            "{times:?}"
        );
        // a clock that jumped back gives no time below zero
        assert_eq!(add_up(1, &spans[..1], &[500, 100], 1.0, 0).0.whole, 0.0);
        assert_eq!(add_up(1, &[], &[], 1.0, 0).0.whole, 0.0);
    }

    #[test]
    fn a_picture_begun_beside_the_last_one_lasts_from_the_end_of_that() {
        let span = |first: u32| Span {
            name: FRAME,
            first,
            last: Some(first + 1),
            within: false,
        };
        // the clock is read by a pass which was over at once, and by the one which ends the picture
        let spans = [span(0), span(2)];
        let steps = [1_000_000, 1_000_100, 4_000_000, 6_000_000];
        let whole = |before| add_up(2, &spans, &steps, 1.0, before);
        assert_eq!((whole(0).0.whole, whole(0).1), (5.0, 6_000_000));
        assert_eq!(whole(500_000).0.whole, 5.0);
        assert_eq!(whole(3_000_000).0.whole, 3.0);
        // never below zero, nor back in time
        assert_eq!((whole(7_000_000).0.whole, whole(7_000_000).1), (0.0, 7_000_000));
    }
}

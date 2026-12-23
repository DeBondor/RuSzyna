// SPDX-License-Identifier: MPL-2.0
use super::*;
use proptest::prelude::*;
use rsz_core::Rng;

/// Bytes like those of a simulation: numbers, many of them alike.
fn numbers(count: u32, seed: u64) -> Vec<u8> {
    let mut rng = Rng::named(seed, "state");
    (0..count)
        .flat_map(|i| {
            let value = if rng.unit() < 0.3 {
                rng.unit()
            } else {
                f64::from(i % 7)
            };
            value.to_le_bytes()
        })
        .collect()
}

fn example() -> WorldState {
    WorldState::from(numbers(100_000, 1))
        .with(ChannelId::ANIMALS, 1, vec![1, 2, 3])
        .with(ChannelId::SCRIPTS, 4, Vec::new())
        .with(ChannelId::TRAFFIC, 1, numbers(20_000, 2))
}

/// Brings a state over, or only so many chunks of it. Returns the bytes which went.
fn bring(state: &WorldState, receiver: &mut StateReceiver, most: usize) -> (usize, Option<WorldState>) {
    let packed = Arc::new(state.pack());
    assert!(packed.is_sendable());
    let mut wanted = None;
    for offer in packed.offer() {
        assert!(wanted.is_none());
        wanted = receiver.offered(offer).unwrap();
    }
    let mut sender = StateSender::new(packed, &wanted.unwrap()).unwrap();
    let mut bytes = 0;
    for _ in 0..most {
        let size = sender.next_size();
        let Some(part) = sender.next_part() else { break };
        assert_eq!(size, Some(part.data.len()));
        bytes += part.data.len();
        receiver.came(part).unwrap();
    }
    let whole = receiver.finished().unwrap();
    assert_eq!(whole.is_some(), sender.is_done());
    (bytes, whole)
}

#[test]
fn a_state_comes_whole_and_packed() {
    let state = example();
    let mut receiver = StateReceiver::default();
    let (bytes, whole) = bring(&state, &mut receiver, usize::MAX);
    assert_eq!(whole, Some(state.clone()));
    assert!(bytes * 2 < 960_000, "{bytes}");
    assert_eq!(state.section(ChannelId::ANIMALS, 1), Some(&[1, 2, 3][..]));
    assert_eq!(state.section(ChannelId::ANIMALS, 2), None);
    // nothing at all is a state too
    let empty = WorldState::default();
    let (bytes, whole) = bring(&empty, &mut StateReceiver::default(), usize::MAX);
    assert_eq!((bytes, whole), (0, Some(empty)));
    let hollow = WorldState::from(Vec::new());
    assert_eq!(bring(&hollow, &mut StateReceiver::default(), 1).1, Some(hollow));
}

#[test]
fn what_is_there_already_does_not_come_again() {
    let state = example();
    let mut receiver = StateReceiver::default();
    let (half, whole) = bring(&state, &mut receiver, 25);
    assert_eq!(whole, None);
    let progress = receiver.progress().unwrap();
    assert!((0.3..0.7).contains(&progress.share()), "{progress:?}");
    receiver.interrupted();
    // the world has gone on: a few numbers are others, and there is one more vehicle at the beginning
    let mut later = state.clone();
    later.sections[0].data.splice(500..500, [9; 77]);
    later.sections[0].data[600_000] ^= 1;
    let (rest, whole) = bring(&later, &mut receiver, usize::MAX);
    assert_eq!(whole.as_ref(), Some(&later));
    let all = state.pack().packed_size();
    assert!(half + rest < all + 4 * MOST_CHUNK, "{half} + {rest} of {all}");
    // and back a minute later nearly nothing has to come
    let mut again = later.clone();
    again.sections[3].data[7] ^= 1;
    let (bytes, whole) = bring(&again, &mut receiver, usize::MAX);
    assert_eq!(whole, Some(again));
    assert!(bytes < 2 * MOST_CHUNK, "{bytes}");
}

#[test]
fn the_same_chunk_comes_once() {
    let zeros = WorldState::from(vec![0; 3_000_000]);
    let packed = zeros.pack();
    assert!(packed.packed_size() < 20_000);
    let mut receiver = StateReceiver::default();
    let (bytes, whole) = bring(&zeros, &mut receiver, usize::MAX);
    assert_eq!(whole, Some(zeros));
    assert!(bytes < 500, "{bytes}");
}

#[test]
fn chunks_have_their_sizes() {
    let packed = WorldState::from(numbers(500_000, 3)).pack();
    let sizes: Vec<usize> = packed.chunks.iter().map(|chunk| chunk.size as usize).collect();
    let (last, others) = sizes.split_last().unwrap();
    assert!(
        others
            .iter()
            .all(|size| (LEAST_CHUNK..=MOST_CHUNK).contains(size))
            && *last <= MOST_CHUNK
    );
    let middle = others.iter().sum::<usize>() / others.len();
    assert!((12_000..20_000).contains(&middle), "{middle}");
    // too large for anybody
    let huge = WorldState::from(vec![0; MAX_STATE + 1]).pack();
    assert!(!huge.is_sendable());
}

#[test]
fn a_request_for_what_is_not_there_is_refused() {
    let state = Arc::new(example().pack());
    let count = state.parts.len() as u16;
    let ask =
        |ranges: &[(u16, u16)]| StateSender::new(state.clone(), &List::first(ranges.to_vec())).is_some();
    assert!(ask(&[]) && ask(&[(0, count)]) && ask(&[(0, 2), (2, 1), (5, 1)]));
    assert!(!ask(&[(0, count + 1)]) && !ask(&[(count, 1)]) && !ask(&[(3, 0)]));
    // the same twice, or backwards
    assert!(!ask(&[(0, 3), (2, 1)]) && !ask(&[(5, 1), (0, 1)]));
    assert!(!ask(&[(u16::MAX, u16::MAX)]));
}

#[test]
fn a_false_state_is_refused() {
    let packed = example().pack();
    let begin = || {
        let mut receiver = StateReceiver::default();
        for offer in packed.offer() {
            receiver.offered(offer).unwrap();
        }
        receiver
    };
    let part = |number: u16, data: Vec<u8>| StatePart {
        number,
        data: Bytes::new(data).unwrap(),
    };
    let right = packed.parts[0].to_vec();
    assert_eq!(begin().came(part(0, right.clone())), Ok(()));
    assert_eq!(begin().came(part(1, right.clone())), Err(NoState));
    let mut wrong = right.clone();
    wrong[20] ^= 1;
    assert_eq!(begin().came(part(0, wrong)), Err(NoState));
    // a bomb: a kilobyte which becomes a megabyte
    let bomb = miniz_oxide::deflate::compress_to_vec(&vec![0; 1 << 20], 9);
    assert_eq!(begin().came(part(0, bomb)), Err(NoState));
    assert_eq!(StateReceiver::default().came(part(0, right)), Err(NoState));
    // sizes which don't fit together, or more than there may be
    let offer = |section: u32, sizes: &[u32], more: bool| StateOffer {
        sections: List::first(vec![SectionHead {
            channel: ChannelId::WORLD,
            version: 0,
            size: section,
        }]),
        chunks: List::first(
            sizes
                .iter()
                .map(|size| ChunkHead {
                    hash: [1; 16],
                    size: *size,
                })
                .collect(),
        ),
        more,
    };
    for bad in [
        offer(5, &[4], false),
        offer(0, &[0], false),
        offer(40_000, &[40_000], false),
        offer(u32::MAX, &[], false),
        offer(5, &[], true),
    ] {
        assert_eq!(StateReceiver::default().offered(bad), Err(NoState));
    }
    let mut receiver = StateReceiver::default();
    receiver.offered(offer(5, &[5], true)).unwrap();
    assert_eq!(receiver.offered(offer(5, &[5], true)), Err(NoState));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]
    #[test]
    fn any_offer_is_taken_or_refused(sections in proptest::collection::vec((any::<u8>(), 0_u32..200), 0..5),
        sizes in proptest::collection::vec((0_u8..3, 0_u32..200), 0..12), data in proptest::collection::vec(any::<u8>(), 0..200)) {
        let offer = StateOffer {
            sections: List::first(sections.iter().map(|(channel, size)| SectionHead { channel: ChannelId(*channel), version: 0, size: *size }).collect()),
            chunks: List::first(sizes.iter().map(|(kind, size)| ChunkHead { hash: if *kind == 0 { hash(&data) } else { [*kind; 16] }, size: *size }).collect()),
            more: false,
        };
        let mut receiver = StateReceiver::default();
        if receiver.offered(offer).is_ok() {
            for number in 0..12 {
                let _ = receiver.came(StatePart { number, data: Bytes::new(data.clone()).unwrap() });
                let _ = receiver.finished();
            }
        }
    }

    #[test]
    fn packing_is_undone(bytes in proptest::collection::vec(0_u8..4, 0..2000), size in 0_usize..3000) {
        let packed = pack(&bytes);
        prop_assert!(packed.len() <= bytes.len());
        prop_assert_eq!(unpack(packed, bytes.len()), Some(bytes.clone()));
        // whatever is there
        let _ = unpack(bytes, size);
    }
}

// SPDX-License-Identifier: Apache-2.0
//! Independent section order and alignment from ONIX layout §4 and packed text §2.
use neon_decode::index::xxh64::Xxh64;

pub fn le32(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..][..4].try_into().unwrap())
}

pub fn le64(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(data[at..][..8].try_into().unwrap())
}

pub fn reseal(data: &mut [u8]) {
    let flags = le32(data, 12);
    let [pages, turns, anchors, blocks] = [44, 48, 52, 72].map(|at| le32(data, at) as usize);
    let mut digest = Xxh64::new();
    for range in [16..24, 24..32, 12..16, 8..12, 32..112] {
        digest.update(&data[range]);
    }
    let mut at = 128;
    for (mask, bytes) in [
        (0, 16 * pages),
        (0, 16 * turns),
        (0, 4 * anchors),
        (2, 4 * blocks),
        (1, 12 * blocks),
        (4, 4 * anchors),
        (8, 8 * anchors),
        (16, anchors),
    ] {
        if mask == 0 || flags & mask != 0 {
            digest.update(&data[at..][..bytes]);
            at = (at + bytes).next_multiple_of(64);
        }
    }
    if flags & 32 != 0 {
        let n = le64(data, at + 8) as usize;
        let end = at + 16 + 16 * pages;
        digest.update(&data[at..end]);
        digest.update(&data[end.next_multiple_of(64)..][..n]);
    }
    data[112..120].copy_from_slice(&digest.finish().to_le_bytes());
}

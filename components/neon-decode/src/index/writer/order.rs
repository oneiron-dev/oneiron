// SPDX-License-Identifier: Apache-2.0
//! The order of `anchors[]` (layout page section 5): keys ascending as unsigned byte strings cut to the key
//! depth `D`, a proper prefix before the longer key, equal keys by offset descending.
//!
//! The sort is the C writer's: records `(first 8 key bytes big-endian zero-padded, number of real key bytes
//! 0..=8, offset)` are filled in offset-descending order and sorted with a stable LSD radix sort on (bytes,
//! count); every group whose 8 bytes are equal and full is refined the same way with the next 8 key bytes, up
//! to `D`. Stability keeps offset-descending order among equal keys. Repeated text costs `D / 8` passes.

use super::super::format::SENTINEL;

/// Groups smaller than this are sorted by insertion (the C writer's cut).
const INSERTION_SORT_BELOW: usize = 48;
const DIGITS: usize = 9;

#[derive(Clone, Copy, Default)]
struct SortRecord {
    /// Up to 8 key bytes from the current depth, big-endian, zero-padded.
    key: u64,
    offset: u32,
    /// Real key bytes in `key`, 0..=8: a key that ended sorts before any byte value.
    count: u32,
}

impl SortRecord {
    fn rank(&self) -> (u64, u32) {
        (self.key, self.count)
    }
}

/// Puts `anchors` (relative offsets, ascending) into index order over `text`, the range's bytes.
pub(super) fn sort_anchors(text: &[u8], anchors: &mut [u32], key_depth: u32) {
    if anchors.len() < 2 {
        return;
    }
    let mut records: Vec<SortRecord> =
        anchors.iter().rev().map(|&offset| SortRecord { key: 0, offset, count: 0 }).collect();
    let mut scratch = vec![SortRecord::default(); records.len()];
    sort_level(&mut records, &mut scratch, text, 0, key_depth);
    for (slot, record) in anchors.iter_mut().zip(&records) {
        *slot = record.offset;
    }
    // The records held key bytes: clear them before they are freed (layout page section 11).
    records.fill(SortRecord::default());
    scratch.fill(SortRecord::default());
}

/// The records agree on their first `depth` key bytes and none ended before `depth`. Sorts them by key bytes
/// `[depth, key_depth)` and keeps their incoming order among equal keys.
fn sort_level(records: &mut [SortRecord], scratch: &mut [SortRecord], text: &[u8], depth: u32, key_depth: u32) {
    let width = (key_depth - depth).min(8);
    for record in records.iter_mut() {
        (record.key, record.count) = gather(text, record.offset, depth, width);
    }
    radix_sort(records, &mut scratch[..records.len()]);
    if depth + width >= key_depth {
        return;
    }
    let mut i = 0;
    while i < records.len() {
        let rank = records[i].rank();
        let mut j = i + 1;
        while j < records.len() && records[j].rank() == rank {
            j += 1;
        }
        if j - i > 1 && rank.1 == width {
            sort_level(&mut records[i..j], scratch, text, depth + width, key_depth);
        }
        i = j;
    }
}

/// Up to `width` (<= 8) key bytes of the anchor at `offset`, from `depth` on, stopping at 0xFF or the end.
fn gather(text: &[u8], offset: u32, depth: u32, width: u32) -> (u64, u32) {
    let start = offset as usize + depth as usize;
    if width == 8 && start + 8 <= text.len() {
        let mut word = [0u8; 8];
        word.copy_from_slice(&text[start..start + 8]);
        let word = u64::from_be_bytes(word);
        // Bytes equal to 0xFF become 0x00 in `!word`; mark every nonzero byte of it exactly (no carries).
        let inverted = !word;
        const LOW7: u64 = 0x7F7F_7F7F_7F7F_7F7F;
        let nonzero = ((inverted & LOW7).wrapping_add(LOW7) | inverted) & !LOW7;
        let sentinels = !nonzero & !LOW7;
        let count = (sentinels.leading_zeros() / 8).min(8);
        let key = if count == 8 { word } else if count == 0 { 0 } else { word & (!0u64 << (64 - 8 * count)) };
        return (key, count);
    }
    let mut key = 0u64;
    let mut count = 0u32;
    for &b in text.iter().skip(start).take(width as usize) {
        if b == SENTINEL {
            break;
        }
        key |= u64::from(b) << (56 - 8 * count);
        count += 1;
    }
    (key, count)
}

/// A stable sort by (key, count).
fn radix_sort(records: &mut [SortRecord], scratch: &mut [SortRecord]) {
    let n = records.len();
    if n < INSERTION_SORT_BELOW {
        insertion_sort(records);
        return;
    }
    // Digit 0 is the count (least significant), digits 1..=8 the key bytes from the lowest.
    let mut counts = [[0u32; 256]; DIGITS];
    for record in records.iter() {
        counts[0][record.count as usize] += 1;
        for (b, digit_counts) in counts[1..].iter_mut().enumerate() {
            digit_counts[((record.key >> (8 * b)) & 0xFF) as usize] += 1;
        }
    }
    let mut in_records = true;
    for (digit, digit_counts) in counts.iter_mut().enumerate() {
        if digit_counts.iter().any(|&c| c as usize == n) {
            continue;
        }
        let mut position = 0u32;
        for c in digit_counts.iter_mut() {
            let here = *c;
            *c = position;
            position += here;
        }
        if in_records {
            scatter(records, scratch, digit, digit_counts);
        } else {
            scatter(scratch, records, digit, digit_counts);
        }
        in_records = !in_records;
    }
    if !in_records {
        records.copy_from_slice(scratch);
    }
}

fn scatter(source: &[SortRecord], target: &mut [SortRecord], digit: usize, next: &mut [u32; 256]) {
    if digit == 0 {
        for record in source {
            let slot = &mut next[record.count as usize];
            target[*slot as usize] = *record;
            *slot += 1;
        }
    } else {
        let shift = 8 * (digit - 1);
        for record in source {
            let slot = &mut next[((record.key >> shift) & 0xFF) as usize];
            target[*slot as usize] = *record;
            *slot += 1;
        }
    }
}

fn insertion_sort(records: &mut [SortRecord]) {
    for i in 1..records.len() {
        let value = records[i];
        let mut j = i;
        while j > 0 && records[j - 1].rank() > value.rank() {
            records[j] = records[j - 1];
            j -= 1;
        }
        records[j] = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Section 5's order by its definition: a comparison over the keys, for the tests only.
    fn by_definition(text: &[u8], anchors: &[u32], key_depth: usize) -> Vec<u32> {
        let key = |a: u32| {
            let rest = &text[a as usize..];
            let end = rest.iter().position(|&b| b == SENTINEL).unwrap_or(rest.len()).min(key_depth);
            &rest[..end]
        };
        let mut out = anchors.to_vec();
        out.sort_by(|&x, &y| key(x).cmp(key(y)).then(y.cmp(&x)));
        out
    }

    #[test]
    fn gather_stops_at_the_sentinel_and_the_end() {
        let text = b"abc\xFFdefghijklmno";
        assert_eq!(gather(text, 0, 0, 8), (u64::from_be_bytes(*b"abc\0\0\0\0\0"), 3));
        assert_eq!(gather(text, 3, 0, 8), (0, 0));
        assert_eq!(gather(text, 4, 0, 8), (u64::from_be_bytes(*b"defghijk"), 8));
        assert_eq!(gather(text, 4, 8, 8), (u64::from_be_bytes(*b"lmno\0\0\0\0"), 4));
        assert_eq!(gather(text, 4, 0, 5), (u64::from_be_bytes(*b"defgh\0\0\0"), 5));
        assert_eq!(gather(b"\x00\x00\xFF", 0, 0, 8), (0, 2));
        for cut in 0..8 {
            let mut word = *b"\x01\x02\x03\x04\x05\x06\x07\x08\x09";
            word[cut] = SENTINEL;
            let (key, count) = gather(&word, 0, 0, 8);
            assert_eq!(count as usize, cut);
            assert_eq!(key, gather(&word[..cut], 0, 0, 8).0);
        }
    }

    #[test]
    fn radix_order_equals_the_definition() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        // Few distinct bytes, 0x00 included, and many repeats, so equal keys, prefixes and every depth occur.
        for (len, alphabet, depth) in [(300usize, 3u64, 12u32), (5000, 2, 32), (20000, 4, 32), (3000, 2, 255)] {
            let mut text: Vec<u8> = (0..len).map(|_| [0x00u8, b'a', b'b', 0xFF][next(alphabet) as usize]).collect();
            for i in (0..len).step_by(700) {
                text[i..(i + 64).min(len)].fill(b'a');
            }
            let anchors: Vec<u32> = (0..len as u32).filter(|&p| text[p as usize] != SENTINEL).collect();
            let mut sorted = anchors.clone();
            sort_anchors(&text, &mut sorted, depth);
            assert_eq!(sorted, by_definition(&text, &anchors, depth as usize), "len {len} depth {depth}");
        }
    }
}

// SPDX-License-Identifier: Apache-2.0
//! What two format additions would save, simulated on the 1M-turn vault from opened text (no file changes):
//! `tag16`, a second tag byte per anchor over key bytes 8..16, and a 16-byte `fence[]` in place of the
//! 12-byte one; and the cost of deriving both on the worker at attach time.
//!
//! For each cue and each segment its lookup probes (the newest `segments_probed` of the lookup with every reduction on), the
//! plan of that lookup is made once from the dense text; then the prefix searches of exactly that plan's probes run
//! through the packed part as they do in a lookup, once per arm, each arm with its own warm cache of
//! `4096 / parts` pages per part, and their page opens are counted. A segment is a miss when no candidate of
//! its probes is an occurrence (checked on the dense text). Skipped unless `NEON_INDEX_VAULT_DIR` and
//! `NEON_INDEX_SIM_CUES` (a breakdown file of `tests/index_page_opens.rs`) are set.

use super::*;
use crate::index::{map::Mapping, writer::derive_dense_pair};
use std::time::Instant;

/// `key_prefix::<N>` of the writer: the key's first `N` bytes, 0x00 after its end.
fn key_prefix<const N: usize>(text: &[u8], rel: u32) -> [u8; N] {
    let mut out = [0u8; N];
    for (slot, &b) in out.iter_mut().zip(text.iter().skip(rel as usize)) {
        if b == SENTINEL {
            break;
        }
        *slot = b;
    }
    out
}

struct Extra {
    tag16: Vec<u8>,
    fence16: Vec<[u8; 16]>,
}

#[derive(Clone, Copy, Debug)]
struct Arm {
    name: &'static str,
    tag16: bool,
    fence16: bool,
    /// The tag scan of section 13.1 over windows of up to `WIDE_SCAN_BLOCKS` blocks, not only
    /// `TAG_SCAN_MAX_BLOCKS`.
    wide_scan: bool,
}

/// 64 blocks of 64 entries: 4096 tag bytes (8 KiB with tag16) scanned at most per probe.
const WIDE_SCAN_BLOCKS: u32 = 64;

const ARMS: [Arm; 6] = [
    Arm { name: "format as is", tag16: false, fence16: false, wide_scan: false },
    Arm { name: "format as is, scan up to 64 blocks", tag16: false, fence16: false, wide_scan: true },
    Arm { name: "tag16, scan up to 4 blocks", tag16: true, fence16: false, wide_scan: false },
    Arm { name: "tag16, scan up to 64 blocks", tag16: true, fence16: false, wide_scan: true },
    Arm { name: "fence16", tag16: false, fence16: true, wide_scan: false },
    Arm { name: "fence16 and tag16, scan up to 64 blocks", tag16: true, fence16: true, wide_scan: true },
];

fn arm_bounds(s: &Segment, p: &[u8], arm: Arm, extra: &Extra) -> Bounds {
    let b = index_bounds(s, p);
    if b.exact || !arm.fence16 {
        return b;
    }
    let h = s.header();
    let (n, block) = (h.n_anchors, u64::from(h.block));
    let mm = p.len().min(h.key_depth as usize);
    let w = mm.min(16);
    let (mut low, mut high) = ([0x00u8; 16], [0xFFu8; 16]);
    low[..w].copy_from_slice(&p[..w]);
    high[..w].copy_from_slice(&p[..w]);
    let lo_blk = partition(0, h.n_blocks, |x| extra.fence16[x as usize] < low);
    let hi_blk = partition(lo_blk, h.n_blocks, |x| extra.fence16[x as usize] <= high);
    let mut lo = b.lo;
    if lo_blk > 0 {
        lo = lo.max(((u64::from(lo_blk) - 1) * block + 1).min(u64::from(n)) as u32);
    }
    let hi = b.hi.min((u64::from(hi_blk) * block).min(u64::from(n)) as u32);
    let mut known = b.known.filter(|&(first, last)| first >= lo && last < hi);
    if mm <= 16 && !p[..mm].contains(&0) && hi_blk > lo_blk {
        let (first, last) = (u64::from(lo_blk) * block, u64::from(hi_blk - 1) * block);
        if first >= u64::from(lo) && last < u64::from(hi) {
            known = Some((first as u32, last as u32));
        }
    }
    let lo = lo.min(hi);
    Bounds { lo, hi, exact: lo >= hi, known }
}

/// The prefix search of section 13.1 under one arm; the first arm is `segment_range` itself.
fn arm_range(reader: &mut PageReader<'_>, p: &[u8], list: &mut Vec<u32>, arm: Arm, extra: &Extra, scanned: &mut u64)
    -> Result<(u32, u32), IndexError> {
    let s = reader.segment;
    let h = s.header();
    if !arm.tag16 && !arm.fence16 && !arm.wide_scan {
        return segment_range(reader, p, list, None);
    }
    let b = arm_bounds(s, p, arm, extra);
    if b.exact {
        return Ok((b.lo, b.hi));
    }
    let mm = p.len().min(h.key_depth as usize);
    let limit = if arm.wide_scan { WIDE_SCAN_BLOCKS } else { TAG_SCAN_MAX_BLOCKS } * h.block;
    if s.has_tag8() && mm >= 8 && b.hi - b.lo <= limit {
        let t8 = tag8(&p[..8]);
        let t16 = (arm.tag16 && mm >= 16).then(|| tag8(&p[8..16]));
        *scanned += u64::from(b.hi - b.lo) * if t16.is_some() { 2 } else { 1 };
        list.clear();
        list.extend((b.lo..b.hi).filter(|&i| s.tag8_at(i) == t8 && t16.is_none_or(|t| extra.tag16[i as usize] == t)));
        return list_range(reader, p, list, b.lo);
    }
    segment_range(reader, p, list, Some(b))
}

/// The windows of an arm prove the segment empty from the index alone (as `proven_empty` does).
fn arm_proves_empty(s: &Segment, cue: &Cue<'_>, arm: Arm, extra: &Extra) -> bool {
    let h = s.header();
    let p = cue.bytes;
    let empty = |q: &[u8]| {
        let b = arm_bounds(s, q, arm, extra);
        if b.exact {
            return b.lo >= b.hi;
        }
        let mm = q.len().min(h.key_depth as usize);
        let limit = if arm.wide_scan { WIDE_SCAN_BLOCKS } else { TAG_SCAN_MAX_BLOCKS } * h.block;
        if !(s.has_tag8() && mm >= 8 && b.hi - b.lo <= limit) {
            return false;
        }
        let t8 = tag8(&q[..8]);
        let t16 = (arm.tag16 && mm >= 16).then(|| tag8(&q[8..16]));
        !(b.lo..b.hi).any(|i| s.tag8_at(i) == t8 && t16.is_none_or(|t| extra.tag16[i as usize] == t))
    };
    cue.positions.iter().any(|&b| empty(&p[b as usize..]))
        || (0..(h.stride as usize).min(p.len())).all(|d| empty(&p[d..]))
}

#[derive(Default, Clone, Copy)]
struct Tally {
    lookups: u64,
    miss_opens: [u64; ARMS.len()],
    found_opens: [u64; ARMS.len()],
    miss_segments: u64,
    found_segments: u64,
    proved_empty: [u64; ARMS.len()],
    scanned: [u64; ARMS.len()],
}

#[test]
#[ignore = "needs NEON_INDEX_VAULT_DIR and NEON_INDEX_SIM_CUES"]
fn tag16_and_fence16_on_the_vault() {
    let (Ok(dir), Ok(cues_path)) = (std::env::var("NEON_INDEX_VAULT_DIR"), std::env::var("NEON_INDEX_SIM_CUES"))
    else {
        return;
    };
    let per_class: usize = std::env::var("NEON_INDEX_SIM_PER_CLASS").map_or(500, |v| v.parse().unwrap());
    // Every `step`-th part from the newest: the counts are per (cue, part) pair, then per lookup.
    let step: usize = std::env::var("NEON_INDEX_SIM_PART_STEP").map_or(5, |v| v.parse().unwrap());
    let tuning_column: &str = &std::env::var("NEON_INDEX_SIM_TUNING").unwrap_or_else(|_| "3".into());
    // (class, cue, segments its lookup probed), the first `per_class` cues of classes a and b.
    let text = std::fs::read_to_string(&cues_path).unwrap();
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().unwrap().split('\t').collect();
    let column = |name: &str| header.iter().position(|h| *h == name).unwrap();
    let (c_class, c_tuning, c_cue, c_segments) = (column("class"), column("tuning"), column("cue"), column("segments_probed"));
    let mut cues: Vec<(String, Vec<u8>, usize)> = Vec::new();
    for line in lines {
        let f: Vec<&str> = line.split('\t').collect();
        if f[c_tuning] != tuning_column || !(f[c_class] == "a" || f[c_class] == "b") {
            continue;
        }
        if cues.iter().filter(|c| c.0 == f[c_class]).count() >= per_class {
            continue;
        }
        let hex = f[c_cue];
        let bytes: Vec<u8> = (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect();
        cues.push((f[c_class].to_string(), bytes, f[c_segments].parse::<f64>().unwrap() as usize));
    }
    let mut names: Vec<_> = std::fs::read_dir(std::path::Path::new(&dir).join("lz4")).unwrap().filter_map(|e| e.ok())
        .map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "onx")).collect();
    names.sort();
    let mut parts: Vec<(std::path::PathBuf, Segment)> = names.iter().map(|path| {
        let file = std::fs::File::open(path).unwrap();
        let len = file.metadata().unwrap().len() as usize;
        (path.clone(), Segment::open(Arc::new(Mapping::map_file(&file, len).unwrap())).unwrap())
    }).collect();
    parts.sort_by_key(|(_, s)| std::cmp::Reverse(s.header().max_turn_id));
    let cache_pages = (PageCache::DEFAULT_PAGES / parts.len()).max(1);
    let positions: Vec<Vec<u32>> = cues.iter().map(|(_, cue, _)| {
        guaranteed_positions(cue).take(MAX_PLANNED_POSITIONS).map(|b| b as u32).collect()
    }).collect();
    let mut tallies: Vec<(String, Tally)> = vec![("a".into(), Tally::default()), ("b".into(), Tally::default())];
    for (class, tally) in tallies.iter_mut() {
        tally.lookups = cues.iter().filter(|c| &c.0 == class).count() as u64;
    }
    let (mut derive_s, mut tag16_s, mut fence16_s) = (0.0f64, 0.0f64, 0.0f64);
    let (mut tag16_bytes, mut fence16_bytes, mut fence12_bytes) = (0u64, 0u64, 0u64);
    let mut list = Vec::new();
    let mut shifts = Vec::new();
    let mut pairs = [0u64; 2];
    let (mut sampled, mut sampled_anchors) = (0usize, 0u64);
    for (rank, (path, segment)) in parts.iter().enumerate().step_by(step) {
        let h = segment.header().clone();
        let file = std::fs::read(path).unwrap();
        let clock = Instant::now();
        let (_, dense_bytes) = derive_dense_pair(&file).unwrap();
        derive_s += clock.elapsed().as_secs_f64();
        drop(file);
        let clock = Instant::now();
        let tag16: Vec<u8> = (0..h.n_anchors).map(|i| tag8(&key_prefix::<16>(&dense_bytes, segment.anchor(i))[8..])).collect();
        tag16_s += clock.elapsed().as_secs_f64();
        let clock = Instant::now();
        let fence16: Vec<[u8; 16]> = (0..h.n_blocks).map(|b| key_prefix::<16>(&dense_bytes, segment.anchor(b * h.block)))
            .collect();
        fence16_s += clock.elapsed().as_secs_f64();
        for b in 0..h.n_blocks {
            assert_eq!(&fence16[b as usize][..12], segment.fence_at(b), "fence16 extends fence[] of part {rank}");
        }
        sampled += 1;
        sampled_anchors += u64::from(h.n_anchors);
        tag16_bytes += tag16.len() as u64;
        fence16_bytes += 16 * fence16.len() as u64;
        fence12_bytes += 12 * fence16.len() as u64;
        let extra = Extra { tag16, fence16 };
        let dense = DenseText::open(Arc::new(Mapping::from_vec(dense_bytes))).unwrap();
        let text = dense.mapping().bytes();
        let caches: Vec<Arc<PageCache>> = ARMS.iter().map(|_| PageCache::new(cache_pages)).collect();
        for (n, (class, cue_bytes, probed)) in cues.iter().enumerate() {
            if *probed <= rank {
                continue;
            }
            let cue = Cue { bytes: cue_bytes, guaranteed: guaranteed_anchor(cue_bytes), positions: &positions[n] };
            let mut stats = LookupStats::default();
            let mut counts = WalkCounts::default();
            let mut pinned = None;
            let mut probes = Vec::new();
            let mut plan = PageReader { segment, dense: Some(&dense), cache: &caches[0], pinned: &mut pinned,
                stats: &mut stats, counts: &mut counts, purpose: Purpose::Range, in_place: true };
            plan_and_seed(&mut plan, &cue, ReaderTuning::default(), &mut shifts, &mut list, &mut probes).unwrap();
            let m = cue_bytes.len();
            let found = probes.iter().any(|probe| (probe.lo..probe.hi).any(|e| {
                let Some(t) = probe.position(segment.anchor(e)) else { return false };
                let Some(j) = segment.turn_holding(t) else { return false };
                let end = u64::from(segment.turn_start(j)) + u64::from(segment.turn_len(j));
                u64::from(t) + m as u64 <= end && &text[t as usize..t as usize + m] == cue_bytes.as_slice()
            }));
            pairs[usize::from(class == "b")] += 1;
            let tally = &mut tallies.iter_mut().find(|(c, _)| c == class).unwrap().1;
            if found { tally.found_segments += 1 } else { tally.miss_segments += 1 }
            for (a, arm) in ARMS.iter().enumerate() {
                if !found && arm_proves_empty(segment, &cue, *arm, &extra) {
                    tally.proved_empty[a] += 1;
                    continue;
                }
                let mut stats = LookupStats::default();
                let mut counts = WalkCounts::default();
                let mut pinned = None;
                let mut reader = PageReader { segment, dense: None, cache: &caches[a], pinned: &mut pinned,
                    stats: &mut stats, counts: &mut counts, purpose: Purpose::Range, in_place: true };
                for probe in &probes {
                    let mut key = Vec::with_capacity(m + 1);
                    if probe.d < 0 {
                        key.push(text[segment.anchor(probe.lo) as usize]);
                        key.extend_from_slice(&cue_bytes[..m.min(h.key_depth as usize - 1)]);
                    } else {
                        key.extend_from_slice(&cue_bytes[probe.d as usize..]);
                    }
                    let range = arm_range(&mut reader, &key, &mut list, *arm, &extra, &mut tally.scanned[a]).unwrap();
                    assert_eq!(range.1 - range.0, probe.hi - probe.lo, "{}: the arms find the same range", arm.name);
                }
                let opens = u64::from(reader.counts.opens);
                if found { tally.found_opens[a] += opens } else { tally.miss_opens[a] += opens }
            }
        }
        eprintln!("part {rank} done: {} anchors, {} blocks", h.n_anchors, h.n_blocks);
    }
    eprintln!("Derived at attach time over the {sampled} sampled parts of {} ({sampled_anchors} anchors): \
        derive_dense_pair (every page unpacked) {derive_s:.2} s, tag16 {tag16_s:.2} s, fence16 {fence16_s:.2} s; tag16 \
        {:.1} MiB, fence16 {:.1} MiB (fence[] of 12 bytes: {:.1} MiB); {cache_pages} cached pages per part and arm",
        parts.len(), tag16_bytes as f64 / 1048576.0, fence16_bytes as f64 / 1048576.0, fence12_bytes as f64 / 1048576.0);
    eprintln!("| class | arm | miss opens per (cue, part) | found opens per (cue, part) | miss parts proven empty \
        by the index | tag bytes scanned per (cue, part) |");
    for (i, (class, t)) in tallies.iter().enumerate() {
        eprintln!("class {class}: {} cues, {} (cue, part) pairs ({} miss, {} found), parts {step} apart", t.lookups,
            pairs[i], t.miss_segments, t.found_segments);
        for (a, arm) in ARMS.iter().enumerate() {
            let per = |v: u64| v as f64 / pairs[i].max(1) as f64;
            eprintln!("| {class} | {} | {:.1} | {:.1} | {:.1} | {:.1} |", arm.name, per(t.miss_opens[a]),
                per(t.found_opens[a]), per(t.proved_empty[a]), per(t.scanned[a]));
        }
    }
}

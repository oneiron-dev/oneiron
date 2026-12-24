// SPDX-License-Identifier: Apache-2.0
//! Where the page opens of a lookup go, on the 1M-turn vault of `examples/bench_csm8_1m`: three classes of
//! 16-byte cue, every counter of `LookupStats`, the thread CPU time of each lookup, and the plans as written
//! against the page-open reductions on the same cues, which must give the same hits in the same order.
//! Skipped unless `NEON_INDEX_VAULT_DIR` names the vault.
#[allow(dead_code)]
#[path = "../examples/bench_csm8_1m/corpus.rs"]
mod corpus;

use corpus::{Corpus, Kind};
use neon_decode::index::{
    writer::{derive_dense_pair, write_tail},
    AnchorHit, ExactText, FileKind, Generation, GenerationEntry, LookupStats, Mapping, OpenedFile, PageCache, Reader,
    ReaderTuning, Segment, TailIndexMode,
};
use std::{io::Write, path::Path, sync::Arc};

const CUE_BYTES: usize = 16;
const MAX_HITS: usize = 256;
/// Bytes read past a hit with `turn_bytes`, as the engine reads a continuation.
const FOLLOW_BYTES: u32 = 64;
/// Content seed of class (a): another content stream than the vault's and than the writer's `fresh` class.
const FRESH_CONTENT_SEED: u64 = 0x5245_4144_4552_0002;

/// CPU time of the calling thread in nanoseconds (no std clock gives it).
fn thread_cpu_ns() -> u64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: clock_gettime writes one timespec into `ts`, a valid and exclusively borrowed local.
    let rc = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
    assert_eq!(rc, 0);
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// A window of `CUE_BYTES` bytes of `text` that starts on a character, holds no 0xFF, or `None`.
fn window(text: &[u8], rng: &mut Rng) -> Option<Vec<u8>> {
    if text.len() < CUE_BYTES + 1 {
        return None;
    }
    let mut at = rng.below(text.len() - CUE_BYTES);
    while at > 0 && (0x80..=0xBF).contains(&text[at]) {
        at -= 1;
    }
    let cue = &text[at..at + CUE_BYTES];
    (!cue.contains(&0xFF)).then(|| cue.to_vec())
}

fn map(path: &Path) -> Arc<Mapping> {
    let file = std::fs::File::open(path).unwrap();
    let len = file.metadata().unwrap().len() as usize;
    Arc::new(Mapping::map_file(&file, len).unwrap())
}

struct Cue {
    class: &'static str,
    kind: &'static str,
    bytes: Vec<u8>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

const COLUMNS: &[&str] = &["page_opens", "range_opens_miss", "range_opens_found", "verify_opens_before_anchor",
    "verify_opens_past_depth", "page_hits", "probes", "segments_probed", "plans_one_probe", "plans_shifts",
    "plans_none", "plans_back_window", "segments_empty_without_pages", "key_compares", "candidates_checked", "hits",
    "cpu_us",
    "follow_opens", "follow_cpu_us"];

fn columns(s: &LookupStats, hits: usize, cpu_ns: u64, follow: &LookupStats, follow_ns: u64) -> Vec<f64> {
    [s.page_opens, s.range_opens_miss, s.range_opens_found, s.verify_opens_before_anchor, s.verify_opens_past_depth,
        s.page_hits, s.probes, s.segments_probed, s.plans_one_probe, s.plans_shifts, s.plans_none, s.plans_back_window,
        s.segments_empty_without_pages, s.key_compares, s.candidates_checked].iter().map(|&v| f64::from(v))
        .chain([hits as f64, cpu_ns as f64 / 1000.0, f64::from(follow.page_opens), follow_ns as f64 / 1000.0])
        .collect()
}

fn summary(values: &mut [f64]) -> (f64, f64, f64) {
    values.sort_by(|a, b| a.total_cmp(b));
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    (mean, values[values.len() / 2], values[(values.len() * 95 / 100).min(values.len() - 1)])
}

#[test]
#[ignore = "needs NEON_INDEX_VAULT_DIR, the 1M-turn vault of examples/bench_csm8_1m"]
fn page_opens_by_purpose_on_the_vault() {
    let Ok(dir) = std::env::var("NEON_INDEX_VAULT_DIR") else { return };
    let dir = Path::new(&dir);
    let codec = std::env::var("NEON_INDEX_VAULT_CODEC").unwrap_or_else(|_| "lz4".into());
    let per_class: usize = std::env::var("NEON_INDEX_CUES_PER_CLASS").map_or(2000, |v| v.parse().unwrap());
    let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
    let seed = u64::from_str_radix(manifest["seed"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap();
    let mut names: Vec<_> = std::fs::read_dir(dir.join(&codec)).unwrap().filter_map(|e| e.ok()).map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "onx")).collect();
    names.sort();
    let mut files = Vec::new();
    for path in &names {
        let segment = Segment::open(map(path)).unwrap();
        let h = segment.header().clone();
        files.push(GenerationEntry { scope: h.scope, base: h.base, file: OpenedFile::Segment(Arc::new(segment)) });
    }
    let tail = OpenedFile::open(FileKind::Tail, map(&dir.join("tail.onixtail"))).unwrap();
    let h = tail.tail_header().unwrap().clone();
    files.push(GenerationEntry { scope: h.scope, base: h.base, file: tail });
    // One generation, cache and reader per tuning, over the same opened files.
    let tunings = std::env::var("NEON_INDEX_TUNINGS").unwrap_or_else(|_| "as_written,plan,all".into()).split(',')
        .map(|name| match name {
            "as_written" => ReaderTuning::PLANS_AS_WRITTEN,
            "plan" => ReaderTuning { index_only_plan: true, pages_in_place: true, ..ReaderTuning::PLANS_AS_WRITTEN },
            "proved" => ReaderTuning { index_only_plan: true, pages_in_place: true, proved_first: true,
                ..ReaderTuning::PLANS_AS_WRITTEN },
            "all" => ReaderTuning::default(),
            other => panic!("NEON_INDEX_TUNINGS: {other}"),
        }).collect::<Vec<_>>();
    let mut readers: Vec<Reader> = tunings.iter().map(|&tuning| {
        let generation = Generation::build(files.clone(), PageCache::new(PageCache::DEFAULT_PAGES)).unwrap();
        let mut r = Reader::new(Arc::new(generation));
        r.set_tuning(tuning);
        r
    }).collect();
    let scopes = readers[0].generation().scopes();

    let mut rng = Rng(0x5EED_0002);
    let mut cues = Vec::new();
    // (a) Fresh text the vault does not hold as such: its vocabulary, another content stream, by kind.
    for (kind, name, salt) in [(Kind::Prose, "en", 1u64), (Kind::Japanese, "ja", 2), (Kind::Code, "code", 3)] {
        let mut fresh = Corpus::fresh(seed, FRESH_CONTENT_SEED ^ salt, u64::MAX / 2);
        fresh.only_kind = Some(kind);
        let mut taken = 0;
        while taken < per_class / 3 {
            let (_, turn) = fresh.next_turn().unwrap();
            if let Some(bytes) = window(&turn, &mut rng) {
                cues.push(Cue { class: "a", kind: name, bytes });
                taken += 1;
            }
        }
    }
    // (b) Windows of stored text, from five parts spread over the vault.
    let picks = [0, names.len() / 4, names.len() / 2, 3 * names.len() / 4, names.len() - 2];
    for (i, &which) in picks.iter().enumerate() {
        let (_, text) = derive_dense_pair(&std::fs::read(&names[which]).unwrap()).unwrap();
        let want = per_class * (i + 1) / picks.len() - per_class * i / picks.len();
        let mut taken = 0;
        while taken < want {
            if let Some(bytes) = window(&text, &mut rng) {
                cues.push(Cue { class: "b", kind: "stored", bytes });
                taken += 1;
            }
        }
    }
    // (c) The manifest's common cues (16 spaces, 16 dashes, footers, tags), four times each.
    let common: Vec<Vec<u8>> = manifest["cues"].as_array().unwrap().iter().filter(|c| c["class"] == "common")
        .map(|c| c["cue"].as_str().unwrap().as_bytes().to_vec()).collect();
    assert!(common.len() >= 3);
    for _ in 0..4 {
        cues.extend(common.iter().map(|bytes| Cue { class: "c", kind: "common", bytes: bytes.clone() }));
    }

    // Warm-up, not recorded: the index sections of every part become resident for both readers.
    let mut out = Vec::new();
    for cue in cues.iter().filter(|c| c.class == "b").take(200) {
        for r in readers.iter_mut() {
            r.anchor_hits(&scopes, &cue.bytes, MAX_HITS, &mut out).unwrap();
        }
    }
    let mut log = std::env::var("NEON_INDEX_BREAKDOWN_OUT").ok().map(|p| std::fs::File::create(p).unwrap());
    if let Some(log) = log.as_mut() {
        writeln!(log, "class\tkind\ttuning\tcue\t{}", COLUMNS.join("\t")).unwrap();
    }
    let mut table: Vec<((&str, usize), Vec<Vec<f64>>)> = Vec::new();
    let mut bytes = Vec::new();
    for (n, cue) in cues.iter().enumerate() {
        let mut answers: Vec<Vec<AnchorHit>> = vec![Vec::new(); tunings.len()];
        for step in 0..tunings.len() {
            let t = (n + step) % tunings.len();
            let r = &mut readers[t];
            let clock = thread_cpu_ns();
            let stats = r.anchor_hits(&scopes, &cue.bytes, MAX_HITS, &mut out).unwrap();
            let cpu = thread_cpu_ns() - clock;
            let (mut follow, mut follow_ns) = (LookupStats::default(), 0);
            if let Some(hit) = out.first() {
                let clock = thread_cpu_ns();
                follow = r.turn_bytes(hit, hit.off + cue.bytes.len() as u32, FOLLOW_BYTES, &mut bytes).unwrap();
                follow_ns = thread_cpu_ns() - clock;
            }
            assert_eq!(stats.page_opens, stats.range_opens_miss + stats.range_opens_found
                + stats.verify_opens_before_anchor + stats.verify_opens_past_depth);
            let row = columns(&stats, out.len(), cpu, &follow, follow_ns);
            if let Some(log) = log.as_mut() {
                let cells: Vec<String> = row.iter().map(|v| format!("{v}")).collect();
                writeln!(log, "{}\t{}\t{t}\t{}\t{}", cue.class, cue.kind, hex(&cue.bytes), cells.join("\t")).unwrap();
            }
            match table.iter_mut().find(|(key, _)| *key == (cue.class, t)) {
                Some((_, rows)) => rows.push(row),
                None => table.push(((cue.class, t), vec![row])),
            }
            answers[t] = out.clone();
        }
        assert!(answers.windows(2).all(|w| w[0] == w[1]), "the tunings differ on cue {}", hex(&cue.bytes));
    }
    let load = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
    eprintln!("{} cues, max_hits {MAX_HITS}, {} parts ({codec}) and the tail; loadavg {}", cues.len(), names.len(),
        load.trim());
    eprintln!("| class | tuning | lookups | {} |", COLUMNS.join(" | "));
    for ((class, t), rows) in &table {
        let cells: Vec<String> = (0..COLUMNS.len()).map(|c| {
            let mut values: Vec<f64> = rows.iter().map(|r| r[c]).collect();
            let (mean, p50, p95) = summary(&mut values);
            format!("{mean:.1} / {p50:.0} / {p95:.0}")
        }).collect();
        eprintln!("| {class} | {:?} | {} | {} |", tunings[*t], rows.len(), cells.join(" | "));
    }
}

/// Peak resident memory of the process since the last reset, in KiB (`VmHWM`).
fn peak_rss_kib() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|l| l.starts_with("VmHWM:")).unwrap();
    line.split_whitespace().nth(1).unwrap().parse().unwrap()
}

fn rss_kib() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|l| l.starts_with("VmRSS:")).unwrap();
    line.split_whitespace().nth(1).unwrap().parse().unwrap()
}

/// Resets `VmHWM` to the present resident size (Linux `clear_refs` value 5).
fn reset_peak_rss() {
    std::fs::write("/proc/self/clear_refs", "5").unwrap();
}

/// The turns of an ONIXTAIL file as `(turn_id, bytes)`, read from its dense turn table.
fn tail_turns(file: &[u8], n_turns: u32, stream_at: usize) -> Vec<(u64, Vec<u8>)> {
    (0..n_turns as usize).map(|j| {
        let at = 64 + 16 * j;
        let start = u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        let len = u32::from_le_bytes(file[at + 4..at + 8].try_into().unwrap()) as usize;
        let id = u64::from_le_bytes(file[at + 8..at + 16].try_into().unwrap());
        (id, file[stream_at + start..stream_at + start + len].to_vec())
    }).collect()
}

/// Thread CPU of opening a tail with and without its derived index, `reps` times each: (median build ns, the
/// index's `derived_bytes`, the peak resident growth of one build in KiB).
fn build_cost(map: &Arc<Mapping>, reps: usize) -> (u64, u64, u64) {
    let mut with = Vec::new();
    let mut without = Vec::new();
    let mut derived = 0;
    let mut peak = 0;
    for _ in 0..reps {
        let clock = thread_cpu_ns();
        let plain = OpenedFile::open_with(FileKind::Tail, map.clone(), None).unwrap();
        without.push(thread_cpu_ns() - clock);
        drop(plain);
        reset_peak_rss();
        let before = rss_kib();
        let clock = thread_cpu_ns();
        let indexed = OpenedFile::open_with(FileKind::Tail, map.clone(), Some(0)).unwrap();
        with.push(thread_cpu_ns() - clock);
        peak = peak.max(peak_rss_kib().saturating_sub(before));
        let OpenedFile::Tail(tail) = &indexed else { panic!("not a tail") };
        derived = tail.derived_bytes();
        assert!(derived > 0);
    }
    with.sort_unstable();
    without.sort_unstable();
    (with[reps / 2].saturating_sub(without[reps / 2]), derived, peak)
}

/// The derived tail index on the vault's tail: the build at attach (thread CPU, memory) for the 4.2 MB tail and
/// for a 64 KiB tail; the per-lookup crossover against the scan on tails cut to 16 KiB .. 1 MiB; then at least
/// 2,000 cues (windows of the tail, fresh text, the common cues) whose hits through the index equal the scan's,
/// in the whole vault at max_hits 256 and in the tail alone without a bound, with the thread CPU per lookup.
#[test]
#[ignore = "needs NEON_INDEX_VAULT_DIR, the 1M-turn vault of examples/bench_csm8_1m"]
fn the_tail_index_equals_the_scan_on_the_vault() {
    let Ok(dir) = std::env::var("NEON_INDEX_VAULT_DIR") else { return };
    let dir = Path::new(&dir);
    let reps: usize = std::env::var("NEON_INDEX_BUILD_REPS").map_or(5, |v| v.parse().unwrap());
    let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
    let seed = u64::from_str_radix(manifest["seed"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap();
    let tail_map = map(&dir.join("tail.onixtail"));
    let opened = OpenedFile::open(FileKind::Tail, tail_map.clone()).unwrap();
    let th = opened.tail_header().unwrap().clone();
    let stream_at = tail_map.len() - th.stream_bytes as usize;
    let turns = tail_turns(tail_map.bytes(), th.n_turns, stream_at);
    let stream = tail_map.bytes()[stream_at..].to_vec();
    let load = || std::fs::read_to_string("/proc/loadavg").unwrap_or_default().trim().to_string();

    // The build at attach.
    let (ns, derived, peak) = build_cost(&tail_map, reps);
    eprintln!("build, vault tail: stream {} bytes, {} turns: {:.2} ms thread CPU (median of {reps}), derived_bytes {}, \
        peak resident growth {} KiB; loadavg {}", th.stream_bytes, th.n_turns, ns as f64 / 1e6, derived, peak, load());
    let cut = |bytes: usize| {
        let mut used = 0;
        let n = turns.iter().take_while(|(_, b)| { let take = used < bytes; used += b.len() + 1; take }).count();
        let refs: Vec<(u64, &[u8])> = turns[..n].iter().map(|(id, b)| (*id, &b[..])).collect();
        Arc::new(Mapping::from_vec(write_tail(th.scope, th.base, &refs).unwrap()))
    };
    let small = cut(64 << 10);
    let (ns, derived, peak) = build_cost(&small, reps.max(21));
    eprintln!("build, 64 KiB tail: stream {} bytes: {:.1} us thread CPU, derived_bytes {derived}, peak resident growth \
        {peak} KiB", small.len(), ns as f64 / 1e3);

    // Cues: windows of the tail, fresh text by kind, the common cues four times.
    let per_class: usize = std::env::var("NEON_INDEX_CUES_PER_CLASS").map_or(1000, |v| v.parse().unwrap());
    let mut rng = Rng(0x5EED_0004);
    let mut cues = Vec::new();
    while cues.len() < per_class {
        if let Some(bytes) = window(&stream, &mut rng) {
            cues.push(Cue { class: "t", kind: "tail", bytes });
        }
    }
    for (kind, name, salt) in [(Kind::Prose, "en", 1u64), (Kind::Japanese, "ja", 2), (Kind::Code, "code", 3)] {
        let mut fresh = Corpus::fresh(seed, FRESH_CONTENT_SEED ^ salt, u64::MAX / 2);
        fresh.only_kind = Some(kind);
        let mut taken = 0;
        while taken < per_class / 3 {
            let (_, turn) = fresh.next_turn().unwrap();
            if let Some(bytes) = window(&turn, &mut rng) {
                cues.push(Cue { class: "a", kind: name, bytes });
                taken += 1;
            }
        }
    }
    let common: Vec<Vec<u8>> = manifest["cues"].as_array().unwrap().iter().filter(|c| c["class"] == "common")
        .map(|c| c["cue"].as_str().unwrap().as_bytes().to_vec()).collect();
    for _ in 0..4 {
        cues.extend(common.iter().map(|bytes| Cue { class: "c", kind: "common", bytes: bytes.clone() }));
    }
    assert!(cues.len() >= 2000, "{} cues", cues.len());

    // The crossover: tails cut to a size, alone in a generation, index against scan per lookup.
    let mut out = Vec::new();
    for bytes in [4usize << 10, 8 << 10, 16 << 10, 32 << 10, 64 << 10, 128 << 10, 256 << 10, 1 << 20, usize::MAX] {
        let m = if bytes == usize::MAX { tail_map.clone() } else { cut(bytes) };
        let file = OpenedFile::open_with(FileKind::Tail, m, Some(0)).unwrap();
        let generation = Arc::new(Generation::build(vec![GenerationEntry { scope: th.scope, base: th.base, file }],
            PageCache::new(64)).unwrap());
        let mut readers = [Reader::new(generation.clone()), Reader::new(generation.clone())];
        readers[1].set_tail_index(TailIndexMode::Off);
        let mut cpu = [Vec::new(), Vec::new()];
        for (n, cue) in cues.iter().enumerate().filter(|(n, _)| bytes == usize::MAX || n % 5 == 0) {
            let mut answers = [Vec::new(), Vec::new()];
            for step in 0..2 {
                let t = (n + step) % 2;
                let clock = thread_cpu_ns();
                let max_hits = if bytes == usize::MAX { usize::MAX } else { MAX_HITS };
                let stats = readers[t].anchor_hits(&[th.scope], &cue.bytes, max_hits, &mut out).unwrap();
                cpu[t].push((thread_cpu_ns() - clock) as f64 / 1000.0);
                assert_eq!(stats.tails_by_index, if t == 0 { 1 } else { 0 });
                answers[t] = out.clone();
            }
            assert_eq!(answers[0], answers[1], "{bytes}: index and scan differ on cue {}", hex(&cue.bytes));
        }
        let (im, ip, i95) = summary(&mut cpu[0]);
        let (sm, sp, s95) = summary(&mut cpu[1]);
        eprintln!("tail alone, stream {} bytes, {} lookups{}: index {im:.1} / {ip:.1} / {i95:.1} us, scan {sm:.1} / \
            {sp:.1} / {s95:.1} us (mean / p50 / p95)", generation.mapped_bytes(), cpu[0].len(),
            if bytes == usize::MAX { ", no bound" } else { ", max_hits 256" });
    }

    if std::env::var("NEON_INDEX_TAIL_PHASES").is_ok_and(|v| v == "build") {
        return;
    }
    // The whole vault at max_hits 256: index against scan, same hits, thread CPU per lookup.
    let mut names: Vec<_> = std::fs::read_dir(dir.join("lz4")).unwrap().filter_map(|e| e.ok()).map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "onx")).collect();
    names.sort();
    let mut files = Vec::new();
    for path in &names {
        let segment = Segment::open(map(path)).unwrap();
        let h = segment.header().clone();
        files.push(GenerationEntry { scope: h.scope, base: h.base, file: OpenedFile::Segment(Arc::new(segment)) });
    }
    files.push(GenerationEntry { scope: th.scope, base: th.base, file: opened });
    let mut readers: Vec<Reader> = [TailIndexMode::Attach, TailIndexMode::Off].iter().map(|&mode| {
        let generation = Generation::build(files.clone(), PageCache::new(PageCache::DEFAULT_PAGES)).unwrap();
        let mut r = Reader::new(Arc::new(generation));
        r.set_tail_index(mode);
        r
    }).collect();
    eprintln!("vault generation: mapped_bytes {}, derived_bytes {}", readers[0].generation().mapped_bytes(),
        readers[0].generation().derived_bytes());
    let scopes = readers[0].generation().scopes();
    for cue in cues.iter().take(200) {
        for r in readers.iter_mut() {
            r.anchor_hits(&scopes, &cue.bytes, MAX_HITS, &mut out).unwrap();
        }
    }
    let mut table: Vec<((&str, usize), Vec<[f64; 4]>)> = Vec::new();
    let mut differ = 0;
    for (n, cue) in cues.iter().enumerate() {
        let mut answers: [Vec<AnchorHit>; 2] = [Vec::new(), Vec::new()];
        for step in 0..2 {
            let t = (n + step) % 2;
            let clock = thread_cpu_ns();
            let stats = readers[t].anchor_hits(&scopes, &cue.bytes, MAX_HITS, &mut out).unwrap();
            let cpu = (thread_cpu_ns() - clock) as f64 / 1000.0;
            let row = [cpu, stats.tail_bytes_scanned as f64, f64::from(stats.tails_by_index), out.len() as f64];
            match table.iter_mut().find(|(key, _)| *key == (cue.class, t)) {
                Some((_, rows)) => rows.push(row),
                None => table.push(((cue.class, t), vec![row])),
            }
            answers[t] = out.clone();
        }
        differ += usize::from(answers[0] != answers[1]);
    }
    eprintln!("vault, {} cues, max_hits {MAX_HITS}: {differ} differ; loadavg {}", cues.len(), load());
    eprintln!("| class | mode | lookups | cpu_us mean / p50 / p95 | tail_bytes_scanned mean | tails_by_index mean | hits mean |");
    let mut all: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
    for ((class, t), rows) in &table {
        let mut cpu: Vec<f64> = rows.iter().map(|r| r[0]).collect();
        all[*t].extend(&cpu);
        let (mean, p50, p95) = summary(&mut cpu);
        let avg = |c: usize| rows.iter().map(|r| r[c]).sum::<f64>() / rows.len() as f64;
        eprintln!("| {class} | {} | {} | {mean:.1} / {p50:.1} / {p95:.1} | {:.0} | {:.2} | {:.1} |",
            ["index", "scan"][*t], rows.len(), avg(1), avg(2), avg(3));
    }
    for (t, values) in all.iter_mut().enumerate() {
        let (mean, p50, p95) = summary(values);
        eprintln!("| all | {} | {} | {mean:.1} / {p50:.1} / {p95:.1} | | | |", ["index", "scan"][t], values.len());
    }
    assert_eq!(differ, 0);
}

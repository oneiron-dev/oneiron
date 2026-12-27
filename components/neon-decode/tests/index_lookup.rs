// SPDX-License-Identifier: Apache-2.0
//! The bounded newest-first lookup of the index reader on generated files: the trailing 0xFF case of wire
//! v3.3, the opened-page cache, the adversarial footer of answer 29 N1, a thinned stride, the order across
//! scopes of answer 28 B4, a differential against a plain scan on random corpora in every form, and files that
//! pass their checks but are inconsistent underneath.
use neon_decode::index::{
    anchor::guaranteed_anchor,
    format::{
        CODEC_LZ4, CODEC_PLAIN, RULE_HYBRID, RULE_STRIDE_K, RULE_WORD_CJK, SEG_BLKMAX, SEG_FENCE, SEG_HEAD4,
        SEG_HEAD8, SEG_TAG8,
    },
    writer::{write_tail, SegmentOptions, SegmentWriter},
    xxh64::Xxh64,
    AnchorHit, ExactText, FileKind, Generation, GenerationEntry, IndexError, LookupStats, Mapping, OpenedFile,
    BackWindowRule, PageCache, Reader, ReaderTuning, Segment, TailIndexMode,
};
use std::{sync::Arc, time::Duration};

const PAGE: usize = 16384;

fn map(bytes: Vec<u8>) -> Arc<Mapping> {
    Arc::new(Mapping::from_vec(bytes))
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// One turn as laid: its scope, id, the global offset of its first byte, its bytes.
#[derive(Clone, Debug)]
struct Laid {
    scope: u64,
    turn_id: u64,
    global: u64,
    bytes: Vec<u8>,
}

type Tuple = (u64, u64, u32, u64);

/// Every occurrence of `cue` in the turns of the granted scopes, in the order (turn_id, scope, off) descending.
fn brute_force(turns: &[Laid], scopes: &[u64], cue: &[u8]) -> Vec<Tuple> {
    let mut out = Vec::new();
    for t in turns.iter().filter(|t| scopes.contains(&t.scope)) {
        if t.bytes.len() < cue.len() {
            continue;
        }
        for off in 0..=t.bytes.len() - cue.len() {
            if &t.bytes[off..off + cue.len()] == cue {
                out.push((t.scope, t.turn_id, off as u32, t.global + off as u64));
            }
        }
    }
    out.sort_by(|a, b| (b.1, b.0, b.2).cmp(&(a.1, a.0, a.2)));
    out
}

fn tuples(hits: &[AnchorHit]) -> Vec<Tuple> {
    hits.iter().map(|h| (h.scope, h.turn_id, h.off, h.global_off)).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Form {
    Dense,
    PackedLz4,
    PackedPlain,
}

/// Lays `turns` (`(turn_id, bytes)`) as one segment of `scope` at `base` from relative offset `start`, and gives
/// its generation entries in `form`.
fn segment_entries(scope: u64, base: u64, start: u32, span: u32, turns: &[(u64, Vec<u8>)], options: SegmentOptions,
    form: Form, laid: &mut Vec<Laid>) -> Vec<GenerationEntry> {
    let mut writer = SegmentWriter::new(scope, base, span, options).unwrap();
    for (i, (id, bytes)) in turns.iter().enumerate() {
        let rel = if i == 0 {
            writer.push_turn_at(start, *id, bytes).unwrap();
            start
        } else {
            writer.push_turn(*id, bytes).unwrap()
        };
        laid.push(Laid { scope, turn_id: *id, global: base + u64::from(rel), bytes: bytes.clone() });
    }
    let built = writer.build().unwrap();
    let open = |kind, bytes| GenerationEntry { scope, base, file: OpenedFile::open(kind, map(bytes)).unwrap() };
    match form {
        Form::Dense => {
            let (segment, text) = built.dense_pair();
            let mut out = vec![open(FileKind::Segment, segment)];
            if built.header().n_pages > 0 {
                out.push(open(FileKind::Text, text));
            }
            out
        }
        Form::PackedLz4 => vec![open(FileKind::Segment, built.packed_part(CODEC_LZ4).unwrap().file)],
        Form::PackedPlain => vec![open(FileKind::Segment, built.packed_part(CODEC_PLAIN).unwrap().file)],
    }
}

fn tail_entry(scope: u64, base: u64, turns: &[(u64, Vec<u8>)], laid: &mut Vec<Laid>) -> GenerationEntry {
    let refs: Vec<(u64, &[u8])> = turns.iter().map(|(id, b)| (*id, &b[..])).collect();
    let file = write_tail(scope, base, &refs).unwrap();
    let mut rel = 0u64;
    for (id, bytes) in turns {
        laid.push(Laid { scope, turn_id: *id, global: base + rel, bytes: bytes.clone() });
        rel += bytes.len() as u64 + 1;
    }
    // Every test tail gets its derived index, whatever its size; the tunings choose index or scan.
    let file = OpenedFile::open_with(FileKind::Tail, map(file), Some(0)).unwrap();
    GenerationEntry { scope, base, file }
}

fn reader(entries: Vec<GenerationEntry>, cache: &Arc<PageCache>) -> Reader {
    Reader::new(Arc::new(Generation::build(entries, cache.clone()).unwrap()))
}

fn span_for(turns: &[(u64, Vec<u8>)], start: u32) -> u32 {
    let used: usize = start as usize + turns.iter().map(|(_, b)| b.len() + 1).sum::<usize>();
    (used.div_ceil(PAGE).max(1) * PAGE) as u32
}

/// Runs `f` on its own thread and fails the test when it takes longer than `limit` (a hang fails, never blocks).
fn within<T: Send + 'static>(limit: Duration, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(f());
    });
    receive.recv_timeout(limit).unwrap_or_else(|_| panic!("the lookup took longer than {limit:?}"))
}

/// Wire v3.3: a turn that ends on byte 16383 of page `n_pages - 1`, whose 0xFF sentinel lies on the dropped
/// page `n_pages`. Form A and form B give the hits and the continuation bytes of a plain scan.
#[test]
fn a_turn_ending_on_the_last_byte_of_the_last_stored_page() {
    for pages in [1u32, 2] {
        let end = pages as usize * PAGE;
        let first = b"first turn: the trailing marker lives later".to_vec();
        let start = first.len() + 1;
        let mut last = b"second turn ".repeat((end - start) / 12 + 1);
        last.truncate(end - start - 16);
        last.extend_from_slice(b"trailing_marker!");
        assert_eq!(start + last.len(), end, "the turn's last byte is byte 16383 of page {}", pages - 1);
        let turns = vec![(1u64, first), (2u64, last)];
        let mut results = Vec::new();
        for form in [Form::Dense, Form::PackedLz4, Form::PackedPlain] {
            let mut laid = Vec::new();
            let entries = segment_entries(3, 0, 0, (pages + 2) * PAGE as u32, &turns, SegmentOptions::default(), form,
                &mut laid);
            if let OpenedFile::Segment(s) = &entries[0].file {
                assert_eq!(s.header().n_pages, pages, "the sentinel's page is dropped");
            }
            let cache = PageCache::new(PageCache::DEFAULT_PAGES);
            let mut r = reader(entries, &cache);
            let mut out = Vec::new();
            for cue in [&b"trailing_marker!"[..], b"marker!", b"second turn ", b"the trailing marker"] {
                r.anchor_hits(&[3], cue, usize::MAX, &mut out).unwrap();
                assert_eq!(tuples(&out), brute_force(&laid, &[3], cue), "{form:?} pages {pages}");
                let mut continuation = Vec::new();
                let mut seen = Vec::new();
                for hit in &out {
                    r.turn_bytes(hit, hit.off + cue.len() as u32, 64, &mut continuation).unwrap();
                    let turn = &laid.iter().find(|t| t.turn_id == hit.turn_id).unwrap().bytes;
                    let from = (hit.off as usize + cue.len()).min(turn.len());
                    assert_eq!(continuation, &turn[from..(from + 64).min(turn.len())], "{form:?}");
                    seen.push(continuation.clone());
                }
                results.push((pages, cue.to_vec(), tuples(&out), seen));
            }
            let mut ending = Vec::new();
            r.anchor_hits(&[3], b"trailing_marker!", 1, &mut ending).unwrap();
            assert_eq!(ending[0].off + 16, ending[0].turn_len, "the occurrence ends its turn and is taken");
        }
        let per_form = results.len() / 3;
        assert_eq!(results[..per_form], results[per_form..2 * per_form]);
        assert_eq!(results[..per_form], results[2 * per_form..]);
    }
}

/// A deterministic generator of test text.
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

#[derive(Clone, Copy, Debug)]
enum Corpus {
    Ascii,
    Japanese,
    Mixed,
    Repetitive,
    IllFormed,
}

fn turn_text(rng: &mut Rng, corpus: Corpus, len: usize) -> Vec<u8> {
    const WORDS: [&str; 12] = ["the", "code", "is", "ALPHA", "beta", "x1", "rule_7", "--", "  ", "key:", "value", "\n"];
    const JA: [&str; 12] = ["日本語", "アンカー", "検証", "の", "は", "テキスト", "、", "。", "東京", "ｶﾅ", "　", "語"];
    let mut out = Vec::new();
    while out.len() < len {
        match corpus {
            Corpus::Ascii => {
                out.extend_from_slice(WORDS[rng.below(WORDS.len())].as_bytes());
                out.push(b' ');
            }
            Corpus::Japanese => out.extend_from_slice(JA[rng.below(JA.len())].as_bytes()),
            Corpus::Mixed => {
                let pick = rng.below(4);
                match pick {
                    0 => out.extend_from_slice(WORDS[rng.below(WORDS.len())].as_bytes()),
                    1 => out.extend_from_slice(JA[rng.below(JA.len())].as_bytes()),
                    2 => out.extend_from_slice("\u{1F642}é".as_bytes()),
                    _ => out.push(0x00),
                }
            }
            Corpus::Repetitive => out.extend_from_slice(if rng.below(8) == 0 { b"ab" } else { b"a" }),
            Corpus::IllFormed => {
                // Every byte value but 0xFF: lone continuation bytes, cut lead bytes, 0x00.
                let b = rng.below(255) as u8;
                out.push(b);
            }
        }
    }
    out.truncate(len);
    out
}

fn random_cue(rng: &mut Rng, laid: &[Laid], min_len: usize) -> Vec<u8> {
    let len = min_len + rng.below(40);
    if rng.below(5) == 0 || laid.is_empty() {
        let mut cue = turn_text(rng, Corpus::IllFormed, len);
        cue.iter_mut().for_each(|b| if *b == 0xFF { *b = 0 });
        return cue;
    }
    let turn = &laid[rng.below(laid.len())].bytes;
    if turn.len() < len {
        return turn_text(rng, Corpus::Ascii, len);
    }
    let at = rng.below(turn.len() - len + 1);
    turn[at..at + len].to_vec()
}

fn options(rule: u32, stride: u32, flags: u32, key_depth: u32, block: u32) -> SegmentOptions {
    SegmentOptions { anchor_rule: rule, stride, flags, key_depth, block, ..SegmentOptions::default() }
}

/// Two scopes, each with two segments that do not tile and a tail, in one form. Turn ids come from one rising
/// counter taken by the scopes in turn, so the scopes' ids interleave.
fn random_generation(rng: &mut Rng, corpus: Corpus, opts: &SegmentOptions, form: Form)
    -> (Vec<GenerationEntry>, Vec<Laid>) {
    let mut laid = Vec::new();
    let mut entries = Vec::new();
    let mut next_id = 1u64;
    let scopes = [10u64, 20];
    let mut bases = [0u64; 2];
    for part in 0..2 {
        for (s, &scope) in scopes.iter().enumerate() {
            let turns: Vec<(u64, Vec<u8>)> = (0..2 + rng.below(6)).map(|_| {
                next_id += 1 + rng.below(2) as u64;
                let len = if rng.below(6) == 0 { 0 } else { rng.below(900) };
                (next_id, turn_text(rng, corpus, len))
            }).collect();
            let start = if part == 1 { rng.below(3) as u32 * 7 } else { 0 };
            let span = span_for(&turns, start) + if rng.below(2) == 0 { PAGE as u32 } else { 0 };
            entries.extend(segment_entries(scope, bases[s], start, span, &turns, opts.clone(), form, &mut laid));
            bases[s] += u64::from(span) + PAGE as u64 * rng.below(3) as u64;
        }
    }
    for (s, &scope) in scopes.iter().enumerate() {
        let turns: Vec<(u64, Vec<u8>)> = (0..1 + rng.below(4)).map(|_| {
            next_id += 1;
            let len = rng.below(700);
            (next_id, turn_text(rng, corpus, len))
        }).collect();
        entries.push(tail_entry(scope, bases[s], &turns, &mut laid));
    }
    (entries, laid)
}

/// The plans as written, every reduction, each reduction alone, and the back window tried for every plan it improves.
const TUNINGS: [ReaderTuning; 6] = [
    ReaderTuning::PLANS_AS_WRITTEN,
    ReaderTuning { index_only_plan: true, pages_in_place: true, proved_first: true,
        back_window: Some(BackWindowRule { min_unproved: 64, per_proved: 4, regardless_of_cost: false }),
        tail_index: TailIndexMode::Attach },
    ReaderTuning { index_only_plan: true, ..ReaderTuning::PLANS_AS_WRITTEN },
    ReaderTuning { pages_in_place: true, ..ReaderTuning::PLANS_AS_WRITTEN },
    ReaderTuning { proved_first: true, ..ReaderTuning::PLANS_AS_WRITTEN },
    ReaderTuning { back_window: Some(BackWindowRule { min_unproved: 0, per_proved: 0, regardless_of_cost: true }),
        proved_first: true, ..ReaderTuning::PLANS_AS_WRITTEN },
];

/// Every page open is counted under one purpose, and every probed segment under one plan.
fn check_counters(stats: &LookupStats, label: &str) {
    assert_eq!(stats.page_opens, stats.range_opens_miss + stats.range_opens_found + stats.verify_opens_before_anchor
        + stats.verify_opens_past_depth + stats.bytes_opens, "{label}: {stats:?}");
    assert_eq!(stats.segments_probed + stats.tails_by_index, stats.plans_one_probe + stats.plans_shifts
        + stats.plans_none + stats.plans_back_window, "{label}: {stats:?}");
    if stats.tails_by_index > 0 && stats.tail_bytes_scanned > 0 {
        panic!("{label}: a tail was scanned although the lookup went through tail indexes: {stats:?}");
    }
    assert!(stats.segments_empty_without_pages >= stats.plans_none, "{label}: {stats:?}");
    assert!(stats.segments_empty_without_pages <= stats.segments_probed + stats.tails_by_index, "{label}: {stats:?}");
}

/// The whole answer and a bounded one, with the plans as written and with the page-open reductions: the same
/// hits in the same order. Returns the counters of the whole answer with every reduction on, and with the back
/// window tried for every plan.
fn check_lookup(r: &mut Reader, laid: &[Laid], scopes: &[u64], cue: &[u8], exact: bool, rng: &mut Rng, label: &str)
    -> (LookupStats, LookupStats) {
    let all = brute_force(laid, scopes, cue);
    let mut out = Vec::new();
    let mut runs = Vec::new();
    let mut answers = Vec::new();
    for tuning in [ReaderTuning::PLANS_AS_WRITTEN, TUNINGS[5], ReaderTuning::default()] {
        r.set_tuning(tuning);
        let stats = r.anchor_hits(scopes, cue, usize::MAX, &mut out).unwrap();
        check_counters(&stats, label);
        assert_eq!(stats.hits_examined as usize, out.len());
        answers.push(tuples(&out));
        runs.push(stats);
    }
    assert!(answers.windows(2).all(|w| w[0] == w[1]), "{label}: the reductions change the hits of cue {cue:?}");
    let got = answers.pop().unwrap();
    if exact {
        assert_eq!(got, all, "{label}: cue {cue:?}");
    } else {
        assert!(got.iter().all(|h| all.contains(h)), "{label}: a best-effort hit that is no occurrence");
        assert!(got.windows(2).all(|w| (w[0].1, w[0].0, w[0].2) > (w[1].1, w[1].0, w[1].2)), "{label}: order");
    }
    let k = 1 + rng.below(all.len().max(1) + 2);
    r.set_tuning(TUNINGS[rng.below(TUNINGS.len())]);
    let stats = r.anchor_hits(scopes, cue, k, &mut out).unwrap();
    check_counters(&stats, label);
    assert_eq!(out.len(), got.len().min(k), "{label}: the bound");
    assert_eq!(tuples(&out), got[..out.len()], "{label}: the first {k}");
    assert_eq!(stats.hits_examined as usize, out.len());
    if let Some(hit) = out.first() {
        let mut bytes = Vec::new();
        let read = r.turn_bytes(hit, 0, 1 + rng.below(40_000) as u32, &mut bytes).unwrap();
        assert_eq!(read.page_opens, read.bytes_opens, "{label}: turn_bytes opens: {read:?}");
        check_counters(&read, label);
    }
    r.set_tuning(ReaderTuning::default());
    (runs[2], runs[1])
}

/// The lookup equals a plain scan over the turns for random cues: forms A (LZ4, plain) and B and the tail;
/// strides 1, 3 and 12; HYBRID (one-probe and K-shift plans) and STRIDE_K; with and without TAG8, FENCE,
/// BLKMAX and the heads; key depths 12 and 32; blocks 4 and 64. WORD_CJK is best effort, and exact for a cue
/// with a guaranteed anchor.
#[test]
fn lookup_equals_a_plain_scan_on_random_corpora() {
    let mut rng = Rng(0x0123_4567_89AB_CDEF);
    let flag_sets = [SEG_FENCE | SEG_BLKMAX | SEG_TAG8, 0, SEG_HEAD4 | SEG_HEAD8, SEG_FENCE, SEG_HEAD8 | SEG_TAG8 | SEG_BLKMAX];
    let mut lookups = 0;
    let mut one_probe_cues = 0;
    let mut totals = LookupStats::default();
    for (round, corpus) in [Corpus::Ascii, Corpus::Japanese, Corpus::Mixed, Corpus::Repetitive, Corpus::IllFormed]
        .into_iter().cycle().take(30).enumerate() {
        let rule = [RULE_HYBRID, RULE_HYBRID, RULE_STRIDE_K, RULE_WORD_CJK][round % 4];
        let stride = [1u32, 3, 12][round % 3];
        let flags = flag_sets[round % flag_sets.len()];
        let (depth, block) = if round % 2 == 0 { (32, 64) } else { (12, 4) };
        let form = [Form::Dense, Form::PackedLz4, Form::PackedPlain][round % 3];
        let opts = options(rule, stride, flags, depth, block);
        let (entries, laid) = random_generation(&mut rng, corpus, &opts, form);
        let cache = PageCache::new(if round % 2 == 0 { 1024 } else { 4 });
        let mut r = reader(entries, &cache);
        let label = format!("round {round} {corpus:?} rule {rule} K {stride} flags {flags:#x} D {depth} B {block} {form:?}");
        for _ in 0..25 {
            let cue = random_cue(&mut rng, &laid, stride as usize);
            if cue.is_empty() || cue.contains(&0xFF) {
                continue;
            }
            let exact = rule != RULE_WORD_CJK || guaranteed_anchor(&cue).is_some();
            if guaranteed_anchor(&cue).is_some() {
                one_probe_cues += 1;
            }
            for scopes in [&[10u64, 20][..], &[20], &[10, 20, 10]] {
                let (stats, forced) = check_lookup(&mut r, &laid, scopes, &cue, exact, &mut rng, &label);
                totals.plans_none += stats.plans_none;
                totals.plans_one_probe += stats.plans_one_probe;
                totals.plans_shifts += stats.plans_shifts;
                totals.pages_read_in_place += stats.pages_read_in_place;
                totals.plans_back_window += forced.plans_back_window;
                totals.tails_by_index += stats.tails_by_index;
                totals.tail_bytes_scanned += forced.tail_bytes_scanned;
                lookups += 1;
            }
        }
    }
    assert!(lookups > 1500 && one_probe_cues > 100, "{lookups} lookups, {one_probe_cues} cues with a guaranteed anchor");
    assert!(totals.plans_none > 100 && totals.plans_one_probe > 100 && totals.plans_shifts > 100
        && totals.plans_back_window > 50 && totals.pages_read_in_place > 100 && totals.tails_by_index > 500
        && totals.tail_bytes_scanned > 0,
        "every plan and the in-place reads are exercised: {totals:?}");
}

/// An older segment is not started while a newer source's bound leads. Three segments of one scope
/// hold 40 occurrences each; a lookup of at most 40 opens and probes the newest only, one of 41 to 80 the two
/// newest, and the whole answer all three; the hits are the plain scan's first ones.
#[test]
fn an_older_segment_waits_until_its_bound_leads() {
    let mut rng = Rng(0xDEF3);
    let mut entries = Vec::new();
    let mut laid = Vec::new();
    let (mut base, mut next_id) = (0u64, 1u64);
    for _ in 0..3 {
        let turns: Vec<(u64, Vec<u8>)> = (0..40).map(|_| {
            next_id += 1;
            let len = 200 + rng.below(400);
            let mut body = turn_text(&mut rng, Corpus::Ascii, len);
            body.extend_from_slice(b" the deferred marker ");
            (next_id, body)
        }).collect();
        let span = span_for(&turns, 0);
        for form in [Form::PackedLz4] {
            entries.extend(segment_entries(6, base, 0, span, &turns, SegmentOptions::default(), form, &mut laid));
        }
        base += u64::from(span);
    }
    let all = brute_force(&laid, &[6], b"the deferred marker");
    assert_eq!(all.len(), 120);
    for tuning in [ReaderTuning::PLANS_AS_WRITTEN, ReaderTuning::default()] {
        for (max_hits, segments) in [(1usize, 1u32), (40, 1), (41, 2), (80, 2), (81, 3), (usize::MAX, 3)] {
            let cache = PageCache::new(1024);
            let mut r = reader(entries.clone(), &cache);
            r.set_tuning(tuning);
            let mut out = Vec::new();
            let stats = r.anchor_hits(&[6], b"the deferred marker", max_hits, &mut out).unwrap();
            assert_eq!(tuples(&out), all[..max_hits.min(120)], "{tuning:?} max_hits {max_hits}");
            assert_eq!(stats.segments_probed, segments, "{tuning:?} max_hits {max_hits}: {stats:?}");
            assert_eq!(cache.stats().opens, u64::from(stats.page_opens));
        }
    }
}

/// The back window on the case it is for: a cue whose first bytes are rare and whose suffix past
/// them is common, so the K-shift plan (and the one-probe plan of a guaranteed anchor inside the first K bytes)
/// leaves thousands of candidates that need the text. The back window {-1, 0, .., K-2} gives the same hits as
/// a plain scan with a fraction of the page opens, for HYBRID and STRIDE_K, strides 2 to 4, in every form.
#[test]
fn the_back_window_answers_a_rare_cue_with_a_common_suffix() {
    let mut rng = Rng(0xBAC4);
    let suffixes: [&[u8]; 2] = [b"            return value;\n", "はします。それでは、次の手順".as_bytes()];
    for (round, (rule, stride)) in [(RULE_HYBRID, 3u32), (RULE_HYBRID, 2), (RULE_STRIDE_K, 3), (RULE_HYBRID, 4),
        (RULE_STRIDE_K, 2)].into_iter().enumerate() {
        let suffix = suffixes[round % 2];
        // The rare lead is K - 1 bytes long: every shift of {0, .., K-1} but the last still starts inside it.
        let lead = &b"Q7Z"[..stride as usize - 1];
        let turns: Vec<(u64, Vec<u8>)> = (1..=16_000u64).map(|id| {
            let len = 10 + rng.below(40);
            let mut body = turn_text(&mut rng, Corpus::Ascii, len);
            for _ in 0..1 + rng.below(3) {
                // A common two-byte lead, and now and then the rare one.
                body.extend_from_slice(if rng.below(2000) == 0 { lead } else {
                    &[&b"abc"[..], b"; x", b"123"][rng.below(3)][..lead.len()] });
                body.extend_from_slice(suffix);
                let len = rng.below(20);
                body.extend(turn_text(&mut rng, Corpus::Ascii, len));
            }
            (id, body)
        }).collect();
        let mut cue = lead.to_vec();
        cue.extend_from_slice(&suffix[..16 - lead.len()]);
        let opts = options(rule, stride, SEG_FENCE | SEG_BLKMAX | SEG_TAG8, 32, 64);
        for form in [Form::PackedLz4, Form::PackedPlain, Form::Dense] {
            let mut laid = Vec::new();
            let span = span_for(&turns, 0);
            let entries = segment_entries(3, 0, 0, span, &turns, opts.clone(), form, &mut laid);
            let all = brute_force(&laid, &[3], &cue);
            assert!(!all.is_empty() && all.len() < 64 && span as usize / PAGE > 100, "round {round}: {} occurrences",
                all.len());
            let mut counts = Vec::new();
            for tuning in [ReaderTuning::PLANS_AS_WRITTEN, ReaderTuning::default()] {
                let cache = PageCache::new(4096);
                let mut r = reader(entries.clone(), &cache);
                r.set_tuning(tuning);
                let mut out = Vec::new();
                let stats = r.anchor_hits(&[3], &cue, usize::MAX, &mut out).unwrap();
                check_counters(&stats, "back window");
                assert_eq!(tuples(&out), all, "round {round} {form:?} {tuning:?}");
                counts.push(stats);
            }
            let (before, after) = (counts[0], counts[1]);
            assert_eq!(after.plans_back_window, 1, "round {round} {form:?}: {after:?}");
            assert!(after.candidates_checked * 4 < before.candidates_checked, "round {round} {form:?}: {before:?} {after:?}");
            if form == Form::PackedLz4 {
                assert!(after.page_opens * 2 < before.page_opens, "round {round}: {before:?} {after:?}");
            }
        }
    }
}

/// Answer 28 B4 and the merge: turn id descending, then scope descending, then offset descending, over scopes
/// whose turn ids interleave and tie, with segments and a tail in one scope and several segments in another.
#[test]
fn order_across_scopes_segments_and_tails() {
    let cache = PageCache::new(64);
    let mut laid = Vec::new();
    let mut entries = Vec::new();
    let t = |s: &str| s.as_bytes().to_vec();
    // Scope 10: two segments, then a tail. Scope 20: three segments. Ids interleave; ids 7 and 30 occur in both.
    entries.extend(segment_entries(10, 0, 0, 16384, &[(1, t("the code is ALPHA")), (3, t("x the code is ALPHA x"))],
        SegmentOptions::default(), Form::PackedLz4, &mut laid));
    entries.extend(segment_entries(10, 5 * 16384, 100, 16384, &[(7, t("the code is ALPHA, the code is GAMMA"))],
        SegmentOptions::default(), Form::Dense, &mut laid));
    entries.push(tail_entry(10, 8 * 16384, &[(30, t("the code is TAIL")), (40, t("the code is NEWEST"))], &mut laid));
    entries.extend(segment_entries(20, 0, 0, 16384, &[(2, t("the code is BETA")), (7, t("the code is BETA"))],
        SegmentOptions::default(), Form::PackedPlain, &mut laid));
    entries.extend(segment_entries(20, 16384, 0, 16384, &[(9, t("the code is DELTA"))],
        SegmentOptions::default(), Form::PackedLz4, &mut laid));
    entries.extend(segment_entries(20, 3 * 16384, 0, 32768, &[(30, t("the code is EPSILON the code is"))],
        SegmentOptions::default(), Form::Dense, &mut laid));
    let mut r = reader(entries, &cache);
    let mut out = Vec::new();
    r.anchor_hits(&[10, 20], b"the code is", usize::MAX, &mut out).unwrap();
    let order: Vec<(u64, u64, u32)> = out.iter().map(|h| (h.turn_id, h.scope, h.off)).collect();
    assert_eq!(order, vec![(40, 10, 0), (30, 20, 20), (30, 20, 0), (30, 10, 0), (9, 20, 0), (7, 20, 0), (7, 10, 19),
        (7, 10, 0), (3, 10, 2), (2, 20, 0), (1, 10, 0)]);
    assert_eq!(tuples(&out), brute_force(&laid, &[10, 20], b"the code is"));
    // The bound cuts the merge: the four newest, and no segment of an older turn range is probed.
    let stats = r.anchor_hits(&[10, 20], b"the code is", 4, &mut out).unwrap();
    assert_eq!(out.iter().map(|h| (h.turn_id, h.scope)).collect::<Vec<_>>(), vec![(40, 10), (30, 20), (30, 20), (30, 10)]);
    assert_eq!(stats.hits_examined, 4);
    assert!(stats.segments_probed <= 2, "{stats:?}");
    r.anchor_hits(&[20], b"the code is", 3, &mut out).unwrap();
    assert_eq!(out.iter().map(|h| (h.turn_id, h.off)).collect::<Vec<_>>(), vec![(30, 20), (30, 0), (9, 0)]);
}

/// A thinned segment at stride 12 (answer 25): `max_stride` is 12 and a cue of 8 bytes is refused by name;
/// a cue of 12 bytes is answered exactly.
#[test]
fn a_thinned_stride_raises_the_minimum_cue() {
    let cache = PageCache::new(64);
    let mut laid = Vec::new();
    let turns = vec![(1u64, b"the stride twelve segment holds this sentence twice; the stride twelve segment".to_vec())];
    let mut entries = segment_entries(5, 0, 0, 16384, &turns, options(RULE_HYBRID, 12, SEG_FENCE | SEG_BLKMAX | SEG_TAG8, 32, 64),
        Form::PackedLz4, &mut laid);
    entries.extend(segment_entries(6, 0, 0, 16384, &turns, SegmentOptions::default(), Form::Dense, &mut laid));
    let mut r = reader(entries, &cache);
    assert_eq!((r.max_stride(&[5]), r.max_stride(&[6]), r.max_stride(&[5, 6]), r.max_stride(&[7])), (12, 3, 12, 1));
    let mut out = Vec::new();
    assert_eq!(r.anchor_hits(&[5], b"segment!", 8, &mut out), Err(IndexError::MinLen { cue_len: 8, stride: 12 }));
    assert_eq!(r.anchor_hits(&[5, 6], b"stride t", 8, &mut out), Err(IndexError::MinLen { cue_len: 8, stride: 12 }));
    r.anchor_hits(&[6], b"stride t", 8, &mut out).unwrap();
    assert_eq!(out.len(), 2);
    for cue in [&b"stride twelv"[..], b"twelve segment", b"e stride twelve segment"] {
        r.anchor_hits(&[5], cue, usize::MAX, &mut out).unwrap();
        assert_eq!(tuples(&out), brute_force(&laid, &[5], cue));
        assert_eq!(out.len(), 2, "{cue:?}");
    }
    assert_eq!(r.anchor_hits(&[5], b"", 8, &mut out), Err(IndexError::BadCue));
    assert_eq!(r.anchor_hits(&[5], b"twelve\xFFsegment", 8, &mut out), Err(IndexError::BadCue));
}

/// A tail answers alike through its derived index and by the scan, and both equal a plain scan: empty and 1-byte
/// turns, 0x00 and ill-formed UTF-8, cues that end a turn, cues of 1 and 2 bytes (shorter than the derived stride,
/// so scanned in both modes), a tail of one turn, every bound inside the tail and across the tail and the segments,
/// and the B4 order across two scopes with a tail each. The derived index never raises `max_stride`.
#[test]
fn a_tail_answers_alike_through_its_index_and_by_the_scan() {
    let cache = PageCache::new(64);
    let mut laid = Vec::new();
    let mut entries = Vec::new();
    let stride_1 = options(RULE_HYBRID, 1, SEG_FENCE | SEG_BLKMAX | SEG_TAG8, 32, 64);
    entries.extend(segment_entries(10, 0, 0, 16384, &[(1, b"abc and ab".to_vec()), (3, b"\x00abc".to_vec())],
        stride_1.clone(), Form::Dense, &mut laid));
    entries.push(tail_entry(10, 16384, &[(5, Vec::new()), (6, b"x".to_vec()), (7, b"\x00ab\x00abc".to_vec()),
        (8, b"\xC3\x28ab\xE2\x82\xC3".to_vec()), (9, b"the cue ends here: abc".to_vec()), (12, b"abcabc".to_vec())],
        &mut laid));
    entries.extend(segment_entries(20, 0, 0, 16384, &[(2, b"abc".to_vec()), (4, b"zabcz abc".to_vec())],
        stride_1, Form::PackedLz4, &mut laid));
    entries.push(tail_entry(20, 16384, &[(9, b"abc\x00abc".to_vec()), (11, b"ab".to_vec()), (13, b"c abc".to_vec())],
        &mut laid));
    // Scope 30: a tail of one turn; scope 31: a tail of one empty turn.
    entries.push(tail_entry(30, 0, &[(40, b"abcab".to_vec())], &mut laid));
    entries.push(tail_entry(31, 0, &[(41, Vec::new())], &mut laid));
    let mut r = reader(entries, &cache);
    assert_eq!((r.max_stride(&[10]), r.max_stride(&[20]), r.max_stride(&[30]), r.max_stride(&[31])), (1, 1, 1, 1));
    assert!(r.generation().derived_bytes() > 0);
    let cues: [&[u8]; 12] = [b"a", b"c", b"ab", b"bc", b"\x00a", b"abc", b"bca", b"\x00abc", b"\xC3\x28ab", b"\x82\xC3",
        b": abc", b"abcab"];
    let mut indexed = 0;
    for mode in [TailIndexMode::Attach, TailIndexMode::Off] {
        r.set_tail_index(mode);
        for cue in cues {
            for scopes in [&[10u64, 20][..], &[10], &[20], &[30], &[31], &[31, 30, 20, 10]] {
                let all = brute_force(&laid, scopes, cue);
                let label = format!("{mode:?} cue {cue:?} scopes {scopes:?}");
                let mut out = Vec::new();
                let stats = r.anchor_hits(scopes, cue, usize::MAX, &mut out).unwrap();
                check_counters(&stats, &label);
                assert_eq!(tuples(&out), all, "{label}");
                let tails = scopes.len() as u32;
                match (mode, cue.len() >= 3) {
                    (TailIndexMode::Attach, true) => {
                        assert_eq!((stats.tails_by_index, stats.tail_bytes_scanned), (tails, 0), "{label}: {stats:?}");
                        indexed += 1;
                    }
                    _ => assert_eq!(stats.tails_by_index, 0, "{label}: {stats:?}"),
                }
                for k in 1..=all.len() + 1 {
                    let stats = r.anchor_hits(scopes, cue, k, &mut out).unwrap();
                    check_counters(&stats, &label);
                    assert_eq!(tuples(&out), all[..k.min(all.len())], "{label}: max_hits {k}");
                    assert_eq!(stats.hits_examined as usize, out.len());
                }
            }
        }
    }
    assert_eq!(indexed, cues.iter().filter(|c| c.len() >= 3).count() * 6);
}

/// Answer 29 N1 and the B2 case of the letter of 02:05: 50,000 turns that all end with the same 16-byte footer.
/// The lookup takes the 256 learned last, turn-ending ones included, and stops there.
#[test]
fn fifty_thousand_turn_ending_footers_stop_at_the_bound() {
    const FOOTER: &[u8; 16] = b"\n</tool_response";
    let mut rng = Rng(42);
    let turns: Vec<(u64, Vec<u8>)> = (1..=50_000u64).map(|id| {
        let len = 20 + rng.below(60);
        let mut body = turn_text(&mut rng, Corpus::Ascii, len);
        body.extend_from_slice(FOOTER);
        (id, body)
    }).collect();
    let span = span_for(&turns, 0);
    for form in [Form::PackedLz4, Form::Dense] {
        let mut laid = Vec::new();
        let entries = segment_entries(1, 0, 0, span, &turns, SegmentOptions::default(), form, &mut laid);
        let cache = PageCache::new(1024);
        let r = reader(entries, &cache);
        let (out, stats, r) = within(Duration::from_secs(60), move || {
            let mut r = r;
            let mut out = Vec::new();
            let stats = r.anchor_hits(&[1], FOOTER, 256, &mut out).unwrap();
            (out, stats, r)
        });
        assert_eq!(out.len(), 256);
        assert_eq!(stats.hits_examined, 256);
        for (i, hit) in out.iter().enumerate() {
            assert_eq!((hit.turn_id, hit.off + 16), (50_000 - i as u64, hit.turn_len), "{form:?}: hit {i}");
        }
        assert_eq!(tuples(&out), brute_force(&laid, &[1], FOOTER)[..256]);
        assert!(stats.probes <= 4, "{form:?}: {stats:?}");
        assert!(stats.segments_probed == 1, "{form:?}: {stats:?}");
        if form == Form::PackedLz4 {
            assert!(stats.page_opens <= 256, "{form:?}: page opens stay bounded: {stats:?}");
        }
        eprintln!("{form:?}: {stats:?} over {} pages", span as usize / PAGE);
        drop(r);
    }
}

/// The same 50,000 footers in a tail (a stream of 4.6 MB): through its derived index and by the scan, the 256
/// learned last, and bounded work in both modes.
#[test]
fn fifty_thousand_turn_ending_footers_in_a_tail_stop_at_the_bound() {
    const FOOTER: &[u8; 16] = b"\n</tool_response";
    let mut rng = Rng(42);
    let turns: Vec<(u64, Vec<u8>)> = (1..=50_000u64).map(|id| {
        let len = 20 + rng.below(60);
        let mut body = turn_text(&mut rng, Corpus::Ascii, len);
        body.extend_from_slice(FOOTER);
        (id, body)
    }).collect();
    let mut laid = Vec::new();
    let entry = tail_entry(1, 0, &turns, &mut laid);
    let expected = brute_force(&laid, &[1], FOOTER)[..256].to_vec();
    let generation = Arc::new(Generation::build(vec![entry], PageCache::new(64)).unwrap());
    assert!(generation.derived_bytes() > 0);
    for mode in [TailIndexMode::Attach, TailIndexMode::Off] {
        let mut r = Reader::new(generation.clone());
        r.set_tail_index(mode);
        let (out, stats) = within(Duration::from_secs(60), move || {
            let mut out = Vec::new();
            let stats = r.anchor_hits(&[1], FOOTER, 256, &mut out).unwrap();
            (out, stats)
        });
        assert_eq!(tuples(&out), expected, "{mode:?}");
        assert!(out.iter().all(|hit| hit.off + 16 == hit.turn_len));
        assert_eq!(stats.page_opens, 0, "{mode:?}: {stats:?}");
        match mode {
            TailIndexMode::Attach => {
                assert_eq!((stats.tails_by_index, stats.segments_probed, stats.tail_bytes_scanned), (1, 0, 0));
                assert!(stats.probes <= 4 && stats.candidates_checked <= 1024, "{stats:?}");
            }
            TailIndexMode::Off => {
                assert_eq!(stats.tails_by_index, 0);
                assert!(stats.tail_bytes_scanned < 64 << 10, "{stats:?}");
            }
        }
        eprintln!("{mode:?}: {stats:?}");
    }
}

#[test]
fn opened_pages_are_cached_evicted_and_wiped() {
    // 70 parts of 16 pages, one scope each: 1120 distinct pages, each holding one turn that fills it.
    let mut rng = Rng(7);
    let mut entries = Vec::new();
    let mut laid = Vec::new();
    for part in 0..70u64 {
        let turns: Vec<(u64, Vec<u8>)> = (0..16u64).map(|i| {
            let mut body = format!("part {part:02} page {i:02} ").into_bytes();
            body.extend(turn_text(&mut rng, Corpus::Ascii, PAGE - body.len() - 1));
            (part * 100 + i + 1, body)
        }).collect();
        entries.extend(segment_entries(part, 0, 0, 16 * PAGE as u32, &turns, SegmentOptions::default(),
            Form::PackedLz4, &mut laid));
    }
    for capacity in [1024usize, 4096] {
        let cache = PageCache::new(capacity);
        assert_eq!(cache.capacity_pages(), capacity);
        let mut r = reader(entries.clone(), &cache);
        let mut out = Vec::new();
        let mut bytes = Vec::new();
        let mut totals = LookupStats::default();
        for part in 0..70u64 {
            let stats = r.anchor_hits(&[part], format!("part {part:02} page ").as_bytes(), 16, &mut out).unwrap();
            assert_eq!(out.len(), 16);
            totals.page_opens += stats.page_opens;
            totals.page_hits += stats.page_hits;
            for hit in out.clone() {
                let read = r.turn_bytes(&hit, 0, 16, &mut bytes).unwrap();
                assert_eq!(bytes, format!("part {part:02} page {:02} ", hit.turn_id % 100 - 1).as_bytes());
                totals.page_opens += read.page_opens;
                totals.page_hits += read.page_hits;
            }
        }
        let stats = cache.stats();
        assert_eq!(stats.opens, u64::from(totals.page_opens));
        assert_eq!(stats.hits, u64::from(totals.page_hits));
        assert!(stats.opens >= 1120, "{stats:?}");
        assert_eq!(stats.held_pages, capacity.min(1120));
        assert_eq!(stats.evictions, stats.opens - stats.held_pages as u64);
        assert_eq!(stats.wiped_pages, stats.evictions, "every evicted page is wiped");
        // Least recently used first: the pages of part 0 went first under capacity 1024, and are cold again.
        let before = cache.stats().opens;
        r.anchor_hits(&[69], b"part 69 page ", 16, &mut out).unwrap();
        for hit in out.clone() {
            r.turn_bytes(&hit, 0, 4, &mut bytes).unwrap();
        }
        assert_eq!(cache.stats().opens, before, "the most recent part is still cached");
        let oldest = laid_hit(&mut r, 0);
        r.turn_bytes(&oldest, 0, 4, &mut bytes).unwrap();
        assert_eq!(cache.stats().opens > before, capacity < 1120, "the oldest part was evicted only under 1024");
        cache.close_pages();
        let closed = cache.stats();
        assert_eq!((closed.held_pages, closed.wiped_pages), (0, closed.opens), "close_pages wipes every page");
        r.anchor_hits(&[3], b"part 03 page 04 ", 1, &mut out).unwrap();
        r.turn_bytes(&out[0], 0, 4, &mut bytes).unwrap();
        assert!(cache.stats().opens > closed.opens, "the next read after close_pages is cold");
        drop(r);
        let weak = Arc::downgrade(&cache);
        drop(cache);
        assert!(weak.upgrade().is_none(), "a segment holds no strong reference to a cache");
    }
}

/// The newest hit of part `part`'s own prefix.
fn laid_hit(r: &mut Reader, part: u64) -> AnchorHit {
    let mut out = Vec::new();
    r.anchor_hits(&[part], format!("part {part:02} page 00 ").as_bytes(), 1, &mut out).unwrap();
    out[0]
}

#[test]
fn a_dropped_segment_purges_its_opened_pages() {
    let mut rng = Rng(9);
    let mut laid = Vec::new();
    let turns = |rng: &mut Rng, first: u64| -> Vec<(u64, Vec<u8>)> {
        (0..4).map(|i| (first + i, turn_text(rng, Corpus::Mixed, PAGE - 10))).collect()
    };
    let a = turns(&mut rng, 1);
    let b = turns(&mut rng, 10);
    let cache = PageCache::new(64);
    let seg_a = segment_entries(1, 0, 0, 4 * PAGE as u32, &a, SegmentOptions::default(), Form::PackedLz4, &mut laid);
    let seg_b = segment_entries(2, 0, 0, 4 * PAGE as u32, &b, SegmentOptions::default(), Form::PackedLz4, &mut laid);
    let both = Arc::new(Generation::build(seg_a.iter().chain(&seg_b).cloned().collect(), cache.clone()).unwrap());
    let only_b = Arc::new(Generation::build(seg_b.clone(), cache.clone()).unwrap());
    drop(seg_a);
    let mut r = Reader::new(both.clone());
    let mut out = Vec::new();
    for t in &laid {
        let cue = &t.bytes[100..140];
        r.anchor_hits(&[t.scope], cue, 4, &mut out).unwrap();
        let mut bytes = Vec::new();
        r.turn_bytes(&out[0], 0, 30, &mut bytes).unwrap();
    }
    let opened = cache.stats();
    assert_eq!((opened.held_pages, opened.wiped_pages), (8, 0), "{opened:?}");
    // The generation that held scope 1 goes (index.detach after drain): segment 1's pages are wiped at once.
    drop(r);
    drop(both);
    let after = cache.stats();
    assert_eq!((after.held_pages, after.wiped_pages), (4, 4), "{after:?}");
    let mut r = Reader::new(only_b.clone());
    r.anchor_hits(&[2], &laid[5].bytes[100..140], 4, &mut out).unwrap();
    assert!(cache.stats().hits > opened.hits, "the newer generation reads the shared segment's cached pages");
    drop(r);
    drop(only_b);
    drop(seg_b);
    assert_eq!(cache.stats().held_pages, 0);
    let weak = Arc::downgrade(&cache);
    drop(cache);
    assert!(weak.upgrade().is_none());
}

/// Writes the digest of items 1 to 13 (14a to 14c with bit 5) over the bytes as they stand.
fn reseal(b: &mut [u8]) {
    let flags = le32(b, 12);
    let (pages, turns, anchors, blocks) =
        (le32(b, 44) as usize, le32(b, 48) as usize, le32(b, 52) as usize, le32(b, 72) as usize);
    let a64 = |x: usize| (x + 63) & !63;
    let mut ranges = Vec::new();
    let mut at = 128;
    for (present, len) in [(true, 16 * pages), (true, 16 * turns), (true, 4 * anchors), (flags & 2 != 0, 4 * blocks),
        (flags & 1 != 0, 12 * blocks), (flags & 4 != 0, 4 * anchors), (flags & 8 != 0, 8 * anchors),
        (flags & 0x10 != 0, anchors)] {
        if present {
            ranges.push((at, len));
            at = a64(at + len);
        }
    }
    if flags & 0x20 != 0 {
        let payload = u64::from_le_bytes(b[at + 8..at + 16].try_into().unwrap()) as usize;
        ranges.push((at, 16 + 16 * pages));
        ranges.push((a64(at + 16 + 16 * pages), payload));
    }
    let mut x = Xxh64::new();
    for (s, e) in [(16, 24), (24, 32), (12, 16), (8, 12), (32, 112)] {
        x.update(&b[s..e]);
    }
    for (s, len) in ranges {
        x.update(&b[s..s + len]);
    }
    let d = x.finish();
    b[112..120].copy_from_slice(&d.to_le_bytes());
}

/// Files that pass `Segment::open` but whose index or text is inconsistent underneath: the lookup never
/// panics, never hangs and never reads out of bounds; a page that does not open is `Corrupt`.
#[test]
fn inconsistent_files_give_corrupt_or_some_answer_never_a_panic() {
    let mut rng = Rng(0xC0FFEE);
    let mut laid = Vec::new();
    let turns: Vec<(u64, Vec<u8>)> = (1..=40u64).map(|id| {
        let len = 300 + rng.below(900);
        (id, turn_text(&mut rng, Corpus::Mixed, len))
    }).collect();
    let span = span_for(&turns, 0);
    let mut writer = SegmentWriter::new(4, 0, span, SegmentOptions::default()).unwrap();
    for (id, bytes) in &turns {
        let rel = writer.push_turn(*id, bytes).unwrap();
        laid.push(Laid { scope: 4, turn_id: *id, global: u64::from(rel), bytes: bytes.clone() });
    }
    let built = writer.build().unwrap();
    let packed = built.packed_part(CODEC_LZ4).unwrap().file;
    let layout = built.header().layout();
    let v21 = layout.v21_file_bytes as usize;
    let payload = layout.packed_payload(built.header().n_pages) as usize;
    let cues: Vec<Vec<u8>> = (0..12).map(|_| random_cue(&mut rng, &laid, 3)).filter(|c| !c.contains(&0xFF)).collect();

    // A payload byte changed and the digest written again: the page does not open, or opens to another hash.
    let mut bad_payload = packed.clone();
    bad_payload[payload + 40] ^= 0x5A;
    reseal(&mut bad_payload);
    let seg = Segment::open(map(bad_payload)).unwrap();
    let generation = Generation::build(vec![GenerationEntry { scope: 4, base: 0, file: OpenedFile::Segment(Arc::new(seg)) }],
        PageCache::new(16)).unwrap();
    let mut r = Reader::new(Arc::new(generation));
    let mut out = Vec::new();
    let mut corrupt = 0;
    for cue in &cues {
        match r.anchor_hits(&[4], cue, 16, &mut out) {
            Err(IndexError::Corrupt(_)) => corrupt += 1,
            Ok(_) => {}
            Err(other) => panic!("{other:?}"),
        }
    }
    assert!(corrupt > 0, "a page whose stored bytes changed is refused at read time");

    // The same in a plain packed part (codec 0), whose pages are read in place: refused at read time, and again
    // on the next read, in place and through the cache alike.
    let mut bad_plain = built.packed_part(CODEC_PLAIN).unwrap().file;
    bad_plain[payload + 40] ^= 0x5A;
    reseal(&mut bad_plain);
    let seg = Segment::open(map(bad_plain)).unwrap();
    let generation = Generation::build(vec![GenerationEntry { scope: 4, base: 0, file: OpenedFile::Segment(Arc::new(seg)) }],
        PageCache::new(16)).unwrap();
    let mut r = Reader::new(Arc::new(generation));
    for tuning in [ReaderTuning::default(), ReaderTuning::PLANS_AS_WRITTEN] {
        r.set_tuning(tuning);
        let mut refused = [0, 0];
        for pass in refused.iter_mut() {
            for cue in &cues {
                match r.anchor_hits(&[4], cue, 16, &mut out) {
                    Err(IndexError::Corrupt(_)) => *pass += 1,
                    Ok(_) => {}
                    Err(other) => panic!("{other:?}"),
                }
            }
        }
        assert!(refused[0] > 0 && refused[0] == refused[1], "{tuning:?}: a changed plain page: {refused:?}");
    }

    // Random changes in anchors[], tag8[], fence[], turn_tab and the dense text, with blkmax and the digest kept
    // consistent so that the file still opens.
    let (dense_seg, dense_text) = built.dense_pair();
    let n_anchors = built.header().n_anchors as usize;
    let block = built.header().block as usize;
    let mut opened_ok = 0;
    for round in 0..120 {
        let (mut seg_bytes, mut text) = (if round % 2 == 0 { packed.clone() } else { dense_seg.clone() }, dense_text.clone());
        for _ in 0..1 + rng.below(6) {
            match rng.below(5) {
                0 => {
                    let i = rng.below(n_anchors);
                    let at = layout.anchors as usize + 4 * i;
                    let v = rng.below(span as usize) as u32;
                    seg_bytes[at..at + 4].copy_from_slice(&v.to_le_bytes());
                }
                1 => {
                    let (i, j) = (rng.below(n_anchors), rng.below(n_anchors));
                    let (ai, aj) = (layout.anchors as usize + 4 * i, layout.anchors as usize + 4 * j);
                    let (x, y) = (le32(&seg_bytes, ai), le32(&seg_bytes, aj));
                    seg_bytes[ai..ai + 4].copy_from_slice(&y.to_le_bytes());
                    seg_bytes[aj..aj + 4].copy_from_slice(&x.to_le_bytes());
                }
                2 => {
                    let at = layout.tag8.unwrap() as usize + rng.below(n_anchors);
                    seg_bytes[at] = rng.next() as u8;
                }
                3 => {
                    let at = layout.fence.unwrap() as usize + rng.below(12 * built.header().n_blocks as usize);
                    seg_bytes[at] = rng.next() as u8;
                }
                _ => {
                    let at = rng.below(text.len());
                    text[at] = rng.next() as u8;
                }
            }
        }
        // Keep blkmax[] the largest anchor of its block.
        let blkmax = layout.blkmax.unwrap() as usize;
        for b in 0..built.header().n_blocks as usize {
            let max = (b * block..((b + 1) * block).min(n_anchors))
                .map(|i| le32(&seg_bytes, layout.anchors as usize + 4 * i)).max().unwrap();
            seg_bytes[blkmax + 4 * b..blkmax + 4 * b + 4].copy_from_slice(&max.to_le_bytes());
        }
        assert!(v21 <= seg_bytes.len());
        reseal(&mut seg_bytes);
        let packed_form = round % 2 == 0;
        let Ok(seg) = Segment::open(map(seg_bytes)) else { continue };
        opened_ok += 1;
        let mut entries = vec![GenerationEntry { scope: 4, base: 0, file: OpenedFile::Segment(Arc::new(seg)) }];
        if !packed_form {
            entries.push(GenerationEntry { scope: 4, base: 0, file: OpenedFile::open(FileKind::Text, map(text)).unwrap() });
        }
        let r = Reader::new(Arc::new(Generation::build(entries, PageCache::new(8)).unwrap()));
        let cues = cues.clone();
        within(Duration::from_secs(60), move || {
            let mut r = r;
            let mut out = Vec::new();
            for cue in &cues {
                match r.anchor_hits(&[4], cue, 32, &mut out) {
                    Ok(_) => {
                        for hit in &out {
                            assert!(u64::from(hit.off) + cue.len() as u64 <= u64::from(hit.turn_len));
                            let mut bytes = Vec::new();
                            r.turn_bytes(hit, 0, u32::MAX, &mut bytes).unwrap();
                            assert_eq!(bytes.len(), hit.turn_len as usize);
                        }
                    }
                    Err(IndexError::Corrupt(_)) => {}
                    Err(other) => panic!("{other:?}"),
                }
            }
        });
    }
    assert!(opened_ok > 60, "{opened_ok} mutated files opened");
}

#[test]
fn turn_bytes_stays_inside_the_hit_s_own_turn() {
    let cache = PageCache::new(16);
    let mut laid = Vec::new();
    let turns = vec![(1u64, b"alpha turn".to_vec()), (2, Vec::new()), (3, b"gamma turn with alpha".to_vec())];
    let mut entries = segment_entries(1, 0, 0, 16384, &turns, SegmentOptions::default(), Form::PackedLz4, &mut laid);
    entries.push(tail_entry(1, 16384, &[(4, b"alpha in the tail".to_vec())], &mut laid));
    let mut r = reader(entries, &cache);
    let mut out = Vec::new();
    r.anchor_hits(&[1], b"alpha", 8, &mut out).unwrap();
    assert_eq!(out.iter().map(|h| (h.turn_id, h.off)).collect::<Vec<_>>(), vec![(4, 0), (3, 16), (1, 0)]);
    let mut bytes = Vec::new();
    r.turn_bytes(&out[0], 6, 100, &mut bytes).unwrap();
    assert_eq!(bytes, b"in the tail");
    r.turn_bytes(&out[1], 16, 100, &mut bytes).unwrap();
    assert_eq!(bytes, b"alpha", "never the sentinel or the next turn");
    r.turn_bytes(&out[2], 5, 100, &mut bytes).unwrap();
    assert_eq!(bytes, b" turn");
    r.turn_bytes(&out[2], 10, 100, &mut bytes).unwrap();
    assert!(bytes.is_empty());
    r.turn_bytes(&out[2], 3, 0, &mut bytes).unwrap();
    assert!(bytes.is_empty());
    // The last segment turn is cached. A matching start does not validate forged metadata.
    let hit = out[2];
    for bad in [
        AnchorHit { scope: hit.scope + 1, ..hit },
        AnchorHit { turn_id: hit.turn_id + 1, ..hit },
        AnchorHit { turn_len: hit.turn_len + 1, ..hit },
    ] {
        assert!(matches!(r.turn_bytes(&bad, 0, 4, &mut bytes), Err(IndexError::Invalid(_))));
        assert!(bytes.is_empty());
    }
    r.turn_bytes(&hit, 0, 5, &mut bytes).unwrap();
    assert_eq!(bytes, b"alpha");
    let mut forged = out[1];
    forged.turn_rel_start += 1;
    assert!(matches!(r.turn_bytes(&forged, 0, 4, &mut bytes), Err(IndexError::Invalid(_))));
    forged = out[1];
    forged.source = 99;
    assert!(matches!(r.turn_bytes(&forged, 0, 4, &mut bytes), Err(IndexError::Invalid(_))));
    forged = out[1];
    forged.turn_len += 1;
    assert!(matches!(r.turn_bytes(&forged, 0, 4, &mut bytes), Err(IndexError::Invalid(_))));
    // An empty generation is valid and answers nothing.
    let mut empty = Reader::new(Arc::new(Generation::empty(cache.clone())));
    assert_eq!(empty.anchor_hits(&[1], b"alpha", 8, &mut out).unwrap(), LookupStats::default());
    assert!(out.is_empty());
    assert_eq!(r.anchor_hits(&[1], b"alpha", 0, &mut out).unwrap(), LookupStats::default());
}

/// The seed's `guaranteed_anchor` against `onix_guaranteed_anchor` of the C engine (layout page 6.4): a file of
/// lines `<pattern hex> <C result under HYBRID> <C result under WORD_CJK>` written by a harness around
/// onix_v2.c, named by `NEON_ONIX_GUARANTEED_ANCHOR_VECTORS`. Skipped when the variable is not set.
#[test]
#[ignore = "needs NEON_ONIX_GUARANTEED_ANCHOR_VECTORS, a file written by the C engine"]
fn guaranteed_anchor_equals_the_c_engine() {
    let Ok(path) = std::env::var("NEON_ONIX_GUARANTEED_ANCHOR_VECTORS") else { return };
    let text = std::fs::read_to_string(path).unwrap();
    let (mut lines, mut differ) = (0, Vec::new());
    for line in text.lines() {
        let mut words = line.split(' ');
        let hex = words.next().unwrap();
        let pattern: Vec<u8> = (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect();
        let c_hybrid: i64 = words.next().unwrap().parse().unwrap();
        let c_word: i64 = words.next().unwrap().parse().unwrap();
        assert_eq!(c_hybrid, c_word, "the C rule is the same for HYBRID and WORD_CJK");
        let ours = guaranteed_anchor(&pattern).map_or(-1, |b| b as i64);
        if ours != c_hybrid {
            differ.push((hex.to_string(), ours, c_hybrid));
        }
        lines += 1;
    }
    assert!(lines > 600_000);
    assert!(differ.is_empty(), "{} of {lines} patterns differ, first: {:?}", differ.len(), &differ[..differ.len().min(8)]);
}

/// The cost of attach-time validation (`Segment::open`, `Tail::open`, `Generation::build`) over the packed parts
/// of a directory named by `NEON_INDEX_PARTS_DIR` (`*.onx`, and `../tail.onixtail` when it exists): first on
/// bytes held in memory (as a sealed memfd hands them), one part at a time, then on the files mapped from their
/// descriptors as the wire maps them; then lookups of cues taken from old, middle and new parts. Prints every
/// number. Skipped when the variable is not set.
#[test]
#[ignore = "needs NEON_INDEX_PARTS_DIR, a directory of packed parts"]
fn attach_time_validation_cost() {
    let Ok(dir) = std::env::var("NEON_INDEX_PARTS_DIR") else { return };
    let mut names: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "onx")).collect();
    names.sort();
    let load = || std::fs::read_to_string("/proc/loadavg").unwrap_or_default().trim().to_string();
    let summary = |label: &str, times: &[Duration], bytes: u64| {
        let mut sorted = times.to_vec();
        sorted.sort();
        let sum: Duration = times.iter().sum();
        eprintln!("{label}: {} parts, {:.1} MiB; Segment::open p50 {:?} max {:?} sum {:?} ({:.2} GB/s); loadavg {}",
            times.len(), bytes as f64 / 1048576.0, sorted[sorted.len() / 2], sorted[sorted.len() - 1], sum,
            bytes as f64 / sum.as_secs_f64() / 1e9, load());
    };
    let (mut times, mut bytes) = (Vec::new(), 0u64);
    for path in &names {
        let owned = std::fs::read(path).unwrap();
        bytes += owned.len() as u64;
        let mapping = Arc::new(Mapping::from_vec(owned));
        let clock = std::time::Instant::now();
        let segment = Segment::open(mapping).unwrap();
        times.push(clock.elapsed());
        drop(segment);
    }
    summary("bytes in memory", &times, bytes);
    let open = |path: &std::path::Path| {
        let file = std::fs::File::open(path).unwrap();
        let len = file.metadata().unwrap().len() as usize;
        let mapping = Mapping::map_file(&file, len).unwrap();
        drop(file);
        Arc::new(mapping)
    };
    let (mut times, mut entries) = (Vec::new(), Vec::new());
    for path in &names {
        let mapping = open(path);
        let clock = std::time::Instant::now();
        let segment = Segment::open(mapping).unwrap();
        times.push(clock.elapsed());
        let h = segment.header().clone();
        entries.push(GenerationEntry { scope: h.scope, base: h.base, file: OpenedFile::Segment(Arc::new(segment)) });
    }
    summary("mapped files (page cache or disk)", &times, bytes);
    let tail_path = std::path::Path::new(&dir).join("../tail.onixtail");
    if tail_path.exists() {
        let mapping = open(&tail_path);
        let clock = std::time::Instant::now();
        let file = OpenedFile::open(FileKind::Tail, mapping).unwrap();
        eprintln!("Tail::open of {} bytes: {:?}", file.file_bytes(), clock.elapsed());
        let h = file.tail_header().unwrap().clone();
        entries.push(GenerationEntry { scope: h.scope, base: h.base, file });
    }
    let clock = std::time::Instant::now();
    let cache = PageCache::new(PageCache::DEFAULT_PAGES);
    let generation = Arc::new(Generation::build(entries, cache.clone()).unwrap());
    eprintln!("Generation::build: {:?}; mapped {:.1} MiB", clock.elapsed(), generation.mapped_bytes() as f64 / 1048576.0);
    let scopes = generation.scopes();
    let mut r = Reader::new(generation);
    let mut rng = Rng(0x5EED);
    let mut cue_log = std::env::var("NEON_INDEX_CUES_OUT").ok().map(|p| std::fs::File::create(p).unwrap());
    for which in [0usize, names.len() / 2, names.len() - 2] {
        let (_, text) = neon_decode::index::writer::derive_dense_pair(&std::fs::read(&names[which]).unwrap()).unwrap();
        let cues: Vec<Vec<u8>> = (0..40).filter_map(|_| {
            let at = rng.below(text.len() - 64);
            let cue = &text[at..at + 16];
            (!cue.contains(&0xFF)).then(|| cue.to_vec())
        }).collect();
        drop(text);
        for warm in [false, true] {
            if !warm {
                cache.close_pages();
            }
            let mut times = Vec::new();
            let mut totals = LookupStats::default();
            let mut out = Vec::new();
            for cue in &cues {
                let clock = std::time::Instant::now();
                let stats = r.anchor_hits(&scopes, cue, 256, &mut out).unwrap();
                let took = clock.elapsed();
                times.push(took);
                assert!(!out.is_empty());
                if let (true, Some(log)) = (warm, cue_log.as_mut()) {
                    use std::io::Write;
                    let hex: String = cue.iter().map(|b| format!("{b:02x}")).collect();
                    writeln!(log, "{hex} {} {} {} {} {}", out.len(), stats.page_opens, stats.probes, stats.segments_probed,
                        took.as_micros()).unwrap();
                }
                totals.page_opens += stats.page_opens;
                totals.probes += stats.probes;
                totals.segments_probed += stats.segments_probed;
                totals.hits_examined += stats.hits_examined;
            }
            times.sort();
            eprintln!("cues of part {} ({}): {} lookups, max_hits 256: p50 {:?} p95 {:?} max {:?}; per lookup {:.1} \
                page opens, {:.1} probes, {:.1} segments, {:.1} hits; loadavg {}", which + 1,
                if warm { "warm cache" } else { "cache closed before the first" }, times.len(), times[times.len() / 2],
                times[times.len() * 95 / 100], times[times.len() - 1], f64::from(totals.page_opens) / times.len() as f64,
                f64::from(totals.probes) / times.len() as f64, f64::from(totals.segments_probed) / times.len() as f64,
                f64::from(totals.hits_examined) / times.len() as f64, load());
        }
    }
}

// SPDX-License-Identifier: Apache-2.0
//! The 1,000,000-turn benchmark of the exact index and its exact-memory mode: a deterministic corpus of one scope, the vault
//! as the layout page keeps it (packed ONIX0001 parts of at most 64 MiB span, HYBRID K=3 D=32 B=64,
//! FENCE | BLKMAX | TAG8 | PACKED_TEXT, and one ONIXTAIL of at most 4 MiB holding the newest turns), and a
//! manifest with every file's SHA-256, the counts, the compression ratios and the planted cues' ground truth.
//!
//! Commands:
//!   build  --out DIR --turns N [--seed S] [--codec lz4|zstd|both] [--span BYTES] [--tail-bytes BYTES] [--check]
//!   verify --dir DIR        every file against the manifest's SHA-256, every part through Section 9's checks
//!   stats  --turns N [--seed S]   the corpus's mix, lengths and compression ratios over 16 KiB pages
//!   derive --part FILE --segment OUT --text OUT   form A to the dense pair (form B)
//!   derive-dense --dir DIR [--codec lz4]   every part of the codec to its dense pair, in DIR/dense/ with
//!          DIR/dense/manifest.json (the form B arm of `run --codecs dense`)
//!   lookup --dir DIR [--codec lz4|zstd] [--max-hits N] [--deep]   the reader against the cues' ground truth
//!   run    --dir DIR --out FILE [--append] [--tokenizer tokenizer.json] [--codecs lz4,zstd]
//!          [--caches cold1024,cold4096,warm4096,warm1024] [--max-hits 256,...] [--repeats N] [--per-class N] [--rare N]
//!          [--miss N] [--first N] [--common N] [--classes rare,rare_first,overwrite,normal,normal_first,common,common_first,miss,fresh]
//!          [--follow 32] [--backing memfd|file] [--tokens-out FILE] [--profile-label NAME] [--label NAME]
//!          [--reader-version TEXT] [--no-retouch] [--tail-index off|attach|off,attach]
//!          the latency measurement (see measure.rs; codec `dense` is the form B arm; two tail-index modes run
//!          every case in both, alternated by case, and compare every token's answer); the real tokenizer needs
//!          the feature `lean`
//! The zstd codec needs the feature `index-zstd`.
#[path = "bench_csm8_1m/corpus.rs"]
mod corpus;
#[path = "bench_csm8_1m/measure.rs"]
mod measure;

use corpus::{Corpus, CueCounter, CONTINUATION_BYTES};
use neon_decode::index::format::{
    SegmentHeader, CODEC_LZ4, CODEC_ZSTD, MAX_SPAN, PAGE_SIZE, SEG_BLKMAX, SEG_FENCE, SEG_PACKED_TEXT, SEG_TAG8,
};
use neon_decode::index::writer::{check_packed_part, derive_dense_pair, write_tail, SegmentOptions, SegmentWriter};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Instant;

const SCOPE: u64 = 1;
const DEFAULT_SEED: u64 = 0x4E45_4F4E_2026_1224;
const TAIL_LIMIT: u64 = 4 << 20;

fn fail(message: String) -> ! {
    eprintln!("bench_csm8_1m: {message}");
    std::process::exit(2);
}

/// `--name value` pairs and bare `--flag`s.
struct Args(Vec<String>);

impl Args {
    fn value(&self, name: &str) -> Option<&str> {
        self.0.iter().position(|a| a == name).and_then(|i| self.0.get(i + 1)).map(String::as_str)
    }
    fn number(&self, name: &str, default: u64) -> u64 {
        self.value(name).map_or(default, |v| {
            let v = v.replace('_', "");
            let parsed = v.strip_prefix("0x").map_or_else(|| v.parse(), |hex| u64::from_str_radix(hex, 16));
            parsed.unwrap_or_else(|_| fail(format!("{name} {v} is not a number")))
        })
    }
    fn path(&self, name: &str) -> PathBuf {
        PathBuf::from(self.value(name).unwrap_or_else(|| fail(format!("{name} is required"))))
    }
    fn flag(&self, name: &str) -> bool { self.0.iter().any(|a| a == name) }
}

fn codec_name(codec: u32) -> &'static str {
    if codec == CODEC_LZ4 { "lz4" } else { "zstd" }
}

fn hex16(x: u64) -> String { format!("{x:016x}") }

fn hex_bytes(bytes: &[u8]) -> String { bytes.iter().map(|b| format!("{b:02x}")).collect() }

/// The largest resident set of this process so far, from /proc (KiB), when the system gives it.
fn peak_rss_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

fn write_file(path: &Path, bytes: &[u8]) {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).unwrap_or_else(|e| fail(format!("{}: {e}", tmp.display())));
    std::fs::rename(&tmp, path).unwrap_or_else(|e| fail(format!("{}: {e}", path.display())));
}

/// The opened and stored bytes of the live pages of a set of parts, per codec.
#[derive(Default, Clone, Copy)]
struct Ratio {
    opened: u64,
    stored: u64,
    raw_pages: u64,
    live_pages: u64,
}

impl Ratio {
    fn json(&self) -> Value {
        json!({"opened_bytes": self.opened, "stored_bytes": self.stored, "live_pages": self.live_pages,
               "raw_pages": self.raw_pages,
               "ratio": if self.stored == 0 { 0.0 } else { round3(self.opened as f64 / self.stored as f64) }})
    }
}

fn round3(x: f64) -> f64 { (x * 1000.0).round() / 1000.0 }

struct VaultBuilder {
    out: PathBuf,
    codecs: Vec<u32>,
    options: SegmentOptions,
    max_span: u32,
    check: bool,
    part: Option<SegmentWriter>,
    next_base: u64,
    next_file_id: u64,
    files: Vec<Value>,
    /// Global offset of every turn's first byte, by turn index.
    turn_starts: Vec<u64>,
    /// The file that holds every turn, by turn index: a part number (1..) or 0 for the tail.
    turn_file: Vec<u32>,
    ratios: Vec<Ratio>,
    totals: Value,
    started: Instant,
    build_seconds_parts: f64,
}

impl VaultBuilder {
    fn place(&mut self, index: u64, bytes: &[u8]) {
        if self.part.as_ref().is_some_and(|p| !p.fits(bytes.len())) {
            self.seal_part();
        }
        if self.part.is_none() {
            let options = SegmentOptions { file_id: self.next_file_id, ..self.options.clone() };
            self.part = Some(SegmentWriter::new(SCOPE, self.next_base, self.max_span, options)
                .unwrap_or_else(|e| fail(format!("part at {}: {e}", self.next_base))));
        }
        let part = self.part.as_mut().unwrap();
        let rel = part.push_turn(index + 1, bytes).unwrap_or_else(|e| fail(format!("turn {}: {e}", index + 1)));
        self.turn_starts[index as usize] = self.next_base + u64::from(rel);
        self.turn_file[index as usize] = self.next_file_id as u32;
    }

    fn seal_part(&mut self) {
        let Some(mut part) = self.part.take() else { return };
        let started = Instant::now();
        part.close_span_at_used();
        let (base, span) = (self.next_base, part.span());
        let built = part.build().unwrap_or_else(|e| fail(format!("part {}: {e}", self.next_file_id)));
        let build_seconds = started.elapsed().as_secs_f64();
        let header = built.header().clone();
        for (c, &codec) in self.codecs.iter().enumerate() {
            let pack_started = Instant::now();
            let packed = built.packed_part(codec).unwrap_or_else(|e| fail(format!("part {}: {e}", header.file_id)));
            let pack_seconds = pack_started.elapsed().as_secs_f64();
            let name = format!("{}/part-{:04}.onx", codec_name(codec), header.file_id);
            write_file(&self.out.join(&name), &packed.file);
            let sha256 = neon_decode::sha256(&packed.file);
            if self.check {
                let (summary, dense) = check_packed_part(&packed.file)
                    .unwrap_or_else(|e| fail(format!("{name} fails its own check: {e}")));
                assert_eq!((summary, dense.n_anchors), (packed.summary, header.n_anchors));
            }
            let s = packed.summary;
            let ratio = &mut self.ratios[c];
            ratio.opened += u64::from(s.live_pages) * PAGE_SIZE as u64;
            ratio.stored += s.payload_bytes;
            ratio.raw_pages += u64::from(s.raw_pages);
            ratio.live_pages += u64::from(s.live_pages);
            self.files.push(json!({
                "path": name, "kind": "segment", "form": "packed", "codec": codec_name(codec), "text_codec": codec,
                "scope": hex16(SCOPE), "base": hex16(base), "span": span, "bytes": s.file_bytes, "sha256": sha256,
                "file_id": header.file_id, "generation": header.generation,
                "turns": header.n_turns, "min_turn_id": header.min_turn_id, "max_turn_id": header.max_turn_id,
                "text_bytes": header.text_bytes, "anchors": header.n_anchors, "pages": header.n_pages,
                "live_pages": s.live_pages, "raw_pages": s.raw_pages, "holes": s.hole_pages,
                "payload_bytes": s.payload_bytes,
                "index_bytes": header.layout().v21_file_bytes,
                "build_seconds": round3(build_seconds), "pack_seconds": round3(pack_seconds),
            }));
        }
        drop(built);
        let seconds = started.elapsed().as_secs_f64();
        self.build_seconds_parts += seconds;
        let last: Vec<String> = self.files.iter().rev().take(self.codecs.len()).rev()
            .map(|f| format!("{} {:.3}x", f["codec"].as_str().unwrap(),
                             (f["live_pages"].as_u64().unwrap() * PAGE_SIZE as u64) as f64
                                 / f["payload_bytes"].as_u64().unwrap().max(1) as f64))
            .collect();
        println!("part {:4}: base {:#014x} span {:>9} turns {:>6} ids {}..{} text {:.1} MiB anchors {:>9} \
                  sort+assemble {:.2} s, written {:.2} s [{}] elapsed {:.0} s rss {} MiB",
                 header.file_id, base, span, header.n_turns, header.min_turn_id, header.max_turn_id,
                 header.text_bytes as f64 / 1048576.0, header.n_anchors, build_seconds, seconds,
                 last.join(", "), self.started.elapsed().as_secs_f64(), peak_rss_kib().unwrap_or(0) / 1024);
        self.next_base = base + u64::from(span);
        self.next_file_id += 1;
    }
}

fn parse_codecs(args: &Args) -> Vec<u32> {
    let codecs = match args.value("--codec").unwrap_or("both") {
        "lz4" => vec![CODEC_LZ4],
        "zstd" => vec![CODEC_ZSTD],
        "both" => vec![CODEC_LZ4, CODEC_ZSTD],
        other => fail(format!("--codec {other}: lz4, zstd or both")),
    };
    if codecs.contains(&CODEC_ZSTD) && !cfg!(all(feature = "index-zstd", target_os = "linux")) {
        fail("the zstd codec needs the feature index-zstd".into());
    }
    codecs
}

fn build(args: &Args) {
    let out = args.path("--out");
    let n_turns = args.number("--turns", 1_000_000);
    let seed = args.number("--seed", DEFAULT_SEED);
    let max_span = args.number("--span", u64::from(MAX_SPAN));
    let tail_limit = args.number("--tail-bytes", TAIL_LIMIT);
    let codecs = parse_codecs(args);
    if max_span > u64::from(MAX_SPAN) || max_span % PAGE_SIZE as u64 != 0 || max_span == 0 {
        fail(format!("--span {max_span}: a multiple of 16384 up to {MAX_SPAN}"));
    }
    for &codec in &codecs {
        std::fs::create_dir_all(out.join(codec_name(codec))).unwrap_or_else(|e| fail(format!("{}: {e}", out.display())));
    }
    let options = SegmentOptions {
        flags: SEG_FENCE | SEG_BLKMAX | SEG_TAG8 | SEG_PACKED_TEXT,
        text_codec: codecs[0],
        ..SegmentOptions::default()
    };
    let started = Instant::now();
    let mut corpus = Corpus::new(seed, n_turns);
    let mut counter = CueCounter::new(corpus.cues.clone());
    let mut builder = VaultBuilder {
        out: out.clone(), codecs: codecs.clone(), options: options.clone(), max_span: max_span as u32,
        check: args.flag("--check"), part: None, next_base: 0, next_file_id: 1, files: Vec::new(),
        turn_starts: vec![0; n_turns as usize], turn_file: vec![0; n_turns as usize],
        ratios: vec![Ratio::default(); codecs.len()], totals: Value::Null, started, build_seconds_parts: 0.0,
    };
    println!("build: {n_turns} turns, seed {seed:#x}, codecs {:?}, span {max_span}, tail {tail_limit}, out {}",
             codecs.iter().map(|&c| codec_name(c)).collect::<Vec<_>>(), out.display());

    // The newest turns whose records fit `tail_limit` stay in the tail; every older turn goes to a part.
    let mut tail: VecDeque<(u64, Vec<u8>)> = VecDeque::new();
    let mut tail_stream = 0u64;
    let (mut text_bytes, mut generate_seconds) = (0u64, 0.0f64);
    loop {
        let generated = Instant::now();
        let Some((index, bytes)) = corpus.next_turn() else { break };
        counter.scan(index, &bytes);
        generate_seconds += generated.elapsed().as_secs_f64();
        text_bytes += bytes.len() as u64;
        tail_stream += bytes.len() as u64 + 1;
        tail.push_back((index, bytes));
        while tail_stream > tail_limit {
            let (old_index, old_bytes) = tail.pop_front().unwrap();
            tail_stream -= old_bytes.len() as u64 + 1;
            builder.place(old_index, &old_bytes);
        }
    }
    builder.seal_part();

    let tail_base = builder.next_base;
    let mut tail_rel = 0u64;
    for (index, bytes) in &tail {
        builder.turn_starts[*index as usize] = tail_base + tail_rel;
        builder.turn_file[*index as usize] = 0;
        tail_rel += bytes.len() as u64 + 1;
    }
    let tail_turns: Vec<(u64, &[u8])> = tail.iter().map(|(i, b)| (i + 1, b.as_slice())).collect();
    let mut tail_entry = Value::Null;
    if !tail_turns.is_empty() {
        let file = write_tail(SCOPE, tail_base, &tail_turns).unwrap_or_else(|e| fail(format!("tail: {e}")));
        write_file(&out.join("tail.onixtail"), &file);
        tail_entry = json!({
            "path": "tail.onixtail", "kind": "tail", "scope": hex16(SCOPE), "base": hex16(tail_base),
            "bytes": file.len(), "sha256": neon_decode::sha256(&file), "turns": tail_turns.len(),
            "min_turn_id": tail_turns[0].0, "max_turn_id": tail_turns[tail_turns.len() - 1].0,
            "stream_bytes": tail_stream, "text_bytes": tail_stream - tail_turns.len() as u64,
        });
        builder.files.push(tail_entry.clone());
        println!("tail: base {tail_base:#x} turns {} stream {tail_stream} bytes", tail_turns.len());
    }

    let part_files = |codec: &str| -> Vec<&Value> {
        builder.files.iter().filter(|f| f["codec"].as_str() == Some(codec)).collect()
    };
    let mut per_codec = serde_json::Map::new();
    for (c, &codec) in codecs.iter().enumerate() {
        let parts = part_files(codec_name(codec));
        let bytes: u64 = parts.iter().map(|f| f["bytes"].as_u64().unwrap()).sum();
        let index_bytes: u64 = parts.iter().map(|f| f["index_bytes"].as_u64().unwrap()).sum();
        let part_text: u64 = parts.iter().map(|f| f["text_bytes"].as_u64().unwrap()).sum();
        per_codec.insert(codec_name(codec).into(), json!({
            "parts": parts.len(), "part_bytes": bytes, "index_bytes": index_bytes,
            "part_text_bytes": part_text,
            "bytes_per_text_byte": round3(bytes as f64 / part_text.max(1) as f64),
            "compression_over_16k_pages": builder.ratios[c].json(),
        }));
    }
    let first_parts = part_files(codec_name(codecs[0]));
    let anchors: u64 = first_parts.iter().map(|f| f["anchors"].as_u64().unwrap()).sum();
    let part_text: u64 = first_parts.iter().map(|f| f["text_bytes"].as_u64().unwrap()).sum();
    let pages: u64 = first_parts.iter().map(|f| f["pages"].as_u64().unwrap()).sum();
    let holes: u64 = first_parts.iter().map(|f| f["holes"].as_u64().unwrap()).sum();

    let cues: Vec<Value> = counter.cues.iter().zip(&counter.truth).map(|(cue, truth)| {
        let place = |at: Option<&corpus::Occurrence>| at.map_or(Value::Null, |o| {
            let file = builder.turn_file[o.turn_index as usize];
            json!({"turn_id": o.turn_index + 1, "off": o.off,
                   "global_off": builder.turn_starts[o.turn_index as usize] + u64::from(o.off),
                   "in": if file == 0 { "tail".to_string() } else { format!("part-{file:04}") },
                   "context_hex": hex_bytes(&o.context), "continuation_hex": hex_bytes(&o.continuation)})
        });
        json!({
            "cue": String::from_utf8_lossy(&cue.bytes), "cue_hex": hex_bytes(&cue.bytes), "class": cue.class,
            "kind": cue.kind, "count": truth.count, "newest": place(truth.newest.as_ref()),
            "newest_with_a_byte_after": place(truth.newest_continued.as_ref()),
            "samples": truth.samples.iter().map(|o| place(Some(o))).collect::<Vec<_>>(),
            "versions": cue.versions,
        })
    }).collect();

    builder.totals = json!({
        "turns": n_turns, "text_bytes": text_bytes, "part_text_bytes": part_text,
        "tail_text_bytes": tail_entry.get("text_bytes").cloned().unwrap_or(json!(0)),
        "mean_turn_bytes": round3(text_bytes as f64 / n_turns.max(1) as f64),
        "anchors": anchors, "anchors_per_part_text_byte": round3(anchors as f64 / part_text.max(1) as f64),
        "pages": pages, "interior_holes": holes, "parts": first_parts.len(),
    });
    let manifest = json!({
        "about": "bench_csm8_1m vault: packed ONIX0001 parts (form A, one directory a codec) and one ONIXTAIL",
        "seed": format!("{seed:#x}"), "scope": hex16(SCOPE),
        "settings": {"anchor_rule": "HYBRID", "stride": options.stride, "key_depth": options.key_depth,
                     "block": options.block, "flags": "FENCE|BLKMAX|TAG8|PACKED_TEXT", "max_span": max_span,
                     "tail_limit": tail_limit, "zstd_level": neon_decode::index::writer::ZSTD_LEVEL},
        "totals": builder.totals, "codecs": per_codec,
        "seconds": {"total": round3(started.elapsed().as_secs_f64()), "generate_and_count": round3(generate_seconds),
                    "parts": round3(builder.build_seconds_parts)},
        "peak_rss_kib": peak_rss_kib(),
        "continuation_bytes": CONTINUATION_BYTES, "context_bytes": corpus::CONTEXT_BYTES,
        "files": builder.files, "cues": cues,
    });
    write_file(&out.join("manifest.json"), &serde_json::to_vec_pretty(&manifest).unwrap());
    println!("done: {} parts, {text_bytes} text bytes, {:.1} s, peak rss {} MiB; manifest {}",
             first_parts.len(), started.elapsed().as_secs_f64(), peak_rss_kib().unwrap_or(0) / 1024,
             out.join("manifest.json").display());
}

fn verify(args: &Args) {
    let dir = args.path("--dir");
    let manifest: Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json"))
        .unwrap_or_else(|e| fail(format!("manifest: {e}")))).unwrap_or_else(|e| fail(format!("manifest: {e}")));
    let started = Instant::now();
    let mut failures = 0;
    let mut next_base: std::collections::BTreeMap<String, u64> = Default::default();
    for file in manifest["files"].as_array().unwrap() {
        let name = file["path"].as_str().unwrap();
        let bytes = std::fs::read(dir.join(name)).unwrap_or_else(|e| fail(format!("{name}: {e}")));
        let mut problems = Vec::new();
        if neon_decode::sha256(&bytes) != file["sha256"].as_str().unwrap() {
            problems.push("SHA-256 differs from the manifest".to_string());
        }
        let base = u64::from_str_radix(file["base"].as_str().unwrap(), 16).unwrap();
        if file["kind"] == "segment" {
            let codec = file["codec"].as_str().unwrap().to_string();
            let expected_base = next_base.get(&codec).copied().unwrap_or(0);
            match check_packed_part(&bytes) {
                Ok((summary, dense)) => {
                    let header = SegmentHeader::parse(&bytes).unwrap();
                    if header.base != base || header.base != expected_base {
                        problems.push(format!("base {:#x}, the parts before end at {expected_base:#x}", header.base));
                    }
                    if u64::from(dense.n_anchors) != file["anchors"].as_u64().unwrap()
                        || u64::from(summary.raw_pages) != file["raw_pages"].as_u64().unwrap() {
                        problems.push("counts differ from the manifest".into());
                    }
                    next_base.insert(codec, header.base + u64::from(header.span));
                }
                Err(e) => problems.push(format!("Section 9 or v2.1 check: {e}")),
            }
        } else {
            match neon_decode::index::format::TailHeader::parse(&bytes) {
                Ok(header) => {
                    if next_base.values().any(|&end| end != header.base) || header.base != base {
                        problems.push(format!("tail base {:#x} is not the end of the parts", header.base));
                    }
                    if header.file_bytes() != bytes.len() as u64 {
                        problems.push("tail length".into());
                    }
                }
                Err(e) => problems.push(e),
            }
        }
        if problems.is_empty() {
            println!("ok   {name}");
        } else {
            failures += 1;
            println!("FAIL {name}: {}", problems.join("; "));
        }
    }
    println!("verify: {} files, {failures} failed, {:.1} s", manifest["files"].as_array().unwrap().len(),
             started.elapsed().as_secs_f64());
    if failures > 0 {
        std::process::exit(1);
    }
}

/// The corpus laid into parts as `build` lays it (no tail), each live 16 KiB page packed alone with every
/// codec this build writes; and the mix of lengths.
fn stats(args: &Args) {
    let n_turns = args.number("--turns", 20_000);
    let seed = args.number("--seed", DEFAULT_SEED);
    let mut codecs = vec![CODEC_LZ4];
    if cfg!(all(feature = "index-zstd", target_os = "linux")) {
        codecs.push(CODEC_ZSTD);
    }
    let mut corpus = Corpus::new(seed, n_turns);
    if let Some(kind) = args.value("--kind") {
        let found = corpus::KINDS.iter().find(|(k, _)| format!("{k:?}").eq_ignore_ascii_case(kind));
        corpus.only_kind = Some(found.unwrap_or_else(|| fail(format!("--kind {kind}"))).0);
    }
    let mut ratios = vec![Ratio::default(); codecs.len()];
    let mut lengths = Vec::new();
    let mut part: Option<SegmentWriter> = None;
    let mut base = 0u64;
    let seal = |part: SegmentWriter, base: &mut u64, ratios: &mut Vec<Ratio>| {
        let mut part = part;
        part.close_span_at_used();
        *base += u64::from(part.span());
        let built = part.build().unwrap();
        for (c, &codec) in codecs.iter().enumerate() {
            let s = built.packed_part(codec).unwrap().summary;
            ratios[c].opened += u64::from(s.live_pages) * PAGE_SIZE as u64;
            ratios[c].stored += s.payload_bytes;
            ratios[c].raw_pages += u64::from(s.raw_pages);
            ratios[c].live_pages += u64::from(s.live_pages);
        }
    };
    while let Some((index, bytes)) = corpus.next_turn() {
        lengths.push(bytes.len() as u64);
        if part.as_ref().is_some_and(|p| !p.fits(bytes.len())) {
            seal(part.take().unwrap(), &mut base, &mut ratios);
        }
        let writer = part.get_or_insert_with(|| SegmentWriter::new(SCOPE, base, MAX_SPAN, SegmentOptions::default()).unwrap());
        writer.push_turn(index + 1, &bytes).unwrap();
    }
    if let Some(p) = part.take() {
        seal(p, &mut base, &mut ratios);
    }
    lengths.sort_unstable();
    let total: u64 = lengths.iter().sum();
    let at = |q: usize| lengths.get((lengths.len() * q / 100).min(lengths.len().saturating_sub(1))).copied().unwrap_or(0);
    let mut out = json!({"turns": n_turns, "seed": format!("{seed:#x}"), "text_bytes": total,
                         "mean_turn_bytes": round3(total as f64 / n_turns.max(1) as f64),
                         "turn_bytes_p1_p50_p99_max": [at(1), at(50), at(99), lengths.last().copied().unwrap_or(0)]});
    for (c, &codec) in codecs.iter().enumerate() {
        out[codec_name(codec)] = ratios[c].json();
    }
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
}

fn derive(args: &Args) {
    let part = std::fs::read(args.path("--part")).unwrap_or_else(|e| fail(format!("--part: {e}")));
    let (segment, text) = derive_dense_pair(&part).unwrap_or_else(|e| fail(format!("derive: {e}")));
    write_file(&args.path("--segment"), &segment);
    write_file(&args.path("--text"), &text);
    println!("derived: segment {} bytes {}, text {} bytes {}", segment.len(), neon_decode::sha256(&segment),
             text.len(), neon_decode::sha256(&text));
}

/// Derives the dense pair (form B) of every part of one codec into `DIR/dense/`, one part at a time, and writes
/// `DIR/dense/manifest.json` (each file's kind, path, bytes, SHA-256, base and the part it came from).
fn derive_dense(args: &Args) {
    let dir = args.path("--dir");
    let codec = args.value("--codec").unwrap_or("lz4");
    let manifest_bytes = std::fs::read(dir.join("manifest.json")).unwrap_or_else(|e| fail(format!("manifest: {e}")));
    let manifest: Value = serde_json::from_slice(&manifest_bytes).unwrap_or_else(|e| fail(format!("manifest: {e}")));
    let out = dir.join("dense");
    std::fs::create_dir_all(&out).unwrap_or_else(|e| fail(format!("{}: {e}", out.display())));
    let started = Instant::now();
    let mut files = Vec::new();
    let (mut segment_bytes, mut text_bytes) = (0u64, 0u64);
    for file in manifest["files"].as_array().unwrap() {
        if file["kind"] == "tail" || file["codec"].as_str() != Some(codec) {
            continue;
        }
        let name = file["path"].as_str().unwrap();
        let stem = Path::new(name).file_stem().unwrap().to_string_lossy().into_owned();
        let part = std::fs::read(dir.join(name)).unwrap_or_else(|e| fail(format!("{name}: {e}")));
        let (segment, text) = derive_dense_pair(&part).unwrap_or_else(|e| fail(format!("{name}: derive: {e}")));
        drop(part);
        for (kind, ext, bytes) in [("segment", "seg", &segment), ("text", "txt", &text)] {
            let path = format!("dense/{stem}.{ext}");
            write_file(&dir.join(&path), bytes);
            files.push(json!({"kind": kind, "codec": "dense", "path": path, "bytes": bytes.len(),
                              "sha256": neon_decode::sha256(bytes), "base": file["base"], "from": name,
                              "from_sha256": file["sha256"]}));
        }
        segment_bytes += segment.len() as u64;
        text_bytes += text.len() as u64;
    }
    let dense_manifest = json!({
        "about": "the dense pairs (form B) derived from the packed parts of one codec by derive_dense_pair",
        "from_codec": codec, "source_manifest_sha256": neon_decode::sha256(&manifest_bytes),
        "segment_bytes": segment_bytes, "text_bytes": text_bytes, "files": files,
    });
    write_file(&out.join("manifest.json"), &serde_json::to_vec_pretty(&dense_manifest).unwrap());
    println!("derive-dense: {} parts, segments {segment_bytes} bytes, texts {text_bytes} bytes, {:.1} s",
             files.len() / 2, started.elapsed().as_secs_f64());
}

/// Opens the vault's files of one codec and its tail in the package's reader and asks it for every planted
/// cue: the newest hit, the count (when it is at most `--max-hits`) and the continuation must be the
/// manifest's ground truth. `--deep` also runs the reader's `Segment::verify_deep` on every part.
fn lookup(args: &Args) {
    use neon_decode::index::{ExactText, FileKind, Generation, GenerationEntry, Mapping, OpenedFile, PageCache, Reader};
    use std::sync::Arc;
    let dir = args.path("--dir");
    let codec = args.value("--codec").unwrap_or("lz4");
    let max_hits = args.number("--max-hits", 64) as usize;
    let manifest: Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json"))
        .unwrap_or_else(|e| fail(format!("manifest: {e}")))).unwrap_or_else(|e| fail(format!("manifest: {e}")));
    let started = Instant::now();
    let mut entries = Vec::new();
    for file in manifest["files"].as_array().unwrap() {
        let kind = if file["kind"] == "tail" { FileKind::Tail } else { FileKind::Segment };
        if kind == FileKind::Segment && file["codec"].as_str() != Some(codec) {
            continue;
        }
        let name = file["path"].as_str().unwrap();
        let handle = std::fs::File::open(dir.join(name)).unwrap_or_else(|e| fail(format!("{name}: {e}")));
        let map = Mapping::map_file(&handle, file["bytes"].as_u64().unwrap() as usize)
            .unwrap_or_else(|e| fail(format!("{name}: {e}")));
        let opened = OpenedFile::open(kind, Arc::new(map)).unwrap_or_else(|e| fail(format!("{name}: {e}")));
        if args.flag("--deep") {
            if let OpenedFile::Segment(segment) = &opened {
                segment.verify_deep(None).unwrap_or_else(|e| fail(format!("{name}: verify_deep: {e}")));
            }
        }
        let base = u64::from_str_radix(file["base"].as_str().unwrap(), 16).unwrap();
        entries.push(GenerationEntry { scope: SCOPE, base, file: opened });
    }
    let n_files = entries.len();
    let generation = Arc::new(Generation::build(entries, PageCache::new(PageCache::DEFAULT_PAGES))
        .unwrap_or_else(|e| fail(format!("generation: {e}"))));
    println!("lookup: {n_files} files of codec {codec} and the tail open in the reader{} ({:.1} s)",
             if args.flag("--deep") { ", every part through verify_deep" } else { "" }, started.elapsed().as_secs_f64());
    let mut reader = Reader::new(generation);
    let (mut hits, mut bytes) = (Vec::new(), Vec::new());
    let mut failures = 0;
    for cue in manifest["cues"].as_array().unwrap() {
        let cue_bytes: Vec<u8> = (0..cue["cue_hex"].as_str().unwrap().len() / 2)
            .map(|i| u8::from_str_radix(&cue["cue_hex"].as_str().unwrap()[2 * i..2 * i + 2], 16).unwrap()).collect();
        let count = cue["count"].as_u64().unwrap() as usize;
        let asked = Instant::now();
        let stats = reader.anchor_hits(&[SCOPE], &cue_bytes, max_hits, &mut hits)
            .unwrap_or_else(|e| fail(format!("{}: {e}", cue["cue"])));
        let micros = asked.elapsed().as_secs_f64() * 1e6;
        let mut problems = Vec::new();
        if hits.len() != count.min(max_hits) {
            problems.push(format!("{} hits, the truth gives {}", hits.len(), count.min(max_hits)));
        }
        if hits.windows(2).any(|w| w[0].newest_first_key() >= w[1].newest_first_key()) {
            problems.push("hits out of newest-first order".into());
        }
        if let (Some(first), Some(newest)) = (hits.first(), cue["newest"].as_object()) {
            let want = (newest["turn_id"].as_u64().unwrap(), newest["off"].as_u64().unwrap(), newest["global_off"].as_u64().unwrap());
            if (first.turn_id, u64::from(first.off), first.global_off) != want {
                problems.push(format!("newest ({}, {}, {}), the truth gives {want:?}", first.turn_id, first.off, first.global_off));
            }
            reader.turn_bytes(first, first.off + cue_bytes.len() as u32, CONTINUATION_BYTES as u32, &mut bytes)
                .unwrap_or_else(|e| fail(format!("turn_bytes: {e}")));
            if hex_bytes(&bytes) != newest["continuation_hex"].as_str().unwrap() {
                problems.push("continuation differs".into());
            }
        }
        let status = if problems.is_empty() { "ok  " } else { failures += 1; "FAIL" };
        println!("{status} {:6} {:>8} occurrences, {:>3} hits, {:>4} page opens, {:>9.1} us  {:?}{}", cue["class"].as_str().unwrap(),
                 count, hits.len(), stats.page_opens, micros, cue["cue"].as_str().unwrap().chars().take(40).collect::<String>(),
                 if problems.is_empty() { String::new() } else { format!(": {}", problems.join("; ")) });
    }
    println!("lookup: {} cues, {failures} failed, {:.1} s", manifest["cues"].as_array().unwrap().len(),
             started.elapsed().as_secs_f64());
    if failures > 0 {
        std::process::exit(1);
    }
}

fn main() {
    let mut argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.is_empty() {
        fail("usage: bench_csm8_1m build|verify|stats|derive|lookup|run ...".into());
    }
    let command = argv.remove(0);
    let args = Args(argv);
    match command.as_str() {
        "build" => build(&args),
        "verify" => verify(&args),
        "stats" => stats(&args),
        "derive" => derive(&args),
        "derive-dense" => derive_dense(&args),
        "lookup" => lookup(&args),
        "run" => measure::run(&args),
        other => fail(format!("unknown command {other}")),
    }
}

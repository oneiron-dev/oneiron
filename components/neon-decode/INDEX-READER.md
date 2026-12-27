# `src/index/`: the exact text index reader

This module reads the exact text index of a vault and answers one question fast: where were these bytes
last written? It gives the most recent occurrences of a byte string ("cue") in the granted scopes, newest
first, and the bytes of the turn around each occurrence. It reads files; it never writes them. The files are
built by `src/index/writer.rs` (with `writer/` and `lz4_compress.rs`), which also builds the test files and
the benchmark vault. This document covers reading.

## 1. What it reads, and the public API

| File | Form | What it holds |
|---|---|---|
| ONIX0001 v2.1 segment, flag bit 5 set ("form A") | one file | the index sections and the text, packed page by page in Section 9 (codec 0, 1 or 2; a page may be stored RAW) |
| ONIX0001 v2.1 segment, flag bit 5 clear ("form B") | two files | the index sections, plus a dense text file of exactly `n_pages * 16384` bytes |
| ONIXTAIL v1 | one file | the newest turns of a scope as a plain stream with a turn table, not indexed |

A segment holds: a 128-byte header; `page_tab` (16 bytes per page: page id, XXH64 of the page); `turn_tab`
(16 bytes per turn: start, length, turn id); `anchors[]` (4 bytes per anchor, sorted by key, then by offset
descending); and the optional `blkmax[]` (4 bytes per block), `fence[]` (12 bytes per block), `head4[]`,
`head8[]` and `tag8[]` (1 byte per anchor). Each section is aligned to 64 bytes with 0x00 padding. An anchor's
key is the text from the anchor up to the turn's 0xFF sentinel, cut to `key_depth` bytes (D). The anchor rule
(header) is WORD_CJK, STRIDE_K or HYBRID, with a stride K.

Public API (re-exported from `crate::index`):

| Item | What it is |
|---|---|
| `Mapping` | A read-only region. `map_file(&File, len)` maps exactly `len` bytes (`PROT_READ`, `MAP_SHARED`, then `MADV_RANDOM`) and refuses a `len` past the file's end; `len == 0` gives an empty region. `from_vec(Vec<u8>)`, `bytes()`, `len()`, `is_empty()`, `is_mapped()`. Drop unmaps. `Send + Sync`. |
| `Segment` | One validated segment file. `open(Arc<Mapping>)` is the attach-time validation (section 2). `header()`, `layout()`, `is_packed()`, `packed_text()`, `file_bytes()`, `mapping()`, `unique_id()`, `verify_deep(Option<&DenseText>)`. |
| `DenseText` | The text file of form B. `open(Arc<Mapping>)` (more than 0 bytes, whole pages), `page(k)` (16384 bytes; at or past the end a page of 0xFF), `n_pages()`, `file_bytes()`, `mapping()`. |
| `Tail` | One validated ONIXTAIL v1 file. `open(Arc<Mapping>)` (with its derived index when the stream holds at least `TAIL_INDEX_MIN_STREAM_BYTES`, 65,536), `open_with(Arc<Mapping>, Option<u64>)` (the floor; `None`: no derived index), `derived_bytes()`, `header()`, `stream()`, `file_bytes()`, `mapping()`. Section 6. |
| `TailIndexMode` | `Attach` (default) or `Off`: whether a reader answers tails through their derived indexes. |
| `PageCache`, `CacheStats` | The opened-page cache of a vault (section 4). `PageCache::new(pages)`, `DEFAULT_PAGES` (4096), `capacity_pages()`, `set_capacity_pages(pages)`, `close_pages()`, `stats()`. |
| `OpenedFile`, `FileKind` | One attached file, validated by its kind: `OpenedFile::open(FileKind::{Segment, Text, Tail}, Arc<Mapping>)`, `open_with(kind, map, tail_index_from: Option<u64>)`, `kind()`, `file_bytes()`, `segment_header()`, `tail_header()`. `FileKind::from_wire("segment" / "text" / "tail")`. |
| `GenerationEntry`, `Generation` | The set of files attached together. `Generation::build(Vec<GenerationEntry { scope, base, file }>, Arc<PageCache>)` checks the cross-file rules (section 2). `empty(cache)`, `entries()`, `scopes()`, `max_stride(scopes)`, `mapped_bytes()`, `derived_bytes()` (memory held by the tails' derived indexes), `cache()`. |
| `Reader` | The lookup over one `Arc<Generation>`. `Reader::new(generation)`, `generation()`, `set_tail_index(TailIndexMode)`. It implements `ExactText` and keeps its scratch buffers between lookups. |
| `ExactText` (trait) | `anchor_hits(scopes, cue, max_hits, &mut Vec<AnchorHit>) -> Result<LookupStats>`; `turn_bytes(&AnchorHit, from, len, &mut Vec<u8>) -> Result<LookupStats>`; `max_stride(scopes)`. |
| `AnchorHit` | `scope`, `turn_id`, `off` (in the turn), `turn_len`, `global_off` (`base + rel`), `source` (the file's position in `Generation::entries()`), `turn_rel_start`. |
| `IndexError` | `Invalid` (a file or set of files breaks a rule; wire code `invalid_input`), `UnsupportedCodec(c)` (`unsupported_codec`), `MinLen { cue_len, stride }`, `BadCue` (empty, or holds 0xFF), `Corrupt` (a page fails at read time). |
| `supported_codecs()` | The packed-text codecs this build reads: `[0, 1]`, or `[0, 1, 2]` (section 3). |
| `LookupStats` | The work of one call; every field below. Build it with `..LookupStats::default()`. |

`LookupStats`:

| Field | Counts |
|---|---|
| `hits_examined` | occurrences taken, turn-ending ones included (= the length of the answer) |
| `page_opens` | text pages opened: cache misses of packed pages, each one page unpacked and hash-checked |
| `page_hits` | text pages found in the cache |
| `probes` | prefix searches over a segment or a tail's derived index |
| `segments_probed` | segments whose plan was made |
| `tail_bytes_scanned` (u64) | bytes of tail streams scanned (0 for a tail answered through its derived index) |
| `tails_by_index` | tails answered through their derived index (their plans count in `plans_*`) |
| `range_opens_miss` | opens of prefix searches in segments that gave no occurrence |
| `range_opens_found` | opens of prefix searches in segments that gave at least one |
| `verify_opens_before_anchor` | opens to check a candidate of a shift d > 0 (the cue bytes before its anchor) |
| `verify_opens_past_depth` | opens to check a candidate whose key does not cover the whole cue |
| `bytes_opens` | opens of `turn_bytes` |
| `plans_one_probe` | segments planned with one probe of a guaranteed anchor |
| `plans_shifts` | segments planned with the K shifts {0, .., K-1} (or every unit start, WORD_CJK) |
| `plans_none` | segments given no probe: their index alone proves them empty |
| `plans_back_window` | segments planned with the shifts {-1, 0, .., K-2} |
| `segments_empty_without_pages` | segments and derived tail indexes whose probe ranges were all empty and that opened no page |
| `key_compares` | key compares against the text inside prefix searches |
| `candidates_checked` | candidates checked against the text |
| `pages_read_in_place` | reads of plain packed pages straight from the mapping |

Two sums always hold (every test lookup asserts them):
- `page_opens = range_opens_miss + range_opens_found + verify_opens_before_anchor + verify_opens_past_depth + bytes_opens`
- `segments_probed + tails_by_index = plans_one_probe + plans_shifts + plans_none + plans_back_window`

A derived tail index reads its text in place from the tail's mapped stream, as form B reads its dense text: it
opens no page and counts in neither `page_opens`, `page_hits` nor `pages_read_in_place`.

`Reader::set_tuning(ReaderTuning)` (hidden) switches the plan reductions of section 5 off one by one for tests
and benchmarks. Every setting gives the same hits in the same order.

## 2. Attach-time validation

`Segment::open` reads index bytes only. It opens no text page, and every check is linear in the file:
- the header (magic, version, sizes, flags, rule, stride, key depth, block, ranges);
- with bit 5, a `text_codec` this build does not read is `UnsupportedCodec(codec)`, before any other check;
- the exact file length (the v2.1 formula; with bit 5, plus Section 9: `A64(A64(16 + 16 n_pages) + payload_bytes)`);
- every padding byte between and after sections is 0x00 (also Section 9's padding and the payload's tail);
- `page_tab`: a hole has hash 0;
- Section 9: `codec_id == text_codec`, page size 16384, `packed_len` 1..=16384, `packed_off + packed_len <=
  payload_bytes` (checked in u64), a RAW page or codec 0 stores exactly 16384 bytes, reserved flag bits 0, the
  five rules of a hole (length 0, offset 0, flags 0, page id HOLE, hash 0), a live page `k` has page id `k`;
- `turn_tab`: starts and lengths in range, turn ids strictly increasing, `text_bytes`, `min_turn_id` and
  `max_turn_id` equal to the table's;
- every byte of every turn lies on a stored page (not a hole);
- `n_anchors <= text_bytes`;
- the XXH64 digest of the header fields and every section (items 1 to 13, and with bit 5 the Section 9 header,
  page table and payload);
- every anchor below the span, and `blkmax[b]` equal to the largest anchor of block `b` (one pass, which also
  builds the block-maximum levels the lookup seeds from).

Left to `Segment::verify_deep(text)`, which opens every page: each page's XXH64 (form B: hole pages read as
0xFF); no 0xFF inside a turn and only 0xFF outside the turns; `anchors[]` equal to the anchor rule over the
text and in key order; `fence[]`, `head4[]`, `head8[]` and `tag8[]` equal to the keys. Its buffers are wiped.

`DenseText::open`: more than 0 bytes and a whole number of 16384-byte pages.

`Tail::open`: the exact length of its header; 0x00 padding between the turn table and the stream; each turn
starts where the previous one's sentinel ends; turn ids strictly increasing; room for each turn's sentinel; no
0xFF inside a turn and 0xFF after each; the records end at `stream_bytes`; `min_turn_id` and `max_turn_id`
equal to the table's.

`Generation::build`, the rules across files:
- each file's header scope and base equal its entry's;
- no `(scope, base, kind)` twice;
- pairing: a segment with bit 5 has no text file; one without bit 5 and with `n_pages > 0` has a text file of
  exactly `n_pages * 16384` bytes; one with `n_pages == 0` has none; a text file without its segment is refused;
- no file of 0 bytes (also refused by `OpenedFile::open`);
- the segments of a scope do not overlap (they need not tile);
- at most one tail per scope; `tail.base % 16384 == 0`; every segment ends at or before the tail's base;
- `tail.min_turn_id > seg.max_turn_id` for every segment with turns;
- an empty list is a valid generation.

## 3. Codecs

| Codec | Page stored as | How it opens |
|---|---|---|
| 0, plain | 16384 bytes | read in place from the mapping (section 4) |
| 1, LZ4 | one LZ4 block | `lz4::decompress_block_exact`: pure Rust, no `unsafe`, every read and write bounds-checked, under the acceptance rule below |
| 2, zstd | what `ZSTD_decompress` takes: one zstd frame, or several concatenated, with skippable frames skipped (as the C reference reader takes it) | the system libzstd, with the feature `index-zstd`, on Linux only; exactly 16384 bytes |
| any, RAW flag | 16384 bytes | read in place, as codec 0 |

LZ4 acceptance rule. A block is accepted, and the page filled, exactly when:
1. it parses as sequences whose literals lie inside the block and inside the page;
2. every match has an offset of at least 1 and at most the bytes written so far, and ends inside the page;
3. the block ends exactly where the literals of a sequence end it (that sequence's match nibble is ignored). A
   block that ends after a match, or inside a length, an offset or the literals, is refused;
4. it writes exactly the page's 16384 bytes.

An empty output takes only the block `00` (pages are never empty).

Against `LZ4_decompress_safe` of liblz4 1.10.0, used at exact size as the C reference reader uses it, this rule
takes every block liblz4 takes, with the same bytes, with one exception that is narrower: a match of offset 0
is refused by name, because liblz4 then copies output bytes the block never defined. It is wider in one way:
liblz4's careful path also refuses a match that ends in the last 5 bytes of the page, and a sequence that
continues although its literals end within 12 bytes of the page's end or 8 bytes of the block's end. liblz4's
own shortcut path skips those checks, so liblz4 takes some such blocks. This rule never makes those checks.

A wider acceptance cannot give wrong text: the rule fixes every output byte, and the page's XXH64 is checked
after. The rule was checked against the system liblz4 1.10.0 on 1,249,239 structured random blocks, with outputs
of 0 to 16384 bytes (5,475 of 16384). The blocks came from liblz4's compressor, this package's compressor,
synthesized sequences (overlaps, long lengths, offsets 1 to 65535, the shortcut family, ends with 0 to 5 last
literals, offset 0) and mutations of them. Results:
- no block liblz4 takes was refused, except the 890 with offset 0;
- every block both take decoded to the same bytes;
- 161,831 blocks were taken only here.

The distinguishing vectors are pinned in the unit test `vectors_pinned_against_liblz4`. The package's own
compressor emits only blocks liblz4 takes: all 100,000 in the check.

On other systems the feature `index-zstd` compiles and changes nothing: `supported_codecs()` is `[0, 1]` and a
codec-2 segment is refused at attach with `UnsupportedCodec(2)` (wire code `unsupported_codec`). Without the
feature it is the same on Linux. Every opened page is checked against its XXH64 in `page_tab`; a page that does
not open or does not match is `Corrupt`.

## 4. The opened-page cache

- **What:** opened (unpacked and hash-checked) pages of packed segments, keyed by (segment unique id, page
  number). One cache per vault, shared by its generations; internally locked.
- **Capacity:** in pages, `DEFAULT_PAGES = 4096` (64 MiB); `new(0)` and `set_capacity_pages(0)` take 1.
- **Eviction:** least recently used, O(1) per lookup, insertion and eviction.
- **Wiped:** a page's buffer is zeroed when its last holder lets it go: on eviction, when its segment is
  dropped (a segment purges its pages from every cache that opened one, in its own Drop, before its mapping is
  unmapped), on `close_pages()`, and when the cache is dropped. Zeroing uses `explicit_bzero` on Linux with
  glibc and a volatile byte loop elsewhere. A lookup holds a page only while it runs; between calls a `Reader`
  holds none.
- **Not cached, read in place from the mapping:** the pages of a dense text file (form B), never hashed at read
  time (`verify_deep` hashes them); and the plain pages of a packed segment (codec 0, or the RAW flag), whose
  XXH64 is checked on the first read of each page only (one bit per page in the segment). A plain page that
  fails is `Corrupt` on every read. Neither kind counts in `page_opens` or `page_hits`.
- `stats()`: opens, hits, evictions, wiped pages, held pages, capacity.

## 5. The lookup

`anchor_hits(scopes, cue, max_hits, out)`:
1. `BadCue` for an empty cue or one holding 0xFF; `MinLen` when the cue is shorter than
   `max_stride(scopes)` (exactness could not be promised); `max_hits == 0` gives nothing.
2. **Order:** turn id descending, then scope descending, then offset in the turn descending.
3. **Bound:** exactly the first `max_hits` occurrences in that order, those that end their turn included
   (`hits_examined == out.len()`). After the last one no candidate is taken and no page is opened.
4. **Sources:** every attached file of the granted scopes. A merge heap holds one key per source: exact for an
   occurrence it has found, an upper bound otherwise (a source not yet started: its `max_turn_id`). A source is
   started only when its bound leads, so an older segment opens nothing while newer files can still fill the
   answer.
5. **Tail:** through its derived index (section 6) when it has one, the reader's mode is `Attach` and the cue
   holds at least 3 bytes: then it is searched as a segment (steps 6 and 7). Otherwise a reverse Horspool scan
   of its stream from the end (the window moves left by the distance from its first byte to that byte's
   nearest later place in the cue); a hit is mapped to its turn by binary search.
6. **Segment, prefix search** (ONIX0001 section 13.1): `[lo, hi)` of `anchors[]` whose key starts with a probe
   string. The index narrows it first (heads, then the 12-byte `fence[]`, with two entries known to match when
   the probe is at most 12 bytes). Then comes a tag scan of `tag8[]` over windows of up to 4 blocks, or a
   three-way binary search with key compares on the text.
7. **Segment, candidates:** an entry at anchor `a` of a probe with shift `d` is a candidate at `a - d`. One
   max-heap per segment is seeded with the fewest nodes of block-maximum levels (fan-out 16 over `blkmax[]`) that
   cover each range. A node is expanded only when it is on top, so candidates come out by position, newest
   first. Equal positions from several probes count once. A candidate whose key holds the whole cue is taken
   without reading text; any other is checked against the text.
8. `turn_bytes` copies only the bytes of the hit's own turn and refuses a hit that names no turn of this
   generation.

**Plans per segment.** A plan is a set of probes; it is complete when every occurrence has an entry in one of
its ranges. Each plan below is complete, so the choice changes the work, never the hits.
- **K shifts** {0, .., K-1} (section 13.2): under STRIDE_K and HYBRID, anchors of a turn are at most K bytes
  apart and its first byte is one, so an occurrence `t` has an anchor in `t .. t+K-1`.
- **One probe** at a guaranteed anchor g (section 13.3): a position of the cue that is an anchor in every text
  holding the cue (a CJK unit, or a word start after a separator or CJK unit inside the cue). HYBRID with TAG8
  follows the reference rule: one probe when g < K, or when the range of `P[g..]` holds at most 64 entries;
  otherwise the K shifts.
- WORD_CJK without a guaranteed anchor probes every unit start (at most 4096): best effort, as in the reference.

This reader adds two plan choices of its own and one ordering rule:
- **Index first.** Every guaranteed position of the cue, not only the first, is a complete one-probe plan,
  because each is an anchor in every occurrence. So when the index alone gives an empty window for one of them,
  or for all K shifts, the segment holds no occurrence. The window is the fence bracket, then the `tag8[]`
  list, which an entry must pass to match. Such a segment gets no probe and opens no page (`plans_none`). The
  reference's one-probe question (at most 64 entries?) is answered from the window when its bounds settle it
  (at most 64 entries in the window or tag list, or more than 64 between two fenced entries known to match).
  That saves the text search the reference makes to decide.
- **Back window** {-1, 0, .., K-2}. Anchors of a turn are at most K bytes apart and its first byte is one. So an
  occurrence at `t` has an anchor in `t-1 .. t+K-2`, or at `t` itself when `t` starts its turn (`t-1` lies in
  the same turn otherwise, and the occurrence has at least K bytes). The plan is complete for HYBRID and
  STRIDE_K.
  - Shift -1 searches the keys `c P` for every byte `c` other than 0xFF. A matched key holds `c` and then the cue,
    so the occurrence lies in the anchor's turn. Almost all of these 255 windows are empty from the index alone,
    and an entry needs no text check when `m + 1 <= D`.
  - It is tried when the forward plan leaves more than 64 candidates that need the text and more than 4 times as
    many as its keys prove: a rare cue whose shortest suffix is common.
  - It is kept only when its index-only estimate is cheaper, and that is decided before any further text is read.
- **Proved first:** at one position, nodes are expanded first, and a candidate its key proves is taken before
  one that needs the text.

**Walk across segments and scopes.** Segments of a scope are sorted by `max_turn_id`. A segment's walk is
suspended as soon as its next candidate falls below another source's key and resumed when it leads again. The
plan of a segment is made the first time it leads. A lookup keeps no allocation that grows with the files
between calls.

**Inconsistent files.** A file that passes `open` but is inconsistent underneath never panics or hangs. A
shift-0 (or shift -1) anchor outside every turn, or a key-proved match past its turn's end, is `Corrupt`.

## 6. The derived tail index

**What it is.** A tail holds the newest turns of a scope as a plain record stream, and without an index every
lookup that reaches it scans the whole stream: on the benchmark vault, 4.0 MB of its 4.19 MB on average, about
1.6 to 2.3 ms of thread CPU per lookup. When a tail is opened (`Tail::open`, at attach), the reader builds in
memory the index sections of a segment over the tail's turns: HYBRID, K 3, key depth 32, blocks of 64,
FENCE|BLKMAX|TAG8, made by the package's own segment writer (`SegmentWriter::push_turn` and `build`, with its
radix sort of the anchors). It keeps only the segment image. The text of that segment is the tail's record
stream itself, read in place from the tail's mapping as dense pages; only a last partial page is copied,
padded with 0xFF. Nothing is written to a file and nothing leaves memory.

**Why it is exact.** The writer lays the turns exactly as the tail holds them: each record starts right after
the previous one's 0xFF. The build checks that every turn lands at its `rel_start` and leaves the tail without an
index otherwise. The derived segment is therefore a valid form B segment of the tail's own turns, and the
lookup searches it with the same segment search that the differential tests prove against a plain scan. The tail
keeps its place in the merge: its bound is its newest turn id, as before. So the order and the cut at `max_hits`
do not change.
- A cue of 1 or 2 bytes, shorter than the derived stride, keeps the scan.
- `max_stride(scopes)` reads only the attached segments, so the derived index never raises the minimum cue of a
  scope.
- Tests compare the index and the scan on random tails, on the layout vectors, on 50,000 turn-ending footers and
  on 2,063 cues of the benchmark vault's tail (section 10). Every hit list is identical.

**Where it is built.** In `Tail::open`, once per tail file, not in `Generation::build`. A `Tail` held in an
`Arc` is what generations share, so a tail kept by a newer generation keeps its index. `open` also reads every
byte of the stream already for its checks.

**Cost at attach** (thread CPU, median of 5 builds; machine as in section 7, load average 13):

| tail | stream | opt-level 3 | opt-level "z" | `derived_bytes()` | peak resident growth during the build |
|---|---|---|---|---|---|
| the benchmark vault's tail | 4,191,954 bytes, 1,914 turns | 291 to 398 ms | 473 ms | 8,017,088 | 57 MB |
| its first turns, cut at 64 KiB | 66,996 bytes | 1.8 to 2.6 ms | 4.0 ms | 143,744 | not measurable (freed memory reused) |

**Memory.** `Generation::derived_bytes()`, beside `mapped_bytes()`, gives the bytes held: the segment image
(1.9 to 2.1 times the stream) and at most one 16 KiB page. Both are zeroed on drop, because keys, fences and tags
are taken from the text. The writer's transient buffers during the build (its copy of the text, the anchor
arrays, the sort's scratch) are freed but not zeroed.

**Size floor.** A tail whose stream holds less than 64 KiB (`TAIL_INDEX_MIN_STREAM_BYTES`) gets no index. Per
lookup the index is cheaper than the scan at every size measured, down to 6.5 KB. The floor is therefore set by
the build, not by the lookup. A build at 64 KiB costs about 2 to 4 ms, the scan time of about 70 to 100 lookups
of that tail.

Thread CPU per lookup on the vault's tail cut to a size, alone in a generation (opt-level 3, 413 cues each,
`max_hits` 256; the full tail with 2,063 cues and no bound), mean / p50 / p95 in µs:

| stream bytes | through the index | by the scan |
|---|---|---|
| 6,461 | 1.6 / 1.4 / 2.6 | 3.3 / 3.3 / 4.0 |
| 18,462 | 1.7 / 1.4 / 3.1 | 7.4 / 7.5 / 9.0 |
| 66,996 | 3.1 / 2.3 / 6.5 | 25.4 / 24.2 / 34.1 |
| 266,793 | 5.2 / 3.7 / 11.5 | 100.8 / 98.1 / 124.0 |
| 1,056,862 | 14.4 / 8.2 / 50.2 | 446.7 / 418.9 / 600.0 |
| 4,191,954, no bound | 56.0 / 15.1 / 202.5 | 1,697.7 / 1,620.8 / 2,286.4 |

**Whole lookups on the benchmark vault** (35 LZ4 parts and the tail, `max_hits` 256, opt-level 3, 16-byte cues,
interleaved, each mode with its own reader and 4096-page cache). There were 2,063 cues: 1,000 windows of the tail,
999 windows of fresh text and the 16 common cues 4 times. All 2,063 gave the same hits through the index as by
the scan.

| cues | mode | thread CPU per lookup, µs, mean / p50 / p95 | tail bytes scanned, mean |
|---|---|---|---|
| windows of the tail | index | 9,038 / 4,310 / 27,959 | 0 |
| windows of the tail | scan | 11,451 / 6,709 / 31,128 | 4,017,942 |
| fresh text | index | 7,051 / 4,191 / 24,234 | 0 |
| fresh text | scan | 9,333 / 6,557 / 24,120 | 4,059,962 |
| common cues | index | 504 / 347 / 2,028 | 0 |
| common cues | scan | 2,149 / 2,434 / 4,773 | 2,741,704 |
| all | index | 7,811 / 4,026 / 25,341 | |
| all | scan | 10,137 / 6,395 / 28,441 | |

**The switch.**
- Per reader: `Reader::set_tail_index(TailIndexMode::Off)` scans every tail, which is exactly the behaviour
  without the index. `Attach` is the default.
- Per generation: open its tail with `OpenedFile::open_with(FileKind::Tail, map, None)`. No index is built and
  no build cost is paid.

## 7. Measured cost on the benchmark vault

The benchmark vault built by `bench_csm8_1m build`: 1,000,000 turns of one scope, 2.29 GB of text, 35 packed LZ4
parts of a 64 MiB span (about 160 MB and 24.2 M anchors each; 824,990,752 anchors in all) and a 4.2 MB tail.
HYBRID, K 3, D 32, block 64, FENCE|BLKMAX|TAG8. Machine: AMD Ryzen 7 255 (8 cores, 16 threads), 22 GB, shared
with other processes (load average 14 to 19). Optimisation levels: 3 (`--profile release-index`) and "z" (the
package's `release`). Wall times on this machine were noisy, so the tables give exact counts and thread CPU time
(`CLOCK_THREAD_CPUTIME_ID`), one thread.

Attach-time validation, bytes in memory (as a sealed memfd hands them), one part at a time:

| | opt-level 3 | opt-level "z" |
|---|---|---|
| `Segment::open` of a 160.5 MB part, p50 / max | 34.1 ms / 64.5 ms | 70.0 ms / 94.7 ms |
| all 35 parts | 1.21 s (4.5 GB/s) | 2.44 s (2.2 GB/s) |
| `Tail::open`, 4.2 MB | 0.8 ms | |
| `Generation::build`, 36 files | 20 to 50 µs | |

A file mapped from a disk that is not in the page cache takes about 2.1 s per part: the digest reads every byte
and `MADV_RANDOM` turns read-ahead off.

One page opened (16384 bytes; all pages of one part, averaged):

| | opt-level 3 | opt-level "z" |
|---|---|---|
| LZ4, unpack | 15.7 µs (11.1 to 13.5 µs at load 14 to 17) | 43.5 µs (31 to 39 µs at load 14 to 17) |
| zstd, unpack (system libzstd, built outside the package) | 34.3 µs | 26.0 µs (the same library: the gap is load) |
| XXH64 of the page | 1.8 to 2.0 µs | 7.9 to 8.3 µs |
| LZ4, whole open (unpack and XXH64) | 17.5 µs | 51.3 µs |
| zstd, whole open | 35.9 µs | 36.9 µs |
| plain (codec 0 or RAW) | no copy; XXH64 on the first read only | the same |
| dense text (form B) | no copy, no hash | the same |

(4096 pages of one part; load 16 to 20 unless stated. liblz4 unpacks such a page in about 4 µs.)

Lookups: `max_hits` 256, a 4096-page cache per reader, opt-level 3, cues of 16 bytes (class c: as listed).
Three classes:
- (a) 1998 windows of fresh text from the vault's generator with another content stream (666 each of English
  prose, Japanese and code). These are not misses: they average 134 hits.
- (b) 2000 windows of stored text, 400 from each of 5 parts spread over the vault.
- (c) the vault's 16 common cues (16 spaces, 16 dashes, tags, footers, "the "), 4 times each.

Every cue ran with the reference's plans and with the reductions of section 5, interleaved, each reader with its
own cache. Every cue gave the same hits in the same order.

| class | plans | page opens mean / p50 / p95 | thread CPU per lookup, µs, mean / p50 / p95 | probes | segments probed |
|---|---|---|---|---|---|
| (a) | reference | 348.7 / 163 / 1089 | 10,492 / 6,114 / 29,000 | 38.0 | 21.8 |
| (a) | this reader | 242.1 / 137 / 857 | 8,498 / 5,654 / 23,412 | 37.8 | 21.8 |
| (b) | reference | 363.1 / 167 / 1021 | 10,284 / 5,915 / 25,420 | 40.8 | 22.1 |
| (b) | this reader | 249.5 / 139 / 821 | 8,141 / 5,570 / 21,376 | 38.8 | 22.1 |
| (c) | reference | 7.2 / 0 / 51 | 2,390 / 2,475 / 5,088 | 2.2 | 1.2 |
| (c) | this reader | 7.8 / 0 / 63 | 2,418 / 2,434 / 5,216 | 3.8 | 1.2 |

Where the opens go (means per lookup, reference -> this reader):

| class | prefix searches, segments without the cue | prefix searches, segments with it | checks before the anchor | candidates checked |
|---|---|---|---|---|
| (a) | 74.7 -> 59.7 | 98.4 -> 94.4 | 175.5 -> 88.0 | 381 -> 184 |
| (b) | 68.8 -> 51.2 | 105.3 -> 99.2 | 189.1 -> 99.2 | 532 -> 216 |

- The index-first plan alone gives (a) 318.3 and (b) 328.1 opens; segments proven empty without a page go from
  1.8 to 3.3 (a) and from 2.5 to 4.1 (b).
- The back window takes the rest, mostly in the tail. With the reference plans, 5.5% of the lookups (at least
  1000 opens each) carried 48.7% of all opens, up to 33,789 for one cue; with this reader, 4.1% carry 34.8%, up
  to 11,475. For example, a cue of two digits and then a common Japanese phrase went from 33,789 to 1,588 opens.
- Reading 64 bytes after the newest hit (`turn_bytes`) opened no page in these runs and took 2 to 5 µs.
- Thread CPU carries about 6% noise on this shared machine (two identical readers in one run differed by that
  much); the open counts are exact.

## 8. Differences from the C reference engine

| Here | The reference | Why |
|---|---|---|
| One merge of all sources on exact keys and bounds; it stops at exactly `max_hits` | per-segment top-k with insertion | the same hits in the same order; no hit is taken and then pushed out |
| The heap is seeded with block-maximum levels (fan-out 16, built at attach, about `n_blocks / 15` u32 per segment); a file without BLKMAX gets level 0 derived at attach | every block of the range is pushed | seeding cost no longer grows with the range |
| The exact range computed to decide the one-probe plan is reused | computed again | one search less |
| Index-first plan, back window, proved first (section 5) | not present | fewer pages for the same hits |
| Plain pages read in place, hashed on first read | | no copy and no cache for stored text |
| Attach also checks 0x00 padding, live page id `k`, every turn byte on a stored page, `n_anchors <= text_bytes` | padding only at deep verify | all are rules of the format; cheap |
| `Corrupt` for a shift-0 anchor outside every turn or a key-proved match past its turn | skipped silently | an inconsistent file is reported, not answered |
| `guaranteed_anchor` of a pattern holding 0xFF is none; STRIDE_K gets no guaranteed anchor | the same | checked against the C function on 625,792 patterns: no difference |
| `Mapping::map_file` refuses a length past the file's end | | no SIGBUS later |
| LZ4: the acceptance rule of section 3; offset 0 refused | `LZ4_decompress_safe` at exact size: its careful path refuses a match into the last 5 bytes, its shortcut path does not; offset 0 copies undefined bytes | every block the reference reads opens here with the same bytes; offset 0 has no defined output |
| zstd: whatever `ZSTD_decompress` takes | `ZSTD_decompressDCtx`, the same frames | the same pages open |

Page opens per lookup without the reductions match the reference. On 119 windows of stored text from three
parts, the reference opened 534.8 text pages per lookup and this reader 517.3. The hits were equal, except for 3
cues where this reader also found the occurrence held by the tail, which the reference's harness did not attach.

## 9. Format analysis for the format's authors

Simulated on the benchmark vault from opened text; no file was changed. 300 cues of class (a) and 300 of class
(b) were run on every fifth part (7 parts). Each part's own plan was made once, and the same probes were then
searched under each variant, with a warm cache per variant. Counts are page opens per (cue, part):

| variant | (a) without the cue | (a) with it | (b) without | (b) with |
|---|---|---|---|---|
| format as is | 2.8 | 2.7 | 1.8 | 3.0 |
| reader only: tag8 scan over up to 64 blocks, not 4 | 2.8 | 2.7 | 1.8 | 3.0 |
| `tag16` (a second tag byte per anchor over key bytes 8..16), scan up to 4 blocks | 2.3 | 2.4 | 1.2 | 2.6 |
| `tag16`, scan up to 64 blocks | 2.2 | 2.4 | 1.2 | 2.4 |
| 16-byte `fence[]` | 2.7 | 2.5 | 1.7 | 2.7 |
| 16-byte `fence[]` and `tag16`, scan up to 64 blocks | 2.2 | 2.3 | 1.1 | 2.2 |

- Per lookup (about 22 parts probed): `tag16` would remove about 21% (a) and 33% (b) of the prefix-search opens
  in parts without the cue, about 13 opens of 242 to 250, and another 7 to 13 opens in parts with it.
- A 16-byte fence alone removes 4 to 6% of those opens; both together 21% (a) and 39% (b).
- `tag16` filters only a probe that knows key bytes 8..16: for a 16-byte cue, shift 0 and shift -1, not a shift
  d > 0.
- Neither helps the checks of the bytes before an anchor, which are the largest remaining share (38% of opens).
- **Cost in the files:** `tag16` is 1 byte per anchor, 787 MiB for this vault (+15% on 5.6 GB). A 16-byte fence
  is 197 MiB, +49 MiB over the 12-byte one.
- **Cost as a table derived by the reader at attach:** the same 787 MiB in RAM, plus every page unpacked
  (0.33 s per part) and a pass over the anchors in key order (4.6 s per part, random access into the text): about
  3 minutes of CPU for this vault. A 16-byte fence derives in 0.07 s per part.

## 10. Tests

| Test (file) | What it proves |
|---|---|
| `every_vector_has_the_sha256_of_the_manifest` (`tests/index_layout_vectors.rs`) | the layout vectors are the published ones |
| `every_vector_opens_and_passes_the_deep_check` | `open` and `verify_deep` accept every vector, forms A and B |
| `manifest_hits_in_every_form` | every listed hit in form B, LZ4 and zstd (with the feature) under both plan settings; every occurrence equals a plain scan; `turn_bytes` gives the cue |
| `the_tail_gives_the_hits_of_vector_a` | the tail gives the same occurrences opened with and without a derived index, in both modes; through the index no byte is scanned; a 1-byte cue is answered by a scan of the tail |
| `vector_b_has_an_interior_hole_a_raw_page_and_a_trailing_hole` | holes read as 0xFF; the RAW page is read in place and never opened; only live pages are opened |
| `segment_header_rules_are_refused_by_name`, `segment_file_rules_are_refused_by_name`, `tail_rules_are_refused_by_name`, `generation_rules_are_refused_by_name` | one mutated file per rule of section 2, each refused with that rule's message |
| `a_codec_this_build_does_not_read_is_refused_by_name` | an unknown (or, without zstd, codec-2) segment is `UnsupportedCodec` |
| `a_generation_merges_its_files_newest_first` | the merge across files |
| `lookup_equals_a_plain_scan_on_random_corpora` (`tests/index_layout_vectors/index_lookup.rs`) | 30 random generations (2 scopes, segments that do not tile, tails; ASCII, Japanese, mixed, repetitive, ill-formed bytes; HYBRID, STRIDE_K, WORD_CJK; strides 1, 3, 12; five flag sets; D 12 and 32; blocks 4 and 64; forms B, LZ4 and plain; caches of 1024 and 4 pages): each lookup, whole and cut at a random `max_hits`, under the reference plans and the back window forced (tails scanned) and the defaults (tails through their derived index), equals a plain scan (WORD_CJK: a subset in order, equal with a guaranteed anchor); the counter sums hold; every plan kind is exercised |
| `the_back_window_answers_a_rare_cue_with_a_common_suffix` | HYBRID K 2, 3, 4 and STRIDE_K K 2, 3, three forms: the back window is taken, the hits equal a plain scan, candidates fall more than 4 times and LZ4 opens more than 2 times |
| `an_older_segment_waits_until_its_bound_leads` | three segments of 40 hits: `max_hits` 1 and 40 probe one segment, 41 and 80 two, more three |
| `order_across_scopes_segments_and_tails` | the order (turn id, scope, offset) across scopes with interleaved and equal turn ids |
| `a_thinned_stride_raises_the_minimum_cue` | `max_stride` and `MinLen` |
| `a_tail_answers_alike_through_its_index_and_by_the_scan` | empty and 1-byte turns, 0x00 and ill-formed UTF-8, cues that end a turn, cues of 1 and 2 bytes (scanned in both modes), a tail of one turn and of one empty turn, every `max_hits` inside the tail and across the tail and the segments, two scopes with a tail each: both modes equal a plain scan; `max_stride` stays 1 |
| `fifty_thousand_turn_ending_footers_in_a_tail_stop_at_the_bound` | the same 50,000 footers in a tail: through the derived index 1 tail, at most 4 probes, 1024 candidates and no byte scanned; by the scan less than 64 KiB scanned; both the 256 newest |
| `the_derived_index_passes_the_deep_check_against_its_stream` (`src/index/tail.rs`) | the derived index of 21 tails (one turn to many pages, empty turns, every byte but 0xFF, streams ending inside a page and on its boundary) passes `verify_deep` over the stream as its text; the floor of `open` |
| `fifty_thousand_turn_ending_footers_stop_at_the_bound` | 50,000 turns ending in the same 16 bytes: exactly 256 turn-ending hits, at most 4 probes, 1 segment, at most 256 opens |
| `a_turn_ending_on_the_last_byte_of_the_last_stored_page` | a turn ending on byte 16383 of the last page, in every form |
| `opened_pages_are_cached_evicted_and_wiped` | capacity, LRU eviction, every evicted page wiped, `close_pages` |
| `a_dropped_segment_purges_its_opened_pages` | a dropped segment's pages are wiped while a newer generation keeps the shared ones |
| `inconsistent_files_give_corrupt_or_some_answer_never_a_panic` | 120 fuzzed files that pass `open`; a changed LZ4 or plain page is `Corrupt` on every read |
| `turn_bytes_stays_inside_the_hit_s_own_turn` | `turn_bytes` bounds and its refusals |
| `vectors_pinned_against_liblz4` (`src/index/lz4.rs`) | the LZ4 acceptance rule on blocks whose liblz4 verdict is known: accepted by both with liblz4's bytes (a standard block, two of liblz4's shortcut path, the empty output `00`), offset 0 refused by name, three blocks taken only here, `05` for an empty output refused |
| `concatenated_and_skippable_frames_decode_as_zstd_decompress_takes_them` (`src/index/zstd.rs`, with the feature) | a page of two concatenated frames, and a skippable frame before a frame, decode as `ZSTD_decompress` takes them |
| unit tests in `map.rs`, `lz4.rs`, `codec.rs`, `zstd.rs`, `page_cache.rs`, `dense_text.rs`, `anchor.rs` | mapping and refusal, the LZ4 decoder (every short offset against a byte copy, refusals), codecs of the build, zstd exactness, LRU and wiping, pages past the end, the anchor rules and the soundness of guaranteed anchors |

Ignored measurement tests, run with `--ignored` and these environment variables:

| Test | Variables |
|---|---|
| `guaranteed_anchor_equals_the_c_engine` | `NEON_ONIX_GUARANTEED_ANCHOR_VECTORS` (a file of patterns and the C function's results) |
| `attach_time_validation_cost` | `NEON_INDEX_PARTS_DIR` (a directory of packed parts, with a tail beside it); optional `NEON_INDEX_CUES_OUT` |
| `the_tail_index_equals_the_scan_on_the_vault` (`tests/index_page_opens.rs`) | `NEON_INDEX_VAULT_DIR`; optional `NEON_INDEX_BUILD_REPS`, `NEON_INDEX_CUES_PER_CLASS`, `NEON_INDEX_TAIL_PHASES=build` (the build and the per-size table only) |
| `page_opens_by_purpose_on_the_vault` (`tests/index_page_opens.rs`) | `NEON_INDEX_VAULT_DIR` (the benchmark vault); optional `NEON_INDEX_VAULT_CODEC`, `NEON_INDEX_CUES_PER_CLASS`, `NEON_INDEX_TUNINGS`, `NEON_INDEX_BREAKDOWN_OUT` |
| `tag16_and_fence16_on_the_vault` (`src/index/search/format_simulation.rs`) | `NEON_INDEX_VAULT_DIR`, `NEON_INDEX_SIM_CUES` (an output file of the previous test); optional `NEON_INDEX_SIM_PER_CLASS`, `NEON_INDEX_SIM_TUNING`, `NEON_INDEX_SIM_PART_STEP` |
| `page_open_cost` (`src/index/segment.rs`) | `NEON_INDEX_PART` (one packed part) |
| `reference_vectors_of_liblz4` (`src/index/lz4.rs`) | `NEON_LZ4_REFERENCE_RECORDS` (records written by a harness around the system liblz4: output size, block, liblz4's return and a hash of its output) |
| `blocks_of_the_writer_for_the_reference` (`src/index/lz4.rs`) | `NEON_LZ4_WRITER_BLOCKS_OUT` (writes the package compressor's blocks for that harness) |

Run the measurements at opt-level 3 with `--profile release-index`.

## 11. Not proven

- The cue classes are sampled windows, not a model's cue stream; class (a) is not a class of misses. The back
  window's thresholds (64, 4 and the estimate) are fitted to this vault and its generator.
- A memo of key bytes per (segment, anchor) was measured and not kept. The opens of key compares on a key
  compared before were 1.4% of opens on (a) at 16 and 128 MiB, and 8.8% on (b) at 128 MiB. It was not compared
  with a page cache larger by the same memory.
- Class (c) costs 0.6 more opens per lookup with this reader; its CPU did not change measurably.
- WORD_CJK without a guaranteed anchor is best effort, and its hit sets were not compared with the C
  reference's. WORD_CJK gets no back window.
- No differential against the C reference's lookup on random corpora; page-open counts were compared on 119
  cues.
- The cache is internally locked; there is no multi-threaded stress test.
- The non-Linux paths (the volatile wipe loop, `madvise`) were type-checked for aarch64-apple-darwin, not run.
- `tag16` and the 16-byte fence were simulated on 7 of 35 parts and 600 cues, not built into files.
- `MADV_RANDOM` makes the attach-time digest slow on files that are not in memory.
- The LZ4 rule was compared with liblz4 1.10.0 only, on random and structured blocks, not exhaustively.
- The derived tail index: the writer's transient buffers during its build (a copy of the tail's text among them)
  are freed without being zeroed. Its build cost (0.3 to 0.5 s for a 4.2 MB tail) is paid again for every new
  tail file, and how often a vault replaces its tail was not measured. The peak memory of a build was read as
  the growth of the process's resident peak, not per allocation. Its tail cues were windows of the tail and fresh
  text, not a model's cue stream.

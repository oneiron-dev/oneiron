<!-- SPDX-License-Identifier: Apache-2.0 -->
# BENCH-1M-SUMMARY: the per-token cost of the exact-memory mode `csm8_cursor_mix_v2_text` over a 1,000,000-turn vault

## At a glance

LZ4, `max_hits_examined` 256, opened-page cache cold (16 MiB), 29,400 tokens a mode, load 14.7 to 10.9, run `tail-index-primary` (the tail answered through its derived index, as shipped, and scanned, both in one process, alternated by case); thread CPU time of one token (commit + mix):

| class | token | n | p50 ms | p95 ms | p50 / 15 ms | p95 / 15 ms | p50 / 22.8 ms | p95 / 22.8 ms | of which lookup p50 ms | mix p50 ms | share of tokens whose logits change | tail scanned: p50 ms | p95 ms |
|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| rare | first | 400 | 3.6 | 5.2 | 24% | 35% | 16% | 23% | 0.28 | 3.10 | 1.00 | 4.9 | 6.9 |
| rare | following | 12,400 | 4.0 | 11.8 | 26% | 78% | 17% | 52% | 0.62 | 2.83 | 0.93 | 6.1 | 13.8 |
| rare_first | first | 400 | 3.4 | 5.1 | 23% | 34% | 15% | 23% | 0.27 | 2.96 | 1.00 | 4.8 | 7.0 |
| overwrite | first | 100 | 2.8 | 3.8 | 19% | 25% | 12% | 17% | 0.33 | 2.27 | 1.00 | 4.6 | 6.4 |
| overwrite | following | 3,100 | 3.0 | 13.4 | 20% | 89% | 13% | 59% | 0.43 | 2.30 | 0.85 | 4.7 | 16.3 |
| normal | first | 100 | 8.6 | 10.8 | 57% | 72% | 38% | 47% | 5.67 | 2.44 | 0.92 | 10.0 | 12.8 |
| normal | following | 3,100 | 3.2 | 12.3 | 21% | 82% | 14% | 54% | 0.59 | 2.28 | 0.64 | 4.6 | 13.7 |
| normal_first | first | 100 | 7.5 | 31.7 | 50% | 211% | 33% | 139% | 4.94 | 2.27 | 0.60 | 8.9 | 33.9 |
| common | first | 100 | 3.9 | 19.9 | 26% | 133% | 17% | 87% | 2.15 | 2.30 | 0.69 | 5.9 | 20.1 |
| common | following | 3,100 | 0.05 | 12.4 | 0.3% | 83% | 0.2% | 54% | 0.05 | 0.00 | 0.46 | 2.1 | 13.8 |
| common_first | first | 100 | 0.64 | 17.5 | 4% | 117% | 3% | 77% | 0.43 | 0.00 | 0.20 | 2.4 | 19.7 |
| miss | first | 100 | 0.36 | 14.9 | 2% | 99% | 2% | 65% | 0.30 | 0.00 | 0.23 | 2.3 | 13.6 |
| miss | following | 3,100 | 0.19 | 11.9 | 1% | 79% | 0.8% | 52% | 0.18 | 0.00 | 0.16 | 2.1 | 13.7 |
| fresh | first | 100 | 6.1 | 27.2 | 40% | 181% | 27% | 119% | 3.34 | 2.41 | 0.77 | 7.5 | 27.2 |
| fresh | following | 3,100 | 4.1 | 26.4 | 27% | 176% | 18% | 116% | 1.32 | 2.42 | 0.77 | 5.7 | 28.4 |

- **What one token costs** (the tail answered through its derived index, as shipped): at p50 0.05 to 8.6 ms of CPU by
  class, at p95 3.8 to 31.7 ms: 0.3 to 57 % of a 15 ms decode token (Apple M4 Max Metal, Qwen3.5-9B) at p50 and 25 to
  211 % at p95; 0.2 to 38 % and 17 to 139 % of a 22.8 ms decode token (Linux CPU, 43.91 tok/s). With the tail scanned,
  the same tokens: p50 2.1 to 10.0 ms, p95 6.4 to 33.9 ms. These set a time measured on one loaded AMD Ryzen 7 255
  core beside decode times measured on other hardware: they size the mode against a decode step, not its cost there.
- **Where the time goes**: the lookup (p50 0.05 to 5.7 ms; scanning the 4.19 MB tail instead made it 1.8 to 7.3 ms,
  the scan 1.5 to 2.2 ms of it) and the mix (p50 2.3 to 3.1 ms in the tokens whose logits change: libm `exp` over all
  248,070 logits in f64). The p95 and p99 come from lookups that open hundreds to tens of thousands of text pages,
  about 21 us each (section 15); the tail index leaves the page opens as they were (section 3d).
- **What was not measured**: a quiet host (the load average was 10.9 to 23 throughout: every time is an upper bound,
  about 1.7 to 2 times a quiet core); several arms at full size and in all cache states, and the tail index outside
  LZ4 cold 16 MiB (a bound on measuring time: section 1); anything on macOS. Details in section 16.

**States measured.** The table above measured the index lookup as shipped: the tail answered through an index the
reader derives from it when it opens the tail (`ReaderTuning.tail_index` = `Attach`, the default) and, in the same
process on the same cases, the tail scanned (`Off`), as section 3d explains. Every other section measured the lookup
in one of two earlier states: *the lookup before its page-open reductions* (an earlier state that was measured and
is not in the package) and *the lookup before its tail index* (with the page-open reductions; it scans the tail; the
lookup as shipped with the switch `Off` does the same work: the same mean page opens, probes, hits examined and tail
bytes scanned in all 15 class cells of the primary). The LZ4 and zstd decoders and the engine were measured as
shipped in the runs `primary-before-tail-index`, `tail-index-primary` and `tail-index-tail-alone`, and in their
earlier states (the decoders before their widened acceptance of valid blocks, the engine before its buffer wipe)
everywhere else; neither change alters a result on valid files, and the page opens of the two states are equal token
for token (section 3c). Section 15b names the state of every run.

The numbers are in `BENCH-1M-RESULT.json` beside this file (aggregated), except the LZ4 cells over the half set's
cases in section 7 and the part / tail cells of states other than cold 16 MiB, which were computed from per-token
rows that are not in the package; `bench_csm8_1m.sh` holds the exact commands. Every time is in microseconds unless
a unit is given.

## 1. What was measured

**One measured token** = `engine.commit(previous token)` + `engine.mix(encoder, &mut logits)` on a fresh copy of a
fixed logits vector of the real vocabulary size (248,070 ids). `total_us` is the wall time of the two (an
`Instant`), `total_cpu_us` the thread's CPU time of the same two (`CLOCK_THREAD_CPUTIME_ID`); `lookup_us`, `map_us`
and `mix_us` are the engine's own `Step` timings, which are WALL times. Tokens 1 and 2..32 of a case are reported
apart (`first`, `following`).

**Logits**: `x[i] = 3 * (sum of 12 uniforms - 6)` (an Irwin-Hall normal, sd 3), each uniform the top 53 bits of a
SplitMix64 draw seeded `0x4c4f474954530001`, in id order; then two ids drawn by `SplitMix64(seed ^ 0xff).below(248070)`
are set to 16.0 and 15.0 (the model's own favourites). The JSON names the two ids.

**Tokenizer**: the real Qwen3.5-0.8B tokenizer, `qwen35-0.8b.tokenizer.json`, SHA-256
`5f9e4d4901a92b997e463c1f46055088b6cca5ca61a6522d1b9f64c4bb81cb42`, through the `lean` feature (not the byte codec).

**Vault**: `<vault>`, manifest SHA-256 `8aac5dc35081e323b4cee8e9bf0347c05274246777b9d716fade025d6ff68298`:
1,000,000 turns, one scope, 2,286,015,877 text bytes, 35 packed parts a codec (HYBRID K=3 D=32 B=64, FENCE | BLKMAX |
TAG8 | PACKED_TEXT) and one ONIXTAIL of 1,914 turns (4,192,350 bytes). LZ4 parts 5,455,688,384 bytes, zstd-1 parts
5,177,517,824 bytes. Form B (dense pairs derived from the LZ4 parts by `derive_dense_pair`) in `<vault>/dense/`.

**Build**: profile `release-index` (opt-level 3) unless a table says `release` (opt-level "z", the shipping
profile), features `index-zstd,lean` (the zstd-1 arm is Linux only).

**Host**: AMD Ryzen 7 255 (8 cores, 16 threads), 22 GB, shared with other jobs; ONE thread, `nice -n 10`; the load
average was 10.9 to 23 during the runs (each table gives its own).

**How the vault's bytes are held**: each file of an arm is copied into a sealed memfd (F_SEAL_SHRINK | GROW | WRITE |
SEAL) and mapped by the reader's `Mapping::map_file` (MAP_SHARED, PROT_READ, MADV_RANDOM), as a decoding process
receives its index files; before every case the run reads one byte of every 4 KiB of the arm's mappings (outside
the measured tokens). "Cold" = `close_pages()` before the first token of every case: the opened-page cache is empty
while the vault's bytes are in memory. "Warm" = the case list run once to fill the cache, then measured a second
time. Why the re-touch: this host evicts the vault under memory pressure. Measured on the same 29,400 LZ4 cold 16 MiB
tokens (all classes; the lookup before its page-open reductions), wall p50 / p95 / p99, CPU p50 / p95 / p99, lookup
p50 / p95, wall / CPU seconds summed:

| how the files were held | tokens | wall | CPU | lookup | summed wall / CPU s |
|---|--:|--:|--:|--:|--:|
| the vault's files mapped (MADV_RANDOM), the OS cache as found | 29,388 | 5,719 / 46,992 / 182,505 | 5,223 / 24,307 / 107,891 | 2,655 / 42,923 | 516.0 / 314.5 |
| sealed memfds, no re-touch | 29,391 | 6,770 / 24,044 / 89,764 | 6,669 / 22,911 / 85,101 | 2,966 / 20,291 | 314.5 / 304.6 |
| sealed memfds, re-touched before every case (all tables below) | 29,400 | 6,179 / 21,642 / 86,900 | 6,096 / 20,799 / 84,741 | 2,690 / 18,080 | 298.0 / 290.2 |

The file-backed run took 1,086,292 major page faults in its 529 s (4 KiB reads from disk: MADV_RANDOM turns off
read-ahead), the memfd run without re-touch 485,389 (swap-ins from zram), the memfd run with re-touch 0. So on this
host "MADV_RANDOM plus an OS cache that drops the vault" moved the wall p95 of a token from 21.6 ms to 47.0 ms and
the p99 from 87 ms to 183 ms, and added 218 s of wall time (73 %) to 29,400 tokens, nearly all of it waiting for the
disk (CPU time 314.5 s against 290.2 s). It is not a clean cold-OS-cache measurement: the OS cache was partly warm
and nothing was dropped (that needs root); it is what this host did. The first two runs were stopped after one
state and are not in the JSON.

**Cases** (ground truth from the vault's manifest; fillers and `miss` text from another generator seed):
- `rare`: a unique id (16 bytes, e.g. `ORX-FA04870D4556`, or a Japanese 整理番号) after 320 bytes of fresh text and
  its newest occurrence's own 96 bytes of context; 32 tokens followed by arg-max. 200 newest in a part, 200 in the tail.
- `rare_first`: the bare id after fresh text, one token.
- `overwrite`: an overwritten fact's key (`The deploy target of service x-123 is `, `案件123番の担当者は`) after
  fresh text; 32 tokens followed; the newest value must win.
- `normal`, `common`: a sampled occurrence of a cue of ordinary frequency (20 EN/JA/code phrases) or of a common one
  (16 spaces, 16 dashes, footers, `<tool_call>`, ...) after its own preceding bytes; 32 tokens followed.
- `normal_first`, `common_first`: the bare cue after fresh text, one token (where `max_hits_examined` binds).
- `miss`: text of another generator seed (other words), 32 given tokens; `fresh`: the vault's own words, other
  sentences, 32 given tokens.
- Full set (the primary): rare 400 + rare_first 400 cases, 100 a class for the others: 29,400 tokens.
- Half set (zstd-1): rare 200 + rare_first 200, 50 a class: 14,700 tokens.
- Reduced set (sweep, dense, tail alone, opt-level "z", spread): rare 16 (8 part, 8 tail), one-token classes 300
  cases or all there are (`normal_first` 160, `common_first` 128), common 40, overwrite / normal / fresh 10, miss 20.

**Not measured at full size or in every state** (the reason: a bound on measuring time):

- The primary (LZ4, `max_hits_examined` 256) ran at full size in three states: cold 16 MiB, cold 64 MiB and warm
  64 MiB, with the lookup before its page-open reductions and with them (before its tail index); with the codecs
  and the engine as shipped in cold 16 MiB only; with the tail index (scanned and indexed, alternated by case) in
  cold 16 MiB only. Warm 16 MiB was not measured.
- zstd-1 ran on HALF the cases (14,700 tokens): cold 16 MiB and warm 64 MiB with the earlier lookup, cold 16 MiB with
  the lookup before its tail index. zstd-1 cold 64 MiB and warm 16 MiB were not measured.
- The sweep, the dense arm, the tail-alone arm, the opt-level "z" arm and the spread ran on the REDUCED set and in
  the cold 16 MiB state only; the cache what-if ran on `miss` and `normal` only; all with the lookup before its
  tail index.
- The run `primary-lookup-before-reductions` was stopped after its third state: its JSON entry was rebuilt from its
  per-token rows (`rebuilt_from_token_rows` says what that leaves out: peak RSS, the cache's held pages and
  evictions, the correctness verdicts and mean lam; 9 rows of its last state were in the write buffer when it was
  stopped: 29,391 of 29,400 tokens). The correctness verdicts come from the zstd-1 runs, the full set with
  the codecs and the engine as shipped and the reduced set: they do not depend on the codec or the cache.
- The run `primary` (the lookup before its tail index, the earlier engine) has a zero page-open split in the JSON
  (finding 6); `primary-before-tail-index`, the tail-index runs and the reduced-set runs have it.

## 2. The load, and which columns to trust

The 1-minute load average was 14 to 23 during every configuration but the two tail-index runs (10.9 to
14.7; other jobs on this 16-thread host; the measurement ran one thread at `nice -n 10`; each table gives its load).
It never fell below 10.9, so there is no run on a quiet host. How to read the columns under this load:
- **The counts are exact** and do not depend on the load: page opens and hits, probes, segments probed, plans,
  candidates checked, hits examined, tail bytes scanned, outcomes, and the correctness verdicts.
- **total CPU** (thread CPU time) leaves out the time other processes held the core: read its p95, p99 and max. It
  still carries the slow-down of sharing the core's other hardware thread and the caches with other jobs: the mix,
  measured at 1.74-1.85 ms p50 on this host type at a lower load, takes 2.2-3.7 ms p50 here; a C loop of libm `exp`
  over 248,070 doubles took 3.08 ms p50 (2.11 ms best of 200) at load 20.7. Read every time as an upper bound of
  about 1.7 to 2 times a quiet core.
- **wall p50 and p95** are within 10 % of CPU p50 and p95 in every cell of 300 tokens or more (ratio 1.00 to 1.10):
  sound as the CPU columns are. **wall p99 and max** include preemptions by other jobs (up to 1.5 times CPU p99):
  use the CPU columns for them. `lookup_us`, `map_us` and `mix_us` are the engine's wall timings: the same holds.
- **Major faults** (section 13 counts them per configuration): none in the measured tokens of the cold states with
  the earlier lookup (9 of 29,400 tokens in its warm state). In the run `primary` the host's memory pressure grew
  and 6.7 %, 7.8 % and 0.9 % of the tokens (cold 16 MiB, cold 64 MiB, warm 64 MiB) took swap-ins from zram, about 10
  a token; the sweep at 4,096 and 16,384 had 103 and 193 such tokens; the zstd-1, dense, cache, spread, tail-alone,
  opt "z" and `primary-before-tail-index` runs had none. In `tail-index-primary` the memory pressure came back: the
  re-touch before its cases met 2,062,964 major faults (outside the measured tokens) and 4.8 % (scanned) and 5.3 %
  (indexed) of its tokens took a swap-in; `tail-index-tail-alone` had none. The JSON gives the timings over the tokens without a fault beside
  the plain ones (`primary` LZ4 cold 16 MiB as a whole: CPU p50 5,115 against 5,184, p95 13,813 against 15,156);
  prefer the CPU columns there.
- Pauses: to keep the measurement on at most two threads, it was held stopped (SIGSTOP) while a build compiled:
  51 s in the cold 64 MiB state of `primary` and 38 s in `zstd-half-set`. The stops fell outside the measured tokens
  (in those two states no token's wall time exceeds its CPU time by more than 0.2 s); the states' `seconds` include
  them.

## 3. The primary table (max_hits_examined 256, the lookup before its tail index)

**lz4, cold 16 MiB, the lookup before its tail index, run `primary`** (29,400 tokens, 291 s, load 20.0 to 18.4, cache opens 4,748,725, hits 4,036,108, held at end 1024 pages; major page faults during 1,507,973, tokens that took one 1,959)

| class | token | n | lookup p50 | p95 | p99 | map p50 | p95 | p99 | mix p50 | p95 | p99 | total wall p50 | p95 | p99 | max | total CPU p50 | p95 | p99 | max |
|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| rare | first | 400 | 1,788 | 2,345 | 2,654 | 43 | 88 | 139 | 3,015 | 4,179 | 4,899 | 4,885 | 6,396 | 7,530 | 9,693 | 4,839 | 6,223 | 7,068 | 7,746 |
| rare | following | 12,400 | 2,686 | 10,695 | 35,257 | 40 | 118 | 249 | 3,033 | 4,063 | 4,622 | 5,907 | 13,814 | 38,234 | 682,765 | 5,858 | 13,399 | 37,965 | 650,202 |
| rare_first | first | 400 | 1,853 | 2,379 | 2,740 | 85 | 148 | 260 | 2,986 | 3,989 | 4,895 | 4,990 | 6,381 | 7,388 | 16,745 | 4,964 | 6,184 | 6,674 | 7,347 |
| overwrite | first | 100 | 2,320 | 3,085 | 3,331 | 119 | 173 | 264 | 2,552 | 3,362 | 3,824 | 4,911 | 6,504 | 6,646 | 7,059 | 4,892 | 6,485 | 6,637 | 7,041 |
| overwrite | following | 3,100 | 2,235 | 13,535 | 57,013 | 35 | 96 | 223 | 2,589 | 3,463 | 4,044 | 5,051 | 16,429 | 59,159 | 434,583 | 5,032 | 16,370 | 58,798 | 432,833 |
| normal | first | 100 | 6,410 | 9,679 | 13,325 | 66 | 232 | 360 | 2,334 | 3,049 | 3,268 | 8,977 | 11,628 | 13,325 | 15,875 | 8,945 | 11,571 | 13,269 | 15,775 |
| normal | following | 3,100 | 2,076 | 10,089 | 77,099 | 29 | 146 | 271 | 2,201 | 3,056 | 3,409 | 4,434 | 12,791 | 80,062 | 498,856 | 4,420 | 12,745 | 79,747 | 496,803 |
| normal_first | first | 100 | 6,257 | 35,951 | 41,396 | 143 | 272 | 299 | 2,234 | 3,034 | 3,341 | 8,932 | 35,951 | 41,396 | 41,477 | 8,914 | 35,805 | 41,211 | 41,291 |
| common | first | 100 | 3,501 | 18,750 | 26,448 | 35 | 227 | 394 | 2,149 | 2,958 | 3,123 | 5,416 | 18,751 | 26,449 | 26,622 | 5,409 | 18,670 | 26,344 | 26,500 |
| common | following | 3,100 | 1,734 | 10,811 | 41,252 | 0 | 81 | 185 | 0 | 3,035 | 3,361 | 1,949 | 13,172 | 43,895 | 282,253 | 1,936 | 13,130 | 43,526 | 281,120 |
| common_first | first | 100 | 1,944 | 17,252 | 20,944 | 0 | 202 | 328 | 0 | 2,584 | 3,155 | 2,310 | 17,253 | 20,945 | 24,082 | 2,301 | 17,199 | 20,838 | 23,987 |
| miss | first | 100 | 2,327 | 12,647 | 43,778 | 0 | 298 | 379 | 0 | 3,274 | 4,080 | 2,490 | 15,096 | 47,099 | 159,326 | 2,477 | 15,034 | 46,900 | 158,566 |
| miss | following | 3,100 | 2,284 | 12,654 | 85,524 | 0 | 129 | 354 | 0 | 3,365 | 4,584 | 2,367 | 15,283 | 90,088 | 856,144 | 2,356 | 15,097 | 89,654 | 852,371 |
| fresh | first | 100 | 4,401 | 23,920 | 29,332 | 51 | 251 | 462 | 2,420 | 4,086 | 4,342 | 7,132 | 26,209 | 32,460 | 49,380 | 6,941 | 26,052 | 32,347 | 49,174 |
| fresh | following | 3,100 | 3,113 | 25,912 | 75,711 | 43 | 228 | 363 | 2,465 | 3,845 | 6,071 | 5,764 | 28,706 | 78,786 | 800,829 | 5,567 | 27,284 | 78,398 | 755,067 |

**lz4, cold 64 MiB, the lookup before its tail index, run `primary`** (29,400 tokens, 341 s, load 18.4 to 22.8, cache opens 4,426,659, hits 4,358,174, held at end 4096 pages; major page faults during 3,617,212, tokens that took one 2,292)

| class | token | n | lookup p50 | p95 | p99 | map p50 | p95 | p99 | mix p50 | p95 | p99 | total wall p50 | p95 | p99 | max | total CPU p50 | p95 | p99 | max |
|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| rare | first | 400 | 1,433 | 2,036 | 3,342 | 38 | 71 | 106 | 2,423 | 3,345 | 5,572 | 3,942 | 5,659 | 7,478 | 25,697 | 3,868 | 4,889 | 5,634 | 6,137 |
| rare | following | 12,400 | 2,188 | 9,047 | 28,313 | 35 | 90 | 215 | 2,467 | 3,645 | 6,100 | 4,842 | 12,321 | 31,646 | 534,863 | 4,730 | 10,523 | 29,892 | 502,471 |
| rare_first | first | 400 | 1,524 | 2,196 | 5,152 | 107 | 190 | 319 | 2,453 | 3,898 | 5,956 | 4,152 | 6,595 | 10,607 | 20,493 | 4,056 | 5,155 | 5,796 | 8,845 |
| overwrite | first | 100 | 1,987 | 3,098 | 5,174 | 148 | 214 | 378 | 2,493 | 3,459 | 3,723 | 4,767 | 6,296 | 8,224 | 8,887 | 4,607 | 5,755 | 6,123 | 7,047 |
| overwrite | following | 3,100 | 2,094 | 12,350 | 53,329 | 36 | 96 | 250 | 2,483 | 3,851 | 6,113 | 4,835 | 15,674 | 55,716 | 423,403 | 4,679 | 14,085 | 53,410 | 410,530 |
| normal | first | 100 | 6,497 | 12,576 | 16,540 | 68 | 261 | 350 | 2,456 | 3,488 | 5,696 | 9,314 | 14,578 | 19,794 | 20,608 | 8,813 | 12,748 | 14,686 | 15,946 |
| normal | following | 3,100 | 2,083 | 12,096 | 70,997 | 31 | 151 | 313 | 2,356 | 3,574 | 6,121 | 4,575 | 15,428 | 77,156 | 496,240 | 4,456 | 13,063 | 70,024 | 448,509 |
| normal_first | first | 100 | 6,444 | 35,179 | 51,887 | 145 | 296 | 325 | 2,278 | 3,264 | 3,862 | 9,113 | 35,180 | 51,888 | 70,429 | 8,932 | 32,493 | 35,054 | 39,416 |
| common | first | 100 | 4,179 | 18,651 | 20,936 | 41 | 278 | 492 | 2,375 | 3,027 | 4,964 | 5,861 | 18,652 | 23,285 | 30,090 | 5,450 | 18,555 | 23,202 | 26,628 |
| common | following | 3,100 | 1,728 | 10,884 | 37,740 | 0 | 93 | 183 | 0 | 3,229 | 5,123 | 2,049 | 13,637 | 41,263 | 329,906 | 1,894 | 12,305 | 36,645 | 311,560 |
| common_first | first | 100 | 2,115 | 18,227 | 22,399 | 0 | 222 | 535 | 0 | 2,920 | 7,947 | 2,439 | 18,228 | 22,400 | 22,671 | 2,345 | 18,107 | 21,753 | 22,519 |
| miss | first | 100 | 2,239 | 13,029 | 36,723 | 0 | 301 | 468 | 0 | 2,883 | 3,275 | 2,403 | 15,096 | 39,167 | 167,388 | 2,354 | 13,041 | 39,053 | 166,034 |
| miss | following | 3,100 | 2,096 | 11,130 | 77,411 | 0 | 139 | 409 | 0 | 2,951 | 3,827 | 2,190 | 14,299 | 80,041 | 856,444 | 2,123 | 12,997 | 71,932 | 793,256 |
| fresh | first | 100 | 4,755 | 22,911 | 29,908 | 60 | 271 | 316 | 2,435 | 3,459 | 4,034 | 7,040 | 25,625 | 33,283 | 60,835 | 6,925 | 25,538 | 30,750 | 57,262 |
| fresh | following | 3,100 | 2,785 | 20,735 | 66,739 | 44 | 252 | 384 | 2,449 | 3,460 | 4,257 | 5,416 | 23,040 | 69,696 | 769,477 | 5,296 | 22,516 | 67,983 | 745,555 |

**lz4, warm 64 MiB, the lookup before its tail index, run `primary`** (29,400 tokens, 570 s, load 22.7 to 17.9, cache opens 4,295,747, hits 4,489,086, held at end 4096 pages; major page faults during 383,444, tokens that took one 268)

| class | token | n | lookup p50 | p95 | p99 | map p50 | p95 | p99 | mix p50 | p95 | p99 | total wall p50 | p95 | p99 | max | total CPU p50 | p95 | p99 | max |
|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| rare | first | 400 | 1,741 | 2,368 | 2,915 | 39 | 69 | 99 | 2,950 | 4,190 | 4,634 | 4,747 | 6,471 | 7,253 | 10,551 | 4,709 | 6,329 | 6,898 | 7,466 |
| rare | following | 12,400 | 2,639 | 9,593 | 31,482 | 39 | 77 | 149 | 2,922 | 4,197 | 4,778 | 5,757 | 12,960 | 34,886 | 622,851 | 5,710 | 12,441 | 34,074 | 619,129 |
| rare_first | first | 400 | 1,719 | 2,310 | 2,734 | 41 | 79 | 94 | 2,894 | 4,254 | 4,633 | 4,667 | 6,504 | 6,936 | 7,026 | 4,609 | 6,434 | 6,855 | 6,935 |
| overwrite | first | 100 | 2,293 | 3,317 | 3,827 | 59 | 115 | 146 | 2,792 | 3,841 | 4,451 | 5,179 | 6,801 | 7,157 | 7,430 | 5,168 | 6,771 | 7,132 | 7,388 |
| overwrite | following | 3,100 | 2,358 | 13,766 | 61,665 | 35 | 87 | 183 | 2,759 | 4,006 | 4,640 | 5,355 | 16,789 | 64,632 | 573,813 | 5,330 | 16,661 | 64,347 | 560,601 |
| normal | first | 100 | 8,806 | 14,202 | 19,783 | 72 | 304 | 331 | 3,642 | 4,494 | 4,922 | 12,725 | 17,785 | 19,785 | 20,401 | 12,682 | 17,700 | 19,688 | 20,309 |
| normal | following | 3,100 | 2,853 | 13,486 | 81,551 | 36 | 175 | 312 | 3,254 | 4,634 | 5,168 | 6,469 | 17,941 | 85,543 | 763,830 | 6,404 | 16,586 | 85,083 | 680,623 |
| normal_first | first | 100 | 8,605 | 46,949 | 49,849 | 169 | 338 | 420 | 3,398 | 4,806 | 5,170 | 12,929 | 46,950 | 49,850 | 52,031 | 12,805 | 46,728 | 48,633 | 49,623 |
| common | first | 100 | 5,313 | 28,644 | 35,455 | 42 | 207 | 445 | 3,912 | 4,997 | 7,670 | 9,032 | 28,645 | 36,923 | 39,780 | 8,061 | 28,538 | 33,479 | 38,873 |
| common | following | 3,100 | 2,732 | 16,221 | 64,432 | 0 | 85 | 188 | 0 | 4,704 | 7,817 | 3,153 | 20,865 | 68,235 | 520,744 | 2,755 | 18,176 | 59,269 | 432,071 |
| common_first | first | 100 | 2,926 | 11,849 | 17,979 | 0 | 217 | 303 | 0 | 4,252 | 4,900 | 3,384 | 13,576 | 22,617 | 24,981 | 3,373 | 13,522 | 22,496 | 24,873 |
| miss | first | 100 | 3,059 | 16,365 | 57,208 | 0 | 232 | 380 | 0 | 4,410 | 5,334 | 3,185 | 19,638 | 62,008 | 233,954 | 3,106 | 19,225 | 61,718 | 232,622 |
| miss | following | 3,100 | 3,028 | 14,822 | 84,183 | 0 | 137 | 438 | 0 | 4,232 | 4,920 | 3,093 | 18,541 | 87,838 | 1,253,826 | 3,060 | 17,681 | 84,311 | 1,241,785 |
| fresh | first | 100 | 6,268 | 32,525 | 41,814 | 57 | 285 | 400 | 3,687 | 4,472 | 7,658 | 10,130 | 36,367 | 46,117 | 68,816 | 9,733 | 36,178 | 45,736 | 68,455 |
| fresh | following | 3,100 | 4,061 | 29,878 | 100,609 | 56 | 280 | 468 | 3,775 | 4,920 | 7,299 | 7,914 | 34,526 | 104,981 | 1,723,749 | 7,693 | 32,697 | 95,703 | 1,189,364 |

**zstd, cold 16 MiB, the lookup before its tail index, run `zstd-half-set`** (14,700 tokens, 248 s, load 17.4 to 14.6, cache opens 2,127,323, hits 2,048,456, held at end 1024 pages; major page faults during 0, tokens that took one 0)

| class | token | n | lookup p50 | p95 | p99 | map p50 | p95 | p99 | mix p50 | p95 | p99 | total wall p50 | p95 | p99 | max | total CPU p50 | p95 | p99 | max |
|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| rare | first | 200 | 2,406 | 2,776 | 3,650 | 47 | 99 | 122 | 4,211 | 5,180 | 6,484 | 6,747 | 8,321 | 9,253 | 16,577 | 6,622 | 7,807 | 8,334 | 8,442 |
| rare | following | 6,200 | 3,538 | 22,024 | 79,627 | 46 | 91 | 158 | 4,174 | 5,375 | 6,731 | 8,059 | 26,091 | 85,027 | 1,599,191 | 7,974 | 24,819 | 82,400 | 1,505,976 |
| rare_first | first | 200 | 2,424 | 2,954 | 3,554 | 57 | 111 | 165 | 4,141 | 5,328 | 6,742 | 6,644 | 8,313 | 9,563 | 11,446 | 6,613 | 7,911 | 8,755 | 10,119 |
| overwrite | first | 50 | 2,890 | 4,567 | 4,980 | 79 | 139 | 141 | 3,084 | 4,442 | 5,266 | 6,038 | 8,506 | 9,297 | 9,297 | 6,018 | 8,481 | 9,258 | 9,258 |
| overwrite | following | 1,550 | 2,748 | 30,612 | 113,483 | 41 | 86 | 206 | 2,734 | 4,729 | 5,347 | 6,351 | 34,764 | 116,091 | 812,733 | 6,329 | 34,628 | 115,576 | 808,747 |
| normal | first | 50 | 14,539 | 23,870 | 36,816 | 83 | 302 | 506 | 3,733 | 5,512 | 6,360 | 18,892 | 25,283 | 36,818 | 36,818 | 18,658 | 24,554 | 36,634 | 36,634 |
| normal | following | 1,550 | 3,090 | 22,816 | 147,716 | 41 | 186 | 345 | 3,210 | 5,313 | 6,098 | 7,005 | 26,996 | 158,225 | 797,927 | 6,924 | 26,524 | 150,844 | 792,957 |
| normal_first | first | 50 | 10,919 | 81,349 | 86,689 | 111 | 308 | 350 | 2,206 | 4,501 | 4,838 | 13,555 | 81,351 | 86,690 | 86,690 | 13,504 | 80,975 | 86,300 | 86,300 |
| common | first | 50 | 5,802 | 49,938 | 59,972 | 50 | 181 | 284 | 2,663 | 4,065 | 4,344 | 8,300 | 49,939 | 64,103 | 64,103 | 8,260 | 49,709 | 63,778 | 63,778 |
| common | following | 1,550 | 2,251 | 21,211 | 92,847 | 0 | 85 | 154 | 0 | 3,763 | 4,380 | 2,347 | 24,360 | 96,257 | 714,171 | 2,339 | 24,241 | 95,767 | 709,756 |
| common_first | first | 50 | 2,367 | 37,151 | 61,984 | 0 | 236 | 321 | 0 | 3,411 | 3,727 | 2,777 | 37,152 | 61,986 | 61,986 | 2,774 | 37,009 | 61,720 | 61,720 |
| miss | first | 50 | 2,995 | 34,902 | 116,073 | 0 | 167 | 384 | 0 | 3,775 | 4,751 | 3,162 | 34,905 | 119,768 | 119,768 | 3,153 | 33,486 | 113,899 | 113,899 |
| miss | following | 1,550 | 2,986 | 24,084 | 110,396 | 0 | 123 | 324 | 0 | 4,437 | 5,536 | 3,088 | 26,917 | 116,022 | 1,878,765 | 3,034 | 24,634 | 112,991 | 1,746,320 |
| fresh | first | 50 | 7,477 | 26,901 | 65,240 | 50 | 189 | 250 | 3,102 | 4,198 | 4,944 | 10,041 | 30,214 | 69,061 | 69,061 | 9,998 | 30,046 | 68,682 | 68,682 |
| fresh | following | 1,550 | 4,240 | 49,168 | 135,283 | 55 | 214 | 334 | 3,334 | 5,050 | 6,766 | 7,854 | 53,790 | 138,795 | 1,225,961 | 7,805 | 51,455 | 126,862 | 1,214,643 |

### 3b. The lookup before its page-open reductions against the lookup with them (the same cases; the earlier state in full in appendix A)

| codec | cache | class | token | n | CPU p50 before / reduced | CPU p95 before / reduced | CPU p99 before / reduced | lookup p50 before / reduced | lookup p95 before / reduced | page opens before / reduced | load before / reduced |
|---|---|---|---|--:|--:|--:|--:|--:|--:|--:|--:|
| lz4 | cold 16 MiB | rare | first | 400 | 5,562 / 4,839 | 6,456 / 6,223 | 6,919 / 7,068 | 2,052 / 1,788 | 2,596 / 2,345 | 8.43 / 3.37 | 20.3 / 20.0 |
| lz4 | cold 16 MiB | rare | following | 12,400 | 6,588 / 5,858 | 18,652 / 13,399 | 55,429 / 37,965 | 2,924 / 2,686 | 16,035 / 10,695 | 164 / 94.1 | 20.3 / 20.0 |
| lz4 | cold 16 MiB | rare_first | first | 400 | 5,667 / 4,964 | 6,779 / 6,184 | 7,104 / 6,674 | 2,118 / 1,853 | 2,778 / 2,379 | 8.43 / 3.37 | 20.3 / 20.0 |
| lz4 | cold 16 MiB | overwrite | first | 100 | 6,106 / 4,892 | 7,281 / 6,485 | 7,459 / 6,637 | 2,631 / 2,320 | 3,842 / 3,085 | 9.98 / 9.06 | 20.3 / 20.0 |
| lz4 | cold 16 MiB | overwrite | following | 3,100 | 6,166 / 5,032 | 23,429 / 16,370 | 120,634 / 58,798 | 2,591 / 2,235 | 20,659 / 13,535 | 309 / 189 | 20.3 / 20.0 |
| lz4 | cold 16 MiB | normal | first | 100 | 11,569 / 8,945 | 14,826 / 11,571 | 18,022 / 13,269 | 8,096 / 6,410 | 11,972 / 9,679 | 297 / 297 | 20.3 / 20.0 |
| lz4 | cold 16 MiB | normal | following | 3,100 | 5,717 / 4,420 | 19,296 / 12,745 | 119,320 / 79,747 | 2,499 / 2,076 | 15,806 / 10,089 | 265 / 195 | 20.3 / 20.0 |
| lz4 | cold 16 MiB | normal_first | first | 100 | 11,751 / 8,914 | 42,617 / 35,805 | 44,603 / 41,211 | 8,044 / 6,257 | 43,529 / 35,951 | 436 / 424 | 20.3 / 20.0 |
| lz4 | cold 16 MiB | common | first | 100 | 6,922 / 5,409 | 26,446 / 18,670 | 33,395 / 26,344 | 4,450 / 3,501 | 26,539 / 18,750 | 230 / 218 | 20.3 / 20.0 |
| lz4 | cold 16 MiB | common | following | 3,100 | 2,431 / 1,936 | 18,423 / 13,130 | 64,008 / 43,526 | 2,193 / 1,734 | 15,161 / 10,811 | 185 / 122 | 20.3 / 20.0 |
| lz4 | cold 16 MiB | common_first | first | 100 | 2,548 / 2,301 | 18,919 / 17,199 | 20,705 / 20,838 | 2,232 / 1,944 | 18,998 / 17,252 | 148 / 128 | 20.3 / 20.0 |
| lz4 | cold 16 MiB | miss | first | 100 | 2,181 / 2,477 | 16,198 / 15,034 | 50,684 / 46,900 | 2,004 / 2,327 | 14,013 / 12,647 | 240 / 215 | 20.3 / 20.0 |
| lz4 | cold 16 MiB | miss | following | 3,100 | 2,064 / 2,356 | 14,886 / 15,097 | 125,133 / 89,654 | 1,997 / 2,284 | 12,530 / 12,654 | 292 / 243 | 20.3 / 20.0 |
| lz4 | cold 16 MiB | fresh | first | 100 | 8,218 / 6,941 | 34,934 / 26,052 | 65,375 / 32,347 | 5,743 / 4,401 | 31,363 / 23,920 | 346 / 286 | 20.3 / 20.0 |
| lz4 | cold 16 MiB | fresh | following | 3,100 | 6,631 / 5,567 | 38,896 / 27,284 | 182,388 / 78,398 | 3,503 / 3,113 | 36,095 / 25,912 | 506 / 355 | 20.3 / 20.0 |
| lz4 | cold 64 MiB | rare | first | 400 | 4,887 / 3,868 | 6,106 / 4,889 | 6,825 / 5,634 | 1,868 / 1,433 | 2,584 / 2,036 | 8.43 / 3.37 | 16.2 / 18.4 |
| lz4 | cold 64 MiB | rare | following | 12,400 | 5,876 / 4,730 | 16,331 / 10,523 | 42,652 / 29,892 | 2,634 / 2,188 | 13,573 / 9,047 | 155 / 87.8 | 16.2 / 18.4 |
| lz4 | cold 64 MiB | rare_first | first | 400 | 5,062 / 4,056 | 6,198 / 5,155 | 6,865 / 5,796 | 1,931 / 1,524 | 2,642 / 2,196 | 8.43 / 3.37 | 16.2 / 18.4 |
| lz4 | cold 64 MiB | overwrite | first | 100 | 5,955 / 4,607 | 7,320 / 5,755 | 8,448 / 6,123 | 2,679 / 1,987 | 3,719 / 3,098 | 9.98 / 9.06 | 16.2 / 18.4 |
| lz4 | cold 64 MiB | overwrite | following | 3,100 | 6,065 / 4,679 | 21,272 / 14,085 | 121,004 / 53,410 | 2,634 / 2,094 | 18,285 / 12,350 | 290 / 177 | 16.2 / 18.4 |
| lz4 | cold 64 MiB | normal | first | 100 | 12,115 / 8,813 | 15,046 / 12,748 | 18,570 / 14,686 | 8,777 / 6,497 | 15,477 / 12,576 | 297 / 297 | 16.2 / 18.4 |
| lz4 | cold 64 MiB | normal | following | 3,100 | 5,979 / 4,456 | 18,181 / 13,063 | 122,084 / 70,024 | 2,718 / 2,083 | 15,652 / 12,096 | 253 / 184 | 16.2 / 18.4 |
| lz4 | cold 64 MiB | normal_first | first | 100 | 12,277 / 8,932 | 42,588 / 32,493 | 46,596 / 35,054 | 8,448 / 6,444 | 42,808 / 35,179 | 436 / 424 | 16.2 / 18.4 |
| lz4 | cold 64 MiB | common | first | 100 | 7,398 / 5,450 | 27,690 / 18,555 | 29,424 / 23,202 | 5,428 / 4,179 | 27,630 / 18,651 | 229 / 217 | 16.2 / 18.4 |
| lz4 | cold 64 MiB | common | following | 3,100 | 2,602 / 1,894 | 18,009 / 12,305 | 68,122 / 36,645 | 2,315 / 1,728 | 14,985 / 10,884 | 167 / 108 | 16.2 / 18.4 |
| lz4 | cold 64 MiB | common_first | first | 100 | 3,328 / 2,345 | 24,835 / 18,107 | 26,880 / 21,753 | 2,840 / 2,115 | 24,984 / 18,227 | 148 / 128 | 16.2 / 18.4 |
| lz4 | cold 64 MiB | miss | first | 100 | 3,150 / 2,354 | 18,434 / 13,041 | 55,151 / 39,053 | 2,766 / 2,239 | 17,651 / 13,029 | 240 / 214 | 16.2 / 18.4 |
| lz4 | cold 64 MiB | miss | following | 3,100 | 2,604 / 2,123 | 17,570 / 12,997 | 160,844 / 71,932 | 2,558 / 2,096 | 15,249 / 11,130 | 282 / 235 | 16.2 / 18.4 |
| lz4 | cold 64 MiB | fresh | first | 100 | 8,767 / 6,925 | 35,119 / 25,538 | 63,155 / 30,750 | 6,194 / 4,755 | 32,711 / 22,911 | 340 / 281 | 16.2 / 18.4 |
| lz4 | cold 64 MiB | fresh | following | 3,100 | 6,640 / 5,296 | 33,121 / 22,516 | 162,932 / 67,983 | 3,442 / 2,785 | 30,534 / 20,735 | 460 / 322 | 16.2 / 18.4 |
| lz4 | warm 64 MiB | rare | first | 400 | 5,486 / 4,709 | 6,916 / 6,329 | 7,792 / 6,898 | 2,050 / 1,741 | 2,883 / 2,368 | 8.09 / 3.19 | 18.4 / 22.7 |
| lz4 | warm 64 MiB | rare | following | 12,400 | 6,491 / 5,710 | 18,145 / 12,441 | 50,348 / 34,074 | 2,885 / 2,639 | 15,307 / 9,593 | 152 / 83.5 | 18.4 / 22.7 |
| lz4 | warm 64 MiB | rare_first | first | 400 | 5,380 / 4,609 | 6,536 / 6,434 | 7,253 / 6,855 | 1,943 / 1,719 | 2,472 / 2,310 | 2.55 / 0.57 | 18.4 / 22.7 |
| lz4 | warm 64 MiB | overwrite | first | 100 | 6,495 / 5,168 | 7,771 / 6,771 | 8,543 / 7,132 | 2,849 / 2,293 | 3,615 / 3,317 | 9.14 / 7.67 | 18.4 / 22.7 |
| lz4 | warm 64 MiB | overwrite | following | 3,100 | 6,472 / 5,330 | 22,953 / 16,661 | 126,882 / 64,347 | 2,750 / 2,358 | 19,386 / 13,766 | 287 / 173 | 18.4 / 22.7 |
| lz4 | warm 64 MiB | normal | first | 100 | 12,941 / 12,682 | 16,707 / 17,700 | 19,375 / 19,688 | 9,023 / 8,806 | 13,097 / 14,202 | 286 / 286 | 18.4 / 22.7 |
| lz4 | warm 64 MiB | normal | following | 3,100 | 6,424 / 6,404 | 19,303 / 16,586 | 131,141 / 85,083 | 2,873 / 2,853 | 15,777 / 13,486 | 251 / 183 | 18.4 / 22.7 |
| lz4 | warm 64 MiB | normal_first | first | 100 | 12,879 / 12,805 | 48,137 / 46,728 | 48,862 / 48,633 | 8,721 / 8,605 | 48,386 / 46,949 | 420 / 408 | 18.4 / 22.7 |
| lz4 | warm 64 MiB | common | first | 100 | 6,328 / 8,061 | 21,623 / 28,538 | 32,314 / 33,479 | 3,794 / 5,313 | 21,702 / 28,644 | 202 / 193 | 18.4 / 22.7 |
| lz4 | warm 64 MiB | common | following | 3,100 | 2,400 / 2,755 | 16,599 / 18,176 | 63,660 / 59,269 | 2,093 / 2,732 | 13,567 / 16,221 | 164 / 106 | 18.4 / 22.7 |
| lz4 | warm 64 MiB | common_first | first | 100 | 2,562 / 3,373 | 11,171 / 13,522 | 15,310 / 22,496 | 2,171 / 2,926 | 11,229 / 11,849 | 76.9 / 58.9 | 18.4 / 22.7 |
| lz4 | warm 64 MiB | miss | first | 100 | 2,384 / 3,106 | 15,199 / 19,225 | 57,732 / 61,718 | 2,091 / 3,059 | 13,347 / 16,365 | 224 / 201 | 18.4 / 22.7 |
| lz4 | warm 64 MiB | miss | following | 3,100 | 2,184 / 3,060 | 15,249 / 17,681 | 150,825 / 84,311 | 2,111 / 3,028 | 12,927 / 14,822 | 276 / 229 | 18.4 / 22.7 |
| lz4 | warm 64 MiB | fresh | first | 100 | 8,593 / 9,733 | 37,794 / 36,178 | 55,498 / 45,736 | 5,736 / 6,268 | 34,586 / 32,525 | 300 / 249 | 18.4 / 22.7 |
| lz4 | warm 64 MiB | fresh | following | 3,100 | 6,650 / 7,693 | 33,211 / 32,697 | 181,092 / 95,703 | 3,336 / 4,061 | 29,694 / 29,878 | 454 / 315 | 18.4 / 22.7 |
| zstd | cold 16 MiB | rare | first | 200 | 5,663 / 6,622 | 7,083 / 7,807 | 7,535 / 8,334 | 2,235 / 2,406 | 3,018 / 2,776 | 8.48 / 3.40 | 18.6 / 17.4 |
| zstd | cold 16 MiB | rare | following | 6,200 | 6,739 / 7,974 | 28,181 / 24,819 | 99,044 / 82,400 | 3,002 / 3,538 | 25,477 / 22,024 | 174 / 100 | 18.6 / 17.4 |
| zstd | cold 16 MiB | rare_first | first | 200 | 5,843 / 6,613 | 7,421 / 7,911 | 7,868 / 8,755 | 2,307 / 2,424 | 3,039 / 2,954 | 8.48 / 3.40 | 18.6 / 17.4 |
| zstd | cold 16 MiB | overwrite | first | 50 | 6,408 / 6,018 | 8,562 / 8,481 | 8,934 / 9,258 | 2,931 / 2,890 | 4,312 / 4,567 | 10.5 / 9.70 | 18.6 / 17.4 |
| zstd | cold 16 MiB | overwrite | following | 1,550 | 6,622 / 6,329 | 44,269 / 34,628 | 227,883 / 115,576 | 2,814 / 2,748 | 41,365 / 30,612 | 291 / 188 | 18.6 / 17.4 |
| zstd | cold 16 MiB | normal | first | 50 | 17,646 / 18,658 | 23,846 / 24,554 | 35,411 / 36,634 | 14,059 / 14,539 | 24,066 / 23,870 | 297 / 297 | 18.6 / 17.4 |
| zstd | cold 16 MiB | normal | following | 1,550 | 6,603 / 6,924 | 30,658 / 26,524 | 231,709 / 150,844 | 2,902 / 3,090 | 27,540 / 22,816 | 243 / 164 | 18.6 / 17.4 |
| zstd | cold 16 MiB | normal_first | first | 50 | 16,805 / 13,504 | 85,113 / 80,975 | 88,491 / 86,300 | 13,335 / 10,919 | 85,785 / 81,349 | 442 / 419 | 18.6 / 17.4 |
| zstd | cold 16 MiB | common | first | 50 | 10,082 / 8,260 | 55,775 / 49,709 | 62,472 / 63,778 | 7,553 / 5,802 | 51,709 / 49,938 | 244 / 240 | 18.6 / 17.4 |
| zstd | cold 16 MiB | common | following | 1,550 | 2,449 / 2,339 | 30,455 / 24,241 | 117,238 / 95,767 | 2,282 / 2,251 | 27,239 / 21,211 | 175 / 128 | 18.6 / 17.4 |
| zstd | cold 16 MiB | common_first | first | 50 | 3,567 / 2,774 | 35,423 / 37,009 | 52,761 / 61,720 | 2,815 / 2,367 | 35,561 / 37,151 | 118 / 98.4 | 18.6 / 17.4 |
| zstd | cold 16 MiB | miss | first | 50 | 2,842 / 3,153 | 54,298 / 33,486 | 81,281 / 113,899 | 2,587 / 2,995 | 54,554 / 34,902 | 183 / 141 | 18.6 / 17.4 |
| zstd | cold 16 MiB | miss | following | 1,550 | 2,336 / 3,034 | 21,401 / 24,634 | 138,425 / 112,991 | 2,248 / 2,986 | 20,988 / 24,084 | 229 / 172 | 18.6 / 17.4 |
| zstd | cold 16 MiB | fresh | first | 50 | 11,703 / 9,998 | 47,614 / 30,046 | 116,720 / 68,682 | 9,136 / 7,477 | 45,180 / 26,901 | 296 / 196 | 18.6 / 17.4 |
| zstd | cold 16 MiB | fresh | following | 1,550 | 7,811 / 7,805 | 66,391 / 51,455 | 284,832 / 126,862 | 4,204 / 4,240 | 62,550 / 49,168 | 425 / 273 | 18.6 / 17.4 |

### 3c. LZ4 cold 16 MiB with the codecs and the engine as shipped against their earlier states (the lookup before its tail index)

The page opens are equal token for token (the same plans, the same hits); the CPU times move with the load and the
faults (the earlier run had 1,959 tokens with a swap-in, this one none).

| class | token | n | CPU p50 earlier / shipped | CPU p95 earlier / shipped | CPU p99 earlier / shipped | lookup p50 earlier / shipped | mix p50 earlier / shipped | page opens earlier / shipped | tokens with a major fault earlier / shipped | load earlier / shipped |
|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| rare | first | 400 | 4,839 / 4,775 | 6,223 / 6,094 | 7,068 / 6,786 | 1,788 / 1,765 | 3,015 / 2,986 | 3.37 / 3.37 | 10 / 0 | 20.0 / 16.3 |
| rare | following | 12,400 | 5,858 / 6,034 | 13,399 / 14,250 | 37,965 / 41,206 | 2,686 / 2,731 | 3,033 / 3,080 | 94.1 / 94.1 | 1230 / 0 | 20.0 / 16.3 |
| rare_first | first | 400 | 4,964 / 4,943 | 6,184 / 6,164 | 6,674 / 6,925 | 1,853 / 1,817 | 2,986 / 3,041 | 3.37 / 3.37 | 13 / 0 | 20.0 / 16.3 |
| overwrite | first | 100 | 4,892 / 6,486 | 6,485 / 7,798 | 6,637 / 8,105 | 2,320 / 2,820 | 2,552 / 3,360 | 9.06 / 9.06 | 0 / 0 | 20.0 / 16.3 |
| overwrite | following | 3,100 | 5,032 / 6,390 | 16,370 / 20,148 | 58,798 / 69,742 | 2,235 / 2,638 | 2,589 / 3,233 | 189 / 189 | 114 / 0 | 20.0 / 16.3 |
| normal | first | 100 | 8,945 / 10,960 | 11,571 / 14,175 | 13,269 / 18,112 | 6,410 / 8,008 | 2,334 / 2,938 | 297 / 297 | 8 / 0 | 20.0 / 16.3 |
| normal | following | 3,100 | 4,420 / 5,256 | 12,745 / 15,002 | 79,747 / 98,093 | 2,076 / 2,449 | 2,201 / 2,761 | 195 / 195 | 67 / 0 | 20.0 / 16.3 |
| normal_first | first | 100 | 8,914 / 9,522 | 35,805 / 38,749 | 41,211 / 41,332 | 6,257 / 6,843 | 2,234 / 2,254 | 424 / 424 | 16 / 0 | 20.0 / 16.3 |
| common | first | 100 | 5,409 / 6,662 | 18,670 / 24,983 | 26,344 / 29,893 | 3,501 / 4,807 | 2,149 / 2,939 | 218 / 218 | 6 / 0 | 20.0 / 16.3 |
| common | following | 3,100 | 1,936 / 2,309 | 13,130 / 16,981 | 43,526 / 54,055 | 1,734 / 2,166 | 0 / 0 | 122 / 122 | 28 / 0 | 20.0 / 16.3 |
| common_first | first | 100 | 2,301 / 3,098 | 17,199 / 26,446 | 20,838 / 27,568 | 1,944 / 2,697 | 0 / 0 | 128 / 128 | 2 / 0 | 20.0 / 16.3 |
| miss | first | 100 | 2,477 / 2,276 | 15,034 / 14,966 | 46,900 / 48,728 | 2,327 / 2,019 | 0 / 0 | 215 / 215 | 11 / 0 | 20.0 / 16.3 |
| miss | following | 3,100 | 2,356 / 2,106 | 15,097 / 14,978 | 89,654 / 74,894 | 2,284 / 2,049 | 0 / 0 | 243 / 243 | 355 / 0 | 20.0 / 16.3 |
| fresh | first | 100 | 6,941 / 7,373 | 26,052 / 31,220 | 32,347 / 43,488 | 4,401 / 4,760 | 2,420 / 2,584 | 286 / 286 | 2 / 0 | 20.0 / 16.3 |
| fresh | following | 3,100 | 5,567 / 5,868 | 27,284 / 29,231 | 78,398 / 91,191 | 3,113 / 3,044 | 2,465 / 2,636 | 355 / 355 | 97 / 0 | 20.0 / 16.3 |

## 3d. The tail: scanned or indexed

`ReaderTuning.tail_index` sets how a lookup answers the tail. `Attach`, the default, answers it through an index the
reader derives from the tail's stream when it opens the tail: the sections of a segment (HYBRID, K 3, D 32, block
64, FENCE | BLKMAX | TAG8) over the stream itself as dense text, built for a stream of 65,536 bytes up to 64 MiB,
held in memory and zeroed when dropped. `Off` scans the stream (reverse Horspool), as the lookup before its tail
index did. The two runs below ran every case twice in ONE process, once in each mode, the order rotated by case
(even cases scanned first, odd cases indexed first), each run of a case cold (the vault's pages re-touched, the
opened-page cache emptied): the host, the load, the binary and the cases are the same for both modes; the `seconds`,
load and faults of a configuration are those of both modes together.

With the LZ4 parts attached (the primary configuration: the full set, 29,400 tokens a mode, cold 16 MiB,
`max_hits_examined` 256, load 14.7 to 10.9): the lookup p50 falls from 1.79 to 7.27 ms by class scanned to 0.05 to
5.67 ms indexed, and a token's CPU p50 from 2.08 to 9.96 ms to 0.05 to 8.61 ms. The tokens whose cue the tail alone
held gain most (miss following 2.10 against 0.19 ms, common following 2.08 against 0.05 ms); a rare following token
takes 6.12 against 3.97 ms. The p95 and p99 move by a few ms (the largest: overwrite following p95 16.3 against 13.4
ms, fresh first p99 42.3 against 36.5 ms; two cells rise: miss first p95 13.6 against 14.9 ms, normal following p99
80.3 against 82.6 ms): they come from page opens, and the tail index leaves the page opens, the hits and the plans
as they were (the same mean page opens in every class; 0.5 to 2.9 more probes a token on average, the tail's own).
The CPU time of all 29,400 tokens: 216.4 s scanned, 163.4 s indexed (-24.5 %); of their lookups (wall): 152.9 s and
99.5 s. This run took major page faults: the host swapped the vault's memfd pages out between cases (the re-touch
before every case met 2,062,964 major faults in 136 s, outside the measured tokens), and 1,414 scanned and 1,544
indexed tokens (4.8 and 5.3 %) took a swap-in, most of them rare following tokens. The cells over the tokens without
a fault (`total_cpu_us_of_tokens_without_major_faults`) give the same picture: rare following CPU p50 5.99 against
3.88 ms, p95 11.6 against 9.0 ms; miss following p50 2.10 against 0.18 ms.

The tail alone (no part attached, the full set, 29,400 tokens a mode, load 13.9 to 13.3, no major fault): the lookup
p50 is 1.73 to 2.55 ms by class scanned and 0.003 to 0.030 ms indexed; the lookups of all tokens took 61.6 s of wall
time scanned and 0.9 s indexed, the tokens 104.8 s and 44.4 s of CPU time (the mix is the rest). Every token's
answer (the examined hits and their order, the tied hits, p_csm, the step's outcome, counts, L_max and lam, the
followed token) is identical in the two modes: 29,400 of 29,400 tokens in each arm (1,500 cases each); no case's
verdict differs. The index costs 363 to 396 ms of one thread at attach (in each process the median of three opens of
the tail with it less the median of three without it, 0.5 ms; the table below) and holds 8,017,088 bytes (RssAnon
grew by 7,164 to 7,816 KiB over the first of those opens), against the tail file's 4,222,674 bytes; the attach's own
first open of the tail took 397 ms in the tail-alone process and 1,075 ms in the primary's, whose fresh memfd pages
met the host's memory pressure.

**LZ4 parts and the tail, cold 16 MiB, `max_hits_examined` 256, run `tail-index-primary`** (29,400 tokens a mode, both modes 545 s, load 14.7 to 10.9, major page faults during 2,088,260); thread CPU time of one token, ms, scanned / indexed:

| class | token | n | CPU p50 | p95 | p99 | lookup p50 | lookup p95 | tail bytes scanned (mean) | tails answered by the index (mean) | page opens (mean) |
|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| rare | first | 400 | 4.92 / 3.55 | 6.91 / 5.21 | 8.18 / 5.80 | 1.87 / 0.28 | 2.52 / 0.56 | 4,191,954 / 0 | 0.00 / 1.00 | 3.4 / 3.4 |
| rare | following | 12,400 | 6.12 / 3.97 | 13.83 / 11.76 | 38.89 / 35.22 | 2.81 / 0.62 | 11.20 / 8.85 | 4,159,785 / 0 | 0.00 / 1.00 | 94.1 / 94.1 |
| rare_first | first | 400 | 4.84 / 3.41 | 7.02 / 5.13 | 8.22 / 5.68 | 1.79 / 0.27 | 2.54 / 0.55 | 4,191,954 / 0 | 0.00 / 1.00 | 3.4 / 3.4 |
| overwrite | first | 100 | 4.61 / 2.81 | 6.38 / 3.80 | 7.29 / 4.31 | 2.19 / 0.33 | 2.91 / 1.00 | 4,191,954 / 0 | 0.00 / 1.00 | 9.1 / 9.1 |
| overwrite | following | 3,100 | 4.72 / 2.99 | 16.33 / 13.41 | 57.60 / 55.43 | 2.16 / 0.43 | 13.91 / 10.98 | 4,118,066 / 0 | 0.00 / 1.00 | 189.5 / 189.5 |
| normal | first | 100 | 9.96 / 8.61 | 12.83 / 10.79 | 13.34 / 12.40 | 7.27 / 5.67 | 11.80 / 9.91 | 4,191,954 / 0 | 0.00 / 1.00 | 297.3 / 297.3 |
| normal | following | 3,100 | 4.64 / 3.18 | 13.73 / 12.26 | 80.28 / 82.63 | 2.23 / 0.59 | 10.96 / 9.54 | 4,134,803 / 0 | 0.00 / 1.00 | 194.6 / 194.6 |
| normal_first | first | 100 | 8.86 / 7.55 | 33.87 / 31.67 | 40.94 / 40.32 | 6.42 / 4.94 | 34.03 / 31.80 | 4,191,954 / 0 | 0.00 / 1.00 | 423.5 / 423.5 |
| common | first | 100 | 5.91 / 3.92 | 20.08 / 19.90 | 26.49 / 26.32 | 3.72 / 2.15 | 20.17 / 19.98 | 3,608,973 / 0 | 0.00 / 1.00 | 218.0 / 218.0 |
| common | following | 3,100 | 2.08 / 0.05 | 13.81 / 12.42 | 47.16 / 46.04 | 1.80 / 0.05 | 11.33 / 9.85 | 4,132,601 / 0 | 0.00 / 1.00 | 121.8 / 121.8 |
| common_first | first | 100 | 2.42 / 0.64 | 19.74 / 17.51 | 21.06 / 20.01 | 2.03 / 0.43 | 19.82 / 17.58 | 3,633,467 / 0 | 0.00 / 1.00 | 127.9 / 127.9 |
| miss | first | 100 | 2.26 / 0.36 | 13.65 / 14.86 | 44.99 / 42.10 | 2.14 / 0.30 | 12.63 / 11.62 | 3,986,192 / 0 | 0.00 / 1.00 | 214.6 / 214.6 |
| miss | following | 3,100 | 2.10 / 0.19 | 13.67 / 11.89 | 68.55 / 66.72 | 2.05 / 0.18 | 11.28 / 9.61 | 4,141,520 / 0 | 0.00 / 1.00 | 242.8 / 242.8 |
| fresh | first | 100 | 7.48 / 6.05 | 27.18 / 27.18 | 42.26 / 36.50 | 5.00 / 3.34 | 24.80 / 24.78 | 3,969,514 / 0 | 0.00 / 1.00 | 285.6 / 285.6 |
| fresh | following | 3,100 | 5.69 / 4.08 | 28.41 / 26.39 | 87.28 / 85.87 | 3.18 / 1.32 | 25.51 / 23.99 | 4,051,037 / 0 | 0.00 / 1.00 | 355.1 / 355.1 |

**The tail alone, cold 16 MiB, `max_hits_examined` 256, run `tail-index-tail-alone`** (29,400 tokens a mode, both modes 171 s, load 13.9 to 13.3, major page faults during 0); thread CPU time of one token, ms, scanned / indexed:

| class | token | n | CPU p50 | p95 | p99 | lookup p50 | lookup p95 | tail bytes scanned (mean) | tails answered by the index (mean) | page opens (mean) |
|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| rare | first | 400 | 2.72 / 0.03 | 6.83 / 4.63 | 7.32 / 5.17 | 1.77 / 0.02 | 2.22 / 0.03 | 4,191,954 / 0 | 0.00 / 1.00 | 0.0 / 0.0 |
| rare | following | 12,400 | 2.65 / 0.02 | 7.16 / 4.70 | 8.16 / 5.24 | 2.06 / 0.01 | 2.88 / 0.12 | 4,168,196 / 0 | 0.00 / 1.00 | 0.0 / 0.0 |
| rare_first | first | 400 | 3.28 / 0.02 | 6.56 / 4.34 | 7.24 / 5.14 | 1.73 / 0.01 | 2.21 / 0.02 | 4,191,954 / 0 | 0.00 / 1.00 | 0.0 / 0.0 |
| overwrite | first | 100 | 3.35 / 0.02 | 8.44 / 5.45 | 8.92 / 6.28 | 2.55 / 0.02 | 3.23 / 0.03 | 4,191,954 / 0 | 0.00 / 1.00 | 0.0 / 0.0 |
| overwrite | following | 3,100 | 2.61 / 0.01 | 7.91 / 5.14 | 8.81 / 6.03 | 2.10 / 0.01 | 2.92 / 0.09 | 4,155,073 / 0 | 0.00 / 1.00 | 0.0 / 0.0 |
| normal | first | 100 | 4.55 / 2.60 | 6.16 / 3.80 | 6.53 / 3.99 | 1.90 / 0.02 | 2.49 / 0.03 | 4,191,954 / 0 | 0.00 / 1.00 | 0.0 / 0.0 |
| normal | following | 3,100 | 4.01 / 2.48 | 5.95 / 3.68 | 6.44 / 3.87 | 1.76 / 0.02 | 2.42 / 0.06 | 4,170,363 / 0 | 0.00 / 1.00 | 0.0 / 0.0 |
| normal_first | first | 100 | 4.30 / 2.58 | 5.83 / 3.70 | 6.08 / 3.78 | 1.94 / 0.02 | 2.41 / 0.03 | 4,191,954 / 0 | 0.00 / 1.00 | 0.0 / 0.0 |
| common | first | 100 | 2.37 / 0.17 | 6.48 / 4.03 | 6.71 / 4.54 | 1.94 / 0.03 | 2.80 / 0.54 | 3,608,973 / 0 | 0.00 / 1.00 | 0.0 / 0.0 |
| common | following | 3,100 | 2.03 / 0.01 | 6.11 / 3.75 | 6.72 / 4.06 | 1.88 / 0.00 | 2.55 / 0.17 | 4,139,840 / 0 | 0.00 / 1.00 | 0.0 / 0.0 |
| common_first | first | 100 | 2.39 / 0.02 | 4.36 / 4.22 | 6.45 / 4.53 | 2.27 / 0.02 | 2.70 / 0.52 | 3,633,467 / 0 | 0.00 / 1.00 | 0.0 / 0.0 |
| miss | first | 100 | 2.43 / 0.01 | 6.35 / 4.67 | 8.88 / 5.54 | 2.31 / 0.01 | 3.21 / 0.24 | 3,986,192 / 0 | 0.00 / 1.00 | 0.0 / 0.0 |
| miss | following | 3,100 | 2.50 / 0.01 | 6.41 / 4.18 | 8.18 / 5.52 | 2.44 / 0.00 | 3.30 / 0.13 | 4,141,520 / 0 | 0.00 / 1.00 | 0.0 / 0.0 |
| fresh | first | 100 | 3.39 / 0.05 | 8.38 / 5.47 | 9.11 / 6.21 | 2.30 / 0.02 | 3.15 / 0.29 | 3,969,514 / 0 | 0.00 / 1.00 | 0.0 / 0.0 |
| fresh | following | 3,100 | 2.90 / 0.02 | 8.21 / 5.42 | 9.03 / 6.44 | 2.34 / 0.02 | 3.20 / 0.26 | 4,051,037 / 0 | 0.00 / 1.00 | 0.0 / 0.0 |

Every token's answer in the two modes (the examined hits, their source handles, the tied hits and their matched
lengths, p_csm, the step's outcome, counts, L_max and lam, and the followed token), and every case's verdict:

| run | arm | tokens compared | tokens identical | tokens differing (by field) | cases | cases differing | verdicts differing |
|---|---|--:|--:|---|--:|--:|--:|
| `tail-index-primary` | lz4 | 29,400 | 29,400 | none | 1,500 | 0 | 0 |
| `tail-index-tail-alone` | tail | 29,400 | 29,400 | none | 1,500 | 0 | 0 |

The derived index's one-time cost at attach (the tail opened without and with it, three times each, one thread):

| run | tail file bytes | derived index bytes | open without the index, ms (3 runs) | open with it, ms (3 runs) | build, ms (difference of the medians; CPU) | RssAnon growth, KiB |
|---|--:|--:|---|---|--:|--:|
| `tail-index-primary` | 4,222,674 | 8,017,088 | 0.5, 1.2, 0.3 | 448, 364, 293 | 363 (346) | 7,164 |
| `tail-index-tail-alone` | 4,222,674 | 8,017,088 | 0.5, 0.5, 0.6 | 397, 387, 401 | 396 (393) | 7,816 |

## 4. Where a token's time goes (means per token)

`of anchor calls that found none / some`: page opens inside `anchor_hits` calls that returned no occurrence, or at
least one; `of turn_bytes reads`: page opens of the engine's backward and continuation reads. The reader's own split
by where it spent the opens follows (range searches in segments without and with the cue, checks of candidates
against the text, `turn_bytes`).

**Means per token, lz4, cold 16 MiB, run `primary`** (load 20.0 to 18.4)

| class | token | hits examined | continuing | tied | mapped | page opens (p50 / p95 / max) | of anchor calls that found none | that found some | of turn_bytes reads | page hits | probes | segments probed | tail bytes scanned | share touching a page | share of logits changed | lookup p50 of tokens without a page open (n) |
|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| rare | first | 1.40 | 1.40 | 1.10 | 1.10 | 3.37 (3.00 / 8.00 / 33.0) | 0.00 | 3.37 | 0.00 | 2.29 | 2.96 | 35.0 | 4,191,954 | 0.93 | 1.00 | 1,683 (30) |
| rare | following | 55.1 | 55.1 | 1.07 | 1.07 | 94.1 (2.00 / 421 / 33,772) | 1.01 | 91.1 | 1.98 | 123 | 25.9 | 32.6 | 4,159,785 | 0.89 | 0.93 | 2,359 (5596) |
| rare_first | first | 1.40 | 1.40 | 1.40 | 1.40 | 3.37 (3.00 / 8.00 / 33.0) | 0.00 | 3.37 | 0.00 | 1.89 | 2.96 | 35.0 | 4,191,954 | 0.93 | 1.00 | 1,717 (30) |
| overwrite | first | 3.09 | 3.09 | 3.08 | 3.08 | 9.06 (4.00 / 34.0 / 51.0) | 0.00 | 9.03 | 0.03 | 8.13 | 6.75 | 35.0 | 4,191,954 | 1.00 | 1.00 | - (0) |
| overwrite | following | 57.7 | 57.6 | 1.16 | 1.16 | 189 (1.00 / 676 / 26,576) | 0.97 | 184 | 4.04 | 116 | 27.5 | 29.5 | 4,118,066 | 0.78 | 0.85 | 1,819 (1476) |
| normal | first | 236 | 236 | 5.33 | 5.33 | 297 (259 / 481 / 794) | 49.4 | 224 | 24.2 | 300 | 15.2 | 13.7 | 4,191,954 | 1.00 | 0.92 | - (0) |
| normal | following | 93.4 | 93.4 | 1.89 | 1.89 | 195 (0.00 / 491 / 28,175) | 1.54 | 189 | 3.71 | 251 | 21.4 | 26.6 | 4,134,803 | 0.63 | 0.64 | 1,645 (1805) |
| normal_first | first | 154 | 154 | 9.60 | 9.60 | 424 (259 / 1,973 / 2,024) | 261 | 138 | 24.2 | 230 | 20.3 | 21.7 | 4,191,954 | 0.92 | 0.60 | 1,963 (8) |
| common | first | 164 | 118 | 2.59 | 2.59 | 218 (115 / 1,172 / 1,398) | 16.2 | 180 | 21.5 | 67.5 | 16.8 | 14.7 | 3,608,973 | 0.81 | 0.69 | 216 (19) |
| common | following | 66.3 | 66.3 | 0.84 | 0.84 | 122 (0.00 / 528 / 16,993) | 1.40 | 116 | 4.88 | 119 | 16.6 | 28.3 | 4,132,601 | 0.45 | 0.46 | 1,481 (1999) |
| common_first | first | 94.8 | 48.7 | 2.55 | 2.55 | 128 (3.00 / 1,172 / 1,172) | 40.9 | 86.9 | 0.10 | 15.9 | 15.0 | 22.8 | 3,633,467 | 0.64 | 0.20 | 1,531 (36) |
| miss | first | 42.6 | 42.6 | 1.36 | 1.36 | 215 (2.00 / 606 / 9,597) | 56.7 | 156 | 1.47 | 45.2 | 12.1 | 30.9 | 3,986,192 | 0.57 | 0.23 | 1,940 (43) |
| miss | following | 28.1 | 28.0 | 0.92 | 0.92 | 243 (0.00 / 533 / 51,224) | 24.9 | 214 | 3.61 | 56.9 | 15.5 | 32.3 | 4,141,520 | 0.55 | 0.16 | 1,989 (1837) |
| fresh | first | 140 | 140 | 2.99 | 2.99 | 286 (151 / 1,357 / 2,922) | 13.2 | 253 | 19.4 | 141 | 26.2 | 20.1 | 3,969,514 | 0.89 | 0.77 | 1,338 (11) |
| fresh | following | 134 | 134 | 3.39 | 3.39 | 355 (39.0 / 1,238 / 46,514) | 16.8 | 327 | 11.4 | 240 | 35.7 | 21.7 | 4,051,037 | 0.92 | 0.77 | 1,864 (851) |

**Page opens by where the reader spent them, lz4, cold 16 MiB, run `primary-before-tail-index`** (means per token; load 16.3 to 15.8)

| class | token | page opens | range opens, segments without the cue | range opens, segments with it | verify opens (bytes before the anchor) | verify opens (past the key depth) | turn_bytes opens | key compares | candidates checked | plans: one probe / shifts / none / back window | segments empty without a page |
|---|---|--:|--:|--:|--:|--:|--:|--:|--:|---|--:|
| rare | first | 3.37 | 2.32 | 1.04 | 0.00 | 0.00 | 0.00 | 3.37 | 0.90 | 2.96 / 0.00 / 32.0 / 0.00 | 32.0 |
| rare | following | 94.1 | 26.0 | 20.1 | 46.0 | 0.00 | 1.98 | 89.8 | 116 | 13.5 / 3.06 / 15.9 / 0.18 | 19.5 |
| rare_first | first | 3.37 | 2.32 | 1.04 | 0.00 | 0.00 | 0.00 | 3.37 | 0.90 | 2.96 / 0.00 / 32.0 / 0.00 | 32.0 |
| overwrite | first | 9.06 | 5.87 | 3.16 | 0.00 | 0.00 | 0.03 | 9.19 | 2.58 | 6.75 / 0.00 / 28.2 / 0.00 | 28.2 |
| overwrite | following | 189 | 35.2 | 35.9 | 114 | 0.00 | 4.04 | 109 | 225 | 8.09 / 4.33 / 16.8 / 0.33 | 19.7 |
| normal | first | 297 | 21.7 | 86.0 | 165 | 0.00 | 24.2 | 108 | 238 | 11.9 / 1.10 / 0.75 / 0.00 | 0.75 |
| normal | following | 195 | 23.5 | 31.0 | 136 | 0.00 | 3.71 | 105 | 369 | 8.95 / 2.71 / 14.7 / 0.26 | 16.8 |
| normal_first | first | 424 | 62.4 | 60.1 | 277 | 0.00 | 24.2 | 125 | 370 | 11.4 / 2.90 / 7.39 / 0.00 | 7.39 |
| common | first | 218 | 38.5 | 49.8 | 108 | 0.00 | 21.5 | 93.0 | 336 | 9.75 / 2.11 / 2.85 / 0.03 | 2.85 |
| common | following | 122 | 15.1 | 36.5 | 65.4 | 0.00 | 4.88 | 83.4 | 131 | 4.78 / 2.72 / 20.6 / 0.20 | 22.0 |
| common_first | first | 128 | 40.9 | 11.3 | 75.6 | 0.00 | 0.10 | 55.4 | 283 | 2.96 / 3.96 / 15.9 / 0.00 | 15.9 |
| miss | first | 215 | 51.4 | 23.9 | 138 | 0.00 | 1.47 | 77.9 | 182 | 6.54 / 1.80 / 22.6 / 0.01 | 22.6 |
| miss | following | 243 | 27.5 | 23.9 | 188 | 0.00 | 3.61 | 75.4 | 496 | 6.21 / 2.41 / 23.6 / 0.11 | 25.9 |
| fresh | first | 286 | 47.2 | 66.5 | 152 | 0.00 | 19.4 | 119 | 280 | 11.2 / 4.30 / 4.43 / 0.13 | 4.43 |
| fresh | following | 355 | 37.4 | 76.3 | 230 | 0.00 | 11.4 | 180 | 487 | 11.1 / 5.28 / 4.87 / 0.50 | 7.92 |

**Means per token, lz4, warm 64 MiB, run `primary`** (load 22.7 to 17.9)

| class | token | hits examined | continuing | tied | mapped | page opens (p50 / p95 / max) | of anchor calls that found none | that found some | of turn_bytes reads | page hits | probes | segments probed | tail bytes scanned | share touching a page | share of logits changed | lookup p50 of tokens without a page open (n) |
|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| rare | first | 1.40 | 1.40 | 1.10 | 1.10 | 3.19 (3.00 / 8.00 / 29.0) | 0.00 | 3.19 | 0.00 | 2.47 | 2.96 | 35.0 | 4,191,954 | 0.93 | 1.00 | 1,730 (38) |
| rare | following | 55.1 | 55.1 | 1.07 | 1.07 | 83.5 (1.00 / 340 / 33,577) | 0.93 | 81.7 | 0.83 | 134 | 25.9 | 32.6 | 4,159,785 | 0.89 | 0.93 | 2,332 (5830) |
| rare_first | first | 1.40 | 1.40 | 1.40 | 1.40 | 0.57 (0.00 / 3.00 / 32.0) | 0.00 | 0.57 | 0.00 | 4.68 | 2.96 | 35.0 | 4,191,954 | 0.93 | 1.00 | 1,701 (341) |
| overwrite | first | 3.09 | 3.09 | 3.08 | 3.08 | 7.67 (4.00 / 31.0 / 50.0) | 0.00 | 7.65 | 0.02 | 9.52 | 6.75 | 35.0 | 4,191,954 | 1.00 | 1.00 | 2,293 (5) |
| overwrite | following | 57.7 | 57.6 | 1.16 | 1.16 | 173 (1.00 / 579 / 26,345) | 0.94 | 171 | 1.73 | 132 | 27.5 | 29.5 | 4,118,066 | 0.78 | 0.85 | 1,951 (1500) |
| normal | first | 236 | 236 | 5.33 | 5.33 | 286 (251 / 464 / 775) | 47.8 | 215 | 23.5 | 311 | 15.2 | 13.7 | 4,191,954 | 1.00 | 0.92 | - (0) |
| normal | following | 93.4 | 93.4 | 1.89 | 1.89 | 183 (0.00 / 444 / 27,575) | 1.45 | 179 | 1.89 | 263 | 21.4 | 26.6 | 4,134,803 | 0.63 | 0.64 | 2,387 (1816) |
| normal_first | first | 154 | 154 | 9.60 | 9.60 | 408 (247 / 1,915 / 1,968) | 253 | 132 | 23.0 | 246 | 20.3 | 21.7 | 4,191,954 | 0.92 | 0.60 | 2,771 (8) |
| common | first | 164 | 118 | 2.59 | 2.59 | 193 (88.0 / 952 / 1,382) | 15.3 | 160 | 17.6 | 92.4 | 16.8 | 14.7 | 3,608,973 | 0.81 | 0.69 | 316 (19) |
| common | following | 66.3 | 66.3 | 0.84 | 0.84 | 106 (0.00 / 469 / 16,787) | 1.33 | 102 | 2.58 | 135 | 16.6 | 28.3 | 4,132,601 | 0.45 | 0.46 | 2,571 (2040) |
| common_first | first | 94.8 | 48.7 | 2.55 | 2.55 | 58.9 (0.00 / 414 / 913) | 38.2 | 20.6 | 0.05 | 84.9 | 15.0 | 22.8 | 3,633,467 | 0.64 | 0.20 | 2,675 (52) |
| miss | first | 42.6 | 42.6 | 1.36 | 1.36 | 201 (1.00 / 554 / 9,314) | 51.8 | 148 | 1.10 | 59.0 | 12.1 | 30.9 | 3,986,192 | 0.57 | 0.23 | 2,469 (46) |
| miss | following | 28.1 | 28.0 | 0.92 | 0.92 | 229 (0.00 / 483 / 50,874) | 23.1 | 204 | 2.14 | 70.6 | 15.5 | 32.3 | 4,141,520 | 0.55 | 0.16 | 2,802 (1911) |
| fresh | first | 140 | 140 | 2.99 | 2.99 | 249 (138 / 1,225 / 2,614) | 12.7 | 225 | 11.3 | 178 | 26.2 | 20.1 | 3,969,514 | 0.89 | 0.77 | 1,381 (13) |
| fresh | following | 134 | 134 | 3.39 | 3.39 | 315 (26.0 / 1,030 / 46,187) | 15.5 | 294 | 5.10 | 281 | 35.7 | 21.7 | 4,051,037 | 0.92 | 0.77 | 2,762 (924) |

**By where the newest occurrence lies (lz4, run `primary`; total CPU and lookup, p50 / p95)**

| class | token | where | cold 16 MiB n | total | lookup |
|---|---|---|--:|--:|--:|
| rare | first | part | 200 | 4,877 / 6,333 | 1,788 / 2,302 |
| rare | first | tail | 200 | 4,801 / 6,081 | 1,790 / 2,345 |
| rare | following | part | 6,200 | 5,765 / 12,631 | 2,614 / 10,047 |
| rare | following | tail | 6,200 | 5,954 / 14,510 | 2,751 / 11,541 |
| rare_first | first | part | 200 | 4,964 / 6,168 | 1,853 / 2,394 |
| rare_first | first | tail | 200 | 4,940 / 6,184 | 1,849 / 2,350 |
| overwrite | first | part | 50 | 4,950 / 6,485 | 2,391 / 3,096 |
| overwrite | first | tail | 50 | 4,797 / 6,567 | 2,214 / 3,026 |
| overwrite | following | part | 1,550 | 4,692 / 16,896 | 2,100 / 13,841 |
| overwrite | following | tail | 1,550 | 5,314 / 15,998 | 2,409 / 13,441 |
| normal | first | part | 98 | 8,945 / 11,873 | 6,410 / 10,039 |
| normal | first | tail | 2 | 7,734 / 9,643 | 5,373 / 9,679 |
| normal | following | part | 3,038 | 4,431 / 12,745 | 2,086 / 10,089 |
| normal | following | tail | 62 | 1,786 / 14,156 | 1,773 / 11,868 |
| normal_first | first | part | 10 | 2,187 / 10,429 | 2,196 / 7,239 |
| normal_first | first | tail | 90 | 8,915 / 35,970 | 6,257 / 36,132 |
| common | first | part | 100 | 5,409 / 18,670 | 3,501 / 18,750 |
| common | following | part | 3,100 | 1,936 / 13,130 | 1,734 / 10,811 |
| common_first | first | tail | 100 | 2,301 / 17,199 | 1,944 / 17,252 |
| miss | first | none | 100 | 2,477 / 15,034 | 2,327 / 12,647 |
| miss | following | none | 3,100 | 2,356 / 15,097 | 2,284 / 12,654 |
| fresh | first | none | 100 | 6,941 / 26,052 | 4,401 / 23,920 |
| fresh | following | none | 3,100 | 5,567 / 27,284 | 3,113 / 25,912 |

## 5. Correctness (mismatches are findings)

The verdicts do not depend on the codec or the cache (the same engine decisions over the same bytes); they are
given from the full set with the codecs and the engine as shipped, the zstd-1 half runs and the reduced set at 256 (the sweep's
other points are in section 6).

| run | codec | cache | class | where | cases | mismatched | first token wrong | tokens agreeing / checked | newer won | older won | causes of the first disagreement |
|---|---|---|---|---|--:|--:|--:|--:|--:|--:|---|
| primary-before-tail-index | lz4 | cold 16 MiB | common | all | 82 | 79 | 34 | 313 / 2544 | - | - | beyond_max_hits_examined 63, not_found 15, unknown 1 |
| primary-before-tail-index | lz4 | cold 16 MiB | common | part | 82 | 79 | 34 | 313 / 2544 | - | - | beyond_max_hits_examined 63, not_found 15, unknown 1 |
| primary-before-tail-index | lz4 | cold 16 MiB | normal | all | 100 | 95 | 17 | 978 / 3023 | - | - | beyond_max_hits_examined 82, unknown 8, not_at_l_max 3, another_tie_won 1, model_token_won 1 |
| primary-before-tail-index | lz4 | cold 16 MiB | normal | part | 98 | 94 | 16 | 946 / 2959 | - | - | beyond_max_hits_examined 82, unknown 7, not_at_l_max 3, another_tie_won 1, model_token_won 1 |
| primary-before-tail-index | lz4 | cold 16 MiB | normal | tail | 2 | 1 | 1 | 32 / 64 | - | - | unknown 1 |
| primary-before-tail-index | lz4 | cold 16 MiB | overwrite | all | 100 | 48 | 0 | 2425 / 3119 | 100 | 0 | beyond_max_hits_examined 48 |
| primary-before-tail-index | lz4 | cold 16 MiB | overwrite | part | 50 | 39 | 0 | 980 / 1560 | 50 | 0 | beyond_max_hits_examined 39 |
| primary-before-tail-index | lz4 | cold 16 MiB | overwrite | tail | 50 | 9 | 0 | 1445 / 1559 | 50 | 0 | beyond_max_hits_examined 9 |
| primary-before-tail-index | lz4 | cold 16 MiB | rare | all | 400 | 139 | 0 | 11584 / 12621 | - | - | beyond_max_hits_examined 139 |
| primary-before-tail-index | lz4 | cold 16 MiB | rare | part | 200 | 124 | 0 | 5393 / 6290 | - | - | beyond_max_hits_examined 124 |
| primary-before-tail-index | lz4 | cold 16 MiB | rare | tail | 200 | 15 | 0 | 6191 / 6331 | - | - | beyond_max_hits_examined 15 |
| primary-before-tail-index | lz4 | cold 16 MiB | rare_first | all | 400 | 400 | 400 | 0 / 400 | - | - | model_token_won 400 |
| primary-before-tail-index | lz4 | cold 16 MiB | rare_first | part | 200 | 200 | 200 | 0 / 200 | - | - | model_token_won 200 |
| primary-before-tail-index | lz4 | cold 16 MiB | rare_first | tail | 200 | 200 | 200 | 0 / 200 | - | - | model_token_won 200 |
| zstd-half-set | zstd | cold 16 MiB | common | all | 41 | 38 | 15 | 204 / 1281 | - | - | beyond_max_hits_examined 30, not_found 8 |
| zstd-half-set | zstd | cold 16 MiB | common | part | 41 | 38 | 15 | 204 / 1281 | - | - | beyond_max_hits_examined 30, not_found 8 |
| zstd-half-set | zstd | cold 16 MiB | normal | all | 50 | 47 | 8 | 524 / 1524 | - | - | beyond_max_hits_examined 41, unknown 4, model_token_won 1, not_at_l_max 1 |
| zstd-half-set | zstd | cold 16 MiB | normal | part | 49 | 46 | 7 | 524 / 1492 | - | - | beyond_max_hits_examined 41, unknown 3, model_token_won 1, not_at_l_max 1 |
| zstd-half-set | zstd | cold 16 MiB | normal | tail | 1 | 1 | 1 | 0 / 32 | - | - | unknown 1 |
| zstd-half-set | zstd | cold 16 MiB | overwrite | all | 50 | 24 | 0 | 1229 / 1543 | 50 | 0 | beyond_max_hits_examined 24 |
| zstd-half-set | zstd | cold 16 MiB | overwrite | part | 25 | 19 | 0 | 501 / 760 | 25 | 0 | beyond_max_hits_examined 19 |
| zstd-half-set | zstd | cold 16 MiB | overwrite | tail | 25 | 5 | 0 | 728 / 783 | 25 | 0 | beyond_max_hits_examined 5 |
| zstd-half-set | zstd | cold 16 MiB | rare | all | 200 | 75 | 0 | 5799 / 6339 | - | - | beyond_max_hits_examined 75 |
| zstd-half-set | zstd | cold 16 MiB | rare | part | 100 | 64 | 0 | 2720 / 3155 | - | - | beyond_max_hits_examined 64 |
| zstd-half-set | zstd | cold 16 MiB | rare | tail | 100 | 11 | 0 | 3079 / 3184 | - | - | beyond_max_hits_examined 11 |
| zstd-half-set | zstd | cold 16 MiB | rare_first | all | 200 | 200 | 200 | 0 / 200 | - | - | model_token_won 200 |
| zstd-half-set | zstd | cold 16 MiB | rare_first | part | 100 | 100 | 100 | 0 / 100 | - | - | model_token_won 100 |
| zstd-half-set | zstd | cold 16 MiB | rare_first | tail | 100 | 100 | 100 | 0 / 100 | - | - | model_token_won 100 |
| sweep | lz4 | cold 16 MiB | common | all | 31 | 29 | 13 | 137 / 992 | - | - | beyond_max_hits_examined 22, not_found 7 |
| sweep | lz4 | cold 16 MiB | common | part | 31 | 29 | 13 | 137 / 992 | - | - | beyond_max_hits_examined 22, not_found 7 |
| sweep | lz4 | cold 16 MiB | normal | all | 10 | 9 | 2 | 113 / 278 | - | - | beyond_max_hits_examined 9 |
| sweep | lz4 | cold 16 MiB | normal | part | 10 | 9 | 2 | 113 / 278 | - | - | beyond_max_hits_examined 9 |
| sweep | lz4 | cold 16 MiB | overwrite | all | 10 | 7 | 0 | 223 / 303 | 10 | 0 | beyond_max_hits_examined 7 |
| sweep | lz4 | cold 16 MiB | overwrite | part | 5 | 5 | 0 | 97 / 160 | 5 | 0 | beyond_max_hits_examined 5 |
| sweep | lz4 | cold 16 MiB | overwrite | tail | 5 | 2 | 0 | 126 / 143 | 5 | 0 | beyond_max_hits_examined 2 |
| sweep | lz4 | cold 16 MiB | rare | all | 16 | 6 | 0 | 467 / 512 | - | - | beyond_max_hits_examined 6 |
| sweep | lz4 | cold 16 MiB | rare | part | 8 | 5 | 0 | 227 / 256 | - | - | beyond_max_hits_examined 5 |
| sweep | lz4 | cold 16 MiB | rare | tail | 8 | 1 | 0 | 240 / 256 | - | - | beyond_max_hits_examined 1 |
| sweep | lz4 | cold 16 MiB | rare_first | all | 300 | 300 | 300 | 0 / 300 | - | - | model_token_won 300 |
| sweep | lz4 | cold 16 MiB | rare_first | part | 150 | 150 | 150 | 0 / 150 | - | - | model_token_won 150 |
| sweep | lz4 | cold 16 MiB | rare_first | tail | 150 | 150 | 150 | 0 / 150 | - | - | model_token_won 150 |
| zstd-half-set-lookup-before-reductions | zstd | cold 16 MiB | common | all | 41 | 38 | 15 | 204 / 1281 | - | - | beyond_max_hits_examined 30, not_found 8 |
| zstd-half-set-lookup-before-reductions | zstd | cold 16 MiB | common | part | 41 | 38 | 15 | 204 / 1281 | - | - | beyond_max_hits_examined 30, not_found 8 |
| zstd-half-set-lookup-before-reductions | zstd | cold 16 MiB | normal | all | 50 | 47 | 8 | 524 / 1524 | - | - | beyond_max_hits_examined 41, unknown 4, model_token_won 1, not_at_l_max 1 |
| zstd-half-set-lookup-before-reductions | zstd | cold 16 MiB | normal | part | 49 | 46 | 7 | 524 / 1492 | - | - | beyond_max_hits_examined 41, unknown 3, model_token_won 1, not_at_l_max 1 |
| zstd-half-set-lookup-before-reductions | zstd | cold 16 MiB | normal | tail | 1 | 1 | 1 | 0 / 32 | - | - | unknown 1 |
| zstd-half-set-lookup-before-reductions | zstd | cold 16 MiB | overwrite | all | 50 | 24 | 0 | 1229 / 1543 | 50 | 0 | beyond_max_hits_examined 24 |
| zstd-half-set-lookup-before-reductions | zstd | cold 16 MiB | overwrite | part | 25 | 19 | 0 | 501 / 760 | 25 | 0 | beyond_max_hits_examined 19 |
| zstd-half-set-lookup-before-reductions | zstd | cold 16 MiB | overwrite | tail | 25 | 5 | 0 | 728 / 783 | 25 | 0 | beyond_max_hits_examined 5 |
| zstd-half-set-lookup-before-reductions | zstd | cold 16 MiB | rare | all | 200 | 75 | 0 | 5799 / 6339 | - | - | beyond_max_hits_examined 75 |
| zstd-half-set-lookup-before-reductions | zstd | cold 16 MiB | rare | part | 100 | 64 | 0 | 2720 / 3155 | - | - | beyond_max_hits_examined 64 |
| zstd-half-set-lookup-before-reductions | zstd | cold 16 MiB | rare | tail | 100 | 11 | 0 | 3079 / 3184 | - | - | beyond_max_hits_examined 11 |
| zstd-half-set-lookup-before-reductions | zstd | cold 16 MiB | rare_first | all | 200 | 200 | 200 | 0 / 200 | - | - | model_token_won 200 |
| zstd-half-set-lookup-before-reductions | zstd | cold 16 MiB | rare_first | part | 100 | 100 | 100 | 0 / 100 | - | - | model_token_won 100 |
| zstd-half-set-lookup-before-reductions | zstd | cold 16 MiB | rare_first | tail | 100 | 100 | 100 | 0 / 100 | - | - | model_token_won 100 |

## 6. The price list of max_hits_examined (LZ4, cold 16 MiB, the reduced set)

The worst class at 256, cold 16 MiB (highest total CPU p95): **normal_first (first token)**.

Run `sweep`.

**normal_first (first token), cold 16 MiB, lz4, reduced set**

| max_hits_examined | n | total wall p50 | p95 | p99 | max | total CPU p50 | p95 | p99 | max | lookup p50 | p95 | p99 | max | hits examined | page opens | mismatched cases | load |
|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| 16 | 160 | 7,153 | 49,679 | 54,175 | 54,904 | 6,952 | 49,247 | 53,046 | 53,710 | 3,098 | 49,677 | 54,173 | 54,903 | 9.60 | 287 | - | 16.1 |
| 64 | 160 | 8,777 | 51,340 | 54,176 | 64,918 | 8,565 | 50,171 | 53,211 | 53,292 | 4,309 | 51,338 | 54,175 | 64,916 | 38.4 | 316 | - | 15.7 |
| 256 | 160 | 13,709 | 49,686 | 54,509 | 60,218 | 13,614 | 49,049 | 50,679 | 51,075 | 9,238 | 49,685 | 54,508 | 60,217 | 154 | 438 | - | 15.6 |
| 512 | 160 | 13,049 | 32,636 | 41,966 | 43,903 | 12,993 | 32,499 | 41,784 | 43,705 | 10,513 | 32,634 | 41,964 | 43,902 | 296 | 584 | - | 14.8 |
| 1,024 | 160 | 21,027 | 50,018 | 54,432 | 54,709 | 20,932 | 49,806 | 54,186 | 54,467 | 17,604 | 48,583 | 50,531 | 50,943 | 464 | 862 | - | 12.8 |
| 2,048 | 160 | 22,168 | 70,283 | 91,618 | 91,702 | 22,065 | 69,945 | 91,189 | 91,268 | 18,414 | 66,420 | 86,984 | 87,377 | 590 | 1,118 | - | 14.6 |
| 4,096 | 160 | 18,887 | 66,565 | 92,425 | 97,512 | 18,824 | 66,269 | 91,977 | 97,046 | 15,924 | 63,829 | 88,693 | 92,940 | 640 | 1,176 | - | 13.3 |
| 16,384 | 160 | 20,974 | 79,421 | 92,523 | 94,994 | 20,294 | 79,045 | 92,102 | 94,482 | 17,767 | 75,761 | 88,738 | 90,636 | 640 | 1,176 | - | 13.0 |

**rare (first token), cold 16 MiB, lz4, reduced set**

| max_hits_examined | n | total wall p50 | p95 | p99 | max | total CPU p50 | p95 | p99 | max | lookup p50 | p95 | p99 | max | hits examined | page opens | mismatched cases | load |
|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| 16 | 16 | 5,544 | 7,453 | 7,453 | 7,453 | 5,521 | 7,413 | 7,413 | 7,413 | 2,038 | 2,297 | 2,297 | 2,297 | 1.38 | 2.94 | 14/16 | 16.1 |
| 64 | 16 | 5,450 | 6,436 | 6,436 | 6,436 | 5,426 | 5,851 | 5,851 | 5,851 | 1,948 | 2,162 | 2,162 | 2,162 | 1.38 | 2.94 | 10/16 | 15.7 |
| 256 | 16 | 5,940 | 6,643 | 6,643 | 6,643 | 5,919 | 6,616 | 6,616 | 6,616 | 2,171 | 2,605 | 2,605 | 2,605 | 1.38 | 2.94 | 6/16 | 15.6 |
| 512 | 16 | 3,500 | 4,135 | 4,135 | 4,135 | 3,490 | 4,128 | 4,128 | 4,128 | 1,345 | 1,621 | 1,621 | 1,621 | 1.38 | 2.94 | 5/16 | 14.8 |
| 1,024 | 16 | 4,116 | 5,629 | 5,629 | 5,629 | 4,104 | 5,608 | 5,608 | 5,608 | 1,511 | 2,276 | 2,276 | 2,276 | 1.38 | 2.94 | 3/16 | 12.8 |
| 2,048 | 16 | 5,926 | 7,720 | 7,720 | 7,720 | 5,901 | 7,690 | 7,690 | 7,690 | 2,215 | 2,853 | 2,853 | 2,853 | 1.38 | 2.94 | 3/16 | 14.6 |
| 4,096 | 16 | 4,442 | 6,040 | 6,040 | 6,040 | 4,433 | 6,017 | 6,017 | 6,017 | 1,745 | 2,381 | 2,381 | 2,381 | 1.38 | 2.94 | 3/16 | 13.3 |
| 16,384 | 16 | 3,741 | 6,676 | 6,676 | 6,676 | 3,732 | 6,648 | 6,648 | 6,648 | 1,430 | 2,539 | 2,539 | 2,539 | 1.38 | 2.94 | 1/16 | 13.0 |

**rare (following token), cold 16 MiB, lz4, reduced set**

| max_hits_examined | n | total wall p50 | p95 | p99 | max | total CPU p50 | p95 | p99 | max | lookup p50 | p95 | p99 | max | hits examined | page opens | mismatched cases | load |
|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| 16 | 496 | 4,097 | 8,738 | 16,531 | 22,528 | 4,068 | 8,695 | 16,450 | 22,290 | 2,134 | 5,325 | 13,990 | 18,639 | 3.55 | 24.2 | 14/16 | 16.1 |
| 64 | 496 | 5,370 | 9,568 | 18,953 | 25,815 | 5,350 | 8,895 | 18,874 | 25,703 | 2,391 | 6,062 | 15,186 | 22,637 | 12.3 | 29.7 | 10/16 | 15.7 |
| 256 | 496 | 7,222 | 16,131 | 45,246 | 257,021 | 7,195 | 16,008 | 45,041 | 255,846 | 3,227 | 12,771 | 41,030 | 253,102 | 56.1 | 107 | 6/16 | 15.6 |
| 512 | 496 | 4,472 | 13,129 | 47,860 | 71,031 | 4,449 | 13,088 | 47,645 | 70,684 | 2,189 | 10,664 | 44,800 | 68,880 | 78.5 | 119 | 5/16 | 14.8 |
| 1,024 | 496 | 6,043 | 26,357 | 67,145 | 98,293 | 6,021 | 26,214 | 66,781 | 97,777 | 2,790 | 23,333 | 64,072 | 94,820 | 139 | 176 | 3/16 | 12.8 |
| 2,048 | 496 | 7,783 | 40,022 | 108,446 | 172,973 | 7,706 | 39,665 | 107,907 | 140,110 | 3,549 | 35,807 | 104,515 | 169,020 | 207 | 224 | 3/16 | 14.6 |
| 4,096 | 496 | 6,176 | 59,662 | 114,254 | 221,375 | 6,084 | 59,375 | 113,782 | 217,630 | 2,980 | 55,583 | 111,513 | 218,757 | 332 | 377 | 3/16 | 13.3 |
| 16,384 | 496 | 5,194 | 93,409 | 216,908 | 737,246 | 5,172 | 92,970 | 215,968 | 734,112 | 2,528 | 89,520 | 214,625 | 734,753 | 805 | 712 | 1/16 | 13.0 |

## 7. LZ4 against zstd-1 (zstd-1 arm: Linux) on the same 14,700 tokens (the LZ4 cells are the primary's tokens of the half set's cases)

The lookup before its tail index (zstd-1 cold 16 MiB only):

| class | token | cache | lz4 total CPU p50 / p95 | zstd total CPU p50 / p95 | lz4 lookup p50 / p95 | zstd lookup p50 / p95 | lz4 page opens | zstd page opens |
|---|---|---|--:|--:|--:|--:|--:|--:|
| rare | first | cold 16 MiB | 4,884 / 5,972 | 6,622 / 7,807 | 1,781 / 2,275 | 2,406 / 2,776 | 3.40 | 3.40 |
| rare | following | cold 16 MiB | 5,925 / 13,284 | 7,974 / 24,819 | 2,703 / 10,340 | 3,538 / 22,024 | 100 | 100 |
| rare_first | first | cold 16 MiB | 4,940 / 6,083 | 6,613 / 7,911 | 1,827 / 2,319 | 2,424 / 2,954 | 3.40 | 3.40 |
| overwrite | first | cold 16 MiB | 4,950 / 6,495 | 6,018 / 8,481 | 2,336 / 3,223 | 2,890 / 4,567 | 9.70 | 9.70 |
| overwrite | following | cold 16 MiB | 5,160 / 20,250 | 6,329 / 34,628 | 2,291 / 17,399 | 2,748 / 30,612 | 188 | 188 |
| normal | first | cold 16 MiB | 8,995 / 12,271 | 18,658 / 24,554 | 6,528 / 9,679 | 14,539 / 23,870 | 297 | 297 |
| normal | following | cold 16 MiB | 4,521 / 12,642 | 6,924 / 26,524 | 2,150 / 9,883 | 3,090 / 22,816 | 164 | 164 |
| normal_first | first | cold 16 MiB | 8,810 / 35,970 | 13,504 / 80,975 | 6,155 / 36,132 | 10,919 / 81,349 | 419 | 419 |
| common | first | cold 16 MiB | 5,704 / 23,809 | 8,260 / 49,709 | 3,834 / 21,412 | 5,802 / 49,938 | 240 | 240 |
| common | following | cold 16 MiB | 1,812 / 13,088 | 2,339 / 24,241 | 1,736 / 10,568 | 2,251 / 21,211 | 128 | 128 |
| common_first | first | cold 16 MiB | 2,191 / 17,199 | 2,774 / 37,009 | 1,997 / 17,252 | 2,367 / 37,151 | 98.4 | 98.4 |
| miss | first | cold 16 MiB | 2,477 / 12,603 | 3,153 / 33,486 | 2,401 / 12,647 | 2,995 / 34,902 | 141 | 141 |
| miss | following | cold 16 MiB | 2,382 / 12,842 | 3,034 / 24,634 | 2,306 / 11,161 | 2,986 / 24,084 | 172 | 172 |
| fresh | first | cold 16 MiB | 7,115 / 21,081 | 9,998 / 30,046 | 4,474 / 17,033 | 7,477 / 26,901 | 196 | 196 |
| fresh | following | cold 16 MiB | 5,873 / 27,819 | 7,805 / 51,455 | 3,185 / 25,369 | 4,240 / 49,168 | 273 | 273 |

The lookup before its page-open reductions:

| class | token | cache | lz4 total CPU p50 / p95 | zstd total CPU p50 / p95 | lz4 lookup p50 / p95 | zstd lookup p50 / p95 | lz4 page opens | zstd page opens |
|---|---|---|--:|--:|--:|--:|--:|--:|
| rare | first | cold 16 MiB | 5,368 / 6,376 | 5,663 / 7,083 | 1,978 / 2,681 | 2,235 / 3,018 | 8.48 | 8.48 |
| rare | following | cold 16 MiB | 6,500 / 18,087 | 6,739 / 28,181 | 2,872 / 15,321 | 3,002 / 25,477 | 174 | 174 |
| rare_first | first | cold 16 MiB | 5,662 / 6,687 | 5,843 / 7,421 | 2,070 / 2,791 | 2,307 / 3,039 | 8.48 | 8.48 |
| overwrite | first | cold 16 MiB | 5,619 / 7,205 | 6,408 / 8,562 | 2,534 / 3,842 | 2,931 / 4,312 | 10.5 | 10.5 |
| overwrite | following | cold 16 MiB | 6,133 / 24,035 | 6,622 / 44,269 | 2,618 / 21,533 | 2,814 / 41,365 | 291 | 291 |
| normal | first | cold 16 MiB | 11,519 / 14,826 | 17,646 / 23,846 | 8,096 / 11,745 | 14,059 / 24,066 | 297 | 297 |
| normal | following | cold 16 MiB | 5,783 / 18,021 | 6,603 / 30,658 | 2,527 / 15,004 | 2,902 / 27,540 | 243 | 243 |
| normal_first | first | cold 16 MiB | 12,023 / 44,281 | 16,805 / 85,113 | 8,296 / 44,452 | 13,335 / 85,785 | 442 | 442 |
| common | first | cold 16 MiB | 7,202 / 26,446 | 10,082 / 55,775 | 4,598 / 26,539 | 7,553 / 51,709 | 244 | 244 |
| common | following | cold 16 MiB | 2,303 / 19,730 | 2,449 / 30,455 | 2,210 / 16,333 | 2,282 / 27,239 | 175 | 175 |
| common_first | first | cold 16 MiB | 2,435 / 18,952 | 3,567 / 35,423 | 1,916 / 19,018 | 2,815 / 35,561 | 118 | 118 |
| miss | first | cold 16 MiB | 2,181 / 29,286 | 2,842 / 54,298 | 2,149 / 29,416 | 2,587 / 54,554 | 183 | 183 |
| miss | following | cold 16 MiB | 2,112 / 13,324 | 2,336 / 21,401 | 2,035 / 11,313 | 2,248 / 20,988 | 229 | 229 |
| fresh | first | cold 16 MiB | 8,218 / 34,934 | 11,703 / 47,614 | 5,687 / 31,363 | 9,136 / 45,180 | 296 | 296 |
| fresh | following | cold 16 MiB | 6,786 / 39,532 | 7,811 / 66,391 | 3,542 / 36,610 | 4,204 / 62,550 | 425 | 425 |
| rare | first | warm 64 MiB | 5,486 / 6,650 | 6,029 / 7,677 | 2,045 / 2,681 | 2,370 / 2,939 | 8.14 | 8.14 |
| rare | following | warm 64 MiB | 6,445 / 17,739 | 7,085 / 27,518 | 2,863 / 15,014 | 3,100 / 24,076 | 162 | 162 |
| rare_first | first | warm 64 MiB | 5,354 / 6,417 | 5,942 / 7,294 | 1,951 / 2,497 | 2,144 / 2,669 | 2.67 | 2.67 |
| overwrite | first | warm 64 MiB | 6,486 / 7,543 | 6,977 / 8,702 | 2,843 / 3,615 | 3,128 / 4,769 | 9.80 | 9.78 |
| overwrite | following | warm 64 MiB | 6,529 / 23,913 | 6,872 / 38,013 | 2,811 / 20,470 | 2,881 / 34,424 | 267 | 267 |
| normal | first | warm 64 MiB | 12,920 / 16,707 | 16,843 / 21,317 | 9,023 / 12,995 | 13,008 / 21,451 | 285 | 285 |
| normal | following | warm 64 MiB | 6,613 / 19,387 | 6,461 / 28,418 | 2,956 / 15,943 | 2,773 / 25,269 | 233 | 233 |
| normal_first | first | warm 64 MiB | 12,742 / 48,169 | 16,374 / 77,736 | 8,463 / 48,643 | 12,389 / 78,274 | 427 | 427 |
| common | first | warm 64 MiB | 6,400 / 27,826 | 10,754 / 41,124 | 4,271 / 27,952 | 7,427 / 41,347 | 218 | 218 |
| common | following | warm 64 MiB | 2,338 / 16,107 | 2,471 / 28,876 | 2,150 / 13,066 | 2,375 / 25,415 | 153 | 153 |
| common_first | first | warm 64 MiB | 2,536 / 12,198 | 3,047 / 19,544 | 2,216 / 12,254 | 2,629 / 19,651 | 59.9 | 64.9 |
| miss | first | warm 64 MiB | 2,608 / 21,435 | 3,003 / 44,771 | 2,361 / 21,516 | 2,842 / 45,013 | 164 | 164 |
| miss | following | warm 64 MiB | 2,243 / 13,825 | 2,742 / 22,357 | 2,141 / 11,183 | 2,691 / 20,125 | 213 | 213 |
| fresh | first | warm 64 MiB | 6,708 / 36,460 | 8,441 / 45,427 | 5,507 / 33,197 | 6,833 / 42,184 | 246 | 246 |
| fresh | following | warm 64 MiB | 5,902 / 30,712 | 5,826 / 45,546 | 2,984 / 27,942 | 2,963 / 42,921 | 374 | 375 |

## 8. Packed against dense (form B), and the tail alone (the reduced set, cold 16 MiB, the lookup before its tail index)

| class | token | LZ4 (the lookup before its tail index) total CPU p50 / p95 | LZ4 (the lookup before its tail index) lookup p50 / p95 | dense (the lookup before its tail index) total CPU p50 / p95 | dense (the lookup before its tail index) lookup p50 / p95 | tail alone (the lookup before its tail index) total CPU p50 / p95 | tail alone (the lookup before its tail index) lookup p50 / p95 |
|---|---|--:|--:|--:|--:|--:|--:|
| rare | first | 5,919 / 6,616 | 2,171 / 2,605 | 5,964 / 12,683 | 1,945 / 4,684 | 2,032 / 8,800 | 1,906 / 3,231 |
| rare | following | 7,195 / 16,008 | 3,227 / 12,771 | 6,412 / 8,107 | 2,746 / 4,020 | 2,382 / 7,561 | 2,296 / 2,916 |
| rare_first | first | 6,277 / 8,005 | 2,271 / 3,232 | 5,721 / 6,931 | 2,034 / 2,470 | 2,656 / 6,887 | 1,967 / 2,144 |
| overwrite | first | 7,603 / 9,185 | 3,244 / 3,959 | 5,025 / 6,484 | 2,097 / 2,919 | 3,029 / 8,142 | 2,709 / 3,148 |
| overwrite | following | 8,171 / 27,194 | 3,616 / 23,588 | 5,354 / 6,833 | 2,274 / 3,586 | 3,000 / 7,347 | 2,216 / 2,759 |
| normal | first | 13,849 / 15,505 | 9,835 / 10,361 | 6,923 / 7,867 | 3,168 / 3,983 | 4,482 / 6,635 | 1,940 / 2,876 |
| normal | following | 7,903 / 18,662 | 3,647 / 13,653 | 6,343 / 8,723 | 2,851 / 4,135 | 4,153 / 5,999 | 1,748 / 2,535 |
| normal_first | first | 13,614 / 49,049 | 9,238 / 49,685 | 6,346 / 8,175 | 2,979 / 5,342 | 3,905 / 5,263 | 1,731 / 2,245 |
| common | first | 6,170 / 29,043 | 4,730 / 29,178 | 4,311 / 7,045 | 2,681 / 3,981 | 2,450 / 6,631 | 1,914 / 2,674 |
| common | following | 2,354 / 15,380 | 2,230 / 12,381 | 2,401 / 7,815 | 2,349 / 3,754 | 2,037 / 6,177 | 1,996 / 2,656 |
| common_first | first | 2,893 / 20,251 | 2,566 / 20,393 | 2,235 / 4,004 | 2,069 / 3,037 | 1,873 / 3,511 | 1,767 / 2,192 |
| miss | first | 2,779 / 26,088 | 2,326 / 26,218 | 2,182 / 5,590 | 2,062 / 4,510 | 1,728 / 2,774 | 1,661 / 1,911 |
| miss | following | 2,339 / 11,793 | 2,259 / 10,159 | 2,187 / 5,797 | 2,136 / 2,955 | 1,760 / 4,177 | 1,735 / 2,290 |
| fresh | first | 2,732 / 8,697 | 2,289 / 6,396 | 2,070 / 5,622 | 1,785 / 2,353 | 1,869 / 6,155 | 1,759 / 2,463 |
| fresh | following | 5,601 / 23,750 | 3,052 / 21,562 | 5,323 / 7,243 | 2,350 / 4,165 | 4,234 / 6,150 | 2,028 / 2,695 |

| arm | load at start | mapped bytes | RssShmem at end (KiB) | VmHWM (KiB) |
|---|--:|--:|--:|--:|
| LZ4 (the lookup before its tail index) | 15.6 | 5,459,911,058 | 5,332,008 | 5,451,172 |
| dense (the lookup before its tail index) | 17.9 | 6,636,547,090 | 6,481,072 | 6,587,384 |
| tail alone (the lookup before its tail index) | 13.3 | 4,222,674 | 4,124 | 159,568 |

## 9. The opened-page cache from 16 MiB to 1 GiB (LZ4, warm, miss and normal)

Run `cache` (the lookup before its tail index).

| cache | class | token | n | page cache hit rate | page opens mean | lookup p50 | p95 | p99 | total CPU p50 | p95 | p99 | load |
|---|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| 1,024 pages (16 MiB) | miss | first | 40 | 0.410 (all) | 170 | 2,582 | 18,034 | 56,006 | 2,634 | 17,954 | 59,114 | 17.3 |
| 1,024 pages (16 MiB) | miss | following | 1,240 | 0.410 (all) | 181 | 2,630 | 13,685 | 49,376 | 2,689 | 16,332 | 53,153 | 17.3 |
| 1,024 pages (16 MiB) | normal | first | 20 | 0.410 (all) | 278 | 7,697 | 10,273 | 11,575 | 10,860 | 11,675 | 13,420 | 17.3 |
| 1,024 pages (16 MiB) | normal | following | 620 | 0.410 (all) | 178 | 2,777 | 15,304 | 64,656 | 5,962 | 18,462 | 67,435 | 17.3 |
| 4,096 pages (64 MiB) | miss | first | 40 | 0.462 (all) | 154 | 2,470 | 14,821 | 48,533 | 2,829 | 14,776 | 48,599 | 15.4 |
| 4,096 pages (64 MiB) | miss | following | 1,240 | 0.462 (all) | 166 | 2,373 | 12,282 | 50,964 | 2,442 | 13,001 | 48,641 | 15.4 |
| 4,096 pages (64 MiB) | normal | first | 20 | 0.462 (all) | 268 | 8,091 | 12,737 | 14,959 | 11,252 | 12,692 | 13,913 | 15.4 |
| 4,096 pages (64 MiB) | normal | following | 620 | 0.462 (all) | 161 | 2,914 | 21,539 | 68,154 | 6,172 | 19,442 | 69,354 | 15.4 |
| 16,384 pages (256 MiB) | miss | first | 40 | 0.539 (all) | 114 | 2,043 | 13,782 | 34,273 | 2,079 | 13,695 | 37,070 | 17.9 |
| 16,384 pages (256 MiB) | miss | following | 1,240 | 0.539 (all) | 142 | 2,143 | 9,727 | 33,617 | 2,229 | 11,024 | 36,535 | 17.9 |
| 16,384 pages (256 MiB) | normal | first | 20 | 0.539 (all) | 222 | 7,410 | 8,473 | 11,762 | 10,545 | 12,981 | 16,592 | 17.9 |
| 16,384 pages (256 MiB) | normal | following | 620 | 0.539 (all) | 139 | 2,830 | 14,745 | 59,156 | 6,223 | 17,879 | 62,369 | 17.9 |
| 65,536 pages (1024 MiB) | miss | first | 40 | 0.775 (all) | 61.1 | 2,627 | 11,273 | 22,505 | 2,679 | 11,238 | 26,070 | 18.5 |
| 65,536 pages (1024 MiB) | miss | following | 1,240 | 0.775 (all) | 67.5 | 2,681 | 7,067 | 24,232 | 2,752 | 9,537 | 27,727 | 18.5 |
| 65,536 pages (1024 MiB) | normal | first | 20 | 0.775 (all) | 95.2 | 4,268 | 5,538 | 5,556 | 7,129 | 8,894 | 9,046 | 18.5 |
| 65,536 pages (1024 MiB) | normal | following | 620 | 0.775 (all) | 72.1 | 2,369 | 8,909 | 32,793 | 5,191 | 11,720 | 35,553 | 18.5 |

## 10. opt-level 3 (`release-index`) against "z" (`release`, the shipping profile) (LZ4, cold 16 MiB, the reduced set)

| class | token | cache | opt 3 total CPU p50 / p95 | opt z total CPU p50 / p95 | ratio z/3 CPU p50 | CPU p95 | wall p50 | lookup p50 | mix p50 | load 3 / z |
|---|---|---|--:|--:|--:|--:|--:|--:|--:|--:|
| rare | first | cold 16 MiB | 5,919 / 6,616 | 7,074 / 7,399 | 1.20 | 1.12 | 1.20 | 1.23 | 1.19 | 15.6 / 13.9 |
| rare | following | cold 16 MiB | 7,195 / 16,008 | 8,549 / 35,346 | 1.19 | 2.21 | 1.20 | 1.25 | 1.15 | 15.6 / 13.9 |
| rare_first | first | cold 16 MiB | 6,277 / 8,005 | 5,847 / 6,990 | 0.93 | 0.87 | 0.93 | 0.98 | 0.92 | 15.6 / 13.9 |
| overwrite | first | cold 16 MiB | 7,603 / 9,185 | 7,149 / 9,352 | 0.94 | 1.02 | 0.90 | 0.97 | 0.86 | 15.6 / 13.9 |
| overwrite | following | cold 16 MiB | 8,171 / 27,194 | 7,954 / 52,607 | 0.97 | 1.93 | 0.97 | 1.06 | 0.94 | 15.6 / 13.9 |
| normal | first | cold 16 MiB | 13,849 / 15,505 | 21,042 / 23,286 | 1.52 | 1.50 | 1.51 | 1.72 | 0.95 | 15.6 / 13.9 |
| normal | following | cold 16 MiB | 7,903 / 18,662 | 8,029 / 26,237 | 1.02 | 1.41 | 1.01 | 1.05 | 0.98 | 15.6 / 13.9 |
| normal_first | first | cold 16 MiB | 13,614 / 49,049 | 21,728 / 107,110 | 1.60 | 2.18 | 1.59 | 1.84 | 1.41 | 15.6 / 13.9 |
| common | first | cold 16 MiB | 6,170 / 29,043 | 12,010 / 72,157 | 1.95 | 2.48 | 1.95 | 1.66 | 1.10 | 15.6 / 13.9 |
| common | following | cold 16 MiB | 2,354 / 15,380 | 2,654 / 31,806 | 1.13 | 2.07 | 1.13 | 1.16 | - | 15.6 / 13.9 |
| common_first | first | cold 16 MiB | 2,893 / 20,251 | 5,070 / 64,845 | 1.75 | 3.20 | 1.75 | 1.65 | - | 15.6 / 13.9 |
| miss | first | cold 16 MiB | 2,779 / 26,088 | 4,969 / 63,749 | 1.79 | 2.44 | 1.79 | 2.00 | - | 15.6 / 13.9 |
| miss | following | cold 16 MiB | 2,339 / 11,793 | 4,182 / 28,516 | 1.79 | 2.42 | 1.79 | 1.73 | - | 15.6 / 13.9 |
| fresh | first | cold 16 MiB | 2,732 / 8,697 | 4,691 / 15,445 | 1.72 | 1.78 | 1.72 | 2.06 | - | 15.6 / 13.9 |
| fresh | following | cold 16 MiB | 5,601 / 23,750 | 9,169 / 54,786 | 1.64 | 2.31 | 1.64 | 1.70 | 1.19 | 15.6 / 13.9 |

## 11. Spread (the reduced set, LZ4, cold 16 MiB, three runs)

| codec | cache | class | token | runs | total wall p50 min to max | wall p95 min to max | total CPU p50 min to max | CPU p95 min to max | load (1 min) of the runs |
|---|---|---|---|--:|--:|--:|--:|--:|--:|
| lz4 | cold 16 MiB | rare | first | 3 | 4,216 to 6,127 | 6,643 to 7,843 | 4,204 to 5,949 | 6,616 to 7,419 | 15.6, 16.2, 14.9 |
| lz4 | cold 16 MiB | rare | following | 3 | 6,297 to 7,627 | 15,060 to 19,147 | 6,267 to 7,537 | 15,001 to 18,692 | 15.6, 16.2, 14.9 |
| lz4 | cold 16 MiB | rare_first | first | 3 | 5,270 to 6,329 | 7,224 to 8,236 | 5,255 to 6,277 | 7,144 to 8,005 | 15.6, 16.2, 14.9 |
| lz4 | cold 16 MiB | overwrite | first | 3 | 6,175 to 8,055 | 7,230 to 9,210 | 6,148 to 7,603 | 7,205 to 9,185 | 15.6, 16.2, 14.9 |
| lz4 | cold 16 MiB | overwrite | following | 3 | 6,466 to 8,279 | 22,516 to 27,316 | 6,438 to 8,171 | 22,404 to 27,194 | 15.6, 16.2, 14.9 |
| lz4 | cold 16 MiB | normal | first | 3 | 9,175 to 14,020 | 9,859 to 16,442 | 9,149 to 13,849 | 9,793 to 15,505 | 15.6, 16.2, 14.9 |
| lz4 | cold 16 MiB | normal | following | 3 | 5,117 to 7,995 | 12,578 to 20,701 | 5,087 to 7,903 | 12,513 to 18,662 | 15.6, 16.2, 14.9 |
| lz4 | cold 16 MiB | normal_first | first | 3 | 9,301 to 13,709 | 35,417 to 49,686 | 9,264 to 13,614 | 35,265 to 49,049 | 15.6, 16.2, 14.9 |
| lz4 | cold 16 MiB | common | first | 3 | 6,183 to 7,657 | 29,092 to 31,363 | 6,170 to 7,636 | 28,968 to 31,123 | 15.6, 16.2, 14.9 |
| lz4 | cold 16 MiB | common | following | 3 | 2,355 to 2,416 | 15,448 to 17,772 | 2,339 to 2,409 | 15,380 to 17,610 | 15.6, 16.2, 14.9 |
| lz4 | cold 16 MiB | common_first | first | 3 | 2,276 to 3,039 | 19,647 to 21,664 | 2,270 to 3,025 | 19,564 to 21,566 | 15.6, 16.2, 14.9 |
| lz4 | cold 16 MiB | miss | first | 3 | 2,681 to 3,816 | 26,219 to 39,501 | 2,672 to 3,807 | 26,088 to 39,335 | 15.6, 16.2, 14.9 |
| lz4 | cold 16 MiB | miss | following | 3 | 2,085 to 2,895 | 10,531 to 15,147 | 2,079 to 2,887 | 10,477 to 15,058 | 15.6, 16.2, 14.9 |
| lz4 | cold 16 MiB | fresh | first | 3 | 2,741 to 3,497 | 8,333 to 9,608 | 2,732 to 3,487 | 8,291 to 9,568 | 15.6, 16.2, 14.9 |
| lz4 | cold 16 MiB | fresh | following | 3 | 5,626 to 6,383 | 22,842 to 27,128 | 5,601 to 6,357 | 22,749 to 27,018 | 15.6, 16.2, 14.9 |

## 12. One-time costs and memory

| run | profile | tokenizer load ms | Vocab build ms | codec | files | mapped bytes | copy into memfd ms | map ms | open+validate ms | SHA-256 ms | Generation::build ms | attach ms (without the copy) | slowest file ms | major page faults | peak RSS MiB |
|---|---|--:|--:|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| primary-lookup-before-reductions | release-index | - | - | lz4 | - | - | - | - | - | - | - | 33,185 (with the copy) | - | - | not recorded |
| zstd-half-set-lookup-before-reductions | release-index | 1,201 | 361 | zstd | 36 | 5,181,740,498 | 23,376 | 1.4 | 2,282 | 4,497 | 0.046 | 6,780 | 230 | 0 | 5,118 |
| primary | release-index | 993 | 304 | lz4 | 36 | 5,459,911,058 | 40,046 | 5.0 | 2,919 | 4,420 | 30.207 | 7,375 | 381 | 986 | 5,338 |
| zstd-half-set | release-index | 1,204 | 355 | zstd | 36 | 5,181,740,498 | 24,774 | 1.4 | 2,745 | 4,740 | 0.041 | 7,487 | 274 | 0 | 5,071 |
| sweep | release-index | 1,096 | 326 | lz4 | 36 | 5,459,911,058 | 28,074 | 1.5 | 2,964 | 5,343 | 0.053 | 8,309 | 487 | 0 | 5,330 |
| dense | release-index | 1,192 | 345 | dense | 71 | 6,636,547,090 | 26,509 | 2.6 | 1,884 | 5,860 | 0.963 | 7,748 | 221 | 0 | 6,432 |
| cache | release-index | 943 | 291 | lz4 | 36 | 5,459,911,058 | 25,308 | 1.3 | 2,246 | 4,499 | 0.056 | 6,747 | 232 | 0 | 6,337 |
| repeat | release-index | 801 | 229 | lz4 | 36 | 5,459,911,058 | 24,422 | 1.2 | 2,043 | 4,489 | 0.038 | 6,533 | 238 | 0 | 5,323 |
| tail-alone | release-index | 1,078 | 321 | tail | 1 | 4,222,674 | 4 | 0.0 | 1 | 3 | 0.004 | 4 | 4.24 | 0 | 156 |
| opt-z | release | 1,356 | 464 | lz4 | 36 | 5,459,911,058 | 13,263 | 1.4 | 6,791 | 4,634 | 0.056 | 11,426 | 385 | 0 | 5,323 |
| primary-before-tail-index | release-index | 924 | 357 | lz4 | 36 | 5,459,911,058 | 17,019 | 1.4 | 2,280 | 4,281 | 0.036 | 6,563 | 336 | 0 | 5,362 |
| tail-index-tail-alone | release-index | 989 | 330 | tail | 1 | 4,222,674 | 4 | 0.0 | 397 | 3 | 0.003 | 400 | 400 | 0 | 174 |
| tail-index-primary | release-index | 691 | 235 | lz4 | 36 | 5,459,911,058 | 25,725 | 1.5 | 3,345 | 4,692 | 3.764 | 8,042 | 1,079 | 1,518 | 5,324 |

Attach = map + `OpenedFile::open` (header, lengths, padding, tables, digest items 1..13 and 14a-c, the Section 9
checks of the layout) + SHA-256 of every byte (as the host computes it) + `Generation::build`; the copy into a sealed
memfd is listed apart (a decoding process receives its memfds; the copy stands in for the host's staging). The
first file-backed attach of the LZ4 parts (the vault not in the OS cache, MADV_RANDOM: 4 KiB reads) took 95.6 s; from
memory it takes 6.5 to 8.3 s for 5.46 GB at opt-level 3 and 11.4 s at "z". Tokenizer load and `Vocab::from_lean`
(248,070 ids) once a process. Peak RSS (VmHWM) counts the memfd pages the process touched (RssShmem): it is the arm's
mapped bytes plus about 150 MiB (vocabulary, logits, cases, cache). With the tail index (the lookup as shipped),
opening the tail also builds its index: 363 to 396 ms of one thread and 8,017,088 bytes held (section 3d).

## 13. Load per configuration

| run | codec | cache | max_hits | repeat | load start (1/5/15 min) | load end | seconds | touch ms (major faults) | major faults of the process during (the re-touch before every case included) | measured tokens that took a major fault | peak RSS MiB |
|---|---|---|--:|--:|---|---|--:|--:|--:|--:|--:|
| primary-lookup-before-reductions | lz4 | cold1024 | 256 | 0 | 20.3 / 19.4 / 18.2 | 16.2 / 17.1 / 17.6 | 357 | 38 (0) | 0 | 0 | not recorded |
| primary-lookup-before-reductions | lz4 | cold4096 | 256 | 0 | 16.2 / 17.1 / 17.6 | 18.4 / 17.9 / 17.7 | 363 | 36 (0) | 0 | 0 | not recorded |
| primary-lookup-before-reductions | lz4 | warm4096 | 256 | 0 | 18.4 / 17.9 / 17.7 | 16.6 / 17.7 / 17.9 | 715 | 43 (0) | 177718 | 9 | not recorded |
| zstd-half-set-lookup-before-reductions | zstd | cold1024 | 256 | 0 | 18.6 / 17.9 / 17.7 | 14.9 / 16.8 / 17.3 | 239 | 38 (0) | 0 | 0 | 5,061 |
| zstd-half-set-lookup-before-reductions | zstd | warm4096 | 256 | 0 | 14.9 / 16.8 / 17.3 | 17.6 / 16.7 / 17.0 | 450 | 36 (0) | 0 | 0 | 5,110 |
| primary | lz4 | cold1024 | 256 | 0 | 20.0 / 16.5 / 15.9 | 18.4 / 17.0 / 16.2 | 291 | 4,723 (417385) | 1507973 | 1959 | 5,263 |
| primary | lz4 | cold4096 | 256 | 0 | 18.4 / 17.0 / 16.2 | 22.8 / 21.0 / 18.3 | 341 | 23 (0) | 3617212 | 2292 | 5,311 |
| primary | lz4 | warm4096 | 256 | 0 | 22.7 / 21.0 / 18.3 | 17.9 / 18.2 / 18.2 | 570 | 22 (0) | 383444 | 268 | 5,335 |
| zstd-half-set | zstd | cold1024 | 256 | 0 | 17.4 / 18.1 / 18.1 | 14.6 / 16.2 / 17.4 | 248 | 31 (0) | 0 | 0 | 5,062 |
| sweep | lz4 | cold1024 | 16 | 0 | 16.1 / 16.4 / 17.4 | 15.7 / 16.3 / 17.3 | 48 | 34 (0) | 0 | 0 | 5,318 |
| sweep | lz4 | cold1024 | 64 | 0 | 15.7 / 16.3 / 17.3 | 15.6 / 16.2 / 17.2 | 51 | 38 (0) | 0 | 0 | 5,322 |
| sweep | lz4 | cold1024 | 256 | 0 | 15.6 / 16.2 / 17.2 | 14.8 / 15.9 / 17.0 | 59 | 31 (0) | 0 | 0 | 5,323 |
| sweep | lz4 | cold1024 | 512 | 0 | 14.8 / 15.9 / 17.0 | 12.8 / 15.1 / 16.7 | 49 | 32 (0) | 0 | 0 | 5,325 |
| sweep | lz4 | cold1024 | 1024 | 0 | 12.8 / 15.1 / 16.7 | 14.6 / 15.2 / 16.6 | 72 | 32 (0) | 0 | 0 | 5,327 |
| sweep | lz4 | cold1024 | 2048 | 0 | 14.6 / 15.2 / 16.6 | 13.3 / 14.7 / 16.3 | 87 | 37 (0) | 0 | 0 | 5,329 |
| sweep | lz4 | cold1024 | 4096 | 0 | 13.3 / 14.7 / 16.3 | 13.0 / 14.3 / 16.0 | 119 | 38 (0) | 385797 | 103 | 5,330 |
| sweep | lz4 | cold1024 | 16384 | 0 | 13.0 / 14.3 / 16.0 | 16.9 / 15.1 / 15.9 | 223 | 37 (0) | 729051 | 193 | 5,330 |
| dense | dense | cold1024 | 256 | 0 | 17.9 / 15.7 / 16.1 | 16.7 / 15.7 / 16.1 | 49 | 34 (0) | 0 | 0 | 6,433 |
| cache | lz4 | warm1024 | 256 | 0 | 17.3 / 16.0 / 16.1 | 15.4 / 15.6 / 16.0 | 33 | 43 (0) | 0 | 0 | 5,319 |
| cache | lz4 | warm4096 | 256 | 0 | 15.4 / 15.6 / 16.0 | 17.9 / 16.2 / 16.2 | 34 | 34 (0) | 0 | 0 | 5,367 |
| cache | lz4 | warm16384 | 256 | 0 | 17.9 / 16.2 / 16.2 | 18.5 / 16.6 / 16.3 | 32 | 31 (0) | 0 | 0 | 5,562 |
| cache | lz4 | warm65536 | 256 | 0 | 18.5 / 16.6 / 16.3 | 17.2 / 16.4 / 16.3 | 25 | 40 (0) | 0 | 0 | 6,336 |
| repeat | lz4 | cold1024 | 256 | 0 | 16.2 / 16.3 / 16.2 | 14.9 / 15.9 / 16.1 | 57 | 34 (0) | 0 | 0 | 5,319 |
| repeat | lz4 | cold1024 | 256 | 1 | 14.9 / 15.9 / 16.1 | 13.5 / 15.4 / 15.9 | 52 | 38 (0) | 0 | 0 | 5,322 |
| tail-alone | tail | cold1024 | 256 | 0 | 13.3 / 15.3 / 15.9 | 13.3 / 15.2 / 15.8 | 14 | 0 (0) | 0 | 0 | 156 |
| opt-z | lz4 | cold1024 | 256 | 0 | 13.9 / 14.9 / 15.7 | 13.7 / 14.7 / 15.5 | 81 | 40 (0) | 0 | 0 | 5,320 |
| primary-before-tail-index | lz4 | cold1024 | 256 | 0 | 16.3 / 15.2 / 15.7 | 15.8 / 15.5 / 15.7 | 298 | 35 (0) | 0 | 0 | 5,337 |
| tail-index-tail-alone (tail scanned) | tail | cold1024 | 256 | 0 | 13.9 / 13.3 / 13.0 | 13.3 / 13.5 / 13.1 | 171 | 0 (0) | 0 | 0 | 174 |
| tail-index-tail-alone (tail indexed) | tail | cold1024 | 256 | 0 | 13.9 / 13.3 / 13.0 | 13.3 / 13.5 / 13.1 | 171 | 0 (0) | 0 | 0 | 174 |
| tail-index-primary (tail scanned) | lz4 | cold1024 | 256 | 0 | 14.7 / 13.8 / 13.2 | 10.9 / 12.4 / 13.1 | 545 | 5,291 (424393) | 2088260 | 1414 | 5,289 |
| tail-index-primary (tail indexed) | lz4 | cold1024 | 256 | 0 | 14.7 / 13.8 / 13.2 | 10.9 / 12.4 / 13.1 | 545 | 5,291 (424393) | 2088260 | 1544 | 5,319 |

## 14. Against the decode step

The recorded decode times of `neon-decode` (nothing measured again here):
- **No per-token decode time of this package is recorded.** Its Apple M4 Max checks hold correctness and
  first-token times only (309 us on a 5-token keepsake prompt, about 5.1 ms on the tiny Qwen3.5 fixture).
- Linux CPU, the Qwen3.5 path, an earlier package version, a SYNTHETIC 71 MB fixture, load 10.6: 1.69 / 5.29 /
  4.83 / 43.91 tok/s by packing arm; 43.91 tok/s is 22.8 ms a token.
- Apple M4 Max CPU keepsake path, a synthetic 31M model: 165.64 tok/s wall (6.0 ms a token, IPC and prefill in it).
- Apple M4 Max Metal, Qwen3.5-9B-Q4_K_M, an earlier package version: 14.65 to 15.89 ms a token (computed from that
  run's own records; that run did not pass all of its checks).

An independent C implementation of the same mode reports, as means of a cell: lookup 138-247 us; lookup + mapping
+ mix 433-1,141 us. Ours before the tail index, as means of a cell, are about ten times larger: the lookup's floor
was the plain scan of the 4.19 MB tail (finding 2; the tail index removes it, section 3d), the mix is libm `exp`
over all 248,070 logits in f64 (finding 3), page opens cost about 21 us each (finding 1), and the host ran at load
14-23 (about 2 times a quiet core).

The share of a 15 ms token (M4 Metal Qwen3.5-9B) and of a 22.8 ms token (Linux CPU, 43.91 tok/s) that the mode's
CPU p50 and p95 would take: these set a time measured on one loaded Ryzen 7 255 core beside token times measured on
other hardware; they size the mode against a decode step, not what it would cost there.

| class | token | cache | mean lookup | mean lookup + map + mix | mean total wall | mean total CPU | mean mix of the tokens whose logits changed (share) |
|---|---|---|--:|--:|--:|--:|--:|
| rare | first | cold 16 MiB | 1,811 | 4,880 | 4,882 | 4,809 | 3,020 (1.00) |
| rare | following | cold 16 MiB | 4,310 | 7,253 | 7,255 | 7,158 | 3,105 (0.93) |
| rare_first | first | cold 16 MiB | 1,909 | 5,032 | 5,034 | 4,927 | 3,008 (1.00) |
| overwrite | first | cold 16 MiB | 2,370 | 5,105 | 5,107 | 5,090 | 2,618 (1.00) |
| overwrite | following | cold 16 MiB | 5,364 | 7,745 | 7,747 | 7,708 | 2,738 (0.85) |
| normal | first | cold 16 MiB | 6,874 | 9,221 | 9,223 | 9,186 | 2,450 (0.92) |
| normal | following | cold 16 MiB | 5,212 | 6,844 | 6,846 | 6,818 | 2,483 (0.64) |
| normal_first | first | cold 16 MiB | 9,085 | 10,722 | 10,723 | 10,684 | 2,535 (0.60) |
| common | first | cold 16 MiB | 5,088 | 6,775 | 6,776 | 6,749 | 2,359 (0.69) |
| common | following | cold 16 MiB | 3,790 | 4,957 | 4,959 | 4,933 | 2,487 (0.46) |
| common_first | first | cold 16 MiB | 3,591 | 4,124 | 4,125 | 4,109 | 2,491 (0.20) |
| miss | first | cold 16 MiB | 5,600 | 6,316 | 6,318 | 6,287 | 2,936 (0.23) |
| miss | following | cold 16 MiB | 6,662 | 7,185 | 7,187 | 7,130 | 3,139 (0.16) |
| fresh | first | cold 16 MiB | 6,634 | 8,876 | 8,877 | 8,761 | 2,803 (0.77) |
| fresh | following | cold 16 MiB | 8,508 | 10,759 | 10,761 | 10,334 | 2,849 (0.77) |
| rare | first | warm 64 MiB | 1,811 | 4,894 | 4,895 | 4,826 | 3,041 (1.00) |
| rare | following | warm 64 MiB | 4,098 | 7,029 | 7,031 | 6,925 | 3,104 (0.93) |
| rare_first | first | warm 64 MiB | 1,792 | 4,875 | 4,877 | 4,828 | 3,036 (1.00) |
| overwrite | first | warm 64 MiB | 2,424 | 5,339 | 5,341 | 5,319 | 2,850 (1.00) |
| overwrite | following | warm 64 MiB | 5,667 | 8,220 | 8,222 | 8,140 | 2,941 (0.85) |
| normal | first | warm 64 MiB | 9,181 | 12,717 | 12,719 | 12,620 | 3,731 (0.92) |
| normal | following | warm 64 MiB | 7,083 | 9,583 | 9,586 | 9,274 | 3,828 (0.64) |
| normal_first | first | warm 64 MiB | 12,079 | 14,628 | 14,629 | 14,413 | 3,957 (0.60) |
| common | first | warm 64 MiB | 7,461 | 10,682 | 10,683 | 9,973 | 4,296 (0.69) |
| common | following | warm 64 MiB | 5,959 | 8,032 | 8,034 | 7,259 | 4,445 (0.46) |
| common_first | first | warm 64 MiB | 4,013 | 4,863 | 4,865 | 4,778 | 4,067 (0.20) |
| miss | first | warm 64 MiB | 7,571 | 8,575 | 8,577 | 8,378 | 4,211 (0.23) |
| miss | following | warm 64 MiB | 8,553 | 9,242 | 9,245 | 9,001 | 4,159 (0.16) |
| fresh | first | warm 64 MiB | 8,698 | 11,846 | 11,847 | 11,459 | 3,977 (0.77) |
| fresh | following | warm 64 MiB | 11,337 | 14,551 | 14,555 | 13,581 | 4,081 (0.77) |

| class | token | cache | total CPU p50 µs | share of 15 ms | share of 22.8 ms | total CPU p95 µs | share of 15 ms | share of 22.8 ms |
|---|---|---|--:|--:|--:|--:|--:|--:|
| rare | first | cold 16 MiB | 4,839 | 32.3% | 21.2% | 6,223 | 41.5% | 27.3% |
| rare | following | cold 16 MiB | 5,858 | 39.1% | 25.7% | 13,399 | 89.3% | 58.8% |
| rare_first | first | cold 16 MiB | 4,964 | 33.1% | 21.8% | 6,184 | 41.2% | 27.1% |
| overwrite | first | cold 16 MiB | 4,892 | 32.6% | 21.5% | 6,485 | 43.2% | 28.4% |
| overwrite | following | cold 16 MiB | 5,032 | 33.5% | 22.1% | 16,370 | 109.1% | 71.8% |
| normal | first | cold 16 MiB | 8,945 | 59.6% | 39.2% | 11,571 | 77.1% | 50.8% |
| normal | following | cold 16 MiB | 4,420 | 29.5% | 19.4% | 12,745 | 85.0% | 55.9% |
| normal_first | first | cold 16 MiB | 8,914 | 59.4% | 39.1% | 35,805 | 238.7% | 157.0% |
| common | first | cold 16 MiB | 5,409 | 36.1% | 23.7% | 18,670 | 124.5% | 81.9% |
| common | following | cold 16 MiB | 1,936 | 12.9% | 8.5% | 13,130 | 87.5% | 57.6% |
| common_first | first | cold 16 MiB | 2,301 | 15.3% | 10.1% | 17,199 | 114.7% | 75.4% |
| miss | first | cold 16 MiB | 2,477 | 16.5% | 10.9% | 15,034 | 100.2% | 65.9% |
| miss | following | cold 16 MiB | 2,356 | 15.7% | 10.3% | 15,097 | 100.6% | 66.2% |
| fresh | first | cold 16 MiB | 6,941 | 46.3% | 30.4% | 26,052 | 173.7% | 114.3% |
| fresh | following | cold 16 MiB | 5,567 | 37.1% | 24.4% | 27,284 | 181.9% | 119.7% |
| rare | first | cold 64 MiB | 3,868 | 25.8% | 17.0% | 4,889 | 32.6% | 21.4% |
| rare | following | cold 64 MiB | 4,730 | 31.5% | 20.7% | 10,523 | 70.2% | 46.2% |
| rare_first | first | cold 64 MiB | 4,056 | 27.0% | 17.8% | 5,155 | 34.4% | 22.6% |
| overwrite | first | cold 64 MiB | 4,607 | 30.7% | 20.2% | 5,755 | 38.4% | 25.2% |
| overwrite | following | cold 64 MiB | 4,679 | 31.2% | 20.5% | 14,085 | 93.9% | 61.8% |
| normal | first | cold 64 MiB | 8,813 | 58.8% | 38.7% | 12,748 | 85.0% | 55.9% |
| normal | following | cold 64 MiB | 4,456 | 29.7% | 19.5% | 13,063 | 87.1% | 57.3% |
| normal_first | first | cold 64 MiB | 8,932 | 59.5% | 39.2% | 32,493 | 216.6% | 142.5% |
| common | first | cold 64 MiB | 5,450 | 36.3% | 23.9% | 18,555 | 123.7% | 81.4% |
| common | following | cold 64 MiB | 1,894 | 12.6% | 8.3% | 12,305 | 82.0% | 54.0% |
| common_first | first | cold 64 MiB | 2,345 | 15.6% | 10.3% | 18,107 | 120.7% | 79.4% |
| miss | first | cold 64 MiB | 2,354 | 15.7% | 10.3% | 13,041 | 86.9% | 57.2% |
| miss | following | cold 64 MiB | 2,123 | 14.2% | 9.3% | 12,997 | 86.6% | 57.0% |
| fresh | first | cold 64 MiB | 6,925 | 46.2% | 30.4% | 25,538 | 170.3% | 112.0% |
| fresh | following | cold 64 MiB | 5,296 | 35.3% | 23.2% | 22,516 | 150.1% | 98.8% |
| rare | first | warm 64 MiB | 4,709 | 31.4% | 20.7% | 6,329 | 42.2% | 27.8% |
| rare | following | warm 64 MiB | 5,710 | 38.1% | 25.0% | 12,441 | 82.9% | 54.6% |
| rare_first | first | warm 64 MiB | 4,609 | 30.7% | 20.2% | 6,434 | 42.9% | 28.2% |
| overwrite | first | warm 64 MiB | 5,168 | 34.5% | 22.7% | 6,771 | 45.1% | 29.7% |
| overwrite | following | warm 64 MiB | 5,330 | 35.5% | 23.4% | 16,661 | 111.1% | 73.1% |
| normal | first | warm 64 MiB | 12,682 | 84.5% | 55.6% | 17,700 | 118.0% | 77.6% |
| normal | following | warm 64 MiB | 6,404 | 42.7% | 28.1% | 16,586 | 110.6% | 72.7% |
| normal_first | first | warm 64 MiB | 12,805 | 85.4% | 56.2% | 46,728 | 311.5% | 204.9% |
| common | first | warm 64 MiB | 8,061 | 53.7% | 35.4% | 28,538 | 190.3% | 125.2% |
| common | following | warm 64 MiB | 2,755 | 18.4% | 12.1% | 18,176 | 121.2% | 79.7% |
| common_first | first | warm 64 MiB | 3,373 | 22.5% | 14.8% | 13,522 | 90.1% | 59.3% |
| miss | first | warm 64 MiB | 3,106 | 20.7% | 13.6% | 19,225 | 128.2% | 84.3% |
| miss | following | warm 64 MiB | 3,060 | 20.4% | 13.4% | 17,681 | 117.9% | 77.5% |
| fresh | first | warm 64 MiB | 9,733 | 64.9% | 42.7% | 36,178 | 241.2% | 158.7% |
| fresh | following | warm 64 MiB | 7,693 | 51.3% | 33.7% | 32,697 | 218.0% | 143.4% |

## 15. Findings about the index reader and the engine

1. **Reader: the page opens of one lookup are bounded by its plans' candidates, not by `max_hits_examined`.**
   With the lookup before its page-open reductions, LZ4 cold 16 MiB, 29,400 tokens: 239 opens a token on average,
   p95 743, p99 3,853, max 51,224 in ONE `anchor_hits` call (1.08 s of CPU for that token); the 3.5 % of tokens with
   1,000 opens or more hold 71 % of all opens and 38 % of all CPU time. A page open costs about 21 us here (over the
   tokens not preempted, lookup_us = 2,273 + 21.2 x page opens). With its page-open reductions, same cases: 161.5 opens
   on average (-33 %), p95 570, p99 2,342, max 51,224 (the same token); 2.8 % of tokens over 1,000 opens hold 64 % of
   opens and 27 % of CPU; the CPU time of all 29,400 tokens 212 s against 290 s (-27 %). Where the opens go (the
   codecs and the engine as shipped, full set, LZ4 cold 16 MiB, section 4): checks of shifted candidates against
   the bytes before their anchor are the largest part (miss following: 188 of 243 opens; rare following: 46 of 94; fresh
   following: 230 of 355), then prefix searches in segments without the cue (27, 26 and 37) and with it (24, 20,
   76); `turn_bytes` 2 to 11. A miss following token checks 496 candidates against the text; 23.6 of the 35 parts are
   ruled out by their index alone. The costliest anchors (the `anchor_hits` call with the most opens is kept for
   every token over 1,000 opens): the four worst with the page-open reductions start with a UTF-8 continuation byte
   (`\x90でしょう。`, `\x8cによる…`, `\x87できます。`, `\x8fについて、`): no anchor sits on a continuation byte, so the
   cue is found through shifted probes whose suffix, a common Japanese phrase, has tens of thousands of candidates,
   each checked against the text page by page; others are code indentation (`.\n            if`). With the earlier
   lookup, 296 of the 1,019 tokens over 1,000 opens had such an anchor. Not tried here: a budget of page opens per
   lookup, or starting the 16-byte anchor on a character boundary.
2. **Reader: before its tail index, every lookup scanned the tail plainly and whole** when it found fewer than
   `max_hits` of the cue's occurrences in it: 4,192,350 bytes each time (reverse Horspool). The tail-alone arm (the
   reduced set, only the tail attached, section 8) measured it: lookup p50 1.66 to 2.30 ms by class (miss following
   1.74 ms, common_first 1.77 ms) against 2.26 and 2.57 ms with the 35 LZ4 parts attached: the scan was about three
   quarters of a lookup's p50, paid even by a token whose cue the parts answer. **The lookup as shipped answers the
   tail through an index it derives at attach** (section 3d): no tail byte is scanned, the tail-alone lookup p50 is
   0.003 to 0.030 ms, and with the LZ4 parts the lookup p50 is 0.05 to 5.67 ms against 1.79 to 7.27 ms scanned
   and the CPU time of all 29,400 tokens 163.4 s against 216.4 s (-24.5 %); every token's answer is the same in
   the two modes; the index costs 363 to 396 ms of one thread at attach and 8.0 MB of memory.
3. **Engine: the mix is libm `exp` over all 248,070 logits in f64.** `mix_us` p50 is 2.2 to 3.7 ms for every token
   whose logits change (sections 3 and 14); `exp` alone is about 1.0 ms of a 1.74-1.85 ms mix at a lower load, and a
   C loop of libm `exp` over 248,070 doubles took 3.08 ms p50 at load 20.7 here. Before the tail index, with the
   lookup's floor of about 2 ms, a rare token cost about 5 ms of CPU at p50 on this host, 60 % of it the mix; with
   the tail index it costs 3.4 to 4.0 ms (rare_first 3.41, rare first 3.55, rare following 3.97 ms), the mix 2.8 to
   3.1 ms of it.
4. **Engine (by design: only the `max_hits_examined` newest occurrences of the anchor are examined): following a
   continuation breaks where the window's last 16 bytes become common.** At 256 (the codecs and the engine as
   shipped, full set), rare: 139 of 400 cases diverge (124 of 200 newest in a part, 15 of 200 in the tail), every one
   `beyond_max_hits_examined`, after 16 to 31 agreeing tokens (11,584 of 12,621 checked tokens agree, 91.8 %): when
   the anchor is indentation or a common word, the true occurrence is not among the anchor's 256 newest and the
   model's own token wins. The sweep moves it: rare 14/16 cases diverge at 16, 6/16 at 256, 3/16 at 1,024, 1/16 at
   16,384, for a CPU p95 of a following token of 8.7, 16.0, 26.2 and 93.0 ms. Overwrite: the NEWER value won in 100
   of 100 (0 older); 48 of 100 diverge after the value. normal 95/100, common 79/82 diverge.
5. **Engine (by design: the text of an added token never enters the cursor)**: the vault's literal `<tool_call>` /
   `</tool_call>` text cannot be matched: 15 of the 79 diverging common cases are `not_found`.
6. **Engine: in its earlier state `Step::index` carried only part of the lookup's counters** (`hits_examined`,
   `page_opens`, `page_hits`, `probes`, `segments_probed`, `tail_bytes_scanned`); the engine as shipped carries every
   field. The measurement sums every field itself in its `ExactText` wrapper, so the page-open split is present in
   every run but `primary`, which ran before the wrapper did so.
7. **Engine (by design: the mix weight ramps with the match length): a bare 16-byte id after unrelated text never
   changes the arg-max** (`rare_first`: 400 of 400 `model_token_won`): L = 16 gives lam = 0.066, below the fixed
   logits' 16.0; the same id inside its own context (`rare`, L up to 128) is followed.
8. **Host: a file-backed vault under memory pressure** (section 1): 1.09 M major faults in one configuration, wall
   +73 % at the same CPU time; even sealed memfds were swapped to zram in the run `primary` (6.7 to 7.8 % of the cold
   tokens took a swap-in) although each case re-touched every page first.
9. **zstd-1 against LZ4** (the same 14,700 tokens, section 7; the zstd-1 arm is Linux only): the same page opens,
   each costing about twice as much: lookup p95 of normal_first 81.3 ms against 36.1 ms, of common first 49.9 ms
   against 21.4 ms (the lookup before its tail index); the p50 20 to 40 % more where a token opens pages. zstd-1 parts are
   5.18 GB against 5.46 GB (-5 %): the vault's index (4.35 GB of the 5.46) does not shrink with the text codec.
10. **Dense (form B) against packed LZ4** (reduced set, cold 16 MiB, section 8): no page is opened; the lookup's p50
    hardly moves (it is the tail scan and the probes: miss following 2.14 ms against 2.26 ms) but its p95 falls 2 to
    9 times where the packed parts open many pages (normal_first 5.3 ms against 49.7 ms, overwrite following 3.6
    against 23.6 ms, common first 4.0 against 29.2 ms). Mapped bytes 6,636,547,090 against 5,459,911,058 (+1.18 GB,
    +22 %: the dense pairs hold the 2.28 GB of text unpacked beside the same index); peak RSS 6.28 GiB against 5.20 GiB.
11. **The opened-page cache** (warm: the same 60 cases run twice, section 9): from 16 MiB to 64 MiB, 256 MiB and
    1 GiB the hit rate goes 0.41, 0.46, 0.54, 0.78; `miss` following tokens open 181, 166, 142, 67.5 pages, their
    lookup p95 is 13.7, 12.3, 9.7, 7.1 ms; the p50 does not move (2.1 to 2.7 ms: the tail scan). One pass opens about
    350,000 pages (5.7 GB unpacked): even 1 GiB does not hold it.
12. **opt-level "z" (the shipping `release`) against 3 (`release-index`)** (reduced set, LZ4 cold 16 MiB, section
    10): where a token opens pages its CPU p95 is 1.4 to 3.2 times as long at "z" (common_first 64.8 against 20.3 ms,
    miss first 63.7 against 26.1 ms) and its p50 up to 2 times; the mix is about the same (0.9 to 1.4). The page
    unpack and the probes are what "z" slows (one LZ4 page unpacks in 31-39 us at "z" against 11-13.5 us at 3).
    Attach from memory 11.4 s against 8.3 s for the 5.46 GB of LZ4 parts; `Vocab` build 464 against 326 ms. A
    package built with the shipping profile sees these numbers unless the index is built at opt-level 3.

## 15b. The state each run measured

| run (label) | index lookup | LZ4 and zstd decoders | engine | binary (release-index unless said) | major faults in measured tokens |
|---|---|---|---|---|---|
| `primary-lookup-before-reductions` | before its page-open reductions | earlier | earlier | sha256 b1de3099 | none (cold); 9 tokens of 29,400 (warm) |
| `zstd-half-set-lookup-before-reductions` | before its page-open reductions | earlier | earlier | fcac79f5 | none |
| `primary` | before its tail index | earlier | earlier | e8fc7aa0 | 1,959 / 2,292 / 268 tokens (cold 16 MiB / cold 64 MiB / warm 64 MiB) |
| `zstd-half-set` | before its tail index | earlier | earlier | e8fc7aa0 | none |
| `sweep`, `dense`, `cache`, `repeat`, `tail-alone` | before its tail index | earlier | earlier | 2de1447a | sweep: none up to max_hits 2,048, 103 and 193 tokens at 4,096 and 16,384; others none |
| `opt-z` | before its tail index | earlier | earlier | `release` (opt-level "z") 8366ed75 | none |
| `primary-before-tail-index` (LZ4 cold 16 MiB) | before its tail index | as shipped | as shipped | 31657a93 | none |
| `tail-index-primary`, `tail-index-tail-alone` | as shipped: the tail indexed (`Attach`) and scanned (`Off`), alternated by case | as shipped | as shipped | 3369ccaa | tail alone: none; primary: 1,414 scanned and 1,544 indexed tokens of 29,400 |

"Earlier" decoders: before their widened acceptance of every block liblz4 / libzstd decode to the exact size;
"earlier" engine: before its wipe of the buffers that held index bytes and before `Step::index` carried every
counter of the lookup. Neither changes a result on valid files; the page opens are equal (section 3c).

## 16. Not measured

- A quiet host: the load was 10.9 to 23 throughout.
- A clean cold OS cache (dropping it needs root; the file-backed run in section 1 is what this host did, not a
  dropped cache), and MADV_RANDOM against MADV_NORMAL.
- At full size or in every cache state (a bound on measuring time, section 1): zstd-1 at full size and its cold
  64 MiB and warm 16 MiB states; LZ4 warm 16 MiB; the sweep, dense, tail-alone and opt "z" arms at full size and in
  warm states; the cache what-if for classes other than `miss` and `normal`; the codecs and the engine as shipped,
  and the tail index, in states other than cold 16 MiB; the tail index with zstd-1, dense pairs, other
  `max_hits_examined` or the shipping opt-level.
- The page-open split per probe with the lookup before its page-open reductions (it has no such counter).
- The mix with more than one thread (`Engine::set_mix_threads`); every number here is one thread.
- The commit of a case's prompt (unmeasured, before the first measured token).
- Nothing ran on macOS or an Apple M4: the example is type-checked for aarch64-apple-darwin only.
- The vault is synthetic (the corpus of `examples/bench_csm8_1m/corpus.rs`), not a real user's memory.

## Appendix A. The primary with the lookup before its page-open reductions

**lz4, cold 16 MiB, the lookup before its page-open reductions, run `primary-lookup-before-reductions`** (29,400 tokens, 357 s, load 20.3 to 16.2, cache opens 7,038,530, hits 4,612,775, held at end not recorded pages; major page faults during 0, tokens that took one 0)

| class | token | n | lookup p50 | p95 | p99 | map p50 | p95 | p99 | mix p50 | p95 | p99 | total wall p50 | p95 | p99 | max | total CPU p50 | p95 | p99 | max |
|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| rare | first | 400 | 2,052 | 2,596 | 3,971 | 45 | 98 | 145 | 3,507 | 4,095 | 6,766 | 5,622 | 6,759 | 9,527 | 36,806 | 5,562 | 6,456 | 6,919 | 7,102 |
| rare | following | 12,400 | 2,924 | 16,035 | 52,273 | 41 | 89 | 164 | 3,582 | 4,354 | 6,557 | 6,722 | 20,021 | 56,268 | 1,239,491 | 6,588 | 18,652 | 55,429 | 1,232,832 |
| rare_first | first | 400 | 2,118 | 2,778 | 5,786 | 66 | 123 | 183 | 3,504 | 4,300 | 6,479 | 5,750 | 6,995 | 10,632 | 45,975 | 5,667 | 6,779 | 7,104 | 7,292 |
| overwrite | first | 100 | 2,631 | 3,842 | 5,133 | 110 | 179 | 213 | 3,321 | 3,998 | 9,406 | 6,207 | 7,482 | 11,679 | 27,230 | 6,106 | 7,281 | 7,459 | 8,189 |
| overwrite | following | 3,100 | 2,591 | 20,659 | 118,459 | 37 | 91 | 188 | 3,351 | 4,136 | 4,782 | 6,240 | 24,198 | 122,123 | 1,080,254 | 6,166 | 23,429 | 120,634 | 1,074,376 |
| normal | first | 100 | 8,096 | 11,972 | 18,252 | 66 | 290 | 387 | 3,341 | 3,775 | 4,047 | 11,666 | 14,868 | 18,254 | 18,347 | 11,569 | 14,826 | 18,022 | 18,185 |
| normal | following | 3,100 | 2,499 | 15,806 | 116,168 | 32 | 182 | 321 | 3,081 | 3,821 | 4,108 | 5,758 | 19,452 | 119,852 | 1,117,549 | 5,717 | 19,296 | 119,320 | 1,103,163 |
| normal_first | first | 100 | 8,044 | 43,529 | 44,931 | 161 | 372 | 411 | 3,106 | 3,777 | 3,795 | 11,814 | 43,531 | 44,932 | 46,840 | 11,751 | 42,617 | 44,603 | 45,649 |
| common | first | 100 | 4,450 | 26,539 | 30,141 | 37 | 198 | 307 | 2,927 | 3,657 | 3,758 | 6,944 | 26,540 | 33,515 | 34,622 | 6,922 | 26,446 | 33,395 | 34,469 |
| common | following | 3,100 | 2,193 | 15,161 | 60,593 | 0 | 73 | 157 | 0 | 3,665 | 3,948 | 2,437 | 18,481 | 64,233 | 498,898 | 2,431 | 18,423 | 64,008 | 496,656 |
| common_first | first | 100 | 2,232 | 18,998 | 20,780 | 0 | 184 | 219 | 0 | 2,615 | 3,172 | 2,556 | 18,999 | 20,780 | 20,999 | 2,548 | 18,919 | 20,705 | 20,751 |
| miss | first | 100 | 2,004 | 14,013 | 48,117 | 0 | 264 | 334 | 0 | 3,150 | 3,263 | 2,195 | 16,252 | 50,993 | 191,065 | 2,181 | 16,198 | 50,684 | 190,296 |
| miss | following | 3,100 | 1,997 | 12,530 | 123,221 | 0 | 103 | 321 | 0 | 3,013 | 3,497 | 2,075 | 15,044 | 125,828 | 1,100,777 | 2,064 | 14,886 | 125,133 | 1,084,727 |
| fresh | first | 100 | 5,743 | 31,363 | 62,254 | 56 | 240 | 387 | 3,177 | 3,905 | 4,245 | 8,527 | 35,077 | 65,644 | 76,204 | 8,218 | 34,934 | 65,375 | 75,852 |
| fresh | following | 3,100 | 3,503 | 36,095 | 183,306 | 49 | 233 | 409 | 3,250 | 3,927 | 4,283 | 6,701 | 39,767 | 186,599 | 1,159,370 | 6,631 | 38,896 | 182,388 | 997,947 |

**lz4, cold 64 MiB, the lookup before its page-open reductions, run `primary-lookup-before-reductions`** (29,400 tokens, 363 s, load 16.2 to 18.4, cache opens 6,603,258, hits 5,048,047, held at end not recorded pages; major page faults during 0, tokens that took one 0)

| class | token | n | lookup p50 | p95 | p99 | map p50 | p95 | p99 | mix p50 | p95 | p99 | total wall p50 | p95 | p99 | max | total CPU p50 | p95 | p99 | max |
|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| rare | first | 400 | 1,868 | 2,584 | 3,249 | 49 | 98 | 137 | 3,011 | 3,949 | 5,239 | 4,969 | 6,305 | 8,185 | 10,506 | 4,887 | 6,106 | 6,825 | 7,476 |
| rare | following | 12,400 | 2,634 | 13,573 | 40,304 | 44 | 97 | 170 | 3,084 | 4,115 | 5,764 | 5,948 | 17,015 | 43,384 | 923,549 | 5,876 | 16,331 | 42,652 | 906,066 |
| rare_first | first | 400 | 1,931 | 2,642 | 3,600 | 104 | 223 | 377 | 3,020 | 3,992 | 5,299 | 5,127 | 6,700 | 8,138 | 10,473 | 5,062 | 6,198 | 6,865 | 8,033 |
| overwrite | first | 100 | 2,679 | 3,719 | 5,216 | 184 | 345 | 488 | 3,190 | 4,084 | 6,241 | 6,120 | 7,847 | 10,518 | 14,049 | 5,955 | 7,320 | 8,448 | 10,493 |
| overwrite | following | 3,100 | 2,634 | 18,285 | 117,908 | 46 | 112 | 238 | 3,269 | 4,451 | 6,656 | 6,178 | 23,392 | 121,565 | 978,149 | 6,065 | 21,272 | 121,004 | 944,380 |
| normal | first | 100 | 8,777 | 15,477 | 30,249 | 88 | 344 | 508 | 3,424 | 4,411 | 5,046 | 12,402 | 19,048 | 30,250 | 31,469 | 12,115 | 15,046 | 18,570 | 18,757 |
| normal | following | 3,100 | 2,718 | 15,652 | 123,148 | 40 | 215 | 413 | 3,157 | 4,493 | 6,757 | 6,070 | 19,264 | 127,286 | 1,110,982 | 5,979 | 18,181 | 122,084 | 1,074,983 |
| normal_first | first | 100 | 8,448 | 42,808 | 47,588 | 213 | 530 | 721 | 3,016 | 4,334 | 5,167 | 12,337 | 42,809 | 47,589 | 48,522 | 12,277 | 42,588 | 46,596 | 48,225 |
| common | first | 100 | 5,428 | 27,630 | 30,730 | 47 | 341 | 623 | 3,057 | 4,345 | 5,882 | 7,683 | 28,402 | 33,894 | 34,398 | 7,398 | 27,690 | 29,424 | 33,684 |
| common | following | 3,100 | 2,315 | 14,985 | 66,544 | 0 | 109 | 214 | 0 | 4,098 | 5,176 | 2,858 | 18,488 | 69,957 | 483,429 | 2,602 | 18,009 | 68,122 | 444,679 |
| common_first | first | 100 | 2,840 | 24,984 | 27,277 | 0 | 266 | 584 | 0 | 3,920 | 4,605 | 3,352 | 24,985 | 27,278 | 29,604 | 3,328 | 24,835 | 26,880 | 29,278 |
| miss | first | 100 | 2,766 | 17,651 | 50,028 | 0 | 365 | 468 | 0 | 4,184 | 6,468 | 3,191 | 18,678 | 55,452 | 237,068 | 3,150 | 18,434 | 55,151 | 221,851 |
| miss | following | 3,100 | 2,558 | 15,249 | 160,979 | 0 | 144 | 429 | 0 | 3,798 | 4,906 | 2,650 | 18,538 | 164,491 | 1,235,697 | 2,604 | 17,570 | 160,844 | 1,131,145 |
| fresh | first | 100 | 6,194 | 32,711 | 60,200 | 78 | 379 | 610 | 2,987 | 4,192 | 4,818 | 8,903 | 35,834 | 63,611 | 64,478 | 8,767 | 35,119 | 63,155 | 64,170 |
| fresh | following | 3,100 | 3,442 | 30,534 | 161,055 | 60 | 287 | 513 | 3,133 | 4,249 | 5,310 | 6,717 | 33,716 | 164,547 | 1,075,260 | 6,640 | 33,121 | 162,932 | 1,034,800 |

**lz4, warm 64 MiB, the lookup before its page-open reductions, run `primary-lookup-before-reductions`** (29,400 tokens, 715 s, load 18.4 to 16.6, cache opens 6,479,856, hits 5,165,467, held at end not recorded pages; major page faults during 177,718, tokens that took one 9)

| class | token | n | lookup p50 | p95 | p99 | map p50 | p95 | p99 | mix p50 | p95 | p99 | total wall p50 | p95 | p99 | max | total CPU p50 | p95 | p99 | max |
|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| rare | first | 400 | 2,050 | 2,883 | 3,548 | 47 | 92 | 122 | 3,396 | 4,550 | 5,695 | 5,541 | 7,503 | 8,572 | 11,030 | 5,486 | 6,916 | 7,792 | 8,422 |
| rare | following | 12,400 | 2,885 | 15,307 | 48,522 | 48 | 98 | 184 | 3,487 | 4,651 | 6,081 | 6,578 | 19,381 | 52,055 | 1,239,984 | 6,491 | 18,145 | 50,348 | 1,156,784 |
| rare_first | first | 400 | 1,943 | 2,472 | 3,184 | 50 | 105 | 138 | 3,421 | 4,458 | 5,413 | 5,443 | 6,803 | 7,944 | 18,603 | 5,380 | 6,536 | 7,253 | 7,853 |
| overwrite | first | 100 | 2,849 | 3,615 | 4,067 | 79 | 119 | 145 | 3,505 | 4,642 | 6,096 | 6,547 | 8,254 | 9,155 | 15,625 | 6,495 | 7,771 | 8,543 | 8,957 |
| overwrite | following | 3,100 | 2,750 | 19,386 | 126,666 | 45 | 107 | 207 | 3,512 | 4,686 | 5,515 | 6,568 | 23,603 | 129,835 | 1,028,352 | 6,472 | 22,953 | 126,882 | 1,019,775 |
| normal | first | 100 | 9,023 | 13,097 | 19,465 | 88 | 322 | 394 | 3,611 | 5,040 | 6,035 | 13,086 | 16,786 | 19,466 | 20,806 | 12,941 | 16,707 | 19,375 | 20,700 |
| normal | following | 3,100 | 2,873 | 15,777 | 127,790 | 42 | 210 | 376 | 3,369 | 4,732 | 5,481 | 6,475 | 19,516 | 131,846 | 1,168,631 | 6,424 | 19,303 | 131,141 | 1,142,351 |
| normal_first | first | 100 | 8,721 | 48,386 | 49,153 | 201 | 343 | 374 | 3,579 | 4,889 | 5,030 | 12,977 | 48,387 | 49,154 | 50,122 | 12,879 | 48,137 | 48,862 | 49,907 |
| common | first | 100 | 3,794 | 21,702 | 28,752 | 38 | 211 | 383 | 2,403 | 3,880 | 4,650 | 6,375 | 21,703 | 32,471 | 37,567 | 6,328 | 21,623 | 32,314 | 37,400 |
| common | following | 3,100 | 2,093 | 13,567 | 61,621 | 0 | 88 | 175 | 0 | 3,748 | 4,545 | 2,416 | 16,676 | 63,921 | 373,390 | 2,400 | 16,599 | 63,660 | 371,733 |
| common_first | first | 100 | 2,171 | 11,229 | 15,358 | 0 | 149 | 258 | 0 | 2,655 | 3,492 | 2,558 | 11,231 | 15,366 | 17,268 | 2,562 | 11,171 | 15,310 | 17,206 |
| miss | first | 100 | 2,091 | 13,347 | 54,598 | 0 | 196 | 345 | 0 | 3,437 | 4,246 | 2,389 | 15,265 | 58,008 | 199,966 | 2,384 | 15,199 | 57,732 | 199,065 |
| miss | following | 3,100 | 2,111 | 12,927 | 148,118 | 0 | 128 | 357 | 0 | 3,485 | 4,439 | 2,187 | 15,330 | 151,455 | 937,083 | 2,184 | 15,249 | 150,825 | 933,237 |
| fresh | first | 100 | 5,736 | 34,586 | 51,974 | 55 | 268 | 457 | 3,144 | 4,583 | 4,963 | 8,614 | 37,962 | 56,843 | 72,300 | 8,593 | 37,794 | 55,498 | 71,950 |
| fresh | following | 3,091 | 3,336 | 29,694 | 177,631 | 54 | 272 | 525 | 2,894 | 4,539 | 5,140 | 6,696 | 33,405 | 181,987 | 998,238 | 6,650 | 33,211 | 181,092 | 951,000 |

**zstd, cold 16 MiB, the lookup before its page-open reductions, run `zstd-half-set-lookup-before-reductions`** (14,700 tokens, 239 s, load 18.6 to 14.9, cache opens 3,272,328, hits 2,346,231, held at end 1024 pages; major page faults during 0, tokens that took one 0)

| class | token | n | lookup p50 | p95 | p99 | map p50 | p95 | p99 | mix p50 | p95 | p99 | total wall p50 | p95 | p99 | max | total CPU p50 | p95 | p99 | max |
|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| rare | first | 200 | 2,235 | 3,018 | 3,599 | 45 | 78 | 138 | 3,415 | 4,538 | 5,248 | 5,687 | 7,259 | 8,239 | 12,587 | 5,663 | 7,083 | 7,535 | 8,194 |
| rare | following | 6,200 | 3,002 | 25,477 | 95,792 | 44 | 90 | 154 | 3,529 | 4,954 | 6,418 | 6,839 | 29,744 | 99,708 | 2,040,509 | 6,739 | 28,181 | 99,044 | 2,021,201 |
| rare_first | first | 200 | 2,307 | 3,039 | 3,548 | 54 | 107 | 133 | 3,475 | 4,722 | 5,506 | 5,892 | 7,542 | 8,687 | 15,949 | 5,843 | 7,421 | 7,868 | 8,655 |
| overwrite | first | 50 | 2,931 | 4,312 | 4,747 | 81 | 155 | 350 | 3,356 | 4,478 | 4,743 | 6,486 | 8,643 | 8,979 | 8,979 | 6,408 | 8,562 | 8,934 | 8,934 |
| overwrite | following | 1,550 | 2,814 | 41,365 | 226,527 | 44 | 102 | 253 | 3,458 | 4,730 | 5,646 | 6,714 | 45,124 | 230,780 | 1,598,355 | 6,622 | 44,269 | 227,883 | 1,537,103 |
| normal | first | 50 | 14,059 | 24,066 | 35,585 | 62 | 291 | 364 | 3,608 | 5,159 | 7,040 | 17,759 | 24,069 | 35,587 | 35,587 | 17,646 | 23,846 | 35,411 | 35,411 |
| normal | following | 1,550 | 2,902 | 27,540 | 230,463 | 38 | 179 | 292 | 3,359 | 4,873 | 5,582 | 6,654 | 31,439 | 234,063 | 916,219 | 6,603 | 30,658 | 231,709 | 898,346 |
| normal_first | first | 50 | 13,335 | 85,785 | 90,830 | 139 | 350 | 592 | 2,944 | 4,835 | 5,597 | 17,164 | 85,787 | 90,831 | 90,831 | 16,805 | 85,113 | 88,491 | 88,491 |
| common | first | 50 | 7,553 | 51,709 | 58,339 | 40 | 174 | 241 | 3,002 | 4,815 | 5,834 | 10,137 | 56,047 | 62,815 | 62,815 | 10,082 | 55,775 | 62,472 | 62,472 |
| common | following | 1,550 | 2,282 | 27,239 | 115,300 | 0 | 86 | 182 | 0 | 4,404 | 5,006 | 2,459 | 30,583 | 117,801 | 646,877 | 2,449 | 30,455 | 117,238 | 644,060 |
| common_first | first | 50 | 2,815 | 35,561 | 52,991 | 0 | 219 | 255 | 0 | 3,590 | 3,949 | 3,583 | 35,562 | 52,992 | 52,992 | 3,567 | 35,423 | 52,761 | 52,761 |
| miss | first | 50 | 2,587 | 54,554 | 78,892 | 0 | 252 | 671 | 0 | 3,647 | 4,072 | 2,846 | 54,554 | 81,625 | 81,625 | 2,842 | 54,298 | 81,281 | 81,281 |
| miss | following | 1,550 | 2,248 | 20,988 | 139,026 | 0 | 97 | 272 | 0 | 3,632 | 4,092 | 2,349 | 21,918 | 139,030 | 1,297,670 | 2,336 | 21,401 | 138,425 | 1,292,395 |
| fresh | first | 50 | 9,136 | 45,180 | 113,312 | 53 | 214 | 273 | 3,237 | 4,244 | 4,511 | 11,735 | 47,823 | 117,234 | 117,234 | 11,703 | 47,614 | 116,720 | 116,720 |
| fresh | following | 1,550 | 4,204 | 62,550 | 282,347 | 51 | 198 | 354 | 3,595 | 4,384 | 4,914 | 7,848 | 66,763 | 286,199 | 1,185,981 | 7,811 | 66,391 | 284,832 | 1,180,342 |

**zstd, warm 64 MiB, the lookup before its page-open reductions, run `zstd-half-set-lookup-before-reductions`** (14,700 tokens, 450 s, load 14.9 to 17.6, cache opens 2,996,515, hits 2,622,044, held at end 4096 pages; major page faults during 0, tokens that took one 0)

| class | token | n | lookup p50 | p95 | p99 | map p50 | p95 | p99 | mix p50 | p95 | p99 | total wall p50 | p95 | p99 | max | total CPU p50 | p95 | p99 | max |
|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| rare | first | 200 | 2,370 | 2,939 | 3,270 | 43 | 77 | 88 | 3,648 | 5,020 | 7,489 | 6,068 | 7,759 | 10,144 | 11,296 | 6,029 | 7,677 | 8,243 | 11,242 |
| rare | following | 6,200 | 3,100 | 24,076 | 89,749 | 45 | 82 | 152 | 3,741 | 5,000 | 5,441 | 7,134 | 27,897 | 94,911 | 2,150,759 | 7,085 | 27,518 | 94,144 | 2,139,397 |
| rare_first | first | 200 | 2,144 | 2,669 | 3,180 | 47 | 98 | 124 | 3,729 | 4,930 | 5,110 | 5,986 | 7,320 | 7,698 | 8,124 | 5,942 | 7,294 | 7,657 | 8,060 |
| overwrite | first | 50 | 3,128 | 4,769 | 5,008 | 70 | 98 | 113 | 3,670 | 4,276 | 4,604 | 6,999 | 8,740 | 9,295 | 9,295 | 6,977 | 8,702 | 9,257 | 9,257 |
| overwrite | following | 1,550 | 2,881 | 34,424 | 208,671 | 41 | 92 | 240 | 3,631 | 4,335 | 4,702 | 6,902 | 38,208 | 212,663 | 1,085,222 | 6,872 | 38,013 | 211,583 | 1,079,978 |
| normal | first | 50 | 13,008 | 21,451 | 30,852 | 57 | 326 | 508 | 3,651 | 4,414 | 4,597 | 16,904 | 21,453 | 30,853 | 30,853 | 16,843 | 21,317 | 30,694 | 30,694 |
| normal | following | 1,550 | 2,773 | 25,269 | 223,505 | 39 | 186 | 333 | 3,372 | 4,440 | 4,866 | 6,508 | 28,714 | 228,026 | 866,762 | 6,461 | 28,418 | 219,330 | 862,314 |
| normal_first | first | 50 | 12,389 | 78,274 | 81,785 | 156 | 319 | 443 | 3,154 | 4,688 | 5,372 | 16,531 | 78,275 | 81,786 | 81,786 | 16,374 | 77,736 | 78,964 | 78,964 |
| common | first | 50 | 7,427 | 41,347 | 58,695 | 46 | 176 | 257 | 3,469 | 4,538 | 5,013 | 10,798 | 41,660 | 63,024 | 63,024 | 10,754 | 41,124 | 62,184 | 62,184 |
| common | following | 1,550 | 2,375 | 25,415 | 113,788 | 0 | 88 | 190 | 0 | 4,586 | 5,153 | 2,490 | 29,274 | 117,323 | 781,144 | 2,471 | 28,876 | 116,395 | 774,402 |
| common_first | first | 50 | 2,629 | 19,651 | 49,672 | 0 | 206 | 245 | 0 | 3,492 | 3,637 | 3,041 | 19,652 | 49,673 | 49,673 | 3,047 | 19,544 | 49,400 | 49,400 |
| miss | first | 50 | 2,842 | 45,013 | 91,426 | 0 | 171 | 362 | 0 | 3,929 | 5,045 | 3,045 | 45,015 | 95,468 | 95,468 | 3,003 | 44,771 | 94,383 | 94,383 |
| miss | following | 1,550 | 2,691 | 20,125 | 147,478 | 0 | 108 | 293 | 0 | 4,067 | 4,888 | 2,762 | 22,475 | 151,216 | 1,585,717 | 2,742 | 22,357 | 150,412 | 1,553,214 |
| fresh | first | 50 | 6,833 | 42,184 | 53,240 | 43 | 141 | 178 | 2,389 | 3,418 | 3,649 | 8,472 | 45,641 | 55,667 | 55,667 | 8,441 | 45,427 | 55,448 | 55,448 |
| fresh | following | 1,550 | 2,963 | 42,921 | 232,948 | 43 | 172 | 288 | 2,478 | 3,438 | 3,611 | 5,866 | 45,736 | 236,372 | 1,059,113 | 5,826 | 45,546 | 235,448 | 1,054,584 |

**Means per token, lz4, cold 16 MiB, run `primary-lookup-before-reductions`** (load 20.3 to 16.2)

| class | token | hits examined | continuing | tied | mapped | page opens (p50 / p95 / max) | of anchor calls that found none | that found some | of turn_bytes reads | page hits | probes | segments probed | tail bytes scanned | share touching a page | share of logits changed | lookup p50 of tokens without a page open (n) |
|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| rare | first | 1.40 | 1.40 | 1.10 | 1.10 | 8.43 (7.00 / 18.0 / 39.0) | 0.00 | 8.43 | 0.00 | 2.29 | 35.0 | 35.0 | 4,191,954 | 1.00 | 1.00 | 2,005 (1) |
| rare | following | 55.1 | 55.1 | 1.07 | 1.07 | 164 (0.00 / 564 / 49,415) | 1.27 | 161 | 2.02 | 149 | 43.5 | 32.6 | 4,159,785 | 0.98 | 0.93 | 2,593 (6580) |
| rare_first | first | 1.40 | 1.40 | 1.40 | 1.40 | 8.43 (7.00 / 18.0 / 39.0) | 0.00 | 8.43 | 0.00 | 1.89 | 35.0 | 35.0 | 4,191,954 | 1.00 | 1.00 | 2,003 (1) |
| overwrite | first | 3.09 | 3.09 | 3.08 | 3.08 | 9.98 (5.00 / 34.0 / 82.0) | 0.00 | 9.95 | 0.03 | 8.13 | 35.0 | 35.0 | 4,191,954 | 1.00 | 1.00 | - (0) |
| overwrite | following | 57.7 | 57.6 | 1.16 | 1.16 | 309 (0.00 / 870 / 44,047) | 1.50 | 303 | 3.88 | 138 | 42.8 | 29.5 | 4,118,066 | 0.94 | 0.85 | 2,183 (1570) |
| normal | first | 236 | 236 | 5.33 | 5.33 | 297 (260 / 481 / 794) | 49.4 | 224 | 24.2 | 300 | 16.1 | 13.7 | 4,191,954 | 1.00 | 0.92 | - (0) |
| normal | following | 93.4 | 93.4 | 1.89 | 1.89 | 265 (0.00 / 602 / 47,939) | 2.43 | 259 | 3.89 | 264 | 34.1 | 26.6 | 4,134,803 | 0.98 | 0.64 | 2,117 (1747) |
| normal_first | first | 154 | 154 | 9.60 | 9.60 | 436 (259 / 1,973 / 2,026) | 273 | 138 | 24.2 | 234 | 31.1 | 21.7 | 4,191,954 | 0.93 | 0.60 | 2,670 (7) |
| common | first | 164 | 118 | 2.59 | 2.59 | 230 (127 / 1,172 / 1,400) | 17.0 | 193 | 19.9 | 71.2 | 21.0 | 14.7 | 3,608,973 | 0.81 | 0.69 | 285 (19) |
| common | following | 66.3 | 66.3 | 0.84 | 0.84 | 185 (0.00 / 656 / 21,631) | 1.79 | 179 | 4.85 | 131 | 35.9 | 28.3 | 4,132,601 | 0.97 | 0.46 | 2,027 (1967) |
| common_first | first | 94.8 | 48.7 | 2.55 | 2.55 | 148 (6.00 / 1,172 / 1,172) | 60.2 | 88.0 | 0.10 | 16.9 | 40.0 | 22.8 | 3,633,467 | 0.70 | 0.20 | 1,048 (30) |
| miss | first | 42.6 | 42.6 | 1.36 | 1.36 | 240 (4.00 / 655 / 9,597) | 76.9 | 162 | 0.98 | 47.8 | 42.9 | 30.9 | 3,986,192 | 0.71 | 0.23 | 1,744 (29) |
| miss | following | 28.1 | 28.0 | 0.92 | 0.92 | 292 (0.00 / 587 / 51,224) | 46.6 | 242 | 3.44 | 69.7 | 46.1 | 32.3 | 4,141,520 | 0.74 | 0.16 | 1,793 (1649) |
| fresh | first | 140 | 140 | 2.99 | 2.99 | 346 (181 / 1,400 / 2,949) | 31.6 | 301 | 13.6 | 150 | 32.5 | 20.1 | 3,969,514 | 0.91 | 0.77 | 1,106 (9) |
| fresh | following | 134 | 134 | 3.39 | 3.39 | 506 (43.0 / 1,630 / 46,514) | 45.3 | 449 | 11.0 | 262 | 36.1 | 21.7 | 4,051,037 | 0.93 | 0.77 | 2,147 (900) |

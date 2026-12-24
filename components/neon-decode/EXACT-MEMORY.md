# Exact memory mode `csm8_cursor_mix_v2_text`

Draft of the README section for the exact memory mode (module `neon_decode::exact_memory`). Labels in brackets
(N1, B4, M1, ...) name the points of the rule page and its amendments that each line implements.

## What the mode does

The mode lets a model continue text that is stored in an exact index of past turns. At every token step the
runtime looks at the last bytes the session has produced. It finds where those bytes occur in the stored turns
of the scopes the host granted. It takes the bytes that followed them there, maps those bytes to the token that
would write them, and moves probability towards that token. The model's own distribution stays in the mix; the
weight of the memory grows with the length of the match and, with the entropy gate on, with the model's
uncertainty.

The mode works on bytes, not on token ids. Stored turns can come from any tokenizer, and the session's own
tokens are turned into bytes by the model's own detokenizer.

Every buffer of the mode that holds bytes read from the index, or token ids mapped from them, is overwritten
with zeros when it is reused at the next step, before a growth releases its storage, and when the session ends,
as the index wipes its own opened pages. Not wiped: the cursor, which holds the session's own tokens, and memory
that the tokenizer allocates inside step A, which the mode cannot reach.

The mode changes logits only. It does not stop generation and does not add tokens. It never moves probability
towards a control or added token: the entries of those tokens are empty (B3).

## Parameters

The params object has exactly these 12 keys. Any other key is refused with `unknown_param`, naming the key
(B1); this includes `scope_ids`, `scopes`, `agreement` and `agreement_floor`. A wrong type or a value out of
range is refused with `invalid_input`, naming the key. `params: null` and `{}` give the defaults. An update
during a session is a partial object over the current params and is checked the same way; after a refusal the
params stay as they were.

| Key | Type | Default | Lower end | Top taken | Why this top (M2) |
|---|---|---|---|---|---|
| `suffix_window_bytes` | integer | 128 | 16 | 1,048,576 | The cursor buffer: a session keeps the last 1 MiB of its bytes (at most 2 MiB between two compactions), so that a later update can widen the window and still read the true last bytes. |
| `min_len_bytes` | integer | 16 | 4, and at least the stride of every attached part of the granted scopes (N2) | `suffix_window_bytes` | The relation `min_len_bytes <= suffix_window_bytes`. |
| `len_ramp_bytes` | number | 12.0 | 1.0 | none | No buffer or integer holds it. |
| `lookahead_bytes` | integer | 64 | 8 | 4,294,967,295 | The width of `u32` in the index seam (`ExactText::turn_bytes` takes a `u32` length). A read never passes the end of its turn. |
| `max_tied_hits` | integer | 16 | 1 | 4,294,967,295 | The width of `u32` in the seam's hit counts. |
| `max_hits_examined` | integer | 256 | 1, and at least `max_tied_hits` | 4,294,967,295 | The width of `u32` (`LookupStats::hits_examined`). The memory of a step grows with the hits the index really holds, not with the value asked. |
| `policy` | string | `"newest_wins"` | `"newest_wins"` or `"uniform"` | | |
| `recency_gamma` | number | 0.35 | above 0 | 1 | Range of the rule page. |
| `lam_max` | number | 0.85 | 0 | 0.99 | Range of the rule page. |
| `entropy_gate` | boolean | true | | | |
| `base` | number | 0.45 | 0 | 1 | Range of the rule page. |
| `uncert_scale` | number | 0.55 | 0 | 1 | Range of the rule page. |

The cost knobs have no top from the rule page (M2). The runtime's own tops come only from a buffer or an integer
width, as the table says. A value above a top is refused, and the refusal names the largest value taken. No
default differs from the rule page.

A relation refusal names the key that the update holds when the update holds only one key of the pair. Example:
an update of `suffix_window_bytes` alone that falls below the current `min_len_bytes` names
`suffix_window_bytes`.

N2: `min_len_bytes` below the largest stride of the attached parts of the granted scopes is refused with
`invalid_input`, key `min_len_bytes`, and the detail names the stride. This is checked when the session opens
and at every update. A part with no turns still counts. A granted scope with nothing attached has stride 1.

The params echo holds the 12 keys in table order, integers as integers and numbers as numbers (`3` comes back
as `3.0`).

Tests: `b1_keys_outside_the_twelve_are_refused_by_name`, `b1_type_and_range_refusals_name_the_key`,
`m2_cost_knobs_have_no_page_top`, `echo_holds_the_twelve_keys_in_order_and_typed`,
`n2_min_len_below_the_stride_is_refused_at_open_and_at_update` (tests/exact_memory.rs),
`n2_is_checked_against_the_real_max_stride` (tests/exact_memory_index_differential.rs), and the unit tests
`defaults_echo_in_table_order` and `integer_keys_take_integers_only` (src/exact_memory/params.rs).

## The rule as built

### 4.3 The cursor and the lookup

| Point | Rule | Test |
|---|---|---|
| Cursor | Every committed token, prompt tokens included, appends its entry in the token-bytes table. An emptied entry appends nothing. An inexact entry appends the separator byte 0xFF. A token id outside the table is an error. | `commit_entries_emptied_inexact_and_absent`, `the_cursor_is_bounded_and_keeps_the_last_bytes` |
| Window (B5) | The window is the last `suffix_window_bytes` bytes of the cursor. If those bytes hold 0xFF, the window starts right after the last 0xFF. | `b5_a_window_behind_0xff_and_a_continuation_inside_its_turn`, unit test `window_starts_behind_the_last_0xff` |
| Short window | A window shorter than `min_len_bytes` asks the index nothing, and the logits stay as they were, bit for bit. | `b5_a_window_behind_0xff_and_a_continuation_inside_its_turn` |
| Anchor | The anchor is the last `min_len_bytes` bytes of the window. | all lookup tests |
| Bound first (N1) | The index gives the `max_hits_examined` newest occurrences of the anchor in the granted scopes. Occurrences that end their turn are included in this count. The cut comes first. | `n1_the_bound_comes_first_on_a_50000_turn_footer`, `n1_cut_first_is_not_filter_first` |
| Order (B4) | Newest first means turn_id descending, then scope descending, then offset in the turn descending. | `b4_turn_id_first_then_scope_then_offset`, `d_scopes_are_ordered_by_turn_id_first_then_scope`, `equal_turn_ids_in_two_scopes_order_by_scope` |
| Filter second (N1) | After the cut, every hit with no byte after the anchor in its own turn is dropped. | `n1_cut_first_is_not_filter_first`, `a_turn_that_ends_at_a_page_end_in_every_form` |
| Match length | L of a hit is `min_len_bytes` plus the number of bytes before the anchor that agree with the window, going backwards. L stops at the window's first byte and at byte 0 of the turn. | `c_each_query_as_the_window_through_the_memory_model`, `equal_turn_ids_in_two_scopes_order_by_scope` |
| Ties | L_max is the largest L. The tied hits are the first `max_tied_hits` hits with L equal to L_max, in B4 order. | `c_each_query_as_the_window_through_the_memory_model` |
| Continuation (B5) | The continuation of a tied hit is up to `lookahead_bytes` bytes after the anchor. It ends where its turn ends and never reads the next turn. | `b5_a_window_behind_0xff_and_a_continuation_inside_its_turn`, `a_turn_that_ends_at_a_page_end_in_every_form` |
| No hit | No continuing hit: the logits stay as they were, bit for bit. | `n1_the_bound_comes_first_on_a_50000_turn_footer`, `a_granted_scope_with_nothing_attached_gives_no_hit` |
| Scopes | Only granted scopes are read. A granted scope with nothing attached gives no hit. | `d_scopes_are_ordered_by_turn_id_first_then_scope`, `a_granted_scope_with_nothing_attached_gives_no_hit` |
| Checked answers | The index's answer is checked: more hits than asked, a scope that was not granted, an occurrence outside its turn, a break of the B4 order, or a short read inside a turn is an error of the round. It is never skipped. | `lookup` in src/exact_memory/lookup.rs |

The whole lookup over the real index (segments in form A with LZ4, plain or zstd text and in form B with a dense
text file; tails; strides 1, 3 and 12) gives the same result as over an in-memory model of the same turns:
`lookup_and_mix_over_the_real_index_equal_the_model` (tests/exact_memory_index_differential.rs).

### 4.4 From continuation bytes to a token

The token-bytes table holds, for every token id, the bytes that the model's own detokenizer gives for that token
in the middle of a sequence (N3 a). The table and a byte trie over it are built once per model.

| Point | Rule | Test |
|---|---|---|
| Mid-sequence bytes (N3 a) | ByteLevel tokens give their bytes. Metaspace turns the replacement character into a space, also at the start of a token. A byte-fallback token `<0xXX>` gives its byte. | `n3a_metaspace_entries_are_mid_sequence`, unit test `continuation_bytes_in_mid_sequence` |
| Emptied entries (N3 b, B3) | Every id of the added-token array is emptied, special or not. The ids are taken before tokens with the same content are merged, so both ids of a duplicate are emptied. The chat-template clause is withdrawn. | `b3_added_tokens_are_emptied_and_the_tag_is_spelled_with_ordinary_tokens`, `b3_added_ids_survive_the_dedup_of_contents`, `b3_on_the_real_qwen35_tokenizer`, `withdrawn_template_marker_clause_adds_no_id_on_qwen35` |
| Step A | If the continuation starts on a character boundary, take its longest valid UTF-8 prefix (0 to 3 trailing bytes cut). Encode it with the model's tokenizer, without special tokens, exactly as a prompt is encoded. The first id is taken if its entry is not empty and is a prefix of the continuation. | `multibyte_a_continuation_inside_a_character_goes_to_step_b`, `japanese_end_to_end`, unit tests `utf8_prefix_as_the_reference_cuts_it`, `encode_first_is_the_first_id_of_encode` |
| Step B | Otherwise, take the longest token whose entry is not empty and is a prefix of the continuation. Of equal entries, the smallest id is taken. | `multibyte_a_continuation_inside_a_character_goes_to_step_b`, unit test `trie_matches_a_scan_and_keeps_the_smallest_id` |
| No token | A continuation that neither step maps adds nothing. If no tied hit maps, the logits stay as they were. | `m1_the_rank_counts_the_hits_that_map` |
| Control by id (M3) | Stop and control tokens are told by token id, never by decoded text. | (read from the code: stop ids are chosen by id at load) |

With B3 an added token such as `<tool_call>` is never the result of a mapping. Its text is spelled with ordinary
tokens. On the Qwen3.5 tokenizer `<tool_call>` comes out as `<t`, `ool`, `_call`, `>`.

#### Emptied entries for tokenizer.json and for GGUF

| Source | Emptied | Kept |
|---|---|---|
| tokenizer.json | Every id listed in `added_tokens`, special or not, taken before the dedup by content. | Every other id. |
| GGUF records only | Tokens of type 3 (CONTROL) and 4 (USER_DEFINED). | Types 1 (NORMAL), 2 (UNKNOWN), 5 (UNUSED), 6 (BYTE). |

For a model loaded from GGUF records only, "the added array" means the tokens of type 3 and 4. A converter
writes `added_tokens` as those types, and the records carry no other list. The GGUF key
`tokenizer.huggingface.json` is not read; if a file carries it, the ids of its added array are not emptied.
On Qwen3.5 the tokenizer.json and GGUF tables are equal: 248,070 entries, 26 emptied (the 26 ids of its added
array). The withdrawn chat-template clause would add no id there: the template holds 14 markers; 12 of them are
added tokens, and the other 2 are the bytes of no token.

Tests: `gguf_control_and_user_defined_tokens_are_emptied`, `gguf_prompt_gives_the_same_table`
(tests/exact_memory_gguf.rs), `hf_and_lean_give_the_same_table`, `hf_and_lean_give_the_same_table_on_qwen35`
(tests/exact_memory_hf.rs).

#### `unsupported_mode`

A model whose detokenizer cannot give exact bytes per token in mid-sequence refuses the mode with
`unsupported_mode`. The decoder chains of tokenizer.json are taken or refused as follows.

| Taken | Refused with `unsupported_mode` |
|---|---|
| ByteLevel | ByteLevel after a join (ByteLevel or Fuse) or after ByteFallback |
| Metaspace | Metaspace after ByteLevel |
| ByteFallback | ByteFallback after ByteLevel or Fuse |
| Replace and Strip before a join | Replace after ByteLevel |
| Fuse | Replace of more than one character after Fuse |
| Strip after a join (it only touches the text's ends) | the stock space join after a join |
| a one-character Replace or Metaspace after Fuse | |
| no decoder (the stock space join) | |

A byte-fallback token whose byte could be part of the pattern of a Replace, Metaspace or Strip that runs after
ByteFallback has an inexact entry; committing it puts 0xFF into the cursor. The `hf` codec, an offline oracle
that is not in the shipping binary, takes ByteLevel, ByteFallback alone, and Sequence[Replace U+2581,
ByteFallback, Fuse]; it refuses every other decoder.

### 4.5 The mix

| Step | Rule | Test |
|---|---|---|
| Weights (M1) | The rank of a mapped hit is its position among the tied hits that map to a token. A hit that maps to no token takes no rank. `w(rank) = recency_gamma ^ rank` for `newest_wins`, 1 for `uniform`. `p_csm(v)` is the sum of the weights of the hits that map to `v`, divided by the sum of all weights. | `m1_the_rank_counts_the_hits_that_map` |
| Model | `p_model` is the softmax of the logits in FP64, with the maximum subtracted first. | `mix_against_hand_computed_values` |
| Length | `c_len = min(1, (L_max - min_len_bytes + 1) / len_ramp_bytes)`. | `mix_against_hand_computed_values` |
| Uncertainty | `u = clamp(1 - max p_model, 0, 1)` with the entropy gate on; `u = 1` with it off. | `mix_against_hand_computed_values` |
| Weight | `lam = min(lam_max, lam_max * c_len * (base + uncert_scale * u))`. | `mix_against_hand_computed_values` |
| Output | `p_mix = (1 - lam) * p_model + lam * p_csm`; `logits_out = f32(ln(max(p_mix, 1e-30)))`, rounded to nearest. | `mix_matches_the_reference_vectors` |
| Untouched | Every outcome other than a mix leaves the logits as they were, bit for bit. | `lookup_and_mix_over_the_real_index_equal_the_model`, `a_granted_scope_with_nothing_attached_gives_no_hit` |

Logits longer than the token table (a padded head) take part in the softmax as a whole. Logits shorter than the
table are an error.

#### `-inf` logits

A `-inf` logit is a token of probability 0. After the mix it comes out at `ln(1e-30)` = -69.07755 (f32), or at
`ln(lam * p_csm)` if the memory maps to it. So the mix can raise a masked token. A token loop that masks tokens
must apply its mask after the mix. A NaN or `+inf` logit, or logits with no finite value, are an error of the
round.

Tests: `mix_of_masked_logits_has_no_nan`, `mix_against_hand_computed_values`.

#### Exactness against the reference

The mix is computed in FP64 in the reference's order of operations:

- `exp` and `ln` are the platform's libm functions;
- the sum of `p_model` follows NumPy's pairwise sum of a contiguous float64 array (blocks of 128 with 8
  accumulators);
- `recency_gamma ^ rank` uses libm `pow`, as Python's `float ** int`;
- the total of the weights follows Python 3.12's `sum()`, which uses Neumaier's compensation.

The output pass computes `ln(q)` as `(x - max) + (ln(1 - lam) - ln(sum))`. This value is kept only where every
FP64 value within 1e-12 of it rounds to the same f32. The error bound of the shortcut is 3e-14, derived in
src/exact_memory/mix.rs. Elsewhere, about one element in 10^6, libm `ln` is called. With 2 or more threads the
result has the same bits as with one thread.

On 8 reference vectors (4 to 248,320 logits) the output equals the reference's own `mix_logits_text_rule_numpy`
bit for bit: the bits of `p_csm`, the bits of `lam`, and the SHA-256 of every f32 output.

Limit: NumPy on a CPU with AVX-512 runs its own float64 `exp` and `log`. They differ from libm in the last bit
for 4.6% (`exp`) and 0.14% (`log`) of random inputs on our test host. Where NumPy uses those functions, the f32
output can differ from ours in the last bit, for an element whose FP64 value lies close to an f32 rounding
point. The 8 vectors give the same f32 output with and without NumPy's AVX-512 functions. The checked-in vectors
were made on libm: `NPY_DISABLE_CPU_FEATURES="X86_V4,AVX512_ICL,AVX512_SPR"`.

Tests: `mix_matches_the_reference_vectors`, `hex_floats_read_back` (tests/exact_memory_reference.rs),
`mix_is_bit_equal_to_a_straightforward_implementation`, `mix_threads_give_the_same_bits` (tests/exact_memory.rs),
unit tests `ln_shortcut_is_libm_ln_bit_for_bit`, `floor_constant_is_libm_ln`, `python_sum_compensates`,
`pairwise_sum_order` (src/exact_memory/mix.rs).

## Measured costs

Conditions: release profile (`opt-level = "z"`, LTO), one thread, an 8-core x86-64 Linux host (AMD Ryzen 7 255)
shared with other builds, load average 1.9 to 3.6. Vocabulary: the Qwen3.5 tokenizer.json, 248,070 tokens.
Source: `tests/exact_memory_cost.rs`.

| What | Cost |
|---|---|
| Token-bytes table and trie, built once per model | 120 to 147 ms p50 (min 118 ms) over 3 runs of 5 builds |
| Trie alone | 53 to 68 ms; 591,554 nodes, 7.69 MB |
| Trie walk over 64-byte continuations | 44 to 50 ns per call (mean matched token 2.5 bytes) |
| Step A, one continuation | 6.4 µs p50 (first id only; the whole encode costs 16.2 µs) |
| Step B, one continuation that starts inside a character | 0.01 µs p50 (the match there is 1 or 2 bytes) |
| The mix over 248,070 and 248,320 logits | 1.74 to 1.85 ms p50, p95 1.9 to 2.8 ms, min 1.70 ms |
| libm `exp` of every logit alone (the floor of the mix) | about 1.0 ms |
| The mix with 2 threads | min 1.40 to 1.49 ms; p50 2.0 to 2.1 ms on the shared host, so one thread is the default |

For comparison, loading the tokenizer.json itself costs 374 to 496 ms.

The `exp` of every logit must be libm's to keep the bits of the FP64 sum; it is the floor of the mix. A step maps
at most `max_tied_hits` continuations and maps equal continuations once (up to 16 distinct ones per step). A
step with a hit costs about 1.8 to 2.0 ms beyond its lookup on this vocabulary. A step without a hit costs only
the lookup.

## Running the tests

Tests that need no file:

```sh
cargo test --test exact_memory --test exact_memory_fixtures --test exact_memory_reference \
    --test exact_memory_index_differential
cargo test --features lean --test exact_memory_tokenizer
cargo test --features qwen35 --test exact_memory_gguf
cargo test --features lean,hf --test exact_memory_hf
cargo test --features index-zstd --test exact_memory_index_differential   # adds form A with zstd text
```

Tests that need a tokenizer file are ignored by default and run when their variables are set:

| Variable | What it names | Tests |
|---|---|---|
| `NEON_QWEN35_TOKENIZER` | the Qwen3.5 tokenizer.json | `b3_on_the_real_qwen35_tokenizer` (exact_memory_tokenizer, `--features lean`), `hf_and_lean_give_the_same_table_on_qwen35` (exact_memory_hf, `--features lean,hf`), `cost_on_the_qwen35_vocabulary` (exact_memory_cost, `--features lean`) |
| `NEON_QWEN35_TEMPLATE` | the Qwen3.5 chat template (Jinja), with `NEON_QWEN35_TOKENIZER` | `withdrawn_template_marker_clause_adds_no_id_on_qwen35` (exact_memory_tokenizer) |

```sh
NEON_QWEN35_TOKENIZER=/path/to/tokenizer.json NEON_QWEN35_TEMPLATE=/path/to/chat_template.jinja \
    cargo test --features lean --test exact_memory_tokenizer -- --ignored
NEON_QWEN35_TOKENIZER=/path/to/tokenizer.json cargo test --features lean,hf --test exact_memory_hf -- --ignored
NEON_QWEN35_TOKENIZER=/path/to/tokenizer.json \
    cargo test --release --features lean --test exact_memory_cost -- --ignored --nocapture
```

The larger differential run over the real index is ignored by default:

```sh
cargo test --release --test exact_memory_index_differential -- --ignored --nocapture
```

The reference vectors are made by
`tests/fixtures/exact_memory/make_mix_reference_vectors.py`, which takes the folder of the reference's
`csm8_runtime_modes.py` as its argument (run it with the `NPY_DISABLE_CPU_FEATURES` value above).

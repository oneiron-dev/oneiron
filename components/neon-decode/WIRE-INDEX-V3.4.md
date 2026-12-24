# The exact index and the exact memory on the wire

This is the wire of `neon-decode` in device mode (`"mode": "device"`) for the vault's exact index and the exact-memory
mode `csm8_cursor_mix_v2_text`. Frames, epochs and the other operations are as before. Every operation below needs
the server's `epoch` (`epoch_mismatch` otherwise).

Words used here:
- a **vault** is a named set of index files;
- a **generation** is one numbered set of a vault's files;
- a **decode** is one `generate` or `session.generate` request.

## 1. Capabilities and configuration

`hello` and `observe --execution` both carry the two objects below. In `hello`, `capabilities.exact_memory` appears
when a model path (`keepsake` or `qwen35`) is compiled in.
```json
"capabilities": {
  "index": {"ops": ["index.stage", "index.attach", "index.detach", "index.list"],
            "max_fds_per_frame": 64, "packed_text_codecs": [0, 1]},
  "exact_memory": {"modes": ["csm8_cursor_mix_v2_text"],
                   "params": ["suffix_window_bytes", "min_len_bytes", "len_ramp_bytes", "lookahead_bytes",
                              "max_tied_hits", "max_hits_examined", "policy", "recency_gamma", "lam_max",
                              "entropy_gate", "base", "uncert_scale"]}
}
```
- `packed_text_codecs` is `[0, 1, 2]` in a build with the `index-zstd` feature.
- `observe` without `--execution` prints the identity pins only, as before.

The configuration file takes an optional object `index`, which only `mode: device` accepts:

| Key | Type | Default | Meaning |
|---|---|---|---|
| `page_cache_pages` | positive integer | 4096 | opened-page cache of each vault, in 16384-byte pages |
| `map_bytes_at_most` | unsigned integer or null | null | budget over the bytes every vault maps; a digest already held costs nothing again |

Any other key is refused at start.

## 2. The index operations

Notation:
- hex fields are lowercase with no prefix: `scope` and `base` are 16 digits (a u64); `sha256` and `index_digest` are
  64 digits;
- the file kinds are `"segment"` (1), `"text"` (2) and `"tail"` (3); there is no kind 4;
- a **file entry** is `{"scope", "base", "kind", "bytes", "sha256"}`. `bytes` is above 0. An attach entry also has
  `"carry_fd"` (bool, required); a stage entry may omit it or give `true`.

### 2.1 Descriptors

- `index.stage` and `index.attach` carry up to 64 descriptors in one frame, in the order of their entries. Every
  other operation carries at most one.
- A frame with more than 64 is refused `invalid_input` and every descriptor is closed; the connection stays usable.
  On another operation, a frame with two or more descriptors ends the connection, as before.
- Linux: a descriptor must be a regular file, open read-only, sealed against write, grow and shrink (a sealed memfd),
  and exactly `bytes` long. A plain read-only disk file is refused.
- macOS: a descriptor must be open read-only and not a directory, link, device, FIFO or socket. It must hold at
  least `bytes` bytes, and exactly `bytes` bytes are mapped.
- Every descriptor is closed once it is mapped or refused; a mapping is read-only.

### 2.2 `index.stage`

Request: `{"vault": "<non-empty>", "files": [1 to 64 entries]}`, with exactly one descriptor per entry.

Reply:

| Field | Meaning |
|---|---|
| `vault` | the vault |
| `staged_segments` | digests mapped by this request |
| `already_held_segments` | digests the vault already held (their descriptors are checked and closed) |
| `mapped_bytes` | bytes mapped by this request |
| `staged_total_bytes` | the vault's staged pool after it |

Each file is checked as its kind requires, without opening any text page. Every entry is checked before the vault
changes: a refused stage leaves nothing of its request staged or mapped, and creates no vault.

Refusals:
- `invalid_request`: an unknown or missing key, or a wrong JSON type;
- `invalid_input`:
  - the entry count differs from the descriptors;
  - a descriptor fails §2.1, or its bytes do not have the named SHA-256;
  - the file does not open as its kind, or its header's scope or base differs from the entry's;
  - a duplicate `(scope, base, kind)`;
  - a held digest named with other bytes or another kind;
  - a digest that was held when the request was checked and that a concurrent detach removed before it committed
    (send the request again);
- `unsupported_codec`: a packed part whose codec is not in `packed_text_codecs`;
- `insufficient_memory` `{asked, free, budget, used}`.

### 2.3 `index.attach`

Request:
```json
{"vault": "moon", "generation": 1, "activate": true, "format": "onix0001_v2",
 "index_digest": "<64 hex>", "files": [{"scope": "000000000000000a", "base": "0000000000000000",
   "kind": "segment", "bytes": 49152, "sha256": "<64 hex>", "carry_fd": false}]}
```
- `activate` is required; it has no default.
- `files` may be `[]`: an empty generation is valid.
- One descriptor per `carry_fd: true` entry, in order, 0 to 64 of them. A `carry_fd: false` entry names a file the
  vault holds (staged, or in an installed generation); a staged file moves into the generation.

The canonical `index_digest` is the SHA-256 of:
```
"oneiron.index.attach.v1\0" || count (u64 LE) ||
for each entry sorted by (scope, base, kind):  scope (u64 LE) || base (u64 LE) || kind (u8) || bytes (u64 LE) || sha256 (32 bytes)
```
The empty list gives `9bd27289287e1b1059379b31508821e4338cc7fdf7a0a05256783991f57735e7`. The server computes the
digest again from `files` and refuses a mismatch.

Cross-file rules:
- A packed part (segment header bit 5) has no text file.
- A dense segment with `n_pages > 0` pairs with a text file of exactly `n_pages × 16384` bytes. A dense segment with
  `n_pages == 0` has none. A text file without such a segment is refused.
- No file has 0 bytes, and the segments of one scope do not overlap.
- A scope has at most one tail. `tail.base` is a multiple of 16384 and lies at or past the end of every segment of
  the scope. The tail's lowest turn id is above every segment's highest.

Reply: `handle` (`"ix-"` + 12 hex), `vault`, `generation`, `active`, `idempotent_retry`, `format`, `index_digest`,
`files_count`, `kept_segments`, `mapped_segments`, `mapped_bytes`, `newly_mapped_bytes`, and the replaced generation's
`replaced_handle`, `previous_unmapped`, `previous_sessions` and `previous_in_flight` (all `null` when nothing was
replaced).

Semantics:
- The same vault, generation and digest answer the same handle (`idempotent_retry: true`).
- The active generation only moves forward. `activate: true` on an installed inactive generation above the active one
  promotes it, like an activation. `activate: false` on the active generation keeps it active.
- A replaced active generation is unmapped before the reply when no session pins it and no decode reads it.
  Otherwise it stays installed as superseded until they end.

A refused attach changes nothing and leaves no vault behind. A file entry that disagrees with the file the vault
holds is `invalid_input` when the host sent its descriptor (`carry_fd: true`), and `unknown_segment` when it named
the file by digest only.

Refusals: `invalid_request`, `invalid_input` (as in §2.2, and a `format` other than `"onix0001_v2"`),
`unknown_segment`, `index_digest_mismatch` `{index_digest, computed}`,
`generation_conflict` `{vault, generation, handle, index_digest}`,
`stale_generation` `{vault, generation, active_generation}`, `unsupported_codec`, `insufficient_memory`.

### 2.4 `index.detach`

Request: exactly one selector, `{"handle"}`, `{"vault"}` or `{"vault", "before_generation"}`, plus optional
`"force"` (default false) and `"clear_staged"` (default false). No descriptor.

Reply:
```json
{"detached": true, "unmapped_handles": ["ix-…"], "unmapped_segments": ["<64 hex>"], "unmapped_bytes": 49152,
 "cancelled_calls": 0, "dropped_pinned_sessions": 0}
```

Semantics:
- The matched generations leave the vault at once: no new decode starts on them.
- Without `force`, the detach waits for the decodes that run on them. With `force`, it cancels those decodes (they end
  with `index_detached`, §4) and ends the pins of pinned sessions.
- A vault detach also unmaps the vault's staged pool; with another selector, `clear_staged: true` does.
- An earlier detach of the same vault that still waits is waited for too.
- A detach that must wait answers from a thread of its own, so the connection keeps serving. On one connection a
  later frame's reply can come first; the request ids tell them apart.
- A following session is never ended by a detach: its next decode is refused `no_active_generation` until a
  generation is attached again.

Refusals: `invalid_request`, `invalid_input` (a descriptor on this operation), `unknown_index` (also for a vault the
server holds nothing of), `index_busy` `{handle, vault, generation, pinned_sessions, in_flight}` (a pinned session holds the generation and
`force` is not set).

### 2.5 `index.list`

Request: optional `{"vault"}`.

Reply:
```json
{"generations": [{"handle": "ix-…", "vault": "moon", "generation": 1, "active": true, "detaching": false,
                  "format": "onix0001_v2", "index_digest": "<64 hex>", "files_count": 4, "mapped_bytes": 81920,
                  "pinned_sessions": 0, "in_flight": 0,
                  "segments": [{"scope": "…", "base": "…", "kind": "segment", "bytes": 49152, "sha256": "…",
                                "refcount": 1}]}],
 "staged": [{"vault": "moon", "scope": "…", "base": "…", "kind": "tail", "bytes": 1024, "sha256": "…"}],
 "mapped_bytes": 81920, "map_bytes_at_most": null, "page_cache_pages": 4096}
```
- A generation that a detach is draining is listed with `detaching: true` and its live `in_flight`.
- `refcount` is the number of installed generations of the vault that name the digest.

## 3. The session binding `vault_index`

### 3.1 Request

`vault_index` is taken by `session.create`, `session.import`, `generate` and `session.generate`:
```json
"vault_index": {
  "vault": "moon",
  "scopes": ["000000000000000a", "0000000000000014"],
  "generation": null,
  "exact_memory": {"mode": "csm8_cursor_mix_v2_text", "params": {"min_len_bytes": 16, "entropy_gate": false}}
}
```
- A request without `vault_index`, or with `"vault_index": null`, decodes exactly as before.
- The mode is asked for by its name, never by default.
- `scopes` is the host's grant: only these scopes are read.
- `generation` set to `null` (or omitted) follows the vault's active generation, read at the start of each decode.
  A number pins that generation.
- `params` is optional and may hold any of the 12 keys; every key left out takes its default.

### 3.2 Where it applies

| Operation | What `vault_index` does |
|---|---|
| `session.create` | binds the new session; checked as in §4; the reply echoes it |
| `session.import` | binds a session opened without one (a snapshot carries no binding: the host restates its grant); on a session that holds one, it must name the same vault, scopes and generation, and its params replace the session's; the reply echoes it |
| `generate` | the whole binding, for this decode only |
| `session.generate` | optional update: `{"exact_memory": {"params": {..}}}`, checked as at the open; it may restate `vault`, `scopes`, `generation` and `mode` with the session's values, never change them; the new params stay for the session's later decodes; a refused update changes nothing |
| `session.fork` | not read there; the fork reads the session's binding and its reply echoes it |

Other effects on a bound session:
- `session.fork` of a pinned session holds a pin of its own on the same generation, counted in `pinned_sessions`.
  The pin is released when a `session.generate` claims the branch, a later fork replaces it, a checkpoint publishes,
  or the session closes.
- `session.append`, `session.suffix_commit`, `session.checkpoint` and `session.export` leave the binding as it is.
- `session.drop` and a forced `model.unload` release every pin the session holds.
- `session.export` writes no binding into the snapshot; the snapshot format is unchanged. The state in a snapshot
  depends on the token ids only. The binding changes which token is picked, never the state a committed token
  leaves.

A bound session can be read through the exact memory only on models with sessions (Qwen3.5). A keepsake model reads
it through `generate`.

### 3.3 Echo at the open

The reply of `session.create`, `session.import` and `session.fork` on a bound session:
```json
"vault_index": {"vault": "moon", "scopes": ["000000000000000a"], "generation": null, "pinned": false,
  "read_at_open": {"generation": 1, "handle": "ix-…", "index_digest": "<64 hex>"},
  "exact_memory": {"mode": "csm8_cursor_mix_v2_text",
    "params": {"suffix_window_bytes": 128, "min_len_bytes": 16, "len_ramp_bytes": 12.0, "lookahead_bytes": 64,
               "max_tied_hits": 16, "max_hits_examined": 256, "policy": "newest_wins", "recency_gamma": 0.35,
               "lam_max": 0.85, "entropy_gate": false, "base": 0.45, "uncert_scale": 0.55}}}
```
All 12 params carry their effective values. The echo of `session.import` and `session.fork` carries the current
params.

### 3.4 The turn record

The final reply of every decode under the mode adds:
```json
"vault_index": {"vault": "moon", "scopes": ["000000000000000a"], "pinned": false,
  "generation": 1, "handle": "ix-…", "index_digest": "<64 hex>",
  "generations_read": [{"generation": 1, "handle": "ix-…", "index_digest": "<64 hex>"}],
  "exact_memory": {"mode": "csm8_cursor_mix_v2_text", "logits_stage": "post_mix", "params": {all 12},
                   "steps": 24, "steps_mixed": 24, "hits_examined": 24, "page_opens": 1}}
```
- A decode reads the one generation it entered at its start, so `generations_read` has one entry.
- `steps` counts the mode's steps that completed: one per position the decode picked a token at. A decode that a
  forced detach ends may have picked its last step's token without sending it.
- `steps_mixed` counts the steps whose logits the mix changed.
- `hits_examined` and `page_opens` are the index's work, summed over all steps.

## 4. Refusals and the two ends of a started decode

A refusal of the binding is a `refused` frame sent before `accepted`, so before any token. It carries `code`,
`message` and `detail`, plus `key` where one key is at fault:

| Case | `code` | Other fields |
|---|---|---|
| `vault_index` not an object; a key outside `vault`, `scopes`, `generation`, `exact_memory` | `invalid_request` | `key` |
| `ngram_copy` in the binding (not built) | `unsupported_mode` | `key` |
| no `exact_memory`, no `mode`, or another mode | `unsupported_mode` | `key: "mode"` |
| `exact_memory` not an object; a key outside `mode`, `params` | `invalid_request` | `key` |
| a key of `params` outside the 12 (`scope_ids`, `scopes`, `agreement`, `agreement_floor`, any other) | `unknown_param` | `key` |
| a value of the wrong type or outside its range | `invalid_input` | `key` |
| `vault` missing or empty; `scopes` missing or not an array | `invalid_request` | |
| `scopes` empty, a word that is not 16 lowercase hex digits, a duplicate; `generation` not null or a u64 | `invalid_input` | |
| the model's tokenizer cannot give a token's bytes in mid-sequence | `unsupported_mode` | |
| a following open, import or decode on a vault with no active generation | `no_active_generation` | `vault`; `session_id` (the session's handle) for an import or a session's decode |
| a pinned generation the vault does not hold; one a detach is unmapping | `unknown_index`; `index_detaching` | `vault`, `generation` |
| `min_len_bytes` below the largest stride of a part of the granted scopes (at an open, an import, an update, and every decode) | `invalid_input` | `key: "min_len_bytes"`, `stride` |
| a pinned session's decode or fork after a forced detach | `index_detached` | `vault`, `generation` |
| an update or a restated grant that changes `vault`, `scopes` or `generation` | `invalid_request` | `key` |
| `vault_index` on `session.generate` of a session opened without one | `invalid_request` | `key: "vault_index"` |
| `eval.run` with `vault_index` | `unsupported_mode` | `key: "vault_index"` |
| `generate`, `session.generate`, `session.create`, `session.import` or `eval.run` with `vault_index` on the single-model server (`mode` other than `device`) | `unsupported_mode` | `key: "vault_index"` |

A decode that has started ends in one of two named ways. It never decodes on as if the memory were off.
- **`index_detached`**: a forced detach cancelled the decode. The decode ends at its next step or token.
- **`exact_memory_failed`**: the index or the step failed, for example a page that passed every attach-time check
  does not open at read time. The `detail` names it, e.g.
  `exact_memory: index: corrupt text page: page 0 of segment 0000000000000001: …`.

How the end looks:
- On a Qwen3.5 model, the decode's `final` frame is
  `{"outcome": "error", "error": {"code", "message", "type", "detail" or the fields above}, "vault_index": <the turn record so far>}`.
- On a keepsake model, which sends nothing before its last token, it is a `refused` frame with the same fields.
- The server stays up, and the next decode runs.

## 5. What a detach guarantees to a host

- A pinned decode enters its generation under the pin's lock, and a forced detach empties the pin under the same
  lock: the detach either counts the decode and waits for it, or no reference of it exists.
- A decode enters its generation before it is accepted, and leaves it after its final reply is written. A detach
  therefore answers after the replies of the decodes it waited for.
- The detach answers after the last unmap of the files it reports. A segment's opened pages are wiped when its last
  user lets go, before its mapping is unmapped, so they are wiped by then too. `unmapped_segments` names the digests
  whose mapping ended.
- While it waits, `index.list` shows the generation `detaching: true` with its `in_flight`. A new decode on the vault
  is refused `no_active_generation`.
- Reading on the host side never blocks the detach's own connection: the reply comes from a thread of its own.

## 6. Behaviour where the wire page left a choice

Tests are in `tests/`: `index_wire.rs` (IW), `exact_memory_wire.rs` (EW), `exact_memory_real_index.rs` (RI), and the
unit tests of `src/index_wire.rs` (U).

| Behaviour | Proved by |
|---|---|
| Linux refuses an unsealed descriptor; more than 64 descriptors on stage/attach is `invalid_input` and the connection stays usable | IW (64 descriptors in one frame; 65 and 66 refused); `transport` unit tests |
| one mapping per digest per vault, shared by its generations and staged pool | IW, U |
| a detach by the handle of a generation still draining waits for that drain and answers `unmapped_handles: []` | U |
| a following session's open needs an active generation (so `min_len_bytes` is checked against a stride at the open) | EW `a_session_binds_at_its_open_and_its_params_change_by_update` |
| the cursor is rebuilt at each decode from the decode's prompt ids, then grows by one entry per pick | EW (session decodes reproduce the stored text on continued sessions) |
| the params of an update persist only once its decode is admitted; a refused update changes nothing | EW `a_session_binds_at_its_open_and_its_params_change_by_update` |
| a sessionless decode with `generation: N` pins N only to enter; its decode holds the generation to its end | EW `sessionless_rounds_reproduce_the_stored_continuation_of_the_granted_scopes_only` |
| only granted scopes are read (a newer turn of an ungranted scope never wins) | EW, both models |
| a fork of a pinned session holds its own pin until its branch is claimed or replaced; a drop releases every pin | EW `a_fork_of_a_pinned_session_holds_its_own_pin_and_a_drop_releases_every_pin` |
| `session.import` restates the grant; the snapshot holds no binding; the restored session reads the vault again | EW `an_imported_session_reads_the_vault_again_with_the_restated_grant` |
| a refused stage leaves nothing staged or mapped; a refused stage or attach of a new vault leaves no vault (`unknown_index` after) | IW `a_refused_stage_or_attach_leaves_nothing_mapped_and_no_vault` |
| a detach without `force` waits for a running decode and answers after the unmap | EW `a_detach_without_force_waits_for_the_running_round_and_answers_after_the_unmap`, `…_for_a_keepsake_round_…` |
| a forced detach ends a running decode with `index_detached` and a pinned session's forks and decodes | EW `a_forced_detach_cancels_the_running_round_with_index_detached`, `a_forced_detach_ends_a_pinned_session_with_index_detached` |
| a page that does not open ends the decode with `exact_memory_failed` and nothing decoded | EW `a_page_that_does_not_open_ends_the_round_with_exact_memory_failed` (and its keepsake twin) |
| a keepsake token's bytes: a character is its UTF-8 (U+2581 a space), a byte token its byte, control and user-defined tokens add nothing | EW `the_table_of_the_character_tokenizer` |
| the lookup agrees with the rule fixtures through the real files in every layout (packed LZ4 or zstd, dense pair, tail, split) | RI |
| nothing masks the logits before the pick: the sampler's top-k, top-p and temperature act on the mixed logits; a draft is accepted only where it equals the mixed pick | `backend` unit test `a_mix_decides_the_pick_and_a_draft_is_checked_against_the_mixed_pick` |

## 7. Not built, and not proven

Not built:
- `ngram_copy`;
- `eval.run` with a binding: refused, so no `logits_stage` is reported for an evaluation;
- folding the binding (mode, params, scopes) and each decode's generation and digest into the session's compatibility
  value and the recorded-wire identity;
- token ids on streamed `token` events: ids come only in the final reply, with `return_token_ids`.

Not proven:
- no fixture model's tokenizer refuses the mode through the wire;
- the drafted path is tested on the reference backend only;
- the tests that hold a decode in flight rely on the socket's send buffer (Linux default) holding fewer token events
  than the decode sends;
- macOS was type-checked, not run;
- two `session.generate` of one session racing with different updates: the last one admitted wins; not tested.

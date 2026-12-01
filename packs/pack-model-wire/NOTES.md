# pack-model-wire: notes of the first build (the spine)

The three numbers, on the builders' machine with `tools/crate_seconds.sh pack-model-wire`, three times while other
builds ran (load 46 to 87): `cargo check` after a one-line edit 0.89 to 1.30 s; `cargo test` 8.32 to 15.35 s (17
tests; 4.2 to 5.8 s at load 42 one commit earlier); 2,709 lines of Rust, of which 2,280 code (the spine 1,410; the
twelve codec modules, signatures only, 870) and 429 tests.

## What this build is

One crate, fifteen packs: one declaration for each wire protocol (`wire_chat` ... `wire_image_comfyui`, the brief's
section 2), each filling the port `model.slot` with `<pack>.serve` and `<pack>.describe`; `wire_speech_hosted` also
fills `agentvoice.cloner`. The port's forms are spelled again in `src/forms.rs` from the offering packs' names files
(every place is marked `NAMES[model-routing]` or `NAMES[agent-voices]`). The codecs are twelve modules of signatures
whose bodies two other builders fill (the job's `PORTS.md`); the spine calls them only through those signatures.

- `serve`: the request is checked before it is built (the kind and codec the wire carries, a host its table has a
  row for), shaped by the wire's codec, sent ONCE through the wire's own port `<pack>.provider`, and its answer read
  by the codec or classed. A failure is bounded as the port's form says (detail 200 bytes at a character's edge, the
  8 earliest reset moments, a spent kind only on `quota_spent`). It never sends again and never walks.
- As the core is built, a request of class send is journalled and leaves after the commit; its answer is not handed
  back inside the act (need MW-1). `serve` then refuses `<pack>.answer_not_at_hand` and nothing leaves.
- A wire with no row of its table yet (System One, Soniox, VoxCPM2, Irodori and MOSS, ComfyUI: hosts of the owner's
  own, G19; sessions, G25) declares `serve` as a READ that answers `unsupported`: it reaches nothing outside.
- The image calls of the Gemini and OpenAI wires are ported in `media.rs` (values in, values out): the request and
  the answer, with their numbered fixes (FIX 8612, FIX 8615) as a property and cases. An OpenAI image edit is a
  multipart form: need MW-10; a video is a job read until done: not built.
- An embedding call sends one request per document (FIX 866) and its vectors are all of one width (the old
  `embed_released` of `openai_compat/media.rs`, ported in `body.rs` and `media.rs`).
- The check of a request against what its model can take (old `validate_capabilities`) is `capabilities.rs`, in
  the old order; the codecs call it. The port's request carries no limits (MW-3): the spine hands limits not
  stated, which admit everything. `admit_raw_controls` of the old catalogue row is not carried (it needs the row).
- `describe` answers no model: a remote wire names none of its own; the catalogue's offers name the provider's.
- The cloner's entries: `clone_look` answers `CannotTell` (it cannot ask: never "not there"); `clone_make` and
  `clone_delete` refuse `wire_speech_hosted.not_carried`: the port's request names no route or login (MW-4).

## The gate (brief section 6), sentence by sentence

| # | Sentence (short) | Result | Test, or the need |
| --- | --- | --- | --- |
| 1 | a `model.generate` on `wire_chat` is served: one POST, the parts in order, the usage | NOT PASSED | MW-1; the chat codec is not filled yet (group A); G17 |
| 2a | the key is in no byte handed to the body, row, receipt, intent or answer | NOT PASSED | MW-1 (no request leaves, so nothing can be shown) |
| 2b | a request the wire builds for a host other than the binding's destination is not sent | PASSED (by the wire's own table) | `a_request_the_wire_builds_for_a_host_other_than_the_bindings_destination_is_not_sent` (the service saw none, before the close and after the reopen); with a login the core holds the binding's destination (core news 02) |
| 3a | the kept secret marked paid, no hold: the use is refused | NOT PASSED | G103, MW-1 |
| 3b | the owner's own server with no paid mark passes on `model.attempt.free` | NOT PASSED | G19 (no row can name his host), G17 |
| 4 | 429 with reset to `rate_limited` with that reset; refused body to `invalid_request`; drop after send to `cut_after_send`; one request seen | NOT PASSED | MW-2 (no headers in `FarAnswer`), MW-1; the classing codecs are not filled |
| 5 | a provider row with a host of the owner's own is served with no declaration changed | NOT PASSED | G17, G19 |
| 6 | the chain row survives a close and reopen; a forgotten id costs one full input; the row goes with the run | NOT PASSED | MW-3 (no run id in the port's request), G25, MW-1 |
| 7 | a second run does not read the chain row of the first | NOT PASSED | MW-3 |
| 8 | a DELETE of a voice is admitted only as its own destructive act and removes no row | NOT PASSED | MW-4 (the cloner's request names no route or login) |
| 9 | an erase of the rows a call was served from finds none of their content in this pack's table | NOT PASSED | MW-3: the chain row is not written yet, so the scan would prove nothing |

Also proved, pure: the one width of an embedding call (a property), the check before build (each capability asked in turn; limits not stated admit all), the Gemini image answer (images first, then text, no thought, filtered or empty with no image,
the usage as reported and none when none) and the OpenAI image answer (one whole image of the asked type, else empty).

Also proved: `a_request_is_checked_against_what_the_wire_carries_before_it_is_built_and_nothing_is_sent` (the old
rule of the filler's entry) and, of the four every pack owes, the first in part:
`every_wire_installs_beside_the_offering_pack_and_is_reached_as_the_filler_the_caller_names` (installed by the core's
verb and one tick, each wire reached as the filler its caller names). Not done: close-reopen-tick, the second
reader, the erase with the body switched off: the packs write no row yet.

The stand-in service (`tests/model_wire/sentences.rs`) answers a chat completion in the shape of the old
`crates/oneiron-llm/src/openai_compat/tests.rs`; no test reaches a request that leaves yet. The stand-in caller
(`tests/model_wire/caller.rs`) offers `model.slot` with the names file's forms: the model pack has not landed.

## Old lines

| Piece | Old files (lines) | New |
| --- | --- | --- |
| The declarations and the table of requests (REWRITE) | `crates/oneiron-llm/src/lib.rs` 17, `crates/oneiron-gen/src/lib.rs` 19, `crates/oneiron-speech/src/lib.rs` 42 | `lib.rs`, `declaration.rs`, `requests.rs`: 464 |
| The filler's entry (PORT, the serve path only) | `oneiron-llm/src/anthropic/{backend 245, transport 93, mod 31}.rs`, `openai_compat/{backend 269, transport 131, mod 47}.rs`, `gemini/{mod 91, transport 36}.rs` = 943; `openai_compat/media.rs` (427) not yet | `body.rs`: 259 |
| The image calls (PORT) | `crates/oneiron-gen/src/gemini/mod.rs` image path (about 120 of 575), `openai_compat/image.rs` generation and answer (about 140 of 283) | `media.rs`: 137 |
| The embedding call (PORT) | `crates/oneiron-llm/src/openai_compat/media.rs` `embed_released` (about 95 of 427) | `body.rs` `serve_embed`, `media.rs` `one_width`: about 50 |
| The check before build (PORT) | `crates/oneiron-llm/src/openai_compat/backend.rs` lines 161 to 270 (110) | `capabilities.rs`: 50 |
| The engine's part and error types (forms) | `crates/oneiron-model/src/llm/{protocol 558, error 479}.rs`, in part | `forms.rs`: 424 (the two ports' forms and the codecs' shared types) |
| The codecs (COPY and values-in-values-out PORT) | 9,038 old lines, by module in the job's `PORTS.md` | 848 lines of signatures; bodies by two other builders |

## What stays after an erase

Nothing of this pack: it writes no row today. The one kind, `wire_responses.chain`, holds the provider's id of an
earlier answer and its time, no content; it stays on one machine and goes when the run ends (not built: MW-3).

## Not done, each with its reason

- The codec bodies: by two other builders (groups A and B of `PORTS.md`); their branches are merged on the lead's word.
- The call of the rerank and hosted speech codecs from `serve`; the image edit (MW-10) and the video jobs (a send,
  then reads until done: several requests in one attempt, MW-1 first).
- The rest of the old `crates/oneiron-llm/src/openai_compat/media.rs` (the media client, preflight, the
  transcription and speech calls) and the image backends' other parts (`crates/oneiron-gen/src/openai_compat.rs`, `openrouter/backend.rs`).
- Keys read by no code yet, each waiting for its codec or need: `wire_responses.socket` (G25), `wire_rerank.batch_documents`,
  `wire_system_one.*`, `wire_image_comfyui.*`, `wire_speech_irodori.*` (G19), `wire_speech_voxcpm2.frame_max_bytes`,
  `wire_speech_soniox.*` (G25). The kind `wire_responses.chain` and its effect are declared and not written (MW-3).
- The Responses chain row: MW-3 (no run id). The socket: G25.
- The check against the model's limits is built but has nothing to check: the port's request carries no limits
  (MW-3); `ModelLimits::not_stated()` is handed to the codecs until it does.
- The live speech wires (`voice_cascade/our_voice.rs`, `voxcpm2.rs`, `hosted_tts.rs`, the server's `soniox.rs`): only
  their frame codecs can be built before G25.

## Names other packs lean on

The fifteen pack names (a `model.provider` row's `filler`), the entries, the codec names of `Route::codec`, the kind,
the keys and the table of requests: in the job's `NAMES.md` (names commit e338b9e0, codec names ee4d03e4).

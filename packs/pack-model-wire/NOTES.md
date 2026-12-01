# pack-model-wire: notes after the mend run on the second reading

The three numbers, on the builders' machine while other builds ran (load 42 to 49): `cargo check` after a one-line
edit 0.58 and 0.62 s; `cargo test` 3.1 s warm and 4.6 s after an edit (100 tests: 92 in the crate, 8 through the
base host); 8,174 lines of Rust, of which 6,150 code and 2,024 tests (`tools/check_budget.py`). The mend run added
250 lines of code and 274 of tests.

## What this build is

One crate, fifteen packs: one declaration for each wire protocol (`wire_chat` ... `wire_image_comfyui`, the brief's
section 2), each filling the port `model.slot` with `<pack>.serve` and `<pack>.describe`; `wire_speech_hosted` also
fills `agentvoice.cloner`. The port's forms are spelled again in `src/forms.rs` from the offering packs' names files.
The spine (`lib.rs`, `declaration.rs`, `requests.rs`, `forms.rs`, `body.rs`, `capabilities.rs`, `media.rs`) and the
codec modules of two other builders were three branches; this run merged them and filled what was left open.

- `serve`: the request is checked before it is built (the kind and codec the wire carries, a host its table has a
  row for, a deadline that has not passed, the limits of its model, a mask only on a wire that carries one), shaped by the wire's codec, sent ONCE
  through the wire's own port `<pack>.provider`, and its answer read by the codec or classed, with the headers the
  core hands on. An embedding call is one request per document (FIX 866); a rerank call one request per batch of the
  Setting `wire_rerank.batch_documents` (FIX 9514). It never sends again and never walks.
- As the core is built, a request of class send is journalled and leaves after the commit; its answer is not handed
  back inside the act (need MW-1). `serve` then refuses `<pack>.answer_not_at_hand` and nothing leaves. The entry is
  not held: no ask is opened.
- Codecs that `serve` calls today: chat completions, Messages, Gemini, Responses (one turn, no chain row), the
  embeddings (two shapes), rerank, the transcription and hosted speech (three providers), the image calls of the
  OpenAI wire (generation, edit as a form, masked edit as JSON), of the Gemini wire and of the OpenRouter wire.
- A wire with no row of its table yet (System One, Soniox, VoxCPM2, Irodori and MOSS, ComfyUI: hosts of the owner's
  own, need G19; sessions, need G25) declares `serve` as a READ that answers `unsupported`. Their codecs are built
  and tested as values (frames, packing, shapes); nothing calls them from `serve`.
- ONE multipart writer, `src/multipart.rs` (marked with need MW-10: a writer in the contract): the voice clone, the
  transcription, the image edit and the ComfyUI upload are written by it. Its boundary is the fingerprint of what the
  form holds; a name that would break a header line, and a value in which the boundary stands, are refused.
- ONE stream assembly (`wire_common::Assembly`): the chat, Messages, Gemini and Responses stream readers stand on it.
  `src/wire_common.rs` also holds the limit reading and the parameters every wire shares. No
  reader is called from `serve` (the core carries no streamed answer: need G42).
- `describe` answers no model: a remote wire names none of its own.
- The cloner's entries: `clone_look` answers `CannotTell`; `clone_make` and `clone_delete` refuse
  `wire_speech_hosted.not_carried`: the port's request names no route or login (line MW-4, NAMES[agent-voices]).

## The gate (brief section 6), sentence by sentence

| # | Sentence (short) | Result | Test, or the need |
| --- | --- | --- | --- |
| 1 | a `model.generate` on `wire_chat` is served: one POST, the parts in order, the usage | NOT PASSED | MW-1 (and G17). Proved today, which is NOT the sentence: `a_chat_request_its_codec_builds_reaches_the_send_unheld_and_is_refused_for_mw_1_so_nothing_leaves_and_no_row_holds_its_words` (the codec builds, no ask opens, MW-1's word, the service saw nothing before the close and after the reopen, no stored row holds the words) |
| 2a | the key is in no byte handed to the body, row, receipt, intent or answer | NOT PASSED | MW-1 (no request leaves, so nothing can be shown) |
| 2b | a request the wire builds for a host other than the binding's destination is not sent | NOT PASSED | MW-1. The broker's judgement of a kept login's binding (`secret.binding_not_on_record`, `secret.wrong_destination`) runs when a journalled request is about to leave, after the commit; a wire's act is refused before it commits an intent, so a request with a login bound to one host and built for a second declared host never reaches the broker: the proof (the broker's word, no request at either service) has no door. Proved today, which is NOT the sentence, and with no login: a host no row of the wire names is no route (`a_request_for_a_host_no_row_of_the_wire_names_is_no_route_and_nothing_is_sent`); a path no row covers is the Gate's `gate.request_not_declared` (`a_request_built_for_a_path_no_row_of_the_wire_covers_is_refused_as_not_declared_and_not_sent`) |
| 3a | the kept secret marked paid, no hold: the use is refused | NOT PASSED | MW-1. The broker already refuses a paid use with no hold (`secret.paid_without_hold`) at the same judgement as 2b, after the commit: no door from a wire's act. G103 (the hold carried into a nested call) is for the paid use that passes, not for this refusal |
| 3b | the owner's own server with no paid mark passes on `model.attempt.free` | NOT PASSED | G19 (no row can name his host), G17 |
| 4 | 429 with reset to `rate_limited` with that reset; refused body to `invalid_request`; drop after send to `cut_after_send`; one request seen | NOT PASSED | MW-1. MW-2 is built: `settle` hands the far answer's headers to the classing. The classing itself is proved as values in each codec's tests (the limit reading of `wire_common.rs`, `rerank::tests::a_batch_answer_scores_each_index_once_and_a_status_is_one_failure_class`, a Responses stream cut as `cut_after_send`) |
| 5 | a provider row with a host of the owner's own is served with no declaration changed | NOT PASSED | G17, G19 |
| 6 | the chain row survives a close and reopen; a forgotten id costs one full input; the row goes with the run | NOT PASSED | no run id in the port's request (the offering pack waits for the core's G83), G25, MW-1 |
| 7 | a second run does not read the chain row of the first | NOT PASSED | the same: no run id |
| 8 | a DELETE of a voice is admitted only as its own destructive act and removes no row | NOT PASSED | MW-4 (the cloner's request names no route or login) |
| 9 | an erase of the rows a call was served from finds none of their content in this pack's table | NOT PASSED | the chain row is not written (no run id): a scan would prove nothing |

Also proved through the base host and the real Gate:
- `every_wire_with_a_filled_codec_builds_a_request_its_own_table_covers_and_meets_the_refusal_of_mw_1`: twelve
  routes (chat, Messages, Gemini, Responses, two embedding shapes, the transcription, a Speak call, three image
  wires, rerank) each build a request whose host, method and path a row of the wire's own table covers; no entry is
  held; nothing leaves. It proves the building and the table, not a served call.
- `a_request_its_model_cannot_take_a_mask_for_a_wire_that_carries_none_and_a_speak_call_with_no_voice_end_before_anything_is_sent`
  (the old rule "a request is checked against what the model can take before it is built", with the limits of the
  port's request).
- `a_request_is_checked_against_what_the_wire_carries_before_it_is_built_and_nothing_is_sent`.
- `a_call_whose_deadline_has_passed_ends_as_a_timeout_before_a_request_is_built_and_nothing_is_sent` (the port's
  one deadline; a request in flight is not cut at it: need MW-16).
- Of the four every pack owes, the first in part:
  `every_wire_installs_beside_the_offering_pack_and_is_reached_as_the_filler_the_caller_names`. Not done:
  close-reopen-tick, the second reader, the erase with the body switched off: the packs write no row yet.

The stand-in service answers a chat completion in the shape of the old
`crates/oneiron-llm/src/openai_compat/tests.rs`; no test reaches a request that leaves yet (MW-1). The stand-in caller
(`tests/model_wire/caller.rs`) offers `model.slot` with the names file's forms: the model pack has not landed.

## Old lines, by module

The last column is the count before the mend run; what the mend run added is in the section after the table (the
old `output_cap.rs`, 62 lines, in 30 of `wire_common.rs`; the old `tts/openai_compat.rs` `prepare_speech`, about 60,
in about 45 of `speech_hosted.rs`; the checks and settings of the old ComfyUI `render`, about 45, in about 45).

| Module | Old files it stands for (lines) | New (code / tests) |
| --- | --- | --- |
| `lib.rs`, `declaration.rs`, `requests.rs` (REWRITE) | `oneiron-llm/src/lib.rs` 17, `oneiron-gen/src/lib.rs` 19, `oneiron-speech/src/lib.rs` 42 | 466 |
| `body.rs` (PORT, the serve path) | `oneiron-llm/src/anthropic/{backend 245, transport 93, mod 31}.rs`, `openai_compat/{backend 269, transport 131, mod 47}.rs`, `gemini/{mod 91, transport 36}.rs` = 943; `embed_released` of `openai_compat/media.rs` (95 of 427); `generate` of `oneiron-server/src/models/rerank.rs` (about 70) | 387 |
| `capabilities.rs` | `openai_compat/backend.rs` lines 161 to 270 (110) | 48 |
| `forms.rs` | part of `oneiron-model/src/llm/{protocol 558, error 479}.rs` | 442 |
| `messages.rs` (COPY) | `anthropic/{wire 497, wire/cache 170, stream 275, options 149, tests 203}.rs` = 1,294 | 640 / 151 |
| `chat.rs` (COPY) | `openai_compat/{wire 583, stream 263, options 84}.rs` = 930 | 387 / 71 |
| `wire_common.rs` (PORT) | `oneiron-model/src/llm/{limit 316, assembly 366}.rs` | 357 / 26 |
| `gemini.rs` (COPY) | `gemini/{wire 241, stream 282, tests 218}.rs` = 741 | 284 / 60 |
| `embed.rs` (COPY) | `openai_compat/media/{embed_shape 246, prepare 151}.rs`, `indexed_vectors` 21 = 418 | 201 / 49 |
| `responses.rs` (COPY) | `openai_compat/responses.rs` 349 (about 230), `responses/{chain 85, output 136, turn 201, stream 282}.rs`; of the stream, the accumulator (about 170; its poll loop is the broker's) | 545 / 129 |
| `rerank.rs` (PORT) | `oneiron-server/src/models/rerank.rs` 400 (`parts`, `indexed_scores`, the classing), `rerank/batches.rs` 140; `rerank/outcome.rs` 109 not carried (the partial) | 115 / 75 |
| `image_request.rs` (COPY) | `oneiron-gen/src/gemini/{prepare 210, clip_length 56}.rs`, `openai_compat/prepare.rs` 88, `openrouter/wire.rs` 151, fields of `openai_compat/image.rs` = about 580 | 403 / 76 |
| `media.rs` (PORT) | image paths of `oneiron-gen/src/gemini/mod.rs` (about 120 of 575) and `openai_compat/image.rs` (generation, answer, `reference_edit`, `masked_edit_body`: about 220 of 283); `oneiron-speech/src/asr/openai_compat.rs` 227 (request and answer: about 90) | 232 (tests in `tests.rs`) |
| `multipart.rs` | the forms written by hand in two wires; the old code used its HTTP client's writer | 76 / 28 |
| `comfyui.rs` (PORT) | `oneiron-gen/src/comfyui.rs` 420, shapes only | 194 / 62 |
| `speech_hosted.rs` (COPY) | `oneiron-speech/src/tts/{cartesia 28, elevenlabs 17, hosted 114}.rs`, `design/` 240 = 399 | 226 / 54 |
| `voxcpm2.rs` (COPY) | `oneiron-speech/src/tts/voxcpm2.rs` 141, frames of `voice_cascade/voxcpm2/pcm.rs` | 134 / 62 |
| `soniox.rs` (PORT) | `oneiron-speech/src/asr/soniox.rs` 222 without transport; `config`, `carry` and the carried part of `set_aside` of `oneiron-server/src/models/soniox.rs` (about 110 of 669) | 235 / 88 |
| `irodori.rs` (PORT) | about 300 of `oneiron-speech/src/tts/irodori_moss*` 938; `voice_cascade/speakable.rs` 51 | 142 / 55 |
| `system_one.rs` (PORT) | `oneiron-llm/src/systemone/{pack 179, mod (about 290 of 695)}.rs`, `criteria.rs` 120 | 398 / 112 |

## The second reading (1 HIGH, 36 MED, 8 LOW): what the mend run did

Mended, each at its root with a named test that was red (or did not compile) before the mend:
- Gate 2b is NOT PASSED and its test is named for what it proves (the table above).
- The reset a provider names in its limit HEADERS is read, a wait apart from a moment, only for a limit that is
  spent (`wire_common::header_resets`; the old `limit.rs` read `Retry-After` and the body only).
- The port's deadline: a call past it ends as `timeout` before a request is built.
- No wire names a video codec (`openai.video` and `gemini.video` are gone from the codec names until a video job is
  carried; the rows of the video paths stay declared).
- Hosted speech: text parts only, joined by blank lines, ONE voice (typed or a raw `voice` param, never both), the
  caller's params beside the fixed fields and none that names one; the OpenAI speech codec is ported (`alloy` and
  MP3 by default, the encoded audio handed on as it came).
- One `Finish::of_provider` for every codec: a provider's finish reason that begins with `fallback:` or `authored:`
  is stored behind `provider:` (only the Responses codec did it).
- The one stream assembly refuses a tool fragment under another id or name than its part opened with; the chat
  reader lends its header instead of copying it for each fragment.
- One `apply_output_cap` for the chat, Messages, Gemini and Responses builders: every spelling of the cap leaves the
  body, the tightest one asked is held to the model's `max_output_tokens`; the Messages Setting stands only when none
  is asked. NOT kept from the old `output_cap.rs`: it sent its provider's CONFIGURED ceiling also when nothing was
  asked; the port's request carries the model's own maximum, which its provider holds by itself, so nothing is
  written then.
- Embeddings: a usage that counts no tokens is unknown, not zero; a media part is refused for the provider's own
  embeddings host (it takes `input` only) and still built for a model server's.
- Images: a call that asks for its image as a link (`response_format` other than `b64_json`) is refused before it
  is sent, on the OpenRouter wire and on its twin, the OpenAI image wire.
- Rerank: a fixture of the hosted provider's documented answer pins that a search unit is never counted as a token.
- Soniox: a token's times and confidence are carried as optional numbers, absent apart from zero.
- Irodori and MOSS: audio at another rate than the server was configured for is refused.
- ComfyUI: the workflow names its width, height, params and reference slots; a render is checked whole before the
  first upload (`check_render`) and every field and slot is filled.
- The cloner's test counts its DELETE rows and proves the delete entry alone reaches the delete operation.

Read and found to be no fault of this pack:
- `serve` declared as reversible work: the offering pack's names file orders it ("declare `serve` as reversible
  work that is not held") until a send is answered inside the act; it calls `serve` today only for an offer that is
  not paid. Marked `// NAMES[model-routing]` in `declaration.rs`.
- The declaration against the brief's section 2: the three refusal words are each used by every wire's body; the
  port `<pack>.provider` is how a wire's requests leave (the guide, parts 5 and 6); the entries' names in the Grant
  asked are the offering pack's names file; `PACK.md` is the guide's (the folder of a pack). No name is unused.
- The class of the cloner's delete entry: the offering pack's names file states an outbound send. The brief's
  sentence 8 says "of class destructive": a line for the lead (MW-17), marked `// NAMES[agent-voices]`.

## Rules of the old codecs: what the run before mended, and what still waits

Mended in this run, each with a test: the Responses stream reader; VoxCPM2's `text_pieces` (the worker's
`max_text_bytes` and `max_header_bytes`) and `start_frame` (byte counts, refused past the decoder bound); Soniox's
carry across segments and the language hints of its first frame; System One's model pin in the body, the refusal of
a reply that names another model, and the native budget `budget_ms`; ComfyUI's bound on an uploaded reference (the
Setting `wire_image_comfyui.image_max_bytes`) and its 1 MiB bound on a JSON answer; the image edit and the
transcription (they waited for a multipart writer); the masked image edit, the voice of a Speak call and the check
against the model's limits (they waited for fields of the port's request, published during this run).

Every place that waits for another pack's form is marked `// NAMES[...]` in the code:

| Place | Old rule with no input yet | Waits for |
| --- | --- | --- |
| `chat.rs` `build_request` | the solo flag, the prefill mark, an assistant message's reasoning history, the unversioned path, a local model's `chat_template_kwargs`, the usage bound to the model asked (FIX 8314) | `model-routing`: more of the model's row than its limits |
| `chat.rs` `parse_response` | token scores (`logprobs`) | `model-routing`: a place in the answer |
| `responses.rs` `build_turn` | a seat's effort pin, the solo field, the default `reasoning.summary` | `model-routing`: the seat, a summary ability |
| `image_request.rs` `openrouter_build_image_request` | the row's `max_pixels`, `max_references`, `allowed_params`, prompt templates | `model-routing`: the row |
| `image_request.rs` `openai_prepare_video` | a video call is told from an image call | `model-routing`: a kind of call |
| `speech_hosted.rs` `build_speech` | the characters spoken | `model-routing`: a place in the usage |
| `capabilities.rs` `admit` | the admission of a raw provider control by the catalogue's row of the model | `model-routing`: the allowed controls of the model |
| `rerank.rs` `batch_answer` | the hosted provider's search units | `model-routing`: a unit in the usage that is no token |
| `declaration.rs` `serve` | the class of a send that leaves for a paid provider, with its losses | `model-routing`: MR-5, MR-6 and the core's MW-1 |
| `declaration.rs` `clone_delete` | "of class destructive" (the brief's sentence 8) | `agent-voices`: the class its names file states (line MW-17) |
| `media.rs` `transcription_answer` | the seconds heard (`audio_ms`), a worker's inference receipts (FIX 8318) | `model-routing`: a place in the usage |
| `rerank.rs`, `body.rs` `serve_rerank` | the partial answer after a later batch failed (FIX 11228) | `model-routing`: a partial in the answer (line MW-11) |
| `body.rs` `clone_look`, `declaration.rs` | the clone's make, look and delete at the provider | `agent-voices`: the route and the login's handle (line MW-4) |

## What stays after an erase

Nothing of this pack: it writes no row today. The one kind, `wire_responses.chain`, holds the provider's id of an
earlier answer and its time, no content; it stays on one machine and goes when the run ends (not written: no run id).

## Not done, each with its reason

- A served call: need MW-1. Every sentence of the gate waits for it or for G17, G19, G25, G103.
- A request in flight is not cut at the call's deadline: the request frame carries none (need MW-16).
- The Responses chain row (REWRITE) and the socket: no run id in the port's request; G25.
- The video jobs of the image wires (a send, then reads until done: several requests in one attempt, MW-1 first);
  `crates/oneiron-gen/src/openai_compat.rs` and `openrouter/backend.rs` beyond their request and answer shapes.
- OpenAI hosted speech: the characters spoken (the port's usage has no place) and a worker's receipts.
- System One: the fitting of each image to `wire_system_one.image_edge_max` and an image's name in the state (the
  old downscale needs an image codec this crate does not name). Embeddings: the two further shapes
  of the old `embed_shape.rs`. Irodori: the queue of pending answers (the walk tries again; the pack holds no queue).
- Keys read by no code yet: `wire_chat.refusal_message_max_bytes` (a failure's detail holds the provider's code,
  never its words, so nothing is cut to it), `wire_responses.socket` (G25), `wire_system_one.*`,
  `wire_image_comfyui.*`, `wire_speech_irodori.*` (their codecs take them as parameters; no `serve` row, G19),
  `wire_speech_voxcpm2.frame_max_bytes`, `wire_speech_soniox.*` (G25).
- The live speech wires (`voice_cascade/our_voice.rs`, `voxcpm2.rs`, `hosted_tts.rs`, the server's `soniox.rs`
  beyond its frames): a session of the broker, G25.

## Names other packs lean on

The fifteen pack names (a `model.provider` row's `filler`), the entries, the codec names of `Route::codec`, the kind,
the keys and the table of requests: in the first job's `NAMES.md`. CHANGED by the mend run: the codec names
`openai.video` and `gemini.video` are gone (no wire builds a video); `openai.speech` is built. This run TOOK three names of the
offering pack (its names of commit 1d3e86e4): `SlotRequest.limits`, `SlotRequest.voice`, `Part::ImageMask`.

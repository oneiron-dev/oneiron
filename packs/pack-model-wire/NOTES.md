# pack-model-wire: notes after the eighth run (the core's fill_outcome, a delete's 404 read one way, gate 8's class half)

The three numbers, on the builders' machine while other builds ran (load 9 to 16): `cargo check` after a one-line
edit 0.5 s; `cargo test` 3.5 s warm (126 tests: 111 in the crate, 15 through the base host); 9,623 lines of Rust,
of which 6,610 code and 3,013 tests (`tools/check_budget.py`). The seventh run added 170 lines of code and removed 38 (the rerank arm and the two
outcome entries in `body.rs`, the told forms and the sent row in `forms.rs`, the kind and the entries in
`declaration.rs` and `lib.rs`), and added 129 lines of tests.

## What this build is

One crate, fifteen packs: one declaration for each wire protocol (`wire_chat` ... `wire_image_comfyui`, the brief's
section 2), each filling the port `model.slot` with `<pack>.serve` and `<pack>.describe`; `wire_speech_hosted` also
fills `agentvoice.cloner`. The slot port's forms are named from the crates `model-routing` publishes them in
(`forms-model-slot`, `forms-model-call`), the cloner's from the one `agent-voices` publishes them in
(`forms-agent-voices`). The spine (`lib.rs`, `declaration.rs`, `requests.rs`, `forms.rs`, `body.rs`, `capabilities.rs`, `media.rs`) and the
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
  embeddings (four shapes), rerank, the transcription and hosted speech (three providers), the image calls of the
  OpenAI wire (generation, edit as a form, masked edit as JSON), of the Gemini wire and of the OpenRouter wire.
- A wire whose body builds no request yet (System One and ComfyUI, hosts of the owner's own: rows at the bound
  login's destination, served after MW-1; Soniox, VoxCPM2, Irodori and MOSS: sessions, need G25) declares `serve` as
  a READ that answers `unsupported` and calls no operation. Their codecs are built and tested as values (frames,
  packing, shapes); nothing calls them from `serve`.
- ONE multipart writer, `src/multipart.rs` (marked with need MW-10: a writer in the contract): the voice clone, the
  transcription, the image edit and the ComfyUI upload are written by it. Its boundary is the fingerprint of what the
  form holds; a name that would break a header line, and a value in which the boundary stands, are refused.
- ONE stream assembly (`wire_common::Assembly`): the chat, Messages, Gemini and Responses stream readers stand on it.
  `src/wire_common.rs` also holds the limit reading and the parameters every wire shares. No
  reader is called from `serve` (the core carries no streamed answer: need G42).
- `describe` answers no model (a remote wire names none of its own) and says `serve_keeps_no_answer`, read from the
  declaration of the serve entry: the Gate keeps no answer of it, so the offering pack may hand it a call off the
  record.
- The cloner's entries (`agentvoice.cloner`, as `shared/names/agent-voices.md` publishes it since its MW-4 and
  MW-17): each is handed the caller's request and nothing of the caller's pack. The provider's codec, the host, the
  base path and the login's handle are the request's `route`; nothing the route gives is looked up, and the login is
  named by its handle only (the broker places the value). A route with a codec that clones no voice is refused
  `not_carried`; one with no host, a host no row of the wire's table covers, or no login is refused
  `clone_route_refused` (not the failure class `route_refused` that `serve` hands on), and nothing is sent. Every
  call to Cartesia, the make, the look and the delete, names `cartesia-version` (old `design/cartesia.rs` lines 3-4).
  - `clone_make` (write, `checkin.class.outbound_send`, undo one-way): ONE multipart request that makes the voice,
    its `description` the make's act id (`made by act <hex>`). The send is journalled and leaves at the commit: the
    entry answers `Making` with no id. An answer inside the act (a later core) is read as before: the id and the
    provider's own state; a status of no success is `provider_refused`.
  - `clone_look` (read): the account's OWN voices (ElevenLabs `GET /v1/voices`, one list; Cartesia
    `GET /voices?is_owner=true&limit=100`, then `starting_after=<the last id>` while the page says `has_more`, up to
    the Setting `wire_speech_hosted.clone_look_pages_max`, no bound while it is not set), the voice found by the
    make's act id in its description: `Made` with its id and state (ElevenLabs: verified there, or awaiting its
    verification). No match on the pages read, a page past the bound, a cursor the list already gave, or an answer
    that does not read, is `CannotTell`: neither vendor documents a list as proof that a voice is not there, so this
    entry never answers `NotThere`.
  - `clone_delete` (write, `checkin.class.delete_items`, undo one-way, declares `Loss::DataWithNoCopy`): ONE
    `DELETE` of the voice. `deleted` is true only when the provider answered success inside the act. `deleted: false`
    means NOT KNOWN YET, never "the provider did not delete": a delete journalled to leave at the commit (MW-1), or an
    answer that proves neither end (`delete_end`: a 404, a 410, a 5xx). A refusal of the request (any other 4xx) is
    refused, `<pack>.provider_refused`: not deleted. The landed offerer records `false` as `deleted: None`; the
    delete's outcome entry then tells the end.
  - A 404 at a delete (the lead's ruling of the eighth run): told as deleted only on the provider's own proof that it
    holds no such voice. The wire has NEITHER proof: no not-found form of either vendor is checked against its
    documentation here (no web; the stand-in answers ElevenLabs' error shape `{"detail":{"status","message"}}` with
    `voice_not_found`, read from the error shape only), and the look proves no absence (`CannotTell` above). So a 404
    is NOT CONFIRMED on both paths: inline `deleted: false`, told as nothing (`deleted: None` at the offerer), never
    "not deleted" and never "deleted". The core tells a far side's 4xx after the commit as `Failed` with its word and
    no status, so every failed delete is told as nothing until MW-24 (the far side's answer on a failed send).
  - The told end (`clone_make_end`, `clone_delete_end`; only the core calls them, class `standing_grant_work`, never
    held, no guarded effect, each named in its sending entry's `on_outcome`). The core tells an end under the
    request's key (`OutcomeTold.act`, the outer call's id, and `.request`), NOT under the offerer's act id, so the
    make and the delete entry keep `CloneMake.act` / `CloneDelete.act` in a plain row `wire_speech_hosted.clone_sent`
    keyed by the `RequestKey` their journalled answer names, at their place. The outcome entry reads that row (a row
    out of its place is no row), calls `agentvoice.cloner.told` filled by `agentvoice` at its `cx.place` (the place
    the sending entry was handed), and deletes the row in its own batch. Sent with a success: a make done with the
    voice id read from the answer (ElevenLabs `voice_id`, Cartesia `id`), a delete done; sent with no success: not
    done, `<pack>.provider_refused` (a delete: as `delete_end` reads it); failed: a make not done, the core's word; a
    delete told as nothing (MW-24). NOT CONFIRMED is told as nothing
    (`NAMES-GAP[agent-voices]`: `CloneTold` has no field for a doubt): the pointer stays for a look, the row goes.
  - What the Gate asks of `clone_delete` under the shipped defaults: its judgement of a call reads the declared
    losses only for a secret leaving (`core-gate-read/src/judge.rs` line 128) and money leaving
    (`core-pack-api/src/declaration.rs` line 347); `DataWithNoCopy` is read when a pack is upgraded
    (`core-pack/src/catalogue.rs` lines 388-401: a version that adds or drops a verb's loss is a changed loss). At a
    call, the drop act is asked as `checkin.class.delete_items` (agent-voices' own class for the drop): a Deputy's
    drop is asked (gate 8), the Owner's is not. That the core judges the entry's own class is NOT witnessed through
    the base host (gate 8's class half).

## The gate (brief section 6), sentence by sentence

| # | Sentence (short) | Result | Test, or the need |
| --- | --- | --- | --- |
| 1 | a `model.generate` on `wire_chat` is served: one POST, the parts in order, the usage | NOT PASSED | MW-1 (and G17). Proved today, which is NOT the sentence: `a_chat_request_its_codec_builds_reaches_the_send_unheld_and_is_refused_for_mw_1_so_nothing_leaves_and_no_row_holds_its_words` (the codec builds, no ask opens, MW-1's word, the service saw nothing before the close and after the reopen, no stored row holds the words) |
| 2a | the key is in no byte handed to the body, row, receipt, intent or answer | NOT PASSED | MW-1 (no request leaves, so nothing can be shown) |
| 2b | a request the wire builds for a host other than the binding's destination is not sent | NOT PASSED | MW-1. The broker's judgement of a kept login's binding (`secret.binding_not_on_record`, `secret.wrong_destination`) runs when a journalled request is about to leave, after the commit; a wire's act is refused before it commits an intent, so a request with a login bound to one host and built for a second declared host never reaches the broker: the proof (the broker's word, no request at either service) has no door. Proved today, which is NOT the sentence, and with no login: a host no row of the wire names is no route (`a_request_for_a_host_no_row_of_the_wire_names_is_no_route_and_nothing_is_sent`); a path no row covers is the Gate's `gate.request_not_declared` (`a_request_built_for_a_path_no_row_of_the_wire_covers_is_refused_as_not_declared_and_not_sent`) |
| 3a | the kept secret marked paid, no hold: the use is refused | NOT PASSED | MW-1. The broker already refuses a paid use with no hold (`secret.paid_without_hold`) at the same judgement as 2b, after the commit: no door from a wire's act. G103 (the hold carried into a nested call) is for the paid use that passes, not for this refusal |
| 3b | the owner's own server with no paid mark passes on `model.attempt.free` | NOT PASSED | G17, MW-1 (the free request must be answered inside the act too). A host of his own has its rows at the bound login's destination since the tenth run (System One, ComfyUI) |
| 4 | 429 with reset to `rate_limited` with that reset; refused body to `invalid_request`; drop after send to `cut_after_send`; one request seen | NOT PASSED | MW-1. MW-2 is built: `settle` hands the far answer's headers to the classing. The classing itself is proved as values in each codec's tests (the limit reading of `wire_common.rs`, `rerank::tests::a_batch_answer_scores_each_index_once_and_a_status_is_one_failure_class`, a Responses stream cut as `cut_after_send`) |
| 5 | a provider row with a host of the owner's own is served with no declaration changed | NOT PASSED | G17, MW-1 (System One's and ComfyUI's rows stand at the bound login's destination since the tenth run; their serve is not built). The test of an unlisted host proves the opposite of the sentence on purpose: today such a host is no route |
| 6 | the chain row survives a close and reopen; a forgotten id costs one full input; the row goes with the run | NOT PASSED | no run id in the port's request (the offering pack waits for the core's G83), G25, MW-1 |
| 7 | a second run does not read the chain row of the first | NOT PASSED | the same: no run id |
| 8 | a DELETE of a voice is admitted only as its own destructive act and removes no row | PART: the class half NOT PASSED | WHAT LACKS for the class half: a door through the base host in which an ask SEEN is of the class of the wire's own entry `wire_speech_hosted.clone_delete`. The one ask the door sees is of `agentvoice.target.drop`, the offerer's verb (its own `checkin.class.delete_items`, declared by agent-voices); the entry's class is read only from its declaration, so an entry declared reversible would leave every host-side assertion green. Such a door needs an outer act whose own class is not asked (a reversible offerer calling `agentvoice.cloner` delete): the port's only caller is the drop, and no example offerer is built (a next run). THE ACT HALF PASSED: `a_deputys_drop_is_asked_as_a_delete_and_after_the_yes_deletes_the_voice_once_and_removes_no_other_row`, through the base host with the real `agent-voices`: a Deputy (whom the core asks on `checkin.class.delete_items`; the Owner it never asks) drops the voice; the drop is held and the ONE open ask (`open_asks()`) is of class `checkin.class.delete_items`; nothing reaches the stand-in before the yes; after it ONE `DELETE`; a receipt after the yes names the verb `wire_speech_hosted.clone_delete`, and under it no row of either pack's tables changes but this wire's own `clone_sent` row (the drop's act id, no content; the core's `gate.*` and `run.*` record of the request); a scan of every stored row before and after the drop: the pointer is the ONE row that went, every other row stands byte for byte, the designed clips among them (but three rows of the core's own that the yes moves: `vault.head` and `vault.signer_seq`, where its log of signed acts ends, the Owner's yes `checkin.once_yes` being the ONE act signed since; and `wk` of `gate.model_number`, the last short number the Gate gave a work); once the delete's end is told the drop reads `deleted: Some(true)` and no `clone_sent` row is left. The declaration: `the_cloners_entries_declare_the_class_and_undo_the_offerers_page_states` (`checkin.class.delete_items`, one-way, `DataWithNoCopy`), `the_hosted_speech_wire_alone_declares_the_cloner_and_only_its_delete_entry_names_the_delete_operation`. Also `cartesias_make_look_and_drop_name_its_version_and_the_look_settles_the_voice_still_making` (the same drop at Cartesia, as the Owner) |
| 9 | an erase of the rows a call was served from finds none of their content in this pack's table | NOT PASSED | the chain row is not written (no run id): a scan would prove nothing |

Also proved through the base host and the real Gate, with the REAL offering pack `agent-voices` (landed) and a
stand-in only for the outside provider (`tests/model_wire/cloner_doors.rs`):
- `the_offering_packs_make_reaches_the_make_entry_with_one_request_and_the_look_settles_the_voice_still_making`:
  `agentvoice.target.make` (priced, on the Owner's line) reaches the make entry; ONE `POST /v1/voices/add` is counted
  at the stand-in, carrying the kept login placed by the broker (`xi-api-key`); the pointer is `Making`; the look
  finds the voice by the make's act id and settles it `Verified` with the provider's id; one read, no second make.
- `a_route_whose_host_no_declared_request_row_covers_leaves_nothing_and_writes_no_pointer`: the same make over a
  route whose host no row covers ends `agentvoice.make_failed`; the stand-in, reachable at both hosts, sees nothing;
  no pointer is stored.
- `the_cloners_forms_are_named_as_the_offering_pack_names_them`: the names of the three operations' forms. The forms
  are one type for both packs, in the crate `forms-agent-voices`, whose `kept_bytes.tsv` holds the bytes of each
  request and answer (every `CloneSeen` and `TargetState` variant).

The provider's stand-in answers as ElevenLabs does: the make's answer `{voice_id, requires_verification}` and a
voice's `voice_verification` are the shapes old `crates/oneiron-speech/src/design/elevenlabs.rs` reads; the list
`{voices: [...]}` with each voice's `description`, the clone form's `description` field and the delete's `{status}`
are ElevenLabs' own API reference (Voices: list, add, delete).

### The Cartesia stand-in (`cartesia()` in `tests/model_wire/cloner_doors.rs`), shape by shape

- Every call names `cartesia-version`, refused 400 without it: old `crates/oneiron-speech/src/design/cartesia.rs`
  lines 3-4 ("Every call names CARTESIA_VERSION"). The 400 and its body: NOT READ (Cartesia's page not opened here).
- `POST /voices/clone`, a multipart form of `name`, `language` and one `clip`: old `design/cartesia.rs` lines 14-37.
  Its `description` field: from Cartesia's API reference as the run before cited it, NOT READ by this run.
- The make's answer `{id, ...}`: old `design/cartesia.rs` lines 40-45 (`voice_id(body, "id")`). The other fields
  (`name`, `language`): NOT READ.
- `GET /voices` with `is_owner`, `limit`, `starting_after`, its answer `{data: [...], has_more}`, each voice's `id`,
  `description`, `is_owner`, and the first page of others' voices when `is_owner` is not asked (ten by default): the
  old code has no list of Cartesia's; NOT READ (Cartesia's API reference, Voices: list, as this run knows it,
  not opened here).
- `DELETE /voices/<id>`: old `design/cartesia.rs` lines 1-2 and 48-53. Its answer 204 with no body: NOT READ.
- The login in `x-api-key`: NOT READ (the old wire's key style is the provider client's; this door only shows the
  broker places the kept login in the header it was kept for).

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
- The forms of `model.slot`, with every variant of their enums, are held by the kept bytes of the crates that hold them
  (`packs/forms-model-slot/kept_bytes.tsv`, `packs/forms-model-call/kept_bytes.tsv`): this crate spells none of them.
- Of the four every pack owes, the first in part:
  `every_wire_installs_beside_the_offering_pack_and_is_reached_as_the_filler_the_caller_names`. Not done:
  close-reopen-tick, the second reader, the erase with the body switched off: the packs write no row yet.

The stand-in service answers a chat completion in the shape of the old
`crates/oneiron-llm/src/openai_compat/tests.rs`; no test reaches a request that leaves yet (MW-1). The stand-in caller
(`tests/model_wire/caller.rs`) offers `model.slot` with the names file's forms: the model pack has not landed.

## Every request frame fits a row of its own wire's table: what the ninth run did (a short run after the core's landing 85)

A request with a kept login the Owner bound leaves to the binding's destination whatever its shape; the Gate's next
rule holds it to the pack's own rows of `d.requests` (host, method, path). The body refuses a host its table does not
name (`admit`), by host only, so each wire now has ONE DOOR (in `src/tests_entries.rs`, `every_*_frame_*` and
`the_*_wire_has_no_row_and_sends_no_frame`) that builds every frame the wire's codecs can build, through the body with
a scripted core where the body builds it, at the base path of the provider row whose protocol it is, and asserts a
row of THAT wire's table fits each frame by the core's own matcher (`*` one segment): the chat at both hosts; the
messages; the generation and its streamed twin (`:streamGenerateContent`); the responses; the four embedding codecs;
the rerank; the transcription, the three speech protocols and the clone's make, look (the listing GET) and delete
at both vendors that clone; the image generation and edit; the two other image wires. Each door also sends the same
call to a host off the table: no route (`host not declared`), nothing sent. The five wires with no row then (need G19, a
host known only at run time; need G25, a session) are refused at every codec before a frame is built.

Rows added (red before, in the doors of the embedding and the rerank): a provider row has ONE base path for all its
codecs, so a row that serves the embedding and the rerank at the same provider builds both under `/v1` or both under
`/v2`. The table had `/v2/embed` and `/v1/rerank` only.
- `Wire::Embed`: `api.cohere.com POST /v1/embed`, class Send (as the old embedding call, a generate).
- `Wire::Rerank`: `api.cohere.com POST /v2/rerank`, class Send (as the old rerank call).
No other row changed; no published name changed.

## Rows at the bound login's destination: what the tenth run did (a short run after the core's landing 89)

The Gate's next run admits a request that carries a kept login only under a row of its pack's own `d.requests`; a
host known only at run time is the row's marker `RequestShape::BOUND_LOGIN_DESTINATION`, which covers a request
naming a kept login, sent to that login's destination. Every request of these wires carries the route's login (the
body refuses a route with none). Per wire whose host is the route's:
- System One: `@marker POST /systemone`, Send (its one request, the tag pack; as a generate).
- ComfyUI: `@marker POST /upload/image`, Send (a reference's upload); `@marker POST /prompt`, Send (the workflow's
  submit, a generate); `@marker GET /history/*`, Read (the job's state); `@marker GET /view`, Read (the image). It
  sends no delete.
- Soniox, VoxCPM2, Irodori and MOSS: NO ROW. Each is a session over a socket (need G25): the body builds no request
  frame for it, under a login or without, so no row at the marker can cover one.
The doors (`src/tests_entries.rs`, `every_system_one_frame_fits_a_row_at_the_bound_logins_destination_*` and
`every_comfyui_frame_*_at_the_bound_logins_destination_*`): every frame each codec builds at the owner's host is
covered under a kept login bound to that host, with its class, and by no row without a login, under a login bound
to another host, or at a path no row names (the core's own matcher, `core_secret::broker::classify_for`). Both were
red on the table before. The serve of these two wires is still a read that answers `unsupported` and calls no
operation (the body builds none of their requests, MW-1); the wire's port offers an operation for each class of its
rows, as every wire's does. `the_system_one_wire_sends_no_frame_through_the_body_yet` and
`the_comfyui_wire_sends_no_frame_through_the_body_yet` keep the proof that nothing is built through the body.

## The second reading of run 7: what the eighth run did (a short mend run after the core's landing 58)

- The core's `CoreCalls::fill_outcome` (no default body): the scripted stand-in of the entry tests answers `None`
  (it starts no fill). All the pack's tests compile and pass again.
- MED src/body.rs:499 (a delete's 404 told as "not deleted", read inline as "not known yet"): MENDED on the lead's
  ruling. One reading, `delete_end`, for both paths; a 404 is NOT CONFIRMED (the wire has no proof of absence: the
  `clone_delete` note above). The reading was half right: after the commit the core tells a far side's 4xx as
  `Failed` with no status, so the 404 reached the `Failed` arm, not the `Sent` one; a delete's `Failed` is now told
  as nothing, need MW-24 filed. Doors, red before: `an_inline_delete_answered_without_proof_either_way_is_not_known_yet_and_only_a_refusal_is_not_deleted`,
  `a_delete_the_provider_answers_404_after_the_commit_is_told_neither_deleted_nor_not_deleted`.
- MED tests/model_wire/cloner_doors.rs:262 (gate 8's class half seen only in the declaration): gate 8 is PART in the
  table, the class half NOT PASSED with what lacks. The seventh run's line "MENDED" below is withdrawn.
- Not in this run (the lead): MED src/body.rs:493, a NOT CONFIRMED end told to nobody (`NAMES-GAP[agent-voices]`).

## The second reading of run 6: what the seventh run did

- MED, the rerank partial (`body.rs`): MENDED by the lead's ruling. Only a refusal proves a later batch did not and
  will not leave: `NotSent`. A batch journalled, or done with its answer not at hand, LEAVES after the commit: its part
  ends `CutAfterSend` ("not known: nothing is sent again", the model pack's names), the earlier scores kept as the
  partial (old FIX 11228 of `models/rerank.rs` kept). A held batch is waited on (`Answer::waiting_on`). Red before:
  `a_later_rerank_batch_journalled_to_leave_ends_not_known_never_not_sent`, `a_later_rerank_batch_held_for_a_yes_is_waited_on`.
  The twin looked for in every loop that sends several requests in one call: the embedding loop returns the act's own
  answer (a refusal sends nothing journalled; a hold waits), and the look's pages are reads: no twin.
- MED, gate 8's class half: MENDED, no need of the core (LEAD MW6-1 withdrawn): the gate's table. (Withdrawn by the
  eighth run: the class half is NOT PASSED.)
- LOW, the comment of `Cargo.toml`: names the native mail pack (it has `core-memory`; the mail pack has none).
- LOW, the key `wire_speech_hosted.clone_look_pages_max`: in the names whole (`NAMES.md`); the lead takes it or rules
  it out (LEAD MW7-2).
- The two HALF lines (the offerer's operation): MENDED. `CloneDelete.act` is taken and the told forms are the real
  pack's (since the row `remaining-packs-share-their-forms` one type, in `forms-agent-voices`, whose kept bytes hold it).
  The outcome entries tell the end (above). A first build told it under `OutcomeTold.act` (the outer call's id:
  `core-gate/src/tick/markers.rs` line 811, `call/nested.rs` line 642); a probe through the base host showed that
  this is not the offerer's act id, so the told settled nothing; hence the `clone_sent` row. Doors through the base
  host with the real `agent-voices`:
  `the_offering_packs_make_reaches_the_make_entry_with_one_request_and_its_told_end_settles_the_voice_with_no_look`
  (one POST, no look request), `a_make_the_provider_refuses_after_the_commit_is_told_not_done_and_the_voice_can_be_made_again`
  (cleared at the offerer's next act with no request; a second make leaves), and the gate 8 door (the drop reads
  `deleted: Some(true)` once told); every `clone_sent` row goes with its told end.

## The second reading of the cloner's short run: what the mend run of the cloner did

- HIGH, the Cartesia version on the look and the delete: MENDED. `speech_hosted::look_request` and
  `delete_request` carry `version_headers` as the make does; doors red before: the unit door
  `cartesias_look_and_delete_name_its_version_and_the_look_follows_the_own_voices_pages` and the base-host door
  `cartesias_make_look_and_drop_name_its_version_and_the_look_settles_the_voice_still_making`. The twin: no other
  request of the old wires sent a header the frame lacks (the other old headers are logins the broker places, and
  the old budget lease; Messages already names `anthropic-version`).
- HIGH, gate 8 reported PASSED on one DELETE: the door now reads receipts and rows (the table); gate 8 is PART.
- MED, one unfiltered page: MENDED (own voices, 100 to a page, `has_more` followed up to the key; past it
  `CannotTell`): `a_look_past_its_bound_of_pages_cannot_tell`.
- MED, `clone_delete` declares no loss: MENDED, asserted in
  `the_cloners_entries_declare_the_class_and_undo_the_offerers_page_states`; what the Gate asks of it: above.
- MED, `deleted: false` and MED, a refused make stuck `Making`: both WAIT FOR THE OFFERER (`agentvoice.cloner.told`);
  the door asserts `deleted: Some(false)`, read as "not known yet"; both places marked `// NAMES[agent-voices]`.
- The two MED lines of the reading before: the ceiling (`wire_common.rs`, old `models/output_cap.rs` `apply`: the
  provider's ceiling before the wire's fallback) and the rerank loop (old `models/rerank.rs`, FIX 11228: a later batch
  that does not leave answers the partial): MENDED, `with_no_ask_the_providers_ceiling_is_sent_before_the_wires_fallback`
  and `a_rerank_batch_that_does_not_leave_answers_what_the_batches_before_it_scored_fix_11228`, each red before.
- LOW, one word for two concepts: the cloner refuses `clone_route_refused`. LOW, `same_bytes`: one helper
  `one_form` checks bytes and field names, setting aside only the two type names one form has on each side.

## Old lines, by module

Every codec is a PORT: none is the old file with its imports changed (the stream readers stand on one assembly, the
requests read the port's forms, the bounds are Settings). The rules each changed are in the sections after the table.

The last column is the count before the mend run; what the mend run added is in the section after the table (the
old `output_cap.rs`, 62 lines, in 30 of `wire_common.rs`; the old `tts/openai_compat.rs` `prepare_speech`, about 60,
in about 45 of `speech_hosted.rs`; the checks and settings of the old ComfyUI `render`, about 45, in about 45).

| Module | Old files it stands for (lines) | New (code / tests) |
| --- | --- | --- |
| `lib.rs`, `declaration.rs`, `requests.rs` (REWRITE) | `oneiron-llm/src/lib.rs` 17, `oneiron-gen/src/lib.rs` 19, `oneiron-speech/src/lib.rs` 42 | 466 |
| `body.rs` (PORT, the serve path) | `oneiron-llm/src/anthropic/{backend 245, transport 93, mod 31}.rs`, `openai_compat/{backend 269, transport 131, mod 47}.rs`, `gemini/{mod 91, transport 36}.rs` = 943; `embed_released` of `openai_compat/media.rs` (95 of 427); `generate` of `oneiron-server/src/models/rerank.rs` (about 70) | 387 |
| `capabilities.rs` | `openai_compat/backend.rs` lines 161 to 270 (110) | 48 |
| `forms.rs` | part of `oneiron-model/src/llm/{protocol 558, error 479}.rs` | 442 |
| `messages.rs` (PORT) | `anthropic/{wire 497, wire/cache 170, stream 275, options 149, tests 203}.rs` = 1,294 | 640 / 151 |
| `chat.rs` (PORT) | `openai_compat/{wire 583, stream 263, options 84}.rs` = 930 | 387 / 71 |
| `wire_common.rs` (PORT) | `oneiron-model/src/llm/{limit 316, assembly 366}.rs` | 357 / 26 |
| `gemini.rs` (PORT) | `gemini/{wire 241, stream 282, tests 218}.rs` = 741 | 284 / 60 |
| `embed.rs` (PORT) | `openai_compat/media/{embed_shape 246, prepare 151}.rs`, `indexed_vectors` 21 = 418 | 201 / 49 |
| `responses.rs` (PORT) | `openai_compat/responses.rs` 349 (about 230), `responses/{chain 85, output 136, turn 201, stream 282}.rs`; of the stream, the accumulator (about 170; its poll loop is the broker's) | 545 / 129 |
| `rerank.rs` (PORT) | `oneiron-server/src/models/rerank.rs` 400 (`parts`, `indexed_scores`, the classing), `rerank/batches.rs` 140; `rerank/outcome.rs` 109 not carried (the partial) | 115 / 75 |
| `image_request.rs` (PORT) | `oneiron-gen/src/gemini/prepare.rs` 210 (its image half), `openai_compat/prepare.rs` 88, `openrouter/wire.rs` 151, fields of `openai_compat/image.rs` | 403 / 76 |
| `media.rs` (PORT) | image paths of `oneiron-gen/src/gemini/mod.rs` (about 120 of 575) and `openai_compat/image.rs` (generation, answer, `reference_edit`, `masked_edit_body`: about 220 of 283); `oneiron-speech/src/asr/openai_compat.rs` 227 (request and answer: about 90) | 232 (tests in `tests.rs`) |
| `multipart.rs` | the forms written by hand in two wires; the old code used its HTTP client's writer | 76 / 28 |
| `comfyui.rs` (PORT) | `oneiron-gen/src/comfyui.rs` 420, the workflow and the checks of a render only | 194 / 62 |
| `speech_hosted.rs` (PORT) | `oneiron-speech/src/tts/{cartesia 28, elevenlabs 17, hosted 114}.rs`, `design/` 240 = 399 | 226 / 54 |
| `voxcpm2.rs` (PORT) | `oneiron-speech/src/tts/voxcpm2.rs` 141, the `text` and `start` frames | 134 / 62 |
| `soniox.rs` (PORT) | `oneiron-speech/src/asr/soniox.rs` 222 without transport; `carry` and the carried part of `set_aside` of `oneiron-server/src/models/soniox.rs` 669 | 235 / 88 |
| `irodori.rs` (PORT) | the split of a text and its resumed submission of `oneiron-speech/src/tts/irodori_moss*` 938; `voice_cascade/speakable.rs` 51 | 142 / 55 |
| `system_one.rs` (PORT) | the request of `oneiron-llm/src/systemone/{pack 179, mod 695}.rs`, `criteria.rs` 120; its replies are not read here | 398 / 112 |

## The second reader's second reading (no HIGH, 35 MED, 10 LOW): what the third mend run did

First: `rebuild` merged (the lock file's one conflict kept both members), nothing red; and merged again at the end
of the run for the Gate's runs five to seven, nothing red (this pack pinned none of the holes that landing closed). The port's new fields are
TAKEN from the offering pack's names (its third mend run): `SlotRequest.raw_controls`; `ModelLimits.prefill`,
`.reasoning_history`, `.provider_max_output_tokens`; `Terminal.partial`; `SlotDescribed.serve_keeps_no_answer`.
CHANGED by the short run of the cloner's route (a `NAMES` line for the lead): `CloneMake`, `CloneLook` and
`CloneDelete` carry `route` (the offerer's published forms, taken, not changed); `wire_speech_hosted.clone_delete` is
class `checkin.class.delete_items`; two new error words of every wire, `<pack>.route_refused` and
`<pack>.provider_refused`; two read rows, `GET api.elevenlabs.io /v1/voices` and `GET api.cartesia.ai /voices`; the
make writes `made by act <hex of the act id>` as the voice's description at the provider. Every other name unchanged.

Mended, each at its root with a named test that was red (or did not compile) before the mend:
- The output cap is applied AFTER the caller's raw provider options are laid over the body (chat, Messages,
  Responses): an option cannot lift it or leave a second spelling behind. The provider row's own ceiling is sent
  also when none is asked, and the lower of it and the model's maximum holds (old `models/output_cap.rs`). The
  Gemini codec was checked: its raw options are three named fields, none a cap.
- A raw spelling of a tool or of a JSON reply, in a parameter or in any provider's options, is refused unless the
  request admits it (old `llm/catalog.rs` `admit_raw_controls`); one check, in `capabilities::admit`, for all four
  generate codecs.
- An assistant's full reasoning goes apart as `reasoning_content` only for a model that takes its history (old
  `openai_compat/wire.rs` `openai_message`).
- Rerank (old FIX 11228): a later batch that fails ends the call there, and the finished batches' scores are served
  under their own documents' indexes with the failure as the terminal's `partial`; a first batch that fails fails
  the call.
- A reset the limit headers name is never cut away by dates of the body, and a moment both name stands once.
- The Responses stream refuses a done item that names another call or tool than the one its item opened with.
- Soniox (old FIX 9515): an error frame of code 429 or 402 is a limit, read by the common limit reader.
- VoxCPM2: an audio frame with no samples is refused.
- Hosted speech (old FIX 1567): a 16-bit clip with the extensible header joins as PCM16.
- Embeddings (old FIX 866): the Infinity and Jina shapes are carried, as the codecs `infinity.embed`, `jina.embed`.
- ComfyUI: a render brings one reference for each slot of its workflow; an edit workflow with none is refused, and
  no graph is submitted with a slot left as it stood.
- Irodori and MOSS (old FIX 10213): the submission loop is ported; the cursor moves past a piece only once the
  queue took it, and a text's submissions hold every byte of it, whitespace included.
- One writer of the PCM16 header for the buffered clip and for the stream of renders (it was written twice).
- Three tests are named for what they prove (the cloner's declaration, the video codec names, the class a cut
  stream reads as); `PACK.md` says what is not carried; the unused form `ReasoningEffort` is gone.

Read and found to be no fault of this pack:
- The usage bound to the model admitted (old FIX 8314): the offering pack accounts a usage to the request's `model`
  and shows the provider's echo beside it; a wire reports the echo apart, as `model_answered`, and binds nothing.

## Open: every MED line of that reading that is not mended, with what it waits for

- Gate 1, 2a, 2b, 3a, 4: the core's MW-1 (a send answered inside the act). No test was added that only looks like a
  proof.
- Gate 3b and 5: G17, then MW-1 (the rows at the bound login's destination stand since the tenth run).
- Gate 6, 7 and 9: G83 (the caller's run in the act's context), G25 (a session), MW-1.
- Gate 8: PART since the mend run of the cloner (model-wire-6): the class is not witnessed through the base host (see the table).
- THE CLASS OF `serve` (an open question, put to the chief with MW-1): the entry sends a caller's content to a
  provider and cannot take it back, and it is declared a write, one-way, whose answer is not kept, of the class
  reversible work. That class is not true of a send. It stands because the offering pack's names order it: an entry
  that is held serves no walk today, and a held fill is not carried. The contract's four losses name money, a
  secret, data with no copy and a locked-out owner; none says "a person's words left for a provider". The question:
  which class does a filler's entry have when it sends a caller's content to a provider, and what does it state as
  lost? Until it is answered no such send leaves: the act ends refused for MW-1.
  SINCE THE CORE'S LATEST LANDING (the Gate's runs five to seven, merged at this tip, nothing red): a wait two deep
  works, and an answer that is not kept is handed once to the act that waited on a held inner call. So an entry
  that is HELD for an ask could now be waited on by the offering pack's attempt, which the older text of its names
  ruled out. That landing does not hand a send's answer back inside the act: the door tests still meet MW-1's word.
  `serve` is not changed here; whether it becomes an asked send is the answer this question waits for.
- The spelling of the cap a chat provider reads (`max_completion_tokens`): the port carries no choice of the field;
  `max_tokens` is written. `// NAMES[model-routing]` in `chat.rs`.
- The prefill flag (`"prefix": true`, old FIX 3187): the port says the model continues a last assistant message,
  not that its provider wants the flag. `// NAMES[model-routing]` in `chat.rs`.
- System One: each image fitted to `wire_system_one.image_edge_max` and named in the state: needs an image codec
  crate this pack does not name; not read in this run.
- The video jobs of the image wires (a submit, then reads until done): several requests in one attempt, after MW-1.
  No video codec is named.
- The OpenRouter image row's controls (pixels, the reference ability, allowed params, the prompt template): the
  port's request carries none of them. `// NAMES[model-routing]` in `image_request.rs`.
- A byte bound held WHILE an answer is read (ComfyUI's JSON answer and image, System One's response): the core's
  MW-23, filed in this run; the codecs check the buffered answer today. ComfyUI's poll Settings have no reader until
  the body serves the wire (MW-1).
- The seconds a transcription heard and a worker's receipts (old FIX 8318): the port's usage has no place.
  `// NAMES[model-routing]` in `media.rs`.
- Irodori and MOSS: an answer bound to its generation, its place in the order and its pending submission: G25.
- VoxCPM2: a reply matched to its render, and the digest taken while streaming: G25.
- Hosted speech in a live session: the bounded render splits and the piece a queue refused: G25 (the one-shot Speak
  call sends the script whole, as the old one-shot call did).
- Soniox: the replayable suffix after the last final boundary, one reconnect, the live timers: G25.
- The Messages cache marks are placed by a scan per boundary (inherited from the old file, no rule dropped): not
  mended, for the minutes.
- The Gemini table's one row covers `:countTokens` as a send: G17 (written in `CORE-CHANGE-REQUESTS.md`).
- LOW, not done: the stand-in service ignores the request (no request reaches it until MW-1); the reset-header scan
  looks a header up for each header (at most 16 arrive); `wire_chat.refusal_message_max_bytes` is read by no rule
  (line MW-13); `decode` peels the input by hand. (The forms of `agentvoice.cloner` are now compared with the
  real pack's.)

## The second reader's first reading (1 HIGH, 36 MED, 8 LOW): what the second mend run did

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
  is asked. (The provider's configured ceiling, sent also when nothing is asked, came with the third mend run.)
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
| `chat.rs` `build_request` | the solo flag, the prefill flag of a provider that wants one, the unversioned path, a local model's `chat_template_kwargs`, the spelling of the cap the provider reads | `model-routing`: more of the model's and the provider's row than the limits |
| `chat.rs` `parse_response` | token scores (`logprobs`) | `model-routing`: a place in the answer |
| `responses.rs` `build_turn` | a seat's effort pin, the solo field, the default `reasoning.summary` | `model-routing`: the seat, a summary ability |
| `image_request.rs` `openrouter_build_image_request` | the row's `max_pixels`, `max_references`, `allowed_params`, prompt templates | `model-routing`: the row |
| `image_request.rs` `openai_prepare_video` | a video call is told from an image call | `model-routing`: a kind of call |
| `speech_hosted.rs` `build_speech` | the characters spoken | `model-routing`: a place in the usage |
| `rerank.rs` `batch_answer` | the hosted provider's search units | `model-routing`: a unit in the usage that is no token |
| `declaration.rs` `serve` | the class of a send that leaves for a paid provider, with its losses | `model-routing`: MR-5, MR-6 and the core's MW-1 |
| `media.rs` `transcription_answer` | the seconds heard (`audio_ms`), a worker's inference receipts (FIX 8318) | `model-routing`: a place in the usage |

## What stays after an erase

One kind is written: `wire_speech_hosted.clone_sent` holds the offerer's act id of a make or a delete until the core
tells its end (no content: an id; it stays on one machine and goes in the outcome entry's batch). The pointer is
`agent-voices'`. The other kind, `wire_responses.chain`, holds the provider's id of an
earlier answer and its time, no content; it stays on one machine and goes when the run ends (not written: no run id).

## Not done, each with its reason

- A served call: need MW-1. Every sentence of the gate waits for it or for G17, G25, G103.
- System One and ComfyUI through `serve`: their rows stand at the bound login's destination; the body builds no
  request for them yet (System One's tag request read from the port's request, ComfyUI's job of an upload, a submit
  and reads until done: several requests in one attempt), after MW-1.
- A request in flight is not cut at the call's deadline: the request frame carries none (need MW-16).
- The Responses chain row (REWRITE) and the socket: no run id in the port's request; G25.
- The video jobs of the image wires (a send, then reads until done: several requests in one attempt, MW-1 first);
  `crates/oneiron-gen/src/openai_compat.rs` and `openrouter/backend.rs` beyond their request and answer shapes.
- OpenAI hosted speech: the characters spoken (the port's usage has no place) and a worker's receipts.
- System One: the fitting of each image to `wire_system_one.image_edge_max` and an image's name in the state (the
  old downscale needs an image codec this crate does not name). Irodori: the queue of pending answers (the walk
  tries again; the pack holds no queue).
- Keys read by no code yet: `wire_chat.refusal_message_max_bytes` (a failure's detail holds the provider's code,
  never its words, so nothing is cut to it), `wire_responses.socket` (G25), `wire_system_one.*`,
  `wire_image_comfyui.*`, `wire_speech_irodori.*` (their codecs take them as parameters; not served yet, MW-1),
  `wire_speech_voxcpm2.frame_max_bytes`, `wire_speech_soniox.*` (G25).
- A told end that the core tells as not confirmed is told as nothing (`NAMES-GAP[agent-voices]`), and no test
  proves that arm yet: the stand-in cannot make the broker's look-up fail to confirm.
- The live speech wires (`voice_cascade/our_voice.rs`, `voxcpm2.rs`, `hosted_tts.rs`, the server's `soniox.rs`
  beyond its frames): a session of the broker, G25.

## Names other packs lean on

The fifteen pack names (a `model.provider` row's `filler`), the entries, the codec names of `Route::codec`, the kind,
the keys and the table of requests: in the job's `NAMES.md`, written whole at this tip. CHANGED by the third mend
run: two codec names more, `infinity.embed` and `jina.embed`; `describe` says `serve_keeps_no_answer: true`; a
rerank answers a partial; the cap and the raw controls are read as the offering pack's names say. This run TOOK six
names of the offering pack (its third mend run): `SlotRequest.raw_controls`, `ModelLimits.prefill`,
`ModelLimits.reasoning_history`, `ModelLimits.provider_max_output_tokens`, `Terminal.partial`,
`SlotDescribed.serve_keeps_no_answer`.
CHANGED by the short run of the cloner's route (a `NAMES` line for the lead): `CloneMake`, `CloneLook` and
`CloneDelete` carry `route` (the offerer's published forms, taken, not changed); `wire_speech_hosted.clone_delete` is
class `checkin.class.delete_items`; two new error words of every wire, `<pack>.route_refused` and
`<pack>.provider_refused`; two read rows, `GET api.elevenlabs.io /v1/voices` and `GET api.cartesia.ai /voices`; the
make writes `made by act <hex of the act id>` as the voice's description at the provider. Every other name unchanged.
CHANGED by the mend run of the cloner (model-wire-6): the cloner's refusal word is `<pack>.clone_route_refused` (was
`<pack>.route_refused`); `wire_speech_hosted.clone_delete` declares `Loss::DataWithNoCopy`; a new key
`wire_speech_hosted.clone_look_pages_max` (int, vault, normal, not set by default); the look's Cartesia read is
`GET /voices?is_owner=true&limit=100[&starting_after=<id>]` with `cartesia-version`, the delete names it too.
CHANGED by the seventh run: `CloneDelete` takes the offerer's `act: Id` at its end; the told forms `CloneTold` and
`ToldOf` are spelled and called; two entries only the core calls, `wire_speech_hosted.clone_make_end` and
`.clone_delete_end`; a kind `wire_speech_hosted.clone_sent` with its effect `wire_speech_hosted.clone_sent_rows`
(the make and the delete entry name it too); a rerank's later batch that left ends its partial `CutAfterSend`, one
held is waited on, only one refused ends `NotSent`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A voice delete answered 404 or 410 proves neither end and is told as not known, never as deleted. Guard: `tests_entries::a_delete_the_provider_answers_404_is_told_neither_deleted_nor_not_deleted`. Break: in `src/body.rs`, `delete_end`, `404 | 410 | 500.. => None,` becomes `404 | 410 => Some(true), 500.. => None,`.

## A question told from a document (`the-host-tells-an-embedder-whether-a-text-is-a-question`)
- `EmbedShape::documents_as` takes the role of the texts (`EmbedRole`) and the offer's two prefixes (`EmbedPrefixes`).
  `documents` stays, for a call that says no role (`model.embed`: the port's request has no field for one): documents,
  with no prefix. Its bytes did not change.
- Cohere is told by its own word: `input_type` is `search_query` for a question and `search_document` for a document. A
  caller of texts alone may name the `input_type` himself, and his stands; such a call was refused before. Beside an
  image it still is, since the word would name the image's as well.
- `OpenAi` and `Infinity` have no word for it: the role's prefix goes before each text, also beside a media part. `Jina`
  has it in a call of texts alone.

## The body fields of a role (`embedder-role-body-fields-when-wire-names-no-role-word`)
- What an offer states for a role comes to `EmbedShape::documents_as` as the request's `params`, as any caller's params
  do, and stands in the body beside the role's prefix. The codec sends and refuses what it did before.
- `EmbedShape::fixed_field` finds the first of an offer's fields that names one the shape writes itself in ANY call:
  `model` and `input`, `messages` for `OpenAi`, `modality` for `Infinity`. The host asks it before it serves an offer. A
  param of one call is still judged with that call: beside texts alone `messages` and `modality` are no fixed field, and
  a caller of `model.embed` may send them as before.
- `Jina` has no word for the role either, so it would be handed an offer's fields; the host's embedder speaks `OpenAi`
  and `Infinity` alone. Cohere is told the role by its own `input_type` and is handed none.

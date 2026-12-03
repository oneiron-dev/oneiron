# pack-maker-feedback: notes of the first build

`cargo check -p pack-maker-feedback` after a one-line edit: 0.59 to 0.85 s (with the workspace 0.84 to 1.04 s).
`cargo test -p pack-maker-feedback`, build and run after such an edit: 13.3 to 14.5 s (measured at 67 unit tests and 17 doors; the
build ends at 67 unit tests and 22 doors through the base host, whose run alone takes 11 to 12 s). Lines of Rust: 5,849 (5,340 at the third measured run, before the filter's call and the last doors), of which this build's code about 2,000 and its tests about 1,290; the rest is the pure rules ported before. Measured with
`tools/crate_seconds.sh pack-maker-feedback` on the builders' machine while other builds ran (its load between
24 and 50): three runs, each the median of three checks. Files opened outside the crate in this build: about 75 (the order, the rules, the
guide, the brief and the design, 24 pages of the core's news, five names pages, the contract's declaration, body
and outside calls, the kinds and Memory's forms, the test set-up's notes, vault and people, the mail pack's
declaration, body and tests, the hubs and self-heal packs' forms and tests, the tagging pack's call of the hub,
the host's wire, and eleven files of the old repository).

The first build holds the report with words (rung 4: route, preview with its filter, read, drop, send, retry,
the outcome), the interview digest (rung 5), a maker's binding and the taking-in side. The automatic batch
(rungs 1, 2a, 2b and 3) and the read of a maker's issues at a code host are NOT built and NOT declared: each is listed under
"What is not done" with what it waits for. `PORTED.md` beside this file is the record of the pure rules ported
before this build; this build calls them and changed one signature (`FloodWindow::admit_bucket`, added).

## The gate, sentence by sentence (the brief's section 6)

| # | Sentence | State | Test (in `tests/feedback/`), or what it waits for |
|---|---|---|---|
| 1 | A Member previews a report for a maker and an Owner sends it: the bytes that leave equal the bytes shown, the receipt's audience is the maker's contact, exactly one send is seen at the controlled host; a changed note asks again | PASSED but for one clause | `gate::a_member_previews_a_report_and_an_owner_sends_it_the_bytes_that_leave_are_the_bytes_shown_and_one_send_is_seen` (the bytes decoded from the request equal the bytes `feedback.bundle.read` showed; one request counted at the host, before and after a close and a reopen; a send that names another digest is refused). `gate::a_members_send_waits_for_the_owners_yes_and_one_yes_sends_the_named_bundle_once` (the held call names its record). NOT PASSED: "the receipt's audience is the maker's contact": G87, G178 (request MAKER-N3): the maker is no contact of Memory's yet and a receipt names no audience |
| 2 | A report that quotes another member's own talk waits for that member, whatever standing answer the Owner holds | NOT PASSED | G116 (an act names the person it is about). Built on this side: a send of another person's words never goes over a connection that is not encrypted |
| 3 | With `feedback.improve` on, one tick of `feedback.export` freezes one batch for each maker and sends it; a private world gives counts only; off, nothing is assembled and a frozen batch is retired | NOT PASSED | the batch is not built: rung 1 waits for the read verb of `self-heal` (a finding's row key, so that a count is written from its sources), rung 2 for the replay of a kept call and for `model.generate`, rung 3 for `correction-record`'s settlements; then G10, G29 |
| 4 | The maker's host answers nothing: the send is "uncertain" and is not sent again by itself; after a close, a reopen and a tick there is still one send; `feedback.retry` by an Owner is a second act with its own receipt | PASSED | `gate::the_makers_host_answers_nothing_the_send_is_uncertain_and_is_not_sent_again_by_itself_and_a_retry_by_an_owner_is_a_second_act`; and `gate::a_send_the_makers_host_refuses_is_not_delivered_and_a_retry_sends_the_same_bytes` |
| 5 | An invented example that shares a run of five words with the real talk is not put into a batch, and the receipt of a batch that holds an example names the pack's check | NOT PASSED | the check is ported and tested as a pure rule (`verbatim_spans`, `example_checks`); no batch is built (sentence 3) |
| 6 | "Stop asking" given for one maker does not cover a send to another maker | NOT PASSED | G169 (a standing answer names its destination). Today every member's send asks |
| 7 | A source is erased between the freeze and the send: the batch is retired and the next one holds no trace of it; an erase of an issue reaches its bundle and its signature | PASSED for the bundle; NOT PASSED for the batch and the signature | `owed::an_erase_of_an_issue_reaches_its_bundle_with_the_pack_switched_off` (a scan of every stored row for the kept bytes, the digest and the note's words); `gate::an_issue_erased_while_its_bundles_send_waits_for_the_yes_is_not_sent_by_a_later_yes`. The batch and the signature are not built (sentence 3); request MAKER-N1 for the ask that stays open |
| 8 | A caller with no Grant lands a note through `feedback.take`: it reads nothing, a Member who is no Admin does not read `feedback.arrived`, and the flood keys are the only refusal | PASSED but for its first clause | `gate::a_note_lands_through_take_its_answer_reads_nothing_a_member_does_not_read_what_arrived_and_the_flood_keys_refuse`. NOT PASSED: "a caller with no Grant": G16; the test's caller is the Owner. Beside the flood keys the inbox refuses a shut inbox, an empty note and a note past `feedback.inbox.max_bytes` (the old inbox's own refusals) |
| 9 | The losses. A Member cannot set one of the five risky keys, the Owner can, and with `feedback.send.plain_http` off a maker's address that is not encrypted gets no send. No verb pays; the filter and the example take their hold below the model verbs | PASSED for what is declared | `gate::a_member_cannot_set_a_risky_key_the_owner_can_and_an_address_that_is_not_encrypted_gets_no_send` (the member holds `setting.set` and sets a normal key first, so the refusal is the risky mark's); `tests::every_sending_verb_is_a_one_way_outbound_send` (no verb pays); the filter takes no hold of its own: it calls `model.tag` and the hub's own verbs hold what a call costs (`gate::with_a_tagger_bound_a_preview_is_filtered_and_the_filtered_bytes_are_what_leaves`, an offer that is not paid; a paid one is MW-1). NOT PASSED: the four other risky keys belong to the batch and are not declared; the invented example is not built |

The filter, against the REAL `model-routing` pack with a recogniser behind its slot (`tests/feedback/tagger.rs`):
`gate::with_a_tagger_bound_a_preview_is_filtered_and_the_filtered_bytes_are_what_leaves`,
`gate::a_recognisers_answer_out_of_shape_leaves_the_whole_bundle_as_written_and_the_preview_says_so`,
`gate::a_members_preview_is_filtered_under_her_own_powers`,
`gate::an_agents_preview_is_held_first_waits_on_the_filters_calls_and_is_filtered_after_the_yeses`,
`owed::an_erase_of_an_issue_takes_what_the_filter_was_handed`.

Beside the gate: `gate::a_person_edits_an_interview_digest_and_her_yes_to_one_text_sends_that_text_once` (rung 5),
`gate::a_send_to_a_makers_own_inbox_with_its_token_carries_the_kept_bytes_as_they_are` (a host no row of the
request table names, reached under the token's binding; the inbox answers as the old open inbox did),
`gate::today_a_send_without_a_token_to_a_host_no_row_names_is_refused_and_nothing_leaves` (need G19, pinned on
its safe side: turn it round when the core gives a host read from a row),
`gate::a_report_its_reporter_withdrew_after_the_preview_is_not_sent`,
`owed::the_bytes_a_send_carries_are_what_a_makers_inbox_takes` (sender and taker share one wire form),
`owed::an_erase_of_a_settled_interview_leaves_no_word_and_no_state_of_its_send`,
`owed::a_member_of_another_world_does_not_read_a_bundle_and_a_member_of_its_world_does`,
`owed::a_maker_unbound_is_bound_again_and_a_send_waits_while_no_address_stands`,
`owed::the_copied_forms_of_self_heal_and_hubs_are_those_packs_own_bytes`. The four every pack owes: installed and
used with no step by hand (every test: `pack.install` and one tick); close, reopen and tick with the same result
once (sentences 1 and 4); a second reader who must not see (the two `owed` tests and the interview's); an erase
with the body switched off (sentence 7).

## How the tests are set up

A rooted vault of the test set-up with the REAL packs `tasks`, `self-heal` and `hubs` installed beside this one:
an issue is filed with `heal.report`, and an origin row stands because `hubs.fetch` fetched a package through a
transport fixture of the test (`tests/feedback/shelf.rs`, a pack that fills `hubs.transport` from memory). The
far side is a code host on loopback under the name the pack's request table declares. It answers as the code
host's issue API is documented to: 201 with the new issue's `id` and `number`; 401 `Requires authentication`
without the token; 410 `Issues are disabled for this repo`; 422 `Validation Failed` for a body with no title.
These shapes were written from the provider's public reference as remembered, with no request to the provider
in this build: a next run compares them with the provider's page. The request's shape (a JSON issue whose body
holds the encoding's token and the bundle's bytes as base64 in a fenced block) is the old wire's
(`crates/oneiron-server/src/feedback_delivery.rs`, the POST). The maker's token is made up
(`stand-in-token-0001`), kept by the Owner's `secret.put` and placed by the broker.

## Old lines, piece by piece

| Piece (the brief's section 3) | Mark | Old lines | Here | State |
|---|---|---|---|---|
| The bundle: fixed fields, exact bytes, one digest | PORT | 672 | `bundle_codec.rs` 396 (ported before), `body/bundle.rs` 155 | DONE; a bundle carries no config snapshot and no diagnosis yet |
| The maker from the subject's origin | PORT | 1,018 | `report_route.rs` 45, `body/neighbours.rs` 131, `body/maker.rs` 111 | PART: the route by `hubs.origin` and the binding are built; "stop asking for one maker" is Check-in's standing answer (G169); an Owner's own route for a subject is not carried (below) |
| The signature of an issue (rung 3) | PORT | 817 | `issue_signature.rs` 436 (ported before) | NOT STARTED as rows and a send: waits for `correction-record`'s settlements |
| Counts (rung 1) | PORT | 1,535 | `failure_taxonomy.rs` 208 (ported before) | NOT STARTED: waits for the read verb of `self-heal` |
| The result of a fix and the invented example (rungs 2a, 2b) | PORT | 1,690 | `verbatim_spans.rs` 325, `example_checks.rs` 367, `replay_sources.rs` 174 (ported before) | NOT STARTED as rows: waits for the replay of a kept call and `model.generate` |
| The taking-in side | PORT | 1,412 | `inbox_intake.rs` 155, `near_duplicates.rs` 172 (ported before), `body/intake.rs` 138 | PART: a note and a bundle land, the flood window and the byte bound hold; near notes are not shown as one (it needs a vector of each note), a signature that comes in is not read (it needs model routing's catalogue), the wake of the Coach waits for the pack `agent-dispatch` |
| A maker's issues read at a code host | PORT | 403 | `code_host_issues.rs` 264 (ported before) | NOT STARTED: the brief names no verb for the read; no request shape is declared for it |
| The declaration | REWRITE | 222 | `declaration.rs` 148, `lib.rs` 227, `forms.rs` 299 | DONE for what is built |
| The preview and the yes | REWRITE | 1,336 | in `body/bundle.rs`; the yes is Check-in's ask | DONE |
| The send of a report and its outcome | REWRITE | 1,609 | `body/send.rs` 165 | DONE for a bundle and a digest |
| The automatic batch | REWRITE | 1,189 | none | NOT STARTED |
| The interview digest (rung 5) | REWRITE | 243 | `body/interview.rs` 125 | DONE |
| The filter | REWRITE | 493 | `text_filter.rs` 124 (the pure rule: spans applied to a text, every free text of a bundle, one failure stops the bundle), `body/filter.rs` 166 (the nested `model.tag`, with the hub's forms spelt again) | DONE: a preview is filtered where a tagger is bound, and says `NotFiltered` where the filter cannot run; a preview held first waits on the filter's calls and ends filtered |

This build added about 2,000 lines of Rust that are not tests (the body 1,200 with its shared module and the
filter's call, the declaration 153, the names 231, the forms 299, the filter's pure rule 124, seven in a ported
module) and about 1,290 lines of tests (285 beside the code, about 1,000 through the base host). The pieces it finished stand for 5,100 old lines (the bundle's spine, the maker's
route, the preview and the yes, the send and its outcome, the interview, the declaration).

## Rules of the old code that this build did not carry, and why

(Carried, and easy to miss: a report its reporter withdrew, or one closed as no fault, is neither previewed nor
sent; the send reads the issue again at every call, as the old route gave no payload for a rejected report.)

- An Owner's own route for a subject (old `feedback/report/routing.rs`, `set_report_route` and
  `bind_report_subject`): the route is read from `hubs.origin` alone, as the design says ("from where the thing
  came from, not from the caller's say"). A line for the order's reader asks whether the Owner's own route stays.
- A subject is matched to a package only by its whole content hash (the old code also took the taken entity's id
  and the ref's text): `hubs.origin` is asked by a hash alone.
- Any 2xx was "delivered" in the old client; here "sent" is written only from an answer that names the taking
  (the code host's 201 with an id; an inbox's 202 `{"received": true}`); another 2xx is "uncertain"; a redirect
  and every 4xx and 5xx are "not delivered".
- The flood count was taken before anything of a request was read; here a note the body then refuses (empty,
  too long) writes nothing, so it is not counted: a refusal writes no row.
- The sender's address is counted by a fingerprint of its bucket (the old rule's /64 for IPv6), never kept.
- The preview's life of 3,600 seconds is not carried (design choice 4). The old idempotency key of a send is
  the host's own header now (the act's id); a request that names it is not sent.
- The bundle's `engine_version` is this pack's version: a pack is told no version of the engine.

## What stays after an erase, and why

- Nothing of a report: the bundle is a record written from the issue, and the state of its send is a row keyed
  under the record (`<record>/delivery`), which the record's erase and delete take. Proved by a scan.
- Nothing of an interview that was closed (it is deleted) or erased (Memory's own row; its state row goes with it).
- `feedback.flood` (a plain table of the pack's own, one row for each place the inbox is called at): the start
  of the hour, a count, and counts by a fingerprint of each sender's bucket. No word and no address. It is
  replaced when its hour is over and is reached by no erase.
- The ids the core keeps in its own rows (receipts, calls), as for every pack.

## What is not done, each with its reason

1. Of the filter: each free text is one call of `model.tag` (the old rule: the filter asks about exactly one
   text). A preview by a caller the vault holds first is proved (it waits on each call and ends filtered, each
   request sent once), and it takes FOUR yeses today for a report of three free texts: one for the preview and
   one for each call, since a call of another pack's verb asks for itself. A line for the order's reader asks
   whether the texts go as the messages of one call. Until the hub's next run a second ask can open for one
   call under a caller held first (need FOLD-HUB-BOUND-ROW). The filter's identity (the model that served) is
   not kept beside the bundle. A paid offer is not served (MW-1): the preview then says `NotFiltered`.
2. The automatic batch (`feedback.export`, the kinds `feedback.count`, `feedback.result`, `feedback.example`,
   `feedback.signature`, `feedback.batch`, the keys `feedback.improve`, `feedback.signatures`,
   `feedback.example.span_words`, `feedback.example.line_words`, `feedback.export.every`,
   `feedback.export.records`). It was declared in the names commit and taken out again: the job fired at the
   install and opened an ask for a body that did not exist. What each rung waits for:
   - rung 1: `heal.diagnostics.list` answers no row key of a finding, so a count cannot be written from its
     sources and would not go with their erase;
   - rungs 2a, 2b: the replay of a kept call (the case's failing call as Run kept it) and `model.generate`;
   - rung 3: `correction.tally` over settled corrections (its record table is empty until its settlements are
     built), and the packet's facts (artifact, version, executor).
   Proposed for the order's reader: the job freezes as reversible work (no ask; with the switch off it asks
   nobody) and a second verb sends a frozen batch as an outbound send that names the batch's record.
3. Near notes shown as one (`near_duplicates.rs` is ported): it needs a vector for each note (`model.embed`).
4. A signature that comes in at the inbox (`issue_signature::read_wire_signature` is ported): whether its model
   is a known one is model routing's catalogue; a rule that knows only host stacks would refuse most real ones.
5. The wake of the Coach after a take: the pack `agent-dispatch` has not landed; `feedback.take` calls nothing.
6. A maker's issues read at a code host (`code_host_issues.rs` is ported): no verb of the brief reads them.
7. A send to a maker's own address with NO token: need G19 (pinned by a test). With a token the request leaves
   to the destination the token's binding names (proved); the code host's POST is in the request table.
8. A second machine: a bundle and the flood row stay on one machine; nothing here is proved on two.
9. The diagnosis in a bundle (`healer_diagnosis`) and the config snapshot: a bundle carries the note and the
   proposed fix only. The old rule checked a hop's relation against the engine's closed list of edge kinds; the
   core has no such list any more (a pack declares its own edge kinds in Memory's edge table). So the relations
   of a diagnosis are to be a closed list of THIS pack's own names, declared as its edge kinds, and the same
   list is the taker's check. Not built: no hop is written here, and `feedback.take` refuses a bundle that
   carries hops until that list stands.

## The names other packs lean on

Only `coach` leans on this pack: `feedback.arrived.list` (`ListArgs { count: Option<u32> }` ->
`Vec<ArrivedSeen { arrived: Id, how: ArrivedHow, digest: String, text: String, category: Option<String>, at: Moment }>`,
`ArrivedHow` = `Note` | `Bundle`) and the kind `feedback.arrived` (a record of Memory's: its text is the note; its
fields `how`, `digest`, `category`, for a bundle also `encoding`, `problem`, `fix`). A caller of `feedback.send`,
`feedback.retry` or `feedback.interview.settle` that may be held names in `ActInput::binds` the row its request
is made from: `pack_maker_feedback::bundle_record_key(bundle)`, or the interview's entity key
(`RowKey::by_id(TABLE_ENTITY, interview)`); its frame names one recipient, the maker's bound address
(`https://<host><path>`). A maker's id is `pack_maker_feedback::maker_of_hub(hub)`. A login an Owner keeps for
a maker is bound to the maker's id as its account, at the bound host, once for each of the three sending verbs.

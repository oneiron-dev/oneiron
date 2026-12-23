# pack-maker-feedback: notes of the first build and of its two mends

After the second mend: `cargo check -p pack-maker-feedback` after a one-line edit 0.49 s (with the workspace
0.67 s); its tests 12.85 s, build and run (measured at 70 unit tests and 28 doors through the base host, whose
run alone takes 11.6 s; the mend ends at 29 doors); 6,307 lines of Rust in the crate, of which the second mend added about 30 that are not tests and
about 150 of tests (`tools/crate_seconds.sh pack-maker-feedback` on the builders' machine). WHAT ARRIVES AT THE
INBOX IS SEALED: THE OWNER READS IT, AND AN ADMIN READS NO STRANGER'S NOTE UNTIL REQUEST MAKER-N5 LANDS (the
gate's sentence 8, and "The second mend" below).

After the first mend: `cargo check -p pack-maker-feedback` after a one-line edit 0.64 to 0.70 s (three runs, the
machine's load at 25); its tests 13.7 to 14.7 s, build and run (69 unit tests and 26 doors through the base host, whose run
alone takes 11.6 to 12.5 s); 6,076 lines of Rust in the crate, of which the mend added about 45 that are not
tests and about 185 of tests. The first build's numbers follow.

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
| 1 | A Member previews a report for a maker and an Owner sends it: the bytes that leave equal the bytes shown, the receipt's audience is the maker's contact, exactly one send is seen at the controlled host; a changed note asks again | PASSED but for one clause | `gate::a_member_previews_a_report_and_an_owner_sends_it_the_bytes_that_leave_are_the_bytes_shown_and_one_send_is_seen` (the bytes decoded from the request equal the bytes `feedback.bundle.read` showed; one request counted at the host, before and after a close and a reopen; a send that names another digest is refused). `gate::a_members_send_waits_for_the_owners_yes_and_one_yes_sends_the_named_bundle_once` (the held call names its record). NOT PASSED: "the receipt's audience is the maker's contact": G87, G178 (request MAKER-N3): the maker is no contact of Memory's yet and a receipt names no audience "A changed note asks again": `gate::a_note_changed_while_its_send_waits_is_not_sent_by_the_yes_and_its_new_preview_asks_again` (the send names the bundle's record and the issue in `binds`; the note is changed with `memory.edit_document` while the send waits; the yes sends nothing; the Owner's own send of the kept bytes is refused `feedback.note_changed`; a new preview is another bundle and another digest, its send asks again, and one yes sends the note as it stands) |
| 2 | A report that quotes another member's own talk waits for that member, whatever standing answer the Owner holds | NOT PASSED | G116 (an act names the person it is about). Built on this side: a send of another person's words never goes over a connection that is not encrypted |
| 3 | With `feedback.improve` on, one tick of `feedback.export` freezes one batch for each maker and sends it; a private world gives counts only; off, nothing is assembled and a frozen batch is retired | NOT PASSED | the batch is not built: rung 1 waits for the read verb of `self-heal` (a finding's row key, so that a count is written from its sources), rung 2 for the replay of a kept call and for `model.generate`, rung 3 for `correction-record`'s settlements; then G10, G29 |
| 4 | The maker's host answers nothing: the send is "uncertain" and is not sent again by itself; after a close, a reopen and a tick there is still one send; `feedback.retry` by an Owner is a second act with its own receipt | PASSED | `gate::the_makers_host_answers_nothing_the_send_is_uncertain_and_is_not_sent_again_by_itself_and_a_retry_by_an_owner_is_a_second_act`. No end of a send opens a second send by itself: `gate::a_bad_gateway_answer_leaves_the_send_uncertain_and_an_admins_retry_sends_nothing` (the code host files the issue and answers 502: uncertain, one issue, an Admin's retry refused with `feedback.wrong_state` and `feedback.retry_not_proved`), `gate::a_not_found_answer_stays_not_known_an_admins_retry_sends_nothing_and_the_owners_own_retry_sends_it` (404), `gate::a_send_the_makers_host_refuses_stays_not_known_and_the_owners_own_retry_sends_the_same_bytes` (410), and the old rule of a whole answer's end in `body::send::tests::only_a_clients_refusal_proves_non_delivery_and_a_timeout_a_conflict_a_redirect_and_a_servers_failure_stay_uncertain`. HELD CLOSED, not carried: the core words every client's refusal "failed" and hands no status, so the pack cannot prove a non-delivery (a 408 or a 409 can follow an accepted send); every such send stays "uncertain" and only the Owner's own retry that says so sends again, a 404 too (request MAKER-N4) |
| 5 | An invented example that shares a run of five words with the real talk is not put into a batch, and the receipt of a batch that holds an example names the pack's check | NOT PASSED | the check is ported and tested as a pure rule (`verbatim_spans`, `example_checks`); no batch is built (sentence 3) |
| 6 | "Stop asking" given for one maker does not cover a send to another maker | NOT PASSED | G169 (a standing answer names its destination). Today every member's send asks |
| 7 | A source is erased between the freeze and the send: the batch is retired and the next one holds no trace of it; an erase of an issue reaches its bundle and its signature | PASSED for the bundle; NOT PASSED for the batch and the signature | `owed::an_erase_of_an_issue_reaches_its_bundle_with_the_pack_switched_off` (a scan of every stored row for the kept bytes, the digest and the note's words); `gate::an_issue_erased_while_its_bundles_send_waits_for_the_yes_is_not_sent_by_a_later_yes`. The batch and the signature are not built (sentence 3); request MAKER-N1 for the ask that stays open |
| 8 | A caller with no Grant lands a note through `feedback.take`: it reads nothing, a Member who is no Admin does not read `feedback.arrived`, and the flood keys are the only refusal | PASSED for "a Member does not read" and the rest; NOT PASSED for two clauses | `gate::an_arrived_note_is_sealed_a_member_of_the_inboxs_place_finds_nothing_of_it_and_the_owner_reads_it` (an arrived note is written at the sealed band: a Member of the inbox's OWN place finds nothing by `memory.search`, the list is not her power, given the list's power she is answered no row, and the read of a bundle shows her no arrived note; the Owner reads it by the list and by the search), `gate::a_note_lands_through_take_its_answer_reads_nothing_a_member_does_not_read_what_arrived_and_the_flood_keys_refuse` (the answer is one id; a Member of another place reads nothing by the list or by the core's search; a note longer than the old byte bound lands; past `feedback.inbox.flood.all` the note is refused) and `gate::one_caller_meets_the_flood_number_per_sender_and_an_input_that_names_a_sender_lands_nothing` (the sender is the act's proved caller). NOT PASSED: "a caller with no Grant": G16; the test's caller is the Owner. NOT PASSED: AN ADMIN'S SIGHT of `feedback.arrived` (the sentence keeps out "a Member who is no Admin" and leaves an Admin her read): AN ADMIN READS NO STRANGER'S NOTE, by the list or by the search, until a record kind can name its readers (request MAKER-N5); she reads back only a note she handed in herself. The pack's own refusals beside the flood keys: a shut inbox, and what is no note (no words; bytes that are no bundle). It holds no bound of bytes |
| 9 | The losses. A Member cannot set one of the five risky keys, the Owner can, and with `feedback.send.plain_http` off a maker's address that is not encrypted gets no send. No verb pays; the filter and the example take their hold below the model verbs | PASSED for what is declared | `gate::a_member_cannot_set_a_risky_key_the_owner_can_and_an_address_that_is_not_encrypted_gets_no_send` (the member holds `setting.set` and sets a normal key first, so the refusal is the risky mark's); `tests::every_sending_verb_is_a_one_way_outbound_send` (no verb pays); the filter takes no hold of its own: it calls `model.tag` and the hub's own verbs hold what a call costs (`gate::with_a_tagger_bound_a_preview_is_filtered_and_the_filtered_bytes_are_what_leaves`, an offer that is not paid; a paid one is MW-1). NOT PASSED: the four other risky keys belong to the batch and are not declared; the invented example is not built |

The filter, against the REAL `model-routing` pack with a recogniser behind its slot (`tests/feedback/tagger.rs`):
`gate::with_a_tagger_bound_a_preview_is_filtered_and_the_filtered_bytes_are_what_leaves`,
`gate::a_recognisers_answer_out_of_shape_leaves_the_whole_bundle_as_written_and_the_preview_says_so`,
`gate::a_members_preview_is_filtered_under_her_own_powers`,
`gate::an_agents_preview_is_held_first_waits_on_the_filters_calls_and_is_filtered_after_the_yeses`,
`owed::an_erase_of_an_issue_takes_what_the_filter_was_handed`.

Beside the gate: `gate::a_person_edits_an_interview_digest_and_her_yes_to_one_text_sends_that_text_once` (rung 5;
the digest is sealed: another member of the same world reads nothing of it by the pack's verb or by the core's
own reads, and the Owner opens it),
`gate::a_binding_at_the_code_host_to_another_path_than_a_repositorys_issues_is_refused_and_writes_nothing` (the
maker's login reaches the filing of an issue and no other path of the code host),
`gate::a_send_to_a_makers_own_inbox_with_its_token_carries_the_kept_bytes_as_they_are` (a host known only at run
time: the request table's row at the destination of the maker's kept login covers it; the inbox answers as the
old open inbox did),
`gate::today_a_send_without_a_token_to_a_host_no_row_names_is_refused_and_nothing_leaves` (need G19, pinned on
its safe side: turn it round when the core gives a host read from a row),
`gate::a_report_its_reporter_withdrew_after_the_preview_is_not_sent`,
`owed::the_bytes_a_send_carries_are_what_a_makers_inbox_takes` (sender and taker share one wire form),
`owed::an_erase_of_a_settled_interview_leaves_no_word_and_no_state_of_its_send`,
`owed::a_member_of_another_world_does_not_read_a_bundle_and_a_member_of_its_world_does`,
`owed::a_maker_unbound_is_bound_again_and_a_send_waits_while_no_address_stands`. The forms of `self-heal` and of `hubs`
are those of `forms-self-heal` and `forms-hubs`, which keep their bytes. The filter spells no form of the hub's call: it
names the crate of the forms `model-routing` publishes (`forms-model-call`), which keeps their bytes. The four every pack owes: installed and
used with no step by hand (every test: `pack.install` and one tick); close, reopen and tick with the same result
once (sentences 1 and 4); a second reader who must not see (the two `owed` tests and the interview's); an erase
with the body switched off (sentence 7).

## How the tests are set up

A rooted vault of the test set-up with the REAL packs `tasks`, `self-heal` and `hubs` installed beside this one:
an issue is filed with `heal.report`, and an origin row stands because `hubs.fetch` fetched a package through a
transport fixture of the test (`tests/feedback/shelf.rs`, a pack that fills `hubs.transport` from memory). The
far side is a code host on loopback under the name the pack's request table declares. It answers as the code
host's issue API is documented to: 201 with the new issue's `id` and `number`; 401 `Requires authentication`
without the token; 404 `Not Found` for a repository that is not there; 410 `Issues are disabled for this repo`;
422 `Validation Failed` for a body with no title; 502 `{"message": "Server Error"}` when its gateway fails (the
test lets it fail AFTER the issue was filed, the case the old rule is about).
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
| The taking-in side | PORT | 1,412 | `inbox_intake.rs` 155, `near_duplicates.rs` 172 (ported before), `body/intake.rs` 138 | PART: a note and a bundle land, the flood window holds, counted for the act's proved caller; near notes are not shown as one (it needs a vector of each note), a signature that comes in is not read (it needs model routing's catalogue), the wake of the Coach waits for the pack `agent-dispatch` |
| A maker's issues read at a code host | PORT | 403 | `code_host_issues.rs` 264 (ported before) | NOT STARTED: the brief names no verb for the read; no request shape is declared for it |
| The declaration | REWRITE | 222 | `declaration.rs` 148, `lib.rs` 227, `forms.rs` 299 | DONE for what is built |
| The preview and the yes | REWRITE | 1,336 | in `body/bundle.rs`; the yes is Check-in's ask | DONE |
| The send of a report and its outcome | REWRITE | 1,609 | `body/send.rs` 165 | DONE for a bundle and a digest |
| The automatic batch | REWRITE | 1,189 | none | NOT STARTED |
| The interview digest (rung 5) | REWRITE | 243 | `body/interview.rs` 125 | DONE |
| The filter | REWRITE | 493 | `text_filter.rs` 124 (the pure rule: spans applied to a text, every free text of a bundle, one failure stops the bundle), `body/filter.rs` 97 (the nested `model.tag`, in the hub's forms from its crate `forms-model-call`) | DONE: a preview is filtered where a tagger is bound, and says `NotFiltered` where the filter cannot run; a preview held first waits on the filter's calls and ends filtered |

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
  (the code host's 201 with an id; an inbox's 202 `{"received": true}`); another 2xx is "uncertain". The rest is
  the old rule (`outcome` of the old client): only a client's refusal proves non-delivery; a redirect, a
  server's failure and no answer stay "uncertain". The Gate words an answer before the body hears of it (a 2xx
  "sent", a 4xx "failed", every other status "not confirmed"), so a 408 and a 409, which the old rule kept
  indeterminate, arrive as "failed" with no status, like a 404: request MAKER-N4. Until the core hands a status
  the pack HOLDS THIS CLOSED: every send the core words "failed" stays "uncertain". So today, through the Gate,
  no send ends "not delivered": a 404 or a 410 needs a person's word too, which is the Owner's own
  `feedback.retry` with `outcome_unknown` (stricter than the old rule, never a second send on a word that could
  follow an accepted one). "Not delivered" is written only from a whole answer the body reads itself.
- The flood count was taken before anything of a request was read; here a note the body then refuses (no
  words) writes nothing, so it is not counted: a refusal writes no row.
- The old inbox's bound of 128 KiB on a body is not carried: the brief names the flood keys as the only limit
  on what comes in. The bounds on a frame are the core's. The old counts (20 notes an hour from one sender, 2,000 in
  all) are not set by default: every caller that reaches the inbox today holds a Grant, and a note past a count was
  refused and kept nowhere. Whoever lets a caller in with no Grant (G16) says then what a stranger may hand in.
- The sender of the flood count is the act's proved caller, by a fingerprint of its id, never a word of the
  input (the first build read a sender's address from the input: a caller could name a new one each time). The
  old bucket of a network address (an IPv6 sender by its /64) stays as a ported pure rule
  (`inbox_intake::sender_bucket`): the body is told no address, and a caller from outside is need G16.
- The preview's life of 3,600 seconds is not carried (design choice 4). The old idempotency key of a send is
  the host's own header now (the act's id); a request that names it is not sent.
- The bundle's `engine_version` is this pack's version: a pack is told no version of the engine.

## What stays after an erase, and why

- Nothing of a report: the bundle is a record written from the issue, and the state of its send is a row keyed
  under the record (`<record>/delivery`), which the record's erase and delete take. Proved by a scan.
- Nothing of an interview that was closed (it is deleted) or erased (Memory's own row; its state row goes with it).
- `feedback.flood` (a plain table of the pack's own, one row for each place the inbox is called at): the start
  of the hour, a count, and counts by a fingerprint of each caller. No word and no address. It is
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
7. A send to a maker's own address with NO token: need G19 (pinned by a test). Every shape the pack sends has
   its row in the request table: the code host's POST, and a POST at the destination of the maker's kept
   login (a host known only at run time; proved). No row can cover a request with no login to such a host.
   WHAT THE ROW `POST /**` AT THE DESTINATION OF A MAKER'S KEPT LOGIN STILL COVERS, AND WHY: any plain path at
   a maker's OWN host (an inbox's path is the maker's to choose, and the table cannot name a host read from a
   row: G19), only for a request that carries that maker's login to the host the login is bound to. It does not
   widen the code host: `feedback.maker.bind` takes a binding at the code host only as `api.github.com` with no
   port and the path `/repos/{owner}/{repo}/issues` (one segment each), the host compared without case as the
   broker compares it, and the read a send makes applies the same rule (`body/maker.rs`, `address_taken`). So
   at the code host a login is carried to the filing of an issue and to no other path (not `/user/repos`).
8. A second machine: a bundle and the flood row stay on one machine; nothing here is proved on two.
9. The diagnosis in a bundle (`healer_diagnosis`) and the config snapshot: a bundle carries the note and the
   proposed fix only. The old rule checked a hop's relation against the engine's closed list of edge kinds; the
   core has no such list any more (a pack declares its own edge kinds in Memory's edge table). So the relations
   of a diagnosis are to be a closed list of THIS pack's own names, declared as its edge kinds, and the same
   list is the taker's check. Not built: no hop is written here, and `feedback.take` refuses a bundle that
   carries hops until that list stands.

10. Of the old rule of an answer's end: a client's refusal the pack can prove (request MAKER-N4, above). Held
    closed meanwhile: every "failed" send is "uncertain". The look-up at the far side (a read of the maker's
    issues) that could settle such a send without a person is not built (6).
11. AN ADMIN'S SIGHT OF WHAT ARRIVED (request MAKER-N5). `feedback.arrived` is written at the sealed band,
    which only the Owner's scope reaches: no Member of the inbox's place finds a stranger's note, and AN ADMIN
    READS NONE EITHER, by `feedback.arrived.list` (read through the caller's own view: no row, no word) or by
    the core's search. The brief gives an Admin that read; it comes back when a record kind can name the
    holders of a power as its readers. Until then: the Owner reads what arrived; a caller reads back only a
    note it handed in itself (Memory shows a writer the row it wrote); and a pack that leans on
    `feedback.arrived` (`coach`) is given the rows only in an act of the Owner's. Three other ways to hold it
    closed inside the pack were weighed before and none fits: (a) a narrower place of the pack's own inside
    the inbox's place is still inside the reach of a Member of the inbox's place; (b) a place outside the
    call's place is not the act's to write at; (c) the words in a plain table of the pack's own with a reader
    rule: no reader rule names a power, and `feedback.arrived` would stop being the record found by its words.
12. Three caps the brief does not name stand as ceilings of the code, looked at beside the removed byte bound
    and left for the order's reader: one answer of a list carries at most 4,096 rows; a maker's host and path
    have a longest length; an interview's digest has a longest text.

## CHOICE[maker-5] is BROKEN in this build

The brief's choice 5: "a maker is a contact of Memory; the pack keeps no table of makers, addresses or routes."
As built, the pack DOES keep where a maker is reached: an entity kind of its own, `feedback.maker`
(`body/maker.rs`, `bind`), whose fields are the maker's id, the host, the path, whether the address is
encrypted, and the handle of the maker's login (an id, never a value). Why: no pack can make or read a contact
of Memory's today, and a receipt names no audience a test or the Owner can read (needs G87 and G178; filed as
MAKER-N3). What G87 would let this pack remove: the kind `feedback.maker`, the verbs `feedback.maker.bind` and
`feedback.maker.unbind` with their three forms, the checks of a host and a path in `body/maker.rs`, and the
body's own comparison of the frame's recipient with the bound address (the Gate would resolve the recipient to
the maker's contact). Nothing else of the pack keeps an address: the state of a send holds ids, a digest, a
state and whether the send went to the code host; a bundle's record holds ids and marks; the flood row holds
fingerprints of callers; a request is made at the send and is not stored by the pack.

## The first mend: what a second reading found, line by line

- The outcome of a send (HIGH). Checked first: through the Gate the arm the reading names was never reached
  (the Gate hands only a 2xx as "sent"), so a 502 ended "uncertain" before any change: the door of the 502 was
  green before the mend. The body's own rule was still not the old one; it is now, and is tested as a rule.
  What the reading did not name and the check found: every 4xx reached the pack as "failed" with no status
  and ended "not delivered", a 408 and a 409 among them. Held closed: a "failed" send stays "uncertain" and
  opens no retry by itself (two doors, run red first). The proof of a non-delivery waits for MAKER-N4.
- The sender of the flood count (MED): mended, the proved caller. The form `TakeArgs` names no sender.
- The byte bound of the inbox (MED): the key `feedback.inbox.max_bytes` and the word `feedback.note_too_long`
  are removed.
- A Member of the inbox's own place (MED): tried, and FOUND TRUE AS A FAULT: the core's search gives her the
  note. Not mended here: MAKER-N5.
- A changed note (MED): mended in the body (a bundle keeps the mark of the words it was made from; a send
  reads the report again) and in what a caller names (`rows_of_a_send`). Seen in a run of the door: it is the
  BODY's check that stops the yes given before the change (`feedback.note_changed`). The Gate saw no change of
  the named issue: the core's `memory.edit_document` writes the document's own rows and moves no version of
  the entity's row, and a pack cannot name a document's rows (request MAKER-N6). So naming the issue's row
  covers its fields and its erase, not its words; the words are covered by the body.
- The maker's address in the pack's own entity (MED): not rebuilt; said above.
- The red test after the merge of the core's landings: a send to a maker's own inbox with its token was
  refused `gate.request_not_declared`; the request table now holds the row for it.

## The second mend: what the second reading found, line by line

- Arrived notes read by a Member of the inbox's own place (HIGH): checked first and TRUE (the door ran red: 1
  hit by `memory.search` for a Member of the inbox's own place). Mended at the write: the record is stamped at
  the sealed band. AN ADMIN LOSES SIGHT OF STRANGERS' NOTES UNTIL MAKER-N5 (sentence 8 above; what is not
  done, 11).
- The same fault, found beside it: an interview digest was an entity at the private band, and another member
  of the same world read its whole text through the core's `memory.read_document` and its row through
  `memory.read_row` (the door ran red). The digest is sealed now: its person reads, edits and settles it by
  the pack's verbs, the Owner opens it, another member's reads answer as for an entity that is not there.
  The Owner's own retry of a sealed digest whose send stayed not known is proved
  (`gate::a_sealed_digest_whose_send_stayed_not_known_is_sent_by_the_owners_own_retry`). By the code and not
  tried by a door: an Admin who is not the digest's person is not shown it, so she could not send it again.
  Looked at and left: a bundle is read by the members of its world by design (a test says so), and the
  maker's binding (`feedback.maker`) is the order's reader's to rule (CHOICE[maker-5] above).
- The wide row of the request table at the code host (MED): checked first and TRUE (the door ran red: a
  binding at the code host to `/user/repos` was taken). Mended at the binding and at the read a send makes
  (what is not done, 7). Found beside it: the body compared the host by its exact bytes while the broker
  compares without case, so a binding spelled `API.GitHub.com` would have been sent as to a maker's own host;
  such a spelling, and a port at the code host, are refused now.
- The three light lines (a send refused before it left ends "uncertain"; the outcome scans the state table; the
  ported rules nothing calls yet) were not in this mend's order and stand as the reading left them; the first
  is added to request MAKER-N4.

## The names other packs lean on

SINCE THE SECOND MEND `feedback.arrived` IS SEALED: `feedback.arrived.list` and the core's reads give its rows
to the Owner's acts only (and to a caller the note it handed in itself), until request MAKER-N5 lands.

Only `coach` leans on this pack: `feedback.arrived.list` (`ListArgs { count: Option<u32> }` ->
`Vec<ArrivedSeen { arrived: Id, how: ArrivedHow, digest: String, text: String, category: Option<String>, at: Moment }>`,
`ArrivedHow` = `Note` | `Bundle`) and the kind `feedback.arrived` (a record of Memory's: its text is the note; its
fields `how`, `digest`, `category`, for a bundle also `encoding`, `problem`, `fix`). A caller of `feedback.send`,
`feedback.retry` or `feedback.interview.settle` that may be held names in `ActInput::binds` every row its request
is made from: `pack_maker_feedback::rows_of_a_send(bundle, issue)` (the bundle's record and the issue
`feedback.bundle.read` answers), or the interview's entity key (`RowKey::by_id(TABLE_ENTITY, interview)`); its frame names one recipient, the maker's bound address
(`https://<host><path>`). A maker's id is `pack_maker_feedback::maker_of_hub(hub)`. A login an Owner keeps for
a maker is bound to the maker's id as its account, at the bound host, once for each of the three sending verbs.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: A recogniser answer out of shape leaves the bundle as written and the preview says NotFiltered. Guard: `tests/feedback/main.rs::gate::a_recogniser_answer_out_of_shape_leaves_the_bundle_as_written_and_not_filtered`. Break: in `src/body/filter.rs`, `recognise`, `Ok(answered.map(|read| read.spans.into_iter().map(|span| RecognisedSpan { message: span.message, start: span.start, end: span.end, label: span.label }).collect()).ok_or(FilterRefused::Unavailable))` becomes `Ok(Ok(answered.map_or(Vec::new(), |read| read.spans.into_iter().map(|span| RecognisedSpan { message: span.message, start: span.start, end: span.end, label: span.label }).collect())))`.
- **secret leaves**: Bytes leave only if the reporter's words are unchanged since the preview; a changed note asks again with a new preview. Guard: `tests/feedback/main.rs::gate::the_notes_of_a_previewed_report_changed_since_the_preview_are_not_sent`. Break: in `src/body/send.rs`, `kept_of`, `if record.fields.get(super::bundle::ISSUE_WORDS)` becomes `if false && record.fields.get(super::bundle::ISSUE_WORDS)`.
- **cash leaves**: A send whose outcome stayed unknown is retried only by the owner's own direct call. Guard: `tests::retry_of_an_unknown_outcome::a_body_nested_in_the_owners_act_cannot_retry_a_send_of_unknown_outcome`. Break: in `src/body/send.rs`, `retry`, `(core.called_by_a_body() || !core.grant_basis().is_granted())` becomes `(false && core.called_by_a_body() || !core.grant_basis().is_granted())`.

# pack-phone-line (`phone`): the first build and its first mend run

- Lines of Rust: 1,029 of code (`src/` without `tests.rs`), 784 of tests (`src/tests.rs`, `tests/gate/`); the old code it
  stands for: 1,536 lines (and 430 dropped); `forms.rs` held 232 lines of other packs' forms spelt again: those of
  `channels` and `identity` are types of `forms-channels` and `forms-channel-identity` now, `voice`'s are spelt still.
- `cargo check -p pack-phone-line` after a one-line edit: 0.25 s (two runs); `cargo test -p pack-phone-line` (build and
  run): 3.9 s, on the builders' machine while other builds ran. 24 tests.
- Files opened outside this folder: about 45 (the guide, the briefs and names pages, core sources for the API, the example packs, the old files).

## What it is
A call to an agent's number is one row, `phone.call` (a plain table of the pack's own, keyed by the line's agent and
going with that agent's erase): the number rung, the caller's number as the bridge read it, the state (rang, answered,
missed, ended), why it was missed, whether it was reviewed, the reach at the answer. Four verbs (`phone.arrive`,
`phone.answer`, `phone.review`, `phone.read`), three keys, two ports filled. The names: `NAMES.md` of the job folder,
spelt from `src/forms.rs` and `src/lib.rs`.

- The line is read through `identity.read` (the chief's ruling JUDGE-N1): a live address of the vault's own on the
  platform `phone`, not delegated, held by an agent (old `line_in_txn`). Which provider made the number is not asked.
- `phone.arrive` is the entry of the pack's own port `phone.bridge` (operation `phone.bridge.arrived`, the form of
  `identity`'s own signal entry): an arrival is never held (the lead's ruling on PHONE-ARRIVE-ASKS: the provider's
  report of what already happened; it sends nothing, spends nothing, reaches nobody outside). It FAILS CLOSED (old
  `admitted_line_in_txn`): a report is taken only from the line's own bridge, the provider that holds the line's
  number, acting as itself (`cx.is_own_act_of`, as `identity`'s own signal entry does); another pack's act gets the
  word and text of a number that is no line, and no person's call reaches the entry (`gate.no_such_verb`).
- `phone.answer` is for the line's own agent only (`cx.for_whom`), on a call that rings, on a line that is on, after
  the line is read again (`identity.read.own`: still live, still the call's agent's, still of its bridge); it calls
  `voice.session` (`Start`, at the bridge's rate, channels and language) with the caller as the run's audience (a
  contact), and hands the bridge the session's state (its answer is not kept) and whether a recording is announced.
  The holders on the chain each hold the power of `voice.session`: the agent's Grant bounds the session.
- The reach is read in ONE place (`src/reach.rs`): `caller_history` (default), `whole_vault`, a custom scope's name;
  the reach in force is the meet of the reach at the answer and of now (old `CallReach::meet`; kept with its property,
  no caller in the body until G31). Applying it to the
  reads of the run is Scope's (G31); the pack keeps the reach at the answer on the row.
- `identity.provider`: `describe` names a number of the vault's own; `provision` refuses (`phone.rent_has_no_hold`):
  a number is rented each month and the core cannot hold the rent (G105, with `identity`'s G73), so nothing is
  journalled and nothing leaves; `prove` answers `NotHeld` (this pack asked the bridge for nothing under any key: proof
  here), which lets a reservation be given up; `release` and `signals` answer `identity.not_offered`.
- `channels.platform`: `describe` answers the platform `phone` (it is this pack's name: `channels` names the filler by
  the platform), pushed, carrying NO word: a call out is not built (below).

## The gate (the brief, section 6), sentence by sentence
| # | Result | Tests (named as the sentence; "part" proves what the core carries today) |
| --- | --- | --- |
| 1 | NOT PASSED: G24 (no door in for the bridge), G5 (its signature), G87; `channels.land` is not declared (no `channels.event`). Only the line's own bridge is taken (the provider's own act): proved; an arrival is never held (no ask stands): proved | `sentence_1_part_a_call_while_the_line_is_off_is_missed_with_line_off_listed_and_kept_once`, `an_arrival_from_the_lines_own_bridge_is_never_held_and_its_answer_says_rang`, `an_erased_call_stays_erased_on_a_replay`, `a_report_from_anyone_but_the_lines_own_bridge_is_refused_and_tells_nothing_of_the_line` |
| 2 | NOT PASSED: waits for voice's landing; G31 (the read narrowed to the reach), G87 (the caller is a contact Memory does not hold: a view narrowed to it gives nothing at all), G10 and PHONE-N5 (the Owner is asked twice). The answer's call of the session names the call row in `binds` and the ask shows it (PHONE-N4, closed by landing 70). The line read again before the answer (a released number is not answered, no session): proved against the stand-in, with the Grant and the asks given by hand | `sentence_2_part_with_the_line_on_the_call_rings_and_without_voice_the_answer_ends_refused`, `sentence_2_part_with_a_stand_in_of_voice_the_answer_starts_one_session_shown_to_the_caller`, `the_answer_names_the_call_row_and_the_ask_shows_it_as_the_callers_view_gave_it`, `a_call_whose_number_is_released_while_it_rings_is_not_answered_and_no_session_starts` |
| 3 | NOT PASSED: G31 (the narrowing during a call); waits for voice's landing. The switch during a call: against the stand-in, with the Grant and the asks given by hand | `sentences_3_and_5_part_a_call_goes_on_to_its_end_when_the_line_is_switched_off_and_the_next_is_missed` |
| 4 | NOT PASSED: PHONE-N2 (the plain warning); "in the list of changes" is not read here. Both keys refuse an agent that holds `setting.set` (`setting.risky_needs_owner`) | `sentence_4_part_an_agent_holding_setting_set_is_refused_the_line_switch_and_the_reach` |
| 5 | NOT PASSED: the transcript as turns of talk waits for voice's landing. Ended, reviewed, close/reopen/tick: proved; nothing answered twice: against the stand-in, with the Grant and the asks given by hand | `sentence_5_part_review_marks_a_call_and_a_close_reopen_and_tick_leave_it_as_it_was`, `sentences_3_and_5_part_...` |
| 6 | NOT PASSED: PHONE-N6 (the erase of the line's number does not reach its calls); the erase of the SESSION (the brief's NEW need: a row names its sources; waits for voice). A member without `phone.read`, one with it at another place, the agent's erase with the body switched off: proved; a call of an erased number reads as no call and the next review deletes it: proved | `sentence_6_part_a_member_without_the_power_reads_no_call_and_the_agents_erase_takes_the_row`, `sentence_6_part_a_call_of_an_erased_number_reads_as_no_call_and_the_next_review_deletes_it` |
| 7 | NOT PASSED: the secret (sentence 2, G31). Money: no hold and no request for a number (proved); this pack takes and matches no print of a voice (it has no such code); the recording's announcement is told to the bridge, not proved through one | `sentence_7_part_a_number_asked_of_this_pack_is_not_made_while_the_rent_has_no_hold`, `the_medium_call_is_described_to_channels_and_carries_no_word` |

The four every pack owes: installed and used (`installed_and_used_with_no_step_by_hand_a_call_is_listed`); close,
reopen and tick (`sentence_5_part_...`, `sentences_3_and_5_part_...`); a second reader (`sentence_6_part_...`); an erase
with the body switched off (`sentence_6_part_...`). Pinned as TODAY (turns round when the core changes): two asks for
one answer (`sentence_2_part_with_a_stand_in_...`, PHONE-N5).

THE STAND-INS (tests only). `numbers` fills `identity.provider` for the platform `phone` and holds a number at once:
it stands for a number the vault was given before; it sends and charges nothing, so that the REAL `identity` holds a
live line. `voice` (not landed) is built from its names page only (`voice.session`: reversible work, one-way, its
answer not kept, shown to the frame's audience; a `Start` answers a state and no part; any other first part is refused
`voice.not_started`); it keeps who each start was shown to. The real `identity` and `channels` are dev-dependencies.

## The old lines
| Piece | Mark | Old (lines) | New |
| --- | --- | --- | --- |
| the line and an arrival, once per call | PORT | `crates/oneiron/src/phone_line/mod.rs` (347), `crates/oneiron/src/surface_event/handoff/phone_line.rs` (80) | `src/call.rs` (97), `body.rs` `arrive`, `line_of` (55) |
| the answer, the reach for the whole call | PORT | `crates/oneiron/src/phone_line/answer.rs` (268), `crates/oneiron/src/voice_call/reach.rs` (128) | `src/reach.rs` (77), `call.rs` `on_answer`, `body.rs` `answer_call` (45) |
| the declaration | REWRITE | `crates/oneiron/src/phone_line/tables.rs` (15), `crates/oneiron-records/src/phone_line/mod.rs` (61) | `declaration.rs` (97), `lib.rs` (127), own forms in `forms.rs` (120) |
| the arrival from a proved bridge | REWRITE | `crates/oneiron-server/src/api/phone_line.rs` (241) | not built: G24, G5 |
| the start of the voice session | REWRITE | `crates/oneiron-server/src/voice_host/phone.rs` (246), `.../boot/phone_call.rs` (150) | `body.rs` `answer_call`; the check before sound is `voice`'s |
| a filter of a caller's reach | DROP | `crates/oneiron/src/claim/scoped_read/phone_line.rs` (430) | none: Scope's (G31) |
| the two ports filled | new | none | `body.rs` entries (40), other packs' forms in `forms.rs` (230) |

Rules kept, each with its test: the key of a call from the line and the length and bytes of the bridge's id (old
`arrival_key`); the digest of the whole report (old `input_digest`: the id and the caller), a replay answers the first
result, other content is refused, an erased call stays erased (old `replay_in_txn`, `StoredArrival::Erased`); a blank id
refused (old `enqueue_phone_line_arrival_as`); a delegated, absent, other-platform or not-live line refused (old
`line_in_txn`); a report only from the line's own bridge, refused as for no line (old `admitted_line_in_txn`); the
answer only for the line's agent, on the line read again (old `answer_line_in_txn`); a call of an erased line read as
no call and deleted by the next review (old `drop_identity_in_txn`, in part: PHONE-N6); the three reaches and their meet (caller rule, confinement,
scope; old `CallReach::of`, `meet`; a custom scope keeps the caller rule, REACH-CUSTOM-CALLER-RULE = A). Not carried
(design choice 3): the 256 documents of a custom reach, a depth of 4, 64 steps. A ceiling in code (the five rules, 5):
4,096 bytes for the bridge's id and the caller's number.

A CHANGED RULE: the key of a call starts with the line's agent (it goes with that agent's erase), where old
`arrival_key` was the line and the call id only. After a rebind of the line to another agent, the same bridge call id
lands as a second row, and its end is refused `phone.no_such_call` for the first: the first row stays as it was (rang
or answered; the answer of it is refused, as the line is read again). The mend needs a row that goes with its agent
without the agent in its key: a need of the core, not filed in this run.
PHONE-KEY-REBIND: when c-memory-13 lands (a parent's delete or erase takes CASCADE or PROMOTE for the children of a kind
that declares its parent field), `phone.call` can declare its agent as its parent field and the call's key can drop
the agent; nothing is built for it before then.

## What stays after an erase
Nothing of the pack's, with one exception: the erase of the LINE's address alone leaves its calls until the next
review meets them (PHONE-N6; below, "NOT done"); they read as no call from that erase on. The row goes with the erase of its agent (`goes_with` `people.person`) and with the Owner's
erase of the row itself; a replay of an erased call is refused `memory.row_erased`. Proved by a scan of every stored
row for the caller's number. The CALLER's own erase does not reach the row: the caller is no contact of Memory's
(G87), so nothing names them but the number in the row; until then the Owner erases a call, or its agent. The caller's audience id (`Id::of("phone.caller", [line, number])`) is a fingerprint and
travels in the frame of the session's call, as Memory's own contact id is made from an address.

## NOT done, each with its reason
- The door in `phone.ring` and the bridge's signature: G24, G5. `phone.arrive` FAILS CLOSED (old
  `admitted_line_in_txn`): a report is taken only from the line's own bridge, the provider that holds its number,
  acting as itself (`cx.is_own_act_of`); no person's call reaches the entry, the Owner included. In the
  tests the provider stand-in `numbers` is the bridge and its own job reports through `phone.bridge`, with no ask.
- `channels.land` and `channels.event`: not declared by `channels` (NAMES-GAP in the lead's notes); an arrival lands
  no event.
- `phone.arrive` does not call `phone.answer` itself: the call's row is committed with the arrival, and an inner act
  reads the view before that commit, so the answer is a second act of the bridge's or the agent's
  (`CHOICE[phone-answer-apart]`).
- A call out (`channels.platform.encode`): the bridge's request for it is not documented anywhere this build may read,
  and it costs money the core cannot hold (G105, G73): `describe` carries no word, so `channels` refuses the send
  (`channels.word_not_carried`) before anything is asked.
- The make of a number: refused before any request (G105, G73); no outcome entry and no `make_told`, since nothing is
  ever journalled. `describe` names no price: the port's form cannot say "priced, the amount is the far side's"
  (NAMES-GAP[channel-identity] in the lead's notes).
- `phone.transcript`: not declared until its reader is built: `voice.session`'s start has no field for it
  (NAMES-GAP[voice]).
- Old `drop_identity_in_txn` ("identity deletion removes its phone settings and private arrival metadata") is kept
  only in part: an erase of a line's `identity.address` does not reach this pack's rows (PHONE-N6: `identity`'s table
  has no reader rule and the core tells an erase only where the hearer's own view gives the row). What is kept: a call
  names its line; a call whose line no longer stands is not listed by `phone.read`, and the next `phone.review` that
  meets it deletes it (`phone.dropped`). Until then the caller's number stays in the row (and a plain delete does not
  travel to a second machine).
- PHONE-READ-NEEDS-IDENTITY: `phone.read` lists a call only when `identity` answers that its line stands; when
  `identity` gives this reader no answer (not installed, or the read refused), no call is listed: it fails closed, as
  built.
- The reach applied to the run's reads (G31); a circle of trust in its place (the brief's added section): later, in
  `src/reach.rs` alone.

## The names others lean on
A line's bridge (the provider pack that holds its number) reports a call through this pack's own port `phone.bridge`,
operation `phone.bridge.arrived`, filled by `phone` (`PortCall::new(BRIDGE, ARRIVED).filled_by(phone)`): request
`phone.form.report` (`Report { line, call, caller, what }`), answer `phone.form.call_changed`. Its other forms are in
the job folder's `NAMES.md`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: Only this line's own item row can widen a call's reach beyond caller_history. Guard: `tests::only_the_exact_item_source_can_widen_reach`. Break: in `src/reach.rs`, `for_line`, `Some(v) if v.source == Source::Row(SettingPlace::Item(line)) => name_of(Some(&v.value)),` becomes `Some(v) => name_of(Some(&v.value)),`.
- **sole-copy data lost**: phone.read lists no call of a line that no longer stands; a call of an erased number reads as no call. Guard: `tests::a_call_of_a_line_that_no_longer_stands_reads_as_no_call`. Break: in `src/body.rs`, `read`, `.filter(|(_, row)| stands(row.line))` becomes `.filter(|(_, row)| true)`.

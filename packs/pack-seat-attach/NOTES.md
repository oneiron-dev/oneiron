# pack-seat-attach: notes of the first build

- Lines of Rust: 951 code (src, tests apart), 1128 tests (the mend run of the fourth reading: +23 code, +105
  tests).
  Old lines it stands for: 958, all dropped (a host's wake delivery and the bridge's wake pump), read as cases.
- `test_change.py pack-seat-attach` on the builders' machine: 35 tests, 8.6 s in all (build and run) after a warm
  edit under a load of about 20; the gate's doors run in about 1.4 s.
- Files opened outside the crate: about 38 (the guide, the pack brief, two names files, the plan's lines, the core's
  shared pages index, `pack-seat-endpoint` and `pack-call-volume` as examples, `proofs-host`, and core
  declarations: `core-pack-api` body and declaration, `core-rows` kinds, `core-decls` schedule, setting, checkin,
  grant, people, `core-gate` call's write scan, `core-secret` scan, `core-gate-bodies` machine).

## What it is, and who the harness is today
A person attaches a harness for an agent with `seatattach.attach`; the row stays on the machine where it was made
and goes with the agent's erase. The dispatcher's try for that agent is handed to the attachment through the port
`dispatch.seat` (`seatattach.seat.run`): a new try is carried and answered `Parked { after_ms: the lease }`;
a later try of the same run answers the harness's end, or `Failed { word: seatattach.seat_gone }` once no recorded
`alive`, ack or result came within the lease. A detach ends the carried try in its own write and clears the carry, so
an attach lands after it whatever the dispatcher does; a later try of that run is answered with that kept end. A run
that ended once on the seat is never carried again. The harness takes the try's wakes page by page from a cursor (a
plain read), calls `seatattach.alive` while it works on the try, acknowledges the wakes and hands back its end and
streams.

THE "HARNESS" OF EVERY TEST IS THE ATTACHING PERSON'S (OR THE AGENT'S) OWN CALLS of take, ack and result through the
Gate. Nothing proves that a connection is a harness's, or the agent's (SEAT-1), and a harness's call of any other verb
is not carried as the agent's act (G34, an open card of the Owner's): none is built, no bridge, no nested call "as the
agent", and the pack asks no power but its own entries'. It writes no row of People, Grant or Machine and calls no
verb of theirs.

The dispatcher of the tests is a stand-in (`tests/seat_attach/stand_ins.rs`): `agent-dispatch` has not landed. It
offers `dispatch.seat` exactly as that pack's names file writes it and reads the seat's answer as its work does (a
refused entry is a failed try with the refusal's word). The forms stand in `forms-dispatch`, for this pack and for
`agent-dispatch` alike; the kept lines there hold their bytes.

## The gate (the brief, part 6)
SEAT-PARK: "proved against a dispatcher that keeps a parked outside run alive; the published names fail it". The
stand-in dispatcher (`tests/seat_attach/stand_ins.rs`, `OutsidePark`) reads this outside seat's `Parked` in one of
two ways, an argument of each test: as `agent-dispatch`'s names publish it today (the run fails
`dispatch.outside_seat_parked`), or as the mend that pack is to land (the park stays live under the try's lease).
`s2_against_the_names_as_published_the_run_fails_at_its_first_hand_over` shows the first. Every door that hands a
try twice runs under the second and stays NOT PASSED (SEAT-PARK) until `agent-dispatch` lands so.

| Sentence | State | Caller proved for | Test |
| --- | --- | --- | --- |
| 1 carried call, its receipt, a verb the agent lacks | NOT PASSED: G34, SEAT-1 (no carried call is built; a direct call by the agent's key proves the Gate, not a carried call) | none | none |
| 2 take before the deadline; ack marks; repeats change nothing | NOT PASSED: SEAT-PARK (the seat's half holds under the mended dispatcher; an ack after the result changes no mark: `an_ack_after_the_result_changes_no_mark`); the agent's ack and result with no ask (the ruling SEAT-ACK-ASKS): NOT PASSED, SEATATTACH-N4. The ack's effect on the vault's wake rows (`dispatch.rows`): NOT PASSED, `agent-dispatch` has not landed; no wake row is marked and the declaration claims only the pack's own rows | the Owner; the agent's own key through its asks (its ack and result ask the Owner, who confirms) | `s2_for_the_owner_...`, `s2_for_the_agent_through_its_asks_...`, `s2_against_the_names_as_published_the_run_fails_at_its_first_hand_over` |
| 3 close, reopen, tick; this machine alone; cursor | the SEAT'S HALF (the row and the log of alive calls on this machine alone, read on from the cursor, no wake twice) PASSED under BOTH readings of a park: the door hands one try and reads nothing of the dispatcher's answer. The dispatcher's half (the run behind those wakes is alive): NOT PASSED, SEAT-PARK; under the published names that run has already failed | the Owner | `s3_after_a_close_a_reopen_and_a_tick_...` (mended dispatcher), `s3_against_the_names_as_published_the_seats_half_...` (published) |
| 4 harness gone: lease ends the try as seat gone; task stays; run unconfirmed, not taken again | NOT PASSED: SEAT-PARK for the seat's half (holds under the mended dispatcher). The lease runs from the newest of: the recorded `alive` copied in at a hand-over or detach, the last ack, the last result. The agent's own `alive` calls (reads, done at once, recorded by the Gate) keep it past `seatattach.lease_ms` with no answer of the Owner's; without them the try ends as seat gone. An idle take and a refused `alive` leave no row; twelve `alive` calls and three parked hand-overs leave the table empty of the agent's rows. THE CEILING: a try whose run passes its own `wrap_at` (a job's wake alone carries one) with no result ends as seat gone at the next hand-over though `alive` kept the lease; `alive` shows the deadline on both sides of it and past it renews nothing; a take hands no wake past it; an ack and a result still land until that hand-over, by the same rule as after a lapsed lease (proved with the agent's key: the ack and the result let through past the wrap end the try as the harness said). NO CEILING FOR AN ORDINARY RUN (no number of this pack's own): its try is kept alive as long as its harness calls in; the dispatcher's own give-up ends the rest. Every hand-over that answers, the two early answers included, copies the newest `alive` before it deletes the recorded rows. LIMIT, under ASK-ON-SILENCE (the ruling SEAT-ACK-ASKS that lets the agent's ack and result go with no ask is NOT BUILT: SEATATTACH-N4): an agent's held result is seen by no code of the pack; the harness keeps calling `alive` until its result is answered (PACK.md). Proved as a pair of doors with the agent's key: kept up until the Owner's yes, the result lands and no wake is handed again; without it the try ends as seat gone and the late ack and result are refused `seatattach.not_this_try`. The lease is one number for the park and for `gone` (0 or below: the default). The run's state is the dispatcher's (not landed). No row of another pack is deleted or changed (keys and versions compared) | the AGENT's own key (alive; its held ack and result, answered by the Owner); the Owner (acks) | `s4_the_agents_alive_calls_alone_keep_the_lease_and_one_hand_over_leaves_no_row_of_them`, `s4_past_its_wrap_a_try_with_no_result_ends_as_seat_gone_though_the_agents_alive_is_answered_with_the_deadline`, `s4_an_ack_and_a_result_let_through_past_the_wrap_land_and_the_try_ends_as_the_harness_said`, `s4_an_early_answer_for_one_run_keeps_the_alive_calls_of_another_runs_try`, `s4_a_harness_that_keeps_alive_until_its_held_result_is_answered_...`, `s4_a_harness_that_stops_before_its_held_result_is_answered_...`, `s4_an_ack_with_no_ids_renews_the_lease`, `s4_the_harness_goes_away_...`, `a_lease_of_zero_parks_for_the_default_and_ends_one_past_it`, `a_recorded_alive_renews_the_lease_at_the_hand_over` |
| 5 a Member who does not hold the agent; another agent's harness | PASSED for "does not hold" on the take half: a member's or another agent's take is refused `seatattach.not_attached` (the body binds the call to the agent or its attacher while an Owner). The ATTACH half rests on what the caller's view shows, NOT on holding the agent (SEATATTACH-N1): a member holds no attach by its preset; a member given attach by a Grant at `home` is refused only because its view does not show People's row (`seatattach.no_such_agent`); one given attach with a reach that shows People's rows could attach any agent shown there (it still takes no wake, `bound` asks for an Owner attacher); a member's or another agent's take is refused `seatattach.not_attached`; another agent's ack, its ask answered by the Owner, is refused `seatattach.not_attached`; another place shows nothing. The positive "a Member who holds it attaches": NOT PASSED, SEATATTACH-N1 | a member, another agent, the Owner at another place, the agent | `s5_a_member_who_does_not_hold_the_agent_...` |
| 6 erase removes attachments; detaching ends the carried try | the erase (body off) removes the attachment: PASSED; the recorded `alive` calls since the attachment's last write stay (keyed by the act): NOT PASSED, SEATATTACH-N3. Detach ending the seat's try: PASSED under BOTH readings of a park (the detach ends the try in its own write, clears the carry, deletes every recorded `alive` of the agent, an attach lands at once; under the mended dispatcher the run's next try gets the kept end), and the property `no_order_of_moves_reaches_a_state_from_which_no_attach_lands`. The end of a CARRIED CALL: NOT PASSED, G34 | the Owner; the agent detaches its own seat through its ask | `s6_erasing_...`, `s6_detaching_ends_the_try_the_attachment_carries_and_an_attach_lands_after_it`, `s6_against_the_names_as_published_a_detach_frees_the_seat_...` |
| 7 losses | PART: no byte of a stream is stored in any row (a plain stream and a stream that used a secret, each found by its marker), the dispatcher is told each stream's mark (its last step runs under the mended dispatcher, SEAT-PARK), no verb spends or calls a port, the pack asks no power of another pack; "attached by someone who does not hold the agent is refused" as the connection's proof: NOT PASSED, SEAT-1 | the Owner | `s7_what_a_harness_returns_keeps_no_byte_in_the_packs_rows_and_the_pack_spends_and_deletes_nothing` |
The four every pack owes: `the_pack_is_installed_and_used_with_no_step_by_hand`, s3 (close, reopen, tick), s5 (a
second reader), s6 (an erase with the body off). Pure parts: four properties and nine fixed tests in `src/tests.rs`,
among them `the_same_hand_over_twice_gives_one_carry_and_one_end`,
`a_run_a_detach_ended_is_answered_with_its_kept_end_after_another_run_ended_and_never_carried_again`,
`the_row_stays_the_same_size_however_many_runs_end_on_it`,
`a_try_whose_result_landed_is_closed_with_its_end_when_a_try_of_another_run_comes`,
`a_try_whose_run_passed_its_wrap_ends_as_seat_gone_whatever_alive_came`,
`every_early_answer_copies_the_newest_alive_into_the_carried_try_of_another_run`,
`while_the_kept_ends_are_full_a_new_run_is_given_back_and_no_end_is_dropped` and
`no_order_of_moves_reaches_a_state_from_which_no_attach_lands` (its dispatcher keeps its own record: it hands no new
try of a run it was answered an end for or refused; every try of a run that ended on the seat unheard is answered
with its kept end, never refused, never carried again; six runs against a kept set of 1 to 3 reach the bound, where
a new run is given back and nothing changes; the kept ends with the carried try stay within `seatattach.ended_kept`).

THE LOG OF ALIVE CALLS, ITS BOUND. `seatattach.alive` is answered only while the try it names is carried here, so
an idle seat adds no row (a refused read leaves none: the Gate's own rule, `core-gate-tests` `logged_read_tests`).
Every hand-over (a parked one included) and every detach of the agent copies the newest recorded moment into the
attachment and deletes ALL of that agent's rows in the same write. So `seatattach.alive_log` holds, for each carried
try, the calls of ONE HAND-OVER INTERVAL, and a hand-over scans that many rows. That interval is one lease only once
`agent-dispatch` keeps a parked outside run alive (SEAT-PARK's mend: it hands the try again within the lease it was
told). Under its names as published the run fails at its first hand-over and no next one comes, yet the seat still
carries the try and a harness that keeps calling `alive` (PACK.md) adds rows for the whole try: until it stops, a
detach, or a try of the agent's next run (an `alive` past the run's `wrap_at` is still answered and recorded, but
renews nothing). An erase in that time leaves those rows (SEATATTACH-N3).

ENDED RUNS, WHICH IDS GO AND WHEN (the third reading's MED: the row kept the id of every run it ever ended). A
run is never carried twice because each end is kept exactly as long as the dispatcher can still hand a try of it:
- ANSWERED (`ended`, one): a try of the run was answered with its end through the entry. It stays until the next
  answered end. Once that try lands, the dispatcher's own record holds the run over (a run is live only Ready or
  Parked) and hands it no new try; a try of the same bytes that did not land is handed the earlier answer by the core,
  which does not run the entry twice (`agent-dispatch`'s names, CHANGED-6). The slot answers a repeat of that try
  anyway, and refuses an older try of it.
- UNHEARD (`unanswered`): the try ended here with no try of the dispatcher answered so: a detach ended it, or a try
  of another run came while it was lapsed, past its wrap, or holding its result (then it keeps the HARNESS'S end; the
  third reading's LOW). Its run's next try is answered with that kept end, and it moves to the answered slot. NO END
  IS EVER DROPPED (the lead's ruling on the fourth reading): with the carried try they stay within
  `seatattach.ended_kept` where it is set, and while they fill it a new run is given back (`GaveBack`, the port's
  "not now": nothing changes) until the dispatcher hears one. It is not set by default (23 Dec 2026; it was 8): no
  run is given back. THE COST of a number: a run the dispatcher never tries again (under the names as published every
  parked run, since a park of an outside seat fails it; under SEAT-PARK's mend a run it gives up itself) holds its
  slot for good, so that many such runs stop the seat carrying any run until the agent's erase; with none set the row
  grows by one small end for each. A
  thousand runs ended and heard leave the row the same size (`the_row_stays_the_same_size_however_many_runs_end_on_it`).
The stored form changed (`ended_runs` is gone, `unanswered` and the carried try's `wrap_at` are new, both skipped
when empty): no vault holds a row of the earlier form, the move has not shipped.

THE LEASE AND THE OWNER'S ASKS (the lead's rulings): the lease does not hang on an answer of the Owner's. The take
is a plain read again; the lease is kept by `seatattach.alive`, a read that is RECORDED
(`VerbDecl::read(..).logged_in(seatattach.alive_log)`): the Gate leaves one row per answered call and never holds a
read, and the run entry reads the newest of them for this agent (at or after the attachment's `at`). The ack and
result stay one-way writes (an open card of the Owner's), unchanged: no class and no undo changed.

SEATATTACH-N2 bears on sentences 2 and 5 where they name "the agent": attach refuses an id the act's view shows no
person for (`seatattach.no_such_agent`), but cannot tell an agent from a human (`// NEED[SEATATTACH-N2]` in
`src/body.rs`). `agent-definitions`' published names give no read from a person id to its definition.

ASK-ON-SILENCE, proved: the agent's own ack and result (one-way writes) are held and ask the Owner at once (s2 for
the agent); another agent's ack on this agent's attachment asks too, and reaches the Owner at the ask's next rung, a
day on (s5); the agent's detach asks (s6). The Owner's check-in row for the class lets them go; no test writes one.
The lease no longer waits on these asks: the agent's `alive` calls keep it (s4). ITS LIMIT: a held result is seen
by no code of the pack. The harness's duty (PACK.md, NAMES.md): keep calling `alive` until the result is answered;
the two doors of s4 prove both sides.

THE RULING SEAT-ACK-ASKS (Sat 5 Dec 2026, for the lane): an attached agent records its own picked-up work and its
finished runs with NO ask each time; attach and detach keep their ask. NOT BUILT: the core gives a pack no honest way
(SEATATTACH-N4). The hold is not the verbs' undo or class. In a rooted vault an agent's write on a machine not named
for it is "propose" (GR-8, ARCH-0093 1.6): the Gate hands its act the mode "always ask" whatever its class, undo or
row (`core-gate-read`, `judge.rs`, `mode_composed`), which is why the agent's detach, whose undo is attach, is held
the same (s6). The one lever the core has is the Owner's naming of the machine for the agent (`machine.name_agent`):
it lets EVERY write of that agent on the machine go by the role's table, detach included (which the ruling keeps
asking) and every other pack's verbs, and it cannot say "for its own carried try". A different undo or class would
be untrue and would not pass GR-8 either; a mode row of the Owner's is his, not a test's. The doors stay as they are
and the harness's duty stays in PACK.md and NAMES.md until the core lets a pack say it.

DETACH'S UNDO: `Undo::ByVerb seatattach.attach` (the brief's): an attach after a detach restores the seat. Its
limit: the try the detach ended does not come back (the dispatcher was told "seat gone"); the task stays.

## Numbers this build chose
- `seatattach.lease_ms` = 300000 (`// CHOICE[SEATATTACH-lease]`), computed once (`lease::lease_of`: 0 or below
  reads as the default) for the park and for `gone`. The old delivery gave no connection up by a wait:
  `crates/oneiron-server/src/wake_adapters/` kept a connection's wakes until it closed; its only waits are a helper's
  5 s (`delivery.rs`, `HELPER_TIMEOUT`) and the bridge's 8 s poll (`commands/mcp_bridge/wake.rs`,
  `WAKE_POLL_TIMEOUT`), neither a lease. The core's Run has a lease of its executor (`core-run`, `lease_end`), not of
  a parked try. So it stays a key (a park needs a number), NORMAL.
- `seatattach.wakes.page` = 256 (CHOICE[DISP-8], the old bridge's 256 pending wakes, now a page size).
- `seatattach.ended_kept` not set (`// CHOICE[SEATATTACH-ended-kept]`), NORMAL: ends nobody heard yet, kept for their
  run's next try; below 1 reads as 1. No old number stands behind it (the old delivery kept no run).

## Old lines
| Old (relative to the old repository) | Lines | Here |
| --- | --- | --- |
| `crates/oneiron-server/src/wake_adapters/` (4 files) | 823 | dropped: the take with its cursor (`lease::page_from`), the ack by ids (`lease::mark`) |
| `crates/oneiron-server/src/commands/mcp_bridge/wake.rs` | 135 | dropped: the 256 pending wakes are the page key (CHOICE[DISP-8]) |

## What stays after an erase, and why
- The agent's erase takes its attachment row (its key hangs on the agent's person row).
- The log of alive calls (`seatattach.alive_log`, the Gate's `ReadLogged` rows: the caller's holder, for whom, when,
  and the asked agent id and run id; no word of content) is keyed by the act, so the agent's erase does NOT reach it
  (SEATATTACH-N3). Each hand-over and each detach deletes all of the agent's recorded calls, and an idle seat adds
  none, so what stays after an erase is the calls since the last hand-over of the try carried at the erase (one
  hand-over interval; one lease under SEAT-PARK's mend): the agent's id and a run id in each (`s6_erasing_...`).
- The row holds ids and marks only: the attacher's id (`by`), the carried wakes' ids, the marks taken, and per stream
  only whether it used a secret. No cause key, no waker's id, no byte of a stream (the guide's part 3: no word of
  content in a row of the pack's own table). The streams' bytes are not kept: the port's answer needs their marks
  alone today (`agent-dispatch` counts the streams and keeps none until `dispatch.exhaust`); when that is built,
  the seat stages a stream as large bytes the row uses, going with the row's erase.
- What outlives an erase: the attacher's id after the attacher's erase, and a wake's id after its wake row's erase
  (one key hangs on one row only). Ids, no content.

## Not done, with the reason
- Carried calls and their receipts, a verb the agent lacks refused although this pack's Grant names it (G34).
- Proof of a harness's connection, naming the agent at a machine (SEAT-1).
- "A Member who holds the agent attaches" (SEATATTACH-N1); today only an Owner attaches.
- The agent's or a member's ack and result are one-way writes: by the shipped table they ask the Owner each time on
  silence (his check-in row can let them go). Proved, see ASK-ON-SILENCE above. The lease holds by `alive`; a held
  result is the harness's duty to wait out (PACK.md).
- The recorded `alive` calls since the attachment's last write outlive the agent's erase (SEATATTACH-N3).
- The ruling SEAT-ACK-ASKS (the agent's own ack and result with no ask): SEATATTACH-N4.
- No end is dropped: eight ends the dispatcher never hears stop the seat carrying new runs (ENDED RUNS above, THE COST).
- SEAT-PARK: with `agent-dispatch`'s names as published, an outside seat that parks fails its run. Proved by a door;
  the sentences that need the mend are NOT PASSED above.
- An attacher who stops being an Owner is bound to nothing (the same check as detach's); no door of the base host
  ends an Owner's standing, so no door drives it.
- Whether the attached id is an AGENT and not a human: People's form, which no pack reads (SEATATTACH-N2); attach
  checks that the act's view shows a person of that id.

## Names other packs lean on
The job folder's `NAMES.md` (verbs, forms, the three entries of `dispatch.seat`, keys, words).

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A second person cannot attach over another person's standing attachment. Guard: `tests::a_second_person_cannot_attach_over_a_standing_attachment_of_another_person`. Break: in `src/lease.rs`, `attach`, `Some(a) if a.attached && a.by != by => Err(Refusal::new(words::ATTACHED_BY_ANOTHER, "another person's attachment of that agent stands here: it detaches first")),` becomes `Some(a) if false && a.attached && a.by != by => Err(Refusal::new(words::ATTACHED_BY_ANOTHER, "another person's attachment of that agent stands here: it detaches first")),`.

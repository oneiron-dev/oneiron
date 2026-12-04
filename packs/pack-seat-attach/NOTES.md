# pack-seat-attach: notes of the first build

- Lines of Rust: 824 code (src, tests apart), 810 tests (the mend run of the third reading: +78 code, +177 tests).
  Old lines it stands for: 958, all dropped (a host's wake delivery and the bridge's wake pump), read as cases.
- `test_change.py pack-seat-attach` on the builders' machine: 24 tests, build 1.8 s and run 1.3 s after a warm edit.
- Files opened outside the crate: about 38 (the guide, the pack brief, two names files, the plan's lines, the core's
  shared pages index, `pack-seat-endpoint` and `pack-call-volume` as examples, `proofs-host`, and core
  declarations: `core-pack-api` body and declaration, `core-rows` kinds, `core-decls` schedule, setting, checkin,
  grant, people, `core-gate` call's write scan, `core-secret` scan, `core-gate-bodies` machine).

## What it is, and who the harness is today
A person attaches a harness for an agent with `seatattach.attach`; the row stays on the machine where it was made
and goes with the agent's erase. The dispatcher's try for that agent is handed to the attachment through the port
`dispatch.seat` (`seatattach.seat.run`): a new try is carried and answered `Parked { after_ms: the lease }`;
a later try of the same run answers the harness's end, or `Failed { word: seatattach.seat_gone }` once no recorded
take, ack or result came within the lease. A detach ends the carried try in its own write and clears the carry, so
an attach lands after it whatever the dispatcher does; a later try of that run is answered with that kept end. The harness takes the try's wakes page by page from a
cursor, acknowledges them and hands back its end and streams.

THE "HARNESS" OF EVERY TEST IS THE ATTACHING PERSON'S (OR THE AGENT'S) OWN CALLS of take, ack and result through the
Gate. Nothing proves that a connection is a harness's, or the agent's (SEAT-1), and a harness's call of any other verb
is not carried as the agent's act (G34, an open card of the Owner's): none is built, no bridge, no nested call "as the
agent", and the pack asks no power but its own entries'. It writes no row of People, Grant or Machine and calls no
verb of theirs.

The dispatcher of the tests is a stand-in (`tests/seat_attach/stand_ins.rs`): `agent-dispatch` has not landed. It
offers `dispatch.seat` exactly as that pack's names file writes it and reads the seat's answer as its work does (a
refused entry is a failed try with the refusal's word). The forms are spelt from its names file (CHANGED-6 `landed`,
CHANGED-7 `SeatNote.wake`); a byte-for-byte test against its own types waits for it to land.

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
| 2 take before the deadline; ack marks; repeats change nothing | NOT PASSED: SEAT-PARK (the seat's half holds under the mended dispatcher; an ack after the result changes no mark: `an_ack_after_the_result_changes_no_mark`). The ack's effect on the vault's wake rows (`dispatch.rows`): NOT PASSED, `agent-dispatch` has not landed; no wake row is marked and the declaration claims only the pack's own rows | the Owner; the agent's own key through its asks (its ack and result ask the Owner, who confirms) | `s2_for_the_owner_...`, `s2_for_the_agent_through_its_asks_...`, `s2_against_the_names_as_published_the_run_fails_at_its_first_hand_over` |
| 3 close, reopen, tick; this machine alone; cursor | the SEAT'S HALF (the row and the log of takes on this machine alone, read on from the cursor, no wake twice) PASSED under BOTH readings of a park: the door hands one try and reads nothing of the dispatcher's answer. The dispatcher's half (the run behind those wakes is alive): NOT PASSED, SEAT-PARK; under the published names that run has already failed | the Owner | `s3_after_a_close_a_reopen_and_a_tick_...` (mended dispatcher), `s3_against_the_names_as_published_the_seats_half_...` (published) |
| 4 harness gone: lease ends the try as seat gone; task stays; run unconfirmed, not taken again | NOT PASSED: SEAT-PARK for the seat's half (holds under the mended dispatcher). The lease runs from the newest RECORDED take, ack or result: the agent's own takes (reads, done at once, recorded by the Gate) keep it past `seatattach.lease_ms` with no answer of the Owner's; without them the try ends as seat gone. The lease is one number for the park and for `gone` (0 or below: the default). The run's state is the dispatcher's (not landed). No row of another pack is deleted or changed (keys and versions compared) | the AGENT's own key (takes); the Owner (acks) | `s4_the_agents_takes_alone_keep_the_lease_...`, `s4_an_ack_with_no_ids_renews_the_lease`, `s4_the_harness_goes_away_...`, `a_lease_of_zero_parks_for_the_default_and_ends_one_past_it` |
| 5 a Member who does not hold the agent; another agent's harness | PASSED for "does not hold": a member holds no attach; a member given attach by a Grant names a person its view does not show (`seatattach.no_such_agent`); a member's or another agent's take is refused `seatattach.not_attached`; another agent's ack, its ask answered by the Owner, is refused `seatattach.not_attached`; another place shows nothing. The positive "a Member who holds it attaches": NOT PASSED, SEATATTACH-N1 | a member, another agent, the Owner at another place, the agent | `s5_a_member_who_does_not_hold_the_agent_...` |
| 6 erase removes attachments; detaching ends the carried try | the erase (body off) removes the attachment: PASSED; the recorded takes since the attachment's last write stay (keyed by the act): NOT PASSED, SEATATTACH-N3. Detach ending the seat's try: PASSED under BOTH readings of a park (the detach ends the try in its own write, clears the carry, an attach lands at once; under the mended dispatcher the run's next try gets the kept end), and the property `no_order_of_moves_reaches_a_state_from_which_no_attach_lands`. The end of a CARRIED CALL: NOT PASSED, G34 | the Owner; the agent detaches its own seat through its ask | `s6_erasing_...`, `s6_detaching_ends_the_try_the_attachment_carries_and_an_attach_lands_after_it`, `s6_against_the_names_as_published_a_detach_frees_the_seat_...` |
| 7 losses | PART: no byte of a stream is stored in any row (a planted value and a stream that used a secret), the dispatcher is told each stream's mark (its last step runs under the mended dispatcher, SEAT-PARK), no verb spends or calls a port, the pack asks no power of another pack; "attached by someone who does not hold the agent is refused" as the connection's proof: NOT PASSED, SEAT-1 | the Owner | `s7_what_a_harness_returns_keeps_no_byte_in_the_packs_rows_and_the_pack_spends_and_deletes_nothing` |
The four every pack owes: `the_pack_is_installed_and_used_with_no_step_by_hand`, s3 (close, reopen, tick), s5 (a
second reader), s6 (an erase with the body off). Pure parts: five properties and six fixed tests in `src/tests.rs`,
among them `the_same_hand_over_twice_gives_one_carry_and_one_end` and `no_order_of_moves_reaches_a_state_from_which_no_attach_lands`.

THE LEASE AND THE OWNER'S ASKS (the lead's ruling): the lease does not hang on an answer of the Owner's. A take is a
read that is RECORDED (`VerbDecl::read(..).logged_in(seatattach.take_log)`): the Gate leaves one row per answered
take and never holds a read, and the run entry reads the newest of them for this attachment (its agent, at or
after the attachment's `at`). The ack and result stay one-way writes (an open card of the Owner's), unchanged.

SEATATTACH-N2 bears on sentences 2 and 5 where they name "the agent": attach refuses an id the act's view shows no
person for (`seatattach.no_such_agent`), but cannot tell an agent from a human (`// NEED[SEATATTACH-N2]` in
`src/body.rs`). `agent-definitions`' published names give no read from a person id to its definition.

ASK-ON-SILENCE, proved: the agent's own ack and result (one-way writes) are held and ask the Owner at once (s2 for
the agent); another agent's ack on this agent's attachment asks too, and reaches the Owner at the ask's next rung, a
day on (s5); the agent's detach asks (s6). The Owner's check-in row for the class lets them go; no test writes one.
The lease no longer waits on these asks: the agent's takes keep it (s4).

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

## Old lines
| Old (relative to the old repository) | Lines | Here |
| --- | --- | --- |
| `crates/oneiron-server/src/wake_adapters/` (4 files) | 823 | dropped: the take with its cursor (`lease::page_from`), the ack by ids (`lease::mark`) |
| `crates/oneiron-server/src/commands/mcp_bridge/wake.rs` | 135 | dropped: the 256 pending wakes are the page key (CHOICE[DISP-8]) |

## What stays after an erase, and why
- The agent's erase takes its attachment row (its key hangs on the agent's person row).
- The log of takes (`seatattach.take_log`, the Gate's `ReadLogged` rows: the caller's holder, for whom, when, and
  the asked agent id and cursor; no word of content) is keyed by the act, so the agent's erase does NOT reach it
  (SEATATTACH-N3). Each hand-over and each detach deletes the attachment's recorded takes, so what stays after an
  erase is the takes since the attachment's last write: the agent's id and a cursor in each (`s6_erasing_...`).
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
  silence (his check-in row can let them go). Proved, see ASK-ON-SILENCE above. The lease holds by takes.
- The recorded takes since the attachment's last write outlive the agent's erase (SEATATTACH-N3).
- The row keeps the LAST end alone: a run a detach ended keeps its answer until another try of the seat ends.
- SEAT-PARK: with `agent-dispatch`'s names as published, an outside seat that parks fails its run. Proved by a door;
  the sentences that need the mend are NOT PASSED above.
- An attacher who stops being an Owner is bound to nothing (the same check as detach's); no door of the base host
  ends an Owner's standing, so no door drives it.
- Whether the attached id is an AGENT and not a human: People's form, which no pack reads (SEATATTACH-N2); attach
  checks that the act's view shows a person of that id.

## Names other packs lean on
The job folder's `NAMES.md` (verbs, forms, the three entries of `dispatch.seat`, keys, words).

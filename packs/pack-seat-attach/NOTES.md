# pack-seat-attach: notes of the first build

- Lines of Rust: 746 code (src, tests apart), 633 tests (the mend run of the second reading: +72 code, +201 tests).
  Old lines it stands for: 958, all dropped (a host's wake delivery and the bridge's wake pump), read as cases.
- `test_change.py pack-seat-attach` on the shared builders' machine (load 30 to 110): 17 tests in 12.3 to 27.7 s,
  most of it build; the doors alone 2.1 s.
- Files opened outside the crate: about 38 (the guide, the pack brief, two names files, the plan's lines, the core's
  shared pages index, `pack-seat-endpoint` and `pack-call-volume` as examples, `proofs-host`, and core
  declarations: `core-pack-api` body and declaration, `core-rows` kinds, `core-decls` schedule, setting, checkin,
  grant, people, `core-gate` call's write scan, `core-secret` scan, `core-gate-bodies` machine).

## What it is, and who the harness is today
A person attaches a harness for an agent with `seatattach.attach`; the row stays on the machine where it was made
and goes with the agent's erase. The dispatcher's try for that agent is handed to the attachment through the port
`dispatch.seat` (`seatattach.seat.run`): a new try is carried and answered `Parked { after_ms: seatattach.lease_ms }`;
a later try of the same run answers the harness's end, or `Failed { word: seatattach.seat_gone }` once no ack or
result came within the lease, or once the seat was detached. The harness takes the try's wakes page by page from a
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
| 2 take before the deadline; ack marks; repeats change nothing | NOT PASSED: SEAT-PARK (the seat's half holds under the mended dispatcher). The ack's effect on the vault's wake rows (`dispatch.rows`): NOT PASSED, `agent-dispatch` has not landed; no wake row is marked and the declaration claims only the pack's own rows | the Owner; the agent's own key through its asks (its ack and result ask the Owner, who confirms) | `s2_for_the_owner_...`, `s2_for_the_agent_through_its_asks_...`, `s2_against_the_names_as_published_the_run_fails_at_its_first_hand_over` |
| 3 close, reopen, tick; this machine alone; cursor | NOT PASSED: SEAT-PARK (holds under the mended dispatcher) | the Owner | `s3_after_a_close_a_reopen_and_a_tick_...` |
| 4 harness gone: lease ends the try as seat gone; task stays; run unconfirmed, not taken again | NOT PASSED: SEAT-PARK for the seat's half (holds under the mended dispatcher, the lease renewed by acks and not by takes); the run's state is the dispatcher's (not landed) | the Owner | `s4_the_harness_goes_away_and_the_lease_ends_the_try_as_seat_gone`, `s4_an_ack_with_no_ids_renews_the_lease_and_a_take_renews_nothing` |
| 5 a Member who does not hold the agent; another agent's harness | PASSED for "does not hold": a member holds no attach; a member given attach by a Grant names a person its view does not show (`seatattach.no_such_agent`); a member's or another agent's take is refused `seatattach.not_attached`; another agent's ack, its ask answered by the Owner, is refused `seatattach.not_attached`; another place shows nothing. The positive "a Member who holds it attaches": NOT PASSED, SEATATTACH-N1 | a member, another agent, the Owner at another place, the agent | `s5_a_member_who_does_not_hold_the_agent_...` |
| 6 erase removes attachments; detaching ends the carried try | the erase (body off): PASSED. Detach ending the seat's try: NOT PASSED, SEAT-PARK (holds under the mended dispatcher). The end of a CARRIED CALL: NOT PASSED, G34 | the Owner; the agent detaches its own seat through its ask | `s6_erasing_the_agent_removes_its_attachments_with_the_body_switched_off`, `s6_detaching_ends_the_try_the_attachment_carries` |
| 7 losses | PART: no byte of a stream is stored in any row (a planted value and a stream that used a secret), the dispatcher is told each stream's mark (its last step runs under the mended dispatcher, SEAT-PARK), no verb spends or calls a port, the pack asks no power of another pack; "attached by someone who does not hold the agent is refused" as the connection's proof: NOT PASSED, SEAT-1 | the Owner | `s7_what_a_harness_returns_keeps_no_byte_in_the_packs_rows_and_the_pack_spends_and_deletes_nothing` |
The four every pack owes: `the_pack_is_installed_and_used_with_no_step_by_hand`, s3 (close, reopen, tick), s5 (a
second reader), s6 (an erase with the body off). Pure parts: four properties and three fixed tests in `src/tests.rs`,
among them `the_same_hand_over_twice_gives_one_carry_and_one_end`.

SEATATTACH-N2 bears on sentences 2 and 5 where they name "the agent": attach refuses an id the act's view shows no
person for (`seatattach.no_such_agent`), but cannot tell an agent from a human (`// NEED[SEATATTACH-N2]` in
`src/body.rs`). `agent-definitions`' published names give no read from a person id to its definition.

ASK-ON-SILENCE, proved: the agent's own ack and result (one-way writes) are held and ask the Owner at once (s2 for
the agent); another agent's ack on this agent's attachment asks too, and reaches the Owner at the ask's next rung, a
day on (s5); the agent's detach asks (s6). The Owner's check-in row for the class lets them go; no test writes one.

## Numbers this build chose
- `seatattach.lease_ms` = 300000 (`// CHOICE[SEATATTACH-lease]`). The old delivery gave no connection up by a wait:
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
  silence (his check-in row can let them go). Proved, see ASK-ON-SILENCE above.
- SEAT-PARK: with `agent-dispatch`'s names as published, an outside seat that parks fails its run. Proved by a door;
  the sentences that need the mend are NOT PASSED above.
- An attacher who stops being an Owner is bound to nothing (the same check as detach's); no door of the base host
  ends an Owner's standing, so no door drives it.
- Whether the attached id is an AGENT and not a human: People's form, which no pack reads (SEATATTACH-N2); attach
  checks that the act's view shows a person of that id.

## Names other packs lean on
The job folder's `NAMES.md` (verbs, forms, the three entries of `dispatch.seat`, keys, words).

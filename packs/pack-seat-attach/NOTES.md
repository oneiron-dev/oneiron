# pack-seat-attach: notes of the first build

- Lines of Rust: 674 code (src, tests apart), 432 tests. Old lines it stands for: 958, all dropped (a host's wake
  delivery and the bridge's wake pump), read as cases.
- `tools/crate_seconds.sh pack-seat-attach`, three runs on the shared builders' machine: check after a one-line edit
  0.75 / 0.39 / 0.26 s; tests 5.94 / 15.20 / 4.90 s (the 15.2 s under a load near 30). `test_change.py`: 12 tests in
  2.4 to 5.6 s.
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
| Sentence | State | Test |
| --- | --- | --- |
| 1 carried call, its receipt, a verb the agent lacks | NOT PASSED: G34, SEAT-1 | none |
| 2 take before the deadline; ack marks; repeats change nothing | PASSED as far as the seat goes: "before the deadline" is before the dispatcher's delivery hands the try (the stand-in's delivery); the marks are the seat's own (the wake rows are marked taken by the dispatcher at its delivery, per its names) | `s2_a_take_before_the_deliver_deadline_returns_nothing_an_ack_marks_the_wakes_and_a_repeat_changes_nothing` |
| 3 close, reopen, tick; this machine alone; cursor | PASSED | `s3_after_a_close_a_reopen_and_a_tick_the_attachment_is_there_on_this_machine_alone_and_the_harness_reads_on_from_its_cursor` |
| 4 harness gone: lease ends the try as seat gone; task stays; run unconfirmed, not taken again | PART: the seat's half PASSED; the run's state is the dispatcher's (not landed) | `s4_the_harness_goes_away_and_the_lease_ends_the_try_as_seat_gone` |
| 5 a Member who does not hold the agent; another agent's harness | PASSED for "does not hold" (a member holds no attach; a member's or another agent's take is refused `seatattach.not_attached`; another place shows nothing); the positive "a Member who holds it attaches" needs SEATATTACH-N1 | `s5_a_member_who_does_not_hold_the_agent_can_neither_attach_nor_take_and_another_agents_harness_takes_none` |
| 6 erase removes attachments; detaching ends the carried try | PASSED: the erase (body off) and the end of the seat's try; the end of a CARRIED CALL: NOT PASSED, G34 | `s6_erasing_the_agent_removes_its_attachments_with_the_body_switched_off`, `s6_detaching_ends_the_try_the_attachment_carries` |
| 7 losses | PART: the write-time scan refuses a planted value in a result, a stream that used a secret keeps no byte, no verb spends or calls a port, the pack asks no power of another pack; "attached by someone who does not hold the agent is refused" as the connection's proof: NOT PASSED, SEAT-1 | `s7_what_a_harness_returns_lands_under_the_write_time_scan_and_the_pack_spends_and_deletes_nothing` |
The four every pack owes: `the_pack_is_installed_and_used_with_no_step_by_hand`, s3 (close, reopen, tick), s5 (a
second reader), s6 (an erase with the body off). Pure parts: three properties in `src/tests.rs`.

## Old lines
| Old (relative to the old repository) | Lines | Here |
| --- | --- | --- |
| `crates/oneiron-server/src/wake_adapters/` (4 files) | 823 | dropped: the take with its cursor (`lease::page_from`), the ack by ids (`lease::mark`) |
| `crates/oneiron-server/src/commands/mcp_bridge/wake.rs` | 135 | dropped: the 256 pending wakes are the page key (CHOICE[DISP-8]) |

## What stays after an erase, and why
- The agent's erase takes its attachment row (its key hangs on the agent's person row).
- NOT YET: the row holds the ATTACHER's id (`by`), the carried wakes' cause keys and `caused_by` ids, and a result's
  streams until the dispatcher's next try takes them. The erase of the attacher, of a cause row or of a waker does
  not reach the row (one key can hang on one row only). A second run should move the streams out of the row (the
  dispatcher's `dispatch.exhaust`, when built) and drop the cause keys.

## Not done, with the reason
- Carried calls and their receipts, a verb the agent lacks refused although this pack's Grant names it (G34).
- Proof of a harness's connection, naming the agent at a machine (SEAT-1).
- "A Member who holds the agent attaches" (SEATATTACH-N1); today only an Owner attaches.
- The agent's or a member's ack and result are one-way writes: by the shipped table they ask the Owner each time on
  silence (his check-in row can let them go). Line for the lead.
- With the real dispatcher, an outside seat that parks fails its run (`dispatch.outside_seat_parked`, its CHANGED-5):
  a seat whose harness answers later needs a parked outside run to stay live. Line for the lead.
- `seatattach.lease_ms` has no old constant behind it (the old bridge held wakes until its connection closed).

## Names other packs lean on
The job folder's `NAMES.md` (verbs, forms, the three entries of `dispatch.seat`, keys, words).

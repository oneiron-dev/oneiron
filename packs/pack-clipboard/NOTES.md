# pack-clipboard: notes of the first build (PART)

Numbers (on the builders' machine, one measurement, shared machine): cargo check after a warm edit under 1 s; tests 0.3 s run
(build apart); lines of Rust: src 524 with the lib tests (tests/ 110). Old lines it stands for: intake.rs 206, retention.rs 120,
erase.rs 119, the verb-wire names 92 (the Mac watcher's 410 are the host's).

## The gate (brief section 6)
| sentence | state | test or need |
| 1 three clips newest first; a vault-wide agent finds none | NOT PASSED | G96 (first half built: newest first by the core's order, in test 3) |
| 2 a search naming no place returns no clip | NOT PASSED | G96 |
| 3 close, reopen, tick: three clips, clean-up ran once, removed nothing | NOT PASSED yet | test after_a_close_a_reopen_and_a_tick_... fails: it counts the job's receipts by verb (3 per run); count the pack's holder (guide 9.12) |
| 4 low disk on one of two machines | NOT PASSED | G159, G154 |
| 5 low disk on the only machine | NOT PASSED | G159 |
| 6 another member and the Owner's agent read no clip | NOT PASSED | G96 |
| 7 remove of a span removes those clips and their index entries | NOT PASSED yet | test fails: `gate.not_your_table`, a pack deletes a record only through the core's delete; the body must call it |
| 8 a private mark writes no clip; a member cannot empty private_marks | PASSED | a_capture_with_a_private_mark_writes_no_clip_and_a_member_who_is_not_the_owner_cannot_empty_clipboard_private_marks |

## Choices
- Order: list newest first and clean-up oldest first stand on the core's stamp (`row.stamp.when`, then the clip's id), never on the copying machine's time; that time is a shown field (`copied_at_ms`). A span of `remove` is on the shown time, as the person sees it.
- The age arm counts from the core's stamp (open for the lead: the time chapter is not ruled).
- The clean-up's keys sit at the vault alone: a job reads the values of its one act (guide part 3); the brief put them at the person.
- `clipboard.cleanup.size_bytes` and `age_days`: absent by default; the core refuses an absent value under `NotComparable`, so they are `LargerIsStricter` with absent at the strictest end (a larger cap deletes less; an unreadable row deletes nothing).
- The cadence key is `clipboard.cleanup.every` (a trigger value), not `every_s`: the value is not seconds.
- CHOICE[marks-in-input] built: the watcher sends the copy's marks; a private mark wins over the transient one (old classify_private_copy).

## Not done
- remove and cleanup through the core's delete (call the core's verb); the four owed tests; property tests of the selection and of the classification; the erase with the body off.

# pack-clipboard: notes of the first build

Three numbers (tools/crate_seconds.sh pack-clipboard, JOBS=4, median of 3 checks, on the builders' machine shared with
other builders; two measurements): check after a one-line edit 0.53 s and 0.71 s; tests (build and run) 3.36 s and 4.57 s;
lines of Rust 1,038 (code 650, tests 388).

## The gate (the brief, section 6)
| # | sentence | state | test, or the need |
|---|----------|-------|-------------------|
| 1 | three clips, newest first; an agent with a Grant over the whole vault finds none | NOT PASSED | G96 (the first half holds in sentence 3's test: newest first by the core's order, the machine's clock running backwards) |
| 2 | a search that names no place returns no clip; one that names the clipboard returns three | NOT PASSED | G96 |
| 3 | after a close, a reopen and a tick the three clips are there; the clean-up ran once and removed nothing | PASSED | after_a_close_a_reopen_and_a_tick_the_three_clips_are_there_and_the_clean_up_ran_once_and_removed_nothing |
| 4 | low disk on one of two machines: that machine holds no clip, the other three; receipt ends in dropped_here | NOT PASSED | G159, G154, CLIP-N3 |
| 5 | low disk on the only machine: the oldest deleted through the core's delete, "no other copy known"; a held clip stays | NOT PASSED | G159 (no free room is handed to a job), CLIP-N3 |
| 6 | another member, and the Owner's own agent, read no clip without that person's Grant | NOT PASSED | G96 (the member half holds in a_second_reader_who_must_not_see_does_not_see) |
| 7 | clipboard.remove of a span of time removes those clips and their entries in the words index | PASSED | clipboard_remove_of_a_span_of_time_removes_those_clips_and_their_entries_in_the_words_index |
| 8 | a capture with a private mark writes no clip; a member who is not the Owner cannot empty clipboard.private_marks | PASSED | a_capture_with_a_private_mark_writes_no_clip_and_a_member_who_is_not_the_owner_cannot_empty_clipboard_private_marks (the member holds setting.set, given by the Owner, and her set of a normal key of hers is asked, so the refusal setting.risky_needs_owner is the mark's) |

The four every pack owes: installed and used with no step by hand, and close, reopen and tick, are sentence 3's test; a
second reader: a_second_reader_who_must_not_see_does_not_see; an erase with the body switched off:
an_erase_reaches_every_row_of_a_clip_with_the_body_switched_off. One more promise of section 1:
the_size_switch_cleans_the_oldest_clips_through_the_job_after_the_owners_word.

## Old lines (OLD at fc850abbb26, crates/oneiron/src/clipboard/ unless named)
| piece | new | old it stands for |
|-------|-----|-------------------|
| capture, list, find, remove (src/body.rs) | 271 | intake.rs 206 + erase.rs 119 = 325 |
| the clean-up's selection (src/cleanup.rs) | 72 | retention.rs 120 |
| the declaration, names and forms (src/declaration.rs, lib.rs, forms.rs) | 307 | world.rs 164 + mod.rs 16 + tables.rs 10 + crates/oneiron-verb-wire/src/clipboard/ 92 = 282 |
| total | 650 | 727 (the Mac watcher's 410 are the Mac host's; read_selection.rs 137 and purpose.rs 26 are dropped) |

## Rules of the old files, and where they stand
- intake.rs: one ordinary copy is one clip; the same text twice is two clips (the record's origin is the act, CLIP-I5); newest first; a list `before` an exclusive position; zero asks for none; a clip whose value cannot be read is left out of a list. The position is now the core's (stamp, id), not the copying machine's time.
- retention.rs: oldest first from one snapshot; the age arm strict (older than, not equal); the larger of the size and disk deficits drives; the aged clips count toward it; zero is a real size or age, absent is off. A policy change in the middle cannot happen: the pass is one act with one set of Settings. Properties in src/tests.rs.
- erase.rs: one clip, a span `[from, before)` of the shown copy time, or all; a clip whose value cannot be read is removed by its id or by "all", not by a span. "Clipboard selection changed" (a version check before the delete) is not kept: the core's delete takes a key (CLIP-N2), and a record is never rewritten in place.
- The watcher's classification (apps/macos/src-tauri/src/root_rekey/private_copy/capture.rs): a private mark wins over the transient mark; transient alone is private when clipboard.transient_is_private is on. Property in src/tests.rs. The rest of the watcher (change count, a copy changed while read) is the Mac host's.

## Choices, each for the lead
- CHOICE[cleanup-class]: the clean-up's verb is reversible work, not delete_items as the brief says. Declared delete_items, the job was held at EVERY firing before it had selected anything, and sentence 3 could not hold. Its own act writes no clip; each clip it removes is the core's memory.delete inside it, judged and asked with the core's class (mail's fetch forgets a copy the same way). The Owner is asked once per clip (CLIP-N1 asks that the person's own switch be the approval).
- A delete held for a word is not waited on: waiting runs the act again on a view without the clips already deleted, its inner calls no longer match and the Gate refuses it (gate.call_id_reused). The held clip gets a row `<clip id>/asked` in clipboard.delete_asked (no content; erased and deleted with its clip; at the act's place) so no later call asks again. If the Owner declines, the row stays and the clean-up never asks for that clip again: say so to the Owner's surface.
- The clean-up's keys sit at the vault alone (the guide: a job reads the values of its one act); the brief put them at the person. A person's own value would be a promise the job does not keep. With G96 and G154 they may move to the person.
- clipboard.cleanup.size_bytes and age_days: absent by default; the core refuses an absent value under NotComparable, so they are LargerIsStricter with absent at the strictest end: a larger cap deletes less, an unreadable row deletes nothing.
- The cadence key is clipboard.cleanup.every (a trigger value; 60 s by default), not every_s: its value is not in seconds.
- The age arm counts from the core's stamp, not the copying machine's time (the time chapter is not ruled).
- Capture is refused clipboard.capture_off when clipboard.capture is off (the old watcher read nothing then).
- No ceiling on a copy's length: the brief names none and the owner's ruling adds no cap a brief does not name; the chief's rule 5 asks for one. For the lead.
- The stand-in: none; the pack has no port and no request leaves.

## What stays after an erase
Nothing of a clip: its record, its index entries, its lineage and archive mark, and its asked row go with it
(an_erase_reaches_every_row_of_a_clip_with_the_body_switched_off). A write's kept answer holds ids and counts only.

## Not done
- Sentences 1, 2, 4, 5, 6: the core lacks G96, G159, G154.
- The low-disk arm reads no free room (G159): with clipboard.cleanup.low_disk on it selects nothing; dropped_here stays empty; clipboard.cleanup.delete_at_once is declared and read by no code yet (it decides between dropping this machine's copy and deleting, which needs G159).
- clipboard.watch.poll_ms is the Mac host's to read.
- The brief's receipt words captured, removed, dropped_here, cleaned are not declared: no answer can name a receipt's word (CLIP-N3), and a word no code ends in is not declared.

## Names other packs lean on
clipboard.find (read; FindArgs { words, limit } -> Vec<ClipFound { clip: ClipSeen, score }>), drawn by recall-ranking.
The kind clipboard.clip (a record of Memory's). Full list: the job folder's NAMES.md.

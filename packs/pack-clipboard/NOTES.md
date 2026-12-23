# pack-clipboard: notes after the second mend run

Three numbers (tools/crate_seconds.sh pack-clipboard, JOBS=4, median of 3 checks, on the builders' machine shared with
other builders): check after a one-line edit 0.51 s; tests (build and run) 3.50 s; lines of Rust 1,572
(code 738, tests 834). The first mend run's numbers were 0.30 s, 2.99 s and 1,439 lines (code 709); the first
build's 0.53 s and 0.71 s, 3.36 s and 4.57 s, 1,038 lines. THE CODE IS NOW 11 LINES OVER the old code it stands for
(738 against 727): the second mend run added 29 (the refused clips of a remove, the caller's own asked row, the copy
time in the clean-up); the excess sits in the declaration, names and forms (327 against 282).

## The gate (the brief, section 6)
| # | sentence | state | test, or the need |
|---|----------|-------|-------------------|
| 1 | three clips, newest first; an agent with a Grant over the whole vault finds none | PASSED for the Owner's own clips; for a member's own clips NOT PASSED, CLIP-N4 | three_clips_are_listed_newest_first_and_an_agent_with_a_grant_over_the_whole_vault_finds_none (a holder given the core's read and the pack's list and find at the whole vault stands for the agent: the set-up lets in no person of the agent kind; the copying machine's clock runs backwards) |
| 2 | a search that names no place returns no clip; one that names the clipboard returns three | NOT PASSED | G96 (the half that holds today: clipboard_find_at_the_clipboards_place_finds_the_clips_whose_words_match_by_score_then_newest) |
| 3 | after a close, a reopen and a tick the three clips are there; the clean-up ran once and removed nothing | PASSED (the lead's ruling of 2 Dec: the words are proved through the Gate with the default keys) | after_a_close_a_reopen_and_a_tick_the_three_clips_are_there_and_the_clean_up_ran_once_and_removed_nothing. The job is given no sealed clip until CLIP-N4, the Owner's included (pinned: today_the_clean_ups_own_firing_is_given_no_sealed_clip_and_asks_about_none) |
| 4 | low disk on one of two machines: that machine holds no clip, the other three; receipt ends in dropped_here | NOT PASSED | G159, G154, CLIP-N3 |
| 5 | low disk on the only machine: the oldest deleted through the core's delete, "no other copy known"; a held clip stays | NOT PASSED | G159 (no free room is handed to a job), CLIP-N3 |
| 6 | another member, and the Owner's own agent, read no clip without that person's Grant | PASSED for the Owner's own clips; for a member's own clips NOT PASSED, CLIP-N4 | the agent's half: the_owners_own_agent_with_a_grant_over_the_whole_vault_reads_no_clip (a Grant over the whole vault, no clip by its kind, by its key or by the pack's list). The member's half: a_clip_is_sealed_from_a_member_who_reads_the_clips_place_through_the_cores_read_and_search_and_the_packs (a member AT the clips' place with the core's read reads none) |
| 7 | clipboard.remove of a span of time removes those clips and their entries in the words index | PASSED for the Owner's own clips; NOT PASSED for a member's own (CLIP-N4) | clipboard_remove_of_a_span_of_time_removes_those_clips_and_their_entries_in_the_words_index (the Owner's call) |
| 8 | a capture with a private mark writes no clip; a member who is not the Owner cannot empty clipboard.private_marks | PASSED | a_capture_with_a_private_mark_writes_no_clip_and_a_member_who_is_not_the_owner_cannot_empty_clipboard_private_marks (the member holds setting.set, given by the Owner, and her set of a normal key of hers is asked, so the refusal setting.risky_needs_owner is the mark's) |

The four every pack owes: installed and used with no step by hand, and close, reopen and tick, are sentence 3's test; a
second reader: a_second_reader_who_must_not_see_does_not_see and the sealed test of sentence 6; an erase with the body
switched off: an_erase_reaches_every_row_of_a_clip_with_the_body_switched_off.

## A clip is sealed (the brief's ruling (e)): what holds today, exactly
A clip is stamped `level::SEALED`: "above every band a Grant, a seat, a room or a given scope clears"; the Owner opens
it. The lead ruled (2 Dec): the level stays, it fails closed, and the pack builds no second way to a clip.
- FOR THE OWNER'S OWN CLIPS: capture, list, find, remove (sentence 7), the private mark (sentence 8) and the size
  switch at the Owner's own call of `clipboard.cleanup` hold and are proved through the Gate
  (the_size_switch_cleans_the_oldest_clips_through_the_cores_delete_when_the_owner_calls_the_clean_up).
- FOR A MEMBER WHO IS NOT THE OWNER: her capture is done; list, find and remove of her OWN clips are NOT PASSED with
  CLIP-N4 (she is given none; the Owner reads her clip). One test pins what the core answers today, to fail the day
  the core changes: today_a_member_who_is_not_the_owner_captures_a_clip_and_lists_finds_and_removes_none_of_her_own.
- THE JOB, FOR EVERYONE'S CLIPS, THE OWNER'S INCLUDED: the clean-up's own firing runs under the pack's Grant, and no
  Grant reads a sealed row. It runs, selects from no clip and cleans nothing (CLIP-N4). So a vault with one person
  does NOT work whole: its clean-up by the switches runs only when the Owner calls the verb. Pinned:
  today_the_clean_ups_own_firing_is_given_no_sealed_clip_and_asks_about_none. The first build's test of the job
  (the size switch through the job after the Owner's word) passed only because clips were stamped below the floor of
  an unstamped row; when the core has CLIP-N4 it comes back in place of the pinned test.

## The class of the clean-up, and what the job does itself
`clipboard.cleanup` is declared reversible work on one condition: the verb's own batch removes nothing, and every
removal is an inner call of the core's `memory.delete`, judged by the Gate under the delete's own class.
What the job does itself: it reads the clips, selects by the switches, and writes one content-free `asked` row per
clip whose delete is held. What it leaves to an ask: every delete. When the core lets a person's own Setting approve
these deletes, the approval is the core's rule, and this verb's class is judged again; if the job ever deletes in its
own batch its class is delete_items. Proved on the bench (a real vault cannot show a held delete while CLIP-N4 is
open): a_firing_whose_inner_delete_is_held_removes_nothing_and_asks_about_each_clip_once.

## Old lines (OLD at fc850abbb26, crates/oneiron/src/clipboard/ unless named)
| piece | new | old it stands for |
|-------|-----|-------------------|
| capture, list, find, remove, the clean-up's calls (src/body.rs) | 335 | intake.rs 206 + erase.rs 119 = 325 |
| the clean-up's selection (src/cleanup.rs) | 76 | retention.rs 120 |
| the declaration, names and forms (src/declaration.rs, lib.rs, forms.rs) | 327 | world.rs 164 + mod.rs 16 + tables.rs 10 + crates/oneiron-verb-wire/src/clipboard/ 92 = 282 |
| total | 738 | 727 (the Mac watcher's 410 are the Mac host's; read_selection.rs 137 and purpose.rs 26 are dropped) |

## Rules of the old files, and where they stand
- intake.rs: one ordinary copy is one clip; the same text twice is two clips (the record's origin is the act, CLIP-I5); newest first; a list `before` an exclusive position; zero asks for none; a clip whose value or copy time cannot be read is left out of a list AND of the clean-up (intake.rs:122-131 and 193-196 kept it out of the rows retention.rs:67 selects from; test the_clean_up_leaves_out_a_clip_whose_value_does_not_read_and_reads_a_negative_number_as_absent).
- retention.rs: oldest first from one snapshot; the age arm strict (older than, not equal); the larger of the size and disk deficits drives; the aged clips count toward it; zero is a real size or age, absent is off, and a negative number reads as absent (the old fields could not be negative). Properties in src/tests.rs.
- NOT KEPT, retention.rs:54-55 with erase.rs:85-92 (the policy is checked again before EVERY delete; "Clipboard cleanup policy changed" cancels the rest): one firing reads one set of Settings and asks about one clip, but a delete that is HELD lands by itself after the Owner's word, whatever the keys say by then (the cap lifted, the age raised). The body cannot withdraw a held inner act: CLIP-N6.
- erase.rs: one clip, a span `[from, before)` of the shown copy time, or all; a clip whose value cannot be read is removed by its id or by "all", not by a span. "Clipboard selection changed" (a version check before the delete) is not kept: the core's delete takes a key (CLIP-N2), and a record is never rewritten in place.
- The watcher's classification (apps/macos/src-tauri/src/root_rekey/private_copy/capture.rs): a private mark wins over the transient mark; transient alone is private when clipboard.transient_is_private is on. Property in src/tests.rs. The rest of the watcher (change count, a copy changed while read) is the Mac host's.

## The order of clips
"Newest first" and "oldest first" are by `row.stamp.when`, then the clip's id: the recording clock of the machine the
capture was applied on. On one machine that is the order of the writes. Across machines a fast clock keeps its clips
on top and a slow one is cleaned first, which the brief forbids ("never a machine's clock"). The pack builds no order
of its own: CLIP-N5 asks the core for a row's position from the log's order.

## Choices, each for the lead
- A held delete is not waited on: waiting runs the act again on a view without the clips already deleted, its inner calls no longer match and the Gate refuses it (gate.call_id_reused). The held clip gets a row `<clip id>/asked` in clipboard.delete_asked: no content, written from its clip by Memory's put_table_row at the clip's place, read by the readers of its clip (`ReaderRule::ReadersOfSources`), erased and deleted with its clip. THE JOB asks once per clip: a clip with an asked row is in the total, is selected by no arm again, covers no part of the size target and stops no clip behind it (after_a_decline_the_next_firing_asks_about_the_next_oldest_clip). The body cannot tell a declined ask from a waiting one (CLIP-N7), and the lead ruled both alike; so WHILE AN ASK WAITS each firing asks about the next oldest clip too, one clip more than the cap needs at each firing, and if the Owner says yes to all of them more goes than the cap asks. `clipboard.remove` is never stopped by ANOTHER caller's asked row (the job's): it calls that clip's delete. The caller's OWN asked row (`stamp.who` is the caller) is read to ask no second time: the clip is answered in `Removed.waiting` with no new call (a_second_remove_of_a_clip_that_waits_answers_it_as_waiting_without_a_second_ask); after a decline that caller's remove of that clip still answers waiting (CLIP-N7 again). A delete the core refuses ends nothing: the clip is answered in `Removed.refused` and the rest goes on; only a call whose every delete is refused ends in the first refusal (a_remove_that_meets_a_refused_delete_answers_the_clips_removed_waiting_and_refused). The job follows the same rule, and its form `Cleaned` names no refused clip.
- The asked row's lineage (Memory's side row of a plain row) is new in this run. That it goes with its clip at a delete and an erase is NOT proved in a real vault: no asked row can be made there while CLIP-N4 is open.
- The clean-up's keys sit at the vault alone (the guide: a job reads the values of its one act); the brief put them at the person. With G96 and G154 they may move to the person.
- clipboard.capture is offered at the vault and the person; the brief says person and MACHINE. The `Machine` level is missing: a body is handed no machine's value for a person's call, so a person cannot switch capture off on one machine only. It is added when a body can read a machine's value.
- clipboard.cleanup.delete_at_once (RISKY in the brief) is NOT declared: no code can read it before G159 (it decides between dropping this machine's copy and deleting). It waits for G159 with the low-disk arm; the pack's risky keys are two until then.
- clipboard.cleanup.size_bytes and age_days: absent by default; the core refuses an absent value under NotComparable, so they are LargerIsStricter with absent at the strictest end: a larger cap deletes less, an unreadable row deletes nothing.
- The cadence key is clipboard.cleanup.every (a trigger value; 60 s by default), not every_s: its value is not in seconds.
- The age arm counts from the row's stamp, not the copying machine's time (the time chapter is not ruled).
- Capture is refused clipboard.capture_off when clipboard.capture is off (the old watcher read nothing then).
- Ceilings (the chief's rule of 2 Dec): a capture takes at most MARKS_CEILING = 1,024 type marks, more is refused clipboard.too_many_marks (a_capture_with_more_marks_than_the_ceiling_is_refused_and_names_the_ceiling). A copy's length has no cap: the old code had none. `clipboard.remove` takes no list of ids (one id, a span or all): its loop runs over the clips the store holds at the place, not over a count the caller chose, and gets no cap.
- A clip is recorded `Source::Observed` (witnessed behaviour), not as a model's text. TRIAL[notes-13], as in the notes pack: the writer's class is still `WriterClass::Agent`, because the context does not say whether the person is a human or an agent.
- The stand-in: none; the pack has no port and no request leaves.

## What stays after an erase
Nothing of a clip: its record, its index entries, its lineage and archive mark go with it
(an_erase_reaches_every_row_of_a_clip_with_the_body_switched_off). A write's kept answer holds ids and counts only;
an asked row holds the id of a held act and no word of the clip.

## Not done
- Sentences 2, 4 and 5: the core lacks G96, G159, G154, CLIP-N3. Sentences 1, 6 and 7 for a member's own clips: CLIP-N4.
- The low-disk arm reads no free room (G159): with clipboard.cleanup.low_disk on it selects nothing and dropped_here stays empty.
- clipboard.watch.poll_ms is the Mac host's to read.
- The brief's receipt words captured, removed, dropped_here, cleaned are not declared: no answer can name a receipt's word (CLIP-N3), and a word no code ends in is not declared.

## Names other packs lean on
clipboard.find (read; FindArgs { words, limit } -> Vec<ClipFound { clip: ClipSeen, score }>), drawn by recall-ranking.
clipboard.remove answers Removed { removed, waiting, refused } since the second mend run. The kind clipboard.clip (a record of Memory's,
sealed). Full list: the job folder's NAMES.md.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: A copy carrying a private or transient mark writes no clip. Guard: `tests/clipboard/main.rs::gate::a_capture_with_a_private_mark_writes_no_clip`. Break: in `src/body.rs`, `capture`, `if is_private(&args.marks, &private_marks, self.flag(cx, &keys::TRANSIENT_IS_PRIVATE)) {` becomes `if false && is_private(&args.marks, &private_marks, self.flag(cx, &keys::TRANSIENT_IS_PRIVATE)) {`.

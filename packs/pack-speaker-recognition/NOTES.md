# pack-speaker-recognition: notes of the first build

Check after a one-line edit: 0.51 to 1.23 s. Tests: 3.2 to 5.3 s (24 tests: 12 of the pure parts, 12 through the base
host). Lines of Rust: 1,897, of which 500 are tests (1,397 of code). Measured with `tools/crate_seconds.sh`, four runs
of three checks each, on the builders' machine while other builds ran (load 35 to 57).

## The gate (the brief's section 6), sentence by sentence

| # | Sentence | Result | Test, or the need that blocks it |
| --- | --- | --- | --- |
| 1 | An enrolment with no own-data Grant of the subject is refused by the Gate and the body is not called; with it, generation 1, then 2 replacing the print whole | NOT PASSED | G116: the Gate is not told whose data an act is about. The second half holds: `enrolling_again_replaces_the_print_whole_with_generation_2` |
| 2 | Match names at or above `speaker.match.known`, unknown below; no score in the answer or a roster; two unknown voices at or above `speaker.cluster.link` are one unknown speaker | PASSED | `after_enrolment_match_names_the_subject_at_or_above_known_and_unknown_below_no_score_is_in_the_answer_or_a_roster_and_two_unknown_voices_at_or_above_link_are_one_unknown_speaker` |
| 3 | After the subject's `grant.take_back` the next match answers unknown; after a tick of `speaker.expire` no row of the print is left; nothing refuses the subject's own way out | NOT PASSED | G116 (no own-data Grant to take back or to read), G10 (the job's firing asks). Doors that hold: `a_members_own_forget_of_their_own_print_is_not_held_once_the_owner_said_yes_to_their_enrolment` |
| 4 | A member's `speaker.forget` naming another subject is refused; an Owner's passes; an agent's logged one leaves a notice to the member | NOT PASSED | G82. Today every person's forget naming another subject is refused (`speaker.subject_not_caller`), the Owner's too |
| 5 | After a close, a reopen and a tick, a print whose keeping time ran out while closed is deleted once; a second run finds nothing | NOT PASSED | G10: the job's verb deletes for good, so it is one way and its firing asks the Owner each time (seen: `checkin.rung_wait`, an ask opened). Door: `the_owners_expire_by_hand_deletes_once_a_print_whose_keeping_time_ran_out_while_the_vault_was_closed` |
| 6 | A member who may not read the subject gets no row of `speaker.print`; a share to another vault holds none; the owner's export holds it | NOT PASSED | G95 (who reads a print: `SubjectAndOwner` is refused at the install), G107 (in no share to another vault). Door: `a_member_in_another_place_is_told_no_print_and_a_persons_own_forget_deletes_the_print_and_its_samples` |
| 7 | Erase the person: the print and its samples are gone, and no roster names that person by a print | NOT PASSED | G85 (nothing erases a print with its person). Door: `with_the_pack_switched_off_the_owners_erase_of_a_print_leaves_no_row_holding_its_samples` |
| 8 | `speaker.enroll.needs_yes` is changed by the Owner only and stands in the list of changes; a caller is matched and never enrolled (the ruling of 1 Dec) | PASSED | `speaker_enroll_needs_yes_is_changed_by_the_owner_only_and_a_caller_is_matched_and_never_enrolled` |
| 9 | No verb names a route out, money or a secret; a wrong match changes no Grant and lets nobody in | PASSED | `no_verb_of_the_pack_names_a_route_out_money_or_a_secret_and_a_wrong_match_changes_no_grant_and_lets_nobody_in` |

The four every pack owes: installed and used with no step by hand (every test); close, reopen and tick: the expiry
routine after a close, by the Owner's hand (the tick is G10); a second reader: a member in another place is told no
print, a member without the power is refused `grant.missing_power`, but a member at the same place with `speaker.match`
is told the Owner's subject id (G95: a plain table with no reader rule is given whole to the pack's body); an erase:
with the pack switched off, the Owner's erase of a print row leaves no stored row holding its sample's id. A print
that names a place another than the act's is not replaced from there (`a_print_that_sits_at_another_place_is_not_replaced_from_this_one`).

## The old lines each piece stands for

| Piece (brief section 3) | Mark | Old lines | New file, lines | State |
| --- | --- | --- | --- | --- |
| Enrolment and what it is bound to | PORT | `vault.rs` enrolment part (about 150 of 1,406), `enrollment_law.rs` 193, `recognition.rs` 233, `metadata.rs` 71 | `print.rs` 200, `body.rs` enrol 25 | DONE |
| Matching | PORT | `math_keys.rs` 137, `types.rs` 385, `storage_admission.rs` 358 to 589 (232), `speaker_match.rs` 92 | `matching.rs` 225 | DONE |
| The roster of a session | PORT | `voice_roster.rs` 80, `speaker_handoff.rs` 86, `vault.rs` roster part (about 100) | `roster.rs` 125, `body.rs` put 25 | DONE, the handoff itself is People's |
| Leaving with the subject, and expiry | PORT | `lifetime.rs` 62, `vault.rs` pruning (about 60) | `print.rs` 15, `body.rs` expire 20 | PART: the leaving is G85 |
| Joining unknown voices in tiles | COPY | `match_work.rs` 107 | `match_work.rs` 108 | DONE (imports changed) |
| Declaration and forms | REWRITE | `mod.rs` 99, `tables.rs` 23, `codec_records.rs` 444 | `lib.rs` 105, `declaration.rs` 105, `forms.rs` 230 | DONE |
| Forget, and a member's logged word | REWRITE | `vault.rs` 700 to 1080 (380) | `body.rs` forget 15 | PART: another subject is G82; the notice to a member is not built |
| An attendee's first entry, "who is this?" | REWRITE | `attendee_entry.rs` 288, `attendee_late_ask.rs` 179 | `roster.rs` entries 15 | PART: the first entry is a field of the roster row; the question is `voice`'s ask |
| The index of speakers' entries by container | DROP | `speaker_entry_index.rs` 167 | `body.rs` `speaker.roster.entered` 20 | DONE: a read verb answered from the roster rows, cut to the call's place |

About 4,500 old lines stand behind 1,397 new ones.

## Choices and readings (`id | kind | weight | one line`)

spkr-1 | CONTRADICTION | medium | The brief declares `speaker.enroll.who` (default the Owner only) and gives a member `speaker.enroll`; a body cannot tell the Owner (SPKR-N1). Built: the key is not declared and `speaker.enroll` is not in the member's preset, so enrolling is the Owner's power until he gives it by a Grant.
spkr-2 | SILENT | medium | `speaker.enroll.needs_yes`: on, a person enrols their own voice only (another subject is refused `speaker.no_yes`, naming the key); off (the Owner's switch), a print of another subject is enrolled. The key's sentence passes; the yes itself is G116.
spkr-3 | DOCS-DIFFER | medium | `speaker.print.keep_after_end` counts from the end of the relationship the print is kept for. No verb or heard kind tells the pack that end (the old `end_voice_relationship` had a caller's argument); built: `relationship_ends` in the enrolment's input, kept from the print it replaces. At the vault only: the job reads it (the guide: a key the job reads sits at the vault). Absent by default (`KeyDecl::absent`): no clock drops a print.
spkr-4 | TABLE-GAP | medium | `speaker.print.machines` is not declared: no code could apply it before G107. The brief's wish to leave a Hosted machine out waits for G107 too.
spkr-5 | SILENT | medium | A member's enrolment of their own voice is held for the Owner (seen in a test); their forget goes with no ask. With G116 the first should be the person's own data and go with no ask.
spkr-6 | ORDER | light | The chief's rule 5 (bound what you take in) against old fix 10216 (no segment count refuses a match): built with ceilings far above a day of speech (100,000 segments, dimension 8,192, 1,024 samples, 1,024 invitees, 128 bytes per id); the joining still runs in tiles of 256.
spkr-7 | SILENT | medium | Old fix 10215 (a print sits in the world its sources sit in) reads now: the print sits at the enrolment's place, and a match reads only prints inside the call's place. The old check that the contact and the relationship are rows of their kinds is not carried: the pack cannot read People's rows.
spkr-8 | DOCS-DIFFER | light | `speaker.enroll`'s undo `ByVerb speaker.forget` undoes a first enrolment; it does not bring back the print a second enrolment replaced. Kept as the brief declares it; one line for the lead.
spkr-9 | SILENT | light | A roster's put checks every segment told by a print again (the subject's print at that generation, space and purpose, inside its keeping time): a heard one that no longer holds refuses the put `speaker.print_changed`, a carried one leaves the roster. A segment told by an invitation is the caller's word, kept as data.
spkr-10 | SILENT | light | The old owner's departure act for one speaker (fix 1522) is a put over the whole recording without that speaker; no verb of its own.
spkr-11 | SILENT | light | Labels: a matched speaker is labelled by the subject's id, an invitee by theirs, an unknown one `unknown speaker N` (old: `anonymous speaker N`, cluster `residual.N`; now `unknown.N`).
spkr-13 | CROSS-NOTION | medium | `speaker.forget` and `speaker.expire` DELETE a print; on a vault with two machines a deleted row comes back from the other machine at the next exchange (only an erase travels: the rules page). Sentence 3's "no row of the print is left" holds on one machine only until the core carries a delete.
spkr-12 | SILENT | light | Ruling (e) of the brief (a roster made from a transcript the engine could not read is sealed) is not built: the roster names no source row yet.

## What stays after an erase, and why

The Owner's erase of a print row takes the row and every byte of its samples (tested by a scan of every stored row for
the sample's id). The print is keyed `<subject id>/print` and the roster `<session id>/roster`, so a kind that names
them in its `erased_with` takes them with the person or the session once G85 lets an erase of a person reach them. A
roster names a subject by id only, never a vector or a score.

## NOT done

- The notice to a member whose logged word an agent forgot (sentence 4): G82 first.
- Taking the subject's own-data Grant back from `speaker.forget`: G116 (no such Grant is judged yet).
- The key `speaker.enroll.who` of the brief (whose print may be enrolled; default the Owner only): not declared while
  no code reads it; a body cannot tell the Owner (SPKR-N1). No sentence of the gate names it; it would carry
  CHOICE[SPKR-4] beside sentence 1 ("a person for their own voice, or an Owner for a contact"). Until then the Gate
  holds it: `speaker.enroll` is the Owner's power until he gives it.
- The expiry job's firing with no ask: G10. The body is built; the job is declared.

## The names others lean on

`voice`, `source-import` and `phone-line` call `speaker.match` (a read; `MatchArgs` in, `Matched` out, no score) and
`speaker.roster.put` (`RosterPutArgs` in, `RosterPut` out); `voice` and `tasks` call `speaker.roster.entered` (a read;
`EnteredArgs { container, session, speaker_key }` in, `Entered { entries }` out, each entry with the roster's revision
it entered under). The forms are in `src/forms.rs`, postcard-encoded, field
order as written; the lead's copy is the builder's `NAMES.md`. A session's row that should take its roster with it names
`speaker.roster` in its kind's `erased_with` and hands its own stored id as `session`.

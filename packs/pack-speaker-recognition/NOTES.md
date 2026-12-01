# pack-speaker-recognition: notes after the mend run of the second reading

Check after a one-line edit: 0.43 to 0.56 s (three runs). Tests, built and run after a one-line edit: 3.0 s (30 tests: 16 of the pure parts, 14 through the base
host). Lines of Rust: 2,255, of which 716 are tests (1,539 of code; the first build had 1,401 of code and 512 of tests).
Measured on the builders' machine while other builds ran (load 49).

## The gate (the brief's section 6), sentence by sentence

A forget and an expiry DELETE a print. On a vault with two machines a row a body deleted comes back from the other
machine at the next exchange (only an erase travels; the core's delete that travels is being built). So every
sentence that ends in "the print is gone" (3, 5, the forget of 4 and of 6) is proved here on ONE machine and is NOT
PASSED on a vault with two machines until the core's delete travels. The pack builds nothing around it.

| # | Sentence | Result | Test, or the need that blocks it |
| --- | --- | --- | --- |
| 1 | An enrolment with no own-data Grant of the subject is refused by the Gate and the body is not called; with it, generation 1, then 2 replacing the print whole | NOT PASSED | G116: the Gate is not told whose data an act is about. The second half holds, read as "one generation, then another": a generation is the id of the enrolling act, never a count (`enrolling_again_replaces_the_print_whole_under_another_generation`) |
| 2 | Match names at or above `speaker.match.known`, unknown below; no score in the answer or a roster; two unknown voices at or above `speaker.cluster.link` are one unknown speaker | PASSED | `after_enrolment_match_names_the_subject_at_or_above_known_and_unknown_below_no_score_is_in_the_answer_or_a_roster_and_two_unknown_voices_at_or_above_link_are_one_unknown_speaker` (the threshold also at a value the Owner set: 0.700 turns the voice at 0.697 unknown) |
| 3 | After the subject's `grant.take_back` the next match answers unknown; after a tick of `speaker.expire` no row of the print is left; nothing refuses the subject's own way out | NOT PASSED | G116 (no own-data Grant to take back or to read). The tick's half is sentence 5's test: one machine. Door, one machine: `a_members_own_forget_of_their_own_print_is_not_held_once_the_owner_said_yes_to_their_enrolment` |
| 4 | A member's `speaker.forget` naming another subject is refused; an Owner's passes; an agent's logged one leaves a notice to the member | PART | By two verbs until G82 gives one: a member's is refused and the Owner's `speaker.forget.other` deletes the print, on one machine (`a_members_forget_naming_another_subject_is_refused_and_the_owners_forget_of_another_subjects_print_passes`). The agent's logged notice: NOT PASSED, G82. Two machines: NOT PASSED until the core's delete travels |
| 5 | After a close, a reopen and a tick, a print whose keeping time ran out while closed is deleted once; a second run finds nothing | PASSED with the Owner's row, on one machine | `after_a_close_a_reopen_and_a_tick_a_print_whose_keeping_time_ran_out_while_closed_is_deleted_once_and_a_second_run_finds_nothing`: the Owner writes "reversible work never asks" with the core's own verb, then install, close, reopen, tick. Without that row the job's firing is held for an ask and no receipt of it is applied (G10; seen by running the test without the row). Two machines: NOT PASSED until the core's delete travels |
| 6 | A member who may not read the subject gets no row of `speaker.print`; a share to another vault holds none; the owner's export holds it | NOT PASSED | G95 (who reads a print: `SubjectAndOwner` is refused at the install), G107 (in no share to another vault). Door, one machine: `a_member_in_another_place_is_told_no_print_and_a_persons_own_forget_deletes_the_print_and_its_samples` |
| 7 | Erase the person: the print and its samples are gone, and no roster names that person by a print | NOT PASSED | G85 (nothing erases a print with its person). Door (an erase, which travels): `with_the_pack_switched_off_the_owners_erase_of_a_print_leaves_no_row_holding_its_samples`. Also under G85: a match no longer checks that a candidate's subject stands undeleted (old `recognition.rs`), because the pack cannot read People's rows; until an erase of the person takes the print, a match still names an erased person by their print |
| 8 | `speaker.enroll.needs_yes` is changed by the Owner only and stands in the list of changes; a caller is matched and never enrolled (the ruling of 1 Dec) | PASSED | `speaker_enroll_needs_yes_is_changed_by_the_owner_only_and_a_caller_is_matched_and_never_enrolled` |
| 9 | No verb names a route out, money or a secret; a wrong match changes no Grant and lets nobody in | PASSED | `no_verb_of_the_pack_names_a_route_out_money_or_a_secret_and_a_wrong_match_changes_no_grant_and_lets_nobody_in` |

The four every pack owes: installed and used with no step by hand (every test); close, reopen and tick: sentence 5's
test, with the Owner's mode row; a second reader: a member in another place is told no print, a member without the
power is refused `grant.missing_power` (`speaker.enroll`, `speaker.forget.other`, `speaker.relationship.end`), but a
member at the same place with `speaker.match` is told the Owner's subject id (G95: a plain table with no reader rule
is given whole to the pack's body); an erase: with the pack switched off, the Owner's erase of a print row leaves no
stored row holding its sample's id. A print or a roster that sits at another place than the act's is neither replaced
nor deleted from there (`a_print_that_sits_at_another_place_is_not_replaced_from_this_one`).

## The old lines each piece stands for

| Piece (brief section 3) | Mark | Old lines | New file, lines | State |
| --- | --- | --- | --- | --- |
| Enrolment and what it is bound to | PORT | `vault.rs` enrolment part (about 150 of 1,406), `enrollment_law.rs` 193, `recognition.rs` 233, `metadata.rs` 71 | `print.rs` 242, `body.rs` enrol 25 | DONE: the two refusals of `storage_admission.rs` (a person's own print from a diarized segment; a diarized sample whose source is not its recording) are back |
| Matching | PORT | `math_keys.rs` 137, `types.rs` 385, `storage_admission.rs` 358 to 589 (232), `speaker_match.rs` 92 | `matching.rs` 225 | DONE |
| The roster of a session | PORT | `voice_roster.rs` 80, `speaker_handoff.rs` 86, `vault.rs` roster part (about 100) | `roster.rs` 111, `body.rs` put 25 | DONE: the put tells the heard vectors itself in the act that keeps the roster, and takes one speaker out (`depart`, old fix 1522). The handoff itself is People's |
| Leaving with the subject, and expiry | PORT | `lifetime.rs` 62, `vault.rs` pruning (about 60) | `print.rs` 15, `body.rs` expire 20 and `speaker.relationship.end` 20 | PART: the leaving is G85 |
| Joining unknown voices in tiles | COPY | `match_work.rs` 107 | `match_work.rs` 108 | DONE (imports changed) |
| Declaration and forms | REWRITE | `mod.rs` 99, `tables.rs` 23, `codec_records.rs` 444 | `lib.rs` 114, `declaration.rs` 115, `forms.rs` 303 | DONE |
| Forget, and a member's logged word | REWRITE | `vault.rs` 700 to 1080 (380) | `body.rs` forget 25 | PART: another subject's print by a second verb, `speaker.forget.other`, until G82; the notice to a member is not built |
| An attendee's first entry, "who is this?" | REWRITE | `attendee_entry.rs` 288, `attendee_late_ask.rs` 179 | `roster.rs` entries 15 | PART: the first entry is a field of the roster row; the question is `voice`'s ask |
| The index of speakers' entries by container | DROP | `speaker_entry_index.rs` 167 | `body.rs` `speaker.roster.entered` 20 | DONE: a read verb answered from the roster rows, cut to the call's place |

About 4,500 old lines stand behind 1,539 new ones.

## Choices and readings (`id | kind | weight | one line`)

spkr-1 | CONTRADICTION | medium | The brief declares `speaker.enroll.who` (default the Owner only) and gives a member `speaker.enroll`; a body cannot tell the Owner (SPKR-N1). Built: the key is not declared and `speaker.enroll` is not in the member's preset, so enrolling is the Owner's power until he gives it by a Grant.
spkr-2 | SILENT | medium | `speaker.enroll.needs_yes`: on, a person enrols their own voice only (another subject is refused `speaker.no_yes`, naming the key); off (the Owner's switch), a print of another subject is enrolled. The key's sentence passes; the yes itself is G116.
spkr-3 | DOCS-DIFFER | medium | `speaker.print.keep_after_end` counts from the end of the relationship the print is kept for. An enrolment names that relationship (`relationship`), and the write verb `speaker.relationship.end` sets the end on the standing print, for that relationship and no other (old `end_voice_relationship`), or clears it; no new enrolment is needed. `// CHOICE[SPKR-end-at]`: the end is the moment of the act, never a date of the caller's, and an end that stands is not moved by a second call. The verb is in no role preset. The key is read at the vault only by the job (the guide: a key the job reads sits at the vault). Absent by default: no clock drops a print.
spkr-4 | TABLE-GAP | medium | `speaker.print.machines` is not declared: no code could apply it before G107. The brief's wish to leave a Hosted machine out waits for G107 too.
spkr-5 | SILENT | medium | A member's enrolment of their own voice is held for the Owner (seen in a test); their forget goes with no ask. With G116 the first should be the person's own data and go with no ask.
spkr-6 | ORDER | light | The chief's rule 5 (bound what you take in) against old fix 10216 (no segment count refuses a match): built with ceilings far above a day of speech (100,000 segments, dimension 8,192, 1,024 samples, 1,024 invitees, 128 bytes per id); the joining still runs in tiles of 256.
spkr-7 | SILENT | medium | Old fix 10215 (a print sits in the world its sources sit in) reads now: the print sits at the enrolment's place, and a match reads only prints inside the call's place. The old check that the contact and the relationship are rows of their kinds is not carried: the pack cannot read People's rows.
spkr-8 | DOCS-DIFFER | light | `speaker.enroll` is declared `Undo::OneWay`: an enrolment replaces the subject's print whole and no verb brings the replaced print back. A first print is taken away again by `speaker.forget` (the caller's own) or `speaker.forget.other` (another subject's); no one verb undoes both cases, so none is named.
spkr-9 | SILENT | light | `speaker.roster.put` takes the heard vectors and tells them itself, with the same routine as `speaker.match`, in the act that keeps the roster (old `vault.rs` computed the evidence and wrote the roster in one act). How a speaker was told is never the caller's word; the word `speaker.print_changed` is gone with the case it refused. An earlier segment stays only while the print it was told by is a candidate now (that subject, that enrolment's generation, this space and purpose, inside its keeping time). The invitees are the caller's list, as in a match: an invitee named by elimination is named from that list.
spkr-10 | SILENT | light | The owner's departure of one speaker (old fix 1522) is `depart` on the roster's put: every earlier segment of the speaker keys named leaves and the revision moves; a session with no roster, or a speaker it holds no segment of, departs no one and nothing is written; a later run that hears the speaker places them again.
spkr-11 | SILENT | light | Labels: the answer of a match labels a matched speaker by the subject's id, an invitee by theirs, an unknown one `unknown speaker N` (old: `anonymous speaker N`, cluster `residual.N`; now `unknown.N`). A caller hands in no label (`SegmentHeard` has none any more: no code read it), and a roster keeps no label and no free text: ids, spans and how each speaker was told.
spkr-13 | CROSS-NOTION | heavy | `speaker.forget`, `speaker.forget.other` and `speaker.expire` DELETE a print; on a vault with two machines a deleted row comes back from the other machine at the next exchange (only an erase travels). Every "the print is gone" of the gate is proved on one machine and NOT PASSED on two until the core's delete travels (the table above says so sentence by sentence). Nothing is built around it.
spkr-12 | SILENT | light | Ruling (e) of the brief (a roster made from a transcript the engine could not read is sealed) is not built: the roster names no source row yet.
spkr-14 | SILENT | medium | `// CHOICE[SPKR-6]`: whether a written release is asked for a third party's voice is the Setting `speaker.enroll.release_asked` at the place (default on: today's rule), never the call's input. A release counts only when it names this subject and this enrolment (`print::enrolment_id`: the subject, the purpose, the space, every sample's id and source hash), a document and a signing moment; one that does not is not kept on the print. The jurisdiction a call names is kept as a record and decides nothing. The key is built NORMAL (the brief marks one key risky); one line for the lead to confirm the mark. The pack cannot open a document: the reference is the enroller's statement, on record.
spkr-15 | SILENT | medium | `// CHOICE[SPKR-forget-other]`: until G82 gives one verb, a print of another subject is deleted by `speaker.forget.other` (class `checkin.class.delete_items`, one way), in no role preset: the Gate gives it to the Owner alone until he gives it. `speaker.forget` stays the caller's own print.
spkr-16 | SILENT | medium | A third party is "a contact is named, or the subject is not the caller". The old code said "a contact, or a subject who is not an Owner": a member who was given `speaker.enroll` and enrols their own voice is asked for no release now. A body cannot tell the Owner (SPKR-N1).
spkr-17 | SILENT | light | A generation is the id of the enrolling act (`cx.act`), another for every enrolment and never a count: a result or a roster segment of a print that was forgotten does not pass for the print enrolled after it (old fixes 10217, 10219).
spkr-18 | SILENT | light | A match and an expiry decode each whole print row, with every sample vector, to use the centre alone (the old code read a row without vectors first). Measured sizes of one stored print: 219 bytes (1 sample of 2 floats), 7,811 bytes (8 samples of 192), 139,563 bytes (64 of 512, 0.7 ms to encode and decode), 33,688,684 bytes at the two ceilings (1,024 of 8,192; 168 ms). Not changed; a row of the centre alone would be a second place for one fact.
spkr-19 | SILENT | light | The print's key is the subject's id alone, and `contact` may differ from `subject`: when G85 lands, an erase of the contact will not reach the print (old `lifetime.rs` removed the prints enrolled for an erased contact). No refusal added.
spkr-20 | SILENT | light | A print row that does not read in the stored form: a forget deletes whatever row of the kind sits at the key, an expiry counts it in its answer (`Expired { deleted, unreadable }`), a match passes it over (it names no one), an enrolment replaces it whole. A roster row that does not read is replaced whole by the next put, with its revision at 1 again.
spkr-21 | SILENT | light | What a caller says and the pack cannot check: that a diarized segment was agreed (the yes is G116), the contact and the relationship an enrolment names (old fix 10215 checked their rows; the pack cannot read People's rows), the list of invitees. Each is kept as data and gives no power.

## What stays after an erase, and why

The Owner's erase of a print row takes the row and every byte of its samples (tested by a scan of every stored row for
the sample's id). The print is keyed `<subject id>/print` and the roster `<session id>/roster`, so a kind that names
them in its `erased_with` takes them with the person or the session once G85 lets an erase of a person reach them. A
roster holds ids, spans and how each speaker was told: a subject or an attendee by id, the capture's speaker keys and
segment ids; no vector, no score, no label, no free text. Until G85 it stays after an erase of a person it names.

## NOT done

- A forget or an expiry that holds on a vault with two machines: the core's delete that travels (being built).
- The notice to a member whose logged word an agent forgot (sentence 4): G82 first; one verb for both forgets with it.
- Taking the subject's own-data Grant back from `speaker.forget`: G116 (no such Grant is judged yet).
- The key `speaker.enroll.who` of the brief (whose print may be enrolled; default the Owner only): not declared while
  no code reads it; a body cannot tell the Owner (SPKR-N1). Until then the Gate holds it: `speaker.enroll` is the
  Owner's power until he gives it.
- The expiry job's firing with no ask and no row of the Owner's: G10. With the Owner's row it runs (sentence 5).
- A verb that reads a roster's segments: none is built (`speaker.roster.entered` reads the first entries only).

## The names others lean on

`voice`, `source-import` and `phone-line` call `speaker.match` (a read; `MatchArgs` in, `Matched` out, no score) and
`speaker.roster.put` (`RosterPutArgs { session, purpose, space, coverage, segments: Vec<SegmentHeard>, invitees,
entries, depart }` in: the heard vectors, which the put tells itself; `RosterPut { session, revision, speakers,
departed }` out); `voice` and `tasks` call `speaker.roster.entered` (a read; `EnteredArgs { container, session,
speaker_key }` in, `Entered { entries }` out, each entry with the roster's revision it entered under). A generation
(`Enrolled`, `ToldBy::Print`) is an id. The forms are in `src/forms.rs`, postcard-encoded, field order as written; the
lead's copy is the builder's `NAMES.md`. A session's row that should take its roster with it names `speaker.roster` in
its kind's `erased_with` and hands its own stored id as `session`.

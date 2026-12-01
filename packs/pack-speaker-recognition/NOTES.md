# pack-speaker-recognition: notes after the second mend run (the reading after the first mend)

Check after a one-line edit: 0.95 s. Tests, built and run after a one-line edit: 5.9 s (35 tests: 18 of the pure parts,
17 through the base host, one of them with a second machine). Lines of Rust: 2,444, of which 829 are tests (1,615 of
code; before this run 1,539 of code and 716 of tests). Measured on the builders' machine while other builds ran.

## The gate (the brief's section 6), sentence by sentence

RECOGNITION WORKS ON THE MACHINE WHERE A VOICE WAS ENROLLED. A forget and an expiry DELETE a print, and a row a body
deleted comes back from another machine at the next exchange (only an erase travels yet). A voiceprint a person
forgot must not come back, so the print kind stays on one machine (`KindDecl::stays_on_one_machine`): a print is
enrolled, matched, forgotten and expired on the machine that holds it, nothing of it is exchanged, and the expiry
job runs on every machine for the prints that machine holds. So every sentence that ends in "the print is gone" (3,
5, the forget of 4 and of 6) holds on a vault with two machines as well
(`a_print_is_on_no_second_machine_and_after_a_forget_and_an_exchange_no_row_of_it_is_on_either_machine`). The price:
a second machine of the same vault tells nobody by a print enrolled on the first. The key `speaker.print.machines`
(G107: the machines the owner names for a print) and the core's delete that travels will widen it later. A roster
holds no vector and travels as before.

| # | Sentence | Result | Test, or the need that blocks it |
| --- | --- | --- | --- |
| 1 | An enrolment with no own-data Grant of the subject is refused by the Gate and the body is not called; with it, generation 1, then 2 replacing the print whole | NOT PASSED | G116: the Gate is not told whose data an act is about. The second half holds, read as "one generation, then another": a generation is the id of the enrolling act, never a count (`enrolling_again_replaces_the_print_whole_under_another_generation`). Under this sentence also: a written release is the CALLER'S STATEMENT of a document (four fields of the call's own input: this subject, this enrolment, a document reference, a signing moment). No pack that proves a signed document is built yet and the pack reads no document; what the Owner's rule row (`speaker.enroll.release_asked`) buys today is the wait and the Owner's question, not a proof (`a_third_partys_voice_waits_for_a_written_release_that_names_the_subject_and_the_enrolment_where_the_places_rule_asks_one` proves the wait) |
| 2 | Match names at or above `speaker.match.known`, unknown below; no score in the answer or a roster; two unknown voices at or above `speaker.cluster.link` are one unknown speaker | PASSED | `after_enrolment_match_names_the_subject_at_or_above_known_and_unknown_below_no_score_is_in_the_answer_or_a_roster_and_two_unknown_voices_at_or_above_link_are_one_unknown_speaker` (the threshold also at a value the Owner set: 0.700 turns the voice at 0.697 unknown) |
| 3 | After the subject's `grant.take_back` the next match answers unknown; after a tick of `speaker.expire` no row of the print is left; nothing refuses the subject's own way out | NOT PASSED | G116 (no own-data Grant to take back or to read). The tick's half is sentence 5's test. Door: `a_members_own_forget_of_their_own_print_is_not_held_once_the_owner_said_yes_to_their_enrolment` |
| 4 | A member's `speaker.forget` naming another subject is refused; an Owner's passes; an agent's logged one leaves a notice to the member | PART | By two verbs until G82 gives one: a member's is refused and the Owner's `speaker.forget.other` deletes the print (`a_members_forget_naming_another_subject_is_refused_and_the_owners_forget_of_another_subjects_print_passes`). The agent's logged notice: NOT PASSED, G82 |
| 5 | After a close, a reopen and a tick, a print whose keeping time ran out while closed is deleted once; a second run finds nothing | PASSED with the Owner's row | `after_a_close_a_reopen_and_a_tick_a_print_whose_keeping_time_ran_out_while_closed_is_deleted_once_and_a_second_run_finds_nothing`: the print sits at a place that is NOT the vault's own, where the job fires; the job's own act (`cx.is_own_act_of`) expires the prints of every place, a call by hand only those of the place it is called at. The Owner writes "reversible work never asks" with the core's own verb, then install, close, reopen, tick. Without that row the job's firing is held for an ask and no receipt of it is applied (G10; seen in the earlier run by running the test without the row) |
| 6 | A member who may not read the subject gets no row of `speaker.print`; a share to another vault holds none; the owner's export holds it | NOT PASSED | G95 (who reads a print: `SubjectAndOwner` is refused at the install), G107 (in no share to another vault). Door, one machine: `a_member_in_another_place_is_told_no_print_and_a_persons_own_forget_deletes_the_print_and_its_samples` |
| 7 | Erase the person: the print and its samples are gone, and no roster names that person by a print | PART | First half PASSED: the print kind goes with the erase of the person it is keyed by (`KindDecl::goes_with`, the core's `people.person`): `with_the_pack_switched_off_the_erase_of_a_person_takes_their_print_and_its_samples_and_another_persons_print_stands` (the body switched off, the core's own erase of the person, a scan of every stored row; another person's print stands; seen failing without the declaration). With the print gone a match names that person no more. Second half NOT PASSED, not built in this run: a roster is keyed by its session and holds the subject's id in `ToldBy::Print` until the next put tells the session again; the core does not take a row of another subject that names the person in its body, so the pack must hear the erase and scrub its rosters. A print whose `contact` is another id than its subject is not reached by the erase of that contact (spkr-19). The Owner's erase of one print row: `with_the_pack_switched_off_the_owners_erase_of_a_print_leaves_no_row_holding_its_samples` |
| 8 | `speaker.enroll.needs_yes` is changed by the Owner only and stands in the list of changes; a caller is matched and never enrolled (the ruling of 1 Dec) | PASSED | `speaker_enroll_needs_yes_is_changed_by_the_owner_only_and_a_caller_is_matched_and_never_enrolled` (the same test: a member is refused `setting.risky_needs_owner` on `speaker.enroll.release_asked` too). What its second half proves: through the base host a match of a voice no print names answers unknown and writes nothing, so it enrols no one; it is the Owner's own call. What a caller on a line can do is for the calling pack (`voice`, `phone-line`) to prove |
| 9 | No verb names a route out, money or a secret; a wrong match changes no Grant and lets nobody in | PASSED | `no_verb_of_the_pack_names_a_route_out_money_or_a_secret_and_a_wrong_match_changes_no_grant_and_lets_nobody_in` |

The four every pack owes: installed and used with no step by hand (every test); close, reopen and tick: sentence 5's
test, with the Owner's mode row; a second machine: the two-machine test named above; a second reader: a member in another place is told no print, a member without the
power is refused `grant.missing_power` (`speaker.enroll`, `speaker.forget.other`, `speaker.relationship.end`), but a
member at the same place with `speaker.match` is told the Owner's subject id (G95: a plain table with no reader rule
is given whole to the pack's body); an erase: with the pack switched off, the Owner's erase of a print row leaves no
stored row holding its sample's id. A print or a roster that sits at another place than the act's is neither replaced
nor deleted from there (`a_print_that_sits_at_another_place_is_not_replaced_from_this_one`).

## The old lines each piece stands for

| Piece (brief section 3) | Mark | Old lines | New file, lines | State |
| --- | --- | --- | --- | --- |
| Enrolment and what it is bound to | PORT | `vault.rs` enrolment part (about 150 of 1,406), `enrollment_law.rs` 193, `recognition.rs` 233, `metadata.rs` 71 | `print.rs` 243, `body.rs` enrol 25 | DONE: the two refusals of `storage_admission.rs` (a person's own print from a diarized segment; a diarized sample whose source is not its recording) are back |
| Matching | PORT | `math_keys.rs` 137, `types.rs` 385, `storage_admission.rs` 358 to 589 (232), `speaker_match.rs` 92 | `matching.rs` 226 | DONE |
| The roster of a session | PORT | `voice_roster.rs` 80, `speaker_handoff.rs` 86, `vault.rs` roster part (about 100) | `roster.rs` 152, `body.rs` put 25 | DONE: the put tells the heard vectors itself in the act that keeps the roster, and takes one speaker out (`depart`, old fix 1522). The handoff itself is People's |
| Leaving with the subject, and expiry | PORT | `lifetime.rs` 62, `vault.rs` pruning (about 60) | `print.rs` 15, `body.rs` expire 20 and `speaker.relationship.end` 20 | PART: the leaving is G85 |
| Joining unknown voices in tiles | COPY | `match_work.rs` 107 | `match_work.rs` 108 | DONE (imports changed) |
| Declaration and forms | REWRITE | `mod.rs` 99, `tables.rs` 23, `codec_records.rs` 444 | `lib.rs` 114, `declaration.rs` 123, `forms.rs` 301 | DONE |
| Forget, and a member's logged word | REWRITE | `vault.rs` 700 to 1080 (380) | `body.rs` forget 25 | PART: another subject's print by a second verb, `speaker.forget.other`, until G82; the notice to a member is not built |
| An attendee's first entry, "who is this?" | REWRITE | `attendee_entry.rs` 288, `attendee_late_ask.rs` 179 | `roster.rs` entries 15 | PART: the first entry is a field of the roster row; the question is `voice`'s ask |
| The index of speakers' entries by container | DROP | `speaker_entry_index.rs` 167 | `body.rs` `speaker.roster.entered` 20 | DONE: a read verb answered from the roster rows, cut to the call's place |

About 4,500 old lines stand behind 1,615 new ones.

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
spkr-10 | SILENT | light | The owner's departure of one speaker (old fix 1522, the act of a session and a speaker key) is `depart` on the roster's put. A put that hears nothing judges no print, no space and no purpose: every earlier segment of the speaker keys named leaves, nothing else does, the roster keeps its own space and the revision moves; a session with no roster, or a speaker it holds no segment of, departs no one and nothing is written; a later run that hears the speaker places them again. A partial run that hears a voice in another space than the roster's is refused (`speaker.bad_roster`): it dropped every earlier segment before. The form still asks a departure for a space that holds together.
spkr-11 | SILENT | light | No label anywhere: `SegmentTold.label` is dropped (it repeated `told` and no code read it), a caller hands in none and a roster keeps none: ids, spans and how each speaker was told. An unknown speaker is `ToldBy::Unknown { cluster: "unknown.N" }` (old: `anonymous speaker N`, cluster `residual.N`).
spkr-13 | CROSS-NOTION | heavy | The lead's ruling: a voiceprint a person forgot must not come back. `speaker.forget`, `speaker.forget.other` and `speaker.expire` DELETE a print, and a plain delete does not travel yet, so the print kind stays on one machine and the expiry job runs on every machine (it was the home machine's). Recognition works on the machine where the voice was enrolled; `speaker.print.machines` (G107) and the travelling delete will widen it. Proved with a second machine paired the real way: none of the print on the second machine before the forget, no row of it on either after.
spkr-12 | SILENT | light | Ruling (e) of the brief (a roster made from a transcript the engine could not read is sealed) is not built: the roster names no source row yet.
spkr-14 | SILENT | medium | `// CHOICE[SPKR-6]`, the lead's ruling: whether a written release is asked for a third party's voice is the Setting `speaker.enroll.release_asked` at the place, never the call's input. It is RISKY (it guards another person's voice data; a member with `setting.set` is refused) and OFF by default, which is the old behaviour: old `enrollment_law.rs` never refused and asked nothing where no rule asks. With the Owner's rule row a third party's enrolment waits: it is answered `speaker.release_owed` and stores nothing until a release that names this subject and this enrolment is shown (the old code stored the print and owed the Owner a question). A release is the caller's statement of a document: `print::enrolment_id` is a sum over the call's own input and no document is read. The jurisdiction a call names is kept as a record and decides nothing.
spkr-15 | SILENT | medium | `// CHOICE[SPKR-forget-other]`: until G82 gives one verb, a print of another subject is deleted by `speaker.forget.other` (class `checkin.class.delete_items`, one way), in no role preset: the Gate gives it to the Owner alone until he gives it. `speaker.forget` stays the caller's own print.
spkr-16 | SILENT | medium | A third party is "a contact is named, or the subject is not the caller". The old code said "a contact, or a subject who is not an Owner": a member who was given `speaker.enroll` and enrols their own voice is asked for no release now. A body cannot tell the Owner (SPKR-N1).
spkr-17 | SILENT | light | A generation is the id of the enrolling act (`cx.act`), another for every enrolment and never a count: a result or a roster segment of a print that was forgotten does not pass for the print enrolled after it (old fixes 10217, 10219).
spkr-18 | SILENT | light | A match and an expiry decode each whole print row, with every sample vector, to use the centre alone (the old code read a row without vectors first). Measured sizes of one stored print: 219 bytes (1 sample of 2 floats), 7,811 bytes (8 samples of 192), 139,563 bytes (64 of 512, 0.7 ms to encode and decode), 33,688,684 bytes at the two ceilings (1,024 of 8,192; 168 ms). Not changed; a row of the centre alone would be a second place for one fact.
spkr-19 | SILENT | light | The print's key is the subject's id alone, and `contact` may differ from `subject`: the erase of a person takes the print keyed by that person's id, so an erase of the contact does not reach a print whose subject is another id (old `lifetime.rs` removed the prints enrolled for an erased contact). No refusal added.
spkr-20 | SILENT | light | A print row that does not read in the stored form: a forget deletes whatever row of the kind sits at the key, an expiry counts it in its answer (`Expired { deleted, unreadable }`), a match passes it over (it names no one), an enrolment replaces it whole. A roster row that does not read is replaced whole by the next put, with its revision at 1 again.
spkr-21 | SILENT | light | What a caller says and the pack cannot check: that a diarized segment was agreed (the yes is G116), the contact and the relationship an enrolment names (old fix 10215 checked their rows; the pack cannot read People's rows), the list of invitees. Each is kept as data and gives no power.
spkr-22 | SILENT | medium | One invitee is one speaker across the runs of a roster: the put hands the telling what the carried segments settle (`roster::settled`). A person a carried segment places (by a print or by an invitation) is not left to be named again; a carried unknown speaker counts among the unknown ones, so one invitee and two unknown speakers name nobody; this run's unknown speakers are numbered after the carried ones. Old `vault.rs` 348 to 500 was not compared line by line for this. Two runs cannot join one unknown voice across them: the roster keeps no vector.
spkr-23 | DOCS-DIFFER | light | `speaker.roster.put` and `speaker.relationship.end` declare `Undo::Unstated`. A second put brings an earlier roster back only for a caller who kept that run's vectors, and never a departure or a revision; clearing an end also clears an end the act did not set, and after the keeping time the print is gone. A verb that names no way back holds on silence where it is asked "when unsure": a member's put may wait where it went through before.
spkr-24 | SILENT | light | The keeping time is read from `speaker.print.keep_after_end` at every run, so a later change of the key moves the deadline of a print whose relationship already ended (old `vault.rs` fixed it at the end: `ended_at + retention`). It follows from the key being a Setting.
spkr-25 | SILENT | light | A partial run that hears voices for another purpose than the roster's earlier runs drops the earlier segments told by a print (no print stands for them in that purpose: old fix 10217); the roster keeps no purpose to refuse it by.

## What stays after an erase, and why

The erase of a person takes that person's print and every byte of its samples in the same commit: the print is keyed
`<subject id>/print` and its kind goes with `people.person` (tested with the body switched off by a scan of every
stored row for the sample's id). The Owner's erase of one print row does the same for that row. WHAT STAYS: a roster.
It is keyed `<session id>/roster` and holds ids, spans and how each speaker was told: a subject or an attendee by id,
the capture's speaker keys and segment ids; no vector, no score, no label, no free text. After the erase of a person
a roster still holds that person's id where a segment was told by their print or by an invitation, until the next put
of that session tells it again; scrubbing the rosters when the pack hears the erase is not built. A session's row
that should take its roster with it names `speaker.roster` in its kind's `erased_with`.

## NOT done

- Sentence 7's second half: a roster that names an erased person by their id is not scrubbed. The next run: hear the
  erase of a `people.person` row and rewrite the rosters that name the id (or key a per-person index of rosters).
- Recognition on a second machine of the vault: a print stays on the machine that enrolled it until the core's delete
  travels and `speaker.print.machines` (G107) names the machines; nothing is built around it.
- A proof of a written release: no pack that proves a signed document is built yet. A release is the caller's
  statement of a document; a rule row buys the wait and the Owner's question. No check that only looks like proof.
- The notice to a member whose logged word an agent forgot (sentence 4): G82 first; one verb for both forgets with it.
- Taking the subject's own-data Grant back from `speaker.forget`: G116 (no such Grant is judged yet).
- The key `speaker.enroll.who` of the brief (whose print may be enrolled; default the Owner only): not declared while
  no code reads it; a body cannot tell the Owner (SPKR-N1). Until then the Gate holds it: `speaker.enroll` is the
  Owner's power until he gives it.
- The expiry job's firing with no ask and no row of the Owner's: G10. With the Owner's row it runs (sentence 5).
- A verb that reads a roster's segments: none is built (`speaker.roster.entered` reads the first entries only).

## The names others lean on

`voice`, `source-import` and `phone-line` call `speaker.match` (a read; `MatchArgs` in, `Matched` out, no score; a `SegmentTold` is `{ segment_id, speaker_key, start_ms, end_ms, told }`, with no label since this run) and
`speaker.roster.put` (`RosterPutArgs { session, purpose, space, coverage, segments: Vec<SegmentHeard>, invitees,
entries, depart }` in: the heard vectors, which the put tells itself; `RosterPut { session, revision, speakers,
departed }` out); `voice` and `tasks` call `speaker.roster.entered` (a read; `EnteredArgs { container, session,
speaker_key }` in, `Entered { entries }` out, each entry with the roster's revision it entered under). A generation
(`Enrolled`, `ToldBy::Print`) is an id. The forms are in `src/forms.rs`, postcard-encoded, field order as written; the
lead's copy is the builder's `NAMES.md`. A session's row that should take its roster with it names `speaker.roster` in
its kind's `erased_with` and hands its own stored id as `session`.

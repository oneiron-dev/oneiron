# pack-personal-asr: the notes of the first build and of the first and second mend runs

The first mend run (Thu 3 Dec 2026, on the second reading of the first build at 30faf02c) changed what the lines marked
MENDED below say; everything else stands as the first build wrote it. The second mend run (Thu 3 Dec 2026, on the second reading of the
first mend run at 876e7bd4) changed the lines marked MENDED-2. The third mend run (Thu 3 Dec 2026, after the merge of landing 74, which
brings landing 70: a held call's named rows read through the caller's view) changed the lines marked MENDED-3.

Measured on the builders' machine, shared with other builders, at the mend run's last commit:
- `cargo check -p pack-personal-asr` after a one-line edit and `cargo test -p pack-personal-asr`: 0.54 s and 6.56 s
  by `tools/crate_seconds.sh` (MENDED: measured again; the workspace's check 0.62 s); `tools/test_change.py`: build 0.2 s, run 6.3 s with the machine loaded (load 71).
  33 tests at 7963c072 (MENDED-2): 9 of the pure parts and the declaration, 24 doors through the base host;
  `tools/test_change.py`: build 0.2 s, run 1.6 s (load 6.7).
  MENDED-3: 34 tests at the third mend run's last commit: 9 of the pure parts and the declaration, 25 doors through the
  base host; the run added 3 lines of code and 26 of tests.
- Lines of Rust: 3,543 (2,193 code, 1,350 tests); the mend run added 137 and took out 58 lines of code, added 206 and
  took out 28 of tests. The brief estimated 1,800 lines with the tests.
- The forms of other packs stand in the crates of the published forms, which this pack names: the hub's in
  `slot_forms.rs` (`forms-model-call`, `forms-model-slot`), gpu-jobs' in `gpu_forms.rs` (`forms-gpu`). It spells none
  of them, and reads each answer as the whole published form.

No old code: the brief's section 3 is the list of cases (a recipe read as DATA; nothing of it is in the tree).

## The gate (the brief's section 6), sentence by sentence

| # | Sentence | Result | Test (`tests/personal_asr/`) |
| --- | --- | --- | --- |
| 1 | With an adapter in force the person's `model.transcribe` is served by this offer and names the version; with none, or on another machine, the hub serves from its other offers | PART. Through the real hub: served by this pack's offer, the answer names `<base>+asr.v<n>`: PASSED. MENDED (what the door proves): with no adapter in force, `asr.slot.serve` answers `Failed(NotSent)` and the hub hands the call on to its other offer, which serves it: PASSED as that hand-on. The offer is NOT reported "not ready" for that person: `asr.slot.describe` is handed no person (the hub's page: request `()`, called by the daily `model.here.report` job), so it says ready whenever the runtime lists the base. The runtime is a stand-in PACK, not the host (ASR-N1); "on another machine" NOT PASSED (ASR-N5: a body cannot tell the home machine) | `tuning::s1_with_an_adapter_in_force_..._and_s6_the_next_names_the_earlier_one_after_back` (asserts the hand-on to `offer-other`, not a "not ready") |
| 2 | A person's clip is in nobody else's split, vocabulary or run; another member reads none of their clips, labels, adapters or numbers | PASSED | `gate::s2_another_member_reads_none_...`, `tuning::s2_another_member_who_binds_their_role_to_this_packs_offer_is_never_served_by_the_first_persons_adapter` |
| 3 | With `asr.retain_audio` off nothing is kept; turned off later no new clip, the old ones stay | PASSED (rows AND large bytes scanned). MENDED-2: the key stands AT A PERSON ALONE (the lead's ruling: a person's voice is kept only by that person's own word): the core refuses a value at the vault, so the Owner's on keeps his own speech and a member who never set theirs keeps nothing; a member's own off holds | `gate::s3_with_asr_retain_audio_off_...`, `tuning::asr_retain_audio_and_asr_promote_auto_stand_at_a_person_alone_...` |
| 4 | One order, local only, nothing leaves; no GPU ready: the run waits and says so; twice under one act id: one order | PART. One order with `rent_from: None` through the real gpu-jobs, and the run that waits names its blockers: PASSED. The same call asked twice is one run and one order with the same answer: PASSED (the run's id is made from the act and is gpu-jobs' caller's key). MENDED: a fresh act while a run of the person is open is refused `asr.run_waits` (MENDED-2: a run of the person at ANY place the view holds; the same person asking from a second place gets no second order), and with fewer corrected minutes than `asr.tune.min_minutes` `asr.too_few_minutes`; no order then (the due job's guard, one function). The clips cannot reach the trainer: gpu-jobs' forms name no large bytes of the vault as an input (need of gpu-jobs) | `tuning::s4_a_tuning_run_places_one_order_local_only_...`, `tuning::s4_a_tuning_run_asked_twice_under_one_act_id_is_one_order`, `tuning::asr_tune_takes_the_guard_of_the_due_job_...`, `tuning::one_person_who_asks_for_a_run_from_two_places_places_one_order_...` |
| 5 | Promoted only when, on the held-out clips, no number is worse and one is better; else a candidate, and the answer names the number | PASSED: three runs through gpu-jobs and a stand-in machine behind `gpu.scope`; each measured on the same held-out clip beside the stock base and the adapter in force. MENDED: only held-out clips whose label is the PERSON's are measured on; with none the adapter has no numbers and is never promoted (by the person or by `asr.promote.auto`); two runs settled in one firing are two adapters of two versions (MENDED-2: with one run open per person at any place, two runs of one person no longer end before one firing; the door now proves versions 1 and 2 of runs that end in turn, and that a promotion asked at a facet never leaves two versions in force) | `tuning::s5_a_candidate_is_promoted_only_when_..._and_s6_back_puts_the_earlier_version_in_force`, `tuning::a_teachers_labels_make_no_run_due_and_judge_no_adapter_...`, `tuning::one_person_who_asks_for_a_run_from_two_places_..._two_versions`, `tuning::a_promotion_asked_at_a_facet_never_leaves_two_versions_of_one_person_in_force` |
| 6 | `asr.adapter.back` puts the earlier version in force in one act; the next transcription names it | PASSED for the pack's side (both tests above); the runtime is the stand-in pack (ASR-N1) | the s5 and s1 tests |
| 7 | An erase of the person takes every clip, label, vocabulary line, run and adapter with their bytes, with the body switched off | PART. Every row of this pack (clips, labels, runs, adapters) and every use of their large bytes by this pack: PASSED, with the body switched off, by a scan of every row and every file of large bytes. The vocabulary is kept nowhere. The adapter's bytes that gpu-jobs keeps as the order's output do NOT go with the person: NOT PASSED (a need of gpu-jobs; pinned as today in the second test, which turns round when gpu-jobs takes them) | `gate::s7_an_erase_of_the_person_takes_every_clip_label_and_their_bytes_...`, `tuning::s7_an_erase_of_the_person_takes_their_runs_and_adapters_...` |
| 8 | The vocabulary holds only names from rows the person is shown | PASSED: a name at a facet the member does not reach is a hotword for the Owner and not for the member | `gate::s8_the_vocabulary_holds_only_names_from_rows_the_person_is_shown` |
| 9 | A teacher label is made at a route on this machine or not at all, unless the Owner set `asr.teacher.outside`; with none, clips wait unlabelled and the pack says so | PASSED as far as the core attests a route (G35: the hub's locality is read from the provider's row). An outside teacher gets NO request while the key is off; a teacher on this machine bound after it is the one asked; under the key the outside one labels. MENDED: the key is FalseIsStricter (false refuses). MENDED-3 (the rule of landing 61, ASR-N4 met by landing 70): the teacher's attempt names the clip whose bytes it carries in `binds`; the ask shows the clip as the job's own view gave it, and a clip dropped while the attempt waits for the yes goes to no teacher (before the mend it did: one request). The teacher's fill is still asked a second time (lead line ASR-ASKS; naming the hub's fill turn does not cover a direct attempt's fill) | `tuning::s9_a_teacher_label_is_made_at_a_route_on_this_machine_or_not_at_all_...` (asserts the clip on the ask), `tuning::s9_a_clip_dropped_while_the_teachers_attempt_is_held_is_sent_to_no_teacher` |

The four every pack owes: installed and used with no step by hand (`gate::installed_with_the_hub_and_used_with_no_step_by_hand`);
closed, reopened and ticked, the same rows once (`gate::closed_reopened_and_ticked_the_clips_and_labels_stand_once`);
a second reader who must not see does not see (`gate::s2_...`: a member at the same place, and a person with no Grant;
`gate::s8_...`: a member at another facet); an erase with the body switched off (`gate::s7_...`).

## Choices a reader should know
- CHOICE[tables]: the four kinds are plain tables of the pack's own, keyed `<person id>/<part>/...` and declared
  `goes_with(people.person)`, not an Entity and a Claim as the brief proposed: an erase of the person takes them on every
  machine with the body off, and a label is read and replaced only by this pack's verbs. The core's `memory.read_row`
  answered `None` for a row of these tables even to the Owner when tried once in this run: the pack's verbs are the only door.
- CHOICE[split]: one clip in ten held out and one in ten for the dev split, by the first byte of the clip's id (a
  fingerprint of the person and the keeping act). Fixed, not a key: a share that changed would move clips a run already
  read; `SPLITS_VERSION` is written on every clip and run.
- The held-out numbers are the pack's own: the settle job decodes each held-out clip WHOSE LABEL IS THE PERSON'S
  (MENDED: a teacher's label may train, never judge) with the candidate, the stock base and the adapter in force,
  through `asr.runtime`, and measures the word error rate and the recall of the person's corrected words. With no
  such clip nothing is measured: the adapter has no numbers (`clips == 0`) and is never promoted. A candidate
  measured against another adapter than the one in force now is not compared.
- The vocabulary of the recall (the reading's LOW line on tuning.rs:251): it is the whitespace words of the person's
  own corrections, every word, and they are handed as hotwords to the very decodes that are measured. So the number
  is "the person's corrected words recovered when the model is told them", not the recall of the names the person is
  shown: the settle job's view is the vault's, so the hotwords of the person's own view (`asr.vocabulary.read`)
  cannot be read there without showing it rows the person is not shown. Not changed in this run.
- MENDED, a run is due by the minutes the PERSON corrected or confirmed: `train_ms` counts training clips whose
  label is the person's. `asr.tune` and the due job share one guard: no run of the person open, and some of those
  minutes (none at all is never enough). The due job alone also asks for `asr.tune.min_minutes` of them, and for more
  than the last run had; the verb asks for neither (a person's own call gets the run it asks for, again after a
  failed one too).
- MENDED, a clip's length is read from its own bytes (a RIFF/WAVE header: the `fmt ` chunk's bytes a second, the
  `data` chunk's size, held whole), never from the caller: a clip of another kind of sound is refused `asr.bad_clip`
  until a reader of its header is written. Bounds: `CLIP_BYTES_MAX` 8 MiB, `CLIP_MS_MAX` two minutes.
- MENDED, the three Bools that PERMIT when true (`asr.retain_audio`, `asr.promote.auto`, `asr.teacher.outside`) are
  FalseIsStricter with false as the strictest value: the core meets the places' values by the rule, so an off at any
  place holds, and a row that cannot be read reads off. The two at a person are absent by default at the loosest end
  (as the pack's Int keys are): the person's own on stands alone and absent reads off. MENDED-2: `asr.retain_audio`
  and `asr.promote.auto` are declared at the person alone, so no value at the vault, a project or a room can turn
  either on for a person who never set their own (the limit the first mend run named is gone).
- MENDED-2, the rules of one person that hold at every place they act from (one run open; one version in force) read
  the person's rows at ANY place the act's view holds (`rows_anywhere`, src/body/mod.rs), never only those inside the
  act's place; nothing of them is answered, and a write to one outside the place is the Gate's to refuse.
- MENDED: `asr.tune.after_corrections` is not declared (no code read it); a run is due by corrected minutes alone.
- The teacher: the hub's `model.offers` for `asr.teacher.role`, then ONE `model.attempt.free.unkept` at the first offer
  the hub lists as on this machine; an offer with a host only under the risky `asr.teacher.outside`. A walk would have
  tried offers in order and could have sent the clip outside before the pack dropped the label. Off the record: no
  kept answer of the hub holds the transcript (the s9 test scans every row for the teacher's words); a teacher whose
  filler has not said its entry keeps no answer is not asked by the hub.
- The vocabulary is the labels of Memory's entities the act's view gives (the core's own rows, narrowed to the person),
  each with its row's stored key; it is computed, never stored. `entity-resolution`'s `resolve.read` answers links by
  turn or entity, not "the names a person is shown", so it is not called.
- No base is named in code: `asr.base` is empty by default; nothing is ready until the vault names one. No number of
  the recipe is a default: the hotword score is a Map whose missing entry means the runtime's own default.
- The jobs are reversible work in no role preset (a job verb declared core-only is refused at its firing).
- A row a job derives stands at its source's place: a label where its clip stands, a settled run and its adapter where
  the run stands, a run the job asks where the person's latest clip stands; a row written again stays where it is
  (`tuning::a_label_the_job_makes_stands_where_its_clip_stands_and_its_person_reads_it_there`).
- The one undo named: `asr.clip.drop` for `asr.clip.keep`. A promotion names none: the way back retires the promoted
  version rather than making it a candidate again, and a first promotion has no version before it.
- The teacher's label, asked by the pack's own job, needs the Owner's yes TWICE in one firing (the hub's direct
  attempt, then the teacher's fill: page 23, point 5, one yes covers acts of the held act's own pack only), and again
  for EVERY clip (page 19: one yes covers each verb once in its run; the job waits at the first held attempt and labels
  the next clip at its next run). Under the core's default asking policy a household is asked twice a clip; the
  Owner's mode row for the class carries it. A finding for the lead (ASR-ASKS).
- Ceilings in code (rule 5 of the core's page 00): a microphone's tag and a media type 64 bytes, a label 16,384 bytes
  (`LABEL_BYTES`; a person's longer correction is refused naming it; a teacher's or a decoded text over it is not kept
  or measured). The measure compares words two by two within that ceiling.
- Rule 3 of page 00, MENDED: an adapter is keyed by the run that made it, and numbered after the versions of the view
  and those the same firing already wrote, so two runs settled in one firing are two adapters of two versions, and a
  run settled again writes its own row again. A firing puts at most one candidate of a person in force under
  `asr.promote.auto`. Two settles on two machines before an exchange could still give two adapters one version
  number (each keyed by its own run, so neither is lost): the settle job runs on the home machine alone.
- `asr.slot.serve` writes no row, but the core refuses a write that names no effect: it names the pack's one effect.

## What stays after an erase of the person, and why
- The hub's rows (catalogue, report, fill turn): no person's id, no word (the hub's page, part 1, line 5).
- The Gate's kept answers of this pack's writes: ids, counts, splits, versions and states only; `asr.slot.serve` is
  `answer_not_kept`; the reads (`asr.clips.list` with the labels' text, `asr.vocabulary.read`) are kept nowhere; the
  teacher's attempt is off the record. The kept answer of a CALLER's `model.transcribe` holds the transcript: the hub's
  page names it (part 1, line 5); a caller that wants none calls off the record.
- gpu-jobs' rows of the person's orders, with the adapter's bytes as an output: NOT reached (a need of gpu-jobs).
- The core's receipts naming ids (proofs-host ph-15).

## NOT done, each with its reason
- The speaker check (a clip that is not the person's own is not kept): `speaker.match` takes embedding vectors and this
  pack has no embedder; it waits for an embedding operation of the runtime (after ASR-N1).
- A clip from `voice`'s finished dictation: the page gives no change to hear and no read of a session's audio.
- The settings of a run following the machine's memory as the order's answer tells it: the order is placed with the
  workload's own request; nothing of the machine is read back.
- A correction made in ANOTHER pack's text counting as a label (the brief's open question): it would need that pack to
  name the clip a text was dictated from, and a heard change of that text; not built.

## The names others lean on
`NAMES.md` in the job folder is the page: the hub fills through `asr.slot.serve` (`model.form.slot_request` ->
`model.form.slot_answer`, `answer_not_kept`) and `asr.slot.describe`; `voice` calls `asr.clip.keep`
(MENDED: `ClipKeepArgs { audio, media_type, microphone }`, the audio a RIFF/WAVE sound; -> `ClipKept { clip, split, bytes }`); a host fills
`asr.runtime.decode` (`DecodeAsked` -> `Decoded`) and `asr.runtime.describe` (`()` -> `RuntimeDescribed`).

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: While asr.retain_audio is off for a person, nothing of their speech is kept. Guard: `tests/personal_asr/main.rs::gate::while_asr_retain_audio_is_off_nothing_of_the_persons_speech_is_kept`. Break: in `src/body/clips.rs`, `clip_keep`, `if !self.flag(cx, &keys::RETAIN_AUDIO) {` becomes `if false && !self.flag(cx, &keys::RETAIN_AUDIO) {`.
- **secret leaves**: A teacher label is made at a route on this machine or not at all, unless asr.teacher.outside is on. Guard: `tests/personal_asr/main.rs::tuning::a_teacher_label_is_not_made_at_an_outside_route_while_asr_teacher_outside_is_off`. Break: in `src/body/tuning.rs`, `label_owed`, `.or_else(|| able.first().filter(|_| outside))` becomes `.or_else(|| able.first())`.

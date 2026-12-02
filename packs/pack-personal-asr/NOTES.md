# pack-personal-asr: the first build's notes

Measured on the builders' machine, shared with other builders, with `tools/crate_seconds.sh pack-personal-asr`:
- `cargo check -p pack-personal-asr` after a one-line edit: 0.46 and 0.54 s (two runs; 0.52 s by hand once); the
  workspace's check 0.57 and 0.66 s.
- `cargo test -p pack-personal-asr`: 9.85 and 3.85 s by `crate_seconds.sh` (two runs, build and link included, the
  machine loaded); `tools/test_change.py`: build 0.2 s, run 1.8 s. 26 tests: 8 of the pure parts and the declaration,
  18 doors through the base host.
- Lines of Rust: 3,286 (2,114 code, 1,172 tests). Of the code, 495 lines are forms of other packs spelled again
  (`slot_forms.rs`, the hub's; `gpu_forms.rs`, gpu-jobs'): a pack names no other pack's crate, and a test compares
  them byte for byte with the real crates. The brief estimated 1,800 lines with the tests.

No old code: the brief's section 3 is the list of cases (a recipe read as DATA; nothing of it is in the tree).

## The gate (the brief's section 6), sentence by sentence

| # | Sentence | Result | Test (`tests/personal_asr/`) |
| --- | --- | --- | --- |
| 1 | With an adapter in force the person's `model.transcribe` is served by this offer and names the version; with none, or on another machine, the hub serves from its other offers | PART. Through the real hub: served by this pack's offer, the answer names `<base>+asr.v<n>`; with no adapter in force the call is handed on and served by the other offer: PASSED. The runtime is a stand-in PACK, not the host (ASR-N1); "on another machine" NOT PASSED (ASR-N5: a body cannot tell the home machine) | `tuning::s1_with_an_adapter_in_force_..._and_s6_the_next_names_the_earlier_one_after_back` |
| 2 | A person's clip is in nobody else's split, vocabulary or run; another member reads none of their clips, labels, adapters or numbers | PASSED | `gate::s2_another_member_reads_none_...`, `tuning::s2_another_member_who_binds_their_role_to_this_packs_offer_is_never_served_by_the_first_persons_adapter` |
| 3 | With `asr.retain_audio` off nothing is kept; turned off later no new clip, the old ones stay | PASSED (rows AND large bytes scanned) | `gate::s3_with_asr_retain_audio_off_...` |
| 4 | One order, local only, nothing leaves; no GPU ready: the run waits and says so; twice under one act id: one order | PART. One order with `rent_from: None` through the real gpu-jobs, and the run that waits names its blockers: PASSED. The same call asked twice is one run and one order with the same answer, a fresh act a second: PASSED (the run's id is made from the act and is gpu-jobs' caller's key). The clips cannot reach the trainer: gpu-jobs' forms name no large bytes of the vault as an input (need of gpu-jobs) | `tuning::s4_a_tuning_run_places_one_order_local_only_...`, `tuning::s4_a_tuning_run_asked_twice_under_one_act_id_is_one_order` |
| 5 | Promoted only when, on the held-out clips, no number is worse and one is better; else a candidate, and the answer names the number | PASSED: three runs through gpu-jobs and a stand-in machine behind `gpu.scope`; each measured on the same held-out clip beside the stock base and the adapter in force | `tuning::s5_a_candidate_is_promoted_only_when_..._and_s6_back_puts_the_earlier_version_in_force` |
| 6 | `asr.adapter.back` puts the earlier version in force in one act; the next transcription names it | PASSED for the pack's side (both tests above); the runtime is the stand-in pack (ASR-N1) | the s5 and s1 tests |
| 7 | An erase of the person takes every clip, label, vocabulary line, run and adapter with their bytes, with the body switched off | PART. Every row of this pack (clips, labels, runs, adapters) and every use of their large bytes by this pack: PASSED, with the body switched off, by a scan of every row and every file of large bytes. The vocabulary is kept nowhere. The adapter's bytes that gpu-jobs keeps as the order's output do NOT go with the person: NOT PASSED (a need of gpu-jobs; pinned as today in the second test, which turns round when gpu-jobs takes them) | `gate::s7_an_erase_of_the_person_takes_every_clip_label_and_their_bytes_...`, `tuning::s7_an_erase_of_the_person_takes_their_runs_and_adapters_...` |
| 8 | The vocabulary holds only names from rows the person is shown | PASSED: a name at a facet the member does not reach is a hotword for the Owner and not for the member | `gate::s8_the_vocabulary_holds_only_names_from_rows_the_person_is_shown` |
| 9 | A teacher label is made at a route on this machine or not at all, unless the Owner set `asr.teacher.outside`; with none, clips wait unlabelled and the pack says so | PASSED as far as the core attests a route (G35: the hub's locality is read from the provider's row). An outside teacher gets NO request while the key is off; a teacher on this machine bound after it is the one asked; under the key the outside one labels. The clip is not named in `binds` (ASR-N4) | `tuning::s9_a_teacher_label_is_made_at_a_route_on_this_machine_or_not_at_all_...` |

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
- The held-out numbers are the pack's own: the settle job decodes each labelled held-out clip with the candidate, the
  stock base and the adapter in force, through `asr.runtime`, and measures the word error rate and the recall of the
  person's corrected words. A candidate measured against another adapter than the one in force now is not compared.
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
- Rule 3 of page 00, a LIMIT: an adapter's version is the person's highest version and one. The settle job runs on the
  home machine alone, so one machine numbers; a settle called by hand on a second machine could number a version
  twice. Not built: a version keyed by its run.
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
(`ClipKeepArgs { audio, media_type, microphone, length_ms }` -> `ClipKept { clip, split, bytes }`); a host fills
`asr.runtime.decode` (`DecodeAsked` -> `Decoded`) and `asr.runtime.describe` (`()` -> `RuntimeDescribed`).

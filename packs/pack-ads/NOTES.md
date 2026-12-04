# pack-ads: notes (first build and its two mend runs, Sat 5 Dec 2026)

- **Lines of Rust**: 263 of code (`src/lib.rs` 62, `src/declaration.rs` 55, `src/forms.rs` 146), 520 of tests
  (`src/tests.rs` 138, `tests/ads/` 382). Old code it stands for: none (brief section 3: no old code). The first mend
  run took 41 lines of code out (the rules nothing called) and added the four doors of the result rows; the second
  added the creative's three readers (`platform()`, `brief()`, `hook()`), the outside-edit door of sentence 3 and the
  positive control of sentence 6.
- **Check**: `cargo check -p pack-ads` after a one-line edit: 2.75, 2.63, 2.57 s (three runs on the build host of the
  second mend run; the first mend run measured 0.16 s on its machine).
- **Tests**: `python3 -I tools/test_change.py pack-ads`: 16 passed, 0 failed, 0 ignored, 1.4 s after a warm build.

The pack has NO body (`// CHOICE[ADS-1]`): a declaration, three kinds of Memory's, eight files, the forms its
writers write. It names `core-pack-api` and nothing else of the core. It declares no verb, key, job, hook, port,
request, effect, sealed format, word or Grant asked.

## The gate (brief, section 6)
The two Record kinds (`ads.result`, `ads.reference`) CAN be written today: the core's `memory.put_record` takes any
declared Record kind of a pack. Only the Claim kind `ads.creative` meets the door `gate.row_of_a_packs_kind`. So
each sentence below is split into the half a test proves and the half that waits for the core.

| # | sentence | result | test or need |
|---|---|---|---|
| 1 | installs with no body; kinds and files in the catalogue, pinned by hash; no row, no job | PASSED | `the_pack_installs_with_no_body_its_kinds_and_files_in_the_catalogue_pinned_by_hash_and_writes_no_row_and_arms_no_job` |
| 2 | skills found by `skills`; an upgrade shows the new text; a removal takes the skills, rows stay | NOT PASSED | G14 |
| 3 | an agent makes three variants with a draft claim each; a person approves one; an outside edit is a new version | NOT PASSED for its claim halves; the outside-edit half PASSED | CORE-WRITES-PACK-ROWS (the draft claims and the approval); `an_edit_made_outside_is_a_new_version_of_the_artifact_and_the_first_is_still_read` (`artifacts.upload` with the file's id: a new version made against the first; the first still read as it was) |
| 4 | results from two platforms keep their own definitions; no row or read holds a total | PASSED (the rows; the writer unguarded: ADS-RESULT-WRITER, G139) | `two_results_from_two_platforms_with_unlike_definitions_are_two_rows_each_keeping_its_own_and_no_row_or_read_holds_a_total`: two stored rows, each with its own fields; the core's read gives those two; no stored row holds the sum of any of the four numbers (spend, impressions, clicks, events); `ads.compare` is no verb |
| 5 | after a close, a reopen and a tick claims and results read the same, and nothing ran | HALF: the results PASSED; the claims NOT PASSED | `after_a_close_a_reopen_and_a_tick_the_results_read_the_same_and_nothing_of_this_pack_ran` (the stored rows byte for byte and the core's read, before and after); CORE-WRITES-PACK-ROWS |
| 6 | a second reader with no power at the artifact's place sees no creative and no result | HALF: no result PASSED; no creative NOT PASSED | `a_second_reader_with_no_power_at_the_artifacts_place_sees_no_result` (a member of another place, at the studio and at his own place, by kind and by key; the Owner sees both; the positive control: the same reader is given a result put at his own place, by kind and by key); CORE-WRITES-PACK-ROWS |
| 7 | erase the artifact: its claim and its results go in the erase's commit | HALF: the results PASSED; the claim NOT PASSED | `erase_the_artifact_and_its_results_go_in_the_erases_commit_and_no_row_keeps_their_numbers` (the one receipt names both; no stored row keeps a number; it fails when a result does not name the artifact in `written_from`); CORE-WRITES-PACK-ROWS |
| 8 | no effect reached: nothing published, nothing spent; no other loss reached | PASSED | `no_effect_is_reached_so_nothing_is_published_or_spent_and_no_other_loss_is_reached` |

The doors' own rows in the tests of 4 to 7 are put by the Owner, stored as Human (the vault admits him for Memory's
write; no Grant by hand; sentence 4's test asserts the stored class), each naming the artifact in `written_from`. A
connector's row would be stored as `Outside`. The comparison would leave these rows out; sentences 4 to 7 do not
depend on the writer.

Ready for sentence 2 (passes nothing of it): `each_skill_file_reads_in_the_form_skills_reads_under_its_folders_name`
reads each shipped `SKILL.md` with the reader of `pack-skills` (a landed pack, a dev-dependency).

One PROTOTYPE, which passes no sentence:
`prototype_the_cores_memory_verb_refuses_an_owners_ads_creative_claim_on_his_artifact_today`: the Owner uploads a
file with `artifacts.upload`, then states a draft `ads.creative` claim on it with the core's `memory.state_claim`; the
Gate refuses it `gate.row_of_a_packs_kind` (CLAIM-KIND-DOOR) and no row of the kind stands. That is what the core's
writer of a bodyless pack's rows must open, for this kind only.

The four every pack owes (guide, part 6): installed with no step by hand (sentence 1); close, reopen, tick (sentence
5, the results); a second reader (sentence 6, the results); an erase (sentence 7, the results; the pack has no body
to switch off). The creative's half of each waits for CORE-WRITES-PACK-ROWS.

## Old lines
| piece | old lines | new lines |
|---|---|---|
| declaration, forms, files | 0 (no old code; a script outside the engine is not ported, brief section 3) | 242 of Rust, 8 text files |

## Writers, and what stays after an erase
- `ads.creative`: a Claim in `memory.claim`; subject the artifact's entity; `written_from = [artifact]`. The claim's key
  starts with the artifact's id: the artifact's ERASE takes it. A plain delete of the artifact through the core's
  verb is refused while such a claim stands (`gate.row_of_a_packs_kind`).
- `ads.result`: a Record; the writer OWES `written_from = [artifact, creative claim]` (the artifact's alone while no
  claim can be written): an erase of either takes it in its own commit (proved for the artifact, sentence 7). A
  result that does not name the artifact is not reached by its erase.
- ADS-RESULT-WRITER: a result's writer is NOT guarded. Whoever holds Memory's write at the place can put an
  `ads.result` with any numbers; no code of a bodyless pack can stop it. Memory stores a writer's id and class
  (`Human`, `Agent`, `Outside`, `Core` or `Machine`); the Gate stores a pack or a machine acting as itself as
  `Outside`. The comparison leaves out a result whose stored writer is `Human` or `Agent`; among the others today's
  store cannot tell the platform's connector from another pack or a machine: that guard is the core's writer
  admission for a kind (G139), and until it lands a result is believed no further than its writer's class goes.
  The test `the_rule_for_believing_a_result_stands_in_the_same_words_in_every_text_and_none_promises_more` holds
  these words in definitions/kinds.md, the skill `ads-comparison`, PACK.md, this file, src/forms.rs and src/lib.rs.
- `ads.reference`: a Record; `written_from = [the kept picture's artifact]`: the picture's erase takes it; an erase
  of the reference takes it alone.
- Nothing of this pack stays after an erase: it has no table of its own. Its catalogue row is the core's.
- The three kinds go with their lineage and archive mark alike (`erased_with`).
- `CHOICE ADS-5` (named in `definitions/kinds.md`; not one of the brief's choices, a ruling of this build): a
  creative's `approved` is believed only from a claim a PERSON wrote (the writer class Memory stored from the Gate's
  proof). It is TEXT in `definitions/kinds.md` and the skill `ads-comparison`: no code of a bodyless pack keeps it.
  The core's writer must store an agent as an agent, or the rule is void: said in CORE-CHANGE-REQUESTS.md.
- ADS-I1, the rule of a total, is TEXT in `definitions/kinds.md` and the skill `ads-comparison`; the later read
  `ads.compare` keeps it in code.
- `// CHOICE[ADS-2]` no spend cap of its own; `// CHOICE[ADS-3]` approval before a run is the connector's mode at
  Check-in; CHOICE ADS-4 a reference holds no number (text in `definitions/kinds.md`).

## Not done, with the reason
- The claim halves of sentence 3 and the creative's half of 5, 6 and 7: no act can write a CLAIM of this pack
  today (CORE-WRITES-PACK-ROWS). The two Record kinds can be written (sentences 4 to 7, the results). Sentence 2: G14.
- The guard of a result's writer: G139 (ADS-RESULT-WRITER above).
- `ads.compare` and the filler of `experiment.target`: a later body with a brief of its own (G1). The rules it will
  keep (ADS-I1, ADS-5, the writer of a result) are text in `definitions/kinds.md`; the code goes with that body.
- No stand-in of a platform: no connector to an ad platform exists, and this pack sends nothing.

## Names others lean on
NAMES.md in the job folder (the three kinds with every field and type, the files' paths, what each writer owes).
The Rust names: `pack_ads::kinds::{CREATIVE, RESULT, REFERENCE}`, `pack_ads::forms::{Creative (made by
`Creative::new`, which refuses an unreadable one; read by `state()`, `platform()`, `brief()`, `hook()`),
CreativeState, CREATIVE_PREDICATE, creative_fields, result_fields}`, `pack_ads::FILES`. The fields of `ads.reference` are text in `definitions/kinds.md`.

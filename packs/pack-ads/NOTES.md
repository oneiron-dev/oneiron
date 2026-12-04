# pack-ads: notes of the first build (Sat 5 Dec 2026)

- **Lines of Rust**: 283 of code (`src/lib.rs` 58, `src/declaration.rs` 55, `src/forms.rs` 170), 355 of tests
  (`src/tests.rs` 133, `tests/ads/` 222). Old code it stands for: none (brief section 3: no old code).
- **Check**: `cargo check -p pack-ads` after a one-line edit: 0.16 s (median of three, `tools/crate_seconds.sh`, on the
  builders' machine under a load near 90); the workspace's check after it 0.32 s.
- **Tests**: 1.46 s (`crate_seconds.sh`); `python3 -I tools/test_change.py pack-ads`: 16 passed, 0 failed, 0
  ignored, 1.6 s after a warm build.

The pack has NO body (`// CHOICE[ADS-1]`): a declaration, three kinds of Memory's, eight files, pure forms. It
names `core-pack-api` and nothing else of the core. It declares no verb, key, job, hook, port, request, effect,
sealed format, word or Grant asked.

## The gate (brief, section 6)
| # | sentence | result | test or need |
|---|---|---|---|
| 1 | installs with no body; kinds and files in the catalogue, pinned by hash; no row, no job | PASSED | `the_pack_installs_with_no_body_its_kinds_and_files_in_the_catalogue_pinned_by_hash_and_writes_no_row_and_arms_no_job` |
| 2 | skills found by `skills`; an upgrade shows the new text; a removal takes the skills, rows stay | NOT PASSED | G14 |
| 3 | an agent makes three variants with a draft claim each; a person approves one; an outside edit is a new version | NOT PASSED | CORE-WRITES-PACK-ROWS |
| 4 | results from two platforms keep their own definitions; no row or read holds a total | PART: the declaration's part PASSED; the rows NOT PASSED | `each_result_keeps_its_own_definitions_and_no_kind_field_or_read_of_this_pack_holds_a_total` (+ properties in `src/tests.rs`: a total only where all five definitions are given and match); CORE-WRITES-PACK-ROWS, G139 |
| 5 | after a close, a reopen and a tick claims and results read the same, and nothing ran | PART: the pack's part PASSED; the rows NOT PASSED | `after_a_close_a_reopen_and_a_tick_nothing_of_this_pack_ran_and_nothing_is_owed`; CORE-WRITES-PACK-ROWS |
| 6 | a second reader with no power at the artifact's place sees no creative and no result | NOT PASSED | CORE-WRITES-PACK-ROWS |
| 7 | erase the artifact: its claim and its results go in the erase's commit | NOT PASSED | CORE-WRITES-PACK-ROWS (results also G139) |
| 8 | no effect reached: nothing published, nothing spent; no other loss reached | PASSED | `no_effect_is_reached_so_nothing_is_published_or_spent_and_no_other_loss_is_reached` |

Ready for sentence 2 (passes nothing of it): `each_skill_file_reads_in_the_form_skills_reads_under_its_folders_name`
reads each shipped `SKILL.md` with the reader of `pack-skills` (a landed pack, a dev-dependency).

One PROTOTYPE, which passes no sentence:
`prototype_the_cores_memory_verb_refuses_an_owners_ads_creative_claim_on_his_artifact_today`: the Owner uploads a
file with `artifacts.upload`, then states a draft `ads.creative` claim on it with the core's `memory.state_claim`; the
Gate refuses it `gate.row_of_a_packs_kind` (CLAIM-KIND-DOOR) and no row of the kind stands. That is what the core's
writer of a bodyless pack's rows must open, for this kind only.

The four every pack owes (guide, part 6): installed with no step by hand (sentence 1); close, reopen, tick (sentence
5, the pack's part); a second reader (sentence 6: no row exists to hide yet, NOT PASSED); an erase with the body off
(sentence 7: no row exists to erase yet, NOT PASSED; the pack has no body to switch off).

## Old lines
| piece | old lines | new lines |
|---|---|---|
| declaration, forms, files | 0 (no old code; a script outside the engine is not ported, brief section 3) | 283 of Rust, 8 text files |

## Writers, and what stays after an erase
- `ads.creative`: a Claim in `memory.claim`; subject the artifact's entity; `written_from = [artifact]`. The claim's key
  starts with the artifact's id: the artifact's ERASE takes it. A plain delete of the artifact through the core's
  verb is refused while such a claim stands (`gate.row_of_a_packs_kind`).
- `ads.result`: a Record; `written_from = [artifact, creative claim]`: an erase of either takes it (lineage, archive mark).
- `ads.reference`: a Record; `written_from = [the kept picture's artifact]`: the picture's erase takes it; an erase
  of the reference takes it alone.
- Nothing of this pack stays after an erase: it has no table of its own. Its catalogue row is the core's.
- `// CHOICE[ADS-5]`: a creative's `approved` is believed only from a claim a PERSON wrote (the writer class Memory
  stored from the Gate's proof). The core's writer must store an agent as an agent, or the rule is void: said in
  CORE-CHANGE-REQUESTS.md beside CORE-WRITES-PACK-ROWS.
- `// CHOICE[ADS-2]` no spend cap of its own; `// CHOICE[ADS-3]` approval before a run is the connector's mode at
  Check-in; `// CHOICE[ADS-4]` a reference holds no number (a property in `src/tests.rs`).

## Not done, with the reason
- Sentences 2, 3, 6, 7 and the rows of 4 and 5: they need rows, and no act can write a row of this pack today
  (CORE-WRITES-PACK-ROWS; G139 for the connectors; G14 for the skills).
- `ads.compare` and the filler of `experiment.target`: a later body with a brief of its own (G1). The rule
  `ads.compare` will keep is here already as a pure function with properties: `forms::total_allowed`.
- No stand-in of a platform: no connector to an ad platform exists, and this pack sends nothing.

## Names others lean on
NAMES.md in the job folder (the three kinds with every field and type, the files' paths, what each writer owes).
The Rust names: `pack_ads::kinds::{CREATIVE, RESULT, REFERENCE}`, `pack_ads::forms::{Creative, CreativeState,
CREATIVE_PREDICATE, creative_fields, result_fields, reference_fields, Definitions, total_allowed}`, `pack_ads::FILES`.

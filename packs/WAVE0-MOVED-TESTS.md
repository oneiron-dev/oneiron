# Wave 0 tests for W0-1

Parent commit before removal for **every entry**: `f4ee7d75216a89d9b138d9ccd37e15cf74f37484`.
Lift the originals from this Engine commit into `oneiron-hub-staging`, not from
current core. Set `path` to an original path below and use `git show f4ee7d75216a89d9b138d9ccd37e15cf74f37484:"$path"`
for each file and its supporting modules. Each row names the original test,
including tests whose core-only part still runs under the same name.

| Source crate | Wave-0 hub pack(s) | Original path | Test function |
| --- | --- | --- | --- |
| `pack-agent-dispatch` | `pack-critic-review` | `packs/pack-agent-dispatch/tests/runs/critic.rs` | `critic_spawn_args_bytes_and_child_id_match_dispatch` |
| `pack-code-mode` | `pack-code-history`, `pack-git-bridge` | `packs/pack-code-mode/tests/code_mode/owner_sovereign.rs` | `owner_sovereign` |
| `pack-model-wire` | `pack-agent-voices` | `packs/pack-model-wire/tests/model_wire/cloner_doors.rs` | `a_make_the_provider_refuses_after_the_commit_is_told_not_done_and_the_voice_can_be_made_again` |
| `pack-model-wire` | `pack-agent-voices` | `packs/pack-model-wire/tests/model_wire/cloner_doors.rs` | `a_deputys_drop_is_asked_as_a_delete_and_after_the_yes_deletes_the_voice_once_and_removes_no_other_row` |
| `pack-model-wire` | `pack-agent-voices` | `packs/pack-model-wire/tests/model_wire/cloner_doors.rs` | `cartesias_make_look_and_drop_name_its_version_and_the_look_settles_the_voice_still_making` |
| `pack-model-wire` | `pack-agent-voices` | `packs/pack-model-wire/tests/model_wire/port_forms.rs` | `the_cloners_forms_are_named_as_the_offering_pack_names_them` |
| `pack-program` | `pack-build-cache` | `packs/pack-program/tests/a_kept_jobs_end.rs` | `an_end_told_again_after_a_stop_wakes_the_starter_once` |
| `pack-program` | `pack-build-cache` | `packs/pack-program/tests/a_kept_jobs_end.rs` | `what_an_end_asks_the_owner_for_is_done_at_his_yes` |
| `pack-seat-endpoint` | `pack-persona` | `packs/pack-seat-endpoint/src/tests.rs` | `the_kit_this_seat_asks_and_reads_is_personas_kit_byte_for_byte` |
| `pack-seat-endpoint` | `pack-persona` | `packs/pack-seat-endpoint/tests/seat_endpoint/gate.rs` | `a_definition_with_a_persona_hole_is_sent_its_agents_kit_as_a_second_system_part_of_the_one_request` |
| `pack-seat-endpoint` | `pack-persona` | `packs/pack-seat-endpoint/tests/seat_endpoint/gate.rs` | `a_hosted_endpoint_is_handed_the_owners_words_about_the_agent` |
| `pack-source-import` | `pack-mail` | `packs/pack-source-import/tests/real_vault/gate.rs` | `with_a_task_pack_and_a_mail_pack_installed_a_task_and_a_send_found_in_a_history_make_no_task_arm_no_job_and_send_nothing` |
| `pack-typed-judgments` | `pack-standing-questions` | `packs/pack-typed-judgments/tests/typed_judgments/real_standing_questions.rs` | `the_fit_job_reads_the_real_standq_labels_and_with_no_label_writes_no_fit` |
| `forms-agent-voices` | `pack-agent-voices` | `packs/forms-agent-voices/tests/kept_bytes.rs` | `kept_bytes_read_and_write_the_same` |
| `forms-code-verification` | `pack-code-verification` | `packs/forms-code-verification/tests/kept_bytes.rs` | `kept_bytes_read_and_write_the_same` |
| `forms-task-types` | `pack-task-types` | `packs/forms-task-types/tests/kept_bytes.rs` | `kept_bytes_read_and_write_the_same` |
| `forms-tools` | `pack-tool-connectors` | `packs/forms-tools/tests/kept_bytes.rs` | `kept_bytes_read_and_write_the_same` |
| `forms-typed-judgments` | `pack-standing-questions` | `packs/forms-typed-judgments/tests/kept_bytes.rs` | `kept_bytes_read_and_write_the_same` |

## What to lift with the tests

- Dispatch: the critic spawn key, argument and reply bytes. Core still checks child ID derivation.
- Code mode: `owner_sovereign` needs both repository registration and Git, including `owner_call` and `oid`.
  Core retains the program and sealed-row checks.
- Model wire: take both complete modules, including the provider fixtures. `cloner_doors` uses `caller::home`.
- Program: use the original `Home` and `Input` for the changed-input replay and the approved cache store and hit.
  Core still tests the starter's wake on replay and approval without cache inputs.
- Seat endpoint: take `packs/pack-seat-endpoint/tests/seat_endpoint/stand_ins.rs` from the same commit for
  the real persona installation. The gate tests need the standing claim and case helpers. The byte comparison
  uses `same_bytes` and `id` in `src/tests.rs`. Core tests kit delivery with a local stand-in.
- Source import: the original installs mail alongside tasks and distinguishes scheduled fetch from a send.
  Core retains tasks and checks for no task or mail activity.
- Typed judgments: take the real `standq.labels` fit-job module.
- Forms: use each crate's `kept_bytes.tsv` and `packs/kept_bytes.rs`. For typed judgments, move only the
  standing-questions comparisons (including `LabelRow`); the typed-judgments comparisons remain in core.

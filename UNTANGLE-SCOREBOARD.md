# Untangle scoreboard

At `bee55bbaf6`, the branch has removed **73,018 test lines (8.61%)** and **21,568 production and other Rust lines** since `6bc42dd2fb`. Net change across tracked Rust is **94.586 KLOC removed**. The target is 45–55% fewer test lines.

Beyond Rust, the diff totals +930 Lean lines, +216 Python lines and +145 other text lines, excluding this scoreboard. The net change across all those files is **-93,295 lines**.

| Area | Prod before | Prod now | Test before | Test now | Test lines cut | Test attributes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| leaves | 29,981 | 28,895 | 12,310 | 8,306 | 4,004 | 206 → 160 |
| core | 334,197 | 324,436 | 319,331 | 268,061 | 51,270 | 3,331 → 3,280 |
| packs | 310,233 | 304,982 | 218,038 | 205,066 | 12,972 | 3,695 → 3,622 |
| hosts | 202,288 | 199,561 | 234,104 | 235,888 | -1,784 | 2,385 → 2,390 |
| proofs | 0 | 0 | 36,883 | 36,398 | 485 | 108 → 108 |
| components | 42,063 | 39,516 | 25,670 | 19,421 | 6,249 | 438 → 285 |
| import | 2,758 | 2,562 | 1,742 | 1,920 | -178 | 46 → 46 |
| tools | 0 | 0 | 43 | 43 | 0 | 0 → 0 |
| workspace-hack | 1 | 1 | 0 | 0 | 0 | 0 → 0 |
| **All Rust** | 921,521 | 899,953 | 848,121 | 775,103 | 73,018 | 10,209 → 9,891 |

## Verification in progress

At 07:10 UTC the working tree, including uncommitted changes, had 630,020 test lines and 894,464 other Rust lines. This would cut 218,101 test lines and 27,057 other lines. Some drafts failed runtime checks. Only committed changes count in the tables.

| Wave | Change | Evidence |
| --- | --- | --- |
| Leaves | CUDA unifies architecture checks. Driver and toolchain refusals now use real failing calls instead of source scans. The analyzer and temporal reader share parsing and lookup logic. Crypto shares wire checks. The keystore shares publication and erasure paths. | The original suites ran on macOS. The CUDA replacement passed eight checks including every BF16 bit pattern. Differential runs matched on 7,488 analyzer inputs and 5,000 temporal texts. |
| Core | Entity edits share authorization, machine state has one fold, and schedule eligibility has one decision path. The value types share framing, name lookup, wire visitors and restriction rules. | The original package tests passed. The new property suites are being tested separately. |
| Gate integration | The seven test binaries each share one lab. This removes 76 repeated lab inclusions and consolidates reopen, pairing and signing paths. | All 438 active cases passed on macOS with six pre-existing ignores. All 444 names and ignore states match the base. |
| Guard verification | A moved test can be found by its exact qualified name in a unique suite. A dedicated Cargo profile keeps mutation artifacts out of ordinary builds. | The synthetic workspace caught three consecutive breaks and rejected ambiguous and ineffective cases. An ordinary test passed after each repeat. |
| First pack changes | Storage preview and moves use the same policy. Alarms and watches share one settlement path. Linux scope shares input decoding and journal observations. | Original package suites passed. The storage pass had 70 tests, the Linux scope pass had 17. |
| Neon | Each backend uses the same quantized layouts and aliases. Sampling streams the room state, and score passes share matrix bounds. | The original full-feature Mac run had 494 passes and 21 ignored cases. The structural pass had 498 passes and 21 ignored cases including doctests in the Cargo log. |
| Base properties | Framed identifiers now use laws and exhaustive small-domain checks. | The base and derive selection passed 33 tests. |
| Gate | Admission, call evidence, cleanup and reviewer attribution now flow through shared paths. Gate Read reuses its staged reads and the same rules for standing, check-in and disclosure. | All 552 active Gate tests and 234 active Gate Read tests passed. Two and seven cases respectively stayed ignored. The Gate documentation rerun succeeded after serializing builds that share a target directory. |
| Data and authority | Replica uses one version join for incoming rows, images and archive approval. Grant uses one projection of historical evidence. Check-in shares proofs and veto handling. | 212 Replica tests and 191 Grant and Check-in tests passed. Grant and Check-in now pass all 187 rewritten cases. Replica passes 207. |
| GPU jobs | Admission shares protocol validation with detached checks and model forms share one definition. | All 228 prior tests passed. Four independent comparisons covered serialized bytes, tags, defaults and refusals. |
| Parser and wire tests | The existing proptest dependency supports shrinking. Parser and framing laws replace repeated examples while public wire examples remain independent. | The revised leaf-crypto suite passed 69 tests and kept its manual generator ignored. All 32 protected selectors retained their prior run or ignore state. |
| Pack CLI and forms | Board and Notes use shared lookups for reads and edits. Extraction and consolidation share evidence checks. | The first 30-pack run had 2,792 passes, one ignore, four CLI failures from the missing program and four interrupted documentation targets. With a binary built from the same tree, all 487 tests across the seven selected packs passed, including the four CLI cases. These totals overlap. |
| Keystore and Secret | Secret shares writer preparation, JSON spans and session persistence. | All 245 original Secret tests passed. The revised tests are under review. |
| Neon child crates | Four child crates share checks for layout, dimensions, replay and device parity. Tests went from 7,463 to 4,909 lines. | Default and full-feature runs each passed 98 tests. Both manual tests passed in separate runs. Apple Silicon startup matched all 34 reference choices. |
| Core rewrites | Run checks recovery, closed spans and replay using stored observations. Schedule uses one retry rule. Temporal parsing uses shrinking laws. | In the second group, 2,174 tests passed, 74 failed and 15 stayed ignored. Failures affected Gate, Gate Read, Machine and the Pack API. Test setup fixes are being rerun. Temporal also passed 65,536 generated cases per law. |
| Shared Rust declarations | The test selector now finds sibling crates that compile the same source. Separate Rust type identities and public names remain available. | All 50 selector self-checks passed. Seven workspace probes included the nested GPU order fixture used by Home, three shared forms, agent helpers, an ordinary Gate source and recall embeddings. |
| Neon index | A release comparison exercised four seeds and 552 vaults. | All 756,000 exact lookups matched the independent index across 318,384 engine steps and 53,363 updates. |
| macOS host diagnostics | A Linux process session now has an explicit test fixture on Mac. Home also checks the installed clock's platform refusal. A separate listener fix checks the macOS socket record when the native socket option is unavailable. | The ten session scenarios passed against the fixed snapshot. A full run is pending. The second snapshot's program stamp covers all 2,041 distinct Rust and build inputs from Cargo. |

| Native builds | The Apple listener reads the native socket state. A short Unix path and a concurrent reader keep local fixtures within Darwin limits. | The locked Mac check of all workspace targets passed at 07:11 UTC. All 28 automatic update and live-swap tests passed. Three resumed Home deliveries and their 16 related checks passed. |
| Neon and training | Repeated backend test matrices now use one independent oracle per operation. | Neon passed 333 tests with all features and 263 by default. The 21 and 13 ignored tests respectively are excluded. Four separate manual comparisons passed, including a million LZ4 cases. The standalone CPU training suite passed twice, 13 of 13 each time. |
| Host proofs | Setup shares executable provenance, device and seat fixtures. | The original host proof selection passed 59 tests with five pre-existing ignores. The built program's stamp covered all 2,041 Cargo inputs. |
| Gate and pack test rewrites | Shared setup now handles admitted callers, public replies and exact receipts. | The third core group passed 2,288 tests, failed 40 and ignored 26. The second pack group passed 3,062, failed 28 and ignored two. Corrected fixtures are under test. Group counts overlap with earlier results. |

### Guard evidence

The base checker finds 680 valid edit locations. A second heading in the consolidation pack hid two more. Merging the headings brings the list to 682 valid locations in 75 crates. Sixteen base guard references point to tests now in shared binaries. Two point to absent crates. Of the 1,032 non-documentation trial names, 469 are absent and three match only unrelated paths at the base. Source comparison against all 1,885 protected selectors found no new losses at this checkpoint.

On macOS, 37 of 38 guards across rows, declarations, machines, projects, schedules and lines caught three successive breaks at `5f261c9`. A project refactor introduced another `None` before the intended one, making the broken build fail to compile. Commit `3b04e2e` bound the edit to the non-convergence return. The correct guard then passed on plain code and failed on all three breaks. A second run of this guard at `10904cc` also caught all three breaks. These checks cover the tested revisions only.

At `635cec7`, all 58 guards across Replica, Memory, Setting and Scope each caught three faulty runs after a successful unmodified run. These were structural pass checks. A subsequent review found a missing edge case in how Replica handles a malformed companion holder. The corrected implementation passed all 207 active tests. Its mutation replay remains separate. At `54d8441` the Run guard for an unconfirmed attempt passed on ordinary code and caught three injected breaks.

### Linux proof replay

The pinned Anneal fork is `3271719cf1c85ee5730dc9a7789bfcfa999d080b`. Rust capture requires Linux. Each control must reach Lean and fail its audit. A compile failure, timeout or missing input is inconclusive.

| Committed work | Verified scope | Negative controls rejected |
| --- | --- | ---: |
| [Authority](tools/price_proof/AUTHORITY.md) | All 13 decision projections match their historical bytes after updating eight stale source pins and extraction ranges. | 27 of 27 |
| [Publication stamp](tools/price_proof/wave6/stamp/Spec.lean) | Six combinations of taint state and publication policy, including unconditional refusal for live taint. | 4 of 4 |
| [Keystore](leaves/leaf-keystore/tests/presence_mir/Spec.lean) | Wall and monotonic clocks must both stay inside the presence window. The selected predicate preserves caller memory. | 2 of 2 |
| [PIN wait](leaves/leaf-keystore/tests/pin_wait_mir/Spec.lean) | The first of two countdowns to reach the 15-minute deadline ends the wait. A clock that moves backwards gets a full window. | 2 of 2 |
| [Schedule retry](core/core-schedule/tests/retry_mir/Spec.lean) | Capped doubling for all 32-bit failure counts and 64-bit initial delays and caps, including overflow. | 2 of 2 |
| [Job stop](hosts/job-unit/tests/stop_mir/Spec.lean) | Across all 64-bit grace periods, the positive timeout and three bounded margins account for the full budget, including the one-millisecond minimum. | 3 of 3 |

The five further isolated trials cover tensor extent, nearest-even rounding, renewal deadlines, HTTP deletion evidence and model training cost. Committed-source comparisons are pending. The proposed Wave 8 repair matched all 14 historical projections. Lean verified those units and rejected 31 of 31 controls. Reconciliation with the final Gate files is pending. The proofs cover only their named functions or projections.

### Platform inventory

The base Engine has 9,613 eligible registrations on Apple Silicon macOS, including 38 ignored, and 9,881 on x86-64 Linux, including 36 ignored. Neon and the 13-test CPU training recipe use separate Cargo workspaces. The named platform inventory below records exclusions until final test logs are available.

## Changes by crate

The table includes crates with committed Rust changes. A negative cut means the test suite grew. The totals above include unchanged crates and all protected paths.

| Crate or path | Prod before | Prod now | Test before | Test now | Test lines cut | Test attributes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `components/neon-decode` | 39,665 | 37,118 | 25,670 | 19,421 | 6,249 | 438 → 285 |
| `core/core-base` | 1,267 | 1,231 | 717 | 531 | 186 | 27 → 24 |
| `core/core-base-derive` | 411 | 387 | 0 | 0 | 0 | 0 → 0 |
| `core/core-checkin` | 6,264 | 6,095 | 6,132 | 3,425 | 2,707 | 94 → 90 |
| `core/core-decls` | 2,767 | 2,719 | 669 | 569 | 100 | 29 → 27 |
| `core/core-gate` | 112,648 | 108,815 | 87,535 | 60,938 | 26,597 | 548 → 543 |
| `core/core-gate-bodies` | 27,332 | 26,515 | 20,417 | 20,436 | -19 | 195 → 195 |
| `core/core-gate-read` | 33,214 | 30,990 | 37,989 | 38,117 | -128 | 238 → 238 |
| `core/core-gate-tests` | 11 | 11 | 57,445 | 57,067 | 378 | 444 → 444 |
| `core/core-grant` | 10,401 | 10,352 | 7,758 | 5,666 | 2,092 | 97 → 97 |
| `core/core-line` | 1,996 | 1,965 | 1,343 | 1,087 | 256 | 40 → 40 |
| `core/core-machine` | 4,613 | 4,430 | 2,796 | 1,992 | 804 | 62 → 54 |
| `core/core-memory` | 24,931 | 24,462 | 17,808 | 17,808 | 0 | 235 → 235 |
| `core/core-pack` | 6,720 | 6,451 | 7,284 | 5,948 | 1,336 | 141 → 143 |
| `core/core-pack-api` | 12,540 | 12,440 | 4,248 | 2,084 | 2,164 | 66 → 56 |
| `core/core-people` | 5,149 | 5,088 | 2,689 | 1,969 | 720 | 63 → 61 |
| `core/core-project` | 2,708 | 2,666 | 2,060 | 1,433 | 627 | 48 → 43 |
| `core/core-replica` | 16,677 | 15,756 | 20,538 | 11,230 | 9,308 | 212 → 207 |
| `core/core-rows` | 5,336 | 5,326 | 1,319 | 1,008 | 311 | 46 → 40 |
| `core/core-run` | 5,858 | 5,830 | 2,387 | 1,964 | 423 | 55 → 56 |
| `core/core-schedule` | 2,083 | 2,063 | 921 | 841 | 80 | 34 → 35 |
| `core/core-scope` | 5,585 | 5,513 | 3,830 | 2,964 | 866 | 86 → 85 |
| `core/core-secret` | 15,722 | 15,502 | 13,041 | 13,040 | 1 | 245 → 245 |
| `core/core-setting` | 6,437 | 6,352 | 6,942 | 4,701 | 2,241 | 105 → 104 |
| `core/core-vault` | 2,664 | 2,614 | 1,135 | 915 | 220 | 35 → 32 |
| `hosts` | 0 | 107 | 0 | 76 | -76 | 0 → 0 |
| `hosts/built-from` | 537 | 536 | 0 | 0 | 0 | 0 → 0 |
| `hosts/home` | 18,415 | 17,163 | 104,025 | 105,513 | -1,488 | 811 → 815 |
| `hosts/job-unit` | 3,045 | 2,767 | 4,310 | 4,376 | -66 | 40 → 40 |
| `hosts/node` | 145,472 | 144,169 | 101,960 | 102,114 | -154 | 1,214 → 1,215 |
| `import/old` | 2,758 | 2,562 | 1,742 | 1,920 | -178 | 46 → 46 |
| `leaves/leaf-analyzer` | 4,765 | 4,351 | 921 | 692 | 229 | 18 → 11 |
| `leaves/leaf-crypto` | 11,687 | 11,654 | 6,094 | 4,352 | 1,742 | 70 → 70 |
| `leaves/leaf-cuda` | 1,553 | 1,531 | 427 | 190 | 237 | 11 → 8 |
| `leaves/leaf-fixed-shape-runtime` | 5,482 | 5,022 | 602 | 602 | 0 | 10 → 10 |
| `leaves/leaf-keystore` | 5,471 | 5,288 | 3,899 | 2,239 | 1,660 | 85 → 53 |
| `leaves/leaf-temporal` | 1,023 | 1,049 | 367 | 231 | 136 | 12 → 8 |
| `packs` | 0 | 1,048 | 219 | 753 | -534 | 0 → 0 |
| `packs/forms-board` | 271 | 274 | 46 | 46 | 0 | 1 → 1 |
| `packs/forms-model-call` | 1,201 | 1,042 | 918 | 498 | 420 | 8 → 8 |
| `packs/forms-recall-ranking` | 1,136 | 1,137 | 176 | 215 | -39 | 3 → 4 |
| `packs/forms-tasks` | 1,119 | 1,119 | 310 | 288 | 22 | 6 → 6 |
| `packs/forms-themes` | 438 | 438 | 135 | 117 | 18 | 5 → 4 |
| `packs/pack-agent-definitions` | 6,349 | 6,286 | 4,526 | 4,526 | 0 | 56 → 56 |
| `packs/pack-agent-dispatch` | 5,645 | 5,305 | 10,888 | 11,006 | -118 | 62 → 62 |
| `packs/pack-agent-loop` | 5,590 | 5,513 | 4,943 | 4,943 | 0 | 75 → 75 |
| `packs/pack-app-runtime` | 1,384 | 1,387 | 460 | 440 | 20 | 7 → 7 |
| `packs/pack-budget-presets` | 1,543 | 1,524 | 1,835 | 1,207 | 628 | 31 → 28 |
| `packs/pack-claim-extraction` | 5,620 | 5,517 | 4,546 | 4,546 | 0 | 73 → 73 |
| `packs/pack-code-mode` | 4,490 | 4,402 | 3,582 | 2,648 | 934 | 80 → 67 |
| `packs/pack-context-board` | 6,839 | 6,789 | 4,812 | 4,812 | 0 | 88 → 88 |
| `packs/pack-context-folding` | 8,497 | 8,340 | 3,606 | 3,606 | 0 | 88 → 88 |
| `packs/pack-document-editing` | 5,577 | 5,482 | 4,068 | 3,394 | 674 | 74 → 66 |
| `packs/pack-entity-resolution` | 2,521 | 2,484 | 2,504 | 2,504 | 0 | 44 → 44 |
| `packs/pack-experiment-loop` | 10,535 | 10,431 | 4,422 | 4,422 | 0 | 93 → 93 |
| `packs/pack-gpu-jobs` | 30,727 | 30,409 | 22,828 | 22,828 | 0 | 228 → 228 |
| `packs/pack-grant-slate` | 1,717 | 1,706 | 577 | 530 | 47 | 22 → 20 |
| `packs/pack-hubs` | 4,483 | 4,497 | 2,429 | 1,778 | 651 | 65 → 58 |
| `packs/pack-lane-economy` | 5,132 | 4,998 | 1,331 | 1,331 | 0 | 42 → 42 |
| `packs/pack-lens` | 15,281 | 15,020 | 6,342 | 6,344 | -2 | 121 → 121 |
| `packs/pack-linux-scope` | 711 | 697 | 1,610 | 907 | 703 | 17 → 12 |
| `packs/pack-memory-consolidation` | 4,492 | 4,413 | 3,352 | 3,352 | 0 | 80 → 80 |
| `packs/pack-model-library` | 1,905 | 1,909 | 1,490 | 1,490 | 0 | 24 → 24 |
| `packs/pack-model-routing` | 5,738 | 5,453 | 6,143 | 6,143 | 0 | 122 → 122 |
| `packs/pack-model-training` | 17,624 | 17,583 | 8,111 | 7,895 | 216 | 99 → 99 |
| `packs/pack-model-wire` | 9,312 | 9,115 | 5,796 | 5,796 | 0 | 144 → 144 |
| `packs/pack-notes` | 6,886 | 6,735 | 6,899 | 6,899 | 0 | 111 → 111 |
| `packs/pack-personal-asr` | 2,562 | 2,586 | 1,424 | 1,424 | 0 | 38 → 38 |
| `packs/pack-program` | 6,696 | 6,681 | 2,997 | 2,347 | 650 | 38 → 32 |
| `packs/pack-recall-graph` | 4,222 | 3,256 | 1,138 | 1,145 | -7 | 31 → 31 |
| `packs/pack-recall-physics` | 3,385 | 2,470 | 919 | 926 | -7 | 27 → 27 |
| `packs/pack-recall-ranking` | 16,233 | 16,075 | 16,185 | 16,278 | -93 | 358 → 358 |
| `packs/pack-rented-machine-providers` | 5,194 | 5,105 | 2,893 | 2,154 | 739 | 33 → 33 |
| `packs/pack-room-participation` | 4,674 | 4,535 | 4,767 | 3,085 | 1,682 | 81 → 78 |
| `packs/pack-sandbox-runner` | 2,838 | 2,816 | 2,154 | 1,365 | 789 | 51 → 46 |
| `packs/pack-seat-attach` | 1,632 | 1,609 | 1,134 | 1,134 | 0 | 29 → 29 |
| `packs/pack-seat-endpoint` | 676 | 632 | 1,311 | 804 | 507 | 26 → 20 |
| `packs/pack-skills` | 5,529 | 5,417 | 5,180 | 4,213 | 967 | 102 → 98 |
| `packs/pack-source-import` | 18,092 | 17,936 | 7,667 | 7,670 | -3 | 132 → 132 |
| `packs/pack-storage-tiers` | 1,678 | 1,607 | 4,177 | 2,495 | 1,682 | 70 → 53 |
| `packs/pack-tagging` | 2,348 | 2,349 | 1,290 | 995 | 295 | 27 → 26 |
| `packs/pack-tasks` | 8,980 | 8,921 | 4,444 | 4,444 | 0 | 80 → 80 |
| `packs/pack-themes` | 1,547 | 1,274 | 1,503 | 1,503 | 0 | 25 → 25 |
| `packs/pack-timers` | 1,584 | 1,489 | 2,740 | 2,740 | 0 | 19 → 19 |
| `packs/pack-typed-judgments` | 2,751 | 2,599 | 1,620 | 1,620 | 0 | 52 → 52 |
| `packs/pack-vault-federation` | 4,812 | 4,535 | 5,711 | 3,580 | 2,131 | 71 → 78 |
| `proofs/proofs-home-all` | 0 | 0 | 113 | 91 | 22 | 0 → 0 |
| `proofs/proofs-host` | 0 | 0 | 27,458 | 26,995 | 463 | 64 → 64 |

## How to read the counts

Each snapshot counts newlines in every tracked `*.rs` blob. The base has 3,803 files and 1,769,642 lines. The brief's rounded estimate used a different inventory. The same rules apply at both revisions.

* Start with the test spans and test modules identified by `tools/rust_workspace.py`, per member. Count standalone `#[test]` functions as well. Include integration suites, `*_tests.rs`, proof harnesses under `proofs/`, shared declaration, recall and kept-byte tests, and the opened-items compile probe.
* The production column includes benchmarks, examples and build scripts. When an integration test includes a production module by path, count its own test spans, without charging the entire implementation to tests.
* Count literal `#[test]` attributes after masking comments and strings. Test registrations vary by platform, features, macros, repeated module imports and doctests. Runtime pass counts are separate.
* A passing list check validates a guard's edit location. It does not demonstrate that the mutation failed its expected test. An ignored, filtered, unsupported or unexecuted case never contributes to passed tests.


<details>
<summary>Named tests unavailable on Apple Silicon macOS</summary>

At `6bc42dd2fbba`, these named registrations cannot run on Apple Silicon macOS. Linux status comes only from supplied logs. A guard tag identifies a documented check, without implying its mutation was tested.

## Workspace Linux targets (276)

### `host-home` · `src/lib.rs` · Linux x86-64 unobserved

- `native::lead_files::tests::the_git_child_inherits_no_environment_from_this_process`
- `native::opening::tests::a_done_read_whose_receipt_names_another_actor_is_not_the_builders`
- `native::opening::tests::a_framed_start_is_taken_on_its_own_receipt_alone`
- `native::opening::tests::program_edits_show_the_payload_without_naming_a_verb`
- `native::ports::tests::begin_step_returns_stop_immediately_when_proof_fails_after_hold`
- `native::ports::tests::hands_made_leaves_step_unresolved_on_kept_receipt_missing_and_applies_definite_refusal`
- `native::resident::tests::a_resident_still_holding_a_vault_wide_grant_is_not_proved_over_its_grants`
- `native::tests::a_plan_takes_one_object_with_one_text_and_no_extra_fields`
- `native::tests::a_turn_is_opened_at_a_prompt_door`
- `native::tests::a_zero_reply_cap_leaves_the_quarter_window_limit_in_force`
- `native::tests::an_edit_keeps_both_texts_and_only_belongs_to_the_edit_phase`
- `native::tests::an_observation_keeps_the_longest_whole_character_prefix`
- `native::tests::delete_file_and_edit_batch_keep_more_only_in_the_edit_phase`
- `native::tests::native_multifile_c6_action_decode_keeps_edit_and_create_in_edit_phase_with_more_flag`
- `native::tests::try_unstopped_short_circuits_on_first_fallen_stop`
- `native::tests::web_looks_keep_their_verb_names_and_postcard_bytes`

### `host-home` · `tests/all/main.rs` · Linux x86-64 unobserved

- `a_made_answer_its_taker_never_hears::a_lost_word_leaves_the_turn_whole_and_its_entry_goes_first_from_the_bound`
- `a_made_answer_its_taker_never_hears::after_the_takers_word_the_host_keeps_no_entry_for_the_call`
- `a_made_answer_its_taker_never_hears::another_key_telling_the_same_call_is_refused_and_its_word_lets_nothing_go`
- `a_made_answer_its_taker_never_hears::losing_one_reply_of_a_look_and_the_native_turn`
- `a_made_answer_its_taker_never_hears::losing_the_ticks_run_before_the_look_and_the_native_turn`
- `a_made_answer_its_taker_never_hears::losing_three_replies_of_looks_in_a_row_and_the_native_turn`
- `a_made_answer_its_taker_never_hears::native::lead_files::tests::the_git_child_inherits_no_environment_from_this_process`
- `a_made_answer_its_taker_never_hears::native::opening::tests::a_done_read_whose_receipt_names_another_actor_is_not_the_builders`
- `a_made_answer_its_taker_never_hears::native::opening::tests::a_framed_start_is_taken_on_its_own_receipt_alone`
- `a_made_answer_its_taker_never_hears::native::opening::tests::program_edits_show_the_payload_without_naming_a_verb`
- `a_made_answer_its_taker_never_hears::native::ports::tests::begin_step_returns_stop_immediately_when_proof_fails_after_hold`
- `a_made_answer_its_taker_never_hears::native::ports::tests::hands_made_leaves_step_unresolved_on_kept_receipt_missing_and_applies_definite_refusal`
- `a_made_answer_its_taker_never_hears::native::resident::tests::a_resident_still_holding_a_vault_wide_grant_is_not_proved_over_its_grants`
- `a_made_answer_its_taker_never_hears::native::tests::a_plan_takes_one_object_with_one_text_and_no_extra_fields`
- `a_made_answer_its_taker_never_hears::native::tests::a_turn_is_opened_at_a_prompt_door`
- `a_made_answer_its_taker_never_hears::native::tests::a_zero_reply_cap_leaves_the_quarter_window_limit_in_force`
- `a_made_answer_its_taker_never_hears::native::tests::an_edit_keeps_both_texts_and_only_belongs_to_the_edit_phase`
- `a_made_answer_its_taker_never_hears::native::tests::an_observation_keeps_the_longest_whole_character_prefix`
- `a_made_answer_its_taker_never_hears::native::tests::delete_file_and_edit_batch_keep_more_only_in_the_edit_phase`
- `a_made_answer_its_taker_never_hears::native::tests::native_multifile_c6_action_decode_keeps_edit_and_create_in_edit_phase_with_more_flag`
- `a_made_answer_its_taker_never_hears::native::tests::try_unstopped_short_circuits_on_first_fallen_stop`
- `a_made_answer_its_taker_never_hears::native::tests::web_looks_keep_their_verb_names_and_postcard_bytes`
- `a_residents_clock_takes_its_wakes_from_its_inbox::a_clock_stopped_between_take_and_start_starts_one_turn_in_all`
- `a_residents_clock_takes_its_wakes_from_its_inbox::a_door_outage_does_not_end_the_inbox_clock_and_later_wakes_still_run`
- `a_residents_clock_takes_its_wakes_from_its_inbox::a_kept_jobs_end_starts_a_turn`
- `a_residents_clock_takes_its_wakes_from_its_inbox::a_paused_resident_starts_nothing_and_keeps_its_wakes`
- `a_residents_clock_takes_its_wakes_from_its_inbox::a_resident_named_in_another_projects_room_starts_one_turn_with_that_thread`
- `a_residents_clock_takes_its_wakes_from_its_inbox::a_retired_or_unreadable_bound_definition_takes_nothing_without_exiting`
- `a_residents_clock_takes_its_wakes_from_its_inbox::a_stop_after_start_before_release_still_runs_the_taken_batch_once`
- `a_residents_clock_takes_its_wakes_from_its_inbox::a_timer_of_its_own_starts_a_turn`
- `a_residents_clock_takes_its_wakes_from_its_inbox::an_ask_in_its_own_room_arrives_through_dispatch`
- `a_residents_clock_takes_its_wakes_from_its_inbox::an_inbox_boxed_refusal_holds_the_batch_until_reset_and_runs_it_once`
- `a_residents_clock_takes_its_wakes_from_its_inbox::an_unreadable_wake_is_skipped_without_starving_later_wakes`
- `a_residents_clock_takes_its_wakes_from_its_inbox::both_hooks_resume_the_fixed_session_and_answer_the_shown_thread`
- `a_residents_clock_takes_its_wakes_from_its_inbox::two_wakes_during_a_turn_come_together_oldest_first_and_once`
- `a_silent_door_holds_a_native_turn_and_does_not_end_it::native::ports::tests::begin_step_returns_stop_immediately_when_proof_fails_after_hold`
- `a_silent_door_holds_a_native_turn_and_does_not_end_it::native::ports::tests::hands_made_leaves_step_unresolved_on_kept_receipt_missing_and_applies_definite_refusal`
- `a_silent_door_holds_a_native_turn_and_does_not_end_it::native::tests::try_unstopped_short_circuits_on_first_fallen_stop`
- `a_turns_end_names_what_ended_it::a_door_silent_past_the_lease_ends_naming_the_lease`
- `a_turns_end_names_what_ended_it::a_heard_pause_ends_with_its_own_word`
- `a_turns_end_names_what_ended_it::native::lead_files::tests::the_git_child_inherits_no_environment_from_this_process`
- `a_turns_end_names_what_ended_it::native::opening::tests::a_done_read_whose_receipt_names_another_actor_is_not_the_builders`
- `a_turns_end_names_what_ended_it::native::opening::tests::a_framed_start_is_taken_on_its_own_receipt_alone`
- `a_turns_end_names_what_ended_it::native::opening::tests::program_edits_show_the_payload_without_naming_a_verb`
- `a_turns_end_names_what_ended_it::native::ports::tests::begin_step_returns_stop_immediately_when_proof_fails_after_hold`
- `a_turns_end_names_what_ended_it::native::ports::tests::hands_made_leaves_step_unresolved_on_kept_receipt_missing_and_applies_definite_refusal`
- `a_turns_end_names_what_ended_it::native::resident::tests::a_resident_still_holding_a_vault_wide_grant_is_not_proved_over_its_grants`
- `a_turns_end_names_what_ended_it::native::tests::a_plan_takes_one_object_with_one_text_and_no_extra_fields`
- `a_turns_end_names_what_ended_it::native::tests::a_turn_is_opened_at_a_prompt_door`
- `a_turns_end_names_what_ended_it::native::tests::a_zero_reply_cap_leaves_the_quarter_window_limit_in_force`
- `a_turns_end_names_what_ended_it::native::tests::an_edit_keeps_both_texts_and_only_belongs_to_the_edit_phase`
- `a_turns_end_names_what_ended_it::native::tests::an_observation_keeps_the_longest_whole_character_prefix`
- `a_turns_end_names_what_ended_it::native::tests::delete_file_and_edit_batch_keep_more_only_in_the_edit_phase`
- `a_turns_end_names_what_ended_it::native::tests::native_multifile_c6_action_decode_keeps_edit_and_create_in_edit_phase_with_more_flag`
- `a_turns_end_names_what_ended_it::native::tests::try_unstopped_short_circuits_on_first_fallen_stop`
- `a_turns_end_names_what_ended_it::native::tests::web_looks_keep_their_verb_names_and_postcard_bytes`
- `a_turns_end_names_what_ended_it::the_deadline_ends_with_its_own_word`
- `a_turns_end_names_what_ended_it::the_hosts_stop_ends_with_its_own_word`
- `a_turns_end_names_what_ended_it::the_units_end_during_a_tool_step_ends_with_unit_ended`
- `a_turns_end_names_what_ended_it::the_units_end_ends_with_its_own_word`
- `host_device_worker_talk::a_cancelled_talk_is_released_on_its_socket_and_keeps_no_text` [requires `WIRE_DIR`]
- `host_device_worker_talk::a_recorded_talk_is_answered_by_its_finals_content_and_receipted_by_its_worker` [requires `WIRE_DIR`]
- `host_device_worker_talk::a_stream_that_is_not_exact_or_ends_without_its_message_is_a_named_failure`
- `host_device_worker_talk::a_tampered_tree_built_worker_is_refused_against_its_build_record` [requires `NEON_DEVICE_WORKER`]
- `host_device_worker_talk::an_unknown_model_falls_through_to_the_next_offer_of_the_same_worker` [requires `WIRE_DIR`]
- `host_device_worker_talk::local_inference_pack_activates_and_reports_ready_through_gate`
- `host_device_worker_talk::the_locked_build_itself_answers_about_a_model_it_loaded` [requires `NEON_DEVICE_WORKER`]
- `host_device_worker_talk::the_locked_build_itself_serves_qwen35_tiny_chat_json` [requires `NEON_DEVICE_WORKER`]
- `host_device_worker_talk::the_locked_build_itself_serves_qwen35_utf8_split_streamed_and_non_streamed` [requires `NEON_DEVICE_WORKER`]
- `native_action::native_builder_blank_say_leaves_phase_unchanged_without_parking_turn`
- `native_builder_program::a_call_out_of_order_is_refused_and_its_program_goes_on`
- `native_builder_program::a_check_outlasts_the_program_that_started_it`
- `native_builder_program::a_model_of_this_machine_thinks_only_where_the_definition_says_so`
- `native_builder_program::a_red_check_is_mended_by_the_next_program`
- `native_builder_program::native::lead_files::tests::the_git_child_inherits_no_environment_from_this_process`
- `native_builder_program::native::opening::tests::a_done_read_whose_receipt_names_another_actor_is_not_the_builders`
- `native_builder_program::native::opening::tests::a_framed_start_is_taken_on_its_own_receipt_alone`
- `native_builder_program::native::opening::tests::program_edits_show_the_payload_without_naming_a_verb`
- `native_builder_program::native::ports::tests::begin_step_returns_stop_immediately_when_proof_fails_after_hold`
- `native_builder_program::native::ports::tests::hands_made_leaves_step_unresolved_on_kept_receipt_missing_and_applies_definite_refusal`
- `native_builder_program::native::resident::tests::a_resident_still_holding_a_vault_wide_grant_is_not_proved_over_its_grants`
- `native_builder_program::native::tests::a_plan_takes_one_object_with_one_text_and_no_extra_fields`
- `native_builder_program::native::tests::a_turn_is_opened_at_a_prompt_door`
- `native_builder_program::native::tests::a_zero_reply_cap_leaves_the_quarter_window_limit_in_force`
- `native_builder_program::native::tests::an_edit_keeps_both_texts_and_only_belongs_to_the_edit_phase`
- `native_builder_program::native::tests::an_observation_keeps_the_longest_whole_character_prefix`
- `native_builder_program::native::tests::delete_file_and_edit_batch_keep_more_only_in_the_edit_phase`
- `native_builder_program::native::tests::native_multifile_c6_action_decode_keeps_edit_and_create_in_edit_phase_with_more_flag`
- `native_builder_program::native::tests::try_unstopped_short_circuits_on_first_fallen_stop`
- `native_builder_program::native::tests::web_looks_keep_their_verb_names_and_postcard_bytes`
- `native_builder_program::one_reply_builds_and_the_next_one_closes_as_a_menu_does`
- `native_builder_program::thoughts_and_acts_handed_back_start_nothing`
- `native_lead_program::a_held_act_is_the_programs_to_catch`
- `native_lead_program::a_lead_that_may_run_no_program_is_not_woken`
- `native_lead_program::a_program_can_order_nothing_else`
- `native_lead_program::a_question_takes_one_ask_where_it_took_six`
- `native_lead_program::a_refused_act_is_the_programs_to_catch`
- `native_lead_program::a_reply_that_is_no_program_starts_nothing`
- `native_lead_program::a_ruling_by_program_carries_the_day_of_its_act`
- `native_lead_program::a_second_reply_is_refused`
- `native_lead_program::a_turn_that_another_ended_is_not_ended_again`
- `native_lead_program::a_turn_that_waits_is_parked_and_nothing_is_made_twice`
- `native_lead_program::native::lead_files::tests::the_git_child_inherits_no_environment_from_this_process`
- `native_lead_program::native::opening::tests::a_done_read_whose_receipt_names_another_actor_is_not_the_builders`
- `native_lead_program::native::opening::tests::a_framed_start_is_taken_on_its_own_receipt_alone`
- `native_lead_program::native::opening::tests::program_edits_show_the_payload_without_naming_a_verb`
- `native_lead_program::native::ports::tests::begin_step_returns_stop_immediately_when_proof_fails_after_hold`
- `native_lead_program::native::ports::tests::hands_made_leaves_step_unresolved_on_kept_receipt_missing_and_applies_definite_refusal`
- `native_lead_program::native::resident::tests::a_resident_still_holding_a_vault_wide_grant_is_not_proved_over_its_grants`
- `native_lead_program::native::tests::a_plan_takes_one_object_with_one_text_and_no_extra_fields`
- `native_lead_program::native::tests::a_turn_is_opened_at_a_prompt_door`
- `native_lead_program::native::tests::a_zero_reply_cap_leaves_the_quarter_window_limit_in_force`
- `native_lead_program::native::tests::an_edit_keeps_both_texts_and_only_belongs_to_the_edit_phase`
- `native_lead_program::native::tests::an_observation_keeps_the_longest_whole_character_prefix`
- `native_lead_program::native::tests::delete_file_and_edit_batch_keep_more_only_in_the_edit_phase`
- `native_lead_program::native::tests::native_multifile_c6_action_decode_keeps_edit_and_create_in_edit_phase_with_more_flag`
- `native_lead_program::native::tests::try_unstopped_short_circuits_on_first_fallen_stop`
- `native_lead_program::native::tests::web_looks_keep_their_verb_names_and_postcard_bytes`
- `native_lead_program::one_fenced_block_runs_and_what_it_hands_back_starts_nothing`
- `native_lead_program::one_program_reads_rules_orders_and_speaks`
- `native_lead_program::the_same_ruling_on_two_days_is_two_notes_and_twice_on_one_day_is_one`
- `native_program_step::a_caught_refusal_is_the_programs_to_tell`
- `native_program_step::a_line_is_three_dials_of_two_words_each`
- `native_program_step::a_long_journal_is_told_by_its_newest_calls`
- `native_program_step::a_program_hands_back_its_acts_or_an_answer`
- `native_program_step::a_program_is_handed_what_its_definition_names`
- `native_program_step::a_program_that_ends_early_or_ends_its_turn_says_so`
- `native_program_step::a_program_whose_host_was_lost_is_not_run_again`
- `native_program_step::a_reply_reads_speaks_and_writes_as_one_program`
- `native_program_step::a_reply_that_is_no_program_starts_nothing`
- `native_program_step::a_settled_call_is_told_in_plain_words`
- `native_program_step::an_uncaught_refusal_ends_the_program_and_names_the_calls_that_stand`
- `native_program_step::each_ask_is_a_step_of_its_own_whatever_it_is_handed`
- `native_program_step::lead_files::tests::the_git_child_inherits_no_environment_from_this_process`
- `native_program_step::ports::tests::begin_step_returns_stop_immediately_when_proof_fails_after_hold`
- `native_program_step::ports::tests::hands_made_leaves_step_unresolved_on_kept_receipt_missing_and_applies_definite_refusal`
- `native_program_step::resident::tests::a_resident_still_holding_a_vault_wide_grant_is_not_proved_over_its_grants`
- `train_paired_result::testing_run_with_erased_part_can_exit_and_discard`
- `train_paired_result::train_paired_result`
- `train_winning_seat::train_winning_seat`

### `host-home` · `tests/native_pair.rs` · Linux x86-64 unobserved

- `native::ports::tests::begin_step_returns_stop_immediately_when_proof_fails_after_hold`
- `native::ports::tests::hands_made_leaves_step_unresolved_on_kept_receipt_missing_and_applies_definite_refusal`
- `native::tests::try_unstopped_short_circuits_on_first_fallen_stop`

### `host-node` · `src/lib.rs` · Linux x86-64 unobserved

- `child::linux::tests::a_sealed_copy_can_be_neither_written_nor_resized` [guard]
- `child::native::linux::tests::a_socket_peer_outside_the_guests_namespace_is_refused` [guard]
- `child::native::linux::tests::rights_headers_decode_at_unaligned_offsets_and_skip_padding`
- `child::native::tests::on_linux::linux_io_helpers_return_revoked_when_peer_close_wakes_poll`
- `child::native::tests::on_linux::spec_and_build_validation_refuse_with_contract_words`
- `clock::boxed_turn::company::tests::a_lead_runs_code_mode_at_its_own_place_only`
- `clock::boxed_turn::company::tests::a_mount_overlapping_a_private_path_is_refused` [guard]
- `clock::boxed_turn::company::tests::company_tools_selector_matches_allowlist`
- `clock::boxed_turn::tests::a_refusal_needs_both_sides`
- `clock::boxed_turn::tests::a_refusal_needs_the_workspace_as_it_was`
- `clock::boxed_turn::tests::only_a_refused_input_runs_again`
- `clock::clock_macos_boot_id_helper_prefers_session_uuid_and_falls_back_to_boottime`
- `clock::definition::tests::a_boxed_lead_is_not_ready_for_a_model_its_kit_is_not_for`
- `clock::definition::tests::a_cross_world_lane_reads_only_at_home_and_takes_only_in_the_room`
- `clock::definition::tests::a_definition_that_cannot_run_is_found_before_any_take`
- `clock::definition::tests::a_held_input_keeps_an_entry_of_its_own_list`
- `clock::definition::tests::a_held_input_runs_again_from_the_definition_alone`
- `clock::definition::tests::a_project_lane_can_see_its_home_definition_or_fall_back_to_a_home_read`
- `clock::definition::tests::a_take_samples_the_definition_as_it_stands_on_its_own_line`
- `clock::definition::tests::a_win_runs_from_one_whole_list`
- `clock::definition::tests::a_win_without_its_definition_is_stopped_before_it_runs`
- `clock::definition::tests::an_answer_to_anything_else_is_no_sample`
- `clock::definition::tests::antigravity_house_with_bound_definition_and_secondary_room_skips_boxed_attached`
- `clock::entry_tests::read_profile_validates_entries_strictly`
- `clock::entry_tests::resolve_entry_covers_all_list_and_legacy_cases`
- `clock::guard::tests::house_guard_keeps_host_pid_ns_and_kills_detached_grandchild`
- `clock::handoff::intent::tests::a_loaded_intent_whose_person_destination_is_not_the_handler_is_refused` [guard]
- `clock::handoff::intent::tests::only_the_bound_receipt_can_finish_an_uncertain_send`
- `clock::handoff::job::tests::a_job_end_report_for_another_request_is_not_delivered` [guard]
- `clock::handoff::peer::tests::user_namespace_ancestors_are_not_socket_parents`
- `clock::handoff::projection::tests::a_closed_handoff_retries_only_under_the_original_route_marked_risky` [guard]
- `clock::harness_hold_serde_and_profile_validation`
- `clock::hold_defect_tests::a_door_silent_before_exec_release_records_silent_not_stopped`
- `clock::hold_defect_tests::a_host_stop_and_a_deadline_before_exec_release_end_with_their_own_words`
- `clock::hold_defect_tests::a_house_hears_that_its_wake_stands_that_it_ended_or_nothing`
- `clock::hold_defect_tests::a_house_turn_that_was_stopped_ends_with_what_stopped_it`
- `clock::hold_defect_tests::a_native_permission_lives_on_slow_answers_holds_in_silence_and_resumes`
- `clock::hold_defect_tests::an_answer_counts_from_the_date_of_its_receipt`
- `clock::hold_defect_tests::an_inbox_clock_hears_bad_proof_as_nothing_and_real_refusal_as_ended`
- `clock::hold_defect_tests::clock_thread_stop_target_selection_handles_thread_trunk_and_reply_in_thread`
- `clock::hold_defect_tests::clock_thread_stop_wake_deserializes_turns_and_stop_turn_and_defaults`
- `clock::hold_defect_tests::denied_release_after_persisted_start_records_stopped_before_run`
- `clock::hold_defect_tests::malformed_quiet_answers_fail_closed_and_do_not_renew_watch`
- `clock::hold_defect_tests::missing_provisioning_records_block_installed_admission_and_take`
- `clock::hold_defect_tests::pre_lane_mixed_journal_splits_cleanly_preserving_both_lanes_history_and_limits`
- `clock::hold_defect_tests::read_profile_checks_every_world_of_a_room_set`
- `clock::hold_defect_tests::read_profile_requires_a_whole_world_home_and_explicit_cross_world_lane`
- `clock::hold_defect_tests::runner_marks_inherited_descriptors_close_on_exec` [guard]
- `clock::hold_defect_tests::split_retries_on_either_side_of_the_world_rewrite_keep_late_native_receipts`
- `clock::hold_defect_tests::take_stop_fix_hold_bare_stop_racing_model_entry_wake_is_kept_and_resolved`
- `clock::hold_defect_tests::take_stop_fix_hold_transport_error_and_mismatch_recover_without_killing_clock`
- `clock::hold_defect_tests::two_residents_and_two_forks_in_same_world_hold_distinct_execution_lane_locks`
- `clock::lanes::tests::a_lane_that_ends_waits_longer_each_time_and_at_most_five_minutes`
- `clock::lanes::tests::a_models_first_word_is_its_answer`
- `clock::lanes::tests::admit_bounded_evicts_oldest_entries_beyond_cap`
- `clock::lanes::tests::decide_deadline_is_an_absolute_unix_ms_timestamp_in_the_future`
- `clock::lanes::tests::decide_reads_the_room_but_tries_the_leads_model_at_home_first`
- `clock::lanes::tests::gates_read_and_write_their_words`
- `clock::lanes::tests::membership_asks_each_named_world_once_and_keeps_the_first_active_room`
- `clock::lanes::tests::only_a_lane_in_another_world_marks_its_profile_all_worlds`
- `clock::lanes::tests::only_failure_of_the_primary_world_loses_the_membership_read`
- `clock::lanes::tests::world_read_keep_initial_additional_world_failure_defers_unplaced_explicit_room`
- `clock::lanes::tests::world_read_keep_member_false_unplaced_explicit_room_queries_additional_world`
- `clock::lanes::tests::world_read_keep_primary_world_failure_after_success_retains_all_known_worlds`
- `clock::lanes::tests::world_read_keep_transient_additional_world_failure_preserves_rooms_and_places`
- `clock::macos_house_clock_profile_refused_before_taking_wake`
- `clock::native::tests::a_held_permission_is_renewed_only_by_a_word_after_the_lapse`
- `clock::native::tests::a_permission_keeps_what_ended_it_first`
- `clock::native::tests::a_turn_with_an_open_step_ends_as_unknown_alone`
- `clock::native::tests::an_assignment_built_by_another_person_is_not_accepted` [guard]
- `clock::native::tests::each_end_that_is_not_whole_is_kept_with_its_own_word`
- `clock::native::tests::grant_preflight_requires_role_free_standing_grants_at_place`
- `clock::native::tests::lease_mark_and_since_detect_every_hold_including_resumed_ones`
- `clock::native::tests::permission_state_obeys_liveness_and_revocation_laws`
- `clock::native::tests::permission_state_transitions_obey_hold_and_renewal_laws`
- `clock::record::clock_record_checksum_length_validation_and_roundtrip`
- `clock::record::inbox_refusal_and_stopped_before_run_preserve_batch_and_vault_owner`
- `clock::returns::tests::a_batch_led_by_the_owner_is_held_at_the_cap`
- `clock::returns::tests::a_hold_needs_both_a_counted_start_and_a_text_token`
- `clock::returns::tests::cap_is_per_suspension_not_per_token`
- `clock::returns::tests::only_local_intents_reopen_a_hold_until_completion`
- `clock::supervisor::tests::supervisor_directory_validation_lock_and_fingerprint_change`
- `outside::cache::tests::measuring_a_tree_with_a_mounted_volume_inside_refuses_it` [guard]
- `outside::job_journal::p30_nested_fenced_child_inherits_and_expands_parent_shell_slot_without_double_charge`
- `outside::native_stop::tests::drain_tracked_children_reaps_only_pidfd_bound_instance`
- `outside::native_stop::tests::tracked_host_pruning_and_reused_pid_replacement`
- `outside::process::tests::p30_multithreaded_wait_on_active_worker_is_not_misclassified_as_wedged`
- `typecheck::tests::landlock_allows_only_the_run_to_be_written_and_the_run_is_removed`

### `host-node` · `tests/clock_turn_guard.rs` · Linux x86-64 unobserved

- `guard::tests::house_guard_keeps_host_pid_ns_and_kills_detached_grandchild`

### `host-node` · `tests/host.rs` · Linux x86-64 unobserved

- `child::a_child_behind_the_landlock_fence_reads_writes_and_reaches_nothing_outside_it`
- `child::a_guest_is_never_started_behind_the_process_fence` [guard]
- `child::a_program_whose_bytes_are_not_its_pin_is_refused` [guard]
- `child::a_revoked_grant_starts_no_new_child` [guard]
- `child::a_step_past_its_time_or_its_bytes_ends_the_child`
- `child::an_answer_that_begins_with_no_fresh_tag_ends_the_child` [guard]
- `child::the_child_inherits_no_handle_and_no_environment_of_the_host` [guard]
- `child::the_organ_port_starts_a_declared_build_and_hands_over_its_lease`

### `host-node` · `tests/kit_services.rs` · Linux x86-64 unobserved

- `kit_piece`
- `no_escape_hides_a_denied_word`

### `host-node` · `tests/neon_channel.rs` · Linux x86-64 unobserved

- `concurrent_revoke_precedence_during_in_flight_recv_and_send`
- `observe_and_serve_under_linux_confinement_with_scm_rights_and_codec_v1`
- `pin_verification_before_both_observe_and_serve_refuses_tampering_and_restores_cleanly`
- `socket_mode_budget_overflow_and_reap_timeout_are_enforced_with_cleanup`

### `leaf-keystore` · `src/lib.rs` · Linux x86-64 unobserved

- `linux_tpm::command_client::tests::a_create_carries_the_auth_value_before_the_secret` [guard]
- `linux_tpm::command_client::tests::a_slots_create_carries_no_auth_value`
- `linux_tpm::command_client::tests::each_response_code_is_its_own_refusal`
- `linux_tpm::command_client::tests::only_a_slots_template_is_exempt_from_the_lockout_count` [guard]
- `linux_tpm::command_client::tests::the_recovery_interval_is_one_property_of_the_capability_answer`
- `linux_tpm::tests::a_file_of_one_kind_is_not_read_as_the_other`

### `leaf-keystore` · `tests/linux_tpm_auth_bound.rs` · Linux x86-64 unobserved

- `a_chip_that_gives_no_interval_answers_the_gates_wait`
- `a_replace_and_a_put_hold_the_key_directory_from_their_sweep_until_their_file_is_in_place`
- `a_software_tpm_opens_for_the_right_auth_value_counts_wrong_ones_and_locks_out` [ignored]
- `the_memory_tier_counts_wrong_auth_values_as_a_chip_does`
- `this_machines_tpm_opens_for_the_right_auth_value_and_counts_one_wrong_one` [ignored]

### `proofs-host` · `src/lib.rs` · Linux x86-64 unobserved

- `seats::clock::tests::an_item_handed_over_twice_is_heard_twice_and_fails_the_test_where_the_receiver_ends`
- `seats::clock::tests::clock_events_at_filters_by_kind_while_clock_journal_at_reads_all`
- `seats::clock::tests::taken_ends_skips_no_take_and_rejects_a_no_take_that_won`

## Workspace enabled outside macOS (10)

### `host-home` · `tests/all/main.rs` · Linux x86-64 unobserved

- `init_home::a_kit_is_never_told_to_a_file_or_to_nobody`
- `init_home::a_new_vault_tells_its_kit_once_and_a_run_again_changes_nothing`
- `init_home::a_preview_changes_no_startup_file_and_installs_all_the_rest`
- `init_home::every_place_is_local_and_inside_home`
- `init_home::new_shells_find_the_program_after_one_init_of_an_empty_home`
- `init_home::other_words_are_a_usage_error`
- `init_home::part_of_a_vault_is_refused_and_stays_as_it_is`
- `init_home::refuses_icloud_synced_desktop_and_documents_folders`
- `init_home::the_job_opens_the_vault_that_was_made_and_a_served_vault_is_kept`
- `init_home::vaults_share_one_program_and_explicit_places_win`

## Neon Linux targets (11)

### `neon-decode` · `src/lib.rs` · Linux x86-64 unobserved

- `transport::tests::a_frame_carrying_more_descriptors_than_the_room_is_refused`
- `transport::tests::index_descriptor_check_wants_a_sealed_read_only_file_of_the_named_length`
- `transport::tests::linux_region_needs_no_directory`
- `transport::tests::linux_regions_are_sealed_and_unsealed_files_are_refused`
- `transport::tests::model_descriptor_plain_file_on_a_memory_file_system_is_taken`
- `transport::tests::model_descriptor_sealable_and_unsealed_is_refused`
- `transport::tests::model_descriptor_that_can_never_be_sealed_is_taken`
- `transport::tests::model_descriptor_with_only_the_write_seal_is_refused`
- `transport::tests::model_descriptor_with_write_grow_and_shrink_seals_is_taken`
- `transport::tests::read_region_linux_refuses_a_length_under_the_region`
- `transport::tests::recv_hands_back_even_an_unsealed_descriptor_for_read_region_to_refuse`

## Neon optional Linux features (5)

### `neon-decode` · `src/lib.rs` · Linux x86-64 all features unobserved

- `index::zstd::tests::concatenated_and_skippable_frames_decode_as_zstd_decompress_takes_them`
- `index::zstd::tests::decodes_exactly_one_page_and_refuses_the_rest`

### `neon-decode` · `tests/exact_memory.rs` · Linux x86-64 all features unobserved

- `every_scope_as_one_packed_zstd_part`

### `neon-decode` · `tests/index_layout_vectors.rs` · Linux x86-64 all features unobserved

- `the_zstd_vectors_against_the_system_libzstd_at_level_1`

### `neon-decode` · `tests/keepsake.rs` · Linux x86-64 all features unobserved

- `sealed_memfd_execveat_observe_and_serve`

</details>

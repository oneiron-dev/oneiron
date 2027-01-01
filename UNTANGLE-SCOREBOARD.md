# Untangle scoreboard

At `1f8eeb194d`, the branch has removed **268,214 test lines (31.62%)** and **30,172 production and other Rust lines** since `6bc42dd2fb`. Net change across tracked Rust is **298.386 KLOC removed**. The target is 45–55% fewer test lines.

Beyond Rust, the diff totals +2,031 Lean lines, +219 Python lines and +29 other text lines, excluding this scoreboard. The net change across all those files is **-296,107 lines**.

| Area | Prod before | Prod now | Test before | Test now | Test lines cut | Test attributes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| leaves | 29,981 | 28,870 | 12,310 | 8,129 | 4,181 | 206 → 161 |
| core | 334,197 | 322,993 | 319,331 | 196,881 | 122,450 | 3,331 → 3,170 |
| packs | 310,233 | 302,817 | 218,038 | 159,408 | 58,630 | 3,695 → 3,216 |
| hosts | 202,288 | 194,695 | 234,104 | 165,485 | 68,619 | 2,385 → 2,022 |
| proofs | 0 | 0 | 36,883 | 29,265 | 7,618 | 108 → 104 |
| components | 42,063 | 39,413 | 25,670 | 19,181 | 6,489 | 438 → 278 |
| import | 2,758 | 2,560 | 1,742 | 1,515 | 227 | 46 → 37 |
| tools | 0 | 0 | 43 | 43 | 0 | 0 → 0 |
| workspace-hack | 1 | 1 | 0 | 0 | 0 | 0 → 0 |
| **All Rust** | 921,521 | 891,349 | 848,121 | 579,907 | 268,214 | 10,209 → 8,988 |

## Production changes

At `1f8eeb194de4`, the production and other Rust files have **23,699 fewer lines containing code**, 6,035 fewer comment-only lines and 438 fewer blank lines. The test reduction includes 223,229 lines containing code. The same source comparison found 1,703 fewer `if` expressions and 1,189 fewer `match` arms outside tests.

| Selected area | Code before | Code now | Code lines cut |
| --- | ---: | ---: | ---: |
| `hosts/node` | 125,095 | 121,076 | 4,019 |
| `core/core-gate` | 96,572 | 92,385 | 4,187 |
| `components/neon-decode` | 33,582 | 31,213 | 2,369 |
| `hosts/home` | 16,186 | 15,210 | 976 |
| `packs/pack-talk` | 21,150 | 20,167 | 983 |
| `core/core-replica` | 13,345 | 12,576 | 769 |

The split uses the same Rust test regions as the totals. A blank line has no non-whitespace bytes. On other lines the Rust syntax tree identifies comment spans. A line with any remaining code counts once, including a line with a trailing comment. Syntax counts are before macro expansion. They describe the source and do not measure runtime cost.

## Next pass for Nixi

Audit and narrow Rust exports after the current verification pass. This pass preserves the public surface. The source inventory at `1f8eeb194de4` found 32,269 reachable names across 128 packages, the same count as the base. This includes modules, methods, alternate paths and proof helpers. A name count alone cannot establish that anything is unused.

Start with `host-node` (1,716), `core-gate` (1,365), `core-pack-api` (1,202), `pack-gpu-jobs` (1,108), `core-memory` (1,064) and `proofs-host` (978). Group aliases by definition. Check downstream, feature-specific, generated and platform callers. Separate test-only exposure from supported public contracts. Prefer private or `pub(crate)` for proven internal details. Review breaking changes separately. Preserve CLI, wire, declaration, authority and refusal contracts.

Seven proof helpers each have just one identifier match in the workspace Rust source at `e532957d9702`. Check external callers before narrowing `Vault::{answer_power_ask_with_target,take_back_login}`, `Openings::{people_only,never_nested}`, `Home::with_flags`, `Build::allowing_line_raise` and `Machine::a_stored_body_holds`. The inventory is a starting point for review.

### Targeted reviews after the concurrent work lands

The hard fence contains **19,761 test lines** in this inventory. At `1f8eeb194de4`, another 81,786 lines would reach 350,000 test lines saved. Reaching 45% would take another 113,441. Most of the remaining work is ordinary fixture design in Node, Home and Gate. The numbers below measure scope. They do not estimate what can be safely deleted.

| Suggested owner | Scope at `70058be01d` | What to check |
| --- | --- | --- |
| Store | 12,328 test lines in `core/core-store/` | After the owner releases the fence, compare repeated setup across rounds. Keep durability and recovery checks. |
| Artifacts | 3,673 in the two artifacts packages | Check for repeated declaration and fixture setup. Keep schema, pin, private data and refusal checks. |
| HTTP | 3,304 in MCP HTTP and 456 in the Home HTTP door | Compare independent client and server coverage. Keep wire compatibility, authorization and explicit approval checks. |
| Proofs | Outside the fence, 3,914 in 12 files listed by [authority.paths](tools/price_proof/authority.paths) and 8,355 in other proof inputs | Start with `act_power.rs`, `run_cut.rs` and `tables.rs`. Verify the extracted bytes, replay on Linux and check the negative controls before accepting any changed pin. |
| Guard tooling | 1,885 tracked test names and 682 valid mutation locations | Names overlap with the file counts. Move callers, scripts and selectors together. Recheck the unmodified suite and its deliberate break. Reconcile already missing trial names separately. |

The Git backend file and the Home media cache path remain fenced. Neither adds measured test lines at this checkpoint. The reviews above were sent to Nixi for planning. This branch leaves the fence intact.

## Verification in progress

The tables count committed Rust only. Each run below covers the indicated selection at that point in development. Results overlap and cannot be summed. Full tests on the final Mac and Linux trees remain open.

| Wave | Change | Evidence |
| --- | --- | --- |
| Leaves | CUDA unifies architecture checks. Driver and toolchain refusals now use real failing calls instead of source scans. The analyzer and temporal reader share parsing and lookup logic. Crypto shares wire checks. The keystore shares publication and erasure paths. | The original suites ran on macOS. The CUDA replacement passed eight checks including every BF16 bit pattern. Differential runs matched on 7,488 analyzer inputs and 5,000 temporal texts. |
| Core | Entity edits share authorization, machine state has one fold, and schedule eligibility has one decision path. The value types share framing, name lookup, wire visitors and restriction rules. | The original package tests passed. The property suites have separate results below. |
| Gate integration | The seven test binaries each share one lab. This removes 76 repeated lab inclusions and consolidates reopen, pairing and signing paths. | All 438 active cases passed on macOS with six pre-existing ignores. All 444 names and ignore states match the base. |
| Guard verification | A moved test can be found by its exact qualified name in a unique suite. A dedicated Cargo profile keeps mutation artifacts out of ordinary builds. | The synthetic workspace caught three consecutive breaks and rejected ambiguous and ineffective cases. An ordinary test passed after each repeat. |
| First pack changes | Storage preview and moves use the same policy. Alarms and watches share one settlement path. Linux scope shares input decoding and journal observations. | Original package suites passed. The storage pass had 70 tests, the Linux scope pass had 17. |
| Neon | Each backend uses the same quantized layouts and aliases. Sampling streams the room state, and score passes share matrix bounds. | The original full-feature Mac run had 494 passes and 21 ignored cases. The structural pass had 498 passes and 21 ignored cases including doctests in the Cargo log. |
| Base properties | Framed identifiers now use laws and exhaustive small-domain checks. | The base and derive selection passed 33 tests. |
| Gate | Admission, call evidence, cleanup and reviewer attribution now flow through shared paths. Gate Read reuses its staged reads and the same rules for standing, check-in and disclosure. | All 552 active Gate tests and 234 active Gate Read tests passed. Two and seven cases respectively stayed ignored. The Gate documentation rerun succeeded after serializing builds that share a target directory. |
| Data and authority | Replica uses one version join for incoming rows, images and archive approval. Grant uses one projection of historical evidence. Check-in shares proofs and veto handling. | 212 Replica tests and 191 Grant and Check-in tests passed. Grant and Check-in now pass all 187 rewritten cases. Replica passes 207. |
| GPU jobs | Admission shares protocol validation with detached checks and model forms share one definition. | All 228 prior tests passed. Four independent comparisons covered serialized bytes, tags, defaults and refusals. |
| Parser and wire tests | These properties use the existing shrinking harness in `proptest`. No Hegel dependency was added. Parser and framing laws replace repeated examples while public wire examples remain independent. | The revised leaf-crypto suite passed 69 tests and kept its manual generator ignored. All 32 protected selectors retained their prior run or ignore state. |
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
| Core corrections | Gate receipts, checks at the door, projections and caller evidence now use shared setup. | The next locked core run passed 1,679 active tests and reported 16 existing ignores with zero failures. |
| Pack corrections | Dispatch uses the original model binding in its test pack. GPU estimates use separate clocks at both boundaries. Training checks a settled empty value. | The third pack run had 1,425 passes, three failures and two ignores before these fixes. Reruns pending. |
| Support and MCP | Talk exercises the same rooms through fewer test programs. MCP shares a managed issuer fixture. | The support group passed 2,007, failed nine and ignored eight. All 321 original Talk tests and three forms tests passed. Five of the failures were paths too long for Mac Unix sockets. The same MCP binary passed 157 of 157 with a short temp path. Memory and later MCP changes require fresh results. |
| Node | A single reader consumes frames concurrently with their producer. The test staging directory resolves the Mac temporary symlink before exercising symlink rejection. | A fresh pre-diet library run passed 733 of 735. Stage locking passed with a canonical temp path. The outer TLS carrier failed twice to join. The C integration suite passed 39 of 42. The company clock and both wake-definition scenarios timed out. |
| Mac build | Small suites now use the same clock, model and caller fixtures as their parent packs. | The all-targets locked Mac check passed with the new Node, Home, Talk and MCP suites. A Node code-generation comparison passed three tests. |
| Open Mac runs | The executable checks include sandbox, process and door constraints. | An earlier host-native-tools run failed nine tests in the Apple developer tool environment. Historical Home, Node and related pack runs also had failures. The superseded Node diagnostic failed 91 and ignored two, with one filter and an interrupted library binary. These are incomplete runs. No workspace pass is claimed. |
| Fixture reruns | A shared test helper now calculates bundle digests without a shell utility. Recall physics runs the ranking and stopword laws on the supplied records. | The eight-crate selection covering Memory, dispatch, GPU, model packs and MCP passed 1,036 active tests, with eight ignored. MCP changed during this run. Neon passed 223 with all features, with 19 ignored. All 17 recall-physics Gate tests passed. |
| Duplex and host checks | A public two-call connection test replaces a second private WebSocket harness. | Both implementations passed before removal. The Home process launch, Node journal lock and outer TLS tests also passed. The latest locked Mac check of all targets passed. The feature check found the same features on all 107 shared dependencies. |
| Home snapshot | The main suite exercises the real executable. | 595 passed and 28 failed on the earlier frozen snapshot. Follow-up work covers the remote proxy, schema, clock and seat fixtures, project settings, replication and provider metering. Linux process and Python requirements remain open. |
| Home and Node reruns | The Auto-follow test waits for a local commit before disconnecting for an offline read. Restore tests keep the exact pre-backup rows before the store closes. The RPC checks separate byte ranges and batch arguments from paging. | The first targeted selection passed 44 of 45. The next Node run passed 43 including the corrected restore case. A further Home selection passed 29 of 30, followed by five standalone passes and one Cargo pass for the remaining replication case. The locked all-targets check passed before the last two fixture corrections. A full rerun is pending. |
| Legacy imports | Public ZIP and signed-log fixtures cover bad entries and missing stamps together. | All 37 active tests passed. |
| API and transport | Default pack behavior, message framing, history and ticket filters use shared public fixtures. MCP changes cover OAuth and projections. | 224 active tests passed across the four packages. All 13 changed files matched both source snapshots. |
| Gate, Replica and packs | Gate reuses membership and traversal setups. Replica checks current and historical images together. Talk tests literal exchanges at the room boundary. Inference checks codecs at the peer. | The 12-package selection passed 2,058 tests with eight existing ignores. The 45 changed files matched both source snapshots. |
| Board and memory fixtures | The first run found incomplete fixture data in Notes, Memory and Board. The next run isolated forwarded child acknowledgments and a stale executable. | The second run passed 1,417 tests with 14 ignored. All six Memory and claim cases passed. Seven Board fork tests failed, then all eight passed after repair. The Board memory query still needs a fresh Home binary with the matching source stamp. |
| Gate and duplex | Proposal checks now live beside caller replay. Preview and reservation use the same quota checks. Active exchanges have one cleanup path. | Gate and Gate Tests passed 953 tests with eight ignored. A test-only import was corrected while the build ran. |
| Test dependencies | Removed 74 direct development dependencies across 43 crates. Other fixture changes added 16 across 11 crates. The branch has 58 fewer direct development dependencies overall. The store pilot also dropped an unused runtime dependency on Scope. | Cargo showed identical workspace package versions and enabled features for Apple Silicon macOS and x86-64 Linux. The locked all-targets check passed on macOS. |
| Search, GPU, Node and Talk | The seven refactors above removed 696 lines in 21 files. | The locked all-targets workspace check passed after each group of production changes. The runtime evidence below covers selected suites. |
| Node startup and Gate writes | Startup keeps replies with the task that produced them and renders a page once. Awaited and completed calls share journal evidence and write preconditions. | The functions fell from 1,313 to 837 lines and 958 to 796 lines. The files together shrank by 76 lines. The remaining difference moved to named helpers. |
| Node on macOS | Process inspection now shares buffer sizing and registration across its consumers. | One duplicate unsafe block was removed. The locked all-targets workspace check passed. |
| Node fixtures | JavaScript checks the original trap location and strict-mode overflow. Wasm updates only successful results. Socket tests use matching limits and check for an actual end of stream. The duplicate delivery test sends the original request. | The five failures in the wider library run passed together in three consecutive reruns. |
| Form pairs | One test helper pairs 164 same-name published forms with independent values in 12 packages. The direct declaration assertions in Lens and Document Editing stay separate. | All 18 selected tests passed. The inventory of literal and type pairs matched. |
| Private comments | Removed 147 comments that repeated the adjacent declarations. | The Rust syntax trees of all 96 files matched after comments were excluded. |
| Proof inputs | Restored the complete Gate Read types source required by Wave 8 after a fixture edit changed its digest. | All 16 file digests matched. The saved Linux results were checked again against the selected inputs. |
| Gate decisions | Nine approval paths use one constructor. Nested imports restore their caller’s evidence. Duplex cancellation, fallback and disconnect share one decision path. | The old and new approval functions agreed on 786,432 combinations of simulated owner, holder, pause and grant answers, including 245,760 refusals. The duplex comparison covered 440 transitions. |
| Memory and recall | Text folds merge deletions once. Exact and corrected searches use the same ranking logic. Context folding renders each output without a repeated search. | Extracted old and new functions agreed on 240,000 text folds, 33,824 search results from 4,832 queries and 8,802 context comparisons. These are differential checks. |
| Imports and reads | Source import indexes each ID once. Document and Lean project IDs no longer depend on Slack. Replica shares a restore plan. Gate Read reuses signer evidence and records served rows once. | 112,347 modeled import cases agreed. The Mac runs passed 200 Replica, 113 MCP and 217 Gate Read library tests and 15 read-suite tests. Seven Gate Read library tests were ignored. |
| Tokenizer | GGUF checks scalar bounds once and moves strings out of metadata. | 2,079 scalar and 238,140 tokenizer comparisons agreed, including incorrect inputs. The all-features run passed 40 tests and ignored one. |
| Node and GPU | Subscription wakeups and input share a poll. GPU snapshots and final outputs are staged once per attempt. | 616 Node library tests passed, including the coalesced wake regression. All five rental launch cases and 53 GPU integration tests passed. |
| Proof fixtures | The standing work declaration includes its worker. The test plan puts its optional-tail input last. | Seven failures exposed a frame that consumed the following field. After correcting the fixture all 12 tests in `host_suite` passed. No production wire change. |
| Narrower interfaces | Gate collects direct approval targets once. Peer reads construct an answer after checking its binding. Reader intersections share the same base sight restriction and grant overlap rules. Only the document writer supplies a document edit. | The selected run passed 1,235 tests with 15 ignored, including all 18 dispatch tests. |
| Replication | The receive context builds its own plans. Signed acts stay borrowed before commit. Whole runs and single retries count outcomes in the same place. | The Gate group above includes all 492 active library tests and 21 model tests. Six kept-turn cases use signed admissions and project revisions. |
| Host fixtures | A replay uses its original request. Pool accounts and card tests share budget and runtime fixtures. | All 27 selected Home tests and 15 Node tests passed. All three test binaries used the same source tree. |
| Route inputs | Gate rebuilds the catalogue without a caller clock and uses the pending request to supply outer inputs. Node owns batch timing. Import reads an identified message once and Lens reads through its view. | The locked selection passed 1,345 tests with two ignored. The old and new import parsers agreed on all 11,664 comparisons across 12 layouts, including 10,158 errors. |
| Nine pack suites | Ranking, Tasks, Lens, Board, GPU Jobs, Talk, Notes, Skills and Document Editing share setup and check outcomes at their public doors. The 98 files retain all 485 directly named tests. | The first run had 1,282 passes and three failures. Counting each target’s latest run once gives 1,285 passes, zero failures and zero ignores. Two earlier failures in Board and Notes refused an executable from another tree. Rebuilding Home fixed the stamp mismatch. The document reuse fixture had used a long label in its own origin. Memory refused that write. The fourth file now uses the label `d` and reuses the released path `a`. The test reached the intended undo refusal. The three complete pack reruns passed. |

### Integration checks

The locked macOS workspace check of all targets passed at `1f8eeb194de4`. An earlier selected run before the fixture repair at `a02c4bd67fb1` reported 2,592 passed, 10 failed and 15 ignored across top-level targets. The three Node failures passed after building Home from the matching tree. The seven proof fixture failures passed in the corrected suite described above. These reruns overlap. The full native run at `e532957d9702` was interrupted. Across 123 completed targets in that run, 3,827 tests passed, six failed and 23 were ignored. The static form, package order and guard location checks passed. All 1,885 tracked selectors remain accounted for relative to the base, with 14 cases flagged for manual review.

The strict source review remains open because of the lane exceptions below. The API inventory found the same 32,269 public names, 4,676 pack identities, 996 form walks and 50 declaration test bindings. Two retry constants use the existing shared values 5 and 60. The public SHA-256 text predicate reexports the matching implementation. Name counts alone do not establish API compatibility.

The protected Store test `tests_folder::p29_store_remove_build_handles_readonly_guest_dir_without_following_symlinks` failed at `tests_folder.rs:617` with permission denied on macOS. Three isolated reruns and a separate build of base `6bc42dd2fbba` reproduced it. Store is unchanged. Home’s earlier `all` run had 568 passes and five failures in `kit_incoming`, `kit_tick` and `kit_wait`. These use Linux process or file APIs or newer Python features than Apple’s system interpreter supplies. Runtime verification on the final source remains open.

Three static checks remain open.

- The lane's per-file guard rejects 28 changed files, including 22 test module moves, two original files containing NUL bytes, two changes to test visibility or lint attributes and both ends of a moved lane fixture. The checker is unchanged. These exceptions require review before a lane hand-in.
- The boundary linter reports 334 hard findings against 431 at the base. Eight new findings in Node fixtures include machine enrollment moved from an existing test and a meter check before replay. The latter matters because a replay can use the journal without asking the meter again.
- The repository's 40,000-line budget still fails for `core-gate` and `host-node`, the same two crates as the base. The budget tool counts a different set of files from this scoreboard.

### Integration rehearsal

The branch is unmerged. A disposable merge with `origin/rebuild` at `cd79f7198dd4` produced conflicts in `hosts/home/Cargo.toml` and `Cargo.lock`. Starting from the diet branch, preserve Home’s existing dependencies and add workspace `blake3` and `flate2 = "1"`. Add those two names to the `host-home` lock entry. A shared Cargo output directory mixed the two versions of Artifacts on a repeat run. With separate output directories, both snapshots passed the locked macOS workspace check for all targets. The resolved tree also passed locked Cargo metadata. No runtime suite ran on that merged tree. Recheck against the actual target revision before landing.

<details>
<summary>Files for the overnight review</summary>

Use the base and the source revision above for these comparisons. Compare both sides of module moves. The list includes the original locations.

| Lane check | Paths |
| --- | --- |
| Test visibility | `core/core-gate/src/effect.rs` |
| Lint attribute | `core/core-gate/src/call/session.rs` |
| Lane fixture | `hosts/home/tests/lane/repo.rs`, `hosts/home/tests/lane_stamp_at_the_merge.rs` |
| NUL bytes in base | `core/core-gate-read/src/judge.rs`, `hosts/node/src/clock/guard.rs` |
| Test module | `core/core-gate-read/src/fold.rs`, `core/core-gate-read/src/fold/old_powers.rs`, `core/core-gate-read/src/memory_door.rs`, `core/core-gate-read/src/setting_authority.rs` |
| Test module | `core/core-gate-read/src/view.rs`, `core/core-gate/src/call.rs`, `core/core-gate/src/effect/renewal.rs`, `core/core-gate/src/meter.rs` |
| Test module | `core/core-gate/src/receive/send/outgoing.rs`, `core/core-gate/src/tick/markers/model_index.rs`, `core/core-memory/src/lineage.rs`, `core/core-memory/src/read.rs` |
| Test module | `hosts/door-client/src/ws/sealed.rs`, `hosts/iroh-transport/src/mesh.rs`, `hosts/job-unit/src/linux.rs`, `hosts/mcp/src/current/tasks.rs` |
| Test module | `hosts/node/src/git_organ/mod.rs`, `leaves/leaf-analyzer/src/analyzer/japanese.rs`, `leaves/leaf-analyzer/src/analyzer/mod.rs`, `leaves/leaf-analyzer/src/analyzer/script.rs` |
| Test module | `packs/pack-model-wire/src/body/named.rs`, `packs/pack-recall-ranking/src/scoped_lexical.rs` |

The 14 manual checks cover the following changes.

- Inspect the test resolver in `tools/check_guards.py`.
- Verify the two repaired links in `core/core-gate-bodies/NOTES.md` and `hosts/node/NOTES.md`.
- Review the platform conditions for 11 selectors. Their original paths and counts follow.
  - `hosts/home/tests/m3_carried_outcome_reaches_next_opening.rs` (4)
  - `hosts/node/src/clock/company.rs` (1)
  - `hosts/node/src/clock/handoff/intent.rs` (1)
  - `hosts/node/src/clock/handoff/job.rs` (1)
  - `hosts/node/src/clock/handoff/projection.rs` (1)
  - `hosts/node/src/clock/mod.rs` (1)
  - `hosts/node/src/clock/native.rs` (1)
  - `hosts/node/tests/node_suite_b/house_clock_one.rs` (1)

The eight new hard findings occur at the following locations. Repeated lines can trigger multiple rules.

- `hosts/node/src/door.rs` at 5240, 5242, 5246, 5255, 5260
- `hosts/node/tests/home_launches_won_rentable_order.rs` at 318

</details>

### Guard evidence

The base checker finds 680 valid edit locations. A second heading in the consolidation pack hid two more. Merging the headings brings the list to 682 valid locations in 75 crates. Sixteen base guard references point to tests now in shared binaries. Two point to absent crates. Of the 1,032 non-documentation trial names, 469 are absent and three match only unrelated paths at the base. Source comparison against all 1,885 protected selectors found no new losses at this checkpoint.

On macOS, 37 of 38 guards across rows, declarations, machines, projects, schedules and lines caught three successive breaks at `5f261c9`. A project refactor introduced another `None` before the intended one, making the broken build fail to compile. Commit `3b04e2e` bound the edit to the non-convergence return. The correct guard then passed on plain code and failed on all three breaks. A second run of this guard at `10904cc` also caught all three breaks. These checks cover the tested revisions only.

At `635cec7`, all 58 guards across Replica, Memory, Setting and Scope each caught three faulty runs after a successful unmodified run. These were structural pass checks. A subsequent review found a missing edge case in how Replica handles a malformed companion holder. The corrected implementation passed all 207 active tests. Its mutation replay remains separate. At `54d8441` the Run guard for an unconfirmed attempt passed on ordinary code and caught three injected breaks.

At `4664320`, all 18 Replica mutations failed their intended checks in three of three trials after the original checks passed. At `8fab312` the selector comparison found no new missing names across 1,885 protected selectors and 17 script suites. The seven carried-outcome cases for Home now require the Linux process clock. The Mac checks exercise the platform refusal and the handoff setup. Both platforms still need complete runtime coverage.

Across the next two production groups, 29 selected guard tests passed unmodified and failed three times each with their deliberate break. The checks covered two in Replica, three in Gate Read, two in MCP, three in Source Import, two in Gate, sixteen in Gate Bodies and one in Memory. Tests ran on separate snapshots of the affected files.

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
| Wave 7 | All 12 projections verified after correcting the byte predicate to include ampersand and both square brackets. | 27 of 27 |
| Wave 8 | All 14 historical Gate projections verified. | 31 of 31 |
| Additional local predicates | Tensor extent, nearest-even rounding, renewal deadlines, HTTP deletion evidence and training cost. | 12 of 12 |

The Linux evidence index at `1f8eeb194de4` matched 108 selected verification units and 110 distinct rejected mutations, including 59 original units without a new mutation count. The totals include the rows above. Wave 6 and Wave 8 runner sources differ from the archived runs. The selected Rust, Lean and mutation inputs matched. This verifies the selected functions only. A full proof replay on the final branch is pending. The temporary Agent37 VM was deleted after collecting its logs. Its baseline workspace build yielded no completed runtime result.

### Platform inventory

The Engine inventory went from 9,613 eligible registrations to 8,594 on Apple Silicon macOS and from 9,881 to 8,751 on x86-64 Linux. Those totals include 38 and 36 ignored cases respectively at both revisions. Neon and the 13-test CPU training recipe use separate Cargo workspaces. The named platform inventory below records exclusions until final test logs are available.

## Changes by crate

The table includes crates with committed Rust changes. A negative cut means the test suite grew. The totals above include unchanged crates and all protected paths.

| Crate or path | Prod before | Prod now | Test before | Test now | Test lines cut | Test attributes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `components/neon-decode` | 39,665 | 37,015 | 25,670 | 19,181 | 6,489 | 438 → 278 |
| `core/core-base` | 1,267 | 1,231 | 717 | 531 | 186 | 27 → 24 |
| `core/core-base-derive` | 411 | 387 | 0 | 0 | 0 | 0 → 0 |
| `core/core-checkin` | 6,264 | 6,094 | 6,132 | 3,427 | 2,705 | 94 → 88 |
| `core/core-decls` | 2,767 | 2,719 | 669 | 569 | 100 | 29 → 27 |
| `core/core-gate` | 112,648 | 107,857 | 87,535 | 48,948 | 38,587 | 548 → 525 |
| `core/core-gate-bodies` | 27,332 | 26,485 | 20,417 | 10,987 | 9,430 | 195 → 177 |
| `core/core-gate-read` | 33,214 | 30,774 | 37,989 | 18,947 | 19,042 | 238 → 236 |
| `core/core-gate-tests` | 11 | 0 | 57,445 | 35,513 | 21,932 | 444 → 428 |
| `core/core-grant` | 10,401 | 10,352 | 7,758 | 5,654 | 2,104 | 97 → 96 |
| `core/core-line` | 1,996 | 1,965 | 1,343 | 1,087 | 256 | 40 → 40 |
| `core/core-machine` | 4,613 | 4,429 | 2,796 | 1,992 | 804 | 62 → 54 |
| `core/core-memory` | 24,931 | 24,303 | 17,808 | 12,701 | 5,107 | 235 → 210 |
| `core/core-pack` | 6,720 | 6,451 | 7,284 | 5,606 | 1,678 | 141 → 137 |
| `core/core-pack-api` | 12,540 | 12,437 | 4,248 | 2,048 | 2,200 | 66 → 53 |
| `core/core-people` | 5,149 | 5,088 | 2,689 | 1,969 | 720 | 63 → 61 |
| `core/core-project` | 2,708 | 2,666 | 2,060 | 1,433 | 627 | 48 → 43 |
| `core/core-replica` | 16,677 | 15,693 | 20,538 | 10,815 | 9,723 | 212 → 200 |
| `core/core-rows` | 5,336 | 5,326 | 1,319 | 1,008 | 311 | 46 → 40 |
| `core/core-run` | 5,858 | 5,833 | 2,387 | 1,972 | 415 | 55 → 56 |
| `core/core-schedule` | 2,083 | 2,061 | 921 | 841 | 80 | 34 → 35 |
| `core/core-scope` | 5,585 | 5,513 | 3,830 | 2,964 | 866 | 86 → 85 |
| `core/core-secret` | 15,722 | 15,500 | 13,041 | 10,123 | 2,918 | 245 → 235 |
| `core/core-setting` | 6,437 | 6,352 | 6,942 | 4,503 | 2,439 | 105 → 102 |
| `core/core-vault` | 2,664 | 2,614 | 1,135 | 915 | 220 | 35 → 32 |
| `hosts` | 0 | 107 | 0 | 76 | -76 | 0 → 0 |
| `hosts/built-from` | 537 | 536 | 0 | 0 | 0 | 0 → 0 |
| `hosts/door-client` | 7,719 | 7,394 | 2,834 | 2,206 | 628 | 52 → 40 |
| `hosts/home` | 18,415 | 17,154 | 104,025 | 70,462 | 33,563 | 811 → 715 |
| `hosts/host-swarm-history` | 1,415 | 1,316 | 1,479 | 1,097 | 382 | 31 → 9 |
| `hosts/iroh-transport` | 4,306 | 4,238 | 3,088 | 1,964 | 1,124 | 57 → 45 |
| `hosts/job-unit` | 3,045 | 2,743 | 4,310 | 1,893 | 2,417 | 40 → 15 |
| `hosts/mcp` | 19,867 | 18,679 | 14,895 | 9,579 | 5,316 | 162 → 117 |
| `hosts/native-tools` | 1,512 | 1,507 | 1,513 | 1,210 | 303 | 18 → 15 |
| `hosts/node` | 145,472 | 141,021 | 101,960 | 76,998 | 24,962 | 1,214 → 1,066 |
| `import/old` | 2,758 | 2,560 | 1,742 | 1,515 | 227 | 46 → 37 |
| `leaves/leaf-analyzer` | 4,765 | 4,346 | 921 | 692 | 229 | 18 → 11 |
| `leaves/leaf-crypto` | 11,687 | 11,654 | 6,094 | 4,352 | 1,742 | 70 → 70 |
| `leaves/leaf-cuda` | 1,553 | 1,531 | 427 | 190 | 237 | 11 → 8 |
| `leaves/leaf-fixed-shape-runtime` | 5,482 | 5,003 | 602 | 425 | 177 | 10 → 11 |
| `leaves/leaf-keystore` | 5,471 | 5,288 | 3,899 | 2,239 | 1,660 | 85 → 53 |
| `leaves/leaf-temporal` | 1,023 | 1,048 | 367 | 231 | 136 | 12 → 8 |
| `packs` | 0 | 1,048 | 219 | 1,741 | -1,522 | 0 → 7 |
| `packs/forms-agentdef` | 257 | 257 | 49 | 43 | 6 | 1 → 1 |
| `packs/forms-board` | 271 | 274 | 46 | 36 | 10 | 1 → 1 |
| `packs/forms-dispatch` | 626 | 626 | 60 | 47 | 13 | 1 → 1 |
| `packs/forms-experiment-loop` | 241 | 241 | 40 | 34 | 6 | 1 → 1 |
| `packs/forms-gpu` | 1,075 | 1,075 | 105 | 83 | 22 | 1 → 1 |
| `packs/forms-grant-slate` | 328 | 328 | 48 | 46 | 2 | 1 → 1 |
| `packs/forms-lens` | 315 | 315 | 25 | 20 | 5 | 1 → 1 |
| `packs/forms-model-call` | 1,201 | 1,042 | 918 | 495 | 423 | 8 → 8 |
| `packs/forms-model-slot` | 209 | 209 | 26 | 22 | 4 | 1 → 1 |
| `packs/forms-recall-ranking` | 1,136 | 1,137 | 176 | 215 | -39 | 3 → 4 |
| `packs/forms-tag` | 188 | 188 | 34 | 32 | 2 | 1 → 1 |
| `packs/forms-talk` | 745 | 763 | 156 | 152 | 4 | 3 → 3 |
| `packs/forms-tasks` | 1,119 | 1,120 | 310 | 282 | 28 | 6 → 6 |
| `packs/forms-themes` | 438 | 438 | 135 | 117 | 18 | 5 → 4 |
| `packs/pack-agent-definitions` | 6,349 | 6,280 | 4,526 | 3,602 | 924 | 56 → 53 |
| `packs/pack-agent-dispatch` | 5,645 | 5,301 | 10,888 | 6,188 | 4,700 | 62 → 54 |
| `packs/pack-agent-loop` | 5,590 | 5,425 | 4,943 | 3,033 | 1,910 | 75 → 59 |
| `packs/pack-app-runtime` | 1,384 | 1,387 | 460 | 440 | 20 | 7 → 7 |
| `packs/pack-budget-presets` | 1,543 | 1,524 | 1,835 | 1,199 | 636 | 31 → 27 |
| `packs/pack-claim-extraction` | 5,620 | 5,516 | 4,546 | 2,452 | 2,094 | 73 → 65 |
| `packs/pack-code-mode` | 4,490 | 4,402 | 3,582 | 2,629 | 953 | 80 → 65 |
| `packs/pack-context-board` | 6,839 | 6,784 | 4,812 | 3,703 | 1,109 | 88 → 83 |
| `packs/pack-context-folding` | 8,497 | 8,210 | 3,606 | 2,534 | 1,072 | 88 → 70 |
| `packs/pack-document-editing` | 5,577 | 5,478 | 4,068 | 3,075 | 993 | 74 → 62 |
| `packs/pack-entity-resolution` | 2,521 | 2,479 | 2,504 | 1,822 | 682 | 44 → 37 |
| `packs/pack-experiment-loop` | 10,535 | 10,425 | 4,422 | 3,049 | 1,373 | 93 → 85 |
| `packs/pack-gpu-jobs` | 30,727 | 30,176 | 22,828 | 17,584 | 5,244 | 228 → 214 |
| `packs/pack-grant-slate` | 1,717 | 1,706 | 577 | 525 | 52 | 22 → 19 |
| `packs/pack-hubs` | 4,483 | 4,494 | 2,429 | 1,755 | 674 | 65 → 58 |
| `packs/pack-lane-economy` | 5,132 | 4,995 | 1,331 | 1,216 | 115 | 42 → 39 |
| `packs/pack-lens` | 15,281 | 15,004 | 6,342 | 4,989 | 1,353 | 121 → 96 |
| `packs/pack-linux-scope` | 711 | 697 | 1,610 | 907 | 703 | 17 → 12 |
| `packs/pack-local-inference` | 5,309 | 4,983 | 2,431 | 2,128 | 303 | 113 → 92 |
| `packs/pack-memory-consolidation` | 4,492 | 4,413 | 3,352 | 2,648 | 704 | 80 → 76 |
| `packs/pack-model-library` | 1,905 | 1,909 | 1,490 | 1,321 | 169 | 24 → 20 |
| `packs/pack-model-routing` | 5,738 | 5,451 | 6,143 | 4,032 | 2,111 | 122 → 106 |
| `packs/pack-model-training` | 17,624 | 17,578 | 8,111 | 5,687 | 2,424 | 99 → 85 |
| `packs/pack-model-wire` | 9,312 | 9,106 | 5,796 | 4,499 | 1,297 | 144 → 121 |
| `packs/pack-notes` | 6,886 | 6,732 | 6,899 | 4,877 | 2,022 | 111 → 100 |
| `packs/pack-personal-asr` | 2,562 | 2,585 | 1,424 | 1,149 | 275 | 38 → 28 |
| `packs/pack-program` | 6,696 | 6,675 | 2,997 | 2,196 | 801 | 38 → 31 |
| `packs/pack-recall-graph` | 4,222 | 3,209 | 1,138 | 535 | 603 | 31 → 21 |
| `packs/pack-recall-physics` | 3,385 | 2,470 | 919 | 439 | 480 | 27 → 13 |
| `packs/pack-recall-ranking` | 16,233 | 16,051 | 16,185 | 13,210 | 2,975 | 358 → 295 |
| `packs/pack-rented-machine-providers` | 5,194 | 5,103 | 2,893 | 2,150 | 743 | 33 → 31 |
| `packs/pack-room-participation` | 4,674 | 4,534 | 4,767 | 3,017 | 1,750 | 81 → 75 |
| `packs/pack-sandbox-runner` | 2,838 | 2,816 | 2,154 | 1,365 | 789 | 51 → 46 |
| `packs/pack-seat-attach` | 1,632 | 1,609 | 1,134 | 912 | 222 | 29 → 25 |
| `packs/pack-seat-endpoint` | 676 | 632 | 1,311 | 784 | 527 | 26 → 20 |
| `packs/pack-skills` | 5,529 | 5,417 | 5,180 | 3,994 | 1,186 | 102 → 91 |
| `packs/pack-source-import` | 18,092 | 17,800 | 7,667 | 5,847 | 1,820 | 132 → 120 |
| `packs/pack-storage-tiers` | 1,678 | 1,607 | 4,177 | 2,483 | 1,694 | 70 → 53 |
| `packs/pack-tagging` | 2,348 | 2,349 | 1,290 | 988 | 302 | 27 → 25 |
| `packs/pack-talk` | 24,670 | 23,557 | 22,987 | 16,320 | 6,667 | 321 → 270 |
| `packs/pack-tasks` | 8,980 | 8,918 | 4,444 | 3,798 | 646 | 80 → 74 |
| `packs/pack-themes` | 1,547 | 1,274 | 1,503 | 729 | 774 | 25 → 16 |
| `packs/pack-timers` | 1,584 | 1,488 | 2,740 | 1,487 | 1,253 | 19 → 18 |
| `packs/pack-typed-judgments` | 2,751 | 2,598 | 1,620 | 1,301 | 319 | 52 → 49 |
| `packs/pack-vault-federation` | 4,812 | 4,535 | 5,711 | 3,526 | 2,185 | 71 → 78 |
| `proofs/proofs-gate` | 0 | 0 | 1,974 | 1,610 | 364 | 4 → 4 |
| `proofs/proofs-harness` | 0 | 0 | 1,419 | 1,275 | 144 | 8 → 9 |
| `proofs/proofs-home-all` | 0 | 0 | 113 | 91 | 22 | 0 → 0 |
| `proofs/proofs-host` | 0 | 0 | 27,458 | 21,790 | 5,668 | 64 → 58 |
| `proofs/proofs-outside-service` | 0 | 0 | 656 | 571 | 85 | 8 → 5 |
| `proofs/proofs-test-client` | 0 | 0 | 1,150 | 701 | 449 | 6 → 7 |
| `proofs/store-pilot` | 0 | 0 | 4,113 | 3,227 | 886 | 18 → 21 |

## How to read the counts

Each snapshot counts newlines in every tracked `*.rs` blob. The base has 3,803 files and 1,769,642 lines. The brief's rounded estimate used a different inventory. The same rules apply at both revisions.

* Start with the test spans and test modules identified by `tools/rust_workspace.py`, per member. Count standalone `#[test]` functions as well. Include integration suites, `*_tests.rs`, proof harnesses under `proofs/`, shared declaration, recall and kept-byte tests, and the opened-items compile probe.
* The production column includes benchmarks, examples and build scripts. When an integration test includes a production module by path, count its own test spans, without charging the entire implementation to tests.
* Count literal `#[test]` attributes after masking comments and strings. Test registrations vary by platform, features, macros, repeated module imports and doctests. Runtime pass counts are separate.
* A passing list check validates a guard's edit location. It does not demonstrate that the mutation failed its expected test. An ignored, filtered, unsupported or unexecuted case never contributes to passed tests.


<details>
<summary>Named tests unavailable on Apple Silicon macOS</summary>

At `1f8eeb194de4`, these named registrations cannot run on Apple Silicon macOS. Linux status comes only from supplied logs. A guard tag identifies a documented check, without implying its mutation was tested.

## Workspace Linux targets (165)

### `host-home` · `src/lib.rs` · Linux x86-64 unobserved

- `native::lead_files::tests::the_git_child_inherits_no_environment_from_this_process`
- `native::opening::tests::a_done_read_whose_receipt_names_another_actor_is_not_the_builders`
- `native::opening::tests::a_framed_start_is_taken_on_its_own_receipt_alone`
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
- `a_residents_clock_takes_its_wakes_from_its_inbox::a_door_outage_does_not_end_the_inbox_clock_and_later_wakes_still_run`
- `a_residents_clock_takes_its_wakes_from_its_inbox::an_inbox_boxed_refusal_holds_the_batch_until_reset_and_runs_it_once`
- `a_residents_clock_takes_its_wakes_from_its_inbox::both_hooks_resume_the_fixed_session_and_answer_the_shown_thread`
- `a_silent_door_holds_a_native_turn_and_does_not_end_it::a_late_word_renews_nothing`
- `a_silent_door_holds_a_native_turn_and_does_not_end_it::a_pause_heard_while_the_door_answers_is_as_fast_as_today`
- `a_silent_door_holds_a_native_turn_and_does_not_end_it::an_ask_in_flight_at_the_lapse_is_taken_and_the_next_step_waits`
- `a_silent_door_holds_a_native_turn_and_does_not_end_it::silent_for_good_begins_nothing_and_ends_at_its_deadline`
- `a_silent_door_holds_a_native_turn_and_does_not_end_it::silent_past_the_lease_then_stands_ends_whole`
- `a_silent_door_holds_a_native_turn_and_does_not_end_it::silent_then_ended_stops_at_that_word`
- `a_turns_end_names_what_ended_it::a_door_silent_past_the_lease_ends_naming_the_lease`
- `a_turns_end_names_what_ended_it::a_heard_pause_ends_with_its_own_word`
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
- `kit_boxed_turn::kit_piece`
- `kit_boxed_turn::work_in_the_workspace_is_no_refusal`
- `lead_reply::a_clipped_answer_is_no_reply`
- `lead_reply::a_grant_taken_back_parks_the_turn`
- `lead_reply::a_lead_reads_rules_orders_and_speaks_in_one_turn`
- `lead_reply::a_reply_whose_answer_is_lost_is_said_once`
- `lead_reply::a_turn_that_another_ended_is_not_ended_again`
- `lead_reply::a_wake_that_no_route_serves_waits`
- `lead_reply::only_a_reply_with_words_ends_the_turn`
- `lead_reply::the_owners_word_stops_a_turn`
- `m3_carried_outcome_reaches_next_opening::a_changed_route_keeps_an_earlier_acceptance`
- `m3_carried_outcome_reaches_next_opening::answer_reappears_until_complete_lead_turn_ends`
- `m3_carried_outcome_reaches_next_opening::carried_answers_return_once_each_to_entry_lead`
- `m3_carried_outcome_reaches_next_opening::job_outcome_returns_once_by_named_h7_call`
- `m3_carried_outcome_reaches_next_opening::open_items_go_to_the_one_handler_the_rule_names`
- `m3_carried_outcome_reaches_next_opening::outcomes_of_a_pause_come_once_after_the_resume`
- `m3_carried_outcome_reaches_next_opening::two_tickets_left_during_a_turn_become_two_orders`
- `native::ports::tests::begin_step_returns_stop_immediately_when_proof_fails_after_hold`
- `native::ports::tests::hands_made_leaves_step_unresolved_on_kept_receipt_missing_and_applies_definite_refusal`
- `native::tests::try_unstopped_short_circuits_on_first_fallen_stop`
- `native_action::native_builder_blank_say_leaves_phase_unchanged_without_parking_turn`
- `native_builder_program::a_call_out_of_order_is_refused_and_its_program_goes_on`
- `native_builder_program::a_check_outlasts_the_program_that_started_it`
- `native_builder_program::a_model_of_this_machine_thinks_only_where_the_definition_says_so`
- `native_builder_program::a_red_check_is_mended_by_the_next_program`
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
- `native_lead_program::one_fenced_block_runs_and_what_it_hands_back_starts_nothing`
- `native_lead_program::one_program_reads_rules_orders_and_speaks`
- `native_lead_program::the_same_ruling_on_two_days_is_two_notes_and_twice_on_one_day_is_one`
- `native_program_step::a_caught_refusal_is_the_programs_to_tell`
- `native_program_step::a_line_is_three_dials_of_two_words_each`
- `native_program_step::a_long_journal_is_told_by_its_newest_calls`
- `native_program_step::a_program_hands_back_its_acts_or_an_answer`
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

- `a_clock_outlives_a_step_that_meets_trouble`
- `a_failed_check_is_mended_and_checked_again`
- `native::ports::tests::begin_step_returns_stop_immediately_when_proof_fails_after_hold`
- `native::ports::tests::hands_made_leaves_step_unresolved_on_kept_receipt_missing_and_applies_definite_refusal`
- `native::tests::try_unstopped_short_circuits_on_first_fallen_stop`

### `host-node` · `src/lib.rs` · Linux x86-64 unobserved

- `child::linux::tests::a_sealed_copy_can_be_neither_written_nor_resized` [guard]
- `child::native::linux::tests::a_socket_peer_outside_the_guests_namespace_is_refused` [guard]
- `child::native::linux::tests::rights_headers_decode_at_unaligned_offsets_and_skip_padding`
- `clock::hold_defect_tests::a_door_silent_before_exec_release_records_silent_not_stopped`
- `clock::hold_defect_tests::a_host_stop_and_a_deadline_before_exec_release_end_with_their_own_words`
- `clock::hold_defect_tests::house_guard_keeps_host_pid_ns_and_kills_detached_grandchild`
- `clock::hold_defect_tests::runner_marks_inherited_descriptors_close_on_exec` [guard]
- `outside::cache::tests::measuring_a_tree_with_a_mounted_volume_inside_refuses_it` [guard]
- `outside::job_journal::p30_nested_fenced_child_inherits_and_expands_parent_shell_slot_without_double_charge`
- `outside::native_stop::tests::drain_tracked_children_reaps_only_pidfd_bound_instance`
- `outside::native_stop::tests::tracked_host_pruning_and_reused_pid_replacement`
- `outside::process::tests::p30_multithreaded_wait_on_active_worker_is_not_misclassified_as_wedged`
- `typecheck::tests::landlock_allows_only_the_run_to_be_written_and_the_run_is_removed`

### `host-node` · `tests/fleet_retire_after_archive_host.rs` · Linux x86-64 unobserved

- `a_decided_removal_is_finished_as_it_was_proved`
- `a_file_goes_with_both_its_names`
- `a_taken_name_is_not_written_over`
- `opening_a_writer_during_removal_preserves_every_append`

### `host-node` · `tests/host.rs` · Linux x86-64 unobserved

- `child::a_child_behind_the_landlock_fence_reads_writes_and_reaches_nothing_outside_it`
- `child::a_guest_is_never_started_behind_the_process_fence` [guard]
- `child::a_program_whose_bytes_are_not_its_pin_is_refused` [guard]
- `child::a_revoked_grant_starts_no_new_child` [guard]
- `child::a_step_past_its_time_or_its_bytes_ends_the_child`
- `child::an_answer_that_begins_with_no_fresh_tag_ends_the_child` [guard]
- `child::the_child_inherits_no_handle_and_no_environment_of_the_host` [guard]
- `child::the_organ_port_starts_a_declared_build_and_hands_over_its_lease`

### `host-node` · `tests/neon_channel.rs` · Linux x86-64 unobserved

- `concurrent_revoke_precedence_during_in_flight_recv_and_send`
- `observe_and_serve_under_linux_confinement_with_scm_rights_and_codec_v1`
- `pin_verification_before_both_observe_and_serve_refuses_tampering_and_restores_cleanly`
- `socket_mode_budget_overflow_and_reap_timeout_are_enforced_with_cleanup`

### `host-node` · `tests/node_suite_b/main.rs` · Linux x86-64 unobserved

- `house_clock_one::house_clock_one`
- `house_clock_one::limits_and_deadline`
- `house_clock_one::missing_provisioning_record_blocks_admission_and_take`
- `house_clock_one::sigkill_restart_closes_stale_opening`
- `house_clock_rooms::a_gated_lane_wakes_on_its_name_and_on_the_owners_words_by_the_fallback`
- `house_clock_rooms::a_lead_seated_by_membership_gets_a_lane_per_room_with_the_gate_its_kind_calls_for`
- `house_clock_rooms::antigravity_house_with_rooms_runs_both_lanes_preserves_host_env_and_cleans_up_children`
- `house_clock_rooms::company_profile_claiming_house_without_owners_made_setting_is_refused`
- `house_clock_rooms::multi_resident_supervisor_manages_dynamic_add_remove_and_clean_stop`
- `house_clock_rooms::one_lead_answers_two_rooms_at_once_each_in_its_own_session`
- `house_clock_rooms::owner_stop_ends_running_turn_closes_with_stopped_and_leaves_other_room_and_next_post_live`
- `house_clock_rooms::owner_thread_posts_get_exact_thread_replies_and_two_threads_each_answer_own`
- `house_clock_rooms::two_leads_sharing_a_room_keep_separate_clock_room_profiles_without_clobber`
- `house_clock_slow_door::a_door_that_answers_after_three_seconds_stops_no_turn`
- `house_clock_slow_door::a_silent_door_stops_the_turn_at_the_end_of_its_lease`
- `house_clock_slow_door::a_taken_wake_waits_to_hear_before_it_is_lost`

### `host-node` · `tests/node_suite_c/main.rs` · Linux x86-64 unobserved

- `company_clock::company_clock`
- `wake_definition::definition_wins_at_take`
- `wake_definition::empty_list_uses_the_profile`

### `host-node` · `tests/node_suite_d/main.rs` · Linux x86-64 unobserved

- `boxed_company_turn::boxed_company_turn`

### `leaf-keystore` · `src/lib.rs` · Linux x86-64 unobserved

- `linux_tpm::command_client::tests::a_create_carries_the_auth_value_before_the_secret` [guard]
- `linux_tpm::command_client::tests::each_response_code_is_its_own_refusal`
- `linux_tpm::command_client::tests::only_a_slots_template_is_exempt_from_the_lockout_count` [guard]
- `linux_tpm::command_client::tests::the_recovery_interval_is_one_property_of_the_capability_answer`

### `leaf-keystore` · `tests/linux_tpm_auth_bound.rs` · Linux x86-64 unobserved

- `a_chip_that_gives_no_interval_answers_the_gates_wait`
- `a_replace_and_a_put_hold_the_key_directory_from_their_sweep_until_their_file_is_in_place`
- `a_software_tpm_opens_for_the_right_auth_value_counts_wrong_ones_and_locks_out` [ignored]
- `this_machines_tpm_opens_for_the_right_auth_value_and_counts_one_wrong_one` [ignored]

## Workspace enabled outside macOS (11)

### `host-home` · `tests/all/main.rs` · Linux x86-64 unobserved

- `a_vault_is_made_with_its_companion::host_init_seats_the_companion_once`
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

## Neon Linux targets (8)

### `neon-decode` · `src/lib.rs` · Linux x86-64 unobserved

- `transport::tests::a_frame_carrying_more_descriptors_than_the_room_is_refused`
- `transport::tests::index_descriptor_check_wants_a_sealed_read_only_file_of_the_named_length`
- `transport::tests::linux_region_needs_no_directory`
- `transport::tests::linux_regions_are_sealed_and_unsealed_files_are_refused`
- `transport::tests::model_descriptor_plain_file_on_a_memory_file_system_is_taken`
- `transport::tests::model_descriptors_accept_only_immutable_or_nonsealable_input`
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

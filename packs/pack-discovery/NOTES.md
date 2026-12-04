# pack-discovery (`discovery`): notes of the first build

- SMALL CODE: 147 lines of Rust, tests apart (`src/lib.rs` 96, `src/declaration.rs` 51), and six files of words
  (94 lines). No old code: the brief's section 3 is empty (old lines 0), so there is no table of ported pieces.
  Tests: 278 lines (`src/tests.rs` 83, `tests/discovery/main.rs` 195).
- GOOD FOR CI: `cargo check -p pack-discovery` after a one-line edit 0.16, 0.17, 0.18 s (three runs, on the
  builders' machine, loaded). `python3 -I tools/test_change.py pack-discovery`: 1.4 to 6.8 s once built at loads 7 to 185
  (build 0.9 to 4.7 s, run 0.5 to 4.9 s); one run at load 186 took 65.2 s (the test binary's run 59.7 s). 5 tests in
  one test binary, 4 unit tests (the mend run: build 2.2 s, run 2.3 s, 9 tests). `tools/crate_seconds.sh` was not run: it checks
  the whole workspace and builds the tests with this crate's features alone, on a host shared by eight builders.
- UNTANGLED: the crate names `core-pack-api` alone; `tools/check_order.py` 0 faults; `tools/lint_boundaries.py` names
  nothing of this crate; `tools/check_budget.py` ok (425 lines, 282 of them tests). Dev-dependencies: the core crates the tests name,
  `proofs-host`, `postcard`, and `pack-skills` (landed) for its own reader of the skill-file form.

## What it is
A pack with NO body (`BodyForm::None`): two kinds of claim, five skills and one agent definition, pinned by hash in
its declaration. No verb, job, hook, key, port, outside request, effect, Grant asked, role preset, word or agent
brought. The standing watch over a market, `discovery.watch`, is kept ready in `watch_job()` and is NOT declared:
today the build refuses a bodyless pack's job (`pack.nothing_runs_it`); it waits for G22 (`// NEED[G22]` in
`src/declaration.rs`).

## The kinds, their erase and their seal
Both are `Shape::Claim` in Memory's table `memory.claim`, indexed for the graph walk (by subject), erased with their
lineage and archive mark. A claim's fields are `NewClaim`'s own; the pack adds no form:
- `discovery.assumption`: predicate = the state (`discovery.assumption.untested|supported|refuted`), value = the
  statement, stake = how much rests on it, written_from = the evidence rows. A change of state is a newer claim.
- `discovery.call`: predicate = the call (`discovery.call.fit|pivot|kill`), value = the reason, written_from = the
  assumptions it rests on; who made it is the claim's proved writer.
- ERASE: the erase of a source row takes the claim in the same commit (Memory's lineage; `DERIVED_ON_ERASE` is
  `ErasedWithSource`); the erase of the project's entity takes the claims on it (a claim is keyed by its subject).
  SEAL: none of the pack's own; a claim written after a source of it was erased is sealed by the core.
- THE WRITER: `KindDecl` can say nothing about a claim's writer today, so neither kind says who writes it, and the
  pack builds no rule of its own (CHOICE[disc-writer]). What holds today: the core's generic claim verbs refuse a claim
  of a pack's declared kind to everyone, the Owner included (`gate.row_of_a_packs_kind`, proved by the marker for CORE-WRITES-PACK-ROWS), and
  the pack has no body: NOBODY writes either kind until CORE-WRITES-PACK-ROWS lands (`discovery.call` human-only).
  DISC-I1 ("the only call rows are those a person wrote") therefore holds today trivially and is not claimed as passed.

## The gate (the brief's section 6), sentence by sentence
| # | sentence | result | test or need |
|---|---|---|---|
| 1 | installs with no body: two kinds, one job and six files in the catalogue, pinned by hash; the install writes no row and arms nothing | PART: without the job PASSED; the job NOT PASSED | `the_pack_installs_with_no_body_two_kinds_and_six_files_are_in_the_catalogue_pinned_by_hash_the_install_writes_no_row_and_arms_nothing` (the catalogue row is active, its pin in force is the declaration's hash, each of the six files is served by `core_pack::file_in_force` with the hash and length of its bytes; no due row and no claim added; the ticks run no act of a pack); the job: G22, shown by `todays_build_refuses_the_watch_of_a_bodyless_pack_need_g22` (turns the day G22 lands) |
| 2 | the five skills found by `skills`, the definition by `agent-definitions`; remove the pack: skills gone, claims stay | NOT PASSED | G14 (no call serves a pack's declared file to another pack; the catalogue pins the hashes, no file's bytes are kept); G30 for the brought agent. Done meanwhile: `the_five_skills_read_in_the_form_of_skills_each_named_as_its_folder` (each skill reads with `skills`' own reader, named as its folder, no need named) |
| 3 | an agent maps three assumptions naming their evidence; erase one evidence row: its claim goes in the erase's commit, the other two stay | NOT PASSED | CORE-WRITES-PACK-ROWS. The marker only: `todays_core_refuses_an_assumption_of_the_packs_kind_and_erases_its_evidence_alone_need_core_writes_pack_rows` (turns the day CORE-WRITES-PACK-ROWS lands) |
| 4 | a person writes a call; after a watch run and a run of each skill, the only call rows are a person's (DISC-I1) | NOT PASSED | CORE-WRITES-PACK-ROWS (human-only writer of `discovery.call`); G22 (the watch's run) |
| 5 | a person arms the watch: when due, one call of `agent-dispatch`'s verb, stamped for that person; after close, reopen, tick a late watch runs once then from now | NOT PASSED | G22 |
| 6 | take the armer's power back: the next firing is refused with one notice and wakes no agent | NOT PASSED | G22 |
| 7 | a second reader with no power at the project's place sees no assumption and no call | NOT PASSED | CORE-WRITES-PACK-ROWS (no row of either kind can be written to be hidden) |
| 8 | the losses: the watch's spending behind each verb's hold; the declaration reaches no effect of its own; it holds nothing and deletes nothing | PART: the declaration's half PASSED; the watch's spending NOT PASSED | `the_declaration_reaches_no_effect_of_its_own_it_holds_nothing_and_deletes_nothing` (no verb, effect, request, port, key, risky ask, Grant, agent or sealed format; after the install no decoded Grant has the pack as holder, and no row stored before the install is gone after it and its ticks); the watch's spending: G22 |

The four every pack owes: (1) installed with no step by hand: sentence 1 (install and tick only); "used" waits for
G14 and CORE-WRITES-PACK-ROWS. (2) close, reopen and tick: `after_a_close_and_a_reopen_a_tick_owes_nothing_of_this_pack_and_the_pin_holds`.
(3) a second reader: sentence 7, NOT PASSED. (4) an erase reaches everything: the pack writes no row to reach; the
marker shows the evidence's erase leaves none of its words in any stored row (asserted present first).

## The old lines
None: the brief's section 3 has no row (no old code; a pack of words and data). The 143 lines stand for nothing
ported; the brief's estimate was about 400 lines with tests (here 386).

## What stays after an erase
Nothing of the pack's: it writes no row. The catalogue row (the core's) holds the pinned declaration and stays while
the pack is installed.

## What is NOT done, and why
- The watch (`discovery.watch`): G22. `watch_job()` holds its form (armed by a person holding its power, per arming,
  home machine, late once; checked by `the_watch_kept_ready_is_armed_by_a_person_per_arming_on_the_home_machine_and_late_once`);
  the declaration does not call it. The verb it calls and "for the armer" cannot be said in a `JobDecl` today (G22).
- Any write of either kind, and every sentence that needs one (3, 4, 7): CORE-WRITES-PACK-ROWS.
- The skills found by `skills` and the definition by `agent-definitions`; the remove (2): G14, G30. The agent
  definition's file form: `agent-definitions` publishes no file form yet; `agents/market-watcher/AGENT.md` uses the
  skills' frontmatter (`name`, `description`) and is not checked by any reader.
- The agent's powers are the verbs' own names: `web.search`, `web.fetch`, `web.keep` (web-access's published verbs)
  and `notes.create` (the notes brief's section 2, until the notes pack publishes its names). The brief's section 2
  names two powers that no verb has; the mend run took the published names, and
  `every_power_the_packs_texts_name_is_a_published_verbs_own_name` keeps every power that PACK.md, these notes, the
  agent's definition and the five skills name inside a list of published verbs, each with its source. The pack
  cannot ask for them before G30.

## The names others lean on
None lean on this pack. Its names: `NAMES.md` in the job folder; the kinds and predicates in `src/lib.rs`
(`kinds`, `predicates`), the files in `files::ALL`, the watch in `jobs` (it will call `dispatch.wake`).

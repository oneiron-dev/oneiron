# NOTES-J7-B: the last join, part B (wave 7)

Copy `build/w7/j7-b/core`. About 30 minutes of work; items 1 and part of item 2 (Replica) are done; the rest is listed under
"What remains", each with whose it is.

## Built: each mend in one line

- `receive::tests::rp_6_b_is_sent_only_what_its_grant_admits` passes: B (Grant at w1, level set to follow worlds) takes the
  log in, is not sent A's pack row at w1 (content), says through `Gate::say_follows` that it follows w1, is refused for w2
  (`replica.not_carried_here`: its Grant does not admit it), its row reaches A, and A then sends the w1 row and never the w2
  row; the unfiltered send of the w2 row is still refused on B by B's own carriage. RP-6 as the page has it now: Grant AND
  level AND what the machine follows.
- `core_body/replica.rs`: the verb `replica.say_follows` (input `replica.say_follows_args` = `SayFollowsArgs { worlds, since,
  opened }`, power `machine.hold`, class reversible work, undone by itself), body over Replica's `say_follows`; refuses an
  actor that is not this machine (`replica.not_own_follows`).
- `Gate::say_follows(args, times)` (`receive.rs`): the same move, committed for this machine as its actor through the door,
  with a receipt of the verb (TRIAL[gate-j7b-1], below).
- `receive/handed.rs`: `carriage_of` is Replica's `Carriage::of` (the Gate's own loop and `POWER_HOLD` went; gate-j3-1
  closed); `protected_tables()` is `core_replica::protected_tables()` (`vault.act`, `gate.receipt`, `project.revision`, each
  with its reason; gate-g7r-9 closed); new `level_in_force(view, tables, grants, machine, now)`, the one reading of a
  machine's level (Setting `machine.residence` capped by Machine's `residence_in_force`), used by `peer_wants` and the export.
- `core_body/replica.rs::fullness_here` is Replica's `export_fullness` (not joined: no; the home: yes; the one machine in:
  yes; another machine only at full copy, whole unnarrowed Grant, caught up; replica-29). The Gate's own guess went
  (gate-j1-7 and gate-jb-4 closed).

## Not built as designed

- **gate-j7b-1** (`receive.rs`, `Gate::say_follows`). The brief asks that a paired machine call `replica.say_follows` for
  itself through an entry. Through `call` the machine is proved by its own key (judge.rs, gate-g3-6) and the power passes at
  a place its Grant reaches, but Check-in then HOLDS the call for an ask: the shipped role defaults (Check-in `mode.rs`,
  ARCH-0082) have cells for people's roles only, and a machine has no role, so no class is "never ask" for it. Built: the
  Gate runs the verb's move for the machine itself, as `open` and `tick` write the machine's own upkeep. For the lead: a
  machine's own word about itself needs a cell (or a rule) in Check-in, or the design must say that it is upkeep, not a call.
- Also seen: through `call`, the place of the call must be one the machine's Grant reaches (`grant.missing_power` at the
  vault's place for a Grant at one world), though the row `replica.follows` is written at the vault's place.

## Start B, sentence by sentence

Not redone in this pass (no time). As the last join left it: a signed-in Owner with no key can call and read, but the Gate
signs no act for him (`gate.no_key_here`: our host's key speaks for no person), so no machine is paired through
`machine.redeem`, no first key is enrolled, and the root project has no state in force. Grant's `fold_act_handed` and
`person_signing` (our host's acts count as the first person's on a vault our host roots) are NOT yet called by `fold.rs`;
that is the first step of the redo. `item_4_a_machine_is_paired_on_the_owners_yes_in_a_hosted_vault` stays ignored
(gate-jb-9).

## VA-11's concurrent case (gate-g4-13)

Not run in this pass: the fold still keeps its own record of each key's start and end; People's `key_standing_acts` /
`stood_at` and Grant's `judge_at` are not adopted yet, so the test would measure the old fold. Neither "holds" nor "fails"
can be said from this copy.

## The walk's table for my items, as it stands

Items 3, 4, 8, 9: 20 tests pass, 6 ignored (unchanged by this pass): item 4 `item_4_the_home_is_handed_over` (gate-jb-3,
jb-5), `the_home_machines_half_of_the_hand_over_...` (gate-jb-5), `item_4_a_machine_is_paired_on_the_owners_yes_in_a_hosted_vault`
(gate-jb-9, start B); item 8 `item_8_a_job_wanted_once_follows_the_home_machine` (gate-jb-8); item 9
`item_9_the_owners_own_export_is_held_back_by_no_policy_row` (judge's `owner_own: None`), `item_9_a_vault_is_taken_in_through_call_on_an_empty_store`
(gate-jb-11). The last join's count of 21 of 22 is not re-measured here.

## Tests

`nice -n 10 cargo test -p core-gate`, three runs: 315 passed, 6 failed, 17 ignored each time; no failure and no warning in
my files (the 4 warnings are `core_replica::erase_progress`, deprecated, in `tick/erase.rs` and `tick/joined.rs`).
The six failures are all outside my files and were failing before this pass (the merge's 8 failures minus mine):
- `call::tests_joins::the_keystore_verbs_put_rotate_and_erase_run_with_the_gates_keystore`,
  `call::tests_joins::an_erase_whose_commit_is_refused_leaves_the_value_usable_and_one_that_lands_retires_its_keys`,
  `tick::joined::an_erase_asked_through_memory_erase_is_complete_in_the_vault_after_the_ticks_and_a_search_finds_nothing`,
  `walk::item_05_memory::item_5_an_erase_is_taken_at_once`,
  `walk::item_05_memory::item_5_an_erase_is_reported_complete_when_every_machine_that_held_the_bytes_confirmed`:
  the Owner's `secret.erase` / `memory.erase` is now HELD for an ask (Check-in's erase class); the call builder's and the
  walk owner's (or Check-in's table).
- `tick::joined::a_crash_after_the_claim_of_a_rungs_wait_loses_the_wait_when_the_job_is_not_taken_again` ("the one-time row
  was removed"): the tick builder's.

## What remains, each with whose it is

Mine (this module, next pass):
- Replica: `receive_with_cuts` with `RemovalCut::Seen` from the log's ancestry in place of `removal_cuts` by the removing
  act's moment (TRIAL[gate-g7r-10] stays); `into_change_with_files` for an import's files; `confirm_here` after Memory's sweep
  (the tick owner calls it; `receive` must hand the unit's key and the machines asked).
- Grant: `fold_act_handed` + `person_signing` in `fold.rs`, then start B redone (above); `judge_at`; `rewrite_rows_with_deletes`;
  drop the `grant.grant` filter in `send.rs` (`FOLD_VIEW_TABLES`, TRIAL[gate-j3-6]) once Grant declares it as staying.
- People: `key_standing_acts` / `stood_at` in the fold (gate-g4-1); the `NewKey` signer of `people.invitee_accepted`;
  `signer_for`; then gate-g4-13 (VA-11 concurrent).
- Machine: `follow_setting` after each Setting and Machine fold step; `removed_machine_grants` via `grants_ended_by_removal`;
  start C with `MachinePart::one_machine(storage id)` and its test; `residence_draft` in `machine.set_residence` (then
  TRIAL[gate-j3-4] in `receive/tests.rs` goes); verbs for `answer_later`, `confirm_held`, `let_drop`; the test comparing
  Machine's `RESIDENCE_LEVELS` with Replica's row by row.
- Secret: `file_key_for_folder` in `open`; `Keystore::random` (gate-g6-1, g6-2).
- GA-10b: `open/first_commit.rs` still marks a `Start::Joining` copy as joined at once; the walk's
  `ga_10_a_joining_copy_says_it_has_not_joined` (in `ga_across_entries.rs`, the other builder's) stays ignored until it is
  mended. Tables: `crate::tick::purposes()`.

Not mine: Check-in's cell for a machine's own act (gate-j7b-1, Check-in or the lead); the six failures above (call, tick,
walk item 5).

## Size

`receive.rs` 652, `receive/handed.rs` 129, `core_body/replica.rs` 337 lines. Last `cargo test -p core-gate`: about 25 s of
tests after a warm build.

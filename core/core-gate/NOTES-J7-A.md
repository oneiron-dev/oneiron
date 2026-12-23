# NOTES-J7-A: the last join, part A, of the Gate

Builder: Claude Opus 5.5, wave 7, Sun 29 Nov 2026. Copy: `build/w7/j7-a/core`. Changed only files of part A:
`call.rs`, `call/tests_joins.rs`, `tick/markers.rs`, `tick/erase.rs`, `tick/joined.rs`, `walk/bench.rs`,
`walk/item_05_memory.rs`. About 30 minutes: items 1 and 3 of the brief are done, item 2 in part (one call), the rest is
listed under "What remains".

## Built (the mends, one line each)

1. The Owner's erase is HELD for his own confirm (Check-in second pass item 1, `AskTo::OwnProof`): the five erase tests walk
   the true path: held with its receipt, his go by hand through `checkin.answer` (`ConfirmByHand`, the held act's effect),
   one `tick` resumes it, then their old assertions (`call/tests_joins.rs` `Bench::erase_confirmed`, `walk/bench.rs`
   `confirm_own`, `tick/joined.rs`).
2. Walk 5.11 `item_5_an_erase_waits_for_an_ask`: `#[ignore]` lifted; it shows the page: one Owner, `ask.to ==
   AskTo::OwnProof(owner)`, no veto window, and nothing of the erase before his confirm (the row shown and found, no erase
   case); after his confirm and one tick the row is gone.
3. `tick/joined.rs`: `a_crash_after_the_claim_of_a_rungs_wait_loses_the_wait_when_the_job_is_not_taken_again` REMOVED with
   its table `CHECKIN_NOT_TAKEN_AGAIN` (Check-in's jobs now declare "may be taken again", and the overlay's `taken_again:
   false` is not what Run reads). Kept: its twin `..._loses_nothing_when_the_core_job_may_be_taken_again`; a job declared
   not taken again is still shown by `a_crash_after_the_start_of_a_repeating_job_not_taken_again_stops_the_job_for_good`.
4. `tick/markers.rs` `settle_one`: Check-in's `owed_markers(ask)` go into the act's `CommitPlan.clear` (the settled marker
   taken and the notice marker, when still owed), for the resume and for the drop.
5. `call.rs` (the apply step) TRIAL[gate-j7a-1]: a READ keeps no answer and, unless it was held, writes no `gate.call` row
   (`commit::commit_at` in place of `commit_call_at`); a read resumed from "held" ends its open key with no answer. Tested:
   `walk::item_05_memory::item_5_after_an_erase_no_kept_answer_of_a_read_holds_the_erased_words` (after an erase complete
   in the vault: 0 `gate.call` rows and 0 rows of the whole vault hold the words; the same read under the same call id
   reads again and finds nothing).
6. `tick/erase.rs`, `tick/joined.rs`: `core_replica::erase_progress` (deprecated by Replica) replaced by `carry_progress`.

## The walk, items of part A (before: 54 of 62 sentences in the whole walk)

| Item | Before | Now | Still ignored |
|---|---|---|---|
| 1 | 9/11 | 9/11 | 1.7 JOIN, 1.9 DESIGN |
| 2 | 8/10 | 8/10 | 2.3 GAP (People's `prove_invitee` now exists: not adopted yet), 2.8C DESIGN |
| 5 | 12/14 | 13/14 | 5.8b GAP (no clearance band on a Grant or role) |
| 6 | 6/6 | 6/6 | |
| 7 | 4/4 | 4/4 | |
| 10 | 5/6 | 5/6 | 10.6 GAP (another machine's bodies) |
| GA | 10/11 | 10/11 | GA-10b JOIN |

Whole walk now: **55 of 62** (5.11 passes). Added beside the sentences, not counted: the kept-answer test of item 3.

## The three commit counts

- **An act that asks**, call to done: held 1 + answer 1 + the tick 2 (the act, the feed's acknowledgement `gate.tick`)
  = **4** (J2 counted 6; the settled and notice clears now ride in the act's commit). An Owner's erase held for his own
  confirm: the same, 4 to its first commit.
- **One due job's firing**: the tick wrote **7** commits (5 receipts under the job's name). Unchanged: Run's
  `claim_and_start` / `close_and_answer` / `claim_due_and_start` are not adopted (see below).
- **One send** (`secret.use` through the broker): the act 1 (intent written) + `effect::work` 4 = **5** (printed by
  `call::tests_joins::a_use_of_a_secret_is_journalled_and_the_value_is_placed_only_at_its_one_send`). Unchanged: Run's
  joined commits are not adopted in `effect.rs`.

## Not built as designed

- **TRIAL[gate-j7a-1], the kept answer of a read.** GA-3 keeps the first answer of a call; the Gate kept it for reads too,
  so an erased note's words stayed in two `gate.call` rows (`packs/notes/NOTES.md`, notes-23). Chosen from DESIGN.md part 5
  ("Every act leaves a receipt unless it is a kind the core itself lists as leaving none (a plain read; ...)") and GA-3 (an
  act that was APPLIED): a read applies nothing, so it keeps no key of a call and no answer. Built: no `gate.call` row for a
  read; a repeat under the same id reads again. A plain read leaves no receipt either since row
  plain-reads-leave-no-signed-receipt (`call::plain_read`, `commit::commit_plain_read_at`: the kind is judged by the Gate, not
  declared); a read that was held keeps its open key and ends it with no answer. A trial point for the owner:
  a repeated read answers what is seen NOW, not what was first shown.
- **The Owner's own confirm is K for an agent Owner** (Check-in's exact call 1): `checkin.answer` hands `Strength::HostWord`
  (verbs-b-22), so an agent Owner's `HolderKey` confirm is refused; only `ConfirmByHand` works, and the tests use a human
  Owner.

## What remains, and whose

- Item 2, NOT adopted (part A's, next pass): People's `prove_invitee`, `people.invitee_accepted` (a `NewKey` signer, which
  also needs the fold's standing check: `fold.rs`, the second builder's), `signer_of`/`signer_for` in `call/sign.rs`, and walks
  2.3 and 2.8; Secret's `prepare_erase` / `finish_erase` / `resume_erases` and `Keystore::random`; Check-in's `settled_go`
  in the resumed act's receipt, `withdraw_by_gate`, `ladder_with_waits`; Grant's `pack_give_draft`, `take_back_drafts`;
  Run's `claim_and_start` / `close_and_answer` / `claim_due_and_start`, `next_try_after_unknown`, `work_of_occurrence`,
  `after_restart`; Memory's `purge_step` / `sweep_step` / `carry_step` / `erase_progress` and `WriterClass::Core`.
- The lead (`types.rs`): `Ports` has no port for Secret's `hand_over_to`; it needs a field such as
  `pub sandbox: Option<Arc<dyn core_secret::custody::Sandbox + Send + Sync>>`. The hand-over stays as it is.
- The second builder (`receive/`): `receive::tests::rp_6_b_is_sent_only_what_its_grant_admits` fails (line 601: the row
  inside B's Grant is not among the units A sends). It failed before any change of this join and touches no file of part A.
- Check-in / the design: checkin-19 (CK-2 against the Owner's own confirm) and checkin-24 (the hold has no end).

## Tests and size

- `nice -n 10 cargo test -p core-gate`, three runs: **321 pass, 1 fail (rp_6_b, receive's), 16 ignored**, no warning.
  Before this join: 314 pass, 7 fail, 17 ignored.
- One run of `cargo test -p core-gate` after a change: about 1 min 50 s on this machine (shared with the fleet).

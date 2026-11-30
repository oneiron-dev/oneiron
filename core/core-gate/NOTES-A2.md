# NOTES-A2: the Gate, part A, adopting the lower crates' second passes

Builder: Claude Opus 5.5, wave 8, Sun 29 / Mon 30 Nov 2026 (23:47 to 00:10). Copy: `build/w8/a2/core`. Changed only part A's
files: `judge.rs`, `call.rs`, `call/hands.rs`, `call/sign.rs`, `call/invitee.rs` (new), `call/tests.rs`, `call/tests_joins.rs`,
`core_body/people.rs`, `core_body/secret.rs`, `tick/due.rs`, `tick/owed.rs`, `tick/markers.rs`, `tick/tests.rs`,
`tick/joined.rs`, `effect/step.rs`, `effect/tests.rs`, `walk/item_02_people_and_grants.rs`.

## Per item

| Item | State |
|---|---|
| 1. The second person | DONE in the Gate; the rooted accept stops at `fold.rs` (the other builder's) |
| 2. Secret's two-phase erase | DONE, with the witness path behind one function (one line switches it) |
| 3. Run's combined moves | PARTLY: the tick's four calls and the first send's one; `next_try_after_unknown` not |
| 4. Memory's step functions, Replica's `confirm_here` | NOT started |
| 5. Check-in's and Grant's small calls | NOT started |

### 1. The second person (the mends, one line each)
- `people.invite` takes `by_link: bool` (`InviteArgs`). With `by_link`, the Gate's step (`call/hands.rs`, `invite_by_link`)
  draws the link's 32-byte secret with `Keystore::random`, calls People's `invite_by_link`, and in a rooted vault has the
  inviter's key co-sign the terms under `PURPOSE_INVITER_ADMISSION` (a signature, not an act: no number is taken). Only the
  commitment is written. The secret goes back to the host once, beside the answer, as `HandedValue { answer, value }`
  (`After::Link`); the kept answer is `Invited` alone. Tested: no row of the store holds the secret's bytes.
- `people.invite` is now routed in both starts (a link needs the Gate's random bytes; without `by_link` and with no root the
  body runs as before).
- New verb `people.accept_invite` (form `AcceptInviteArgs { invitation, secret, class, signed }`), the one verb of
  `judge::INVITEE_VERBS`. A key that speaks for nobody and no machine, on that verb, goes to People's `prove_invitee`
  (`judge::prove_invitee`); the presented signature is over `invitee_message(challenge, invitation)` under
  `PURPOSE_INVITEE_PROOF`. The seam that refused "not built in People yet" and its test stand-in are gone (gate-ja-2 mended).
- The prepare step and the land step (`call/invitee.rs`): `Gate::prepare_invitee_accept(&req, times) -> ActBody` proves the
  invitee and returns People's `invitee_accept_draft` framed as the new key's first act (number 1, the sorted heads, the
  authority moment); it writes nothing. The land is `Gate::call` with `signed: Some(act)`; `Step::AcceptInvite` calls
  `accept_by_invitee` and appends the signed act as it is. With no root the land goes at once with `signed: None` (rows).
- `call/sign.rs`: the Gate's own `SIGNED_BY` table is gone; `DraftToSign::of` asks `core_people::signer_for` for People's
  kinds; Vault's hand-on of the root stays in `OTHER_SIGNERS`; a `NewKey` signer is never the Gate's (`gate.no_key_here`).
- The accept's input carries the link's secret, so it is never held (`carries_a_value`).

**Can a second person now accept and act on their own proof?**
- Start C (no root): they ACCEPT on their own proof. Walk 2.3 passes: bob's device is proved by the link, the act is bob's,
  under no Grant, and bob is in. They cannot ACT afterwards: their key binds to nothing with no root (2.8 in start C,
  TRIAL[people-19], a design gap).
- Start A (rooted): everything up to the land works and is tested (`an_invitee_is_proved_by_the_link_and_given_their_own_accept_to_sign`:
  wrong secret refused `people.invitation_secret_wrong`, nothing written, the body is `people.invitee_accepted` by bob's new
  key, number 1). The land is refused `gate.act_not_counted`: the fold holds the act aside because its signer has no standing
  before it (`fold.rs`, `!folded.values.standing.contains_key(&act.body.signer)`). Two tests carry the full assertions and are
  ignored "needs the fold to let a NewKey signer through (fold.rs)": `call::tests_joins::an_invitee_accepts_on_their_own_proof_and_their_new_key_speaks_for_them`
  (bob is in, his key speaks for him, a second accept is refused, with a role he searches by his own key) and
  `walk::item_02::item_2_the_invitee_accepts_the_invitation_in_a_rooted_vault`. Run with `--ignored`, both stop at that word.

### 2. Secret's two-phase erase
- `core_body/secret.rs` `erase_rows`: `custody::prepare_erase` (pure) in place of the scratch keystore; the batch owes
  `secret.retire_keys` about the value. `retire_after_commit(keystore, pending, proof)` after the commit.
- TRIAL[gate-a2-4]: `finish_erase` demands the Store's witness, which this copy's Store does not give. The present path is
  kept behind that one function: with no witness on the proof, `custody::resume_erases` on the record as committed. The one
  line that switches: delete the `if proof.witness().is_none()` branch in `retire_after_commit` once `open` calls
  `WriteHandle::take_witness_key(keystore.commit_witness_key(..)?)`.
- `resume_erases` at the tick: `tick/owed.rs` `keys_to_retire`, a row of `tick::markers::MARKERS`; it clears each marker
  whose record reads erased. Tested: the erase's batch owes the marker; after the resuming tick it is cleared.
- `Keystore::random`: used for the link's secret; no other file of part A drew random bytes.
- Not done: the same resume at `open` (`open.rs` is the second builder's).

### 3. Run's combined moves
- Tick (`tick/due.rs`): `claim_due_and_start` (commits A and B into one; on `run.grant_gone`, `core_schedule::refuse` in its
  own commit, C35); `close_and_answer` for a firing ended in the tick (the try's end and the Schedule's answer in one);
  `answer_started` reads `started_work` and `answer_for_started`; `work_of_occurrence` in place of the Gate's own
  `work_of` and `work_of_started` (both removed, tick-10).
- Effect (`effect/step.rs`): the first send's `enqueue_and_start`, joined with the intent in one commit, then the send
  (`send_on_started`, split from `start_and_send`). A refused commit with `gate.power_ended` writes nothing and refuses the intent.
- Not adopted: `next_try_after_unknown` (the idempotent "cannot tell" and the Owner's "send again"), `outcome_unknown`,
  `claim_and_start` for a ready next try, `reclaim_unstarted`. The idempotent path meets a Running try of this process, and
  Run's move wants it unconfirmed first: two Run moves would have to be chained into one batch.

## The commit counts (printed by the joined tests)
- An act that asks, call to done: **4** (unchanged).
- One due job's firing: **5** commits by the tick, 3 receipts under the job's name (was 7 and 5).
- One send (`secret.use` through the broker): the act 1 + `effect::work` 2 = **3** (was 5).

## The walk, items of part A
- Before: 55 of 62 sentences in the whole walk. Now 2.3 passes in start C (it was ignored), and its rooted half is a test
  of its own, ignored for `fold.rs`. Counting 2.3 once: **56 of 62**; counting the rooted half as its own sentence: 56 of 63.
- Still ignored in part A: 1.7 JOIN, 1.9 DESIGN, 2.3 in start A (`fold.rs`), 2.8 in start C (DESIGN, people-19), 5.8b GAP,
  10.6 GAP, GA-10b JOIN.

## Not built as designed
- **TRIAL[gate-a2-1]** `ProvedActor::Invitee` (frozen in `gate.held` as `FrozenActor`) keeps People's first-pass `Proved`.
  People's `ProvedInvitee` has no serde form, so it rides inside `Proved` as the proof of its key (strength Key, never owner
  grade) and `judge::invitee_of` reads it back.
- **TRIAL[gate-a2-2]** The fixed `CallAnswer` has no answer "sign this first", and the Gate keeps no state between a host's two
  steps. Built: `Gate::prepare_invitee_accept`, a second door beside `call` that proves and drafts and writes nothing; the land
  is an ordinary call whose input carries the signed act. If the heads move between the two steps the act names older
  parents, which the fold takes.
- **TRIAL[gate-a2-3]** The Gate keeps one signing key (gate-g6-15). People's `OwnerGradeKey`, `OurHost`, `NamedKey` and
  `Machine` all map to that key; the fold judges whether it counts.
- **TRIAL[gate-a2-4]** The witnessed finish of an erase (above).
- The decline of an invitee: `people.decline`'s form carries no secret, so People cannot prove its caller; it is no longer an
  invitee's verb. An invitee who declines needs a form like `AcceptInviteArgs` (left out: nothing walks it).
- Start B (our host): a link invitation by a signed-in inviter needs our host's co-signature (`TRIAL[people-23]`); the Gate's
  `signer_for` gives no key for a sign-in, so it is refused `gate.no_key_here`. Not walked.

## What remains, and whose
- `fold.rs` (the second builder): let a `NewKey` signer through check (b) (`signer_of(&kind).signs_before_standing()`), with
  `Handed::power` judged for `power_judged_for` (the inviter). Then the two ignored tests above should pass with no change here.
- The Store (its builder): the three witness lines; then `open` takes the witness key and the one line in
  `retire_after_commit` goes.
- `open.rs` (the second builder): `resume_erases` at `open`; `recover_after_restart`.
- Part A, next pass: item 3's `next_try_after_unknown` / `outcome_unknown` / `claim_and_start` / `reclaim_unstarted`;
  item 4 (Memory's `purge_step`, `sweep_step`, `carry_step`, `erase_progress`, `WriterClass::Core`; Replica's `confirm_here`);
  item 5 (Check-in's `settled_go`, `withdraw_by_gate`, `ladder_with_waits`; Grant's `pack_give_draft`, `take_back_drafts`).
- The design: 2.8 in start C (people-19).

## Tests and size
- `nice -n 10 cargo test -p core-gate`, three runs at the end: **331 pass, 0 fail, 17 ignored** each time, plus 1 doctest
  (the baseline was 330, 0, 16). No warning from the crate. The `walk::` tests alone: 62 pass, 13 ignored.
- One run after a change: about 15 s of tests, 1 min with a rebuild, on this machine (shared with the fleet).
- `call/invitee.rs` 88 lines (new).

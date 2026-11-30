# core-gate, module G4: the folded state and the fold step

Builder: Claude Opus 5.5, Sun 29 Nov 2026, wave 3. Copy: `build/w3/g4-fold/core`. Files: `crates/gate/src/folded.rs`,
`crates/gate/src/fold.rs`.

## Built

- **`Folded`** (`folded.rs`): the fixed fields kept, plus `copies` (Replica's `CopiesPart`; Replica keeps the rule of
  `replica.no_other_machine_left` and the fixed fields had no place for it) and `values`, made once per folded state: the
  whole log's `Ancestry`, the fold's order, the start and end act of every key's standing (`KeyStanding`), the role table's
  value and the `RoleTable` read once from it, Grant's `owners`, the last root key.
  `Folded::empty()` kept. Added: `from_log(view, cx)`, `from_rows(view, cx)`, `at_open(view, cx)`, `rooting()`,
  `owners()`, `role_value()`, `role_table()`, `ancestry()`, `order()`, `standing_of(key)`, and `FoldContext` (tables, clocks,
  this machine, this copy; `FoldContext::of(read)`).
- **The fold step** (`fold.rs`), in the order vault's notes ask for, all in one batch:
  a. `core_vault::append` (the frame against the log's rows; `AlreadyInLog` gives `Known`, a missing parent `HeldAside` with
     only Vault's held rows), then `core_vault::fold_frame` (against Vault's part);
  b. the signer's standing at the act's parents: the key's start act is among the act's ancestors and no end of it is held.
     A key no act of the fold ever made known: held aside through `log::hold_signer_not_known`, out of the log;
  c. the dispatch by a table made once from the seven `ACT_KINDS` lists (`kind_owners`), each notion called with exactly the
     values it wants (list below); a kind no notion owns stays in the log and counts for nothing (`gate.kind_not_owned`);
  d. the checks no notion can make alone (list below);
  e. `log::record_verdict`, `log::wake_for_signer` for every key that stands now and did not before, and the views of the
     parts that changed: Grant's `rewrite_rows`, Setting's `projection`, Machine's `rewrite_rows`, the standing on People's
     person rows, Project's `refresh` when the Owners or the rooting changed;
  f. `next`, the moved state. A refusal keeps the act in the log with its verdict and changes nothing but Vault's frame
     (the signer's sequence moves for every stored act, second design E.6).
- **Entries for the next wave**: `fold_one` (the fixed seam), `fold_run` (the acts of one commit, chained), `retry_held` (for
  `tick`, one chained step per `vault.retry_held` marker), `refold(read, from)`, `check_ways_remain(before, after)` (choice 19,
  for `call`), `removed_machine_grants`. The steps of one `Vec<FoldStep>` are joined in order into ONE commit; expectations on
  rows an earlier step wrote are already left out; the last `next` is the state after them.
- **A late or concurrent act** is folded by folding the whole log again (`fold_log`), with every verdict that changed rewritten.
  The trigger is "some act already folded is not among the new act's ancestors", not only "it sorts before them"
  (`refold_from`): Vault's VA-6 looks for rival hand-overs in the WHOLE log's ancestry, so the first of two rivals folds
  differently once the second is in the log, wherever the second sorts. With that trigger the incremental state equals
  `from_log` on the same log by construction (VA-9; tested).
- **The rooting of a start-C vault**: when the first act counts, every other part is emptied (People's and Grant's notes: the
  rooting commit folds into empty parts; a Grant part made from rows refuses the first Grants as given twice).
- **Tests**: 12 of G4 (14 in the crate with the lead's 2), all pass, and one timing test run by hand (`#[ignore]`). Start A from an empty state to an Owner who admits a
  person and gives a Grant, with its row and verdict in the same commit; a give without the power, kept and refused; GR-5 both
  halves (People's leave, Grant's take-back); VA-9 and GR-3, two machines, two arrival orders, equal parts and equal to
  `from_log`; VA-10, an act held aside for its parent (the signer's enrolment) and counted at `tick`; a signer never known,
  held aside; the same act twice; VA-12, `from_rows` equals each notion's own `part_from_rows`, then the rooting; VA-3, the
  fold counts what the commit check refuses; the table of kind owners; a refold of an unchanged log writes nothing; the VA-11
  gap (gate-g4-13).

### The values each notion's rule is handed (trial point 1)

| Notion | Signature as built | What the Gate fetches for it |
|---|---|---|
| Vault | `fold_frame(&mut VaultPart, &SignedAct)`, `fold_act(&mut VaultPart, &SignedAct, &Handed { ancestry, kit_anchor })` | the whole log's ancestry; the kit's anchor = an Owner's recovery root when it signs |
| People | `fold_act(&mut PeoplePart, &SignedAct, &Handed { rooting, power, person_is_owner, person_is_last_owner, signer_is_machine, now })` | the person the act is about and the power the kind needs, by reading People's payloads in the Gate; Grant's `judge_with`, `is_owner`, `would_leave_no_owner`; Machine's `stood_at` |
| Grant | `fold_act(&mut GrantPart, &SignedAct, &PeoplePart, &Value, &ParentChain, &BTreeSet<ActId>)` | People's part, the role table's value, the chain (empty, gate-g4-7), the act's ancestors |
| Machine | `fold_act(&mut MachinePart, &SignedAct, &Handed<'_> { rooting, people, grants, ancestry, power, signer_joined })` | the parts by reference, Grant's judgement of `machine.name_agent`, this copy's `joined` |
| Setting | `fold_act(&mut SettingPart, &SettingAct { id: Id, kind, payload }, &ActProofs { decider, power_live, doubt, kin }, &KeyTable)` | plain parts of the act; the decider and its power from People and Grant; the key table |
| Secret | `fold_act(&mut SecretPart, ActParts { kind, payload, signer }, &ActFacts { signer: SignerStanding, may_hold })` | plain parts; the signer's standing; the keys of the machines that are in |
| Replica | `copies::fold_act(&mut CopiesPart, &SignedAct, &BTreeSet<PublicKey>)` | the owner-grade keys of the Owners |
| Pack | none: `pack.install` has no rule (Pack's notes) | counts for nothing in a rooted vault |

Six shapes, three ways to pass the act (whole, plain parts, id-kind-payload), and four kinds of value bag (a struct of
answers, positional values, a struct of references, a struct of proofs). One common form would be
`fn fold_act(part: &mut XPart, act: ActParts<'_>, facts: &Facts<'_>) -> Result<(), Refusal>`, where `ActParts` is the frame
as plain values (id, kind, payload, signer's key id, parents, at) declared low enough for Setting and Secret to name, and
`Facts` one value the Gate fills from a per-kind declaration each notion exports beside `ACT_KINDS`:
`fn needs(kind, payload) -> Needs { power, about: Option<PersonId>, keys_started, keys_ended, place }`. Then the Gate would
never decode a notion's payload (today it does for People, Machine and Vault, gate-g4-5) and every answer about standing
would be computed once, at the act's parents, with the ancestry.

### The checks across notions (trial point 3), and where each lives

| Check | Carrier | Where it lives |
|---|---|---|
| The last Owner is never put out | GR-5; grant-8, People's notes | the fold: `would_leave_no_owner` handed as `person_is_last_owner` before People's `person_put_out` |
| The last Owner's Grant is never taken back | GR-5 | Grant's own rule (no Gate code) |
| One way to own and one way to open remain | VA-3, choice 19 (C25) | NOT the fold: `check_ways_remain`, for the commit of a change made on this machine (an act that arrived is folded whatever it leaves). People's `check_commit` with Grant's Owners; Secret's half not built |
| The first Grants are signed by the root | none says it: Grant's `first_grants` checks no signer and cannot see Vault | the fold (`gate.not_the_root`) |
| A Grant goes to a person or a machine that is in | grant-1 (a holder is a plain id) | the fold (`gate.holder_not_in`) |
| A removed machine's Grants end | machine-15 | cannot live in the fold (Grant's part changes only by Grant's acts): the remover signs the take-backs (`removal_drafts`); `removed_machine_grants` lists what is left for `tick` and for a judgement |
| A Setting write's `seen` acts are among its ancestors | Setting's notes | the fold (`gate.seen_not_ancestor`) |
| Start B: the owner's own binding ends "the account alone vouches" in Vault's part | Vault's notes | the fold, after People's `human_binding` counts (`VaultPart::owner_key_enrolled`) |
| A key that stands now wakes the acts held for it | Vault's notes | the fold (`wake_for_signer`) |
| "A reader takes a lapse only when its own clock is past the end" | grant-10 | not built: it would make the fold of one log depend on this machine's clock and break VA-9; the judgement already refuses the Grant at `now >= end` |
| The Owners or the rooting changed: Project's state in force made again | project-13 | the fold's views (`refresh`); a project whose refresh refuses keeps its row |

## Not built as designed

- **TRIAL[gate-g4-1]** Vault's notes (vault-10) ask every part to record the act that started and ended each standing.
  People's part records none; Machine's records them for machines, Grant's for Grants and take-backs. Built: the Gate keeps
  `KeyStanding { since, until }` for every key itself, from the parts before and after each counted act (a key stands when it
  is the root, a live or enrolled key of a person who is in, or a machine's key that is in).
- **TRIAL[gate-g4-2]** The brief's `Folded::from_log(view)` and `from_rows(view)` cannot fold: Setting's rule needs the key
  table and People's the clock. Built with a `FoldContext`. No checkpoint: the trial folds from the first act. A real `open`
  starts from the last checkpoint, which must hold every part AND the values above (ancestry, standings), not only Vault's.
- **TRIAL[gate-g4-3]** Choice 19's "one way to open" is Secret's half (TRIAL[people-14]) and is not built. And VA-3 is a check of
  a commit made on this machine, so it cannot be a step of the fold, which is the same for `open`, `call` and `receive`.
- **TRIAL[gate-g4-4]** A held act that the frame refuses when retried leaves the held rows and is not in the log. The fixed
  `FoldOutcome` has no word for "set aside"; it answers `Refused`. The word of every refusal is in the verdict row of the
  batch, not in `FoldStep`.
- **TRIAL[gate-g4-5]** No notion says which person its act is about, which power its kind needs, or which keys it starts or
  ends. The Gate reads People's, Machine's and Vault's payload types itself (`person_about`, `keys_named`). See the common form.
- **TRIAL[gate-g4-6]** Step 2, 3.3: "People, Machine and Grant say what standing the signer had in the state as it stood at the
  act's parents". Grant's `judge` takes the part as folded so far and no ancestry, so the power handed to People and Machine
  comes from the fold's order, not the parents: a concurrent give folded earlier counts for an act that did not know of it.
  Only Grant's own `fold_act` takes the act's history.
- **TRIAL[gate-g4-7]** Grant's `fold_act` wants the chain of parents of the act's place; it is made from Project's rows, and
  the rows as they stood at the act are not kept. The trial hands the empty chain (right for a reach of the whole vault).
- **TRIAL[gate-g4-8]** Setting's `Actor` has no "the root". The rooting's batch act, signed by the root key for rows the first
  person made on the one machine, is decided by the first person with a live power.
- **TRIAL[gate-g4-9]** No Setting key declares the power that sets it (`set_by` not built): a power is live for an Owner only;
  anyone else's write is a safe move on their own rows or a proposal.
- **TRIAL[gate-g4-10]** Scope has no place for the whole vault (vault-7, grant-2, machine-12, setting-2). Grant's and Machine's
  views are written at Vault's `log_place()`. The lead should name one place for the vault's own rows.
- **TRIAL[gate-g4-11]** A changed Setting value's hook (jobs armed again, waits cleared, seam 9) is not written by the fold
  step; the commit must apply `KeyDecl::on_change` for every slot the projection changed.
- **TRIAL[gate-g4-12]** `refold(read, from)` folds from the first act whatever `from` says: no state per act is kept.
- **TRIAL[gate-g4-13]** VA-11: "every end of that power which this machine holds has the act among its own ancestors". The
  fold sees only the ends folded BEFORE the act. A key's removal made concurrently with an act signed by that key stops the
  act only when the removal sorts first (test `an_end_of_a_key_concurrent_with_its_act_stops_the_act_only_when_it_sorts_first`).
  Every machine agrees (VA-9 holds), but in half of the id orders VA-11 does not. Grant escapes it for its own kinds because
  its take-back voids concurrent gives when it is folded; People's and Machine's ends do not (machine-8 says the same). A fix
  needs the ends of the whole log before the fold (a pre-pass over claimed ends, then a fixpoint, since an end counts only if
  its own signer stood), or a state per act.
- **TRIAL[gate-g4-14]** (found by a test, no code mark) In start A the owner's key is the vault's root. People's
  `key_removed` of it (a lost device) leaves it the root: it still stands for the frame and for Vault's kinds, and only the
  notions that ask People find it speaks for nobody (test `va_3_...`). The design should say whether removing the root key as
  a person's key ends the root too, or whether start A's root must be a key apart from every device key.
- **TRIAL[gate-g4-15]** Step 2, 4.5: "a signed act whose signer the fold does not know yet is held aside". With standing judged
  at the act's parents and every parent present (the frame holds an act whose parent is missing), the standing at the
  parents is final: an act held for an unknown signer can only end refused, never counted. The task's case "held aside, then
  counted after the key's enrolment arrives" is the frame's hold for a missing parent (the enrolment is a parent); tested so.
- **line-8, decided**: in start C Machine's part is EMPTY. "This copy is the one machine: it has no profile" (step 2, 4.5), and
  a `MachineRecord` needs a machine key that a vault with no root never made. So Line refuses every hold on such a vault, as
  Line's builder built it. Line (or the value the Gate hands it) must treat "no root: this machine is the issuer" itself.
- **Smaller**: the views of the rooting of a start-C vault: Grant's `rewrite_rows` never deletes, so the start-C Grant rows
  (ids from the receipt) stay on disk beside the rooted ones (ids from the act); the fold holds only the new. People has no
  view function and a person's label is in no act: a person admitted by an act that arrived has a row only if the row
  arrives too. `next.store_seq` is the seq of the view folded on; the commit sets the seq that landed.

## The trial points asked for, plainly

1. **The shapes of `fold_act`**: six, listed in the table above, with one common form proposed.
2. **Standing at the parents from parts that record start and end acts**: enough for the START (the start act must be an
   ancestor, a set lookup and one ancestry walk), and for an end folded BEFORE the act. Not enough for a concurrent end that
   sorts after the act (gate-g4-13): that needs either every end of the whole log known before folding (a pre-pass and a
   fixpoint) or a state per act. Grant's judgement has no "at the parents" at all (gate-g4-6).
3. **The checks across notions**: the table above; four live in the fold, one in the commit (VA-3), one cannot live in the
   fold (a removed machine's Grants), one is not built (the lapse by the reader's clock).
4. **Total order and "a remove wins over a give made without knowing of it"**: they agree for Grant's kinds: a give folded
   after a concurrent take-back is refused, a take-back folded after a concurrent give voids it. Tested: two arrival orders
   give the same state and the holder keeps nothing; the ids are random per run, so each run takes one of the two cases. They do not agree for People's and Machine's ends (gate-g4-13).
5. **The cost of folding again after a late act**, measured in the debug build on this machine (test `fold_cost_...`):
   a step at the tip 33 ms (109 acts) and 43 ms (409 acts); a concurrent step folded again 1.75 s (109) and 6.9 s (409), of
   which checking every signature once is 1.6 s and 6.2 s. Every step pays two signature checks (Vault's `append` and
   `fold_frame` each check); a refold pays one per act of the log, again, for acts the frame checked when they were
   appended. Without the signatures a refold grows faster than the log (0.13 s for 109, 0.69 s for 409: each act walks the
   ancestry and clones its part). The trigger is any concurrent arrival, so between two machines that both write, most
   arrivals fold again. A real fold must: trust the signature of an act already in the log (or keep a mark that it was
   checked); keep states of every part at checkpoints, and fold again only from the last checkpoint before the first act
   concurrent with the newcomer; and hold the ancestry as Vault's #9052 does, so "is X an ancestor of Y" is not a walk.

## Open questions and choices marked

`CHOICE[C25]` (step 2, 19: the Gate's check that a way to own remains) at `check_ways_remain`. No OPEN mark: none of S1-Q1 to
S3-Q2 or step 0's points changes this module. Lower crates' TRIAL ids cited where the fold carries them: vault-10, vault-11,
people-11, people-14, grant-1, grant-2, machine-15, project-13, line-8.

## Invariants not tested here

- VA-6 through the Gate (two hand-overs of the root that fence each other): the refold trigger is built for it; Vault's own
  tests show the rule; no Gate test.
- VA-11 for a concurrent end that sorts after the act: not held (gate-g4-13); the test shows the gap.
- VA-3 in the commit: `check_ways_remain` is tested; that `call` runs it in every commit of a change of keys is G6's and G5's.
- GR-8, MA-2 across machines, SG-1 with real proofs, PE-6 through start B: their rules are folded through the Gate, but no
  test here drives start B or a pairing.

## Lifted

Nothing. The overlay view (`Work`) follows the private `Overlay` of `core_vault::log`, written again with expectations left
out for rows an earlier step wrote, as `append_many` does.

## For the lead

- G6 (`open`, `call`): build the rooting commit in this order: the first act, the admissions, Grant's first Grants, the
  owner key's enrolment, the recovery root, the first machine, Setting's batch. People must be handed "the first person is
  an Owner" for the enrolment, and only Grant's first Grants make it true (People's notes say "from Grant's default Grants
  of the same commit"). Run `check_ways_remain(read.folded, last next)` for a commit made on this machine that changes keys,
  owners or recovery. At `open` use `Folded::at_open`.
- G5 (`commit`): join a `Vec<FoldStep>`'s batches in order; set `next.store_seq` to the landed seq; apply Setting's
  `on_change` for slots the projection changed (gate-g4-11). G7 (`tick`): call `retry_held` and clear the markers it read;
  draft take-backs for `removed_machine_grants`; append `people.key_removed` for the owner keys of a person whose Owner
  standing ended (People's notes).
- Vault: `fold_frame` checks the signature again; a refold of n acts pays n checks (see the cost). Fork evidence (vault-8)
  and the place of the whole vault (vault-7) are still open.
- People: a part that records the act behind each key, and a function that says the person an act is about and the power
  its kind needs (gate-g4-1, gate-g4-5). Grant: a `judge` at the act's parents (gate-g4-6). Pack: a rule for `pack.install`.
- The fixed `FoldOutcome` has no "set aside" and `FoldStep` no word (gate-g4-4).
- Words added in `fold.rs` and `folded.rs` (join them into `words.rs` at the merge): `gate.signer_without_standing`,
  `gate.kind_not_owned`, `gate.not_the_root`, `gate.holder_not_in`, `gate.seen_not_ancestor`, `gate.rooted_store`; listed by
  `fold::words()`.
- `Folded` gained the fields `copies` and `values`: a module that builds `Folded` by a struct literal must use
  `Folded::empty()` instead.
- Outside crates added: none.

## Size

- `folded.rs` 251 lines; `fold.rs` 1,361 lines, of which 825 code and 536 tests. 12 tests of G4 pass; 1 ignored (timing).
- Last `nice -n 10 cargo check -p core-gate`: 0.4 s (the first of the copy, with every lower crate: 18 s). Last
  `nice -n 10 cargo test -p core-gate`: 2.3 s, the tests 1.6 s (most of it signature checks in a debug build).

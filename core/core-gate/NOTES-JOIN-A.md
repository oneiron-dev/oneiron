# core-gate, final join, part A: `call`, `tick`, `effect`, `commit`, `judge`, the core's bodies, walk items 1, 2, 5, 6, 7, 10 and GA

Builder: Claude Opus 5.5, Sun 29 Nov 2026, wave 6. Copy: `build/w6/join-a/core`. Files changed: `call.rs`, `call/{sign,held,hands,tests,tests_joins}.rs`,
`tick.rs`, `tick/{markers,due,waits,upkeep,people_jobs,erase,tests,joined}.rs`, `effect/step.rs`, `judge.rs`,
`core_body/{people,secret,pack,grant,vault,part_a,part_b}.rs`, `walk/{bench,test_pack}.rs`, walk items 1, 2, 5, 6, 7, 10 and
`ga_across_entries.rs`; this file. Nothing else in the copy (not `open/`, `receive/`, `tables.rs`, `verbs.rs`, `fold.rs`,
`folded.rs`, `core_body/{machine,replica}.rs`, walk items 3, 4, 8, 9).

## The walk's table for these items, as it stands now

Every row was run again with `--ignored`; a row marked IGNORED fails today for the reason given.

| # | Sentence of the design | Result | Kind | Blocking place | Reason, in one line |
|---|---|---|---|---|---|
| 1.1 | Be made by its first act (start A) | PASSES | | | |
| 1.2 | Be made by its first act (start B) | PASSES | | | |
| 1.3 | Be made (start C, rooted later) | PASSES | | | |
| 1.4 | its first Owner, a human | PASSES | | | |
| 1.5 | its first Owner, an agent | PASSES | | | starts A and C with `first_person_kind(Agent)` (was GAP gate-g6-7, mended in `open` before this join) |
| 1.6 | its root project (starts A and C) | PASSES | | | |
| 1.7 | its root project (start B) | IGNORED | JOIN | `open/rooting.rs` (gate-g6-16) x `core_project` fold (project-2) | nobody can seal the root project at a hosted rooting, so it has no state in force |
| 1.8 | a way back in (start A) | PASSES | | | |
| 1.9 | a way back in (starts B and C) | IGNORED | DESIGN | step 1 item 1 vs step 2 4.5 | step 2 makes B and C with no way back in; step 1 says every vault has one |
| 1.10 | be opened again | PASSES | | | |
| 1.11 | the host proves the Owner with the key `open` made | PASSES | | | rewritten: the host's proof is `Gate::present_signing_key` (gate-j1-12), the receipt names the Owner |
| 2.1 | Invite, human or agent, one verb (no root) | PASSES | | | the invitation's end is armed by the invite |
| 2.2 | Invite ... (rooted vault) | PASSES | | | signed admission; the invitation's end armed in the invite's commit |
| 2.3 | the invitee accepts | IGNORED | GAP | `core_people::proof` (verbs-b-6); `judge.rs` `PROVE_INVITEE` | People proves only a person who is in; the Gate's half is built and refuses `gate.invitee_proof_not_built` until People gives a proof (gate-ja-2); the test is written in full |
| 2.4 | give a role | PASSES | | | the Owner accepts in the invitee's place (by hand, 2.3) |
| 2.5 | give a Grant written by hand | PASSES | | | |
| 2.6 | show who is in, and each Grant | PASSES | | | |
| 2.7 | take a Grant back | PASSES | | | |
| 2.8A | the person given a role acts under it until it is taken back (rooted vault) | PASSES | | | split from 2.8: bob's key enrolled, he writes under Member, refused after the take-back |
| 2.8C | the same in start C | IGNORED | DESIGN | step 2 4.5 start C; `core_people::prove` | with no root only the one owner can be proved and no key can be bound: `people.key_not_bound` |
| 2.9 | Bring the Owner back in after a lost device | PASSES | | | started with the recovery root's proof, signed by that root (gate-ja-1), the landing armed and landed by the tick, the new device acts |
| 5.1-5.7 | keep, read back five ways, a row at another place | PASSES | | | |
| 5.8a | a reader whose Grant reaches one facet sees no row of another | PASSES | | | split from 5.8 |
| 5.8b | a reader with less sight does not see a restricted row | IGNORED | GAP | `core_grant` (gate-g3-10); `types.rs` `CoreFacts` (verbs-a-1) | a Grant and a role carry no clearance band, so every reader but the Owner is cleared to `RESTRICTED`; a core body gets no reader's scope |
| 5.9 | change a belief by a newer claim | PASSES | | | |
| 5.10 | archive and delete | PASSES | | | |
| 5.11 | Erase after the ask | IGNORED | DESIGN | item 5, part 5 "Erase asks" vs step 3 1.5 and `core_checkin::decide` (`decide.rs` ~line 171) | an Owner's guarded act goes on `OwnersOwnProof`; with one Owner no veto window (`needs_veto_window`, ~line 118, wants two). The Gate's input to `decide` is right (owner, owner grade, guarded effect) |
| 5.12 | the erase is taken at once | PASSES | | | |
| 5.13 | reported complete when every machine that held the bytes confirmed | PASSES | | | |
| 6.1-6.6 | judge: proof, live power, ask, across restarts, settled once, receipt | PASSES | | | |
| 7.1 | Keep a secret | PASSES | | | |
| 7.2 | use it for a caller through the broker | PASSES | | | through the port `secret.outside_use`; the token is placed at the send only |
| 7.3 | reserve money before the effect | PASSES | | | the hold before the act, spent in the act's own commit: (held, spent) = (0, 5) |
| 7.4 | the line's default issuer, the home machine | PASSES | | | the home picked by hand with `machine.pick_home` (4.6) |
| 10.1-10.4 | install, switch off, remove, tell what the vault knows | PASSES | | | |
| 10.1+ | (added) a candidate made active by its test run's verdict; the pack's own Grant after the install | PASSES | | | `pack.record_verdict`, `pack.give_grant` through `call` (not counted below) |
| 10.5 | ... what it can call here | PASSES | | | `pack.list_verbs` filled from the table of verbs (`here`) |
| 10.6 | ... what it can call on another machine | IGNORED | GAP | `call.rs` `NotHere`; `core_body/pack.rs` (gate-g6-6) | nobody keeps which bodies another machine has; passing an act on is not built |
| GA-1-6 | | PASSES | | | |
| GA-7 | money held before an effect is settled once after it | PASSES | | | the hold settled in the act's own commit when no effect leaves |
| GA-8, 9, 10a | | PASSES | | | |
| GA-10b | the copy knows it has not joined | IGNORED | JOIN | `open/first_commit.rs` `write`, line 54 (`CopyState { storage, joined: true }`) x `core_replica::copies::copy_state` | a `Start::Joining` copy reports itself joined at once, so no GA-10 check bites on it |

## The counts

- Before (the `#[ignore]` marks and NOTES-WALK.md when this join began): **41 of 60** sentences pass, 19 ignored. By item:
  1: 7/11; 2: 5/9; 5: 9/13; 6: 6/6; 7: 1/4; 10: 4/6; GA: 9/11.
- After: **54 of 62** pass (2.8 and 5.8 each split in two), 8 ignored: JOIN 2 (1.7, GA-10b), GAP 3 (2.3, 5.8b, 10.6),
  DESIGN 3 (1.9, 2.8C, 5.11). By item: 1: 9/11; 2: 8/10; 5: 12/14; 6: 6/6; 7: 4/4; 10: 5/6; GA: 10/11.
- The crate: before 287 pass, 32 ignored; after **307 pass, 0 fail, 18 ignored** (the other 10: item 4 x5, 8.6, item 9 x2,
  and the two cost benches), three runs in a row, no warning.

## Mended, one line each

1. `tick/markers.rs` `settle_one`: `effect::route_settled` first; then the held act resumed or dropped with the `checkin.settled` marker cleared in the act's own commit; its own clear commit only when the held row is gone (tick-4 lifted).
2. `call.rs`: `resume_held` / `drop_held` take the marker (`*_clearing`, `Flight.clear` into `CommitPlan.clear`): spend and clear are one commit.
3. `call.rs`: `fold_ahead` and its word removed (the door folds a plan's acts as one run, J3).
4. `tick/due.rs` `end_held_firing`: a job's held act resumed or dropped ends its try (wake, then end), so the job fires again (j2-14; test rewritten to show it).
5. `call.rs` (GA-7): a paid act whose effect is inside the Store settles its hold in its own commit.
6. `tick.rs`: the lease from the Setting in force (`lease_ms`, used by due, waits and the effect queue; `SEND_LEASE_MS` and `LEASE_MS` gone) and the compaction threshold from `store.compaction_threshold_bytes`; `tick::purposes()` with a test against the core's declaration.
7. `tick.rs`: the step "arm" removed; `people.invite` arms its invitation's end (accept, decline, withdraw disarm it) and `people.start_way_back` (now routed through the hands, rooted, after signing) arms `people.way_back_landing` at the start's `due`.
8. `call/sign.rs`: who signs is carried beside the draft from a table keyed by act kind: `people.way_back_held` by the actor's recovery root (the caller must be proved with that root), `vault.root_handed_on` by the vault's root (gate-ja-1); 2.9 passes.
9. `judge.rs`: the second person: `ProvedActor::Invitee`, the proof as a function pointer `PROVE_INVITEE` whose one implementation refuses "not built in People yet"; the invitation is the power (gate-ja-3) and the invitee's own data for Check-in (gate-ja-8); held acts freeze it; tested with a stand-in proof in `call/tests_joins.rs`.
10. `judge.rs` `wait_facts`: an Owner is handed to Check-in as an Owner only on a proof of owner grade (Check-in's `OwnersOwnProof`: "The Gate takes the caller's proof only at owner grade"); tested.
11. `core_body/secret.rs`, `call/hands.rs`: `secret.erase` computes its rows on a scratch keystore; the wrapping keys are retired only after the commit landed (gate-ja-4); tested: a refused erase leaves the value usable, a landed one retires its keys.
12. `core_body/pack.rs`: `pack.record_verdict` (a holder of its power records the test run's verdict; the candidate goes active) and `pack.give_grant` (the pack's own Grant, at or after the install, shown and taken back as any Grant) (gate-ja-5, gate-ja-6); tested through `call`; `tick/joined.rs` uses the verdict verb instead of a host commit.
13. `call/hands.rs`: `pack.list_verbs` and `pack.list_catalogue` read the table of verbs and the bodies here (10.5).
14. `tick/joined.rs`: J2's full `memory.erase` test un-ignored, its work-around twin removed; 5.12 and 5.13 un-ignored.
15. 5.11 investigated: the Gate's fill of `decide` is right; DESIGN, ignored with the exact lines.
16. Walk: the `Folders` of every test in these items kept alive (a dropped TempDir gave `secret.keystore_io`); the real forms of part B's verbs used (no re-typed copies); 1.5, 1.11, 2.2, 2.8A, 2.9, 5.8a, 7.1, 7.2, 7.4, 10.5, GA-7 now pass.
17. Test benches of `core_body/part_a.rs` and `part_b.rs` declare what the new paths need (`grant.grants`, `grant.take_back`, the two people jobs).

## What remains

- TRIAL[gate-ja-1] (`call/sign.rs`): `ActDraft` names no signer. Whose: the lead (`types.rs`): a signer field on the draft would end the side table.
- TRIAL[gate-ja-2] (`judge.rs`): no proof of the holder of an invitation (the invitation names no key, holds no secret). Whose: People. Blocks 2.3.
- TRIAL[gate-ja-3] (`judge.rs` `invitation_power`): Grant has no basis "the holder of this invitation"; built on `Basis::Itself`. Whose: Grant.
- TRIAL[gate-ja-4] (`core_body/secret.rs`): Secret's `erase` retires and saves before handing the record back (secret-4). Whose: Secret: a plan, then a retire move.
- TRIAL[gate-ja-5] (`core_body/pack.rs`): no notion runs a pack's tests (step 3, 1.16). Whose: Pack and the design.
- TRIAL[gate-ja-6] (`core_body/pack.rs`): no move gives a pack's `grant_asked` ("at install or later"). Whose: Pack and Grant.
- TRIAL[gate-ja-7] (`tick.rs`): two keys for one lease (`run.try_lease_ms` in `tables.rs`, `run.lease_ms` in `core_run::keys()`). Whose: the owner of `tables.rs`: take Run's keys, drop the Gate's.
- TRIAL[gate-ja-8] (`judge.rs` `wait_facts`): Check-in has no basis "the invitee answers their invitation"; handed as own data. Whose: Check-in.
- TRIAL[gate-j2-14] (`tick/due.rs`, kept): an executor's lease that ran out while the try was parked makes Run refuse the wake; that try stays parked. Whose: Run (RN-15, C52).
- 1.7: JOIN of `open/rooting.rs` and Project. 1.9, 2.8C, 5.11: DESIGN, for the owner. 5.8b: Grant (no clearance band) and the lead (`CoreFacts` scope). 10.6: nobody's yet (gate-g6-6). GA-10b: the owner of `open/` (line 54) with Replica.
- For the other builder of this join: `tables.rs` should name `crate::tick::purposes()` as the tick's purposes; `walk/mod.rs` gets `mod bench_b;` once `bench_b.rs` exists (it cannot be added before: the crate would not build); items 4 and 8 call `start_a(&Folders::new())`, which drops the folders at once; `item_06_judgement::a_with_a_held_write_of_b` drops its folders on return and only item 8 calls it, so its signature should change together with item 8.
- By hand in the walk, until the rows above pass: the Owner accepts in the invitee's place (2.3); the home machine is picked by hand (4.6, for 7.4).

## Size

Owned files, with their tests: 20,981 lines (`call/sign.rs` 127, `core_body/pack.rs` 452). Tests in the files this join
touched most: 19 in `call/tests_joins.rs`, 14 in `tick/joined.rs`, 11 in `judge.rs`. `nice -n 10 cargo check -p core-gate` after a touch: 2.7 s;
`nice -n 10 cargo test -p core-gate` after a touch: 23 s, the tests themselves 9.5 s.

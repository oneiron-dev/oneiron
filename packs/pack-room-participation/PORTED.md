# What this build of `pack-room-participation` ported, ahead of the pack's first build

The pack cannot make its first build yet (its brief, section 5: a heard change of `talk.turn` reaching a body, need G2,
and a body's read of a room's roster). This build holds only its PURE rules: each module takes plain values and gives
plain values, with no row, no call of the core, no clock and no state. The spine builder writes the declaration, the
body, the verbs, the jobs and the hook, and calls these functions. Old paths are relative to the old repository at
commit fc850abbb26; lines are `wc -l` there. Ids are type parameters (`A` an actor, `T` a turn, `R` a row, `K` a task,
`P` a project): the spine hands in the core's own key types.

Numbers: 1,118 lines of Rust code and 1,123 of tests (36 tests) stand for 4,067 old lines of the five PORT rows (the
old files also hold reads, writes and doors that are not ported; see "left for the spine"). On the builders' machine:
`cargo check -p pack-room-participation` 0.22 s after a one-line edit (median of three runs, spread 0.21 to 0.23), its
tests 0.55 s (0.51 to 0.59).

## One line per module

- `speech_grounds` | `crates/oneiron/src/workspace_roster/rooms/participation/admission.rs` (556, lines 255-388 and
  445-556), `participation.rs` (705, lines 62-115 and 578-662), `participation/claimant.rs` (116) | `leader_answers<A:
  Eq>(turn: &AnsweredTurn<A>, agent: &A, home_project_leader: Option<&A>) -> bool`; `ground_to_speak<A: Ord>(agent: &A,
  facts: &SpeechFacts<'_, A>) -> Option<SpeechGround>`; `claim_holder_released<A: Ord>(holder: &A, now: HolderNow, turn:
  &AnsweredTurn<A>, home_project_leader: Option<&A>) -> bool`; `participants<A: Ord + Clone, T: Clone>(turns:
  &[PlaceTurn<A, T>], stands: &BTreeSet<A>, task_holders: &BTreeSet<A>, offers_accepted: &BTreeSet<A>) ->
  Result<BTreeMap<A, JoinCause<T>>, FoldRefusal>` | not kept: the stored stream of 66-byte participation facts and its
  key (FIX 4228), as the brief says (a14): who takes part is worked out at each read; a person's join filed with its
  first write (the old OF-531 join) is Scope's; `JoinCause::Task` and `Offer` were one fact per task or offer, now one
  cause per participant (the first). New, from the design: the last ground, `Chimes` (ROOM-I2 under S3-Q1 B).
- `posture` | `crates/oneiron/src/context_board/room.rs` (419, lines 132-158) | `PostureMode::from_setting(&str) ->
  Option<PostureMode>`, `PostureMode::setting(self) -> &'static str`, the same two for `PostureBar`; `Posture::stricter(self,
  other: Posture) -> Posture`; `Posture::may_chime(self) -> bool` | not kept: the old words `asked-only` and `med` (the
  Setting's values `asked_only` and `medium` are the one name now); the drawing of the `posture:` line on a board is
  `context-board`'s.
- `turns_awaiting_answer` | `crates/oneiron/src/workspace_roster/rooms/speaking.rs` (101) | `turns_awaiting_answer<T:
  Clone, A: Clone>(newest_first: &[RecentTurn<T, A>], turns_max: usize) -> Vec<AwaitedAnswer<T, A>>` (FIX 15646) | not
  kept: the empty answer outside a project's home room (an ordinary conversation kept no claim receipts; every room has
  claim rows now); which turns the reader may read is the view's; the constant 16 is the default of `room.who.turns_max`.
- `thread_liveness` | `crates/oneiron/src/workspace_roster/rooms/liveness.rs` (557, lines 47-150 and 290-480),
  `offer_liveness.rs` (170, lines 125-170) | `is_thread_root<T: PartialEq>(thread_of: Option<&T>, reply_to: Option<&T>)
  -> bool`; `thread_roots<T: Ord + Clone, K>(turns: &[RoomTurnLinks<T, K>]) -> Result<BTreeMap<T, T>, LivenessRefusal>`;
  `task_threads<T: Ord + Clone, K: Ord + Clone>(turns: &[RoomTurnLinks<T, K>], roots: &BTreeMap<T, T>) ->
  Result<BTreeMap<K, T>, LivenessRefusal>`; `narrowed_freshness(setting: u64, asked: Option<u64>) -> u64`;
  `thread_liveness<T: Ord + Clone, K: Ord + Clone>(turns: &[RoomTurnLinks<T, K>], tasks: &[ThreadTask<K, T>], now: u64,
  fresh_for: u64) -> Result<BTreeMap<T, ThreadLiveness>, LivenessRefusal>`; `ended_threads<T: Ord + Clone>(reading:
  &BTreeMap<T, ThreadLiveness>, threads: &BTreeSet<T>) -> BTreeSet<T>` (FIX 5658, FIX 6544) | not kept: the lists'
  order, their row and token budgets and the `threads <lane>:` lines (a drawing, `talk`'s or `context-board`'s); a
  delivered task's result header and its refusals (part of that drawing); the wait's kind, holder, next nudge and cutoff
  (only its start decides the state); the meter of the fold (beacon 4: no meter); the refusal of a turn of another room
  (the caller reads one room's turns).
- `claim_settle` | `crates/oneiron/src/workspace_roster/rooms/replica/claim_merge.rs` (117), `replica/shared.rs` (501,
  lines 352-501) | `claim_that_holds<'a, R: Ord, A: Ord>(claims: &'a [ClaimRow<R, A>], answerers: &BTreeSet<A>) ->
  Result<Option<&'a ClaimRow<R, A>>, SettleRefusal>`; `answer_that_holds<'a, T: Ord, A: Ord>(answers: &'a
  [PostedAnswer<T, A>], line_holder: Option<&A>) -> Result<Option<&'a PostedAnswer<T, A>>, SettleRefusal>`;
  `settle_slot<'a, R: Ord, T: Ord, A: Ord + Clone>(claims: &'a [ClaimRow<R, A>], answers: &'a [PostedAnswer<T, A>]) ->
  Result<SettledSlot<'a, R, T, A>, SettleRefusal>` (FIX 1794, FIX 4870, FIX 6543) | not kept: the write at the meeting
  (nothing is written: every reader settles the same way); two copies of ONE receipt with two actor forms (REVIEW-4366,
  REVIEW-9153: a row is one row on every machine now, Replica's); of two claims of one generation the earlier
  `(at, receipt)` became the lower row id (the brief); the brief adds the fence number between "the holder's" and "the
  earlier" for answers; the refusal of a claim or an answer of another room (the caller reads one slot's rows).
- `host_walk` | `crates/oneiron/src/workspace_roster/rooms/hosting.rs` (532, lines 1-30, 95-330) | `speaks_as_persona(kind:
  ActorKind) -> bool`; `may_host(kind: ActorKind, stands_in_room: bool) -> bool`; `room_host<A: Ord + Clone, P: Ord +
  Clone>(walk: &HostWalk<'_, A, P>) -> Result<RoomHost<A>, HostWalkRefusal>` | not kept: rule 3 of the old order, "with
  no leader present, the agent present first" (`CHOICE[ROOM-6]`: the first agent that arrived is no host); the stored
  pin and handoff rows (the pin is the value of `room.host`); FIX 3520 (an erase takes away a pin naming the erased
  agent: what an erase does to a Setting's value is Setting's and Memory's); FIX 1794 there (a live window's refresh: no
  cache). New, from the design's part 4.1: a project's leader counts as present in its own home room while it sleeps.
- `wake_rule` | `crates/oneiron/src/workspace_roster/rooms/wake.rs` (293, lines 1-30 and 84-175) | `UnnamedWake::from_setting(&str)
  -> Option<UnnamedWake>`, `UnnamedWake::setting(self) -> &'static str`; `whom_a_turn_wakes<A: Ord + Clone>(turn:
  &NewTurn<'_, A>, room: &WakeableRoom<'_, A>) -> Result<BTreeMap<A, WakeCause>, WakeRefusal>` (FIX 15647) | not kept:
  the staged attempt rows, their lease and their settling (a18, a20: the pack calls `dispatch.wake`, whose id is the
  fingerprint of agent and cause); the log line for a standing that did not read. New, from the design's part 4.1: row 2
  (a human's answer to an agent's own turn) and row 4 (`room.unnamed_wake`). A reading of S3-Q1 C, marked
  `CHOICE[S3-Q1]`: under `always_someone` the writer's companion answers when the host may not chime either; under B a
  host that may not chime is still the host and nobody is woken.

A ceiling in code on every list a caller hands in, each refused with its own word: `PARTICIPANT_FOLD_CEILING`,
`TURNS_READ_CEILING` (bounds `room.who.turns_max`), `LIVENESS_FOLD_CEILING`, `SLOT_ROWS_CEILING`,
`PROJECTS_WALKED_CEILING`, `PRESENT_CEILING`, `WAKE_NAMES_CEILING`. No scan is quadratic: the root walk remembers every
path it took.

## Left for the spine (PORT rows, or parts of them, not taken, with the reason)

- Every read of a row: the walk from a stored turn to its thread root (`participation.rs`, `thread_root_in_txn`,
  `thread_tasks_in_txn`), the task holders re-read from `tasks`, who stands where (Scope's roster and audience), the
  project's leader and parents (Project's read), an actor's kind (People's read). The spine reads them and hands the
  values to these functions.
- Who may read a room or a thread (`participation.rs`, `require_reader`, `require_thread_standing`, `stands_in_thread_in`,
  `agent_off_room_in_txn`; FIX 2951 and FIX 5638 there): the view the Gate narrows, and Scope's roster and audience. In
  this crate FIX 2951 is a fact handed in: `HolderNow::in_private_audience` and `WakeableRoom::wakeable`.
- The speech door that needs a standing (`admission.rs`, `admit_speech_in`, `require_speaker_in_txn`,
  `addressable_agent_in_txn`; `hosting.rs`, `admit_room_speech_in`, `room_speaking_role_in`): the Gate's and Scope's; the
  hook `room.guard_speech` calls `ground_to_speak` with the facts it read.
- Whether a staged wake is still due when its consumer takes it (`wake.rs`, `room_wake_turn`: the turn stands, nobody
  holds its claim, the agent still stands there): `agent-dispatch`'s, which takes the wake as a row.
- The roster-to-Scope meet (`context_board/room.rs`, `room_scope`, `room_clearance`, `room_worlds`): Scope's (the
  brief's DROP row of the roster); the ROOM section's lines with their cap of 5 invitees and FIX 9746: `context-board`'s.
- The merges of joins and of offer cards and the vote order (`replica/shared.rs`, `merged_join`, `merged_offer`,
  `ROOM_OFFER_VOTE_ORDER`; FIX 3322, FIX 3323, FIX 4227): joins are Scope's; the card is the brief's REWRITE row ("a yes
  that met a no stands and reads joined, with a no to look at").
- FIX 3321 (a receipt reaches its room's live window): no live window and no cache.

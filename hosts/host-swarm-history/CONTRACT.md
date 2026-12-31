# Swarm History / Time Travel — Engine Timeline Contract (wire v1)

Status: FINAL for web implementation against this contract. Rust implementation:
`hosts/host-swarm-history` (package `host-swarm-history`, layer `host`) in the
isolated engine copy. This file is the authoritative wire definition; the Rust
serde output must match it exactly.

Base: `engine rebuild` @ `41f86db0057f90a8fc0addde4b92a0b23a094873`
(tree `0bac08dfc39e5b2e3ff89dfd6675e17c3e542922`, 5349 tracked files).
The projector is read-only: it writes nothing, reads no clock, does no I/O.
It joins already-read values into one deterministic snapshot stream.

## 1. Primitive wire types

| TS type | JSON | Engine source |
| --- | --- | --- |
| `IdHex` | string, 66 lowercase hex chars | `core_base::fingerprint::Id::to_hex()` (1 rule byte + 32 hash bytes). Typed ids (`ReceiptId`, `CallId`, …) unwrap to this `Id`. |
| `HashHex` | string, 64 lowercase hex chars | `BlobHash::to_hex()`, or a `[u8;32]` version hash hex-encoded the same way. |
| `MomentMs` | number (integer, ms since Unix epoch) | `core_rows::scope::Moment(pub u64)`. Current ms values are far below 2^53, so JS `number` is exact. |
| `RowKeyWire` | `{ "table": string, "key_hex": string }` | `core_rows::store::RowKey { table: Name, key: Vec<u8> }`; `table` is `Name::as_str()` (e.g. `"artifacts.version"`), `key_hex` is lowercase hex of the key bytes (`""` when empty). Wire uses hex strings, never number arrays (serde_json would emit `BlobHash`/`RowKey.key` as number arrays). |

All enum wire values are snake_case strings. Field names are snake_case,
except dispatch class which is `cls` (see §3).

Constants: `TIMELINE_WIRE_VERSION = 1`.

## 2. Snapshot shapes

```ts
export const TIMELINE_WIRE_VERSION = 1;
export type IdHex = string;
export type HashHex = string;
export type MomentMs = number;
export interface RowKeyWire { table: string; key_hex: string; }

export type EventKind =
  | 'gate_receipt' | 'talk_turn' | 'dispatch_wake'
  | 'dispatch_run' | 'artifact_version' | 'experiment_verdict';

export type Marker =
  | 'promotion' | 'rollback' | 'artifact_version'
  | 'experiment_winner' | 'experiment_loser'
  | 'job_end' | 'host_ended' | 'carried'
  | 'refused' | 'held' | 'voided' | 'incomplete';

export interface TimelineEvent {
  id: string;              // deterministic, see §4
  kind: EventKind;
  at: MomentMs;
  cluster_id: string;      // primary cluster, see §5
  actor: IdHex | null;     // turn author / receipt actor.id / version writer / wake agent / run agent / null for verdicts
  title: string;           // display fallback text only; never parse it (templates in §4)
  summary: string | null;  // display fallback text only
  markers: Marker[];       // sorted alphabetically, unique
  refs: GateRefs | TalkRefs | DispatchRefs | ArtifactRefs | ExperimentRefs; // by kind, see §3
}

export interface TimelineCluster {
  id: string;
  kind: 'room' | 'agent' | 'artifact' | 'campaign' | 'gate';
  label: string;           // display fallback only
  room: IdHex | null;
  agent: IdHex | null;
  artifact: RowKeyWire | null;
  campaign: IdHex | null;
  machine: IdHex | null;   // set only for kind 'gate'
  first_at: MomentMs | null;
  last_at: MomentMs | null;
  event_count: number;
}

export type EdgeKind =
  | 'follows' | 'answers' | 'thread' | 'regenerates' | 'started_session'
  | 'wake_cause' | 'carried_wake' | 'before_version' | 'made_from'
  | 'candidate_vs_incumbent' | 'receipt_changed' | 'receipt_outer';

export interface TimelineEdge {
  id: string;              // `${kind}:${from_token}->${to_token}`, see §6
  kind: EdgeKind;
  from_event: string | null;
  to_event: string | null;
  from_cluster: string;
  to_cluster: string;
  at: MomentMs;
}

export interface TimelineMarkerRef {
  event_id: string; at: MomentMs; kind: Marker; label: string;
    // label = the marker string itself in v1 (stable, parseable)
}

export interface TimelineSnapshot {
  wire_version: 1;
  range: { from: MomentMs | null; through: MomentMs | null };
  input_counts: {
    receipts: number; turns: number; wakes: number; runs: number;
    artifact_versions: number; verdicts: number;
  };                        // counts of INPUT items handed in (before dedup)
  events: TimelineEvent[];  // sorted by (at asc, id asc)
  clusters: TimelineCluster[]; // sorted by id asc
  edges: TimelineEdge[];    // sorted by (at asc, id asc)
  markers: TimelineMarkerRef[]; // one per (event, marker), sorted by (at, event_id, kind)
}

export interface ArtifactHead {
  artifact: RowKeyWire; version: number; hash: HashHex;
  name: string; media_type: string; archived: boolean;
  writer: IdHex; written: MomentMs; event_id: string;
}
export interface ExperimentHead {
  campaign: IdHex; candidate: HashHex; incumbent: HashHex;
  word: 'better' | 'not_better' | 'tradeoff' | 'unknown';
  voided: boolean; verdict: IdHex;
  at: MomentMs; event_id: string;
}
export interface SnapshotAt {
  at: MomentMs;
  events: TimelineEvent[];     // at <= T, same order as snapshot
  clusters: TimelineCluster[]; // only clusters with >=1 event <= T; first/last/count recomputed <= T; sorted by id
  edges: TimelineEdge[];       // edge.at <= T
  artifact_heads: ArtifactHead[];   // sorted by (artifact.table, artifact.key_hex)
  experiment_heads: ExperimentHead[]; // sorted by campaign hex
}
export interface ForkRestoreTarget {
  event_id: string; at: MomentMs;
  artifact: { artifact: RowKeyWire; version: number; hash: HashHex } | null;
    // non-null iff the named event is an artifact_version event.
    // The projector only NAMES the target. Grant/Check-in gating is the host/web's job.
}
```

## 3. Per-kind refs (exact fields; all fields always present, nulls explicit)

```ts
export interface GateRefs {
  receipt: IdHex;                    // Receipt.id (ReceiptId -> Id)
  call: IdHex;                       // Receipt.call (CallId -> Id)
  verb: string;                      // Receipt.verb (Name)
  word: string | null;               // Receipt.word (Name) if present
  end: 'applied'|'refused'|'held'|'dropped'|'intent_written'|
       'outcome_recorded'|'first_commit'|'received'|'read_left'; // ReceiptEnd, snake_case
  actor_kind: 'person'|'machine'|'pack';   // Receipt.actor.kind (HolderKind)
  for_whom: IdHex;                   // Receipt.for_whom.id
  for_whom_kind: 'person'|'machine'|'pack';
  machine: IdHex;                    // Receipt.machine
  place_world: IdHex;                // Receipt.place.world only (axes not in wire v1)
  changed: RowKeyWire[];             // Receipt.changed, input order, duplicates kept
  outer_call: IdHex | null;          // Receipt.outer (CallId -> Id)
}
export interface ExchangePartWire {
  kind: 'text'|'tool_call'|'tool_result'|'image_ref'; // forms-talk ExchangeKind (already snake_case)
  name: string | null;
  call_id: string | null;
  payload_preview: string | null;    // see preview rule below
}
export interface ExchangeWire {
  role: 'external'|'lead';           // forms-talk ExchangeRole (already snake_case)
  parts: ExchangePartWire[];
}
export interface TalkRefs {
  room: IdHex; turn: IdHex; session: IdHex; author: IdHex;   // Turn fields
  follows: IdHex | null;             // Turn.follows
  thread: IdHex | null;              // Turn.thread (root turn id)
  answers: IdHex | null;             // Turn.answers (a MESSAGE id, not a turn id)
  addressed_to: IdHex[];             // Turn.addressed_to
  regenerates: IdHex | null;
  started_session: IdHex | null;
  end: 'complete'|'incomplete';      // newest end: TurnSeen.end
  mark: 'job_end'|'carried'|'host_ended'|null; // Turn.mark snake_case
  exchange: ExchangeWire[];          // caller-supplied TurnRead.exchange runs; [] when none sighted
}
export interface DispatchRefs {
  wake: IdHex | null;                // WakeShown.wake; null for run events
  agent: IdHex;                      // InboxArgs.agent / SeatRun.agent
  cause_kind: string;                // WakeShown.cause.kind (Name); '' for run events
  cause_row: RowKeyWire | null;      // WakeShown.cause.row; null for run events
  cls: 'interrupt'|'steer'|'follow_up'|'digest'|null; // WakeShown.class; null for runs
  run_label: string | null;          // runs only, see §4; null for wakes
  session: IdHex | null;             // always null in v1 (no session field on WakeShown/SeatRun)
  definition: IdHex | null;          // runs only: SeatRun.child.definition when a child start is present
  run_id: IdHex | null;              // SeatRun.id, null for wakes
  child: IdHex | null;               // RunRef::Child.child, not a person id
  carried_wakes: IdHex[];            // SeatRun.wakes[].wake, empty for wakes
}
export interface ArtifactRefs {
  artifact: RowKeyWire;              // the artifact this version belongs to (caller-paired, see §7)
  version: number;                   // VersionSeen.number
  hash: HashHex;                     // VersionSeen.hash (BlobHash)
  bytes: number;                     // VersionSeen.bytes
  before: number | null;             // VersionSeen.before
  made_from: { artifact: RowKeyWire; version: number } | null;
  name: string; media_type: string; archived: boolean;
  writer: IdHex; written: MomentMs;  // VersionSeen.written (event at = written)
}
export interface ExperimentRefs {
  campaign: IdHex; verdict: IdHex;          // VerdictShown.verdict / .campaign (always present)
  candidate: HashHex; incumbent: HashHex;   // [u8;32] hex-encoded
  word: 'better'|'not_better'|'tradeoff'|'unknown'; // VerdictWord snake_case
  voided: boolean;
  target_filler: string;             // VerdictShown.target.filler (Name)
  target_thing: RowKeyWire;          // VerdictShown.target.thing
  goal: RowKeyWire; goal_revision: number;  // VerdictShown.goal / .goal_revision (always present)
  axes: { name: string; kind: 'primary'|'floor'|'cost';
          before_ppm: number; after_ppm: number }[]; // AxisMeasured, input order
  cases: number; scored: number;            // VerdictShown.cases / .scored (always present)
}
```

Exchange preview rule: `payload_preview` is the payload text truncated to its
first 200 Unicode scalar values (chars) — no ellipsis added. Empty payload
gives `""`. The projector never invents text: parts exist only when the
caller hands in exchange runs it was sighted for. Message texts from
`TurnSeen.messages[].text` are NOT copied into refs in v1.

## 4. Event ids, titles, summaries, markers

`short12(hex)` = first 12 chars of the hex string.

| kind | event id | title | summary |
| --- | --- | --- | --- |
| gate_receipt | `gate_receipt:<receiptHex>` | `verb` | `word` if present else `end` |
| talk_turn | `talk_turn:<turnHex>` | `turn <short12(turnHex)>` | `mark` if present else `end` |
| dispatch_wake | `dispatch_wake:<wakeHex>` | `cause_kind` | `cls` |
| dispatch_run | `dispatch_run:<runIdHex>` | `run <run_label>` | `null` |
| artifact_version | `artifact_version:<table>:<key_hex>:v<version>` | `name` | `media_type` |
| experiment_verdict | `experiment_verdict:<verdictHex>` | `verdict <word>` | `<short12(campaignHex)>` |

Run label: for `RunRef::OfAgent{agent,n}` -> `agent-<n>`; for
`RunRef::Child{asker,child}` -> `child-<short12(childHex)>`.
The label is for display; the event id uses the full `SeatRun.id`.

Markers (derived only from reported data; sorted alphabetically per event):
- talk_turn: `job_end`/`carried`/`host_ended` iff `mark` is that value;
  `incomplete` iff end is incomplete.
- gate_receipt: `refused` iff end = refused; `held` iff end = held;
  For applied receipts only: `promotion` iff verb is exactly `lane.arm.promote` or `asr.adapter.promote`;
  `rollback` iff verb is exactly `asr.adapter.back` or any dot-segment of the
  verb equals `rollback`.
  NOT promotion: `talk.turn.job_end` (mark `job_end` only), `artifacts.publish`,
  `agentdef.save` (its receipt word does not distinguish a promote-save),
  `experiment.advance`. NOT rollback: `artifacts.version.restore`,
  `artifacts.unpublish`. Those verbs remain visible verbatim in refs.
- artifact_version: `artifact_version` always.
- experiment_verdict: `experiment_winner` iff word = better and not voided;
  `experiment_loser` iff word = not_better / tradeoff / unknown and not voided;
  `voided` iff voided (winner/loser markers are then withheld).

## 5. Clusters

One primary cluster per event, by kind:
- talk_turn -> room cluster `room:<roomHex>` (label `room <short12>`), `room` field set.
- gate_receipt -> gate cluster `gate:<machineHex>` (label `gate <short12(machine)>`), `machine` field set.
- dispatch_wake / dispatch_run -> agent cluster `agent:<agentHex>` (label `agent <short12>`), `agent` set.
- artifact_version -> artifact cluster `artifact:<table>:<key_hex>` (label = latest version name by written time and version), `artifact` set.
- experiment_verdict -> campaign cluster `campaign:<campaignHex>` (label `campaign <short12>`), `campaign` set.

Cluster `first_at`/`last_at`/`event_count` are computed over the events in
the snapshot being returned (full snapshot, or recomputed <= T in SnapshotAt).
Clusters with no events are omitted. People/sessions are NOT clusters in v1.

## 6. Edges, dedup, heads

Edge tokens: an event id if the target event is in the (deduped) input set,
else `ext:<hexOrKey>` where the suffix is the referenced id hex, message id
hex, call id hex, session id hex, hash hex, or `row:<table>:<key_hex>` for a
RowKey reference. `from_event`/`to_event` are the event ids or null to match.
Direction is causing/referenced -> carrying event, except
`candidate_vs_incumbent` which points from the verdict event to the
incumbent's source (a reference edge). Edge `at` = the carrying event's `at`
(the later/current event of the pair). Edges are deduplicated on
(kind, from_token, to_token, at).

Generated edges:
- talk_turn: `follows` (prev turn -> this), `answers` (this -> ext message;
  to_cluster = own room cluster), `thread` (root turn -> this; only when
  thread root != this turn), `regenerates` (old turn -> this),
  `started_session` (this -> ext session; to_cluster = own room cluster).
- dispatch_wake: `wake_cause` (cause row -> this wake; from_cluster = artifact
  cluster if the cause row is an artifact handed in, else own agent cluster;
  to_cluster = the wake's agent cluster).
- dispatch_run: `carried_wake` (each distinct carried wake or external wake id -> run).
- artifact_version: `before_version` (v<before> of same artifact -> this) when
  `before` present; `made_from` (source version event -> this) when present.
- experiment_verdict: `candidate_vs_incumbent` (this -> event whose candidate
  hash equals this incumbent, choosing the latest preceding comparison in this
  campaign, else ext hash; both clusters = campaign).
- gate_receipt: `receipt_changed` one per `changed` row (to_cluster = artifact
  cluster if that rowkey is an artifact handed in, else own gate cluster);
  `receipt_outer` (outer call's receipt event -> this) when `outer` present.

Dedup: duplicate event ids keep the FIRST occurrence in input order; later
duplicates are dropped (`input_counts` still counts handed-in items).
Events are then sorted by (at, id). Clusters sorted by id; edges sorted by
(at, id); heads sorted as in §2.

Heads at T:
- artifact_heads_at(T): per artifact, the VersionSeen with greatest
  (`written`, `version`) among `written <= T`. Archived versions are kept as
  heads (flagged `archived: true`); there is no un-archive-by-time logic.
- experiment_heads_at(T): per campaign, the latest verdict with `at <= T`;
  ties on `at` break by greater event id. A voided latest verdict IS the head
  (with `voided: true`); it does not fall back to an earlier verdict.

`fork_restore_target(snapshot, event_id) -> ForkRestoreTarget | null`:
null when the event id is not in the snapshot; otherwise the target above.

## 7. Rust adapter inputs (actual engine types, no invented write forms)

Crate `hosts/host-swarm-history` names the actual published/read types:

| input | actual type | source crate |
| --- | --- | --- |
| receipts | `core_gate::types::Receipt` (`core-gate-read`), `ReceiptEnd` mapped snake_case | core-gate (re-export, same path host-node uses) |
| turns | `forms_talk::TurnSeen` (+ caller exchange `&[forms_talk::ExchangeRun]`) | packs/forms-talk |
| wakes | `forms_dispatch::WakeShown` paired with `InboxArgs.agent` | packs/forms-dispatch |
| runs | `forms_dispatch::SeatRun` paired with an explicit `Moment` | packs/forms-dispatch |
| artifact versions | `forms_artifacts::VersionSeen` paired with its artifact `RowKey` | packs/forms-artifacts |
| verdicts | `forms_experiment_loop::VerdictShown` | packs/forms-experiment-loop |

Three pairings are forced by the actual shapes and are NOT new engine forms:
(a) `VersionSeen` carries no artifact key, so the caller pairs each version
list with the `RowKey` it asked `artifacts.versions` for;
(b) `SeatRun` carries no timestamp, so the caller supplies the moment it
sighted/landed the run. `child` is the run reference, not an agent id;
`definition` is the child definition id when present.
(c) `WakeShown` omits the inbox recipient, so pair it with the requested agent (`WakeInput`).

Public Rust surface (v1, read-only):
`project(&TimelineInputs) -> TimelineSnapshot`,
`TimelineSnapshot::at(&self, t: u64) -> SnapshotAt` /
free `snapshot_at(&TimelineSnapshot, u64) -> SnapshotAt`,
`artifact_heads_at(events, t)`, `experiment_heads_at(events, t)`,
`fork_restore_target(&TimelineSnapshot, &str) -> Option<ForkRestoreTarget>`,
per-kind adapters `event_from_receipt`, `event_from_turn_seen`,
`event_from_wake`, `event_from_run`, `event_from_artifact_version`,
`event_from_verdict`.
No verb is declared, no pack is linked, no host wiring is included in v1;
a future adapter (pack-lens or a host endpoint) calls `project` with values
it already read under the caller's sight. Sight/Grant checks stay outside.

## 8. Limitations (v1)

- `place` reduced to `place_world`; `under` grants, `proved`, `made_with`,
  `carried`, `cost`, `versions_beside`, `acts` on Receipt are not in wire v1.
- Receipt `changed` keeps input order incl. duplicates; no content is read.
- Talk message texts/reactions are not in refs; exchange previews capped at
  200 chars (§3). Caller must only hand in exchange runs it may show.
- No pagination: the caller bounds input slices. Sorting/dedup make output
  deterministic for a given input slice order (dedup keeps first).
- Promotion/rollback markers are the strict verb rules in §4 — deliberately
  narrow; extend the table only with verbs actually reported by a gate.

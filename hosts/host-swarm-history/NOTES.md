# host-swarm-history — NOTES

Read-only timeline projector for the Time Travel / Swarm History lens (Wave 4).
The wire contract is `CONTRACT.md` in this folder; this note records only what
the contract does not repeat: why the crate sits where it sits, the exact
adapter mappings, and the v1 limits. No verb is declared and no pack is
linked into the library: a future pack or host endpoint calls `project` with values it has
already read under the caller's sight.

## Placement (order rules)

`tools/check_order.py` forbids a core crate from naming a forms crate (rule 4)
and forbids a pack-layer crate from naming anything but `core-pack-api` and
forms crates (rule 6), so no core or pack crate can adapter on both the
published forms types and the Gate receipt type (`core-gate-read`, layer
`gate`). A host-layer library can name both, as `host-door-client` and
`host-node` already do in their own ways; this crate is a host library of
layer `host` and names `core_gate::types::{Receipt, ReceiptEnd}` exactly as
`host-node` does. It reaches no network, disk or clock (the boundary lint):
every moment comes from an input value.

## Adapter mappings (actual field -> wire field)

- Receipt (`core-gate-read`): `id`/`call`/`outer` typed ids unwrap with
  `typed_id!` `.id()` to `Id` hex; `actor`/`for_whom` are `core-decls`
  `Holder{kind,id}` -> `actor`/`actor_kind`/`for_whom`/`for_whom_kind`;
  `place.world` only; `changed` row keys in input order; `under`, `proved`,
  `made_with`, `carried`, `cost`, `versions_beside`, `acts` are read by no
  wire field in v1.
- Talk (`forms-talk`): `TurnSeen.turn` is the turn id (`Turn` has none);
  `TurnSeen.end` is the newest end; exchange runs are the caller's
  `TurnRead.exchange` value, previews capped at 200 chars. Message texts and
  reactions are not copied.
- Dispatch (`forms-dispatch`): `WakeShown` is paired with the agent from `InboxArgs` (`WakeInput`). `SeatRun` has no
  timestamp, so the caller pairs it with a `Moment` (`RunInput`).
  `SeatRun.wakes` names the wakes carried, not just the last wake nearby.
  `RunRef::Child.child` identifies the child run, not a person.
- Artifacts (`forms-artifacts`): `VersionSeen` has no artifact key, so the
  caller pairs each version list with the `RowKey` it asked for
  (`ArtifactVersions`). `hash` is `BlobHash::to_hex()`.
- Experiment (`forms-experiment-loop`): `VerdictShown` maps directly;
  `[u8; 32]` candidate/incumbent hashes hex-encode via `core_base::hex`.

## Read check

The test-only packs run through `proofs_host::Vault`. It decodes a real Gate
receipt in the named row format and pack replies in postcard. A task is not a
seventh event kind: its entity key joins `receipt_changed` and `wake_cause`
as `ext:row:<table>:<key_hex>`. Two uploaded versions and a comparison of two
saved recall plans supply the heads. A member admitted with `History::FromNow`
gets a separate projection of their own read, without the earlier turn.

## Marker discipline

Promotion/rollback come only from the verb reported on an applied Gate receipt
(`lane.arm.promote`, `asr.adapter.promote`; `asr.adapter.back` or a
`rollback` dot-segment). `talk` job-end marks, artifact publishes, definition
saves and experiment advances keep their own words in refs and gain no
promotion marker. Extend the verb table only with verbs a gate actually
reports, and add a test beside `promotion_marker_only_for_actual_promote_verbs`.

## Limits (v1)

- `place` reduced to its world; place axes are not in the wire.
- Duplicate event ids keep the first occurrence; input counts still count
  every handed-in item. Callers who need last-wins must dedup before calling.
- No pagination inside the projector; the caller bounds the slices.
- `run` events are placed at the moment the caller supplies; two sightings
  of the same run (same run id) dedup to the first.

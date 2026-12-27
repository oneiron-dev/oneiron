# Wave 8: Gate and Run decisions

Run both commands from the repository root. Use separate receipt directories.

    python3 -IB tools/price_proof/wave8/check.py --jobs 2 --out /path/to/proofs
    python3 -IB tools/price_proof/wave8/check.py --jobs 2 --faults --out /path/to/controls

`--work DIR` selects the pinned verifier directory. `--only NAME` can be repeated.
See the [parent README](../README.md) for setup, containment and model assumptions.
This checker loads a private instance of the parent runner and stages its own modules.
The original runner, its default set, and the scheduled job are unchanged. `paths`
lists this suite's source inputs; it does not register a job. No generated walks.

## Claims

| Root | Shipped function at base revision | Contract |
|---|---|---|
| `tryopen` | `core/core-run/src/lib.rs:574` · `TryState::is_open` | Ready, Claimed, Running, Parked, Stopping and Unconfirmed block the next try; None, Closed and WrittenOff do not. |
| `deadline` | `core/core-run/src/tries.rs:30` · `later` | Advance the moment by the delay in milliseconds, saturating at 2^64 − 1 instead of wrapping. |
| `waitclass` | `core/core-gate/src/commit/run_measure/joins.rs:848` · `wait_class_of` | Map Ready to Queue, PersonWait to Person, OtherWait to Other, Unknown to an explicit Unknown, and the other 12 states to None. |
| `pendingcall` | `core/core-gate/src/commit/call_key.rs:72` · `is_open` | Only Held and IntentWritten leave a call open. |
| `endtag` | `core/core-gate/src/commit/receipt.rs:462` · `end_tag` | Encode the nine endings from Applied to ReadLeft as consecutive tags 1–9. |
| `outcome` | `core/core-gate/src/commit/run_measure.rs:525` · `outcome_of` | Preserve the six call endings; FirstCommit, Received and ReadLeft have no call outcome. |
| `rolewrite` | `core/core-gate/src/commit/run_measure/sources.rs:507` · `is_write_role` | Changed and ProducerSource are the only write roles. |
| `priority` | `core/core-gate/src/commit/run_measure/sources.rs:511` · `role_rank` | ProducerSource, Changed, Served, InnerRead, OuterRead, JoinedSource rank 5 down to 0. |
| `tables` | `core/core-gate/src/commit.rs:2373` · `WriteClass::is_eligible_under` | PageData batches under PageData or Declared. DeclaredBatchEligible requires Declared. Never batch DirectOnly or under None. |
| `archival` | `core/core-gate/src/tables.rs:1149` · `ReceiptSuitePolicy::requires_archival_slh_dsa` | Only FastPq needs a separate archival signature. |
| `grouplimits` | `core/core-gate/src/commit.rs:2394` · `GroupCommitLimits::default` | A fresh group has limits of 64 entries and 1,048,576 bytes. |
| `tickbudget` | `core/core-gate/src/tick.rs:87` · `TickBudget::default` | The initial budget is 256 steps. |
| `cutzero` | `core/core-gate/src/call/run_cut.rs:281` · `is_zero_u64` | Omit the checkpoint epoch exactly when the referenced u64 is zero. |
| `roundzero` | `core/core-gate/src/effect/rows.rs:734` · `is_zero_u32` | Omit the recovery ask round exactly when the referenced u32 is zero. |

Each `Spec.lean` states the return value, termination and preservation of caller
memory. `Steps.lean` checks the execution against captured MIR. `Proof.lean`
proves `Expected.claim`, including safety on every valid entry. No tests or
sample inputs stand in for universal quantification. The six scalar matches
(`tryopen`, `pendingcall`, `endtag`, `rolewrite`, `priority`, `archival`) use
v1's empty caller memory. The rest use v2 with arbitrary valid caller memory.
`Counter.lean` proves that each valid shared reference actually loads the
counter used in the answer. The two constructors establish initial limits,
not the behavior of a running scheduler or group commit.

## Extraction and controls

All target functions are in `core-gate` or `core-run`. Source ranges in
`check.py` are inclusive and pinned by whole-file SHA-256 at
`023b36f99633454e59a90172087be7b65ef3ccfb`. An edit anywhere in a pinned input
requires review: check the declarations, imports, discriminant and field order,
methods and fault sites before updating ranges and pins. The copies keep the
entire function including its signature. Types are copied without outer derives;
no derived behavior is needed. For `archival` only the selected method goes
inside its original impl. For `tables` the module name preserves `crate::tables`.
`Moment` from `core-rows` and `ReceiptEnd` from `core-gate-read` are declaration
inputs only; the latter reaches Gate through its pinned `types` re-export.
No function is taken from those crates.

The controls change one unique fragment in a fresh copy per run. An error in
compilation or capture is not a refusal. A refused mutation means the proof
failed to validate that changed copy, not that Lean proved the opposite claim.
These are isolated units in the pinned model, not guarantees about generated
serialization, signature validity, callers, storage, or a deployed executable.

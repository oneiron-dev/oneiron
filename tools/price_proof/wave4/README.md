# Wave 4: check-in, gate reads, replica state and storage

Run from the repository root with the same pinned environment as [price_proof](../README.md):

    python3 -IB tools/price_proof/wave4/check.py --jobs 2 --work WORK --out OUT
    python3 -IB tools/price_proof/wave4/check.py --jobs 2 --work WORK --faults --out FAULTS

Use distinct output directories. `--only NAME` is repeatable. `WORK` is the verifier's work
folder; as in the parent runner, the first use sets it up if missing. The first command checks
all ten selected units. The second changes one Rust expression at a time; only a proof failure
in Lean's audit counts as a refusal. Neither a broken capture nor a skipped test is a pass.
This suite is separate: it uses the parent's checker for execution and receipts but does not
change the original CLI or timer. `paths` lists the dependencies for this suite, not the timer.

| Root | Rust function | Source | Contract |
|---|---|---|---|
| `silence` | `WhyNoEnd::by_rule` | `core/core-checkin/src/silence.rs` | Only OwnData and AskedOnce are non-ending by rule, out of seven reasons. |
| `basis` | `ContributorBasis::is_no_wider_than` | `core/core-checkin/src/act.rs` | Contributors is narrower than ActingOnly; equality is allowed in both cases. |
| `legacy` | `From<LegacyOpeningChoice> for Reply` | `core/core-gate-read/src/opening.rs` | Old ApproveOnce, ApproveAlways, Deny map to Reply tags 0, 3, 2. No old choice means StopAsking. |
| `savepeer` | `From<BehindState> for StoredBehind` | `core/core-replica/src/behind.rs` | NotFilled, Behind, CaughtUp and BehindErase keep their tags on save. This is the encoder, not the decoder. |
| `wiretag` | `ReceiptWireVersion::to_wire_byte` | `core/core-gate-read/src/crypto_policy.rs` | DirectV1 emits 1, GroupBatchV2 emits 2. |
| `routeband` | `is_valid_band` | `core/core-gate-read/src/model_routes.rs` | The model route floor accepts 0–3 and 255 only. This is the gate reader, not the memory predicate. |
| `readtag` | `ReceiptWireVersion::from_wire_byte` | `core/core-gate-read/src/crypto_policy.rs` | 1 and 2 decode as Some(DirectV1) and Some(GroupBatchV2); every other byte returns None. |
| `imagebit` | `image_piece` | `core/core-store/src/engine.rs` | Set bit 62 and preserve all other generation bits, even when bit 62 or 63 was already set. |
| `arraylen` | `journal_size::array_header` | `core/core-store/src/door.rs` | Array headers cost 1 byte through length 15, 3 through 65535, then 5. |
| `uintlen` | `journal_size::uint` | `core/core-store/src/door.rs` | Unsigned integers cost 1, 2, 3, 5 or 9 bytes, changing at 128, 256, 65536 and 2^32. |

## What is proved

Read each `Spec.lean` for the contract. It covers all valid inputs: the exact normal result,
termination, no panic and unchanged caller memory. `basis`, `legacy`, `readtag` and `savepeer`
use `Decisions` (v2, any valid caller memory). The others use `Scalar` (v1, empty memory).
The stored widths assume Anneal's 64-bit target. `Ranges.lean` proves scalar comparisons and
assignments against captured MIR; `Steps.lean` follows the branches. The byte proofs reject
reserved intervals symbolically. Step counts are proof witnesses, not runtime limits.

The checker copies declarations and functions from the indicated files, not Rust models.
It checks enum tags in order and strips outer derives (no serde here), retaining `Default`
for the verbatim `#[default]`. `basis` copies only the selected method in its impl. The two
journal helpers retain their original indentation inside isolated modules. `legacy` also uses
`core-checkin`'s `Reply`; `savepeer` uses `life::BehindState`. `routeband` copies the actual
`core-rows` level constants. These checks assume the pinned compiler, faithful capture, the
model and the source extraction. The extractor checks the current declaration shapes, not
arbitrary Rust syntax. Review it when changing imports, attributes or modules.

This does not prove caller authorization, receipt verification, synchronization, or the full
journal encoder. In particular, setting bit 62 alone does not imply uniqueness or disjointness
from other namespaces without bounds on the supplied generation.

# Grant, Scope and Setting: isolated authority decisions

From the repository root, run both commands (on a proof host with the pinned toolchain):

    python3 -I tools/price_proof/authority.py --work WORK --jobs 2 --out PASS
    python3 -I tools/price_proof/authority.py --work WORK --jobs 2 --faults --out FAULTS

Use fresh output directories. `--only NAME` selects a root. This is an **opt-in**
catalogue: it reuses the adjacent `check.py` runner, sandbox, proof admission and
fault rules, but does not edit its catalogue, `paths` or the timer. Running the old
command alone does not run these proofs. The controls make 27 separate Rust copies;
a compile/capture failure is not a refusal by Lean.

## What the roots measure

A root is a decision, not necessarily its enclosing Rust function. Only `tier`
copies an entire free function. The other roots put the decision in a function
whose parameters are the inputs at that program point. They do **not** prove the
code computing those inputs, surrounding short-circuit terms, or later effects.
Each `Spec.lean` names the isolated compiler path and the exact expected answer.
All input combinations are covered, whether reachable together in the caller or not.

| Name | Source in `core/core-*/src/` | Claim and boundary |
|---|---|---|
| `binding` | grant/circles.rs:183, `Binding::state_at` | Neither expiry nor a proved end may be present at the first two checks. The local ends search still follows. |
| `legacy` | grant/act_power.rs:2370, `judge_act_power` | Either legacy route triggers ordinary evaluation on this path. Not a grant of power. |
| `tier` | scope/disclosure.rs:32, `effective_tier` | At band 3 or above, including 255, force A. Preserve either request at 0–2. |
| `thread_basis` | scope/thread.rs:348, `PrivateThread::basis` | A roster member gets Roster, otherwise Outside. This does not establish membership or outside authority. |
| `roster` | scope/log.rs:448, `ChangeLog::judged` | A line counts iff neither a fallen footing nor a concurrent end defeats it. |
| `claimant` | scope/reader.rs:203, `held_row_readable_as` | Named holder or owner passes the claimant term. Reader and source checks are separate. |
| `weight` | setting/slot.rs:334, `counts_for` | For ordinary values with a decider, no power and no own row means Proposal. Otherwise own-counting doubt means Held, undoubted power means Full, the rest SafeMove. Excludes relation, decider selection and Pin counting. |
| `seat` | setting/slot.rs:663, `plan_seat_slot` | The standing guard stops all but Empty and Settled. An earlier unreadable check may already have refused. |
| `rooting` | setting/slot.rs:1340, `fold_act_per_key` | The first two rooting requirements are a proved batch and a checked key. Kind and both history tests are separate. |
| `skip` | setting/slot.rs:1063, `Reading::contribution` | Skip this visit iff neither new nor walking behind. Not a termination proof of the fold. |
| `area` | setting/read.rs:402, `ReadContext::circles` | Exclude as unrelated iff neither here nor ancestor. Active membership is still required. |
| `taint` | setting/mark.rs:806, `relaxation` | On the risky-key path, either a softened mark or looser value triggers a report. |
| `preserve` | setting/shape.rs:46, `moved_at_open` | Skip a value write if an edit is at least as recent or the rooted fold holds the slot. Excludes the separate Pin branch. |

## Source and proof checks

`authority.paths` pins the **whole files** by SHA-256, including the context of
local variables, enum tag order, imports and two external declarations. It is
intentionally stricter than a snippet search. Any edit, even to a comment in an
input file, requires review before updating its digest and extraction ranges.
Check the extracted `.rs` in `--out` against the code and the specification.
The level constants come from core-rows, and SlotStanding from core-decls;
neither contributes a decision function. Enum derives are omitted, not used.

The nine two-boolean roots retain the source expression and operand names, as
does the standing guard. The thread match drops an unused receiver. For `weight`
the three match inputs are arguments: `proofs.power_live` and `proofs.doubt`
lose their field qualifier, `own` is already a local, and the arms are verbatim.
There is no mock implementation of an upstream check. These extraction boundaries
are assumptions, not a mechanically proved equivalence to the surrounding crate.

The pure scalar roots use `Scalar.lean`. `tier`, `thread_basis` and `weight`
use `Decisions.lean` with arbitrary valid caller memory. `tier` also uses
`Lemmas.lean` for unsigned comparison. Each proof establishes safety, the exact
normal return, termination and unchanged caller memory under its profile. Steps
are witnesses, not execution limits. The compiler, capture and experimental
model limitations in `README.md` apply. No binary equivalence is claimed.

# Wave 5: memory, declarations and rows

Run from the repository root (same prerequisites and exit codes as `check.py`):

```sh
nice -n 10 python3 -I tools/price_proof/check_wave5.py --jobs 2 --work "$work" --out "$out"
nice -n 10 python3 -I tools/price_proof/check_wave5.py --jobs 2 --work "$work" --faults --out "$faults"
```

Use a private work folder and separate, fresh receipt directories. `--only NAME` is repeatable.
This is a separate entry point for eleven roots and twenty-two controls. It supplies the root list,
extractor and fault substitutions to the existing checker in this process only; it does not change
`check.py`, `job.sh` or their default suite. Use `wave5.paths` for change detection when scheduling
this suite. Each control mutates just one fragment of a fresh copy. A compiler failure is not a refusal.

| Name | Function | What the caller gets |
|---|---|---|
| `eraseorder` | `PresenceState::erase_order` | EraseBegun through ErasedClosedWithRemovedMachine rank 1 through 5; all other states rank 0. |
| `plainlevel` | `plain_band_level` | The stamped byte unchanged, level 2 if unstamped, no level if unproved. This is not band validation. |
| `funnelpair` | `MrlFunnel::new` | The two usize limits, in order, without clamping. |
| `funnelactive` | `MrlFunnel::active` | A nonzero prefix strictly shorter than the dimension count and a nonempty shortlist. |
| `rulemeet` | `CompareRule::has_meet` | Exactly the seven combining rules, not NotComparable or OrderedNeverMerged. |
| `ruletype` | `CompareRule::takes` | Int for numeric rules, Bool for Boolean rules, List for set rules, Map for entrywise subset, otherwise None. |
| `signpair` | `ChangeSigner::signed_in` | Both the actual signer and the format byte unchanged. Not a check of a signature or of its format. |
| `normalkey` | `SetBy::is_normal` | Only Normal. |
| `vaultjob` | `JobPlace::is_vault` | Only Vault. |
| `pactend` | `PactState::is_ended` | Disconnected or Dissolved, not merely Suspended. |
| `stepbefore` | `Step::after` | Exact predecessor in the outer trace; no predecessor for Queue or MemoryReads. CommitPrepare follows PackBody. |

Read each `Spec.lean` for the exact statement. The first two scalar matches (`eraseorder`, `rulemeet`)
use profile v1. All others use v2. `Wave5Borrow.lean` derives the discriminant of a fieldless enum
from the actual valid input reference, covering arbitrary caller allocations and offsets. Every proof
requires normal return, termination and unchanged caller memory as well as safety for every valid entry.

Extraction copies the original function or the original impl header, selected method and closing brace.
It checks declarations, field order, variant order and attributes before dropping derive lists (retaining
`Default` for `#[default]`). The isolated crate has no serde: the exact serde field default on
`ChangeSignature.format` is checked then omitted. No serialization or recovery behavior is claimed.
`plainlevel` uses the original `level` module, not a reconstructed table. These are proofs about the
captured functions under the pinned Rust MIR and Lean semantics, not the full crates or their callers.

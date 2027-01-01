# Wave 7: base, secrets, vault and host decisions

From the repository root, run both checks with a separate output directory for each:

    python3 -IB tools/price_proof/wave7/check.py --jobs 2 --out /path/to/proofs
    python3 -IB tools/price_proof/wave7/check.py --jobs 2 --faults --out /path/to/controls

Use `--work DIR` to point at an existing pinned verifier, or see the [parent README](../README.md)
for setup and trust assumptions. `--only NAME` may be repeated. The runner loads a private copy of
`../check.py` and reuses its sandbox, setup, receipt tests and exit codes. It does not change the
parent's proof list or schedule. Run this suite explicitly. There are no regenerated steps here.

## What is checked

Each `Spec.lean` states the precise answer, termination and preservation of caller memory for the
entire input domain, not just the control cases. `Steps.lean` checks execution on the captured MIR.
`Proof.lean` discharges `Expected.claim`, including safety on all valid entries. Scalar (v1) claims
use the empty caller memory; v2 claims quantify over every valid caller memory. Step counts witness
termination. The inputs use the pinned x86-64 Linux target, not host-sized arithmetic in Python.

| Name | Rust source under `src/` | Claim |
|---|---|---|
| `hexbyte` | core-base `hex.rs`, `nibble` | Only ASCII 0–9 and a–f return `Some`, with values 0–15. |
| `reserve` | hosts/home `native/mod.rs`, `reserve_of` | Floor of a quarter of the u64 window, capped at `most` unless that limit is zero. |
| `strict` | core-secret `rule.rs`, `Strictness::of` | Forward evidence wins, including ties; reverse alone gives Looser; neither gives CannotCompare. |
| `renew` | core-secret `renewal.rs`, `renews_after_refusal` | Only status 401 with no prior forced renewal returns true. |
| `blank` | core-secret `broker.rs`, `blank` | Exactly space, horizontal tab, CR and LF. |
| `segment` | core-secret `scan/raw.rs`, `is_raw_segment_break_byte` | Exactly NUL, LF, CR, ampersand, comma, semicolon, square brackets and braces. |
| `isguest` | hosts/node `child.rs`, `ChildPolicy::is_guest` | Both guest variants and no other policy. |
| `disclaim` | hosts/node `child.rs`, `ChildPolicy::disclaims_responsibility` | GuestDisclaimed only. |
| `guest` | hosts/node `child.rs`, `ChildPolicy::guest` | False selects Guest, true selects GuestDisclaimed. Neither selects Organ. |
| `stopped` | hosts/node `outside/native_stop.rs`, `host_stop_complete` | Requires reaped root, empty tracker and no live group, together. |
| `askmove` | core-vault `end.rs`, decision in `ask` | Delete selects AskDelete; Erase selects AskErase. |
| `landmove` | core-vault `end.rs`, decision in `land` | Delete selects (Delete, Deleted); Erase selects (Erase, Erased). |

The first ten roots are complete shipped functions or methods copied verbatim. The last two are
**expression-level** checks of the two pure decisions inside otherwise stateful functions, not
proofs of `ask` or `land` as a whole. `ask_move` returns the local `by` from the original let
statement. `land_move` returns the original match expression directly, on a one-field input with
`VaultEnd`'s `act` field. No arms are generated. The wrappers, names and projected input are
proof-only. The surrounding store access, wait, objections, transition table, calls to `Life::go`
and writes are outside these claims; so is end-to-end enforcement in callers of the other roots.

`paths` lists source dependencies. The extractor checks declarations, enum tag order, outer
derives (omitted in the copies), and the shape of the vault extraction sites. These are guards for
the current source style, not a Rust parser or a proof of extraction. Recheck them if the modules,
imports or layout change. A change of MIR alone can require a new walk even when behavior is unchanged.

## Controls

`FAULTS` in `check.py` lists the semantic changes for each root. Each is an independent substitution
in a fresh copy with the original specification and proof. The checker requires a unique match and
requires a Lean error in `Steps.lean` in the audit phase. A heartbeat limit, broken build or
skipped check is not a refusal. Keep the receipts and inspect the diagnostics as well as the summary.

# Wave 6: decisions in seven packs

Use the pinned environment described in [price_proof](../README.md). From the repository root:

    python3 -IB tools/price_proof/wave6/check.py --jobs 2 --work WORK --out OUT
    python3 -IB tools/price_proof/wave6/check.py --jobs 2 --work WORK --out FAULTS --faults

Point `WORK` at a private copy of the prepared verifier. The parent setup script runs if it
is missing or stale. Use separate fresh output directories. `--only NAME` is repeatable.
The first command checks twelve selected units. The second checks two independent changes
per unit and two more for live taint, allowing it and reporting it as stale. Each change must
fail in Lean's audit. A compiler or capture failure does not count.
This standalone suite uses the parent runner and verifier. It does not extend the parent
runner's default set, timer or path filter. `paths` lists this suite's dependencies.

| Name | Rust function | Source | Contract |
|---|---|---|---|
| `archive` | `ForkState::is_archived` | `packs/pack-document-editing/src/forms.rs` | Only Rejected and Withdrawn are archived; Merged and Switched are not. |
| `rerank` | `Effort::reranks` | `packs/pack-recall-ranking/src/effort_plan.rs` | High, Xhigh and Max alone rerank. |
| `semantic` | `is_semantic_read` | `packs/pack-recall-ranking/src/capability_budget.rs` | Words, Vector, both second-question reads and Media count as semantic; Sound does not. |
| `seeded` | `Own::starts_from_rows` | `packs/pack-recall-ranking/src/body/arms.rs` | Only Walk and Sources start from rows. |
| `writer` | `class_of_writer` | `packs/pack-document-editing/src/receipt_admission.rs` | A person gives Stated; any other writer gives Concluded. |
| `stamp` | `publish_taint_stamp` | `packs/pack-artifacts/src/serve_check.rs` | Clean publishes without a stamp. Live taint always returns `TaintedLive`. Stale taint gets a stamp if allowed and returns `TaintedStale` otherwise. |
| `hours` | `hours_named` | `packs/pack-model-routing/src/call_deadline.rs` | Distinct endpoints; start 0–23, end 0–24, including overnight spans. |
| `sigma` | `resolve_sigma_secs` | `packs/pack-recall-ranking/src/time_score.rs` | Zero selects 86,400 seconds. Every positive value is preserved. |
| `tokens` | `tokens_for_bytes` | `packs/pack-context-board/src/frame.rs` | The byte estimate rounds up once: (n + 3) / 4 in natural numbers, even for usize::MAX. |
| `packing` | `zstd` | `packs/pack-storage-tiers/src/tiers.rs` | Set Zstd, preserve all i32 level bits, u64 piece size and the unit flag. Not a level-range validator. |
| `bykind` | `BudgetCounts::get` | `packs/pack-recall-ranking/src/budget_cut.rs` | Every budget kind selects its own count, including Other, with no restriction on the five counts. |
| `wider` | `Change::widened` | `packs/pack-agent-definitions/src/rules.rs` | Either bound or model expansion counts as widening; tightening cannot cancel or cause it. |

Each `Spec.lean` states an exact normal result and termination for the full input domain;
there is also a safety obligation for all valid entries. In profile v1 the caller memory
is empty. In v2 it is preserved for all valid inputs. `wider` uses the pinned layout of
`&Change`: it derives both Boolean loads from entry validity, including for references at
nonzero offsets, rather than assuming the reads succeed. The spec compares the output to
the OR of the two loaded fields. The middle byte is the separate tightening flag.
The step counts are sufficient proof witnesses, not assumed execution bounds.

The checker copies selected declarations and bodies from `--tree` (default: the repository).
Only `packing` needs non-pack Rust data: `Packing` and `Codec` declarations from
`core/core-pack-api/src/tier_of.rs`. No function from there is staged. Outer derives are
omitted except `Default` on `Effort` to preserve its `#[default]`. For partial impls the
original method is kept between the impl's braces. The checker guards the expected headers,
declaration order, fields and relevant imports. It is specific to these sources, not a Rust
parser or proof of source extraction. Check the isolated Rust kept by `--out` when updating.

Trust the pinned rustc, MIR capture, Lean semantics and kernel checks as in the parent suite.
These are selected-unit results for x86-64 (64-bit pointers, overflow checks off), not a
proof of the rest of a pack, its callers, serialization or a deployed binary. Verifier pins
and the parent suite remain unchanged.

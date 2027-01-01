# Untangle scoreboard

At `364fb1c66e`, the branch has removed **0 test lines (0.00%)** and **355 other Rust lines** since `6bc42dd2fb`. Net change across tracked Rust is **0.355 KLOC removed**. The target is 45–55% fewer test lines.

| Area | Other before | Other now | Test before | Test now | Test lines cut | Test attributes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| leaves | 29,981 | 29,931 | 12,310 | 12,310 | 0 | 206 → 206 |
| core | 334,401 | 334,096 | 319,127 | 319,127 | 0 | 3,331 → 3,331 |
| packs | 311,040 | 311,040 | 217,231 | 217,231 | 0 | 3,695 → 3,695 |
| hosts | 202,243 | 202,243 | 234,149 | 234,149 | 0 | 2,385 → 2,385 |
| proofs | 0 | 0 | 36,883 | 36,883 | 0 | 108 → 108 |
| components | 42,063 | 42,063 | 25,670 | 25,670 | 0 | 438 → 438 |
| import | 2,758 | 2,758 | 1,742 | 1,742 | 0 | 46 → 46 |
| tools | 0 | 0 | 43 | 43 | 0 | 0 → 0 |
| workspace-hack | 1 | 1 | 0 | 0 | 0 | 0 → 0 |
| **All Rust** | 922,487 | 922,132 | 847,155 | 847,155 | 0 | 10,209 → 10,209 |

## Verification in progress

The first native macOS wave exercises the original tests with the production changes. CUDA uses one architecture check and synchronised copy path. The crypto leaf shares wire checks and signature framing. Entity edits now use a common authorization path. Machine state and schedule eligibility each have a single fold or check. The core value crates share framing and name lookups.

The base has 680 valid guard edit locations. The independent name audit found trial tests already absent and legacy paths for tests now included in larger binaries. The branch will be checked for further losses against this base.

The repository uses shrinking `proptest` suites. The pinned Anneal capture driver requires Linux. Native macOS compilation alone cannot prove Rust MIR. Eight existing authority source hashes differ at the base. Linux replay and the named platform inventory are in progress.

## Changes by crate

The table includes crates with committed Rust changes. A negative cut means the test suite grew. The totals above include unchanged crates and all protected paths.

| Crate or path | Other before | Other now | Test before | Test now | Test lines cut | Test attributes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `core/core-base` | 1,267 | 1,231 | 717 | 717 | 0 | 27 → 27 |
| `core/core-base-derive` | 411 | 387 | 0 | 0 | 0 | 0 → 0 |
| `core/core-machine` | 4,613 | 4,430 | 2,796 | 2,796 | 0 | 62 → 62 |
| `core/core-project` | 2,708 | 2,666 | 2,060 | 2,060 | 0 | 48 → 48 |
| `core/core-schedule` | 2,083 | 2,063 | 921 | 921 | 0 | 34 → 34 |
| `leaves/leaf-crypto` | 11,687 | 11,659 | 6,094 | 6,094 | 0 | 70 → 70 |
| `leaves/leaf-cuda` | 1,553 | 1,531 | 427 | 427 | 0 | 11 → 11 |

## How to read the counts

Each snapshot counts newlines in every tracked `*.rs` blob. The base has 3,803 files and 1,769,642 lines. The brief's rounded estimate used a different inventory. The same rules apply at both revisions.

* Start with the test spans and test modules identified by `tools/rust_workspace.py`, per member. Include integration suites, `*_tests.rs`, proof harnesses under `proofs/`, shared declaration and kept-byte tests, and the opened-items compile probe.
* Treat benchmarks and examples as other Rust. When an integration test includes a production module by path, count its own test spans, without charging the entire implementation to tests.
* Count literal `#[test]` attributes after masking comments and strings. Test registrations vary by platform, features, macros, repeated module imports and doctests. Runtime pass counts are separate.
* A passing list check validates a guard's edit location. It does not demonstrate that the mutation failed its expected test. An ignored, filtered, unsupported or unexecuted case never contributes to passed tests.

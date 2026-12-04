# NOTES of pack-app-runtime (first build, Sat 5 Dec 2026)

## The three numbers
- Lines of Rust: 883 of code (`src/` without `tests.rs`), 438 of tests. The old code it stands for: 622 lines
  (backend.rs 373, backend_runtime.rs 249). Fewer than the old lines today; the brief expects about 1,400 when the
  guest runs, because the old code held no state, no Grant for an app and no verbs.
- `tools/crate_seconds.sh pack-app-runtime` (three runs, median, loaded builders' machine): check after a one-line
  edit 0.23 s, the workspace's check after it 1.84 s, tests 4.14 s. `test_change.py`: 18 tests in 2.5 to 3.3 s.
- Crate lines: 1321 with tests (budget 40,000).

## The gate (brief section 6), sentence by sentence
| sentence | state | test or need |
|---|---|---|
| 6.1 one request through `app.handle`, the guest's answer back | NOT PASSED: G23-JOIN | the door as it stands: `app_handle_makes_the_real_call_of_the_runner_port_and_while_the_gate_refuses_it_nothing_is_written` (refused `pack.route_halted`: no runner pack is installed; the Gate's join J1 has not landed) |
| 6.2 an import calling a verb with an empty app Grant refused; one power given: allowed, receipt names the app | NOT PASSED: G39 | the refusal half is pure (`a_verb_the_guest_asks_for_is_refused_while_the_app_holds_no_grant`); while G39 is open no nested call is made at all |
| 6.3 compare-and-set twice, the second `app.state_changed`; close, reopen, tick: state as written, backend on | PASSED | `a_compare_and_set_twice_with_the_same_expected_value_the_second_ends_in_state_changed_and_after_a_close_a_reopen_and_a_tick_the_state_reads_as_written_and_the_backend_is_still_on` |
| 6.4 a caller from outside under the link tier; a private app answers its owner only | NOT PASSED: G16, G8 | `artifacts` answers `artifacts.tier_not_built` for the link and public tiers |
| 6.4 turning the server side on widened no audience (as far as the pointer's tier decides it today) | PASSED | `turning_the_server_side_on_widened_no_audience` |
| 6.4 an artifact with no server side: `app.no_backend` | PASSED | `a_request_to_an_artifact_with_no_server_side_ends_in_no_backend` |
| 6.5 a reader with no `app.admin` gets nothing from `app.state.read` | PASSED | `a_reader_with_no_app_admin_gets_nothing_from_app_state_read` |
| 6.5 a visitor is shown only what the pointer's tier may see | NOT PASSED: G8 (and G23-JOIN) | |
| 6.6 erase the artifact: `app.backend` and every `app.state` row gone in the erase's commit | PASSED | `erase_the_artifact_its_app_backend_row_and_every_app_state_row_are_gone_in_the_erases_commit` (body switched off, every stored row and every large bytes scanned for three markers, asserted present first) |
| 6.7 secret leaving: the guest's request carries no credential or cookie | PART: the rule is proved pure (`the_guest_sees_no_private_or_hop_header_and_keeps_every_plain_one`); through a guest NOT PASSED: G23-JOIN | |
| 6.7 data with no copy, money leaving, the owner locked out (nested verbs under the app's Grant) | NOT PASSED: G39, G23-JOIN | |

The door test of 6.1 also proves that a backend row put again (off, then on with no handler) still reads its
code: the request gets past the code's read and staging to the runner port.

Also proved: `app_enable_turns_the_server_side_on_and_app_disable_turns_it_off_until_it_is_enabled_again`,
`app_state_clear_deletes_every_key_of_one_app_and_none_of_another`, and pure properties of the ported rules and the
import loop (`src/tests.rs`). The four every pack owes: install with no step by hand (every test opens with the
core's install and a tick), close/reopen/tick (6.3), the second reader (6.5: a member at the same place without the
power is refused; the Owner, holding it, at another place gets `app.no_such_artifact`), the erase (6.6).

## The old lines
| piece | mark | old file (old repository) | old lines | new |
|---|---|---|---|---|
| what reaches the handler | PORT | `crates/oneiron-server/src/api/artifacts/backend.rs` (+ `route.rs` `selector_query_pair`, `decode_component`) | 373 | `src/request.rs` 104, the checks in `src/body.rs` |
| one exchange with a guest | REWRITE | `crates/oneiron-server/src/api/artifacts/backend_runtime.rs` | 249 | `src/exchange.rs` 114, `handle` in `src/body.rs` |
| a person made for each backend | DROP | `crates/oneiron/src/artifact_hosting/backend_principal.rs` | 136 | none: an app's Grant is a row (G39); the pack asks no Grant |
| the host's bounds and pairing route | DROP | `config/artifact_backend.rs`, `runtime/artifact_backend.rs`, `api/artifact_backend_pairing.rs` | 129 | none: the pack holds no bound of CPU, memory or sessions |

Rules of `backend.rs` kept: hop headers off both ways (the fixed list and every header a `connection` value
nominates, trimmed, any case); `authorization`, `cookie`, `origin`, `referer`, `forwarded`, `x-forwarded-*`,
`x-oneiron-*` never reach the guest; `host: artifact.invalid` and `connection: close`; the router's control pairs
(`channel`, `forkHash`, `blobVersion`, percent-decoded as the old `decode_component` did; a key that does not decode
is kept) and empty parts off the app's query; `set-cookie` never crosses back; a manifest's handler with an empty
path or no code is refused. Left to the host (the PORT row's "replace"): the route under `/_apps/`, its redirect and
`Location` rewrite, the content security policy (it needs the request's authority), `cache-control`,
`referrer-policy`, `x-content-type-options`.

## What stays after an erase
Nothing of the app: both kinds are written from the artifact's row and go with its erase; the handler's code is large
bytes the backend row uses and goes with it. `app.handle`'s answer is not kept by the Gate (`answer_not_kept`).

## What is NOT done, each with its reason
- The guest's run (6.1, 6.7 through a guest): G23-JOIN; `app.handle` builds `RunnerStart` with the real forms, stages
  the code, calls start, resumes each import from the pure loop, and drops the instance when a resume fails. When J1
  lands only `app.import.call_verb` changes (marked `J1:` in `src/exchange.rs`), and with G39.
- The key `app.backend.default` of the brief is not declared: it decides whether an artifact whose pinned tree holds
  `oneiron.backend.json` has a server side with no `app.enable`, and `artifacts` reads no pinned tree yet
  (`Pinned::Tree` answers `artifacts.form_refused`). So `app.enable` is handed the handler's path and code.
- Two keys the brief does not name: `app.runner` and `app.runner.fence` (both RISKY): the core keeps no default filler
  of the runner port, and the caller names it from a Setting of its own (the contract's own example names
  `sandbox` and `sandbox.fence.in_program`; `sandbox-runner` has published no names: `// NAMES[sandbox-runner]`).
- One verb the brief does not name: `app.state.compare_and_set` (power `app.enable`): the guest's compare-and-set
  through a door a person can call, the same function (`AppState::swap`), so sentence 6.3 is proved today.
- The brief's power `app.admin` is `app.enable`'s name: the core resolves a power only to a verb's name (the install
  refused `app.admin` with `pack.unknown_reference`).
- Undo doubts: `app.enable` with a new handler replaces the code, and `app.disable` (its undo) turns it off without
  putting the old code back. `app.handle`'s undo `app.state.clear` is the brief's (section 9 doubts it).
- A counter (G86), live reads (G117), the banked half of section 9: not built, nothing decided.

## The names others lean on
No pack leans on this one. Callers of an app: `app.handle` (`AppRequest` -> `AppResponse`). A runner pack: the
guest's input `GuestRequest`, its output `AppResponse`, its imports `app.import.*`. All in the job's NAMES.md and
`src/forms.rs`.

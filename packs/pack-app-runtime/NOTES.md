# NOTES of pack-app-runtime (first build and its mend run, Sat 5 Dec 2026)

## The three numbers
- Lines of Rust: 858 of code (`src/` without `tests.rs`), 486 of tests (mend run; the first build: 883 and 438). The old code it stands for: 622 lines
  (backend.rs 373, backend_runtime.rs 249). Fewer than the old lines today; the brief expects about 1,400 when the
  guest runs, because the old code held no state, no Grant for an app and no verbs.
- `tools/crate_seconds.sh pack-app-runtime` (three runs, median, loaded builders' machine): check after a one-line
  edit 0.23 s, the workspace's check after it 1.84 s, tests 4.14 s (first build); after the mend run 0.23 s, 0.37 s
  and 2.41 s. `test_change.py` after the mend: 19 tests, run 0.7 s (build 16.4 s after the merge of the core of the
  day, 1.0 s warm).
- Crate lines: 1344 with tests (budget 40,000).

## The gate (brief section 6), sentence by sentence
| sentence | state | test or need |
|---|---|---|
| 6.1 one request through `app.handle`, the guest's answer back | NOT PASSED: G23-JOIN | the door as it stands: `app_handle_makes_the_real_call_of_the_runner_port_and_while_the_gate_refuses_it_nothing_is_written` (refused `pack.route_halted`: no runner pack is installed; the Gate's join J1 has not landed) |
| 6.2 an import calling a verb with an empty app Grant refused; one power given: allowed, receipt names the app | NOT PASSED: G39 | the refusal half is pure (`a_verb_the_guest_asks_for_is_refused_while_the_app_holds_no_grant`); while G39 is open no nested call is made at all |
| 6.3 compare-and-set twice, the second `app.state_changed`; close, reopen, tick: the state as written | NOT PASSED: G23-JOIN | the swap is the guest's import and only a guest writes state; its rule is held pure by properties (`two_swaps_from_one_expected_value_one_lands_and_the_other_ends_in_state_changed`, `a_swap_wins_only_from_the_keys_revision`), its commit guard is the marked place `J1:` in `src/body.rs` |
| 6.3 close, reopen, tick: `app.backend` is still on | PASSED | `after_a_close_a_reopen_and_a_tick_the_stored_app_backend_row_is_still_on` (the STORED rows read before any call: the app left on reads on, the one left off reads off) |
| 6.4 a caller from outside under the link tier is answered | NOT PASSED: G16, G8 | `artifacts` answers `artifacts.tier_not_built` for the link and public tiers |
| 6.4 for a private app nobody but its owner is answered | PASSED for "nobody but"; the owner's answer NOT PASSED: G23-JOIN | `turning_the_server_side_on_widened_no_audience` (a member gets `app.no_backend`; the owner reaches the runner port) |
| 6.4 turning the server side on widened no audience | PASSED | `turning_the_server_side_on_widened_no_audience` (the member's `app.handle` before and after `app.enable`: `app.no_backend` both times, nothing written) |
| 6.4 an artifact with no server side: `app.no_backend` | PASSED | `a_request_to_an_artifact_with_no_server_side_ends_in_no_backend` |
| 6.5 a reader with no `app.admin` gets nothing from `app.state.read` | PASSED | `a_reader_with_no_app_admin_gets_nothing_from_app_state_read` (refused by the Gate for the power; and the core's `memory.read_by_kind` for `app.state` and `app.backend` at the artifact's place answers him no row) |
| 6.5 a visitor is shown only what the pointer's tier may see | NOT PASSED: G8 (and G23-JOIN) | |
| 6.6 erase the artifact: its `app.backend` row gone in the erase's commit | PASSED | `erase_the_artifact_its_app_backend_row_and_every_app_state_row_are_gone_in_the_erases_commit` (body switched off, every stored row and every large bytes scanned for two markers, asserted present first) |
| 6.6 every `app.state` row gone in the erase's commit | NOT PASSED: G23-JOIN | only a guest writes an `app.state` row; the kind is written from the artifact's row as the backend is |
| 6.7 secret leaving: the guest's request carries no credential or cookie | PART: the rule is proved pure (`the_guest_sees_no_private_or_hop_header_and_keeps_every_plain_one`); through a guest NOT PASSED: G23-JOIN | |
| 6.7 data with no copy, money leaving, the owner locked out (nested verbs under the app's Grant) | NOT PASSED: G39, G23-JOIN | |

The door test of 6.1 also proves that a backend row put again (off, then on with no handler) still reads its
code: the request gets past the code's read and staging to the runner port.

Also proved: `app_enable_while_the_server_side_is_on_is_refused_and_app_disable_keeps_the_handler_an_enable_turns_on_again`
(an enable while on, with a handler or without, is refused `app.backend_on`; off keeps the handler row; an enable
with no handler turns the same one on), `every_key_the_guest_read_or_wrote_is_guarded_and_read_once`, and pure properties of the ported rules and the
import loop (`src/tests.rs`). The four every pack owes: install with no step by hand (every test opens with the
core's install and a tick), close/reopen/tick (6.3, on the stored backend rows), the second reader (6.5: a member at
the same place without the power is refused; the Owner, holding it, at another place gets `app.no_such_artifact`),
the erase (6.6).

Who is answered by `app.handle`: the rule is the pointer's tier of `artifacts` (old `backend.rs`:
`visit_authorized_artifact_codebase`, else 404). While `artifacts` decides no tier (G16, G8) every app is PRIVATE: it
answers the proved person whose act wrote the artifact's row, and everyone else gets `app.no_backend`, the word for
an artifact with no server side, so no word tells a stranger a private app is there. The role preset (MEMBER:
`app.handle`) alone opens no app.

What a member can read today: nothing of an app. `app.state.read` needs `app.admin`; the core's
`memory.read_by_kind` (he holds its power) answers him no row of `app.state` or `app.backend` at the artifact's
place. It answers the Owner no row of them either: today the core's read by kind gives nobody a row of a pack's
own table, so this door shows today's state, not the rule the core will keep when it reads pack tables by kind (the
reader's question, a line for the lead).

The writer of every row is the Gate's (`core.memory().writer()`, outside the vault's people only where the Memory
was made for no act): a body hands in none of its own choosing. A table row keeps no writer's class today (core
memory's table put checks the class and stores the stamp), so no door reads it back.

What a caller's retry gets: `app.handle`'s answer is not kept (`answer_not_kept`): a repeat of an applied call is
answered done with empty output and the handler does not run again; a new request is a new call.

## The old lines
| piece | mark | old file (old repository) | old lines | new |
|---|---|---|---|---|
| what reaches the handler | PORT | `crates/oneiron-server/src/api/artifacts/backend.rs` (+ `route.rs` `selector_query_pair`, `decode_component`) | 373 | `src/request.rs` 101, the checks in `src/body.rs` |
| one exchange with a guest | REWRITE | `crates/oneiron-server/src/api/artifacts/backend_runtime.rs` | 249 | `src/exchange.rs` 129, `handle` in `src/body.rs` |
| a person made for each backend | DROP | `crates/oneiron/src/artifact_hosting/backend_principal.rs` | 136 | none: an app's Grant is a row (G39); the pack asks no Grant |
| the host's bounds and pairing route | DROP | `config/artifact_backend.rs`, `runtime/artifact_backend.rs`, `api/artifact_backend_pairing.rs` | 129 | none: the pack holds no bound of CPU, memory or sessions |

Rules of `backend.rs` kept: hop headers off both ways (the fixed list and every header a `connection` value
nominates, trimmed, any case); `authorization`, `cookie`, `origin`, `referer`, `forwarded`, `x-forwarded-*`,
`x-oneiron-*` never reach the guest; `host: artifact.invalid` and `connection: close`; the router's control pairs
(`channel`, `forkHash`, `blobVersion`, percent-decoded as the old `decode_component` did; a key that does not decode
is kept; the hex digit by `core_pack_api::base::hex::nibble_any_case`, the old `oneiron_hex::nibble_any_case`) and
empty parts off the app's query; `set-cookie` never crosses back; a manifest's handler with an empty path or no
code is refused; only a reader authorized for the artifact is answered, anyone else as for no server side (404). Left to the host (the PORT row's "replace"): the route under `/_apps/`, its redirect and
`Location` rewrite, the content security policy (it needs the request's authority), `cache-control`,
`referrer-policy`, `x-content-type-options`.

## What stays after an erase
Nothing of the app: both kinds are written from the artifact's row and go with its erase; the handler's code is large
bytes the backend row uses and goes with it. `app.handle`'s answer is not kept by the Gate (`answer_not_kept`).

## What is NOT done, each with its reason
- The guest's run (6.1, 6.3's state, 6.6's state rows, 6.7 through a guest): G23-JOIN; `app.handle` builds
  `RunnerStart` with the real forms, stages the code, calls start, resumes each import from the pure loop, and drops
  the instance when a resume fails. Today the call names no filler and the Gate refuses it
  `gate.port_names_no_filler`: which runner and which fence serve the port is the core's and the host's, never a
  Setting of this pack; the fence is named at one marked place `NEED[G23-JOIN]` in `src/body.rs`. When J1 lands
  `app.import.call_verb` changes (marked `J1:` in `src/exchange.rs`, with G39) and the commit guard of the guest's
  state runs (marked `J1:` in `src/body.rs`).
- The key `app.backend.default` of the brief is not declared: it decides whether an artifact whose pinned tree holds
  `oneiron.backend.json` has a server side with no `app.enable`, and `artifacts` reads no pinned tree yet
  (`Pinned::Tree` answers `artifacts.form_refused`). So `app.enable` is handed the handler's path and code.
- The handler is taken from the caller's input of `app.enable`, not from `oneiron.backend.json` of the SELECTED
  pinned snapshot's tree (old `backend.rs`): the code that runs need not be the artifact's and does not follow a new
  published version. On the lead's list for `artifacts` (APP-3): read the manifest once `Pinned::Tree` is served;
  `MANIFEST_PATH` names it until then.
- `app.state.clear` is not proved through the base host: only a guest writes a key of the state (G23-JOIN).
- The brief's power `app.admin` is `app.enable`'s name: the core resolves a power only to a verb's name (the install
  refused `app.admin` with `pack.unknown_reference`).
- `app.handle`'s undo `app.state.clear` is the brief's: it takes back more than one request wrote (every key of the
  app, the keys of earlier requests too).
- A counter (G86), live reads (G117), the banked half of section 9: not built, nothing decided. The state is read
  key by key at the import and every key read or written is guarded at the commit, so a handler that reads A and
  writes B commits on no stale A (`every_key_the_guest_read_or_wrote_is_guarded_and_read_once`).

## The names others lean on
No pack leans on this one. Callers of an app: `app.handle` (`AppRequest` -> `AppResponse`). Changed in the mend run:
the verb `app.state.compare_and_set`, its form `StateSwapAsked` and the keys `app.runner`, `app.runner.fence` are
gone; the word `app.backend_on` is new. A runner pack: the
guest's input `GuestRequest`, its output `AppResponse`, its imports `app.import.*`. All in the job's NAMES.md and
`src/forms.rs`.

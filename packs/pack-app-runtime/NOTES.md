# NOTES of pack-app-runtime (first build, its mend run, and the run after the landing, Sun 6 Dec 2026)

## The three numbers
- Lines of Rust: 944 of code (`src/` without `tests.rs`), 882 of tests (the run after the landing: +170 -84 code,
  +316 net tests, of which 129 the test filler `trees`; the mend run: 858 and 486). The old code it stands for: 622
  lines (backend.rs 373, backend_runtime.rs 249); the brief expects about 1,400 with the guest running, as the old
  code held no state, no Grant for an app and no verbs.
- `test_change.py pack-app-runtime` on the builders' machine: 102.7 s cold after the merge of rebuild (21 tests);
  after this run's change 43.7 s with the build (26 tests; 27 with the last, 5.7 s warm), the base host's 13 in 21.6 s at a load of 145 (shared).
- Crate lines: 1,826 with tests (budget 40,000).

## The gate (brief section 6), sentence by sentence
"PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER": the guest is run by the base host's in-program runner (J1) with the
test's own `InProgramFence` (`Script` in `tests/app_runtime/guest.rs`: it runs the handler's code it was staged
with, command by command, each command one import, then answers what it was handed and what each import answered).

| sentence | state | test or need |
|---|---|---|
| 6.1 a pinned tree with a handler, `app.enable`, one request through `app.handle`: the guest's answer back, nothing written but the app's state | PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER | `sentence_1_a_request_is_handled_by_the_guest_of_the_pinned_handler_and_answered_and_an_import_not_named_is_refused` (a guest that asks an import the start does not name is stopped by the runner, `gate.runner_import_not_named`: the act ends `app.handler_failed`, nothing written) |
| 6.2 an import calling a verb with an empty app Grant refused; one power given: allowed, receipt names the app | NOT PASSED: G39 | the refusal half is pure (`a_verb_the_guest_asks_for_is_refused_while_the_app_holds_no_grant`); while G39 is open no nested call is made |
| 6.3 compare-and-set twice, the second `app.state_changed`; close, reopen, tick: the state as written | PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER | `sentence_3_two_writers_compare_and_set_one_lands_and_after_a_reopen_the_state_and_backend_stand_and_no_guest_outlives_it` (two requests one after the other; a write between one act's read and its commit is held by the batch's expectations, not raced here) |
| 6.3 close, reopen, tick: `app.backend` is still on | PASSED | `after_a_close_a_reopen_and_a_tick_the_stored_app_backend_row_is_still_on` and the 6.3 test above |
| 6.4 a caller from outside under the link tier is answered | NOT PASSED: G16, G8 | `artifacts` stores no link or public tier (`artifacts.tier_not_built`); no path for a caller from outside the vault is built |
| 6.4 for a private app nobody but its owner is answered | PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER | `who_may_run_a_handler_is_the_artifacts_admission_and_a_caller_it_does_not_admit_is_answered_as_one_not_shown_it` (the owner runs it; a member at a private app, a member a named tier does not name and a member of another place get one word, `app.no_such_artifact`, and no guest is started) |
| 6.4 turning the server side on widened no audience | PASSED | `turning_the_server_side_on_widened_no_audience` |
| 6.4 an artifact with no server side: `app.no_backend` | PASSED | `a_request_to_an_artifact_with_no_server_side_ends_in_no_backend` |
| 6.5 a reader with no `app.admin` gets nothing from `app.state.read` | PASSED | `a_reader_with_no_app_admin_gets_nothing_from_app_state_read` (APP-N1 stands as filed: the core's read by kind answers nobody a row of a pack's table today, so its half proves today's state) |
| 6.5 a visitor is shown only what the pointer's tier may see | NOT PASSED: G8 | |
| 6.6 erase the artifact: its `app.backend` row gone in the erase's commit | PASSED | `erase_the_artifact_its_app_backend_row_is_gone_in_the_erases_commit` (body switched off) |
| 6.6 every `app.state` row gone in the erase's commit | PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER | `sentence_6_a_state_row_a_guest_wrote_goes_with_the_artifacts_erase_with_the_body_switched_off` (stored rows scanned; no `app.` table holds the guest's value) |
| 6.7 secret leaving: the guest's request carries no credential or cookie | PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER | `sentence_7_the_headers_the_guest_is_handed_carry_no_credential_or_cookie_and_keep_a_plain_one`, and pure: `the_guest_sees_no_private_or_hop_header_and_keeps_every_plain_one` |
| 6.7 data with no copy, money leaving, the owner locked out (nested verbs under the app's Grant) | NOT PASSED: G39 | |

What a real fence still owes. These tests prove the pack's side of every exchange: the bytes staged are the
tree's, each import comes back to the act and is answered under its view, the state lands in the act's commit, no
guest outlives the act or a reopen. They do not prove a real app's runtime: a JavaScript handler run by the pinned
QuickJS component behind `sandbox-runner`'s fence (its fuel, memory and time bounds, its traps, that the guest has
no network and no clock of the host's), nor a native fence (J5). Until that pack lands, a request to an app on a
host that hands the vault no runner is refused `gate.not_available_here` and nothing is written (`after_a_close_...`).

Also proved: `app_enable_while_the_server_side_is_on_is_refused_and_app_disable_keeps_the_row_an_enable_turns_on_again`,
`an_enable_with_a_handler_of_the_callers_while_the_server_side_is_off_is_refused_and_the_trees_handler_still_runs`
(the last reading's MED-half: `app.enable` takes no handler, so none can be overwritten),
`an_enable_of_a_tree_whose_manifest_names_no_handler_is_refused_manifest_unreadable`,
`every_key_the_guest_read_or_wrote_is_looked_at_and_read_once` (pure: the set of keys the commit's guard is put on),
`a_replay_that_diverged_ends_the_act_with_the_cores_word`, and pure properties of the ported rules.

Who is answered by `app.handle`: the caller the artifact's PUBLISHED pointer admits, as `artifacts.admits` answers
it inside the act for the proved actor (the one who published, a person a named tier names, a member of the place
under the members' tier). Everyone else gets `app.no_such_artifact`, the answer of a caller not shown the artifact,
before any row of the app is read: no word tells him an app is there. An artifact with no published pointer admits
nobody, its owner included: publish it (privately) first. The role preset (MEMBER: `app.handle`) alone opens no app.

Which tree a request runs (`// CHOICE[APP-PIN]`; the brief does not say): the version the enable pinned, read with
`artifacts.tree.read` at that version, which `artifacts` serves only while a pointer that lets the caller through
pins it. A pointer moved to another version after the enable: the request is refused by `artifacts` (no pointer
pins the version) until an `app.disable` and an `app.enable` pin the new one. So a request never runs code the
person who enabled the app did not turn on. Proved: `choice_app_pin_a_request_runs_the_tree_the_enable_pinned_and_after_a_repoint_none_until_enabled_again`.

The writer of every row is the Gate's (`core.memory().writer()`). `app.handle`'s answer is not kept
(`answer_not_kept`): a repeat of an applied call is answered done with empty output; a new request is a new call.

## The old lines
| piece | mark | old file (old repository) | old lines | new |
|---|---|---|---|---|
| what reaches the handler | PORT | `crates/oneiron-server/src/api/artifacts/backend.rs` (+ `route.rs` `selector_query_pair`, `decode_component`) | 373 | `src/request.rs` 101, the checks in `src/body.rs` |
| one exchange with a guest | REWRITE | `crates/oneiron-server/src/api/artifacts/backend_runtime.rs` | 249 | `src/exchange.rs` 129, `handle` in `src/body.rs` |
| a person made for each backend | DROP | `crates/oneiron/src/artifact_hosting/backend_principal.rs` | 136 | none: an app's Grant is a row (G39); the pack asks only `artifacts.admits`, `artifacts.tree.read` and the core's read |
| the host's bounds and pairing route | DROP | `config/artifact_backend.rs`, `runtime/artifact_backend.rs`, `api/artifact_backend_pairing.rs` | 129 | none: the pack holds no bound of CPU, memory or sessions |

Rules of `backend.rs` kept: hop headers off both ways (the fixed list and every header a `connection` value
nominates, trimmed, any case); `authorization`, `cookie`, `origin`, `referer`, `forwarded`, `x-forwarded-*`,
`x-oneiron-*` never reach the guest; `host: artifact.invalid` and `connection: close`; the router's control pairs
(`channel`, `forkHash`, `blobVersion`, percent-decoded as the old `decode_component` did; a key that does not decode
is kept; the hex digit by `core_pack_api::base::hex::nibble_any_case`, the old `oneiron_hex::nibble_any_case`) and
empty parts off the app's query; `set-cookie` never crosses back; the handler is named by `oneiron.backend.json` of
the pinned tree, read strictly (a field it does not know is refused, as the old `deny_unknown_fields`; a handler
with an empty path is refused, as the old empty command was); only a reader the artifact admits is answered,
anyone else as one not shown it (old: 404). Left to the host (the PORT row's "replace"): the route under `/_apps/`, its redirect and
`Location` rewrite, the content security policy (it needs the request's authority), `cache-control`,
`referrer-policy`, `x-content-type-options`.

## What stays after an erase
Nothing of the app: both kinds are written from the artifact's row and go with its erase. No handler is stored by
this pack: its bytes are the artifact's tree's (staged in each act for the runner, never kept in a row of the app).
`app.handle`'s answer is not kept by the Gate (`answer_not_kept`).

## What is NOT done, each with its reason
- 6.2 and 6.7's nested verbs: G39 (the app's own Grant). `app.import.call_verb` is refused `app.no_app_grant`.
- 6.4's link tier and 6.5's visitor: G16, G8.
- The key `app.backend.default` of the brief is not declared (whether a tree with a manifest has a server side with
  no `app.enable`): CHOICE[APP-5] keeps every server side off until a person turns it on.
- The undo of `app.disable` is `app.enable`, which pins the version the published pointer pins at that time: when the
  pointer moved in between, the undo turns on the newer tree (said here; the lead's to rule).
- `app.handle`'s undo `app.state.clear` is the brief's: it takes back more than one request wrote (every key).
- A counter (G86), live reads (G117), the banked half of section 9: not built.

## The names others lean on
No pack leans on this one. Callers of an app: `app.handle` (`AppRequest` -> `AppResponse`). Changed in the run after
the landing: `Enable` is `{ artifact }` (no handler; the form `Handler` is gone); `BackendState` and the stored
`BackendRow` carry `version` (the pinned tree's) in place of the handler's path and code; the word
`app.manifest_unreadable` is new; a caller the artifact does not admit gets `app.no_such_artifact` (was
`app.no_backend`); `app.handle` can end `gate.runner_replay_diverged`. A runner pack: the guest's input `GuestRequest`,
its output `AppResponse`, its imports `app.import.*`. All in the job's NAMES.md and `src/forms.rs`.

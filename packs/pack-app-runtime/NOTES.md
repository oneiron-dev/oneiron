# NOTES of pack-app-runtime (first build, its mend runs, and the runs after the landing, Sun 6 Dec 2026)

## The three numbers
- Lines of Rust: 1,034 of code (`src/` without `tests.rs`), 1,328 of tests (the mend run of 0.2.0: +173 -83 code,
  +482 -80 tests; the run after the landing: 944 and 926; the first mend run: 858 and 486). The old code it stands for: 622
  lines (backend.rs 373, backend_runtime.rs 249); the brief expects about 1,400 with the guest running, as the old
  code held no state, no Grant for an app and no verbs.
- `test_change.py pack-app-runtime` on the builders' machine: 128.8 s cold after the merge of rebuild (27 tests);
  after the mend of 0.2.0, 6.8 s warm (build 3.8 s, run 2.9 s; 36 tests, the base host's 19 in 2.9 s).
- Crate lines: 2,362 with tests (budget 40,000).

## The gate (brief section 6), sentence by sentence
"PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER": the guest is run by the base host's in-program runner (J1) with the
test's own `InProgramFence` (`Script` in `tests/app_runtime/guest.rs`: it runs the handler's code it was staged
with, command by command, each command one import, then answers what it was handed and what each import answered).

| sentence | state | test or need |
|---|---|---|
| 6.1 a pinned tree with a handler, `app.enable`, one request through `app.handle`: the guest's answer back, nothing written but the app's state | PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER | `sentence_1_a_request_is_handled_by_the_guest_of_the_pinned_handler_and_answered_and_an_import_not_named_is_refused` (EVERY stored row, keys and bodies, compared around both calls: only the state row, its one `memory.lineage` row and the Gate's bookkeeping, each kind named in the test, differ; the refused call changes the bookkeeping alone. A guest that asks an import the start does not name is stopped by the host's runner, `gate.runner_import_not_named`, not by the pack's import dispatch) |
| 6.2 an import calling a verb with an empty app Grant refused; one power given: allowed, receipt names the app | NOT PASSED: G39 | the refusal half is pure (`a_verb_the_guest_asks_for_is_refused_while_the_app_holds_no_grant`); while G39 is open no nested call is made |
| 6.3 compare-and-set twice, the second `app.state_changed`; close, reopen, tick: the state as written | PASSED ON ONE MACHINE WITH THE TEST'S IN-PROGRAM INTERPRETER; two machines NOT PASSED: G86 (no single writer: two serving machines could each land the same compare-and-set; an app's state is served from one machine until then, PACK.md) | `sentence_3_two_writers_compare_and_set_one_lands_and_after_a_reopen_the_state_and_backend_stand_and_no_guest_outlives_it` (two requests one after the other; a write between one act's read and its commit is held by the batch's expectations, not raced here) |
| 6.3 close, reopen, tick: `app.backend` is still on | PASSED | `after_a_close_a_reopen_and_a_tick_the_stored_app_backend_row_is_still_on` and the 6.3 test above |
| 6.4 a caller from outside under the link tier is answered | NOT PASSED: G16, G8 | `artifacts` stores no link or public tier (`artifacts.tier_not_built`); no path for a caller from outside the vault is built |
| 6.4 for a private app nobody but its owner is answered | PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER | `who_may_run_a_handler_is_the_artifacts_admission_and_a_caller_it_does_not_admit_is_answered_as_one_not_shown_it` (the owner runs it; a member at a private app, a member a named tier does not name and a member of another place get one word, `app.no_such_artifact`, and no guest is started) |
| 6.4 turning the server side on widened no audience | PASSED | `turning_the_server_side_on_widened_no_audience` |
| 6.4 an artifact with no server side: `app.no_backend` | PASSED | `a_request_to_an_artifact_with_no_server_side_ends_in_no_backend` |
| 6.5 a reader with no `app.admin` gets nothing from `app.state.read` | PASSED | `a_reader_with_no_app_admin_gets_nothing_from_app_state_read` (a guest's state seeded first; the member gets the Gate's own `grant.missing_power`, which carries nothing of it; the Owner reads the seeded key. APP-N1 stands as filed: the core's read by kind answers nobody a row of a pack's table today, so its half proves today's state) |
| 6.5 a visitor is shown only what the pointer's tier may see | NOT PASSED: G8 | |
| 6.6 erase the artifact: its `app.backend` row gone in the erase's commit | PASSED | `erase_the_artifact_its_app_backend_row_is_gone_in_the_erases_commit` (body switched off; the store looked at right after the tick whose receipts hold the erase applied, before any later tick and any reopen: no app row, no row of ANY table holding the tree's words, no large bytes holding them, scanned first) |
| 6.6 every `app.state` row gone in the erase's commit | PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER | `sentence_6_a_state_row_a_guest_wrote_goes_with_the_artifacts_erase_with_the_body_switched_off` (the same look at the erase's own commit: every table, the guest's value and the handler's code; large bytes before any reopen). The state key's NAME stays in the Gate's receipt lines and Memory's erase mark: NOT PASSED for that word, APP-N2 |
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
before any row of the app is read: no word tells the caller an app is there. An artifact with no published pointer admits
nobody, its owner included: publish it (privately) first. The role preset (MEMBER: `app.handle`) alone opens no app.

Which tree a request runs (`// CHOICE[APP-PIN]`; the brief does not say): the tree the enable pinned, by content.
The pin is the tree's version, the content hash of its manifest and the content hash of the handler the manifest
names, all read at the artifact's PUBLISHED pointer. A request reads both entries at the PUBLISHED pointer only
(never at a version, which `artifacts` would also serve through the preview pointer) and runs only while all three
match; else `app.pin_not_published`, nothing staged and no guest, until an `app.disable` and an `app.enable` pin the
tree published then. So a request never runs code the person who enabled the app did not turn on, and never code a
preview pointer still pins. Proved: `choice_app_pin_a_request_runs_the_tree_the_enable_pinned_and_after_a_repoint_none_until_enabled_again`
(preview at version 1, published moved to version 2: no guest, `app.pin_not_published`).

## A backend row of the landed form
The landed version was 0.1.0; this declaration is 0.2.0 (the minor number: `app.enable` lost its handler, and
`app.handle`, `app.enable` and `app.disable` their undos). A stored `app.backend` row of the landed form (the
handler's path, the hash and size of the caller's code, no `version`) does not read in this version's form, and
READS AS OFF: it never runs, it is not migrated to on, a request gets `app.no_backend` and starts no guest, a disable
writes nothing and answers `changed: false`, and an `app.enable` writes this version's form from the tree's manifest.
Proved in a fresh vault of 0.2.0 that holds a row of the landed form, written as the landed body wrote it:
`the_version_rose_and_a_stored_backend_row_of_the_landed_form_reads_as_off_a_request_gets_no_backend_and_an_enable_writes_the_new_form`.
The install over the landed version is NOT PASSED with CODEH-N4 (no verb and no step of the Gate accepts a pack's
upgrade yet): `codeh_n4_the_install_over_the_landed_version_brings_nothing_of_the_new_one_into_force` pins today's
answer (the landed pin stays in force) and turns when the core gives an upgrade.

## The clear on two machines, and what a cleared key leaves behind
`app.state.clear` is a body's plain Delete of each key; since the delete that travels (landing 127) it reaches every
machine: `app_state_clear_on_one_machine_is_gone_on_both_after_the_exchange_none_comes_back_and_the_same_key_written_again_stands_on_both`
(cleared on one, exchanged: gone on both, no exchange brings it back, its value in no row of either machine; the same
key written again later stands on both). What it leaves behind (`c-deletetravels-3`), in every stored row of both
machines: Memory's own move takes the row's lineage (no `memory.lineage` row and no app row holds the key); the
key's NAME, which the guest chose, stays in the core's records: the Gate's receipt lines and measurement, and
Replica's delete mark. After the artifact's erase it still stands in the receipt line and the delete mark (the erase
reaches no row deleted before it): need APP-N2. Marker:
`marker_c_deletetravels_3_a_cleared_keys_name_stays_in_the_gates_receipt_lines_and_replicas_delete_mark_and_no_lineage_row`.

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
No row of the app's: both kinds are written from the artifact's row and go with its erase, looked at in the erase's
own commit. No handler is stored by this pack: its bytes are the artifact's tree's (staged in each act for the
runner, never kept in a row of the app). `app.handle`'s answer is not kept by the Gate (`answer_not_kept`). What
stays: the NAME of every state key the guest wrote (its row key) in the Gate's receipt lines and Memory's erase
mark, and of a key cleared before the erase also in Replica's delete mark (APP-N2, a need of the core; both tests
pin what stays). A pack-side way round (keying the rows by a hash of the name) is not built: a hash of a short name
is guessed back, and the need is the core's.

## What is NOT done, each with its reason
- 6.2 and 6.7's nested verbs: G39 (the app's own Grant). `app.import.call_verb` is refused `app.no_app_grant`.
- 6.4's link tier and 6.5's visitor: G16, G8.
- The brief's NORMAL key `app.backend.default` is not declared (the guide: a key is offered only where code reads
  it; nothing turns a server side on by default today, CHOICE[APP-5]). The verb that would read it: `app.handle`, for
  an artifact whose tree has a manifest and no `app.backend` row.
- `app.enable` and `app.handle` take their place from the call (`PlaceFrom::Call`), where the brief says the input's
  place: the Gate refuses an explicit place frame for them today (the reading, `core-pack-api` `declaration.rs`, the
  place of a verb); kept, and one line for the lead.
- No write verb declares an undo it cannot keep (the lead's ruling, the guide's part 3 over the brief): `app.handle`
  declares none (`app.state.clear` would take state other requests wrote and bring no overwritten value back);
  `app.enable` and `app.disable` declare none (an enable over an off row pins the tree published now, not the pin the
  row held; a disable's reverse would pin again the same way). `app.state.clear` says it is one-way.
- The read powers the pack must hold for `app.handle` and `app.enable` (`artifacts.admits`, `artifacts.tree.read`,
  `memory.read`): a failure of any is one answer to the caller (`app.no_such_artifact`), PACK.md names them. A door
  with a narrowed Grant is NOT DONE in this run.
- A marker of G86 on two serving machines is NOT DONE: the second machine calls as a machine, which no tier of a
  private artifact admits; it needs a members' tier and Grants of the machine.
- A counter (G86), live reads (G117), the banked half of section 9: not built.

## The names others lean on
Changed in the mend of 0.2.0 (NAMES.md of the job): the version is 0.2.0; `BackendState` gained `changed`;
the stored `BackendRow` holds `version`, `manifest` and `handler` (content hashes); the word `app.pin_not_published`
is new; `app.handle`, `app.enable` and `app.disable` declare `Undo::Unstated`; `app.handle` refuses a path that is not
app-relative or a header that does not read as one with `app.input_unreadable`.
No pack leans on this one. Callers of an app: `app.handle` (`AppRequest` -> `AppResponse`). Changed in the run after
the landing: `Enable` is `{ artifact }` (no handler; the form `Handler` is gone); `BackendState` and the stored
`BackendRow` carry `version` (the pinned tree's) in place of the handler's path and code; the word
`app.manifest_unreadable` is new; a caller the artifact does not admit gets `app.no_such_artifact` (was
`app.no_backend`); `app.handle` can end `gate.runner_replay_diverged`. A runner pack: the guest's input `GuestRequest`,
its output `AppResponse`, its imports `app.import.*`. All in the job's NAMES.md and `src/forms.rs`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: An app request runs only the handler tree app.enable pinned; after a repoint it runs nothing until app.enable again. Guard: `tests/app_runtime/main.rs::guest::a_request_after_a_repoint_runs_no_handler_until_enabled_again`. Break: in `src/body.rs`, `handle`, `if (published.version, &published.manifest, &published.handler) != (pin.version, &pin.manifest, &pin.handler) {` becomes `if false && (published.version, &published.manifest, &published.handler) != (pin.version, &pin.manifest, &pin.handler) {`.

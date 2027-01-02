# pack-hubs: notes of the first build and of its two mends

After the second mend: `cargo check -p pack-hubs` after a one-line edit 0.48 s (with the workspace 0.64 s);
`cargo test -p pack-hubs`, build and run after such an edit, 4.60 s (63 unit tests, 31 doors through the base
host; the run alone 2.0 s; measured one commit before the last mend, which added one unit test: 64). Lines of
Rust: 5,912 (code 3,510, tests 2,402). One run of `tools/crate_seconds.sh pack-hubs` on the builders'
machine while other builds ran (load 8). The second mend added 17 lines of code and 24 of tests; the old
lines its two mends stand for: `skill_hub/package_work.rs` (33) and the two endpoint rules of
`skill_hub/git_fetch.rs` (lines 302 to 345).
Files opened outside the crate in the second mend: about 40. The numbers of the runs before it:


`cargo check -p pack-hubs` after a one-line edit: 0.38 to 0.45 s (five runs, each the median of three; with the
workspace 0.48 to 0.57 s). `cargo test -p pack-hubs`, build and run after such an edit: 3.0 to 3.5 s; the run
alone 2.0 to 2.7 s (62 unit tests, 31 doors through the base host). Lines of Rust: 5,871, of which code 3,493 and
tests 2,378. Measured on the builders' machine with `tools/crate_seconds.sh pack-hubs`, five times, while other builds
ran (its load went from 58 down to 5). The first build stood at 5,042 lines (code 3,295, tests 1,747; 57 unit
tests, 19 doors). Files opened outside the crate in the first build: about 90; in the first mend about 45 more
(the reading, the rules, the brief, the guide, two pages of the core's news, the contract's declaration, outside
calls and hex, the Gate's call and the catalogue's checks, the test set-up's vault, people, second machine and
large bytes, the taker pack's forms and declaration, nine files of the old repository).

## The second mend (after a second reading of the first mend: 11 lines not mended, 4 half, one new)

Two lines were mended; the others are stopped by the core, by the port's forms, by a ruling or by the run's
minutes, each named here.
- THE COUNT OF FILES (old `skill_hub/package_work.rs`, `skill_hub/skill_archive.rs`, the fix 10100: "No source-file
  count refuses a package"; the old test `hub_package_rejects_file_count_above_limit` keeps a package of 4097
  files). The default of `hubs.package.max_files` was 4096 and refused that package; the key is not set now, nor is
  any other size of a package. Test (red before: 4097 files refused):
  `a_package_one_file_past_the_old_cap_of_4096_files_is_kept_under_the_default_bounds`.
- A PATH ON THE HOST IS KEPT IN ITS PLAIN FORM (old `skill_hub/git_fetch.rs`, `normalize_endpoint` and
  `normalize_local_endpoint`: both keep `std::fs::canonicalize` of the path). A pack opens no file, so the
  endpoint of a git hub or of a local folder with a `.` or `..` part is refused and none is kept as typed; a
  link in the path stays the host's bounded reader's to resolve. Test (red before: `/srv/../etc/shelf` was kept):
  `an_absolute_path_with_a_dot_or_dot_dot_part_is_refused_for_a_git_hub_and_for_a_local_folder`.
- THE JOB AND A HELD REF: NOT MENDED, need HUB-N3. The line is true and was run red through the base host: with
  two followed refs and the second ref's transport held for an ask, the first ref's hub is asked once at the
  firing and once more after the Owner's yes (3 requests seen where 2 are right), and while the act waits the
  first ref's proposal is in no row. Three ways were built and each stops at a rule of the core: an answer that
  waits applies nothing of its batch; a look as a call of `hubs.update.check` from the job is held for an ask of
  its own each time (an inner verb is not the pack's own work; a fill is); a look as a job armed for each ref's
  row is refused with `gate.arm_refused`, because the cadence's job fires at the vault's level and a ref's row
  stands at a place below. The job is unchanged. The build of the third way and its test wait with the lead.
- WHAT AN UPDATE NEEDS (old `skill_hub/doors/sync_query.rs`: `widens` is "the package's surface is not the same
  as or narrower than the admitted one"): NOT MENDED. The surface of a package is read by its taker, and
  `hubs.taker` has one operation, `take`. Until the port has an operation that answers "wider, or not" for
  fetched bytes without taking them, every newer hash counts as needing more and is proposed; so `take_updates`
  has nothing to switch yet (on or off: a proposal and no take). A new operation is a change of the port's forms.
- WHAT THE HUB SAYS A PACKAGE IS (old `skill_hub/http_fetch.rs`, `fetch_package`: "package identity or index
  metadata drift"): the comparison needs the package's own record, which the taker reads. This pack hands
  `Fetched::expected` to the taker, and the form's text says the taker refuses a mismatch. The taker of the
  tests (`agent-definitions`) does not read `expected` yet: its own mend.
- AN ORIGIN AND A SIGNAL ARE STILL PLAIN TABLES: NOT MENDED, open for a ruling. Written from the hub's row they
  would go with the hub's erase; sentence 7 of the gate says what was taken stays in use WITH its origin row
  after that erase. Today the Owner's erase of an origin's or a signal's own row reaches it (the door
  `an_origin_and_a_signal_the_owner_erased_are_written_again_at_new_keys`); the hub's erase does not.
- A LINK INSIDE A PACKAGE: the old second check is the git fetcher's ("Git symlinks, submodules and non-file
  entries refused"); it comes with the git transport, which waits for the core. A transport's answer is a list
  of files (a path and bytes): it cannot name a link. The archive reader's link rule is the ported one.
- THE ADVISORY BEFORE A TAKE (old `skill_hub/doors.rs`, `import_skill_from_adapter`: the dependency list and the
  advisory query by the hub's kind, before the write; a local hub's packages get the static pass alone): NOT
  MENDED in this run, for its minutes. The lookup is a guarded effect with the loss "a secret leaving": to
  carry the old rule `hubs.take` and `hubs.update.settle` declare both, every take becomes an act the Gate may
  hold, no role gives its power any more, and each door that takes (about twenty) changes with it.
- A RETIRED HOLDER (old `skill_hub/source_custody.rs`: "source custody has been retired"): whether a taker's
  version was retired is the taker's to know; this pack keeps the holder link and cannot see its end (G85).
- THE STAND-IN MARKETPLACE: NOT MENDED. The old code did speak to a marketplace over HTTP, and that client is
  not carried by this pack (the brief's DROP: a marketplace fills `hubs.transport` from a pack of its own). Its
  routes, for the run that reshapes the stand-in: `GET /api/v1/search` with `q` (and `limit`), answered 2xx with
  JSON `{"results": [...]}`; `GET /api/v1/download` with `slug` and `version` or `tag`, answered 2xx with a zip
  of the package (or a JSON handoff); every other status is the provider's error, with its `Retry-After`. The
  stand-in of the tests still answers on routes of its own making and stands for no provider.
- THE FIRST HUB (sentence 8): NOT STARTED, as before: it is a git hub pinned to one commit, and the git
  transport waits for the core.

## The first mend (after a second reader's static reading of the first build: 11 heavy, 25 middle, 12 light lines)

Each mend has a test that was red before it, named here; the hand-in of the run lists all 48 lines one by one.
- WHAT LEAVES IS DECLARED AS LEAVING. `hubs.discover` stays a read and sifts a hub's listing HERE by its words: no
  word a person typed leaves. The new verb `hubs.search` sends the words to the pack the hub's row names: a write
  under the guarded effect `hubs.search_request`, with the loss "a secret leaving" and an answer that is not kept.
  `hubs.scan` names the same loss. Tests: `a_listing_sifted_by_words_asks_the_hub_what_it_lists_and_sends_none_of_the_words`,
  `the_words_of_a_search_reach_the_hub_only_after_the_gates_judgement_of_the_declared_effect`.
- A FETCHED PACKAGE STAYS ON ITS MACHINE (`stays_on_one_machine`):
  `a_fetched_package_stays_on_the_machine_that_fetched_it_and_neither_its_row_nor_its_bytes_reach_a_second_machine`.
- A SETTLEMENT NAMES WHAT IT SETTLES: `hubs.update.settle` carries the version of the proposal's row and of the
  followed ref's row, as `hubs.updates` shows them (`UpdateSeen`); both are checked, and the hash in use today,
  before the taker is called; the refusal is `hubs.update_changed`. Test:
  `a_settlement_of_a_proposal_that_was_replaced_or_whose_refs_pin_changed_is_refused_and_nothing_is_taken`.
- A TAKE BELONGS TO ITS SOURCE. A package's row is keyed under its hub, by the ref and the hash; the bytes are
  shared by their hash in the Store. `hubs.take`, `hubs.drop` and `hubs.scan` name the package by hub, ref and hash
  (`PackageOfRef`). A take writes a durable holder link (the taker, its version) on its origin row; a drop deletes
  only its own source's origin, and only one with no holder. Tests:
  `two_refs_with_the_same_bytes_and_different_takers_are_each_taken_by_their_own_taker`,
  `a_fetch_at_a_second_place_of_bytes_already_held_keeps_its_own_package_and_tells_nothing_of_the_first`,
  `after_a_take_from_one_hub_and_its_removal_a_drop_of_the_same_bytes_from_another_leaves_the_first_origin`.
- A GIT ENDPOINT CARRIES NO LOGIN (the old git fetcher's `normalize_endpoint`, the old local folder rule):
  `a_git_endpoint_that_carries_a_login_is_refused_before_a_row_is_written_and_none_is_stored_or_shown`.
- THE ROWS A HELD CALL NAMES (`ActInput::binds`): a fetch and a look name `hub_key` and `ref_key`; a take and a scan
  name `package_key`; a search names `hub_key`. Test:
  `a_held_fetch_names_the_hubs_row_and_the_refs_row_and_a_pin_moved_before_the_yes_sends_nothing`.
- ALSO: no undo is named that does not undo (`hubs.fetch`, `hubs.drop`, `hubs.update.settle`: not stated); a Member
  holds the brief's three reads; a set `hubs.package.max_bytes` holds the raw bytes of a package for every transport;
  a ref of a local folder hub follows a pinned commit only; a paged advisory result is a failed lookup, and so is
  a lookup the Gate refuses after its first request left; a hub's removal and its erase take the packages fetched
  from it and never taken; the default cadence fires at no tick.

## The gate, sentence by sentence (the brief, section 6)

| # | Sentence | Result | Test, or the need |
| --- | --- | --- | --- |
| 1 | a hub over HTTP, a ref with a pin; `hubs.fetch` through the broker keeps one package and one origin row; the request's host is the endpoint of the hub's row | NOT PASSED for the pack's own index over HTTP: G19 | Built, and refused by the Gate today: `a_hub_over_http_with_no_filler_is_refused_by_the_gate_for_its_undeclared_host_and_nothing_leaves` (`gate.read_outside_not_a_read`). Its flow is proved against a stand-in of the core's calls (seven unit tests, `tests::index_over_http`): every request names the host of the hub's row. The same sentence PASSES through a filled transport: `a_fetch_of_a_pinned_ref_keeps_one_package_and_one_origin_row_and_asks_the_host_of_the_hubs_row` |
| 2 | bytes whose hash is not the pin are dropped with `hubs.pin_mismatch` before anything reads them; no package row | PASSED (through a filled transport) | `bytes_whose_hash_is_not_the_pin_are_dropped_with_pin_mismatch_and_no_package_row_is_written`: the CALLS are asserted (a recording taker's entry was not called, no lookup left for the advisory stand-in, no signal, no row, no large bytes), and the same vault then shows a scan's lookup and a take's call where they happen. The native archive path (unpack before the pin) waits for G19 with sentence 1 |
| 3 | `hubs.take` of a clean text skill hands it to the filler of `hubs.taker` as the caller; in use in `skills` after the fit step; its origin names hub and ref; nothing the hub says changes that state | NOT PASSED for a skill: waits for the pack `skills` (it declares no entry for `hubs.taker` yet) | PASSED for an agent definition against the REAL `agent-definitions` pack: `a_take_hands_the_package_to_the_filler_of_the_taker_and_its_origin_names_hub_and_ref` (a verified hub's definition lands off, by the taker's rule) and `a_take_by_an_admin_lands_in_the_takers_rows_as_that_caller_at_the_place_of_the_call` ("as the caller": the taker's row names the Admin who took, at the place of the call) |
| 4 | the same bytes through a second hub: no second package, one more origin row | PASSED, read as the first mend's piece D rules it: the package is its bytes, kept ONCE by their hash in the Store; each source (hub and ref) has its own row of them, with its own kind and taker | `the_same_bytes_fetched_through_a_second_hub_make_no_second_package_and_one_more_origin_row` (two rows, two origins, ONE set of large bytes) |
| 5 | with `hubs.update.every` set, after a close and a reopen one tick writes one proposed `hubs.update` and a second tick none; an update that needs more changes nothing until its ask is answered | PASSED as worded: the version in use is switched ON in the taker's rows, the ref opted in (`take_updates`), the newer definition is wider (its bound names a verb); each tick is checked for its one request and the exact rows on both sides; the approval names the proposal shown. Beyond the sentence: EVERY update is proposed, a narrower one too (see "Not done", the taker's needs) | `with_the_cadence_set_one_tick_after_a_reopen_writes_one_proposed_update_and_a_second_tick_writes_none` |
| 6 | a person with no Grant reads no hub, origin or signal; a Member reads them and is refused at `hubs.put` | PASSED | `a_person_with_no_grant_reads_no_hub_origin_or_signal_and_a_member_reads_them_and_is_refused_at_put`: two signals seeded through `hubs.scan`; the stranger, the Member and a Member of another place are each checked for exactly what they are shown of hubs, origins and signals |
| 7 | `hubs.remove` and then an erase of the hub's row reach its refs and their update rows; what was taken stays in use with its origin row | PASSED | `a_remove_and_then_an_erase_of_the_hubs_row_reach_its_refs_and_their_update_rows_and_what_was_taken_stays`: the SAME active version (on) and the exact origin row are read before, after the remove and after the erase |
| 8 | the Owner deletes the first hub; after a reopen it is not back; `hubs.restore_defaults` brings back what is missing and leaves a fork | NOT PASSED: NOT STARTED | The first hub is a hub over git (the brief's NEW need: a git read with no process), and its address is not in this repository (line L1 for the lead). The pure rules are ported (`first_hub`) |
| 9 | the request `hubs.scan` makes holds names and versions of dependencies and no row of the vault; with the route of the caller's place closed the Gate refuses it before the broker makes it | First half PASSED; second half NOT PASSED: G35 (a route of the caller's place is not judged before a request leaves) | `the_request_a_scan_makes_holds_names_and_versions_of_dependencies_and_no_row_of_the_vault`. What the Gate does stand before today: `a_held_scan_names_the_packages_row_and_leaves_once_under_the_yes_and_not_at_all_once_the_package_is_gone` |

The four every pack owes: `installed_and_used_with_no_step_by_hand`;
`after_a_close_a_reopen_and_a_tick_the_same_hub_ref_and_package_stand_once`; the second reader is sentence 6's test;
`an_erase_of_a_hub_reaches_its_name_its_endpoint_its_ref_and_its_update_row_with_the_body_switched_off`.
A key an erase closed: `an_origin_and_a_signal_the_owner_erased_are_written_again_at_new_keys`,
`a_proposal_the_owner_erased_is_proposed_again_at_a_new_key_by_the_next_look`.
Beside the gate: `bytes_saved_by_hand_are_scanned_through_the_scanners_port_by_another_pack` (the port `hubs.scanner`
from another pack's seat), `a_discover_lists_what_the_hub_holds_through_its_transport_and_keeps_no_row`,
`with_the_scan_before_a_take_switched_off_a_take_writes_no_signal`.

## The table of old lines (old paths are in the old repository, under `crates/oneiron/src/skill_hub/` unless said)

| Piece | Mark | Old lines | New code | State |
| --- | --- | --- | --- | --- |
| the adapter's shape and the index over HTTP (`adapter.rs`, `http_fetch.rs`) | PORT | 596 | 455 (`hub_index.rs`, `body/http_index.rs`; about 40 of them the endpoint rules of the git fetcher and the local folder) | DONE as code; sentence 1 waits for G19 |
| pins and the policy of each ref (`ref_sync.rs`) | PORT | 317 | 177 (`ref_policy.rs`) and `ref_set` | DONE; a mirror of the hub has no ref row and is not fetched yet |
| origin rows and source custody (`index.rs`, `source_carrier.rs`, `source_custody.rs`) | PORT | 951 | 200 (`body/package.rs`) | DONE: the keys carry the rule (a package under its hub, by ref and hash; an origin by hash, hub and ref); a take leaves its holder on the origin row; custody of the bytes is the core's large bytes; deleting with the last holder is G85 |
| signals by hash (`verdict.rs`, `../skill_scan.rs`, `osv.rs`) | PORT | 1,516 | 629 (`signal.rs`, `static_scan.rs`, `advisory.rs`, `body/scan.rs`) | PART: the credential check waits for HUB-N1 |
| the package: an archive under its bounds (`skill_archive.rs`, `package_codec.rs`, `package_work.rs`) | PORT | 667 | 369 (`skill_archive.rs`, `package_tree.rs`) | DONE; the tree hash is the old one, pinned by the old kept vectors |
| the proposal of an update and its answer (`doors/update_settlement.rs`, `doors/sync_query.rs`) | PORT | 510 | 272 (`update_proposal.rs`, `body/update.rs`) | PART: the settlement names its proposal and its ref (the old door's three refusals); the job proposes and takes nothing by itself |
| the first hub and the restore of defaults (`default_hub.rs`, `archive.rs`, the store's seed) | PORT | 879 | 60 (`first_hub.rs`, pure rules) | NOT STARTED (sentence 8) |
| the declaration and the rows (`tables.rs`, `mod.rs`, `import_rows.rs`, the verb wire) | REWRITE | 1,139 | 805 (`lib.rs`, `declaration.rs`, `forms.rs`) | DONE for what is built |
| the verbs (`doors.rs`, `hub_owner.rs`) | REWRITE | 1,104 | 526 (`body/mod.rs`, `body/hub_rows.rs`, `body/take.rs`) | DONE but `hubs.restore_defaults` |
| the git transport and the local folder (`git_fetch.rs`, `git_process.rs`, `local_dir.rs`) | REWRITE | 590 | 0 (their endpoint rules are ported, in `hub_index.rs`) | NOT STARTED: the brief's NEW need; such a hub is refused `hubs.transport_not_built` |
| its sentences in a real vault | REWRITE | 0 | 1,331 lines of tests under `tests/hubs/` | 31 doors |
| Sum | | 8,269 | 3,493 | |

Rules of the old files that this build does NOT keep, each with its reason (the second reader's first question):
- `skill_scan.rs`, the credential check of the static pass: the detector is the core's own write-time scan and no
  call of the contract hands it to a body (HUB-N1; the skills pack asks the same as SKILL-N4). The pass runs with
  no detector and says so in its signal: completeness `Partial`, never `Complete`.
- `skill_scan.rs`, the declared surface (`env` is medium, another surface low): reading a skill's record is its
  taker's; the pass is handed an empty surface.
- `http_fetch.rs`, "package identity or index metadata drift": the rule compares the index with the package's own
  record, which only the taker reads. It is HANDED ON, not dropped: what the index says (`ExpectedPackage`: name,
  description, the version when named) is kept with the package and handed to the taker as `Fetched::expected`;
  the rule itself is `hub_index::check_identity`, which no taker calls yet (`agent-definitions` reads no record
  with a name of its own to compare; `skills` has no entry yet). And `discover` of a discovery index fetched
  every listed skill to learn its version and hash: `hubs.discover` lists such an index by name alone.
- `doors/sync_query.rs`, "same or narrower goes by the ref's policy": see "Not done", the taker's needs.
- `doors/update_settlement.rs`, the package fetched again at the answer must be the one proposed
  (`check_refetched_package` is ported and NOT called): the proposal's package is kept by its hash at the look, and
  the take reads that key, so the bytes taken are the bytes proposed.
- The time limits of a fetch and of a lookup (the broker's), the step of 1,000 files under a deadline (a count the
  Owner may set instead: `hubs.package.max_files`), the switch `RESCAN_RECORD_CHANGES` (its on behaviour is the code).

## What stays after an erase, and why

- An erase of a hub's row takes the hub (an Entity of Memory's: its name, its endpoint), its followed refs, their
  update rows and the packages fetched from it and never taken, with their large bytes (all keyed under the hub's
  stored id), with the body switched off.
- IT DOES NOT TAKE the origin rows and the signal rows of what came through that hub: the gate's seventh sentence
  keeps "what was taken ... with its origin row". An origin row holds a content hash, the hub's id, the ref's
  text, its pin, the revision and, once taken, its holder (the taker's pack and version id). So the ref's text
  outlives its hub in the origin rows, also of a hash that was fetched and never taken, until `hubs.drop` or an
  erase of that row. Deleting an origin and its signals with their LAST holder is the core's (need G85): this pack
  cannot see whether a taker's version still lives.
- A signal row holds a scanner's name, enums, times and advisory ids; no word of a package.
- A KEY AN ERASE CLOSED STAYS SHUT. An origin, a signal and a proposed update are written at a key of their own
  act, under a prefix they are read by: after an erase the same bytes fetched again, a scanner asked again and the
  job's next look write at a new key and nothing is refused. A hub's id is made from the act that put it, so no
  hub is written at an erased key. Fixed keys that stay: a package (its hub, its ref and its hash: the same bytes
  are fetched again from that ref only under a hub put anew) and a followed ref (the hub's id and the ref's text).
  Both are the thing an Owner erased, not rows made from it.
- No verb's kept answer holds content: writes answer ids, hashes, counts and states. `hubs.discover` is a read;
  `hubs.search` is a write whose listing is not kept (`answer_not_kept`).

## Not done, each with its reason

- The first hub and `hubs.restore_defaults` (sentence 8): above.
- The git transport and the local folder: the brief's NEW need.
- The taker's needs: what a package needs (its capability surface) is read by its taker, and `hubs.taker` has no
  operation that tells it. So `plan_update` is called with "needs more" for every update: each is proposed, none
  is taken by the job, and `take_updates` of a ref's row is kept and read by nothing yet (line L2 for the lead).
- A take of a pack through the catalogue's install (G70), and a take of a skill (waits for `skills`).
- The scan before a take (`hubs.scan.on_take`) is the static pass alone. The advisory lookup is `hubs.scan`'s: it
  is a guarded effect, and the brief gives `hubs.take` no loss of its own. A take hands on the advisories that
  stand for the hash from an earlier `hubs.scan`.
- A lock file of a package that does not read refuses `hubs.scan` whole (`hubs.package_invalid`), as the old
  inventory refused the install; the take's own static pass still runs.
- A mirror of the hub (`MirrorOfHub`): the old rule gives it no ref row; `hubs.fetch` reads a ref's row.
- A hub's row is not changed in place: `hubs.put` makes a new hub; change is `hubs.remove` and `hubs.put`.
- The maker of a package ("published by this maker") is in no origin row: no transport tells it yet.
- `hubs.update.every` not set arms nothing only with G193: a period of a hundred years, first due at the end of
  the year 9999, stands in, so the default fires at no tick; an Owner's value takes its place.
- `hubs.list` scans Memory's entity table for the pack's kind: a cost for the tuning after the move.
- The second reading's lines that are NOT mended, each with its reason: the first hub (its lines on a seed and a
  restore: sentence 8, not started); the taker's needs (below: no operation tells them); the credential check and
  the declared surface of the static pass (HUB-N1); the per-request byte limit handed to the host (the contract's
  request has no such field: the answer is checked after the broker read it under its own ceiling); the identity
  comparison (the taker's); an advisory lookup before a take (the brief gives a take no loss of its own);
  origins and signals as records of Memory's with a maker (a larger change; G85); late and superseded scans kept
  as closed evidence; a signal stamped too far in the future (clamped, as the old code did; the brief says not
  kept). The count of files (the second mend): the old reader refuses no package for its count (its fix 10100;
  its test keeps the package one file past the earlier cap of 4096), so `hubs.package.max_files` is not set, nor are
  `hubs.package.max_bytes`, `.file_max_bytes`, `.expanded_max_bytes`, `hubs.index.max_bytes` and
  `hubs.scan.advisory_answer_max_bytes`; a number the Owner sets refuses. OPEN FOR A RULING: the old reader
  read a link inside the folder as a copy; the brief says "no symlink". This build keeps the old code's link rule.
- A take at a place NARROWER than the package's (a project, for a package kept at its world) answers
  `hubs.no_such_package`: a row at a wider place is not in a call's reach (the stop SKILL-L5).
- NOT PROVED through a hold: the take's fill is bound to the package's row (`BoundEnvelope::of_row`) and every
  take of the tests names that row, but no take was held in any door. The rule of a held call's named rows is
  proved on `hubs.scan`, `hubs.search` and `hubs.fetch`. The advisory lookup itself carries no envelope: it is a
  read outside, and the scan that makes it names the package's row.
- Role presets: a Member holds `hubs.list`, `hubs.origin`, `hubs.signals`; an Admin the rest, but `hubs.scan` and
  `hubs.search`: each reaches a guarded effect, so a Grant of the Owner's names the verb, and the act is held.

## Stand-ins of the tests

- The advisory service: `POST /v1/querybatch`, answering as the service's batch query documents it (one result per
  query, in order; a result with `vulns`, each an `id` and a `modified` time, or an empty object). Request and
  answer shapes are the ported ones of the old `osv.rs`.
- The marketplace (`tests/hubs/market.rs`) is a made-up pack that FILLS `hubs.transport`, with its own declared
  hosts and a made-up JSON: it stands for no real provider, and proves the port, not a provider's shape.
- The recording taker (`tests/hubs/keeper.rs`) is a made-up pack that FILLS `hubs.taker` and keeps every request
  its entry was handed, outside the vault: what lets a test say that a taker was NOT called.
- No request leaves the machine: every host is led to a service on loopback.

## The old files with no place (the brief, section 9); none is ported here

- `claim_refinement.rs` (608): an edit of a CLAIM on a session branch becomes a live claim only with the
  usefulness yes and the held-out win. Neither a hub's nor a package's rule: it goes to the pack that proposes
  claim edits from a session (the brief's reading: `memory-consolidation`), stated through Memory's claim moves.
- `refinement_admission.rs` (305): the proof that binds a usefulness yes and a held-out win to promoted bytes, for
  claims and for skills. Its claim half goes with `claim_refinement.rs`; its skill half with `skills`, which took
  the shared gate and the decisions it leans on.
- `refinement_custody.rs` (323): where inert rulings are kept (content in scanned rows, indexes of ids, the erase
  of that custody). The mechanism is the core's (Memory's rows, large bytes, `erased_with`); the rows are the
  owner's of `claim_refinement.rs`.

## The names other packs lean on

Three ports, each with its operations and forms, in `src/forms.rs` (postcard, fields in order) and by name in
`src/lib.rs`:
- `hubs.taker` / `hubs.taker.take` (Inside): `Fetched { kind, bytes, files, content_hash, hub_ref, trust, scan,
  advisory_ids, expected }` -> `Taken { version, state }`. The followed ref's row names the taker's pack. Called as the
  caller of `hubs.take`, at the place of that call, bound to the package's row.
- `hubs.scanner` / `hubs.scanner.scan` (Inside; first filler: this pack, entry `hubs.static_scan`):
  `ScanRequest { kind, files }` -> `Signal { provider, scanned_at, verdict, risk, completeness, governance,
  advisory_ids }`. It names no hub and no hash: a save by hand is scanned the same way.
- `hubs.transport` / `hubs.transport.fetch` and `.list` (Inside; a hub's row names the filler):
  `FetchRequest { hub, ref_string, pin }` -> `FetchedPackage { files, revision, expected }`; `ListRequest { hub, query }` ->
  `Listing { entries }`. `query` is `None` from `hubs.discover` (the listing is sifted in this pack) and the
  caller's words from `hubs.search` alone. The forms of the three ports did not change in the first mend.
- Read verbs for other packs: `hubs.origin` (`PackageArgs { content_hash }` -> `Vec<OriginRow>`, unchanged),
  `hubs.signals`, `hubs.list`, `hubs.updates` (`Vec<UpdateSeen>` since the first mend).
- Changed by the first mend: `hubs.take`, `hubs.drop` and `hubs.scan` take `PackageOfRef { hub, ref_string,
  content_hash }`; `hubs.update.settle` takes `UpdateSettle { hub, ref_string, take, proposal, ref_version }`;
  the new verb `hubs.search` (`Discover` -> `Listing`); the new refusal `hubs.update_changed`.
- A call that may be held names its rows in its frame (`ActInput::binds`): `pack_hubs::hub_key(<hub>)` (Memory's
  entity table), `pack_hubs::ref_key(<hub>, <ref>)` (table `hubs.ref`), `pack_hubs::package_key(<hash>, <hub>, <ref>)`
  (table `hubs.package`, key `<the hub's stored id>/package/<the ref's fingerprint>/<the 64 hex bytes>`).
- The content hash of a package is the old tree hash: `package_tree::tree_hash`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: Bytes fetched for a commit-pinned ref are kept only when the hub revision they came from is that pinned commit. Guard: `tests/hubs/main.rs::sentences::bytes_fetched_for_a_commit_pinned_ref_are_dropped_when_the_hub_revision_is_not_that_commit`. Break: in `src/body/package.rs`, `check_pin`, `HubPin::Commit(pinned) if pinned != revision => Err(mismatch("commit")),` becomes `HubPin::Commit(pinned) if pinned != revision && pinned == revision => Err(mismatch("commit")),`.

## Bundles and linked repositories (0.7.0)

- A bundle is a flat list of packs. Who holds a pack is one row per owner in `hubs.bundle_owner` (a bundle or a direct
  pin; the vault's own packs are held by rule and have no row). The count of owners is read from those rows and kept
  nowhere. Every change of them expects and moves one `revision` row, so two changes made from the same rows cannot
  both stand. It is deleted with the last owner: a vault where nobody holds a pack is open to a write from any place.
- This pack decides which packs go in or out and says so in its answer (`packs_to_install`, `removed_packs`); the
  catalogue's own install and remove are the host's calls. `packs_already_present` lets the host name the packs that
  were there before any bundle: a removal does not name those.
- `packs_to_install` is install or replace: an upgrade names there every pack that stays and whose effective pin
  (integrity included) or least version moved, whether the bundle is on or off. One that did not move is not named.
- `hubs.repo.sync` takes what the host fetched as its `payload`. Nothing is fetched here: without one it answers
  `hubs.transport_not_built`. A sync checks, scans and stages; it never installs.
- A plan's digest covers the bundle, its publisher and revision, its manifest, what the scan read and the powers asked
  for. An install from outside is admitted by that digest alone. Any holder of the install's power can give it; the row
  in `hubs.bundle_approval` says who did.
- A signature is checked by the core (`CoreCalls::signature_stands`, HUB-N4, closed: strict Ed25519 over
  `repos::repo_signing_message` of the payload's digest). One that does not stand refuses the sync of any repository.
  One of the repository's `trusted_pubkey_hex` is `Verified`; `require_signed` takes nothing less, and is linked only
  with such a key. Where no key is trusted, a signature that stands is still `Unchecked`: the payload brought its key.
- Who owns what is one answer for the vault. A write from a place that does not reach every row of
  `hubs.bundle_owner`, the `revision` row among them, is refused, not planned from the part it reaches.

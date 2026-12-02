# pack-hubs: notes of the first build

`cargo check -p pack-hubs` after a one-line edit: 0.40 to 0.78 s (0.40 to 0.52 in eight of nine runs). `cargo test
-p pack-hubs`: 2.9 to 3.9 s (57 unit tests, 19 doors through the base host). Lines of Rust: 5,040, of which code 3,291 and tests 1,749. Measured on the
builders' machine with `tools/crate_seconds.sh pack-hubs`, nine times, while other builds ran (its load went from
20 to 90). Files opened outside
the crate: about 90 (the rules, the guide, the brief, three names pages, fifteen pages of the core's news, the
contract and its rows, the test set-up and five of its example packs, files of seven landed packs, ten files of
the old repository).

## The gate, sentence by sentence (the brief, section 6)

| # | Sentence | Result | Test, or the need |
| --- | --- | --- | --- |
| 1 | a hub over HTTP, a ref with a pin; `hubs.fetch` through the broker keeps one package and one origin row; the request's host is the endpoint of the hub's row | NOT PASSED for the pack's own index over HTTP: G19 | Built, and refused by the Gate today: `a_hub_over_http_with_no_filler_is_refused_by_the_gate_for_its_undeclared_host_and_nothing_leaves` (`gate.read_outside_not_a_read`). Its flow is proved against a stand-in of the core's calls (seven unit tests, `tests::index_over_http`): every request names the host of the hub's row. The same sentence PASSES through a filled transport: `a_fetch_of_a_pinned_ref_keeps_one_package_and_one_origin_row_and_asks_the_host_of_the_hubs_row` |
| 2 | bytes whose hash is not the pin are dropped with `hubs.pin_mismatch` before anything reads them; no package row | PASSED (through a filled transport) | `bytes_whose_hash_is_not_the_pin_are_dropped_with_pin_mismatch_and_no_package_row_is_written` |
| 3 | `hubs.take` of a clean text skill hands it to the filler of `hubs.taker` as the caller; in use in `skills` after the fit step; its origin names hub and ref; nothing the hub says changes that state | NOT PASSED for a skill: waits for the pack `skills` (it declares no entry for `hubs.taker` yet) | PASSED for an agent definition against the REAL `agent-definitions` pack: `a_take_hands_the_package_to_the_filler_of_the_taker_and_its_origin_names_hub_and_ref` (a verified hub's definition lands off, by the taker's rule) and `a_take_by_an_admin_lands_in_the_takers_rows_as_that_caller_at_the_place_of_the_call` ("as the caller": the taker's row names the Admin who took, at the place of the call) |
| 4 | the same bytes through a second hub: no second package, one more origin row | PASSED | `the_same_bytes_fetched_through_a_second_hub_make_no_second_package_and_one_more_origin_row` |
| 5 | with `hubs.update.every` set, after a close and a reopen one tick writes one proposed `hubs.update` and a second tick none; an update that needs more changes nothing until its ask is answered | PASSED, in the stricter form: EVERY update counts as needing more (see "Not done", the taker's needs) | `with_the_cadence_set_one_tick_after_a_reopen_writes_one_proposed_update_and_a_second_tick_writes_none` |
| 6 | a person with no Grant reads no hub, origin or signal; a Member reads them and is refused at `hubs.put` | PASSED | `a_person_with_no_grant_reads_no_hub_origin_or_signal_and_a_member_reads_them_and_is_refused_at_put` (also: the same power in another place shows nothing of this one) |
| 7 | `hubs.remove` and then an erase of the hub's row reach its refs and their update rows; what was taken stays in use with its origin row | PASSED | `a_remove_and_then_an_erase_of_the_hubs_row_reach_its_refs_and_their_update_rows_and_what_was_taken_stays` |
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
| the adapter's shape and the index over HTTP (`adapter.rs`, `http_fetch.rs`) | PORT | 596 | 409 (`hub_index.rs`, `body/http_index.rs`) | DONE as code; sentence 1 waits for G19 |
| pins and the policy of each ref (`ref_sync.rs`) | PORT | 317 | 177 (`ref_policy.rs`) and `ref_set` | DONE; a mirror of the hub has no ref row and is not fetched yet |
| origin rows and source custody (`index.rs`, `source_carrier.rs`, `source_custody.rs`) | PORT | 951 | 189 (`body/package.rs`) | DONE: the keys carry the rule (a package by its hash; an origin by hash, hub and ref); custody is the core's large bytes |
| signals by hash (`verdict.rs`, `../skill_scan.rs`, `osv.rs`) | PORT | 1,516 | 626 (`signal.rs`, `static_scan.rs`, `advisory.rs`, `body/scan.rs`) | PART: the credential check waits for HUB-N1 |
| the package: an archive under its bounds (`skill_archive.rs`, `package_codec.rs`, `package_work.rs`) | PORT | 667 | 368 (`skill_archive.rs`, `package_tree.rs`) | DONE; the tree hash is the old one, pinned by the old kept vectors |
| the proposal of an update and its answer (`doors/update_settlement.rs`, `doors/sync_query.rs`) | PORT | 510 | 251 (`update_proposal.rs`, `body/update.rs`) | PART: the job proposes and takes nothing by itself |
| the first hub and the restore of defaults (`default_hub.rs`, `archive.rs`, the store's seed) | PORT | 879 | 60 (`first_hub.rs`, pure rules) | NOT STARTED (sentence 8) |
| the declaration and the rows (`tables.rs`, `mod.rs`, `import_rows.rs`, the verb wire) | REWRITE | 1,139 | 721 (`lib.rs`, `declaration.rs`, `forms.rs`) | DONE for what is built |
| the verbs (`doors.rs`, `hub_owner.rs`) | REWRITE | 1,104 | 490 (`body/mod.rs`, `body/hub_rows.rs`, `body/take.rs`) | DONE but `hubs.restore_defaults` |
| the git transport and the local folder (`git_fetch.rs`, `git_process.rs`, `local_dir.rs`) | REWRITE | 590 | 0 | NOT STARTED: the brief's NEW need; such a hub is refused `hubs.transport_not_built` |
| its sentences in a real vault | REWRITE | 0 | 846 lines of tests under `tests/hubs/` | 19 doors |
| Sum | | 8,269 | 3,291 | |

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
- The time limits of a fetch and of a lookup (the broker's), the step of 1,000 files under a deadline (a count's
  ceiling instead: `hubs.package.max_files`), the switch `RESCAN_RECORD_CHANGES` (its on behaviour is the code).

## What stays after an erase, and why

- An erase of a hub's row takes the hub (an Entity of Memory's: its name, its endpoint), its followed refs and
  their update rows (keyed under the hub's stored id), with the body switched off.
- IT DOES NOT TAKE the origin rows, the signal rows and the fetched packages that came through that hub: the gate's
  seventh sentence keeps "what was taken ... with its origin row". An origin row holds a content hash, the hub's
  id, the ref's text, its pin and the revision; a package row holds the ref's text and uses the fetched bytes. So
  the ref's text, and a package fetched and never taken, outlive their hub until `hubs.drop` or an erase of their
  own row (line L3 for the lead: the stricter reading would key them out with the hub).
- A signal row holds a scanner's name, enums, times and advisory ids; no word of a package.
- A KEY AN ERASE CLOSED STAYS SHUT. An origin, a signal and a proposed update are written at a key of their own
  act, under a prefix they are read by: after an erase the same bytes fetched again, a scanner asked again and the
  job's next look write at a new key and nothing is refused. A hub's id is made from the act that put it, so no
  hub is written at an erased key. Fixed keys that stay: a package (its hash: an erased package's bytes cannot be
  fetched into this vault again) and a followed ref (the hub's id and the ref's text: an erased ref is followed
  again only under a hub put anew). Both are the thing an Owner erased, not rows made from it (line L4).
- No verb's kept answer holds content: writes answer ids, hashes, counts and states. `hubs.discover` is a read.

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
- `hubs.update.every` not set arms nothing only with G193: a period of a hundred years stands in, so the job fires
  once at the install (it finds no ref) and then waits for the key.
- `hubs.list` scans Memory's entity table for the pack's kind: a cost for the tuning after the move.
- A package's key is its hash alone. A fetch of the same bytes at a second, separate place is refused by the Gate
  (a row stands at that key outside the act's place): one package per hash per vault, kept beside the first ref's row.
- A take at a place NARROWER than the package's (a project, for a package kept at its world) answers
  `hubs.no_such_package`: a row at a wider place is not in a call's reach (the stop SKILL-L5).
- NOT PROVED through a hold: the take's fill is bound to the package's row (`BoundEnvelope::of_row`), but no take
  was held in any door (the Owner's and an Admin's go at once with the taker that has landed). The rule of a held
  call's named rows is proved on `hubs.scan`.
- Role presets: Admin is given every verb, but no role gives the power of `hubs.scan`: it reaches a guarded effect
  (names of dependencies leave), so a Grant of the Owner's names it, and such a scan is held for him.

## Stand-ins of the tests

- The advisory service: `POST /v1/querybatch`, answering as the service's batch query documents it (one result per
  query, in order; a result with `vulns`, each an `id` and a `modified` time, or an empty object). Request and
  answer shapes are the ported ones of the old `osv.rs`.
- The marketplace (`tests/hubs/market.rs`) is a made-up pack that FILLS `hubs.transport`, with its own declared
  hosts and a made-up JSON: it stands for no real provider, and proves the port, not a provider's shape.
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
  `Listing { entries }`.
- Read verbs for other packs: `hubs.origin` (`PackageArgs` -> `Vec<OriginRow>`), `hubs.signals`, `hubs.list`,
  `hubs.updates`. A caller of `hubs.take` or `hubs.scan` that may be held names the package's row in its frame:
  `pack_hubs::package_key(<hash>)` (table `hubs.package`, key the 64 hex bytes of the hash).
- The content hash of a package is the old tree hash: `package_tree::tree_hash`.

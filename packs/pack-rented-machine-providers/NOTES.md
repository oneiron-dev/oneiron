# pack-rented-machine-providers: notes of the first build (the GCE pack, `rented.gce`)

The three numbers, on the builders' machine: lines of Rust 1,049 (tests apart; tests 608); `cargo check -p
pack-rented-machine-providers` after a one-line edit 0.21 s, the workspace's check 0.27 s, its tests 1.67 s (one run of
`tools/crate_seconds.sh` with 4 jobs, the median of 3 checks, on a loaded machine); its
tests: 18 tests (8 pure, 10 through the Gate), about 1 s by `tools/test_change.py`.

## What it is
ONE crate, one module tree per provider (`src/gce/`); the first and only provider built is GCE (`CHOICE[first-provider]`).
The crate's `declaration()` and `body()` are the pack `rented.gce`. It FILLS gpu-jobs' port `gpu.rent`, one entry per
operation (`rented.gce.quote`, `.up`, `.down`, `.look_up`), built against gpu-jobs' published names (sixth issue;
`src/rent_port.rs`, marked `NAMES[gpu-jobs]`). Its own port `rented.gce.compute` leads to GCE's compute interface
through four declared requests (get, aggregated list: read; insert: pay; delete: write).

## The gate (the brief's section 6), sentence by sentence: AGAINST THE STAND-IN
Against a real GCE account every sentence is NOT PASSED: no real account in this build (the walls of this build).

| # | Sentence | Result | Test |
| --- | --- | --- | --- |
| 1 | classes empty: no rented offer, no request to the provider | PASSED (this pack's half) | `with_the_classes_empty_no_request_leaves_for_the_provider` |
| 2 | main path: one box under the act's id with an end the provider enforces; Down confirmed; settled | NOT PASSED: G103/MW-1 (the create is a paid request; the core sends none without a hold: `secret.paid_without_hold`) | proved instead: `the_create_is_a_paid_request_and_leaves_only_under_a_hold`; the find before create `a_box_that_stands_under_the_key_is_found_and_no_second_is_made`; the delete `down_is_confirmed_by_the_provider_and_no_row_of_this_pack_remains` |
| 3 | closed after the create's intent, reopened: found by the act's id, exactly one box | NOT PASSED: G103/MW-1 (no create leaves) | (the find by key is proved by `a_box_that_stands_under_the_key_is_found_and_no_second_is_made`) |
| 4 | taken away: told as taken away; an unknown box under the vault's tag reported and left | PART: taken away PASSED `a_box_the_provider_takes_away_is_told_by_look_up`; the unknown box NOT PASSED (the sweep is not built; RP-2) | |
| 5 | a member with no power causes no request; the key in no row, receipt, log or answer | PASSED | `a_member_with_no_power_causes_no_request_and_the_key_is_in_no_row` |
| 6 | an erase of an order whose box is up: Down, the delete confirmed, no row of this pack remains | PART: the delete and "no row remains" PASSED in `down_is_confirmed_by_the_provider_and_no_row_of_this_pack_remains`; the erase of the order is gpu-jobs' | |
| 7 | money: a line at zero creates nothing; no end, no create; the box stops at ends_at by the provider's own end | PART: no end PASSED `a_provider_that_cannot_enforce_an_end_creates_nothing`; the line is gpu-jobs'; the end asked of GCE is proved in pure tests (`the_end_asked_of_gce_is_never_after_ends_at`) and the insert's body, but no create leaves (G103/MW-1) | |
| 8 | a secret leaving: only the boot image; a member cannot change it; the login only to the table's hosts | PART: a member cannot change it PASSED `a_member_cannot_change_the_boot_image`; the login only to the compute host PASSED in test 5; the image in a create that leaves NOT PASSED (G103/MW-1). The provider's own end keeps the disk (`instanceTerminationAction: STOP`, `CHOICE[GQ-4]`) | |

The login: a service account key that SIGNS a token is need G5: NOT PASSED for that login. Built: a login that renews
itself at its issuer (`Placement::BearerRenewed`, the stand-in's token endpoint), named by its handle in the account row.

## The four every pack owes
- Installed and used with no step by hand: every test installs with the core's verb and a tick, and sets keys with
  `setting.set`.
- Close, reopen and tick with the same result once: `close_reopen_and_tick_give_the_same_answer_once`.
- A second reader who must not see does not see: a member with no power (`a_member_with_no_power_causes_no_request_and_the_key_is_in_no_row`)
  and a call at another place (`a_call_at_another_place_does_not_reach_the_account_or_the_provider`).
- An erase reaches everything: this pack keeps no content (see below); no erase test is written for rows of ids.

## The stand-in, and where each shape is from
GCE's published reference for `compute/v1`: `instances.insert` (answers a `compute#operation`; `requestId` keeps a
repeat; `scheduling.terminationTime` with `instanceTerminationAction` and `provisioningModel: SPOT`), `instances.get`
(the Instance with `zone` and `status`; 404 `notFound`), `instances.delete` (an Operation; 404), `instances.aggregatedList`
(`items` by zone, `unreachables`, `nextPageToken`), the error answers (409 `alreadyExists`, 403 `quotaExceeded`, the
operation's `QUOTA_EXCEEDED`, 401). The old code has no provider adapter ("No backend ships in the engine", old
`crates/oneiron/src/gpu_job/connector.rs`); its trait's five calls (create, find, status, signal, terminate) are
gpu-jobs' port, and the cases of old `crates/oneiron-server/tests/customer_gpu_job_maximum.rs` (a create under a key
never makes a second resource; find before create; termination asked again until confirmed) are the tests above.

## Old lines
| Piece | Old | New |
| --- | --- | --- |
| class rows and their rules (REWRITE) | offer half of `crates/oneiron-server/src/config/gpu_jobs.rs`: about 150 of its 665 lines | `src/gce/classes.rs` 110 |
| the GCE wire, the body, the port forms | none (no provider shipped) | 939 |

## Choices to confirm (the lead's rulings stand in for a design)
- `CHOICE[first-provider]`: one crate, one module tree per provider; GCE first; the pack is named `rented.gce`.
- `NAMES[gpu-jobs]`: built against gpu-jobs' published forms; proved with a small calling pack named `gpu` in the tests.
- `CHOICE[price-rows]`: the price is answered from `rented.gce.classes`; its default is today's value, NO offer (the old
  section posted none by default). A row carries rate, zone, spot, ends, startup/teardown/rounding ms, threads,
  memory, device kind and count, and its reason (the old "catalog revision").
- `CHOICE[taken-away]`: a box taken away is told by `look_up` (GCE stopped it, or it vanished and nobody here deleted it).
- `CHOICE[GQ-4]`: every create names `terminationTime` no later than `ends_at` with `instanceTerminationAction: STOP`;
  a class row with `ends: false` creates nothing (`gpu.box_has_no_end`).
- The box's name is made from gpu-jobs' key (`oneiron-` and 40 hex of its fingerprint), not from this entry's own
  `cx.act`: the brief makes the key the asking act's id, and a name from the key is what `look_up` and `down` (other
  acts) can find again. The create also carries a `requestId` made from the key.
- `CHOICE[up-undo]`: Up is reversible work undone by Down; `CHOICE[down-class]`: Down is reversible work, undo unstated
  (gpu-jobs sends it only once the outputs are home; a hold for an ask would keep a paid box running).
- A failed create's outcome is told on with the core's word (`secret.paid_without_hold` today); RP-1 asks for GCE's.
- The account row (`rented.gce.account`, keyed by `Id::of("rented.gce.account", [project])`) and the box row
  (`rented.gce.box`, keyed by gpu-jobs' key) are the pack's only rows; the brief said "kinds none", the lead's ruling
  on the login needs the account row, and the box row keeps the zone and how the create or delete stands.

## What stays after an erase, and why
Neither table holds content: an account row holds a project id and a login's handle; a box row holds ids, names made
from ids, a class, a region, a rate and a state. A box row is deleted when GCE answers the box is not there. They are
reached by no erase, on purpose: nothing of a person's words is in them.

## What a second reader should look at first
- The key is gpu-jobs' input: a caller that knows a key (an unguessable act id) can look the box up or delete it from
  any place; a row of this pack out of the call's place is not read, and a write over it is refused by the Gate, so a
  second create or a delete from another place ends refused before anything leaves.
- The pairing link rides in the box's metadata to GCE: if it holds a kept value, the broker ends the act.
- A box row whose create was refused stays until gpu-jobs sends Down for its key (ids only).
- The first gate commit's message says 9 tests: there were 8 through the Gate (a debug test was taken out before it).

## NOT done, with the reason
- The sweep job (`rented.gce.sweep`) that lists the boxes under the vault's tag and reports an unknown one: not built in
  this run (time); the tag is made from the place's world (RP-2).
- The main path, a close between the create's intent and its answer, the image in a create that leaves, the quota
  word at the outcome: the create cannot leave (G103/MW-1).
- The price read from GCE's price list: not in this build (`CHOICE[price-rows]`).
- A service account key that signs a token: G5.

## The names others lean on
See the job folder's `NAMES.md`: the four entries of `gpu.rent`, `rented.gce/<account id in hex>` in
`gpu.rent.accounts`, the account verb and how an account's id is made, the two keys.

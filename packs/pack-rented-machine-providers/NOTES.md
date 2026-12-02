# pack-rented-machine-providers: notes of the GCE pack, `rented.gce` (the first build and its mend run)

The three numbers, on the builders' machine, after the mend run: lines of Rust 1,156 (tests apart; tests 809);
`cargo check -p pack-rented-machine-providers` after a one-line edit 0.22 s; its tests: 25 tests (11 pure, 14 through
the Gate), 2.0 s by `tools/test_change.py`.

## The mend run, in short (the second reading and the lead's five rulings)
- NO ROW OF A BOX: the box's tracking row is out (the one state of a box is gpu-jobs'). Each entry is values in,
  requests out: the account (its row), the box's name and its create's and delete's request ids (made from gpu-jobs'
  key), the class and the ZONE bound at the quote (the terms' `region` is the zone), the labels.
- WHOSE BOX: a create sets two labels, `oneiron-vault` (the account's tag: a fingerprint of the account's row, its
  world and id; RP-2 for the vault's own id) and `oneiron-key` (a fingerprint of the key). Up, LookUp and Down read
  them on the box they find; a box without them is `rented.gce.unknown_box`: never adopted, never deleted.
- GCE'S OPERATIONS: GCE writes a request's `requestId` into its Operation's `clientOperationId`; the entries read the
  operation of the key's create or delete by that id (`zoneOperations.aggregatedList` with a filter, a READ). A 404 of
  the box is no proof while an operation of ours is PENDING or RUNNING; an empty or malformed 200 is "cannot tell";
  a create leaves only when no operation of its id exists.
- TRUE DECLARATIONS: Up is `checkin.class.outbound_send`, one-way, `SecretLeaving` (the pairing link leaves); Down is
  `checkin.class.delete_items`, one-way, `DataWithNoCopy` (`autoDelete` removes the boot disk). Up's `MoneyLeaving`
  with its quote waits for G103/MW-1: the core refuses a filler's frame without an amount (`pack.input_frame`).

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
| 4 | taken away: told as taken away; an unknown box under the vault's tag reported and left | PART: taken away PASSED `a_box_the_provider_takes_away_is_told_by_look_up`; a box of the key's name without our labels is reported and left (`a_box_without_our_labels_is_never_adopted_nor_deleted`); the next sweep's report of an unknown box under the tag NOT PASSED (RP-2; gpu-jobs has no report verb) | |
| 5 | a member with no power causes no request; the key in no row, receipt, log or answer | PASSED: refused by its word (`grant.missing_power`), no request to either service; the kept value goes to the issuer (a service of its own, host asserted) alone; the key in no stored row and no answer | `a_member_with_no_power_causes_no_request_and_the_key_is_in_no_row` |
| 6 | an erase of an order whose box is up: Down, the delete confirmed, no row of this pack remains | PART: the delete, "not gone while our delete runs" and "no row remains" PASSED in `down_is_confirmed_by_the_provider_and_no_row_of_this_pack_remains` and `a_box_whose_delete_is_not_done_is_asked_and_not_gone`; the erase of the order is gpu-jobs' | |
| 7 | money: a line at zero creates nothing; no end, no create; the box stops at ends_at by the provider's own end | PART: no end PASSED `a_provider_that_cannot_enforce_an_end_creates_nothing` and GCE's window `an_end_gce_cannot_take_is_not_asked`; the line is gpu-jobs'; the end asked of GCE is proved in pure tests (`the_end_asked_of_gce_is_never_after_ends_at`) and the insert's body, but no create leaves (G103/MW-1) | |
| 8 | a secret leaving: only the boot image; a member cannot change it; the login only to the table's hosts | PART: a member who sets the normal key is refused the boot image with `setting.risky_needs_owner`, PASSED `a_member_cannot_change_the_boot_image`; the login only to the compute host PASSED in test 5; the image in a create that leaves NOT PASSED (G103/MW-1). The provider's own end keeps the disk (`instanceTerminationAction: STOP`, `CHOICE[GQ-4]`) | |

The login: a service account key that SIGNS a token is need G5: NOT PASSED for that login. Built: a login that renews
itself at its issuer by a confidential client (`Placement::BearerRenewedByClient`, the client's secret kept with
`Placement::ClientSecret`), named by its handle in the account row; the stand-in's token endpoint takes only Google's
refresh form (`grant_type`, `refresh_token`, `client_id`, `client_secret`, form-encoded), on a service of its own.

## The four every pack owes
- Installed and used with no step by hand: every test installs with the core's verb and a tick, and sets keys with
  `setting.set`.
- Close, reopen and tick with the same result once: `close_reopen_and_tick_give_the_same_answer_once`.
- A second reader who must not see does not see: a member with no power (`a_member_with_no_power_causes_no_request_and_the_key_is_in_no_row`)
  and a call at another place (`a_call_at_another_place_does_not_reach_the_account_or_the_provider`).
- An erase reaches everything: this pack keeps no content (see below); no erase test is written for rows of ids.

## The stand-in, and where each shape is from
GCE's published reference for `compute/v1`: `instances.insert` (answers a `compute#operation` whose
`clientOperationId` is the request's `requestId`; `requestId` keeps a repeat; `scheduling.terminationTime` with `instanceTerminationAction` and `provisioningModel: SPOT`), `instances.get`
(the Instance with `zone` and `status`; 404 `notFound`), `instances.delete` (an Operation; 404), `instances.aggregatedList`
(`items` by zone, `unreachables`, `nextPageToken`), `zoneOperations.aggregatedList` (`items` by zone, `operations`,
filtered by `clientOperationId`; an Operation's `status` PENDING, RUNNING or DONE and its `error.errors[].code`), the
error answers (409 `alreadyExists`, 403 `quotaExceeded`, the
operation's `QUOTA_EXCEEDED`, 401). The old code has no provider adapter ("No backend ships in the engine", old
`crates/oneiron/src/gpu_job/connector.rs`); its trait's five calls (create, find, status, signal, terminate) are
gpu-jobs' port, and the cases of old `crates/oneiron-server/tests/customer_gpu_job_maximum.rs` (a create under a key
never makes a second resource; find before create; termination asked again until confirmed) are the tests above.

## Old lines
| Piece | Old | New |
| --- | --- | --- |
| class rows and their rules (REWRITE) | offer half of `crates/oneiron-server/src/config/gpu_jobs.rs`: about 150 of its 665 lines | `src/gce/classes.rs` 110 |
| the GCE wire, the body, the port forms | none (no provider shipped) | 1,046 |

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
- Up and Down are one-way (the lead's ruling 4): Up an outbound send with `SecretLeaving`, Down a delete with
  `DataWithNoCopy`. READER'S POINT (HIGH 8): Up spends money; `MoneyLeaving` waits for G103/MW-1.
- No row of a box (ruling 1). READER'S POINT (HIGH 1, 2, 11): a row of the box could disagree with the account, hide
  behind a place, and come back from another machine. A failed create's word is now read from GCE's operation, not
  kept; the core's own word (`secret.paid_without_hold`) is not remembered (GCE holds no operation: `NotThere`).
- The quote binds the class and the zone (ruling 5). NAMES[gpu-jobs] (the lead's answer of 3 Dec 00:03): `RentUp` ends
  with `terms: Option<RentTerms>` (the terms the quote answered), left out of the bytes when absent; Up refuses
  `rented.gce.terms_not_handed` without terms of its own class and zone, rents by their rate and end, and reads the
  Owner's row of exactly that class and zone only for its provisioning model (spot), and only while it still offers
  the quoted rate (else `rented.gce.no_such_class`). NOT PASSED until gpu-jobs' page shows the field: a real start
  from gpu-jobs. READER'S POINT (HIGH 10): the held quote and the spend could differ; now they cannot.
- `CHOICE[GQ-4]` stands (the owner's card, HIGH 9): the end STOPS the box and keeps its disk; PACK.md says that a disk
  kept by a stop bills at the provider until the vault lets it go; the quote says that rate: `RentTerms` ends with
  `kept_disk_rate: Option<u64>` (NAMES[gpu-jobs], left out when absent), from the row's `disk_rate`.
- Request ids: one create and one delete per KEY (`insert`/`delete` and the key), the same at every repeat of every act.
- The account row (`rented.gce.account`) is the pack's only row (the lead's ruling on the login).

## What stays after an erase, and why
The one table holds no content: an account row holds a project id and a login's handle. No row of a box is kept. It is
reached by no erase, on purpose: nothing of a person's words is in it.

## What a second reader should look at first
- The core's look-up of an unknown create (`read_look_up`) reads a GET of the box: a 200 is "taken" without our labels
  (the trait hands it no key); the next Up, LookUp or Down then reports `rented.gce.unknown_box`.
- A direct 4xx to the create (a 403 quota answered at once, not as an operation) leaves no operation: the next Up
  sends the create again with the same request id (RP-1).
- Up reads spot from the classes row of the handed class and zone, at the quoted rate (no field carries spot).

## NOT done, with the reason
- The sweep that lists the boxes under the tag and reports an unknown one: gpu-jobs has no report verb, and the tag
  waits for the vault's id (RP-2).
- From the second reading, not done in the mend run: MED 1, 5, 6 (a gpu-jobs order; gpu-jobs has not landed here),
  MED 11 to 13 in part (exact routes, pages), MED 15 (`guestAccelerators`), MED 16
  (G53), MED 17 (the quote's revision), LOW 4 (a byte-for-byte test against the gpu-jobs crate).
- The main path, a close between the create's intent and its answer, the image in a create that leaves, the quota
  word at the outcome: the create cannot leave (G103/MW-1).
- The price read from GCE's price list: not in this build (`CHOICE[price-rows]`).
- A service account key that signs a token: G5.

## The names others lean on
See the job folder's `NAMES.md`: the four entries of `gpu.rent`, `rented.gce/<account id in hex>` in
`gpu.rent.accounts`, the account verb and how an account's id is made, the two keys.

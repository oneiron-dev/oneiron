# pack-rented-machine-providers: notes of the GCE pack, `rented.gce` (the first build and its two mend runs)

The three numbers, on the builders' machine, after the second mend run: lines of Rust 1,462 (tests apart; tests
1,086); `cargo check -p pack-rented-machine-providers` after a one-line edit 0.24 s; its tests: 33 tests (15 pure,
18 through the Gate), 1.0 s by `tools/test_change.py`.

## The second mend run, in short (the lead's lines of 3 Dec on the second reading)
- GONE AND NOT THERE ONLY ON PROOF. A create is journalled with a row of the new kind `rented.gce.create` that keeps
  the box's key under the create's request (its act and number); the outcome entry `rented.gce.box.outcome` (only
  the core calls it; reversible work; no guarded effect; never held) reads what the core told and calls
  `gpu.rent.up_told` (gpu-jobs' eleventh issue; filled by `gpu` itself) with `UpTold { key, sent, word,
  not_confirmed }` (`not_confirmed` last, left out of the bytes when false: the lead's ruling of 3 Dec 00:56,
  NAMES[gpu-jobs]), then deletes the row. Three ways, each from GCE's public reference (`instances.insert` answers
  an Operation; its errors are 4xx with `error.errors[].reason`; an Operation's `status` and `error`): SENT only when
  GCE's 2xx answer is a `compute#operation` it accepted (PENDING, RUNNING or DONE without an error); NOT SENT alone
  only on proof that no box was or will be made: the core's `Failed { word }`, a 4xx other than 409 (its word:
  `rented.gce.quota` for 403 `quotaExceeded`, `rented.gce.login_refused` for 401, `rented.gce.provider_refused`
  else), or an Operation answered DONE with an error; NOT CONFIRMED (`sent: false, not_confirmed: true`, word
  `rented.gce.create_not_confirmed`) for the core's `NotConfirmed`, a 409 (a box of the name stands: not a create GCE
  accepted), a 5xx, and any answer that reads as neither. `RentDown` and `RentLookUp` end with `up_told: Option<bool>` (left out of the bytes when absent). With no
  box of the key and no operation of its create or delete in the account handed: LookUp answers `CannotTell` and
  Down `Asked`, UNLESS `up_told` is `Some(false)`: then `NotThere` and `Gone { billed_ms: Some(0) }`. The same holds
  for an account the box was not made in (it finds nothing there). Our delete DONE with no box is read first:
  proof of gone.
- THE GATE'S OWN LOOK-UP (`read_look_up`): the GET of the box after an unknown create is `Taken` on a 2xx and
  `CannotTell` otherwise (the Owner is asked): no page of GCE's reference documents the absence of an instance, or
  of an operation in `zoneOperations.aggregatedList`, as proof that an insert never arrived (an insert is PENDING
  before the instance exists, and GCE keeps a request id for a limited time only). A delete keeps its reading (404
  taken; the box still there: sent again under the same request id, which GCE treats as the same request).
- MONEY. A create labels the box `oneiron-rate` with the handed terms' rate; LookUp answers THAT rate (never today's
  row, never 0; a label that does not read: `CannotTell`). Gone answers the billed time from GCE's own Operation
  fields: the create's `insertTime` to our delete's `endTime` (RFC 3339); where GCE gives either no longer:
  `CannotTell`, never `Gone { billed_ms: None }`. A create told not sent, or failed at GCE: `Gone { billed_ms:
  Some(0) }`. A box GCE took away is answered `TakenAway` by Down too (its billed time unknown).
- A FAILED DELETE. GCE ignores a repeat of a request id it knows; the deletes of a box follow a chain of request ids,
  each derived from the failed one (`delete again` + the failed id), at most 8. A delete GCE failed (or DONE while the
  box still stands) is answered ONCE as `Refused { word }` with GCE's word (gpu-jobs decides), marked by a row of the
  new kind `rented.gce.delete_told`; the Down after asks again under the next id.
- A row of `rented.gce.classes` without `disk_rate` is not offered (every create stops and keeps a disk that bills,
  CHOICE[GQ-4]); every quote names `kept_disk_rate`. `pick()` honours `meets()` when class and region are both given.
  PROVISIONING, STAGING and REPAIRING answer `Asked`, not `Up`. The create names `guestAccelerators` (the row's
  device kind and count) for a machine type that carries no GPU of its own (A2, A3, A4 and G2 carry theirs): from
  GCE's public reference, `instances.insert` and "GPU machine types"; no old code sent accelerators (no provider
  adapter shipped).
- THE PORT'S WORD. When the Owner's row no longer gives the handed terms (its rate or the kept disk's rate), Up
  answers the STATE `Refused { word: gpu.rent_terms_changed }` (gpu-jobs refuses the rent with it and gives the hold
  back). An ERROR of the entry (a `Refusal`) is kept for what gpu-jobs must not read as the provider's answer: no
  terms handed (`rented.gce.terms_not_handed`), no boot image, no account, an unreadable ask. GCE's own refusals
  (quota, login, unknown box, a failed delete) are states, `Refused { word }`.
- THE SWEEP'S HALF. The read `rented.gce.box.list` (input the account's id; output `BoxesSeen { whole, boxes:
  Vec<TaggedBox { resource, key_label, status }> }`) lists the boxes of the account's project under the vault's tag
  through the declared route `aggregated/instances` with GCE's label filter, reads the tag again on each, and says
  whether the listing was whole. gpu-jobs' port has no operation to report them to: NAMES-GAP[gpu-jobs] in LEAD.md.

## What it is
ONE crate, one module tree per provider (`src/gce/`); the first and only provider built is GCE (`CHOICE[first-provider]`).
The crate's `declaration()` and `body()` are the pack `rented.gce`. It FILLS gpu-jobs' port `gpu.rent`, one entry per
operation (`rented.gce.quote`, `.up`, `.down`, `.look_up`), built against gpu-jobs' published names (sixth issue;
`src/rent_port.rs`, marked `NAMES[gpu-jobs]`). Its own port `rented.gce.compute` leads to GCE's compute interface
through four declared requests (get, aggregated list: read; insert: pay; delete: write).

## The gate (the brief's section 6), sentence by sentence: AGAINST THE STAND-IN, at the last commit
Against a real GCE account every sentence is NOT PASSED: no real account in this build (the walls of this build).
gpu-jobs is on this branch since landing 50, but without `gpu.rent.up_told`: installing it beside this pack is
refused (`pack.no_such_operation`), so every sentence that needs a real gpu-jobs order is NOT PASSED (LEAD.md F2).

| # | Sentence | Result | Test |
| --- | --- | --- | --- |
| 1 | classes empty: no rented offer, no request to the provider | PASSED (this pack's half; a real order waiting needs gpu-jobs with up_told) | `with_the_classes_empty_no_request_leaves_for_the_provider` |
| 2 | main path: one box under the act's id with an end the provider enforces; Down confirmed; settled at rate x billed time | NOT PASSED: G103/MW-1 (the create is a paid request; the core sends none without a hold). Proved: Gone carries the billed time from GCE's times | `down_is_confirmed_by_the_provider_and_no_row_of_this_pack_remains`, `a_box_that_stands_under_the_key_is_found_and_no_second_is_made`, `the_outcome_of_a_create_is_told_to_the_offerer_and_only_then_is_absence_proof` |
| 3 | closed after the create's intent, reopened: found by the act's id, exactly one box | NOT PASSED: G103/MW-1 (no create leaves). Proved: a Down before the create left is never Gone | `a_down_before_the_create_left_is_never_gone`, `close_reopen_and_tick_give_the_same_answer_once` |
| 4 | taken away: told as taken away; an unknown box under the vault's tag reported and left | PART: taken away PASSED; the unknown box under the tag is LISTED and left PASSED; its REPORT NOT PASSED (NAMES-GAP[gpu-jobs]: no report operation; RP-2 for the vault's own tag) | `a_box_the_provider_takes_away_is_told_by_look_up`, `the_boxes_under_the_vaults_tag_are_listed_and_none_is_deleted`, `a_box_without_our_labels_is_never_adopted_nor_deleted` |
| 5 | a member with no power causes no request; the key in no row, receipt, log or answer | PASSED for rows, receipts and answers; log lines unchecked; no reachable-account case | `a_member_with_no_power_causes_no_request_and_the_key_is_in_no_row` |
| 6 | an erase of an order whose box is up: Down, the delete confirmed, no row of this pack remains | PART: the delete confirmed, a failed delete told and asked again, not gone while our delete runs, no row remains PASSED; the erase of a real order NOT PASSED (gpu-jobs without up_told) | `down_is_confirmed_by_the_provider_and_no_row_of_this_pack_remains`, `a_box_whose_delete_is_not_done_is_asked_and_not_gone`, `a_failed_delete_is_told_by_its_word_and_the_next_takes_a_new_id`, `a_down_handed_another_account_than_the_boxs_is_never_gone` |
| 7 | money: a line at zero creates nothing; no end, no create; the box stops at ends_at by the provider's own end | PART: no end PASSED; changed terms answer the port's word PASSED; the line at zero and the paid create NOT PASSED (G103/MW-1) | `a_provider_that_cannot_enforce_an_end_creates_nothing`, `a_start_without_its_quoted_terms_asks_for_no_box`, `an_end_gce_cannot_take_is_not_asked` |
| 8 | a secret leaving: only the boot image; a member cannot change it; the login only to the table's hosts | PART: the risky key PASSED; the login only to the compute host PASSED; the image in a create that leaves NOT PASSED (G103/MW-1); the insert body unobserved by the broker (G17) | `a_member_cannot_change_the_boot_image`, `a_member_with_no_power_causes_no_request_and_the_key_is_in_no_row` |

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

## The stand-in, and where each shape is from (line by line)
Every shape is from GCE's public reference for `compute/v1`; the old code has no provider adapter ("No backend ships
in the engine", old `crates/oneiron/src/gpu_job/connector.rs`).
- The project is matched: the stand-in holds the boxes of one project; a path under another project answers an empty
  listing or 404 (every `compute/v1` path names its project).
- `instances.insert`: answers a `compute#operation` with `clientOperationId` = the `requestId`, `insertTime` and
  `startTime`; a repeat of a known `requestId` answers that operation and does nothing again; 409 `alreadyExists`;
  403 `quotaExceeded`. It applies the create at once (RUNNING) and lists the operation DONE with its `endTime`.
- `instances.get`: the Instance (`zone`, `machineType`, `status`, `labels`) in its own zone only; 404 `notFound`.
- `instances.delete`: an Operation; a known `requestId` again: that operation, nothing done; a delete can fail (DONE
  with `error.errors[].code`, the box stands); 404 for no box.
- `instances.aggregatedList`: `items` by zone; GCE's `filter` by name or by a label (`labels.<key> = "<value>"`).
- `zoneOperations.aggregatedList` (filter by `clientOperationId`): `status` PENDING, RUNNING or DONE, `error`,
  `insertTime`, `endTime`.
- The issuer: Google's token endpoint's refresh form only (`grant_type`, `refresh_token`, `client_id`,
  `client_secret`, form-encoded).
- NOT YET as the provider does (the earlier MED 11 and 13, in part): the stand-in keys boxes by name alone (not by
  project and zone), lists one zone with no page and never answers in part (the pack's reading of `unreachables` and
  `nextPageToken` is proved in pure tests), and never validates the insert's body.

## Old lines
| Piece | Old | New |
| --- | --- | --- |
| class rows and their rules (REWRITE) | offer half of `crates/oneiron-server/src/config/gpu_jobs.rs`: about 150 of its 665 lines | `src/gce/classes.rs` 110 |
| the GCE wire, the body, the port forms | none (no provider shipped) | 1,304 |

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
- The account row (`rented.gce.account`) is the pack's only row of content; the two rows of requests
  (`rented.gce.create`, a create the core has not told; `rented.gce.delete_told`, a failed delete answered) hold ids.

## What stays after an erase, and why
No table holds content: an account row holds a project id and a login's handle; a create's row holds gpu-jobs' key
and is deleted when the core tells; a delete's told row holds nothing but its id. No row of a box is kept. They are
reached by no erase, on purpose: nothing of a person's words is in them.

## What a second reader should look at first
- `told_create` (body.rs): which outcome is "not sent". A 4xx other than 409 is read as proof that GCE made nothing;
  a 5xx and `NotConfirmed` are told sent.
- `absent` and `deletes` (body.rs): the order of the reads (the delete chain first, then the create) and every arm
  that answers `Gone` or `NotThere`.
- Up reads spot from the classes row of the handed class and zone, at the quoted rate and disk rate (no field of the
  terms carries spot).
- The door `the_outcome_of_a_create_is_told_to_the_offerer_and_only_then_is_absence_proof` rests on the core telling
  a paid create held without a hold as failed: when G103 lands, that door must be written again with a create that
  leaves.

## NOT done, with the reason
- The lead's line 9 (WITH GPU-JOBS: a real order waiting, Down only from gpu-jobs, the erase of an order): gpu-jobs on
  this branch has no `gpu.rent.up_told`, and this pack's outcome entry calls it: the two cannot be installed together
  until gpu-jobs' run 6 lands. No dev-dependency is named for that reason; the stand-in `gpu` pack stays.
- `machine` in `Up`: GCE holds no vault machine id; the pairing answer would need a guest-attribute route and a
  ruling on what the box writes there.
- The stand-in's boxes keyed by project and zone, its pages and partial listings (the earlier MED 11, 13 in part).
- The sweep as a JOB and its report: gpu-jobs has no report operation (NAMES-GAP[gpu-jobs]); the tag waits for the
  vault's id (RP-2).
- The main path, a close between the create's intent and its answer, the image in a create that leaves, the line at
  zero: the create cannot leave (G103/MW-1). The broker admitting an unlisted shape: G17. A signed-token login: G5.
- The price read from GCE's price list: not in this build (`CHOICE[price-rows]`); the terms carry no unit or price
  list revision (the earlier MED 17).

## The names others lean on
See the job folder's `NAMES.md`: the four entries of `gpu.rent`, `rented.gce/<account id in hex>` in
`gpu.rent.accounts`, the account verb and how an account's id is made, the two keys.

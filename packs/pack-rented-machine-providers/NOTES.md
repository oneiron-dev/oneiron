# pack-rented-machine-providers: notes of the GCE pack, `rented.gce` (the first build and its five mend runs)

The three numbers, on the builders' machine, after the fifth mend run: lines of Rust 1,688 (tests apart; tests
1,488); `cargo check -p pack-rented-machine-providers` after a one-line edit: see the job's hand-in (about 0.5 s
before); its tests: 46 tests (17 pure, 29 through the Gate, 7 of them with the landed gpu-jobs), about 2 s to run.

## The fifth mend run, in short (the lead's lines of 3 Dec on the fifth reading)
- AN UNKNOWN BOX THE OWNER LETS GO IS TAKEN DOWN BY ITS NAME, under the lead's ruling: gpu-jobs'
  `gpu.unknown_box.let_go` sends `RentDown { key: <the unknown box's id>, resource: Some("<zone>/<name>") }`. A Down
  whose key finds no box and that hands another box's name lists the account under the vault's tag BEFORE any request
  is journalled: only a box that listing shows (listed in an account of this vault, carrying the vault's own tag) is
  deleted, under a request id derived from the resource. A box the tag does not cover is refused with
  `rented.gce.unknown_box` and nothing is sent; gone only when the whole listing and a whole find of the name show no
  box; otherwise `CannotTell`. The asked row keeps the box's resource (a field added with `serde(default)`), and the
  sweep forgets the row by it.
- THE WALK OF DELETES STARTS AT THE NEWEST ONE JOURNALLED (the asked row), so the cap of 8 reads per call is not
  reached in practice; past it the next id is the one asked (a repeat of an id GCE knows does nothing again), so a
  delete is asked again after the ninth failure too (the brief's section 3).
- The door with the REAL placing loop (sentence 6) is written by the path the reading spells, as far as it goes: the
  owed Down of a written-off box that landed leaves on the Owner's confirm and GCE fails it. With the placing loop's
  follow-up (pack-gpu-jobs) the refused Down writes nothing: the box stays lost with its let-go owed and the word on its
  create "sent", the next pass past `gpu.rent.down_again_after_ms` sends the SECOND Down through the same door, it asks
  the Owner, leaves on his confirm and GCE takes it; the pass after, the look-up says gone and the box is written gone.
  GCE saw exactly two deletes. A request held for an ask writes no row of the box when it leaves (`downs` stays 0 and
  the gone row keeps `let_go_owed`); the loop skips a gone box, so nothing more is sent.

## The fourth mend run, in short (the lead's lines of 3 Dec on the fourth reading)
- A FAILED DELETE IS ASKED AGAIN, by gpu-jobs (its fifteenth issue: a box that is letting go is sent `gpu.rent.down`
  again, at once when the look-up answers `Refused { word: gpu.rent_delete_failed }`). This pack's half:
  - the look-up of a box GCE still holds answers `Refused { word: gpu.rent_delete_failed }` when the LAST delete sent
    for it failed (GCE's operation DONE with an error, or DONE while the box still stands) and only while no newer
    delete is journalled: a new row `rented.gce.delete_asked` (keyed by the key; the key, the account, the newest
    delete's request id) says which delete was journalled last. With no such row the look-up reads no operation.
  - every Down of a standing box is a new request: it asks at once under the newest id of the key's chain (an id
    derived from the failed one: GCE ignores a repeat of a request id it knows) and writes the asked row. It answers
    `Asked`; it no longer answers GCE's word once and waits for a second Down (the told rows are gone).
  - a box GCE stopped is deleted with its disk: the create's boot disk is `autoDelete: true` (wire.rs, `insert`), so
    `instances.delete` of a TERMINATED box deletes its disk too.
  - the look-up sends no delete.
- NO ROW OUTLIVES THE BOX WITH THE REAL OFFERER, which learns Gone by a look-up (a read): the sweep job deletes the
  stop row and the asked row of every box that a WHOLE listing of its account no longer shows; a Down that finds the
  box gone deletes them too. Known limit: a look-up that reads Gone AFTER such a sweep (the sweep every 10 minutes,
  the look-up every 30 s) bills to the delete's end, not to the box's own stop.
- ONE ACCOUNT STOPS NO SWEEP: an account whose listing or report is refused is answered by its id and the refusal's
  word (`Vec<NotSwept { account, word }>`, form `rented.gce.form.not_swept`), the receipt ends in the declared word
  `rented.gce.sweep_not_whole`, and the next account is swept. An account connected before the sweep existed has no
  binding for `rented.gce.box.sweep` (`secret.binding_not_on_record`): PACK.md says to connect it again.

## The third mend run, in short (the lead's lines of 3 Dec on the third reading)
- THE WORD ON A CREATE (the reading's new HIGH). Through the Gate every 4xx reaches the outcome entry as the core's
  failed word `gate.send_failed` (core-gate, effect/step.rs: a request that LEFT and was answered 4xx), with no
  status and no error: 409 `alreadyExists`, which GCE answers exactly when a box of the name stands, included.
  `told_create` now tells that word `sent: false, not_confirmed: true`; gpu-jobs then looks the box up by its key,
  and the look-up finds it by its labels (its key label is this key: ours and up; another key's: `rented.gce.unknown_box`,
  never adopted, never deleted). `sent: false` ALONE only on proof that no box was or will be made:
  - the core's own refusal before the request left (every failed word other than `gate.send_failed`: the route,
    the login, an undeclared request, a paid request without a hold; core-gate effect/step.rs `refused_before_send`);
  - GCE's answers that refuse a create and make nothing, from GCE's public error reference for `compute/v1`:
    400 `invalid`/`badRequest`, 401 `authError`, 403 `quotaExceeded`/`forbidden`, 404 `notFound` (project, zone,
    image, machine type), 429 `rateLimitExceeded`; and an insert's operation answered DONE with an error;
  - every other answer (409, 412, 5xx, an answer that is no operation) and the core's `NotConfirmed`: not confirmed.
  The core hands a failed outcome with no status (`OutsideOutcome::Failed { word }`): need RP-1, widened (LEAD.md
  NEED-NOW). Until it lands, the statuses above are read only from an answer handed as `Sent`, which the Gate never
  does for a 4xx: through the Gate every 4xx after the request left is a doubt.
- A SECOND UP OF ONE KEY while the first create has not left: the offerer sends one Up per key (its box row is keyed
  by the key and refuses `gpu.box_stands` while a box stands for the attempt); THIS side refuses it too: while a
  create of the key is journalled and not told (its `rented.gce.create` row stands), Up answers `Asked` and journals
  nothing (`a_second_up_of_a_key_whose_create_has_not_left_makes_no_second_create`). The create's request id is the
  key's, so a repeat GCE still remembers is one request; a repeat it forgot answers 409, a doubt (above).
- THE BILLED TIME ENDS WHERE GCE STOPPED BILLING THE MACHINE. A Down that sees the box stopped by GCE keeps its
  `lastStopTimestamp` in a row of the new kind `rented.gce.box_stopped`; Gone's billed time runs from the create's
  `insertTime` to that stop (else to our delete's `endTime`). The kept span after the stop is the disk's, at the
  quote's `kept_disk_rate`. The end it was rented to needs no read: GCE stops the box itself at `terminationTime`,
  and that stop is the one read.
- NO ROW OUTLIVES THE BOX. The told rows of a key's failed deletes are deleted by the Down that asks the delete again
  and by the Down that finds the box gone, in the same batch; the stop row by the latter. The look-up is a read and
  writes nothing: gpu-jobs' let-go ends with a Down, which deletes them.
- THE BOX'S LABEL IS THE PORT'S: `oneiron-key` is exactly gpu-jobs' `key_label` (base32 of the key's 32 bytes, 52
  characters), proved byte for byte against `pack_gpu_jobs::forms::key_label` and `is_key_label`.
- WITH THE REAL GPU-JOBS (landed, its fourteenth issue; a dev-dependency): every form of the port compared byte for
  byte both ways; sentence 1 with a real order waiting on the Owner's cash line; the word on a create heard by the
  real offerer's box row; the sweep's report: a job of the pack's own, `rented.gce.box.sweep` (Setting
  `rented.gce.sweep_every`, default every 10 minutes), calls `gpu.rent.report` at each account's place, and a stray
  under the vault's tag is shown to the Owner as unknown by its label, another vault's box is not, nothing deleted.
- Up after our own delete answers Gone as the look-up does (it read only the create before). The texts of
  `CREATE_NOT_CONFIRMED` and of the kinds are corrected.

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
`src/rent_port.rs`, marked `NAMES[gpu-jobs]`); the port's forms are the crate `forms-gpu`'s. Its own port
`rented.gce.compute` leads to GCE's compute interface through four declared requests (get, aggregated list: read;
insert: pay; delete: write).

## The gate (the brief's section 6), sentence by sentence: AGAINST THE STAND-IN, at the last commit
Against a real GCE account every sentence is NOT PASSED: no real account in this build (the walls of this build).
The landed gpu-jobs is installed beside this pack in the doors of `tests/gate/real_offerer.rs`; the other doors still
call the port's operations through the small stand-in offerer `gpu` (`tests/gate/calling_pack.rs`): see NOT done.

| # | Sentence | Result | Test |
| --- | --- | --- | --- |
| 1 | classes empty: no rented offer, no request to the provider | PASSED, with a real gpu-jobs order waiting | `with_the_classes_empty_and_a_real_order_waiting_no_request_leaves_for_the_provider`, `with_the_classes_empty_no_request_leaves_for_the_provider` |
| 2 | main path: one box under the act's id with an end the provider enforces; Down confirmed; settled at rate x billed time | NOT PASSED: G103/MW-1 (the create is a paid request; the core sends none without a hold). Proved: Gone carries the billed time from GCE's times, ended at the box's own stop; the word on the create reaches the real offerer | `the_billed_time_ends_where_gce_stopped_the_box`, `the_real_offerer_hears_the_word_on_a_create_and_no_request_leaves_without_a_hold`, `down_is_confirmed_by_the_provider_and_no_row_of_this_pack_remains`, `a_box_that_stands_under_the_key_is_found_and_no_second_is_made`, `the_outcome_of_a_create_is_told_to_the_offerer_and_only_then_is_absence_proof` |
| 3 | closed after the create's intent, reopened: found by the act's id, exactly one box | NOT PASSED: G103/MW-1 (no create leaves; the door with a 409 through the Gate cannot be written). Proved: a Down before the create left is never Gone; a second Up journals no second create; a 409 as the Gate hands it is a doubt (unit) | `a_down_before_the_create_left_is_never_gone`, `a_second_up_of_a_key_whose_create_has_not_left_makes_no_second_create`, `a_create_is_told_sent_not_sent_or_not_confirmed`, `close_reopen_and_tick_give_the_same_answer_once` |
| 4 | taken away: reported by the next sweep as taken away, its attempt unconfirmed; an unknown box under the vault's tag reported and left | FIRST HALF NOT PASSED (G103/MW-1): no box of a real order can stand, so the real gpu-jobs holds no attempt to read, and no sweep can report one taken away; the word `rented.taken_away` does not exist (the port's state is `RentState::TakenAway`, given by the look-up; a sweep's report leaves a box with a live row to its loop). Proved only in part: the look-up answers `TakenAway` for a box GCE stopped (`a_box_the_provider_takes_away_is_told_by_look_up`, stand-in offerer). SECOND HALF PASSED against the real gpu-jobs: the stray under the tag REPORTED by `gpu.rent.report` with the port's label, shown as unknown, left, also past an account the sweep cannot list; the Owner's let-go of it sends ONE delete for its name and the next sweep no longer shows it; a let-go of a box without the tag sends nothing and is refused with `rented.gce.unknown_box`. The vault's own tag: RP-2 | `the_owners_let_go_of_a_stray_under_the_vaults_tag_deletes_it_and_the_next_sweep_no_longer_shows_it`, `a_let_go_that_names_a_box_without_the_vaults_tag_sends_nothing_and_says_so`, `the_sweep_reports_a_stray_under_the_vaults_tag_to_the_real_offerer_and_deletes_nothing`, `an_account_the_sweep_cannot_list_stops_no_other_and_is_named`, `the_box_carries_the_ports_key_label_byte_for_byte`, `the_boxes_under_the_vaults_tag_are_listed_and_none_is_deleted`, `a_box_without_our_labels_is_never_adopted_nor_deleted` |
| 5 | a member with no power causes no request; the key in no row, receipt, log or answer | PASSED for rows, receipts and answers; log lines NOT checked (no reader of the host's log lines in proofs-host: not done); no reachable-account case | `a_member_with_no_power_causes_no_request_and_the_key_is_in_no_row` |
| 6 | an erase of an order whose box is up: Down, the delete confirmed, no row of this pack remains | PART, against the stand-in offerer calling as gpu-jobs' fifteenth issue does: the delete confirmed; a failed delete told by the port's word `gpu.rent_delete_failed` and asked again at once by the next Down under a new id; the word not given once a newer delete is journalled; a stopped box's failed delete the same; not gone while our delete runs; no row remains after the next whole sweep (counted); a delete asked again after the ninth failure PASSED. With the REAL placing loop: the owed Down of a written-off box that landed leaves on the Owner's confirm PASSED; the loop's second Down after GCE failed that delete PASSED (two deletes counted, then the box written gone). The erase of a real order taking its box NOT PASSED (G103/MW-1: the create of a real order cannot leave) | `the_real_placing_loop_sends_the_owed_down_of_a_written_off_box_that_landed`, `a_delete_is_asked_again_after_the_ninth_failure_until_the_box_is_gone`, `down_is_confirmed_by_the_provider_and_no_row_of_this_pack_remains`, `a_box_whose_delete_is_not_done_is_asked_and_not_gone`, `a_failed_delete_is_told_by_the_ports_word_and_the_next_down_asks_again_at_once`, `a_stopped_box_whose_delete_failed_is_asked_again_and_its_rows_go_with_the_sweep`, `a_down_handed_another_account_than_the_boxs_is_never_gone` |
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
  (`rented.gce.create`, a create the core has not told; `rented.gce.delete_asked`, the newest delete asked for a box)
  hold ids.

## What stays after an erase, and why
No table holds content: an account row holds a project id and a login's handle; a create's row holds gpu-jobs' key
and is deleted when the core tells; a box's asked row holds the key, the account and a delete's request id, and a
stop row a moment; both are deleted by the Down that finds the box gone or by the next whole sweep that no longer
shows it. No row of a box's state is kept. They are
reached by no erase, on purpose: nothing of a person's words is in them.

## What a second reader should look at first
- `told_create` (body.rs): which outcome is "not sent". Only the core's refusal before the request left and GCE's
  400, 401, 403, 404, 429 are proof that nothing was made; `gate.send_failed`, 409 and the rest are doubts.
- The sweep job reads every account its view gives (`cx.is_own_act_of`), not only those inside its act's place.
- `absent` and `deletes` (body.rs): the order of the reads (the delete chain first, then the create) and every arm
  that answers `Gone` or `NotThere`.
- Up reads spot from the classes row of the handed class and zone, at the quoted rate and disk rate (no field of the
  terms carries spot).
- The door `the_outcome_of_a_create_is_told_to_the_offerer_and_only_then_is_absence_proof` rests on the core telling
  a paid create held without a hold as failed: when G103 lands, that door must be written again with a create that
  leaves.

## NOT done, with the reason
- WITH THE REAL GPU-JOBS, still not done: the stand-in offerer `gpu` is NOT deleted: the doors that call Down and
  LookUp directly go through it (it now declares `gpu.rent.report` too). The taken-away half of sentence 4 and the
  erase of an order taking its box need a box of a real order up, which needs a create that leaves (G103/MW-1).
- The rows of a gone box are deleted by the sweep and by a Down of that box, not by an Up or a Down of another box of
  the account (each would need a read at GCE per row).
- `machine` in `Up`: GCE holds no vault machine id; the pairing answer would need a guest-attribute route and a
  ruling on what the box writes there.
- The stand-in's boxes keyed by project and zone, its pages and partial listings (the earlier MED 11, 13 in part).
- The log lines of sentence 5: no door reads the host's log lines.
- The vault's own tag waits for the vault's id (RP-2).
- The main path, a close between the create's intent and its answer, the image in a create that leaves, the line at
  zero: the create cannot leave (G103/MW-1). The broker admitting an unlisted shape: G17. A signed-token login: G5.
- The price read from GCE's price list: not in this build (`CHOICE[price-rows]`); the terms carry no unit or price
  list revision (the earlier MED 17).

## The names others lean on
See the job folder's `NAMES.md` (the whole page, fifth issue): the four entries of `gpu.rent`, the calls of
`gpu.rent.up_told` and `gpu.rent.report`, `rented.gce/<account id in hex>` in `gpu.rent.accounts`, the account verbs
and how an account's id is made, the three keys, the four kinds, the port's label on every box. One key is newer than
that page: `rented.gce.source.level` at an account's row, how far that ONE account is trusted as a source, a name,
`standard` until it is set. It is normal and no permission, and nothing of the pack reads it.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **cash leaves**: A GCE create is refused unless the quoted terms say the provider ends the box and the end is enforceable at that time. Guard: `tests::a_box_is_not_created_when_the_provider_cannot_enforce_the_asked_end`. Break: in `src/gce/body.rs`, `up`, `terms.provider_ends_box && wire::end_is_enforceable(cx.at, ask.ends_at)` becomes `true`.
- **cash leaves**: Up rents only on quoted terms whose class and zone are exactly the class and zone asked for. Guard: `tests/gate/main.rs::gate::up_with_terms_of_another_class_or_zone_asks_for_no_box`. Break: in `src/gce/body.rs`, `up`, `let terms = ask.terms.as_ref().filter(|terms| terms.class == ask.class && terms.region == ask.region);` becomes `let terms = ask.terms.as_ref().filter(|_| true);`.
- **sole-copy data lost**: A box is ours only when it carries both the vault tag label and this key's label; a box missing either is never adopted nor deleted. Guard: `tests::a_listing_proves_not_there_only_when_it_is_whole`. Break: in `src/gce/wire.rs`, `seen_instance`, `if label(VAULT_LABEL) != Some(labels.tag.as_str()) || label(KEY_LABEL) != Some(labels.key.as_str()) {` becomes `if label(VAULT_LABEL) != Some(labels.tag.as_str()) && label(KEY_LABEL) != Some(labels.key.as_str()) {`.

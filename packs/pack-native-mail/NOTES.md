# NOTES of `nativemail` (crate `pack-native-mail`), second mend run, after the outside reader's second reading

- Lines of Rust: 877 code (`lib` 76, `declaration` 87, `forms` 152, `body` 241, `wire` 248, `report` 73), 910 tests;
  for 4,666 old lines of the brief's row (of which about 1,550 are ported here, the rest go to `mail`, `identity`,
  Check-in, or are tests). This run (second mend run): 153 lines of code added and 86 taken out; tests 293 and 83.
- `cargo check -p pack-native-mail` after a one-line edit: 0.21 s; its tests: 1.28 s (`tools/crate_seconds.sh`, on the
  builders' machine under load); 35 tests, one binary under `tests/`.
- It names `core-pack-api` alone of the core (its tests also `core-gate`, `core-grant`, `core-memory`, `core-setting` for
  the list of changes, and `proofs-host`), plus `serde_json` (the old driver's JSON crate) and `url` (the library
  under the old driver's `reqwest::Url`; 2.5.9, already in the workspace's lock, so its first build here cost nothing new).

## What it is
It fills ONE port, `identity.provider` (offered by `identity`, not landed on `rebuild`: its forms are spelt again in
`src/forms.rs` from its names page, with the `reference` the lead ordered into its spine run, and compared byte for
byte in a test). It keeps no row, has no verb a person calls, no kind, no job. Its wire's door is the port it offers,
`nativemail.server_api` (read outside; make: effect outside, NO look-up), which the base host fills: no pack calls it.

## Where each route's shapes were read from
Requests: the old driver (old `stalwart.rs`) wins where it spoke; answers: the server's release 0.16.0 as the second
reader cites its source (upstream paths below), checked against what the old driver read. The stand-in names its
source on each line.
| route | request read from | answer read from |
|---|---|---|
| `GET /jmap/session` | old `connect` 141-155 (the configured session address, no redirect followed); the server's own session path | the server's session (names the signed-in account); old `connect` read capabilities, `apiUrl`, `downloadUrl` |
| `GET /.well-known/jmap` | NEVER asked: it redirects (upstream `crates/http/src/request.rs` 193, 253-257) | the stand-in answers 307 to `/jmap/session` |
| `POST /jmap` | old `raw_call`; sent without the final slash (the server routes both, `request.rs` 67-85) | |
| `x:Domain/query` | NEW (the old driver was handed the domain's id): no filter, `limit` 16 | upstream `registry/query.rs` 252-261, 303-317: `queryState` `n`, `limit` honoured |
| `x:Domain/get` | old `check_domain` (method, properties) | upstream `registry/get.rs` 74-87, 375-380: no state, the asked properties only |
| `x:Account/query`, `x:Account/get` | old `mailbox` and `provision_mailbox` | as the two above |
| `x:Account/set` `create` | old `provision_mailbox`, byte for byte | upstream `registry/set.rs` 872-879: `@type` and `domainId` checked, name and domain one key, conflict `primaryKeyViolation`; no body reads it (NMAIL-EFFECT-ANSWER) |
| close | none: the old driver sent no close and no account property that closes and keeps the mail is shown | `release` sends nothing; an update or destroy is no route of the stand-in |

## The gate (the brief, section 6)
| # | result | tests |
|---|---|---|
| 1 | NOT PASSED: G19 (the host is a Setting's value; the Gate refuses the first read, nothing leaves); G27 (every request, the reads included, is a POST to one path, so no row can class the gets and queries as reads and the make as a write); `identity` not on `rebuild`. No classified write, no `provisioned` row is witnessed | refusal only: `the_gate_refuses_the_first_read_to_the_host_a_setting_names_and_nothing_leaves`; as values: `the_provision_reads_session_domain_and_account_then_journals_one_make`, `the_make_frame_is_the_old_drivers_body_and_names_the_login_only_by_its_handle` |
| 2 | NOT PASSED: G19, G27; `identity` not on `rebuild` (no lost reply, recovery tick, server count or recovered row is witnessed). The make declares no look-up; NMAIL-LOOKUP-BODY is the Gate's own look-up, `prove` does not need it | as values: `a_provision_asked_again_finds_the_derived_account_and_journals_no_make`, `prove_never_holds_with_no_reference_nor_on_a_server_changed_since_the_make`, `the_make_declares_no_look_up_and_no_answer_is_read_as_one` |
| 3 | NOT PASSED: G181, NMAIL-VALUE-AT-ROWS (`values` not brought, no row selector); `delivery-policy` is on `rebuild` and its hook answers Continue; it needs the send's from-address, standing and counts | values only: `the_pace_rows_are_values_in_the_row_form_of_delivery_pace` |
| 4 | NOT PASSED: no close that keeps the mailbox is known (the old driver had none), so `release` sends nothing; no report road and no `identity.signal` writer on `rebuild` | `release_sends_nothing_and_answers_not_offered`, `no_request_this_wire_builds_destroys_or_updates`; the report rules as values, one test each (below) |
| 5 | PART. PASSED: with the key empty no address and `describe` says so; an agent is refused the key, also one holding `setting.set`; the Owner's change is in the list of changes once. NOT PASSED: receipt at the configured server and nothing at a second (G19) | `sentence_5_with_the_server_empty_the_pack_offers_no_address_and_describe_says_so`, `sentence_5_an_agent_holding_setting_set_is_refused_the_risky_key`, `sentence_5_an_agent_is_refused_the_key_and_the_owners_change_is_in_the_list_of_changes` |
| 6 | NOT PASSED: the erase and the second reader need a real provision (G19) and `identity`'s address row and `identity.read` (not on `rebuild`). What holds: no kind, no row; a member without the powers is refused (no mailbox exists; any refusal is taken) | `the_pack_declares_no_kind_and_stores_no_row_of_its_own`, `a_member_without_the_powers_is_refused_the_entry_and_the_port` |
| 7 | NOT PASSED: G19, G27 (the made-up key is never bound; where the broker places it and the scan of rows, receipts and replay need a request to leave). As values: a frame names the login by its handle; no request built destroys or updates | `the_make_frame_is_the_old_drivers_body_and_names_the_login_only_by_its_handle`, `no_request_this_wire_builds_destroys_or_updates` |

Doors of this run: `a_provision_of_a_name_that_is_not_derived_is_refused_and_nothing_leaves` (gate),
`a_provision_of_a_name_that_is_not_derived_is_refused_before_any_make`,
`prove_never_holds_with_no_reference_nor_on_a_server_changed_since_the_make`,
`a_server_with_two_eligible_domains_makes_nothing`, `an_agents_provision_under_the_defaults_is_held_and_nothing_leaves`
(gate; the core asks for every write of an agent, so it holds under any class: the class itself is
`provision_is_declared_one_way_and_not_reversible_work`).

The four every pack owes: installed with the core's verb and used (every gate test); close, reopen and tick: the
Setting stands (`the_owners_server_setting_stands_after_reopen_and_ticks`; no effect is recovered, G19); a second reader
and an erase: NOT PASSED (sentence 6).

## The class of `provision` (HIGH 4)
A mailbox made at the server has no way back today (no close and no delete is sent): `Undo::OneWay`. The class is
`checkin.class.outbound_send`: of the core's list it is the one for a request that leaves under a kept login and cannot
be called back (the core's own `secret.use` is `outbound_send`, one-way). `reversible_work` is false (no way back) and
would go unasked under a standing Grant (`core-checkin` `mode.rs`, `standing_grant_covers`: reversible work and not
one-way); `member_add` is a member of the vault, `billing` money: neither is a mailbox. Under the shipped defaults the
Owner makes it unasked, a deputy when unsure, an admin, a member or a delegate always asks; an agent's make waits.

## The binding of a mailbox (HIGH 2, HIGH 3)
- `provision` makes ONLY the local part this pack derives for the identity: `mail-` and 32 hex digits, the first 16
  bytes of the identity's hash (old `address_for_identity`, `mailbox_local_part`). Another name is refused with
  `nativemail.name_not_derived` before anything is read or journalled. The old code made and receipted both names
  (old `stalwart.rs` 272-299, `native_mail.rs` 300-318); a named one comes back when the make's own answer can be
  read and bound (NMAIL-EFFECT-ANSWER; the Gate's look-up, NMAIL-LOOKUP-BODY).
- `Held` carries `MailboxReference { server, account }` (old receipt `stalwart:<instance>:<account>`). `Unknown`
  carries the same form with the account empty: the server is known before the make leaves.
  NAMES-GAP[channel-identity]: `reference` at the END of `Provisioned::Unknown` too (the lead's form, LEAD.md).
- `prove`: a reference of another server than the one named now is refused (`nativemail.other_mailbox`) before any
  read; an EMPTY reference is never `Held` (nothing is read: `CannotTell`); a reference's account must be the account
  read back (another: refused after the read-back); a reference from `Unknown` holds the derived mailbox only.
- The reference is at most 512 bytes and has no control character (old `native_mail.rs` 305-309, the receipt; old
  `stalwart.rs` 87-90, a configured binding); the 256-byte cap of an id is gone (MED 19).

## The domain (MED 5)
The brief's section 2 names one key, `nativemail.server`, and no place for the permitted domain (LEAD.md says what a
key or the offerer's request would carry). Built meanwhile: the server's domains are read, and the asked domain is
taken only when the server's list holds EXACTLY ONE eligible domain (enabled, no catch-all, of no tenant) and it is
that one by its exact name; a full page of 16 domains is refused (another eligible one may be unread).

## Open
- MED 6, two acts that both read absent and both journal a make: NOT built. The server's own unique key on name and
  domain refuses the second account (`primaryKeyViolation`); reading that refusal as `address_taken` waits for
  NMAIL-EFFECT-ANSWER. `identity` refuses a second request for a held address.
- `prove` answers no reference with `Held` (the reader's HIGH 3 asks it back); the port's `Proved::Held` has no field
  for it. It turns with `identity`'s spine.
- LOW 25 (the stand-in `identity` re-decodes a second layer and repeats the contract's frame parser), LOW 27 (`report.rs`
  and `pace_rows` reached by unit tests only), LOW 29 (the byte test compares hand-built bytes, not `identity`'s own
  types): they turn when `channel-identity` lands (a dev-dependency on its types, its real offerer).

## The old rules of `signals` (MED 20), line by line
Ported as values in `report.rs` (`report_fits(report, identity, domain, told)`), one named test each:
- whole: an observation of 1 to 256 bytes, some traffic, no more complaints, replies and out-of-office answers than
  deliveries (old `project` 71-75): `a_report_is_told_only_whole_and_of_the_identitys_own_mailbox_on_the_one_domain`;
- the identity's own mailbox ON the server's domain (old 170-177: another instance's identity refused): same test;
- verified evidence of the host (old 178-184, `evidence_ref` a record): `a_report_without_verified_evidence_is_refused`;
- not older than what is told (old 210-219): `a_report_older_than_one_told_is_refused_as_stale`;
- not erased (old 236-240): `a_report_of_an_erased_observation_is_refused`;
- not reused with other counts; the same report again tells nothing (old 241-245):
  `a_reused_observation_with_other_counts_is_refused_and_the_same_report_tells_nothing_new`;
- one key per identity and observation (old 225-235): `an_observation_key_is_one_per_identity_and_observation`.
No producer reaches it: `identity.signal` is not on `rebuild`, and no road brings a report (the old host handed it in;
no request of the server's interface reads one). `signals` answers `identity.not_offered`. What the writer holds is
handed in as `Told`; the warm-up policy and the Postmaster attestation are `identity`'s standing.

## Old lines (details in `PORTED.md`)
| piece | old lines | new |
|---|---|---|
| the server's interface (`stalwart.rs`) | 532 | `wire.rs`, `body.rs` |
| the provisioning of `native_mail.rs` | about 90 of 702 | `body.rs`, `wire::mailbox_parts`, `wire::derived_local_part` |
| address rules (`shared_validate.rs`) | about 75 | `wire::mailbox_parts` |
| the declaration (`native_mail/pack.rs`, `mailbox.rs`) | 346 | `declaration.rs`, `lib.rs` |
| the four caps (`identity_reputation.rs` 36-39) | 4 | `declaration::PACE_BY_STANDING` |
| the report's rules (`stalwart/reputation.rs` 24-41, 66-77, 170-245) | about 110 of 280 | `report.rs` |

## The provision intent's rules (the first reading's MED 17)
Old `shared_validate.rs` 84-118 (called by old `native_mail.rs` 300-304) required an identity bound to an agent, whose
address is its own row's, of the platform email and a dedicated shape. The lead's ruling: no new field; the old rule
stands at the OFFERER: `identity` refuses a binding that is not an agent's and an address that is not its own row's
before it calls `provision` (ordered into its spine run). This pack keeps its own checks of the platform `email` and
the shape `own_address`; the place is marked `NAMES-GAP[channel-identity]` in `body::provision`.

## What stays after an erase
Nothing: the pack keeps no row. What the make leaves in the Gate's journal is the Gate's.

## NOT done
- The make's JMAP answer is read by no body (the Gate reads a status): NMAIL-EFFECT-ANSWER.
- The setup skill of the declaration's files (LOW 26): the brief's section 2 names the file ("the setup skill") and
  not its text; no text is invented here.
- The pace rows and the "always ask" mode row are not brought (NMAIL-VALUE-AT-ROWS).

## Names others lean on
None lean on it. The filler is named `nativemail`; its entries and forms are those of `identity.provider` plus the
`reference` above. The server's login handle: `server_login(host)` =
`Id::of(Purpose::new("nativemail.server_login"), &[host trimmed, ASCII lower case])`.
